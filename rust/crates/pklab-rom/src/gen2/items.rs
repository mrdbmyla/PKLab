use super::data::{in_bank, pointer, Pockets, BANK};
use super::rom::Rom2;
use crate::bytes::{clip, only, part, put, put8, u16_at, u8_at};
use crate::error::Res;
use crate::py::or_first;
use crate::run::Run;
use crate::tables::gen2::MART_SIG;
use indexmap::IndexSet;
use std::collections::BTreeSet;

const POKE_BALL: u8 = 5;
const BALL_SPRITE: u8 = 0x54;
const HIDDEN: u8 = 7;
const LAST_ITEM: u8 = 0xF9;
const FIRST_HM: u8 = 0xF3;

type Mart = (usize, Vec<u8>);

fn mart(rom: &[u8], bank: usize, at: usize) -> Option<Mart> {
    let start = pointer(rom, bank, at).ok()??;
    let count = usize::from(*rom.get(start)?);
    let raw = part(rom, start + 1, count + 1).ok()?;
    let (end, items) = raw.split_last()?;
    let fits = (1..=20).contains(&count) && *end == 0xFF;
    let fits = fits && items.iter().all(|i| (1..=LAST_ITEM).contains(i));
    fits.then(|| (start + 1, items.to_vec()))
}

fn marts(rom: &[u8]) -> Vec<Mart> {
    let Some(first) = only(rom, MART_SIG) else {
        return Vec::new();
    };
    let bank = first / BANK;
    let zone = clip(rom, bank * BANK, (bank + 1) * BANK);
    let mut best = Vec::new();
    for at in memchr::memmem::find_iter(zone, &in_bank(first)) {
        let places = (0..).map(|i| mart(rom, bank, bank * BANK + at + 2 * i));
        let found: Vec<Mart> = places.map_while(|m| m).collect();
        if found.len() > best.len() {
            best = found;
        }
    }
    best
}

pub fn randomize_shops(g: &mut Rom2, run: &mut Run) -> Res<()> {
    if !run.opts.active("shops") {
        return Ok(());
    }
    let marts = marts(&g.rom);
    if marts.is_empty() {
        run.note("Magasins : NON modifiés (table introuvable)");
        return Ok(());
    }
    let pockets = Pockets::read_or_none(&g.rom);
    let free = |i: &u8| *i != POKE_BALL && !matches!(pockets.of(*i), Pockets::KEY | Pockets::TM);
    let mut lists: Vec<Vec<u8>> = marts.iter().map(|m| m.1.clone()).collect();
    let sold: BTreeSet<u8> = lists
        .iter()
        .flatten()
        .copied()
        .filter(|i| free(i))
        .collect();
    let pool: Vec<u8> = sold.into_iter().collect();
    let shuffle = run.opts.is("shops", "shuffle");
    if shuffle {
        let all = lists.iter().flatten().copied();
        let mut values: Vec<u8> = all.filter(|i| free(i)).collect();
        run.picker.rng.shuffle(&mut values);
        let slots = lists.iter_mut().flatten().filter(|i| free(i));
        for (slot, value) in slots.zip(values) {
            *slot = value;
        }
    } else {
        for slot in lists.iter_mut().flatten().filter(|i| free(i)) {
            *slot = run.picker.one(&pool)?;
        }
    }
    for list in &mut lists {
        for k in 0..list.len() {
            if list[..k].contains(&list[k]) && free(&list[k]) {
                let fresh = pool.iter().copied().filter(|i| !list.contains(i));
                let fresh: Vec<u8> = fresh.collect();
                if !fresh.is_empty() {
                    list[k] = run.picker.one(&fresh)?;
                }
            }
        }
    }
    let mut changed = 0;
    for ((at, old), new) in marts.iter().zip(&lists) {
        changed += old.iter().zip(new).filter(|(a, b)| a != b).count();
        put(&mut g.rom, *at, new)?;
    }
    run.note(format!(
        "Magasins : {} boutiques, {changed} objets changés (CT/CS, objets rares et Poké Ball de base gardés) - {}",
        lists.len(),
        if shuffle { "mélangés" } else { "parmi les objets vendus dans le jeu" }
    ));
    Ok(())
}

fn ground_items(rom: &[u8]) -> Vec<usize> {
    let mut out = IndexSet::new();
    for at in 0x1_0000..rom.len().saturating_sub(13) {
        let raw = &rom[at..at + 11];
        let fits = raw[0] == BALL_SPRITE
            && raw[3] == 1
            && raw[7] & 0x0F == 1
            && raw[1] >= 4
            && raw[2] >= 4;
        if !fits {
            continue;
        }
        let Ok(Some(place)) = pointer(rom, at / BANK, at + 9) else {
            continue;
        };
        let real = part(rom, place, 2)
            .is_ok_and(|b| (1..=LAST_ITEM).contains(&b[0]) && (1..=99).contains(&b[1]));
        if real {
            out.insert(place);
        }
    }
    out.into_iter().collect()
}

