use super::data::{in_bank, pointer, Pockets, BANK};
use super::rom::Rom2;
use crate::bytes::{clip, only, part, put, put8, u16_at, u8_at};
use crate::error::Res;
use crate::items::{gift_note, mix, mix_where, other, renew_shops};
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
const MASTER_BALL: u8 = 1;
const APRICORN_BALLS: &[u8] = &[157, 159, 160, 161, 164, 165, 166];
const CHECK_ITEM: u8 = 0x21;
const IF_FALSE: u8 = 0x08;
const IF_TRUE: u8 = 0x09;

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
        let all: Vec<u8> = lists.iter().flatten().copied().collect();
        let mixed = mix_where(&mut run.picker, &all, free);
        for (slot, value) in lists.iter_mut().flatten().zip(mixed) {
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
    let old: Vec<Vec<u8>> = marts.iter().map(|m| m.1.clone()).collect();
    renew_shops(&mut run.picker, &old, &mut lists, free, &pool)?;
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
        r[0] < 100
            && r[1] < 100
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
        if r[0] > 100 || r[1] > 100 || r[2] > 8 || !(BANK..2 * BANK).contains(&place) {
            return None;
        }
        out.push((r[2], at / BANK * BANK + place - BANK + 2));
    }
    let (people, _) = rows(next, 13)?;
    let person = |r: &[u8; 13]| r[0] != 0 && r[1] >= 4 && r[2] >= 4;
    let people = people.as_chunks::<13>().0;
    let real = !warps.is_empty() || !people.is_empty() && people.iter().all(person);
    (people.len() <= 16 && real).then_some(out)
}

fn hidden_items(rom: &[u8]) -> Vec<usize> {
    let mut out = IndexSet::new();
    for at in BANK..rom.len().saturating_sub(300) {
        let head = &rom[at..at + 3];
        if head[..2] != [0, 0] || head[2] > 0x28 {
            continue;
        }
        for (kind, place) in signs(rom, at).into_iter().flatten() {
            let item = rom.get(place).copied().unwrap_or(0);
            let flag = rom.get(place - 1).copied().unwrap_or(0xFF);
            if kind == HIDDEN && (1..=LAST_ITEM).contains(&item) && (head[2] > 0 || flag < 8) {
                out.insert(place);
            }
        }
    }
    out.into_iter().collect()
}

fn gift_sites(rom: &[u8], give: u8) -> Vec<usize> {
    let branch = |r: &[u8]| (0x40..0x80).contains(&r[2]);
    let checks = rom
        .windows(5)
        .filter(|r| r[0] == CHECK_ITEM && matches!(r[2], IF_FALSE | IF_TRUE) && branch(&r[2..]));
    let asked: BTreeSet<u8> = checks.map(|r| r[1]).collect();
    let gives = rom.windows(6).enumerate().filter(|(_, r)| {
        r[0] == give && (1..=99).contains(&r[2]) && r[3] == IF_FALSE && branch(&r[3..])
    });
    let gives = gives.filter(|(_, r)| (1..=LAST_ITEM).contains(&r[1]) && !asked.contains(&r[1]));
    gives.map(|(at, _)| at + 1).collect()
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
            new = mix_where(&mut run.picker, &old, |i| !fixed(i));
        } else {
            for slot in new.iter_mut().filter(|i| !fixed(i)) {
                *slot = if machine(slot) {
                    let free = or_first(left.clone(), || tms.clone());
                    let picked = other(&mut run.picker, &free, *slot)?;
                    left.retain(|t| *t != picked);
                    picked
                } else {
                    other(&mut run.picker, &common, *slot)?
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
    let kept = [MASTER_BALL, POKE_BALL];
    let plain =
        |i: u8| !(fixed(&i) || machine(&i) || kept.contains(&i) || APRICORN_BALLS.contains(&i));
    let mut sites = gift_sites(&g.rom, g.ops.give);
    sites.retain(|at| g.rom.get(*at).is_some_and(|i| plain(*i)));
    let old = sites.iter().map(|at| u8_at(&g.rom, *at));
    let old = old.collect::<Res<Vec<u8>>>()?;
    let new = if shuffle {
        mix(&mut run.picker, &old)
    } else {
        let draw = old.iter().map(|i| other(&mut run.picker, &common, *i));
        draw.collect::<Res<_>>()?
    };
    let before = lines.len();
    for ((at, a), b) in sites.into_iter().zip(old).zip(new) {
        put8(&mut g.rom, at, b)?;
        if a != b {
            let [a, b] = [a, b].map(|i| run.base.item(u16::from(i)));
            lines.push(format!("  {a} -> {b} (donné)"));
        }
    }
    gift_note(run, lines.len() - before);
    Ok(lines)
}
