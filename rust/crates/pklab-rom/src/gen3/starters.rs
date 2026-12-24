use super::rom::{Family3, Rom3, LAST_SPECIES};
use crate::bytes::{clip, find_all, find_from, only, pack16, put, u16_at, u8_at};
use crate::common::{mapped, starter_map};
use crate::error::Res;
use crate::game::Game;
use crate::gba::encode;
use crate::run::Run;
use crate::tables::gen3::{FIXED_DAMAGE3, TYPE_WORDS3};

type Starters = Vec<(u16, u16)>;

fn lab_sites(g: &Rom3) -> Res<Vec<(usize, usize)>> {
    let mut out = Vec::new();
    for n in 0..3 {
        let mut hits = find_all(&g.rom, &[0x16, 0x01, 0x40, n, 0, 0x16, 0x02, 0x40]);
        hits.retain(|o| {
            let is = |at: usize, wanted: &[u8]| clip(&g.rom, o + at, o + at + 3) == wanted;
            let word = |at: usize| u16_at(&g.rom, o + at).unwrap_or(0);
            let mut pair = [word(8), word(13)];
            pair.sort_unstable();
            is(10, &[0x16, 0x03, 0x40])
                && is(15, &[0x16, 0x04, 0x40])
                && matches!(pair, [1, 4] | [4, 7] | [1, 7])
        });
        let [at] = hits[..] else {
            return Ok(Vec::new());
        };
        out.push((at + 8, at + 13));
    }
    Ok(out)
}

fn attacks_early(g: &Rom3, s: u16) -> Res<bool> {
    for (m, level) in g.learnset(s)? {
        if level <= 5 && (FIXED_DAMAGE3.contains(&m) || g.move_data(m)?.power > 1) {
            return Ok(true);
        }
    }
    Ok(false)
}

fn choose(g: &Rom3, run: &mut Run) -> Res<Vec<u16>> {
    if run.opts.is("starters", "custom") {
        let message = "Starters choisis : il faut 3 Pokémon de la 3G (n° 1 à 386)";
        return run.custom_starters(LAST_SPECIES, message);
    }
    let mut basics = run.starter_basics(g, g.t.starters)?;
    let mut fighters = Vec::new();
    for s in &basics {
        if attacks_early(g, *s)? {
            fighters.push(*s);
        }
    }
    if fighters.len() >= 3 {
        basics = fighters;
    }
    let distinct = run.opts.on("starterTypes");
    run.picker.three_starters(g, &basics, distinct)
}

pub fn randomize_starters(g: &mut Rom3, run: &mut Run) -> Res<Option<Starters>> {
    if !run.opts.active("starters") {
        return Ok(None);
    }
    let old = g.t.starters;
    let place = if g.family == Family3::FireLeaf {
        let sites = lab_sites(g)?;
        let shown = sites.iter().map(|(a, _)| g.species_at(*a));
        if shown.collect::<Res<Vec<u16>>>()? != old {
            run.note("Starters : NON modifiés (script du labo non trouvé)");
            return Ok(None);
        }
        let map = starter_map(old, &choose(g, run)?);
        for at in sites.into_iter().flat_map(|(a, b)| [a, b]) {
            let before = g.species_at(at)?;
            g.put_species(at, mapped(&map, before).unwrap_or(before))?;
        }
        (map, "script du labo (joueur + rival)")
    } else {
        let row = |g: &Rom3, list: &[u16]| -> Res<Vec<u8>> {
            let ids = list.iter().map(|s| g.dex.internal(*s));
            Ok(pack16(&ids.collect::<Res<Vec<u16>>>()?))
        };
        let Some(at) = only(&g.rom, &row(g, old)?) else {
            run.note("Starters : NON modifiés (table non trouvée)");
            return Ok(None);
        };
        let chosen = choose(g, run)?;
        let new = row(g, &chosen)?;
        put(&mut g.rom, at, &new)?;
        let place = "table du sac du Prof. (image, cri, Pokémon donné)";
        (starter_map(old, &chosen), place)
    };
    let (map, place) = place;
    let names: Vec<String> = map.iter().map(|(o, n)| run.change(*o, *n)).collect();
    run.note(format!("Starters : {} ({place})", names.join(", ")));
    Ok(Some(map))
}

fn name_table(g: &Rom3) -> Res<Option<usize>> {
    let mut pikachu = encode("PIKACHU");
    pikachu.push(0xFF);
    let back = 11 * usize::from(g.dex.internal(25)?);
    let first = 11 * usize::from(g.dex.internal(1)?);
    for hit in find_all(&g.rom, &pikachu) {
        let Some(at) = hit.checked_sub(back).filter(|at| *at > 0) else {
            continue;
        };
        let before = u8_at(&g.rom, at + first - 1)?;
        if u8_at(&g.rom, at + first)? != 0xFF && matches!(before, 0xFF | 0) {
            return Ok(Some(at));
        }
    }
    Ok(None)
}

fn new_line(g: &Rom3, line: &[u8], old: &[u8], name: &[u8], new: u16) -> Res<Option<Vec<u8>>> {
    let (mark, ask) = (encode("POKéMON "), encode("?"));
    let Some(at) = find_all(line, &mark).pop() else {
        return Ok(None);
    };
    if !line.ends_with(&ask) {
        return Ok(None);
    }
    let middle = clip(line, old.len(), at + mark.len());
    let kind = usize::from(g.raw_type(new)?);
    let word = encode(TYPE_WORDS3.get(kind).copied().unwrap_or(""));
    let mut text = [name, middle, &word, &ask].concat();
    if text.len() > line.len() {
        let short = middle.split_last().map_or(middle, |(_, rest)| rest);
        text = [name, short, &ask].concat();
    }
    if text.len() > line.len() {
        return Ok(None);
    }
    text.resize(line.len() + 1, 0xFF);
    Ok(Some(text))
}

pub fn write_text(g: &mut Rom3, run: &mut Run, starters: &[(u16, u16)]) -> Res<()> {
    if g.family != Family3::FireLeaf {
        return Ok(());
    }
    let mut done = 0;
    if let Some(table) = name_table(g)? {
        for (old, new) in starters {
            let name = |s: u16| -> Res<Vec<u8>> {
                let at = table + 11 * usize::from(g.dex.internal(s)?);
                let text = clip(&g.rom, at, at + 11).iter().copied();
                Ok(text.take_while(|b| *b != 0xFF).collect())
            };
            let (before, after) = (name(*old)?, name(*new)?);
            let wanted = [&[0xFF][..], &before, &encode("?")].concat();
            let Some(start) = only(&g.rom, &wanted).map(|at| at + 1) else {
                continue;
            };
            let end = find_from(&g.rom, &[0xFF], start).unwrap_or(g.rom.len() - 1);
            let line = clip(&g.rom, start, end);
            if let Some(text) = new_line(g, line, &before, &after, *new)? {
                put(&mut g.rom, start, &text)?;
                done += 1;
            }
        }
    }
    run.note(if done > 0 {
        format!("Texte du Prof. Chen : nom et type des nouveaux starters ({done}/3 répliques)")
    } else {
        "Texte du Prof. Chen : NON modifié (répliques introuvables)".into()
    });
    Ok(())
}
