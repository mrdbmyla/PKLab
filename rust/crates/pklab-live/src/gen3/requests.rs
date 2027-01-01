use super::bag::give;
use super::blocks::{resolve_key, EMERALD_PARTY, FIRST_BLOCK};
use super::config::{self, Config, Game, Place};
use super::party::{byte, decode, read_party, Secure, MON_SIZE, PARTY};
use super::{game_code, Reader};
use crate::bytes::{hex, unhex};
use crate::console::Console;
use crate::request::{pp_table, Answer, Request, CHANGED, IN_BATTLE, OUTSIDE, UNKNOWN};
use std::collections::BTreeMap;

const MAX_MONEY: u32 = 999_999;
const MASTER_BALL: u16 = 1;
const RARE_CANDY: u16 = 68;
const QUANTITY: u16 = 999;
const MOST_READ: u32 = 0x1000;

fn in_ram(at: u32, len: u32) -> bool {
    let (at, end) = (u64::from(at), u64::from(at) + u64::from(len));
    let ranges = [0x0200_0000..=0x0204_0000, 0x0300_0000..=0x0300_8000];
    let mut inside = ranges
        .iter()
        .map(|range| range.contains(&at) && range.contains(&end));
    len > 0 && inside.any(|inside| inside)
}

fn holds(console: &mut dyn Console, at: u32, wanted: &[u8]) -> bool {
    let mut found = vec![0; wanted.len()];
    console.read(at, &mut found);
    found == wanted
}

fn heal_mon(console: &mut dyn Console, at: u32, base: &BTreeMap<u32, u32>) {
    let mut raw = Secure::read(console, at);
    let [.., ups, _] = raw.growth;
    let mut pp = raw.pp();
    for ((k, number), pp) in (0..).zip(raw.attacks).zip(&mut pp) {
        if let Some(base) = base.get(&number.into()).filter(|_| number != 0) {
            let base = u64::from(*base);
            let raised = base * u64::from(ups >> (k * 2) & 3) / 5;
            *pp = (base + raised).min(255) as u8;
        }
    }
    raw.set_pp(pp);
    raw.write(console, at);
    console.write(at.wrapping_add(0x50), &[0; 4]);
    let hp_max = console.load16(at.wrapping_add(0x58));
    console.write(at.wrapping_add(0x56), &hp_max.to_le_bytes());
}

impl Reader {
    pub fn request(&mut self, console: &mut dyn Console, text: &str, now: f64) -> Answer {
        let Some(config) = config::find(&game_code(console)) else {
            return Err("jeu non pris en charge".into());
        };
        match Request::parse(text) {
            None => Err(UNKNOWN.into()),
            Some(Request::Layout) => self.layout(console, config, now),
            Some(Request::Peek { at, len }) => {
                if len > MOST_READ || !in_ram(at, len) {
                    return Err(OUTSIDE.into());
                }
                let mut out = vec![0; len as usize];
                console.read(at, &mut out);
                Ok(hex(&out))
            }
            Some(Request::Swap { at, old, new }) => self.swap(console, config, at, &old, &new),
            Some(Request::Order(wish)) => {
                let done = self.reorder(console, config, &wish, now);
                done.map(|()| String::new()).map_err(|no| no.to_string())
            }
            Some(Request::ExpAll(on)) => self.set_exp_all(console, on),
            Some(Request::Heal(list)) => self.heal(console, config, &pp_table(&list), now),
            Some(Request::Pc) => self.open_pc(console, config, now),
            Some(Request::Repel(steps)) => self.repel(console, config, steps.unwrap_or(250)),
            Some(Request::Money) => {
                let (first, key) = self.open_bag(console, config)?;
                let at = first.wrapping_add(config.money);
                console.write(at, &(MAX_MONEY ^ key).to_le_bytes());
                Ok(MAX_MONEY.to_string())
            }
            Some(request @ (Request::MasterBall | Request::RareCandy)) => {
                let (first, key) = self.open_bag(console, config)?;
                let (pocket, item) = if request == Request::MasterBall {
                    (&config.balls, MASTER_BALL)
                } else {
                    (&config.items, RARE_CANDY)
                };
                give(console, first, key as u16, pocket, item, QUANTITY)
                    .map(|total| format!("{item}:{total}"))
                    .ok_or_else(|| "sac plein".into())
            }
        }
    }

