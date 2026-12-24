use super::rom::{place, Rom4};
use crate::bytes::{clip, only, pack16, pack32, put16, u16_at};
use crate::common::{mapped, starter_map};
use crate::error::{refuse, Res, RomError};
use crate::game::Game;
use crate::gen3::rom::to4_type;
use crate::nds::code::{self, Place};
use crate::nds::narc::Narc;
use crate::nds::replace_file;
use crate::nds::text::{Chars, Messages};
use crate::run::Run;

const SPACE: u16 = 478;
const BLOCK: usize = 14;
const TYPES: [&str; 18] = [
    "Normal",
    "Combat",
    "Vol",
    "Poison",
    "Sol",
    "Roche",
    "Insecte",
    "Spectre",
    "Acier",
    "???",
    "Feu",
    "Eau",
    "Plante",
    "Electrik",
    "Psy",
    "Glace",
    "Dragon",
    "Ténèbres",
];
const COMMANDS: [u16; 4] = [0x11, 0x28, 0x29, 0x1C0];

type Map = Vec<(u16, u16)>;

pub fn randomize_starters(g: &mut Rom4, run: &mut Run) -> Res<Option<Map>> {
    if !run.opts.active("starters") {
        return Ok(None);
    }
    let table = |ids: &[u16]| pack32(&ids.iter().map(|s| u32::from(*s)).collect::<Vec<_>>());
    let mut places = Vec::new();
    for overlay in g.p.starter_places {
        let place = place(*overlay);
        if let Some(at) = only(&code::read(&g.rom, place)?, &table(g.starters)) {
            places.push((place, at));
        }
    }
    if places.is_empty() {
        run.note("Starters : NON modifiés (table de l'écran de choix non trouvée)");
        return Ok(None);
    }
    let chosen = if run.opts.is("starters", "custom") {
        let message = "Starters choisis : il faut 3 Pokémon de la 4G (n° 1 à 493)";
        run.custom_starters(g.limits().species, message)?
    } else {
        let basics = run.starter_basics(g, g.starters)?;
        let distinct = run.opts.on("starterTypes");
        run.picker.three_starters(g, &basics, distinct)?
    };
    let map = starter_map(g.starters, &chosen);
    for (place, at) in &places {
        code::set_bytes(&mut g.rom, *place, *at, &table(&chosen))?;
    }
    let sites = replace_in_scripts(g, &map)?;
    let shown = sprites(g, &map)?;
    let texts = write_texts(g, run, &map)?;
    let shown = match (shown, g.is_johto()) {
        (true, _) => "oui",
        (false, true) => "table ARM9",
        (false, false) => "NON",
    };
    let changes: Vec<String> = map.iter().map(|(a, b)| run.change(*a, *b)).collect();
    run.note(format!(
        "Starters : {} ({} table(s) de l'écran de choix, {sites} comparaisons de script, images de l'écran : {shown}, {texts} texte(s) de l'écran)",
        changes.join(", "),
        places.len()
    ));
    Ok(Some(map))
}

fn replace_in_scripts(g: &mut Rom4, map: &Map) -> Res<usize> {
    let mut sites = 0;
    for (start, file) in g.script_files()? {
        for o in 4..file.len().saturating_sub(1) {
            if file[o - 1] != 0x80 || !COMMANDS.contains(&u16_at(&file, o - 4)?) {
                continue;
            }
            if let Some(new) = mapped(map, u16_at(&file, o)?) {
                put16(&mut g.rom, start + o, new)?;
                sites += 1;
            }
        }
    }
    Ok(sites)
}

fn sprite_block(x: u16, s: u16) -> Res<Vec<u8>> {
    let far = i32::from(s) - 4 * i32::from(x);
    let (load, add, last) = if s < 256 {
        (0x0092, 0x18A8, 0x2200 | s)
    } else if (x..=x + 255).contains(&s) {
        (0x0090, 0x1940, 0x3200 | (s - x))
    } else if (0..=255).contains(&far) {
        (0x0092, 0x18A8, 0x3200 | far as u16)
    } else if (-255..0).contains(&far) {
        (0x0092, 0x18A8, 0x3A00 | -far as u16)
    } else {
        return refuse(format!("espèce {s} hors de portée"));
    };
    Ok(pack16(&[0x2200 | x, load, add, 0x1C29, last]))
}

