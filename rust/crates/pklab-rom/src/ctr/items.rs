use super::code::{amx_code, amx_pack, is_amx, Record};
use super::family::Family;
use super::garc::{Changes, Garc};
use crate::bytes::{find, off_at, pack16, u16_at, u8_at, words_at};
use crate::error::{refuse, Res};
use crate::items::{mix, mix_where, no_gifts, other, renew_shops};
use crate::py::or_first;
use crate::run::Run;
use crate::tables::ctr::{CTR_HM_ITEMS, CTR_TM_ITEMS};
use std::collections::{BTreeSet, HashMap};

const FIRST_BALL: u16 = 4;
const SMALL: u16 = 64;
const PADDING: usize = 10;

fn shop_lists(blob: &[u8], family: Family) -> Res<Vec<(usize, Vec<u16>)>> {
    let shared = family.shared()?;
    let Some(first) = find(blob, &pack16(shared.shop_sig)) else {
        return Ok(Vec::new());
    };
    let head = words_at(blob, first, 200)?;
    let balls = head.iter().enumerate().filter(|(_, x)| **x == FIRST_BALL);
    let balls: Vec<usize> = balls.map(|(i, _)| i).take(6).collect();
    if balls.len() < 6 {
        return Ok(Vec::new());
    }
    let sizes: Vec<u8> = balls.windows(2).map(|w| (w[1] - w[0]) as u8).collect();
    let Some(counts) = find(blob, &sizes) else {
        return Ok(Vec::new());
    };
    let (mut out, mut at) = (Vec::new(), first);
    for i in counts.. {
        let count = usize::from(u8_at(blob, i)?);
        if !(1..=60).contains(&count) {
            break;
        }
        let items = words_at(blob, at, count)?;
        if items.iter().any(|v| *v == 0 || *v > shared.max_item) {
            break;
        }
        out.push((at, items));
        at += 2 * count;
    }
    Ok(out)
}

pub fn randomize_shops(blob: &[u8], family: Family, run: &mut Run) -> Res<Vec<Record>> {
    if !run.opts.active("shops") {
        return Ok(Vec::new());
    }
    let shops = shop_lists(blob, family)?;
    if shops.is_empty() {
        run.note("Magasins : NON modifiés (table introuvable)");
        return Ok(Vec::new());
    }
    let named = |id: u16| {
        let name = run.base.entry("items", id).as_str().unwrap_or("");
        name.starts_with("CT") || name.starts_with("CS")
    };
    let keep = |id: u16| id == FIRST_BALL || CTR_TM_ITEMS.contains(&id) || named(id);
    let mut lists: Vec<Vec<u16>> = shops.iter().map(|s| s.1.clone()).collect();
    let free = lists.iter().flatten().copied().filter(|id| !keep(*id));
    let sold: BTreeSet<u16> = free.collect();
    let sold: Vec<u16> = sold.into_iter().collect();
    let shuffled = run.opts.is("shops", "shuffle");
    if shuffled {
        let all: Vec<u16> = lists.iter().flatten().copied().collect();
        let mixed = mix_where(&mut run.picker, &all, |id| !keep(*id));
        for (slot, item) in lists.iter_mut().flatten().zip(mixed) {
            *slot = item;
        }
    } else {
        for slot in lists.iter_mut().flatten().filter(|id| !keep(**id)) {
            *slot = run.picker.one(&sold)?;
        }
    }
    for list in &mut lists {
        for k in 0..list.len() {
            if list[..k].contains(&list[k]) && !keep(list[k]) {
                let fresh = sold.iter().copied().filter(|x| !list.contains(x));
                let fresh: Vec<u16> = fresh.collect();
                if !fresh.is_empty() {
                    list[k] = run.picker.one(&fresh)?;
                }
            }
        }
    }
    let old: Vec<Vec<u16>> = shops.iter().map(|s| s.1.clone()).collect();
    renew_shops(&mut run.picker, &old, &mut lists, |id| !keep(*id), &sold)?;
    let pairs = shops
        .iter()
        .zip(&lists)
        .flat_map(|(a, b)| a.1.iter().zip(b));
    let changed = pairs.filter(|(a, b)| a != b).count();
    let how = if shuffled {
        "mélangés"
    } else {
        "parmi les objets vendus dans le jeu"
    };
    run.note(format!(
        "Magasins : {} boutiques, {changed} objets changés (CT et Poké Ball de base gardées) - {how}",
        lists.len()
    ));
    let places = shops.iter().map(|s| s.0);
    Ok(places.zip(lists.iter().map(|l| pack16(l))).collect())
}

