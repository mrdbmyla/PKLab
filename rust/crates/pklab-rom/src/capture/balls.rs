use super::tables::*;
use super::{gender, is_night, Fighter, Gender, Met, Species, Throw};
use crate::error::{refuse, Res};
use crate::py::round;
use serde_json::{json, Value};

const SLEEP: u32 = 0x27;
const WOUND: u32 = 0xD8;
const CAUGHT_AT_ONCE: (f64, Option<&str>, Option<&str>) = (1.0, None, None);

type Result3 = (f64, Option<&'static str>, Option<&'static str>);

pub fn percent(chance: f64) -> f64 {
    let shown = format!("{:.1}", chance * 100.0);
    shown.parse().unwrap_or(0.0)
}

pub fn chance3(rate: i64, tenths: i64, hp: i64, hp_max: i64, status: u32) -> f64 {
    let mut odds = rate * tenths / 10 * (3 * hp_max - 2 * hp) / (3 * hp_max);
    if status & SLEEP != 0 {
        odds *= 2;
    } else if status & WOUND != 0 {
        odds = odds * 15 / 10;
    }
    if odds > 254 {
        return 1.0;
    }
    if odds <= 0 {
        return 0.0;
    }
    let shake = 1_048_560 / (16_711_680 / odds as u64).isqrt().isqrt();
    (shake as f64 / 65536.0).powf(4.0).min(1.0)
}

fn critical(caught: Option<usize>) -> f64 {
    let steps = [(600, 2.5), (450, 2.0), (300, 1.5), (150, 1.0), (30, 0.5)];
    let step = steps.iter().find(|(least, _)| caught > Some(*least));
    step.map_or(0.0, |(_, chance)| *chance)
}

pub fn chance_modern(gen: u8, x: f64, caught: Option<usize>) -> f64 {
    if x >= 255.0 {
        return 1.0;
    }
    if x <= 0.0 {
        return 0.0;
    }
    let (root, shakes) = if gen == 5 {
        (0.25, 3.0)
    } else {
        (3.0 / 16.0, 4.0)
    };
    let shake = (65536.0 / (255.0 / x).powf(root)).floor();
    let critical = (x.min(255.0) * critical(caught) / 6.0).floor();
    let one = (shake / 65536.0).min(1.0);
    let chance = critical / 256.0 * one + (1.0 - critical / 256.0) * one.powf(shakes);
    chance.min(1.0)
}

fn fixed(value: f64) -> i64 {
    (value * 4096.0 + 0.5).floor() as i64
}

fn level_factor(level: u8, lead: u8, strict: bool) -> i64 {
    let above = |lead: u8| if strict { lead > level } else { lead >= level };
    match lead {
        _ if above(lead / 4) => 8,
        _ if above(lead / 2) => 4,
        _ if lead > level => 2,
        _ => 1,
    }
}

fn weight(species: u16, form: u8, gen: u8) -> Res<i64> {
    let alola = ALOLA.iter().find(|(number, _)| *number == species);
    if let Some((_, weight)) = alola.filter(|_| gen == 7 && form == 1) {
        return Ok(i64::from(*weight));
    }
    let row = usize::from(species).checked_sub(1);
    match row.and_then(|row| WEIGHTS.get(row)) {
        Some(weight) => Ok(i64::from(*weight)),
        None => refuse(format!("Poids inconnu : {species}")),
    }
}

pub struct Shot<'a> {
    throw: &'a Throw<'a>,
    known: Species,
    lead: Option<(Fighter, Option<Gender>)>,
    gender: Option<Gender>,
    level: u8,
    hp: i64,
    hp_max: i64,
    met: Met,
    pub rate: i64,
}