fn sprites(g: &mut Rom4, map: &Map) -> Res<bool> {
    let Some(overlay) = g.p.sprite_code.map(Place::Overlay) else {
        return Ok(false);
    };
    let code = code::read(&g.rom, overlay)?;
    let block = |i: usize, s: u16| sprite_block(0x81 + i as u16, s);
    let first = block(0, map.first().ok_or(RomError::Truncated)?.0)?;
    let Some(at) = only(&code, &first) else {
        return Ok(false);
    };
    for (i, (old, _)) in map.iter().enumerate() {
        let here = at + BLOCK * i;
        if clip(&code, here, here + 10) != block(i, *old)? {
            return Ok(false);
        }
    }
    for (i, (_, new)) in map.iter().enumerate() {
        code::set_bytes(&mut g.rom, overlay, at + BLOCK * i, &block(i, *new)?)?;
    }
    Ok(true)
}

fn contains(line: &[u16], word: &[u16]) -> bool {
    !word.is_empty() && line.windows(word.len()).any(|w| w == word)
}

fn replaced(line: &[u16], old: &[u16], new: &[u16], after_space: bool) -> Chars {
    let (mut out, mut at) = (Chars::new(), 0);
    while let Some(c) = line.get(at) {
        let here = !old.is_empty() && line[at..].starts_with(old);
        if here && (!after_space || out.last() == Some(&SPACE)) {
            out.extend(new);
            at += old.len();
        } else {
            out.push(*c);
            at += 1;
        }
    }
    out
}

struct Bank(Vec<Chars>);

impl Bank {
    fn word(&self, s: u16) -> &[u16] {
        let line = self.0.get(usize::from(s));
        line.and_then(|l| l.split_last())
            .map_or(&[], |(_, word)| word)
    }
}

fn write_texts(g: &mut Rom4, run: &Run, map: &Map) -> Res<usize> {
    let (path, bank) = g.p.texts;
    let mut narc = Narc::open(&g.rom, path)?;
    let mut screen = Messages::parse(narc.member(bank)?)?;
    let banks = narc.members.iter().filter_map(|m| Messages::parse(m).ok());
    let big: Vec<Bank> = banks
        .map(|m| Bank(m.lines))
        .filter(|b| b.0.len() >= 494)
        .collect();
    let used = |word: &[u16]| screen.lines.iter().any(|m| contains(m, word));
    let all_used = |b: &Bank| map.iter().all(|(old, _)| used(b.word(*old)));
    let Some(at) = big.iter().position(all_used) else {
        return Ok(0);
    };
    let names = &big[at];
    let describes = |b: &Bank| {
        let apart = |(old, _): &(u16, u16)| !contains(b.word(*old), names.word(*old));
        all_used(b) && map.iter().all(apart)
    };
    let others = big.iter().enumerate().filter(|(i, _)| *i != at);
    let kinds = others.map(|(_, b)| b).find(|b| describes(b));
    let words = TYPES.map(|w| run.res.charmap.encode(w));
    let words: Option<Vec<Chars>> = words.into_iter().collect();
    let words = words.filter(|_| g.is_johto());
    let mut changed = 0;
    for line in &mut screen.lines {
        let Some((old, new)) = map.iter().find(|(old, _)| contains(line, names.word(*old))) else {
            continue;
        };
        let mut text = replaced(line, names.word(*old), names.word(*new), false);
        if let Some(kinds) = kinds {
            text = replaced(&text, kinds.word(*old), kinds.word(*new), false);
        }
        let first = match old {
            152 => 12,
            155 => 10,
            _ => 11,
        };
        if let Some(words) = &words {
            let kind = usize::from(to4_type(g.types(*new)?.0));
            let new = words.get(kind).ok_or(RomError::Truncated)?;
            text = replaced(&text, &words[first], new, true);
        }
        if text != *line {
            *line = text;
            changed += 1;
        }
    }
    if changed > 0 {
        narc.set(bank, screen.pack())?;
        replace_file(&mut g.rom, path, &narc.pack())?;
    }
    Ok(changed)
}
