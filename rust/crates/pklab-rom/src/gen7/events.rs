use super::rom::Rom7;
use crate::bytes::{put16, put8, put_words, u16_at, u8_at, words_at};
use crate::common::starter_map;
use crate::ctr::family::Family;
use crate::ctr::{text, Cart};
use crate::error::{Res, RomError};
use crate::game::Game;
use crate::run::Run;
use crate::scripted::{self, Gift};
use crate::tables::ctr::{FOSSILS, STARTERS7};

const STATIC: usize = 0x38;
const TRADE: usize = 0x34;
const DOTS: [u16; 4] = [0x2E, 0x2E, 0x2E, 0];

pub type StarterMap = Vec<(u16, u16)>;

pub fn randomize_starters(g: &mut Rom7, run: &mut Run) -> Res<Option<StarterMap>> {
    if !run.opts.active("starters") {
        return Ok(None);
    }
    if g.gift_places.len() < 3 {
        run.note("Starters : NON modifiés (table introuvable)");
        return Ok(None);
    }
    let chosen = if run.opts.is("starters", "custom") {
        let last = g.d.max;
        let message = format!("Starters choisis : il faut 3 Pokémon (n° 1 à {last})");
        run.custom_starters(last, &message)?
    } else {
        let basics = run.starter_basics(&g.d, STARTERS7)?;
        let distinct = run.opts.on("starterTypes");
        run.picker.three_starters(&g.d, &basics, distinct)?
    };
    for (at, new) in g.gift_places.iter().zip(&chosen) {
        put16(&mut g.gifts, *at, *new)?;
        put8(&mut g.gifts, at + 2, 0)?;
    }
    let map = starter_map(STARTERS7, &chosen);
    let shown: Vec<String> = map.iter().map(|(o, n)| run.change(*o, *n)).collect();
    run.note(format!("Starters : {}", shown.join(", ")));
    Ok(Some(map))
}

pub fn randomize_gifts(g: &mut Rom7, run: &mut Run) -> Res<Vec<String>> {
    let places: Vec<usize> = g.gift_places.iter().skip(3).copied().collect();
    let mut entries = Vec::new();
    for at in &places {
        let old = u16_at(&g.gifts, *at)?;
        let kind = if u8_at(&g.gifts, at + 0xA)? == 1 {
            Gift::Egg
        } else if FOSSILS.contains(&old) {
            Gift::Fossil
        } else {
            Gift::Given
        };
        entries.push((kind, old, u16::from(u8_at(&g.gifts, at + 3)?)));
    }
    let mut lines = Vec::new();
    for (at, new) in places
        .iter()
        .zip(scripted::gifts(run, &entries, &mut lines)?)
    {
        if let Some(new) = new {
            put16(&mut g.gifts, *at, new)?;
            put8(&mut g.gifts, at + 2, 0)?;
        }
    }
    Ok(lines)
}

pub fn randomize_statics(g: &mut Rom7, run: &mut Run) -> Res<Vec<String>> {
    let mut lines = Vec::new();
    if !run.opts.active("statics") {
        return Ok(lines);
    }
    let (mut places, mut entries) = (Vec::new(), Vec::new());
    for at in (0..g.statics.len() / STATIC).map(|i| i * STATIC) {
        let (old, level) = (u16_at(&g.statics, at)?, u8_at(&g.statics, at + 3)?);
        if (1..=g.d.max).contains(&old) && (1..=100).contains(&level) {
            places.push(at);
            entries.push((old, u16::from(level)));
        }
    }
    let chosen = scripted::statics(run, &entries, &mut lines);
    for ((at, (old, level)), new) in places.into_iter().zip(&entries).zip(chosen) {
        if new == *old {
            continue;
        }
        put16(&mut g.statics, at, new)?;
        put8(&mut g.statics, at + 2, 0)?;
        if words_at(&g.statics, at + 0xC, 4)?.iter().any(|m| *m != 0) {
            let moves = g.d.moves_at(new, *level as u8)?;
            put_words(&mut g.statics, at + 0xC, &moves)?;
        }
    }
    Ok(lines)
}

pub fn randomize_trades(g: &mut Rom7, run: &mut Run) -> Res<Vec<String>> {
    let mut lines = Vec::new();
    if !run.opts.active("trades") {
        return Ok(lines);
    }
    let real = |s: u16| (1..=g.d.max).contains(&s);
    let (mut places, mut entries) = (Vec::new(), Vec::new());
    for at in (0..g.trades.len() / TRADE).map(|i| i * TRADE) {
        let (got, asked) = (u16_at(&g.trades, at)?, u16_at(&g.trades, at + 0x2C)?);
        if real(got) && real(asked) {
            places.push(at);
            entries.push((got, asked));
        }
    }
    let chosen = scripted::trades(run, &entries, &mut lines);
    for (at, (got, asked)) in places.into_iter().zip(chosen) {
        put16(&mut g.trades, at, got)?;
        put8(&mut g.trades, at + 4, 0)?;
        put16(&mut g.trades, at + 0x2C, asked)?;
    }
    Ok(lines)
}

struct Swap<'a> {
    name: (&'a [u16], &'a [u16]),
    kind: (&'a [u16], &'a [u16]),
}

impl Swap<'_> {
    fn apply(&self, line: &mut text::Line, name: bool, kind: bool) {
        if name {
            line.chars = text::swap(&line.chars, self.name.0, self.name.1);
        }
        if kind {
            line.chars = text::swap(&line.chars, self.kind.0, self.kind.1);
        }
    }
}

pub fn write_starter_text(g: &Rom7, cart: &mut Cart, map: &[(u16, u16)], run: &mut Run) -> Res<()> {
    let sun = g.d.family == Family::Sm;
    let file = g.p.story[0];
    let mut done = 0;
    for story in g.stories.values() {
        let mut lines = story.lines.clone();
        if lines.len() < if sun { 20 } else { 17 } {
            continue;
        }
        for (j, (old, new)) in map.iter().enumerate() {
            let word =
                |list: &'_ [Vec<u16>], i: usize| list.get(i).cloned().ok_or(RomError::Truncated);
            let (from, to) = (
                word(&story.species, usize::from(*old))?,
                word(&story.species, usize::from(*new))?,
            );
            let kind = |s: u16| word(&story.types, usize::from(g.d.types(s)?.0));
            let (kind_from, kind_to) = (kind(*old)?, kind(*new)?);
            let swap = Swap {
                name: (&from, &to),
                kind: (&kind_from, &kind_to),
            };
            if sun {
                swap.apply(&mut lines[1 + j], true, true);
                swap.apply(&mut lines[4 + j], false, true);
                swap.apply(&mut lines[11 + j], true, false);
                lines[14 + j].chars = DOTS.to_vec();
                lines[17 + j].chars = DOTS.to_vec();
            } else {
                let open: &[u16] = &[0x20, 0x28];
                lines[1 + j].chars = [&to, open, &kind_to, &[0x29, 0]].concat();
                lines[4 + j].chars = DOTS.to_vec();
                swap.apply(&mut lines[7 + j], false, true);
                lines[14 + j].chars = [&to[..], &[0]].concat();
            }
        }
        let data = text::pack(&lines);
        if story.file.room(file).is_some_and(|room| data.len() <= room) {
            story.file.patch(&mut cart.disk, file, data)?;
            done += 1;
        }
    }
    run.note(format!(
        "Écran de choix des starters : noms et types changés ({done} langues sur {}), modèles 3D d'origine",
        g.stories.len()
    ));
    Ok(())
}
