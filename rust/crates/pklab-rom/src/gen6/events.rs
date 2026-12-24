use super::rom::{Rom6, LAST};
use crate::bytes::{find_from, part, put, put16, put32, put8, u16_at, u8_at};
use crate::common::starter_map;
use crate::ctr::code::Record;
use crate::ctr::data::CtrData;
use crate::ctr::family::StarterText;
use crate::ctr::garc::{Changes, Garc};
use crate::ctr::{text, Cart};
use crate::error::Res;
use crate::game::Game;
use crate::run::Run;
use crate::scripted::{self, Gift};
use crate::tables::ctr::FOSSILS;
use indexmap::IndexMap;
use std::collections::BTreeSet;

const TRADE_SIZE: usize = 0x24;
const TYPES_FILE: usize = 606;

pub type StarterMap = Vec<(u16, u16)>;

pub fn randomize_starters(g: &mut Rom6, run: &mut Run) -> Res<Option<StarterMap>> {
    if !run.opts.active("starters") {
        return Ok(None);
    }
    if g.gifts.len() < 3 {
        run.note("Starters : NON modifiés (table introuvable)");
        return Ok(None);
    }
    let old = g.p.starters;
    let chosen = if run.opts.is("starters", "custom") {
        run.custom_starters(LAST, "Starters choisis : il faut 3 Pokémon (n° 1 à 721)")?
    } else {
        let basics = run.starter_basics(&g.d, old)?;
        let distinct = run.opts.on("starterTypes");
        run.picker.three_starters(&g.d, &basics, distinct)?
    };
    for (at, new) in g.gifts.iter().zip(&chosen) {
        put16(&mut g.field, *at, *new)?;
        put8(&mut g.field, at + 4, 0)?;
    }
    for (at, new) in g.cards.iter().zip(&chosen) {
        put32(&mut g.select, *at, u32::from(*new))?;
    }
    if g.cards.is_empty() {
        run.note("Écran de choix des starters : NON modifié (fiches introuvables)");
    }
    let map = starter_map(old, &chosen);
    let shown: Vec<String> = map.iter().map(|(o, n)| run.change(*o, *n)).collect();
    run.note(format!("Starters : {}", shown.join(", ")));
    Ok(Some(map))
}

pub fn randomize_gifts(g: &mut Rom6, run: &mut Run) -> Res<Vec<String>> {
    let egg = g.p.gift_size == 0x24;
    let places: Vec<usize> = g.gifts.iter().skip(3).copied().collect();
    let mut entries = Vec::new();
    for at in &places {
        let old = u16_at(&g.field, *at)?;
        let level = u16::from(u8_at(&g.field, at + 5)?);
        let kind = if egg && level == 1 && u16_at(&g.field, at + 0x12)? == 0xEA64 {
            Gift::Egg
        } else if FOSSILS.contains(&old) {
            Gift::Fossil
        } else {
            Gift::Given
        };
        entries.push((kind, old, level));
    }
    let mut lines = Vec::new();
    for (at, new) in places
        .iter()
        .zip(scripted::gifts(run, &entries, &mut lines)?)
    {
        if let Some(new) = new {
            put16(&mut g.field, *at, new)?;
            put8(&mut g.field, at + 4, 0)?;
        }
    }
    Ok(lines)
}

pub fn randomize_statics(g: &mut Rom6, run: &mut Run) -> Res<Vec<String>> {
    let mut lines = Vec::new();
    if !run.opts.active("statics") {
        return Ok(lines);
    }
    if g.statics.is_empty() {
        run.note("Pokémon fixes : NON modifiés (table introuvable)");
        return Ok(lines);
    }
    let mut entries = Vec::new();
    for at in &g.statics {
        let level = u16::from(u8_at(&g.field, at + 3)?);
        entries.push((u16_at(&g.field, *at)?, level));
    }
    let chosen = scripted::statics(run, &entries, &mut lines);
    for ((at, (old, _)), new) in g.statics.iter().zip(&entries).zip(chosen) {
        if new != *old {
            put16(&mut g.field, *at, new)?;
            put8(&mut g.field, at + 2, 0)?;
        }
    }
    Ok(lines)
}

pub fn trade_table(code: &[u8], first: &[u16]) -> Vec<usize> {
    let word = |at: usize| u16_at(code, at).unwrap_or(0);
    let Some(mark) = first.first().map(|s| s.to_le_bytes()) else {
        return Vec::new();
    };
    let mut from = 0;
    while let Some(at) = find_from(code, &mark, from) {
        from = at + 1;
        let mut rows = first.iter().enumerate();
        let whole = at + 3 * TRADE_SIZE <= code.len();
        if at % 2 != 0 || !whole || !rows.all(|(i, s)| word(at + i * TRADE_SIZE) == *s) {
            continue;
        }
        let index = usize::from(word(at + 2));
        let mut out = Vec::new();
        for place in (at..(code.len() + 1).saturating_sub(TRADE_SIZE)).step_by(TRADE_SIZE) {
            let level = code.get(place + 4).copied().unwrap_or(0);
            if !(1..=LAST).contains(&word(place))
                || usize::from(word(place + 2)) != index + out.len()
                || !(1..=100).contains(&level)
            {
                break;
            }
            out.push(place);
        }
        if out.len() >= 3 {
            return out;
        }
    }
    Vec::new()
}