pub struct Ground {
    pockets: HashMap<u16, u8>,
    rare: &'static [u8],
    last: u16,
}

impl Ground {
    pub fn load(run: &Run, family: Family) -> Res<Self> {
        Ok(Self {
            pockets: crate::rom_read::default_pockets(&run.res.data, family.key())?,
            rare: if family.is_gen6() { &[4] } else { &[4, 5, 6] },
            last: family.shared()?.max_item,
        })
    }

    fn fixed(&self, id: u16) -> bool {
        let pocket = self.pockets.get(&id);
        pocket.is_some_and(|p| self.rare.contains(p)) || CTR_HM_ITEMS.contains(&id)
    }

    pub fn draw(&self, groups: &[Vec<u16>], run: &mut Run, balance: bool) -> Res<Vec<Vec<u16>>> {
        let machine = |id: u16| CTR_TM_ITEMS.contains(&id) && !CTR_HM_ITEMS.contains(&id);
        let every: BTreeSet<u16> = groups.iter().flatten().copied().collect();
        let all_tms = (1..=self.last).filter(|id| machine(*id));
        let all_tms: Vec<u16> = all_tms.collect();
        let mut tms = all_tms.clone();
        tms.retain(|t| !every.contains(t));
        let common = every.iter().copied();
        let common = common.filter(|id| !self.fixed(*id) && !machine(*id));
        let common: Vec<u16> = common.collect();
        let picker = &mut run.picker;
        let mut out = Vec::new();
        for old in groups {
            let mut new = old.clone();
            let movable = (0..old.len()).filter(|k| !self.fixed(old[*k]));
            let movable: Vec<usize> = movable.collect();
            if run.opts.is("fieldItems", "shuffle") {
                let items: Vec<u16> = movable.iter().map(|k| old[*k]).collect();
                let mixed = mix(picker, &items);
                for (k, item) in movable.into_iter().zip(mixed) {
                    new[k] = item;
                }
                out.push(new);
                continue;
            }
            for k in &movable {
                new[*k] = if machine(old[*k]) {
                    let free = or_first(tms.clone(), || all_tms.clone());
                    let picked = other(picker, &free, old[*k])?;
                    tms.retain(|t| *t != picked);
                    picked
                } else {
                    other(picker, &common, old[*k])?
                };
            }
            if balance {
                let small: Vec<u16> = common.iter().copied().filter(|x| *x < SMALL).collect();
                let large = |list: &[u16]| list.iter().filter(|x| **x >= SMALL).count();
                let mut extra = large(&new).saturating_sub(large(old));
                let big = movable.iter().copied();
                let big = big.filter(|k| new[*k] >= SMALL && !machine(new[*k]));
                let mut big: Vec<usize> = big.collect();
                picker.rng.shuffle(&mut big);
                while extra > 0 && !small.is_empty() {
                    let Some(k) = big.pop() else {
                        break;
                    };
                    new[k] = other(picker, &small, old[k])?;
                    extra -= 1;
                }
                if extra > 0 {
                    for (n, o) in new.iter_mut().zip(old) {
                        if (*n >= SMALL) != (*o >= SMALL) {
                            *n = *o;
                        }
                    }
                }
            }
            out.push(new);
        }
        Ok(out)
    }
}

pub fn ground_note(run: &mut Run, total: usize, changed: usize) {
    let shuffled = run.opts.is("fieldItems", "shuffle");
    let how = if shuffled {
        "mélangés"
    } else {
        "aléatoires (CT -> CT)"
    };
    run.note(format!(
        "Objets au sol : {total} objets, {changed} changés - {how}, objets rares gardés"
    ));
    no_gifts(run);
}

pub fn item_lines(run: &Run, old: &[u16], new: &[u16]) -> Vec<String> {
    let changed = old.iter().zip(new).filter(|(a, b)| a != b);
    let line = |(a, b): (&u16, &u16)| format!("  {} -> {}", run.base.item(*a), run.base.item(*b));
    changed.map(line).collect()
}

