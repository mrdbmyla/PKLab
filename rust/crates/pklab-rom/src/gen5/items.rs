use super::events::{read_words, write_words};
use super::rom::Rom5;
use crate::bytes::{part, put_words, words, words_at};
use crate::error::{Res, RomError};
use crate::nds::code::{self, Place};
use crate::nds::narc::Narc;
use crate::nds::replace_file;
use crate::run::Run;
use crate::tables::gen5::{FIELD_ITEM_POOL, HM_ITEMS, SHOP5_BW_SETS, SHOP5_BW_SIZES, TM_ITEMS};
use std::collections::BTreeSet;

const SHOPS_BW: Place = Place::Overlay(21);
const SHOPS_B2W2: &str = "a/2/8/2";

type Marks<'a> = &'a [(usize, [u8; 4])];

fn sites(g: &Rom5, file: usize, marks: Marks, tail: usize, checked: bool) -> Vec<usize> {
    let Some(script) = g.scripts.get(file) else {
        return Vec::new();
    };
    let fits = |o: &usize| {
        marks.iter().all(|(at, mark)| script.is(o + at, mark))
            && (!checked || (1..=638).contains(&script.word(o + 4)))
    };
    let found = script.places(0, tail).filter(fits);
    let out: Vec<usize> = found.map(|o| script.start + o + 4).collect();
    if out.len() > 100 {
        out
    } else {
        Vec::new()
    }
}

fn new_items(run: &mut Run, old: &[u16]) -> Res<Vec<u16>> {
    if run.opts.is("fieldItems", "shuffle") {
        let movable: Vec<usize> = (0..old.len())
            .filter(|i| !HM_ITEMS.contains(&old[*i]))
            .collect();
        let mut values: Vec<u16> = movable.iter().map(|i| old[*i]).collect();
        run.picker.rng.shuffle(&mut values);
        let mut new = old.to_vec();
        for (i, value) in movable.into_iter().zip(values) {
            new[i] = value;
        }
        return Ok(new);
    }
    let mut tms: Vec<u16> = TM_ITEMS
        .iter()
        .copied()
        .filter(|t| !old.contains(t))
        .collect();
    old.iter()
        .map(|item| {
            if HM_ITEMS.contains(item) || !(1..=638).contains(item) {
                return Ok(*item);
            }
            if !TM_ITEMS.contains(item) {
                return run.picker.one(FIELD_ITEM_POOL);
            }
            let picked = run
                .picker
                .one(if tms.is_empty() { TM_ITEMS } else { &tms })?;
            tms.retain(|t| *t != picked);
            Ok(picked)
        })
        .collect()
}

pub fn randomize_field_items(g: &mut Rom5, run: &mut Run) -> Res<Vec<String>> {
    let mut lines = Vec::new();
    if !run.opts.active("fieldItems") {
        return Ok(lines);
    }
    let script = g.p.item_script;
    let shown = [(0, [0x28, 0, 0x0C, 0x80]), (6, [0x28, 0, 0x0D, 0x80])];
    let hidden = [
        (0, [0x2A, 0, 0, 0x80]),
        (6, [0x2A, 0, 1, 0x80]),
        (12, [0x2A, 0, 2, 0x80]),
    ];
    let ground = sites(g, script, &shown, 12, false);
    if ground.is_empty() {
        run.note("Objets au sol : NON modifiés (script des objets introuvable)");
        return Ok(lines);
    }
    let buried = sites(g, script + 1, &hidden, 16, true);
    for (label, group) in [("Objets au sol", ground), ("Objets cachés", buried)] {
        if group.is_empty() {
            continue;
        }
        let old = read_words(&g.rom, &group)?;
        let new = new_items(run, &old)?;
        write_words(&mut g.rom, &group, &new)?;
        let how = if run.opts.is("fieldItems", "shuffle") {
            "mélangés"
        } else {
            "aléatoires (CT -> CT)"
        };
        run.note(format!("{label} : {} objets {how}", group.len()));
        for (a, b) in old.iter().zip(&new).filter(|(a, b)| a != b) {
            lines.push(format!("  {} -> {}", run.base.item(*a), run.base.item(*b)));
        }
    }
    Ok(lines)
}

enum Shops {
    Code {
        at: usize,
        raw: Vec<u8>,
        places: &'static [usize],
    },
    File(Narc),
}