impl<'a> Shot<'a> {
    pub fn new(
        throw: &'a Throw<'a>,
        known: Species,
        lead: Option<(Fighter, Option<Gender>)>,
    ) -> Self {
        let level = throw.foe.level.filter(|level| *level > 0).unwrap_or(1);
        let rate = i64::from(known.rate);
        let in_safari = throw.gen == 3 && throw.safari;
        let met = if throw.gen > 3 {
            Met::read(throw.foe.species, level, throw.encounters)
        } else {
            Met::default()
        };
        Self {
            throw,
            known,
            lead,
            gender: gender(throw.gen, &throw.foe, Some(known)),
            level,
            hp: i64::from(throw.hp.min(throw.hp_max)),
            hp_max: i64::from(throw.hp_max),
            met,
            rate: if in_safari {
                rate * 100 / 1275 * 1275 / 100
            } else {
                rate
            },
        }
    }

    pub fn status_bonus(&self) -> f64 {
        match self.throw.status {
            status if status & SLEEP != 0 => {
                if self.throw.gen == 4 {
                    2.0
                } else {
                    2.5
                }
            }
            status if status & WOUND != 0 => 1.5,
            _ => 1.0,
        }
    }

    pub fn balls(&self) -> Res<Vec<Value>> {
        let throw = self.throw;
        let (all, forced): (&[_], _) = match throw.gen {
            2 if throw.contest => (&[(0xB1, 0)], true),
            3 if throw.safari => (&[(5, 0)], true),
            _ => (throw.balls.unwrap_or_default(), false),
        };
        let mut out = Vec::new();
        for (item, count) in all {
            if !self.is_ball(*item) || (*count == 0 && !forced) {
                continue;
            }
            let chance = match throw.gen {
                2 => self.second(*item)?,
                3 => Some(self.third(*item)),
                _ => Some(self.modern(*item)?),
            };
            if let Some((chance, note, why)) = chance {
                out.push(json!({"item": item, "qty": count, "pct": percent(chance), "note": note, "why": why}));
            }
        }
        Ok(out)
    }

    fn is_ball(&self, item: u16) -> bool {
        let second = [1, 2, 4, 5, 0x9D, 0x9F, 0xA0, 0xA1, 0xA4, 0xA5, 0xA6, 0xB1];
        let johto = (492..501).contains(&item);
        match self.throw.gen {
            2 => second.contains(&item),
            3 => (1..13).contains(&item),
            4 => (1..17).contains(&item) || (johto && self.is_johto()),
            5 => (1..17).contains(&item) || item == 576,
            _ => (1..17).contains(&item) || johto || item == 576 || item == 851,
        }
    }

    fn is_johto(&self) -> bool {
        matches!(self.throw.game, "POKEMON HG" | "POKEMON SS")
    }

    fn has_type(&self, types: [u8; 2]) -> bool {
        self.known.types.iter().any(|kind| types.contains(kind))
    }

    fn owned(&self) -> Option<bool> {
        let owned = self.throw.owned?;
        Some(owned.contains(&self.throw.foe.species))
    }

    fn second_final(&self, rate: i64) -> Option<i64> {
        let (mut most, mut lost) = (3 * self.hp_max, 2 * self.hp);
        if most > 0xFF {
            (most, lost) = (most >> 2, lost >> 2);
            if lost & 0xFF == 0 {
                lost = 1;
            }
        }
        let most = most & 0xFF;
        if most == 0 {
            return None;
        }
        let odds = ((rate * ((most - lost) & 0xFF) / most) & 0xFF).max(1);
        let asleep = self.throw.status & SLEEP != 0;
        Some(if asleep { (odds + 10).min(255) } else { odds })
    }