    fn open_bag(
        &mut self,
        console: &mut dyn Console,
        config: &Config,
    ) -> Result<(u32, u32), String> {
        let first = self.first_block(console, config);
        let key = resolve_key(console, config, first)
            .ok_or("sac non localisé (vérifie que la partie est bien chargée)")?;
        Ok((first, key))
    }

    fn layout(&mut self, console: &mut dyn Console, config: &Config, now: f64) -> Answer {
        if self.in_battle(console, config) != Some(false) {
            return Err(IN_BATTLE.into());
        }
        let first = self.first_block(console, config);
        let second = self
            .resolve_bag(console, config, first, now)
            .map(|(_, second)| second);
        let party = self.live_party(console, config, first, now).or_else(|| {
            let fixed = config.fixed_party().unwrap_or(EMERALD_PARTY);
            decode(console, fixed).map(|_| fixed)
        });
        let (Some(second), Some(party)) = (second, party) else {
            let shown = |value: Option<u32>| value.map_or("nil".into(), |value| value.to_string());
            let (second, party) = (shown(second), shown(party));
            return Err(format!("introuvable {first} {second} {party}"));
        };
        let count = party.wrapping_add_signed(config.count_from_party);
        if usize::from(byte(console, count)) != read_party(console, party).len() {
            return Err("compte".into());
        }
        let offset = config.party;
        Ok(format!(
            "{first:x},{second:x},{party:x},{count:x},{offset:x}"
        ))
    }

    fn swap(
        &mut self,
        console: &mut dyn Console,
        config: &Config,
        at: u32,
        old: &str,
        new: &str,
    ) -> Answer {
        let Some(bytes) = unhex(new).filter(|bytes| in_ram(at, bytes.len() as u32)) else {
            return Err(OUTSIDE.into());
        };
        if self.in_battle(console, config) == Some(true) {
            return Err(IN_BATTLE.into());
        }
        let old = unhex(old).filter(|old| old.len() == bytes.len());
        if !old.is_some_and(|old| holds(console, at, &old)) {
            return Err(CHANGED.into());
        }
        console.write(at, &bytes);
        if holds(console, at, &bytes) {
            Ok(String::new())
        } else {
            Err(String::new())
        }
    }

    fn repel(&mut self, console: &mut dyn Console, config: &Config, steps: u32) -> Answer {
        let mut first = self.first_block(console, config);
        if let Place::Candidates {
            first: pointers, ..
        } = config.place
        {
            let values = pointers.map(|pointer| console.load32(pointer));
            let found = values.into_iter().find(|value| {
                FIRST_BLOCK.contains(value) && resolve_key(console, config, *value).is_some()
            });
            first = found.unwrap_or_default();
        }
        if first == 0 {
            return Err("partie non localisée".into());
        }
        let at = first.wrapping_add(config.repel);
        console.write(at, &(steps as u16).to_le_bytes());
        Ok(steps.to_string())
    }

    fn heal(
        &mut self,
        console: &mut dyn Console,
        config: &Config,
        base: &BTreeMap<u32, u32>,
        now: f64,
    ) -> Answer {
        if self.in_battle(console, config) == Some(true) {
            return Err("pas pendant un combat".into());
        }
        let first = self.first_block(console, config);
        let (live, saved) = if config.game == Game::Emerald {
            let fixed = decode(console, EMERALD_PARTY).map(|_| EMERALD_PARTY);
            (fixed, self.save_party_offset())
        } else {
            (self.live_party(console, config, first, now), config.party)
        };
        let saved = (first != 0).then(|| first.wrapping_add(saved));
        let places: Vec<u32> = live.into_iter().chain(saved).collect();
        let leader = places.first().and_then(|at| decode(console, *at));
        let Some(leader) = leader else {
            return Err("équipe non localisée".into());
        };
        let mut healed = vec![];
        for place in places {
            let same = decode(console, place).is_some_and(|mon| mon.pid == leader.pid);
            let mut count = 0;
            for at in (0..PARTY).map(|slot| place.wrapping_add(slot * MON_SIZE)) {
                if !same || decode(console, at).is_none() {
                    break;
                }
                heal_mon(console, at, base);
                count += 1;
            }
            healed.push(count);
        }
        Ok(healed.first().copied().unwrap_or(0).to_string())
    }
}
