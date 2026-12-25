use super::rom::Rom4;
use crate::bytes::{clip, count, find, find_all, part, put16, put_words, u16_at, words_at};
use crate::error::Res;
use crate::items::{gift_note, mix, mix_where, other, renew_shops};
use crate::nds::code::{self, Place};
use crate::run::Run;
use std::collections::{BTreeMap, BTreeSet, HashSet};

const TM_ITEMS: std::ops::Range<u16> = 328..420;
const MAIL: std::ops::Range<u16> = 135..149;
const FIRST_HM: u16 = 420;
const BERRIES: std::ops::Range<u16> = 149..213;
const MASTER_BALL: u16 = 1;
const POKE_BALL: u16 = 4;
const PRIZE_COUNTER: usize = 8;
const END: [u8; 2] = [0xFF, 0xFF];

fn ground_items(g: &Rom4) -> Res<Vec<usize>> {
    let op = if g.is_johto() { 0x29 } else { 0x28 };
    let mut best = Vec::new();
    for (start, file) in g.script_files()? {
        let fits = |o: &usize| {
            clip(&file, o + 6, o + 10) == [op, 0, 9, 0x80]
                && u16_at(&file, o + 4).is_ok_and(|i| (1..=536).contains(&i))
        };
        let hits = find_all(&file, &[op, 0, 8, 0x80]).into_iter().filter(fits);
        let hits: Vec<usize> = hits.map(|o| start + o + 4).collect();
        if hits.len() > best.len() {
            best = hits;
        }
    }
    Ok(if best.len() >= 200 { best } else { Vec::new() })
}

fn hidden_items(code: &[u8], wanted: usize) -> Option<usize> {
    let mut found = Vec::new();
    for phase in 0..4 {
        let rows = (code.len() / 2).saturating_sub(phase) / 4;
        let words = words_at(code, 2 * phase, 4 * rows).ok()?;
        let rows: Vec<&[u16]> = words.chunks(4).collect();
        let fits =
            |r: &&[u16]| (1..=467).contains(&r[0]) && r[1] < 0x400 && r[2] == 0 && r[3] < 1024;
        let mut at = 0;
        for run in rows.split(|r| !fits(r)) {
            let distinct = |w: &[&[u16]]| {
                let mut seen = HashSet::new();
                w.iter().all(|r| seen.insert(r[3]))
            };
            if let Some(first) = run.windows(wanted.max(1)).position(distinct) {
                found.push(2 * phase + 8 * (at + first));
            }
            at += run.len() + 1;
        }
    }
    match found[..] {
        [at] => Some(at),
        _ => None,
    }
}

fn common(items: &[u16]) -> Vec<u16> {
    let plain = |i: &u16| !TM_ITEMS.contains(i) && *i < FIRST_HM;
    let items: BTreeSet<u16> = items.iter().copied().filter(plain).collect();
    items.into_iter().collect()
}

fn redraw(run: &mut Run, items: &mut [u16]) -> Res<()> {
    if run.opts.is("fieldItems", "shuffle") {
        let mixed = mix_where(&mut run.picker, items, |i| *i < FIRST_HM);
        items.copy_from_slice(&mixed);
        return Ok(());
    }
    let machines: Vec<u16> = TM_ITEMS.collect();
    let common = common(items);
    for item in items.iter_mut().filter(|i| **i < FIRST_HM) {
        let tm = TM_ITEMS.contains(item);
        *item = other(&mut run.picker, if tm { &machines } else { &common }, *item)?;
    }
    Ok(())
}

fn gifts(g: &Rom4) -> Res<Vec<(usize, u16)>> {
    let (op, room, take, check) = if g.is_johto() {
        (0x29, 0x7F, 0x7E, 0x80)
    } else {
        (0x28, 0x7D, 0x7C, 0x7E)
    };
    let (mut asked, mut found) = (HashSet::new(), Vec::new());
    for (start, file) in g.script_files()? {
        for r in file.windows(4) {
            if r[1] == 0 && (r[0] == take || r[0] == check) {
                asked.insert(u16::from_le_bytes([r[2], r[3]]));
            }
        }
        let mut here = Vec::new();
        for o in find_all(&file, &[op, 0, 4, 0x80]) {
            let given = clip(&file, o + 6, o + 10) == [op, 0, 5, 0x80]
                && clip(&file, o + 12, o + 18) == [room, 0, 4, 0x80, 5, 0x80];
            if given && (1..=99).contains(&u16_at(&file, o + 10)?) {
                here.push((start + o + 4, u16_at(&file, o + 4)?));
            }
        }
        if here.len() < PRIZE_COUNTER {
            found.extend(here);
        }
    }
    let kept = |i: &u16| {
        !(1..TM_ITEMS.start).contains(i)
            || MAIL.contains(i)
            || BERRIES.contains(i)
            || matches!(*i, MASTER_BALL | POKE_BALL)
            || asked.contains(i)
    };
    found.retain(|(_, item)| !kept(item));
    Ok(found)
}

fn randomize_gifts(g: &mut Rom4, run: &mut Run, pool: &[u16]) -> Res<()> {
    let sites = gifts(g)?;
    let old: Vec<u16> = sites.iter().map(|(_, item)| *item).collect();
    let new = if run.opts.is("fieldItems", "shuffle") {
        mix(&mut run.picker, &old)
    } else {
        let draw = old.iter().map(|i| other(&mut run.picker, pool, *i));
        draw.collect::<Res<_>>()?
    };
    for ((at, _), item) in sites.iter().zip(&new) {
        put16(&mut g.rom, *at, *item)?;
    }
    gift_note(run, old.iter().zip(&new).filter(|(a, b)| a != b).count());
    Ok(())
}