    fn second(&self, item: u16) -> Res<Option<Result3>> {
        if item == 1 {
            return Ok(Some(CAUGHT_AT_ONCE));
        }
        let (throw, foe) = (self.throw, self.throw.foe.species);
        let (mut rate, mut note, mut why) = (self.rate, None, None);
        match item {
            2 => rate *= 2,
            4 | 0xB1 => rate += rate >> 1,
            0xA0 if throw.fishing == Some(true) => (rate, why) = (rate * 3, Some("fish")),
            0xA0 if throw.fishing.is_none() => note = Some("lure"),
            0x9D => {
                rate = match weight(foe, 0, 7)? >> 8 {
                    ..4 => (rate - 20).max(1),
                    4..8 => rate,
                    8..12 => rate + 20,
                    12..16 => rate + 30,
                    _ => rate + 40,
                };
                why = Some("weight");
            }
            0xA1 if [81, 88, 114].contains(&foe) => rate *= 4,
            0xA6 => match self.lead {
                None => note = Some("nobonus"),
                Some((lead, gender)) => {
                    if lead.species == foe && gender.is_some() && gender == self.gender {
                        (rate, why) = (rate * 8, Some("same"));
                    }
                }
            },
            _ => {}
        }
        rate = rate.min(255);
        let odds = if item == 0x9F {
            match self.lead {
                None => note = Some("level"),
                Some((lead, _)) => {
                    let Some(level) = lead.level else {
                        return refuse("Niveau du Pokémon en tête inconnu");
                    };
                    rate = (rate * level_factor(self.level, level, true)).min(255);
                    why = Some("lvl");
                }
            }
            Some(rate)
        } else {
            self.second_final(rate)
        };
        Ok(odds.map(|odds| ((odds + 1) as f64 / 256.0, note, why)))
    }

    fn third(&self, item: u16) -> Result3 {
        if item == 1 {
            return CAUGHT_AT_ONCE;
        }
        let throw = self.throw;
        let (mut tenths, mut note, mut why) = (10, None, None);
        match item {
            2 => tenths = 20,
            3 | 5 => tenths = 15,
            6 if self.has_type([11, 6]) => tenths = 30,
            7 => match throw.underwater {
                None => note = Some("dry"),
                Some(true) => (tenths, why) = (35, Some("under")),
                Some(false) => {}
            },
            8 => tenths = (40 - i64::from(self.level)).max(10),
            9 => match self.owned() {
                None => note = Some("unknown"),
                Some(true) => tenths = 30,
                Some(false) => {}
            },
            10 => match throw.turns {
                None => note = Some("turn1"),
                Some(turns) => (tenths, why) = ((10 + i64::from(turns)).min(40), Some("turn")),
            },
            _ => {}
        }
        if item == 5 && throw.safari {
            note = Some("safari");
        }
        let chance = chance3(self.rate, tenths, self.hp, self.hp_max, throw.status);
        (chance, note, why)
    }