pub fn no_ground(run: &mut Run) {
    run.note("Objets au sol : NON modifiés (objets introuvables)");
}

fn item_table(code: &[u32], last: u16) -> Option<usize> {
    let size = code.len();
    let top = *code.last()?;
    let mut count = 0;
    while 3 * count + 3 <= size {
        let at = size - 3 * count;
        let (item, many, id) = (code[at - 3], code[at - 2], code[at - 1]);
        let ordered = u32::try_from(count).ok().and_then(|k| top.checked_sub(k)) == Some(id);
        if !ordered || !(1..=u32::from(last)).contains(&item) || !(1..=99).contains(&many) {
            break;
        }
        count += 1;
    }
    let first = i64::from(top) - count as i64 + 1;
    (count >= 100 && matches!(first, 0 | 1)).then(|| size - 3 * count)
}

fn used_rows(mut items: Vec<u16>) -> Vec<u16> {
    let same = items.iter().rev().take_while(|i| items.last() == Some(*i));
    let padding = same.count();
    if padding > PADDING {
        items.truncate(items.len() - padding);
    }
    items
}

pub fn randomize_scripts(
    scripts: &Garc,
    family: Family,
    run: &mut Run,
) -> Res<(Changes, Vec<String>)> {
    let ground = Ground::load(run, family)?;
    let mut tables = Vec::new();
    for i in (0..scripts.len()).filter(|i| scripts.single(*i)) {
        let script = scripts.get(i);
        if let (true, Ok(code)) = (is_amx(script), amx_code(script)) {
            if let Some(first) = item_table(&code, ground.last) {
                tables.push((i, code, first));
            }
        }
    }
    if tables.is_empty() {
        no_ground(run);
        return Ok(Default::default());
    }
    let items = |(_, code, first): &(usize, Vec<u32>, usize)| {
        let rows = code[*first..].iter().step_by(3);
        used_rows(rows.map(|x| *x as u16).collect())
    };
    let groups: Vec<Vec<u16>> = tables.iter().map(items).collect();
    let picks = ground.draw(&groups, run, true)?;
    let (mut changes, mut lines) = (Changes::new(), Vec::new());
    for ((i, mut code, first), (old, new)) in tables.into_iter().zip(groups.iter().zip(&picks)) {
        for (slot, item) in code[first..].iter_mut().step_by(3).zip(new) {
            *slot = u32::from(*item);
        }
        let packed = amx_pack(scripts.get(i), &code)?;
        if packed.len() > off_at(scripts.get(i), 0)? {
            return refuse("objets au sol : script trop grand");
        }
        changes.insert(i, packed);
        lines.extend(item_lines(run, old, new));
    }
    ground_note(run, groups.iter().map(Vec::len).sum(), lines.len());
    Ok((changes, lines))
}

pub fn event_sites(data: &[u8], last: u16) -> Res<Vec<usize>> {
    if !data.starts_with(b"ED") {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    for i in 0..usize::from(u16_at(data, 2)?) {
        let (base, end) = (off_at(data, 4 + 4 * i)?, off_at(data, 8 + 4 * i)?);
        let size = end.saturating_sub(base);
        if !crate::bytes::clip(data, base, data.len()).starts_with(b"EI") || size < 8 {
            continue;
        }
        let count = usize::from(u16_at(data, base + 2)?);
        if size < 8 + 4 * count {
            continue;
        }
        let ends = (0..=count).map(|k| off_at(data, base + 4 + 4 * k));
        let ends = ends.collect::<Res<Vec<usize>>>()?;
        if ends[0] != 8 + 4 * count || ends[count] != size {
            continue;
        }
        for pair in ends.windows(2).filter(|w| w[0] != w[1]) {
            let (low, high) = (base + pair[0], base + pair[1]);
            let many = off_at(data, low)?;
            if low + 4 + many * 0x5C != high {
                return Ok(Vec::new());
            }
            for k in 0..many {
                let at = low + 4 + k * 0x40 + 0x30;
                let row = words_at(data, at, 3)?;
                if !(1..=last).contains(&row[0]) || row[1] != 0 || !(1..=99).contains(&row[2]) {
                    return Ok(Vec::new());
                }
                out.push(at);
            }
        }
    }
    Ok(out)
}