fn sane(lists: &[Vec<u16>]) -> bool {
    lists.iter().flatten().all(|x| (1..700).contains(x))
        && lists.first().is_some_and(|l| l[..] == [4, 17])
}

fn shop_lists(g: &Rom5) -> Res<Option<(Vec<Vec<u16>>, Shops)>> {
    if g.is_sequel() {
        let narc = Narc::open(&g.rom, SHOPS_B2W2)?;
        let lists: Vec<Vec<u16>> = narc.members.iter().take(32).map(|m| words(m)).collect();
        return Ok(sane(&lists).then_some((lists, Shops::File(narc))));
    }
    let code = code::read(&g.rom, SHOPS_BW)?;
    let last = SHOP5_BW_SIZES.last().copied().unwrap_or(0);
    for places in SHOP5_BW_SETS {
        let (Some(first), Some(end)) = (places.first(), places.last()) else {
            continue;
        };
        let end = end + 2 * last;
        if end > code.len() {
            continue;
        }
        let lists = places
            .iter()
            .zip(SHOP5_BW_SIZES)
            .map(|(at, n)| words_at(&code, *at, *n))
            .collect::<Res<Vec<_>>>()?;
        if sane(&lists) && lists.get(16).is_some_and(|l| l.starts_with(&[4, 3, 17])) {
            let raw = part(&code, *first, end - first)?.to_vec();
            let (at, places) = (*first, *places);
            return Ok(Some((lists, Shops::Code { at, raw, places })));
        }
    }
    Ok(None)
}

fn write_shops(g: &mut Rom5, shops: Shops, lists: &[Vec<u16>]) -> Res<()> {
    match shops {
        Shops::Code {
            at,
            mut raw,
            places,
        } => {
            for (place, list) in places.iter().zip(lists) {
                let place = place.checked_sub(at).ok_or(RomError::Truncated)?;
                put_words(&mut raw, place, list)?;
            }
            code::set_bytes(&mut g.rom, SHOPS_BW, at, &raw)
        }
        Shops::File(mut narc) => {
            for (i, list) in lists.iter().enumerate() {
                narc.set(i, crate::bytes::pack16(list))?;
            }
            replace_file(&mut g.rom, SHOPS_B2W2, &narc.pack()).map(|_| ())
        }
    }
}

pub fn randomize_shops(g: &mut Rom5, run: &mut Run) -> Res<()> {
    if !run.opts.active("shops") {
        return Ok(());
    }
    let Some((mut lists, shops)) = shop_lists(g)? else {
        run.note("Pas encore disponible pour ce jeu (ignoré) : magasins");
        return Ok(());
    };
    let keep = |i: u16| TM_ITEMS.contains(&i) || HM_ITEMS.contains(&i) || i == 4 || i >= 540;
    let sold = lists.iter().flatten().copied();
    let pool: BTreeSet<u16> = sold
        .filter(|i| !keep(*i) && !(137..149).contains(i))
        .collect();
    let before = lists.clone();
    let shuffle = run.opts.is("shops", "shuffle");
    if shuffle {
        let mut values: Vec<u16> = lists
            .iter()
            .flatten()
            .copied()
            .filter(|i| !keep(*i))
            .collect();
        run.picker.rng.shuffle(&mut values);
        let slots = lists.iter_mut().flatten().filter(|i| !keep(**i));
        for (slot, value) in slots.zip(values) {
            *slot = value;
        }
    }
    for list in &mut lists {
        for k in 0..list.len() {
            let item = list[k];
            if keep(item) || shuffle && !list[..k].contains(&item) {
                continue;
            }
            let free: Vec<u16> = pool.iter().copied().filter(|x| !list.contains(x)).collect();
            if !free.is_empty() {
                list[k] = run.picker.one(&free)?;
            }
        }
    }
    write_shops(g, shops, &lists)?;
    let pairs = before.iter().flatten().zip(lists.iter().flatten());
    let changed = pairs.filter(|(a, b)| a != b).count();
    run.note(format!(
        "Magasins : {} boutiques, {changed} objets changés (CT et Poké Ball de base gardés) - {}",
        lists.len(),
        if shuffle {
            "mélangés"
        } else {
            "parmi les objets vendus dans le jeu"
        }
    ));
    Ok(())
}