fn signs(rom: &[u8], at: usize) -> Option<Vec<(u8, usize)>> {
    let rows = |at: usize, size: usize| -> Option<(&[u8], usize)> {
        let count = usize::from(*rom.get(at)?);
        let raw = part(rom, at + 1, count * size).ok()?;
        Some((raw, at + 1 + count * size))
    };
    let (warps, next) = rows(at + 2, 5)?;
    let warp = |r: &[u8; 5]| {
        r[0] < 80
            && r[1] < 80
            && (1..=30).contains(&r[2])
            && (1..=26).contains(&r[3])
            && (1..=100).contains(&r[4])
    };
    if !warps.as_chunks::<5>().0.iter().all(warp) || *rom.get(next)? > 30 {
        return None;
    }
    let next = rows(next, 8)?.1;
    if *rom.get(next)? > 40 {
        return None;
    }
    let (raw, next) = rows(next, 5)?;
    let mut out = Vec::new();
    for r in raw.as_chunks::<5>().0 {
        let place = usize::from(u16_at(r, 3).ok()?);
        if r[0] > 80 || r[1] > 80 || r[2] > 8 || !(BANK..2 * BANK).contains(&place) {
            return None;
        }
        out.push((r[2], at / BANK * BANK + place - BANK + 2));
    }
    (*rom.get(next)? <= 16).then_some(out)
}

fn hidden_items(rom: &[u8]) -> Vec<usize> {
    let mut out = IndexSet::new();
    for at in BANK..rom.len().saturating_sub(300) {
        let head = &rom[at..at + 3];
        if head[..2] != [0, 0] || !(1..=0x28).contains(&head[2]) {
            continue;
        }
        for (kind, place) in signs(rom, at).into_iter().flatten() {
            let item = rom.get(place).copied().unwrap_or(0);
            if kind == HIDDEN && (1..=LAST_ITEM).contains(&item) {
                out.insert(place);
            }
        }
    }
    out.into_iter().collect()
}

pub fn randomize_field(g: &mut Rom2, run: &mut Run) -> Res<Vec<String>> {
    let mut lines = Vec::new();
    if !run.opts.active("fieldItems") {
        return Ok(lines);
    }
    let (ground, hidden) = (ground_items(&g.rom), hidden_items(&g.rom));
    if ground.is_empty() {
        run.note("Objets au sol : NON modifiés (objets introuvables)");
        return Ok(lines);
    }
    let pockets = Pockets::read_or_none(&g.rom);
    let fixed = |i: &u8| pockets.of(*i) == Pockets::KEY || *i >= FIRST_HM;
    let machine = |i: &u8| pockets.of(*i) == Pockets::TM;
    let every = ground.iter().chain(&hidden).map(|at| u8_at(&g.rom, *at));
    let every = every.collect::<Res<Vec<u8>>>()?;
    let known = pockets
        .known()
        .filter(|(i, p)| *p == Pockets::TM && *i < FIRST_HM);
    let tms: Vec<u8> = known.map(|(i, _)| i).collect();
    let mut left: Vec<u8> = tms.iter().copied().filter(|t| !every.contains(t)).collect();
    let sold = marts(&g.rom).into_iter().flat_map(|m| m.1);
    let common = every.iter().copied().chain(sold);
    let common: BTreeSet<u8> = common.filter(|i| !fixed(i) && !machine(i)).collect();
    let common: Vec<u8> = common.into_iter().collect();
    let shuffle = run.opts.is("fieldItems", "shuffle");
    for (label, sites) in [("Objets au sol", ground), ("Objets cachés", hidden)] {
        if sites.is_empty() {
            run.note(format!("{label} : NON modifiés (objets introuvables)"));
            continue;
        }
        let old = sites.iter().map(|at| u8_at(&g.rom, *at));
        let old = old.collect::<Res<Vec<u8>>>()?;
        let mut new = old.clone();
        if shuffle {
            let mut values: Vec<u8> = old.iter().copied().filter(|i| !fixed(i)).collect();
            run.picker.rng.shuffle(&mut values);
            let slots = new.iter_mut().filter(|i| !fixed(i));
            for (slot, value) in slots.zip(values) {
                *slot = value;
            }
        } else {
            for slot in new.iter_mut().filter(|i| !fixed(i)) {
                *slot = if machine(slot) {
                    let picked = run.picker.one(&or_first(left.clone(), || tms.clone()))?;
                    left.retain(|t| *t != picked);
                    picked
                } else {
                    run.picker.one(&common)?
                };
            }
        }
        let how = if shuffle {
            "mélangés"
        } else {
            "aléatoires (CT -> CT)"
        };
        run.note(format!(
            "{label} : {} objets {how}, objets rares gardés",
            sites.len()
        ));
        for ((at, a), b) in sites.iter().zip(old).zip(new) {
            put8(&mut g.rom, *at, b)?;
            if a != b {
                let [a, b] = [a, b].map(|i| run.base.item(u16::from(i)));
                lines.push(format!("  {a} -> {b}"));
            }
        }
    }
    Ok(lines)
}