    fn modern(&self, item: u16) -> Res<Result3> {
        let throw = self.throw;
        let (gen, foe, level) = (throw.gen, throw.foe.species, self.level);
        let old = gen == 4;
        let (mut note, mut why) = (None, None);
        let (mut bonus, mut rate) = (1.0, self.rate);
        let below = |from: u8| (f64::from(from) - f64::from(level)) / 10.0;
        let mut apricorn = |factor: i64, modern: f64| {
            if old {
                rate = self.rate * factor;
            } else {
                bonus = modern;
            }
        };
        match item {
            1 => return Ok(CAUGHT_AT_ONCE),
            500 if old => return Ok(CAUGHT_AT_ONCE),
            2 => bonus = 2.0,
            3 => bonus = 1.5,
            5 | 499 if old => bonus = 1.5,
            5 | 499 | 500 => note = Some("unk"),
            6 if self.has_type([if old { 11 } else { 10 }, 6]) => {
                bonus = if gen == 7 { 3.5 } else { 3.0 };
            }
            7 => match self.met.wet() {
                None => note = Some("water"),
                Some(true) => (bonus, why) = (3.5, Some("wet")),
                Some(false) => {}
            },
            8 => {
                bonus = match gen {
                    4 => below(40).max(1.0),
                    5 => below(41).clamp(1.0, 4.0),
                    _ if level < 30 => below(41),
                    _ => 1.0,
                }
            }
            9 => match self.owned() {
                None => note = Some("unknown"),
                Some(true) => bonus = if gen == 7 { 3.5 } else { 3.0 },
                Some(false) => {}
            },
            10 => match throw.turns.map(f64::from) {
                None => note = Some("turn1"),
                Some(turns) => {
                    let grown = if old {
                        (10.0 + turns) / 10.0
                    } else {
                        1.0 + turns * 1229.0 / 4096.0
                    };
                    (bonus, why) = (grown.min(4.0), Some("turn"));
                }
            },
            13 => {
                let cave = throw.cave == Some(true);
                if cave || is_night(gen, throw.hour, throw.month) {
                    bonus = if gen == 7 { 3.0 } else { 3.5 };
                    why = Some(if cave { "cave" } else { "night" });
                } else if throw.cave.is_none() {
                    note = Some("dusk");
                }
            }
            15 if throw.turns.is_none_or(|turns| turns < 1) => {
                bonus = if old { 4.0 } else { 5.0 };
                if throw.turns.is_none() {
                    note = Some("quick");
                } else {
                    why = Some("quick");
                }
            }
            492 if self.known.speed >= 100 => apricorn(4, 4.0),
            493 => {
                let lead = self.lead.and_then(|(lead, _)| lead.level);
                match lead.filter(|lead| *lead > 0) {
                    None => note = Some("nobonus"),
                    Some(lead) => {
                        let factor = level_factor(level, lead, old);
                        apricorn(factor, factor as f64);
                        why = Some("lvl");
                    }
                }
            }
            494 => match self.met.fishing() {
                None => note = Some("lure"),
                Some(true) => {
                    apricorn(3, 5.0);
                    why = Some("fish");
                }
                Some(false) => {}
            },
            495 => {
                let weight = weight(foe, throw.foe.form, gen)?;
                why = Some("weight");
                rate += match weight {
                    4096.. if old => 40,
                    3072.. if old => 30,
                    2048.. if old => 20,
                    _ if old => -20,
                    3000.. => 30,
                    2000.. => 20,
                    1000.. => 0,
                    _ => -20,
                };
                let first_games = matches!(throw.game, "POKEMON S" | "POKEMON M");
                rate = match rate {
                    ..0 if old => 1,
                    _ if old || first_games => rate.max(0),
                    _ => rate.max(1),
                };
            }
            496 => match self.lead {
                None => note = Some("nobonus"),
                Some((lead, gender)) => {
                    let apart = gender.is_some() && self.gender.is_some() && gender != self.gender;
                    if lead.species == foe && apart {
                        apricorn(8, 8.0);
                        why = Some("love");
                    }
                }
            },
            498 if (if old { MOON4 } else { MOON7 }).contains(&foe) => apricorn(4, 4.0),
            _ => {}
        }
        let beast = gen == 7 && ULTRA_BEASTS.contains(&foe);
        if (item == 851) != beast {
            bonus = 410.0 / 4096.0;
        } else if beast {
            bonus = 5.0;
        }
        let rate = rate.min(255);
        let chance = if old {
            let tenths = round(bonus * 10.0);
            chance3(rate, tenths, self.hp, self.hp_max, throw.status)
        } else {
            let caught = throw.owned.map(std::collections::BTreeSet::len);
            chance_modern(gen, self.odds(rate, bonus), caught)
        };
        Ok((chance, note, why))
    }

    fn odds(&self, rate: i64, bonus: f64) -> f64 {
        let (most, left) = (3 * self.hp_max, 3 * self.hp_max - 2 * self.hp);
        if self.throw.gen == 5 {
            let odds = left * rate * fixed(bonus) / most;
            let odds = (odds * fixed(self.status_bonus()) + 2048) / 4096;
            return odds as f64 / 4096.0;
        }
        (left * rate) as f64 * bonus / most as f64 * self.status_bonus()
    }
}