pub fn randomize_trades(
    g: &Rom6,
    cart: &Cart,
    run: &mut Run,
    ips: &mut Vec<Record>,
) -> Res<Vec<String>> {
    let mut lines = Vec::new();
    if !run.opts.active("trades") {
        return Ok(lines);
    }
    let code = cart.code()?;
    let places = trade_table(code, g.p.trade_first);
    if places.is_empty() {
        run.note("Échanges en jeu : NON modifiés (table introuvable)");
        return Ok(lines);
    }
    let entries = places
        .iter()
        .map(|at| Ok((u16_at(code, *at)?, u16_at(code, at + 0x20)?)))
        .collect::<Res<Vec<_>>>()?;
    let chosen = scripted::trades(run, &entries, &mut lines);
    if let Some(note) = run.log.last_mut() {
        note.push_str(" ; programme du jeu modifié (correctif code.ips)");
    }
    for (at, (got, asked)) in places.into_iter().zip(chosen) {
        let old = part(code, at, TRADE_SIZE)?;
        let mut row = old.to_vec();
        put16(&mut row, 0, got)?;
        let gender = match u8_at(g.d.personal(got)?, 0x12)? {
            255 => 2,
            254 => 1,
            0 => 0,
            _ if row[0xD] > 1 => 0,
            _ => row[0xD],
        };
        put(&mut row, 0xD, &[gender])?;
        put16(&mut row, 0x20, asked)?;
        if row != old {
            ips.push((at, row));
        }
    }
    Ok(lines)
}

pub type Texts = IndexMap<String, (Garc, Changes)>;

fn current(texts: &(Garc, Changes), i: usize) -> &[u8] {
    let changed = texts.1.get(&i).map(Vec::as_slice);
    changed.unwrap_or_else(|| texts.0.get(i))
}

pub fn starter_paths(texts: &StarterText) -> BTreeSet<&'static str> {
    texts.text.iter().chain(texts.game).copied().collect()
}

struct Words {
    species: Vec<Vec<u16>>,
    types: Vec<Vec<u16>>,
}

impl Words {
    fn edit(
        &self,
        data: &[u8],
        file: usize,
        places: &[usize],
        map: &[(u16, u16)],
        d: &CtrData,
    ) -> Res<Option<Vec<u8>>> {
        let mut lines = text::lines(data)?;
        let mut touched = false;
        for place in places {
            let Some(line) = lines.get_mut(*place) else {
                continue;
            };
            let mut chars = line.chars.clone();
            for (old, new) in map {
                let name = |s: u16| self.species.get(usize::from(s));
                let (Some(from), Some(to)) = (name(*old), name(*new)) else {
                    continue;
                };
                if text::seek(&chars, from).is_none() {
                    continue;
                }
                chars = text::swap(&chars, from, to);
                if file == TYPES_FILE {
                    chars = self.retype(chars, d.types(*new)?.0);
                }
                break;
            }
            if chars != line.chars {
                line.chars = chars;
                touched = true;
            }
        }
        Ok(touched.then(|| text::pack(&lines)))
    }

    fn retype(&self, chars: Vec<u16>, kind: u8) -> Vec<u16> {
        let hits = self.types.iter();
        let hits = hits.filter_map(|t| Some((text::seek(&chars, t)?, t)));
        let best = hits.min_by_key(|(at, t)| (*at, std::cmp::Reverse(t.len())));
        let (Some((at, old)), Some(new)) = (best, self.types.get(usize::from(kind))) else {
            return chars;
        };
        [&chars[..at], new, &chars[at + old.len()..]].concat()
    }
}

pub fn write_starter_text(
    g: &Rom6,
    cart: &Cart,
    texts: &mut Texts,
    map: &[(u16, u16)],
    run: &mut Run,
) -> Res<()> {
    let c = &g.p.starter_text;
    let (mut full, mut partial) = (0, 0);
    for (story, game) in c.text.iter().zip(c.game) {
        let (Some(here), Some(names)) = (texts.get(*story), texts.get(*game)) else {
            continue;
        };
        let words = Words {
            species: text::cleaned(current(names, c.species))?,
            types: text::cleaned(current(names, c.types))?,
        };
        let mut edits = Vec::new();
        for (file, places) in c.edits.iter().filter(|(file, _)| *file < here.0.len()) {
            let data = words.edit(current(here, *file), *file, places, map, &g.d)?;
            edits.extend(data.map(|data| (*file, data)));
        }
        let room = cart.fs.entry(story)?.size as usize;
        for count in (1..=edits.len()).rev() {
            let mut trial = here.1.clone();
            trial.extend(edits[..count].iter().cloned());
            if here.0.build(&trial)?.len() <= room {
                if count == edits.len() {
                    full += 1;
                } else {
                    partial += 1;
                }
                texts[*story].1 = trial;
                break;
            }
        }
    }
    let count = c.text.len();
    let what = if g.d.family == crate::ctr::family::Family::Oras {
        format!(
            "écran de choix + explication des types : {full} langues, écran de choix seul : {partial} langues, \
             inchangé : {} langues (pas assez de place) ; forces et faiblesses citées inchangées",
            count - full - partial
        )
    } else {
        format!(
            "répliques du rival : {full} langues sur {count}, les autres inchangées (pas assez de place) ; \
             quiz de Sannah inchangé"
        )
    };
    run.note(format!("Texte des starters : {what} (non vérifié en jeu)"));
    Ok(())
}