pub fn randomize_field_items(g: &mut Rom4, run: &mut Run) -> Res<()> {
    let ground = ground_items(g)?;
    let code = code::read(&g.rom, Place::Arm9)?;
    let hidden = hidden_items(&code, g.p.hidden);
    let shuffle = run.opts.is("fieldItems", "shuffle");
    let mut pool = Vec::new();
    if ground.is_empty() {
        run.note("Pas encore disponible pour ce jeu (ignoré) : objets au sol");
    } else {
        let items = ground.iter().map(|at| u16_at(&g.rom, *at));
        let mut items = items.collect::<Res<Vec<u16>>>()?;
        pool = common(&items);
        redraw(run, &mut items)?;
        for (at, item) in ground.iter().zip(items) {
            put16(&mut g.rom, *at, item)?;
        }
        let how = if shuffle {
            "mélangés"
        } else {
            "aléatoires (parmi les objets au sol du jeu ; les CT restent des CT)"
        };
        run.note(format!("Objets au sol : {} {how}", ground.len()));
    }
    if let Some(at) = hidden {
        let places: Vec<usize> = (0..g.p.hidden).map(|k| at + 8 * k).collect();
        let items = places.iter().map(|o| u16_at(&code, *o));
        let mut items = items.collect::<Res<Vec<u16>>>()?;
        redraw(run, &mut items)?;
        let mut raw = part(&code, at, 8 * places.len() - 6)?.to_vec();
        for (k, item) in items.into_iter().enumerate() {
            put16(&mut raw, 8 * k, item)?;
        }
        code::set_bytes(&mut g.rom, Place::Arm9, at, &raw)?;
        let how = if shuffle {
            "mélangés"
        } else {
            "aléatoires (les CT restent des CT)"
        };
        run.note(format!("Objets cachés : {} {how}", places.len()));
    }
    randomize_gifts(g, run, &pool)
}

type Shop = (usize, Vec<u16>);

fn shops(g: &Rom4, code: &[u8]) -> Option<Vec<Shop>> {
    let first = g.p.shop_first.iter();
    let first: Vec<u8> = first
        .flat_map(|l| [crate::bytes::pack16(l), END.to_vec()].concat())
        .collect();
    let mut at = find(code, &first).filter(|_| count(code, &first) == 1)?;
    let mut out = Vec::new();
    while out.len() < g.p.shop_count {
        let word = |o: usize| part(code, o, 2).ok();
        if word(at)? == [0, 0] && word(at + 2) != Some(&END) {
            at += 2;
            continue;
        }
        let mut end = at;
        while word(end)? != END {
            if end - at >= 64 {
                return None;
            }
            end += 2;
        }
        out.push((at, words_at(code, at, (end - at) / 2).ok()?));
        at = end + 2;
    }
    Some(out)
}

pub fn randomize_shops(g: &mut Rom4, run: &mut Run) -> Res<()> {
    let code = code::read(&g.rom, Place::Arm9)?;
    let Some(shops) = shops(g, &code).filter(|s| !s.is_empty()) else {
        run.note("Pas encore disponible pour ce jeu (ignoré) : magasins");
        return Ok(());
    };
    let free = |i: &u16| !TM_ITEMS.contains(i) && *i < FIRST_HM && *i != POKE_BALL;
    let main =
        g.p.shops
            .iter()
            .filter_map(|i| Some((*i, shops.get(*i)?.1.clone())));
    let mut lists: BTreeMap<usize, Vec<u16>> = main.collect();
    let sold = lists.values().flatten().copied();
    let pool: BTreeSet<u16> = sold.filter(|i| free(i) && !MAIL.contains(i)).collect();
    let shuffle = run.opts.is("shops", "shuffle");
    if shuffle {
        let all: Vec<u16> = lists.values().flatten().copied().collect();
        let mixed = mix_where(&mut run.picker, &all, free);
        for (slot, value) in lists.values_mut().flatten().zip(mixed) {
            *slot = value;
        }
    }
    for list in lists.values_mut() {
        for k in 0..list.len() {
            let item = list[k];
            if !free(&item) || shuffle && !list[..k].contains(&item) {
                continue;
            }
            let fresh = pool.iter().copied().filter(|x| !list.contains(x));
            let fresh: Vec<u16> = fresh.collect();
            if !fresh.is_empty() {
                list[k] = run.picker.one(&fresh)?;
            }
        }
    }
    let old: Vec<Vec<u16>> = lists.keys().map(|i| shops[*i].1.clone()).collect();
    let mut fresh: Vec<Vec<u16>> = lists.values().cloned().collect();
    let pool: Vec<u16> = pool.into_iter().collect();
    renew_shops(&mut run.picker, &old, &mut fresh, free, &pool)?;
    for (slot, list) in lists.values_mut().zip(fresh) {
        *slot = list;
    }
    let first = shops.first().map_or(0, |s| s.0);
    let end = shops.last().map_or(0, |s| s.0 + 2 * s.1.len());
    let mut raw = clip(&code, first, end).to_vec();
    let mut changed = 0;
    for (i, list) in &lists {
        let (at, old) = &shops[*i];
        changed += old.iter().zip(list).filter(|(a, b)| a != b).count();
        put_words(&mut raw, at - first, list)?;
    }
    code::set_bytes(&mut g.rom, Place::Arm9, first, &raw)?;
    run.note(format!(
        "Magasins : {} boutiques du jeu, {changed} objets changés (CT et Poké Ball de base gardés) - {}",
        g.p.shops.len(),
        if shuffle {
            "mélangés"
        } else {
            "parmi les objets vendus dans le jeu"
        }
    ));
    Ok(())
}
