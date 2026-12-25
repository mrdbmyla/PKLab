use super::events::{inside, Zone};
use super::rom::Rom3;
use crate::bytes::{clip, find_all, part, put16, u16_at, u32_at, u8_at};
use crate::error::Res;
use crate::gba::target;
use crate::items::{gift_note, mix, mix_where, other, renew_shops};
use crate::py::or_first;
use crate::run::Run;
use indexmap::IndexMap;
use std::collections::HashSet;

const TM_ITEMS: std::ops::Range<u16> = 289..339;
const HM_ITEMS: std::ops::Range<u16> = 339..347;
const BERRIES: std::ops::Range<u16> = 133..176;
const MASTER_BALL: u16 = 1;
const POKE_BALL: u16 = 4;

fn script_items(rom: &[u8], call: u8) -> Vec<usize> {
    let fits = |o: &usize| {
        part(rom, *o, 12).is_ok_and(|r| {
            r[5..8] == [0x1A, 0x01, 0x80]
                && r[10..12] == [0x09, call]
                && (1..400).contains(&u16::from_le_bytes([r[3], r[4]]))
        })
    };
    let hits = find_all(rom, &[0x1A, 0x00, 0x80]).into_iter();
    hits.filter(fits).map(|o| o + 3).collect()
}

pub fn ground_sites(rom: &[u8]) -> Vec<usize> {
    script_items(rom, 1)
}

fn gift_sites(g: &Rom3, zone: Zone, good: &[u16]) -> Res<Vec<(usize, u16)>> {
    let (low, high) = zone.unwrap_or((0, g.rom.len()));
    let asked: HashSet<u16> = clip(&g.rom, low, high)
        .windows(5)
        .filter(|r| matches!(r[0], 0x45 | 0x47) && (1..=99).contains(&r[3]) && r[4] == 0)
        .map(|r| u16::from_le_bytes([r[1], r[2]]))
        .collect();
    let mut out = Vec::new();
    for at in script_items(&g.rom, 0) {
        let (item, many) = (u16_at(&g.rom, at)?, u16_at(&g.rom, at + 5)?);
        let plain = good.contains(&item) && !BERRIES.contains(&item);
        let plain = plain && ![MASTER_BALL, POKE_BALL].contains(&item) && !asked.contains(&item);
        if plain && (1..=99).contains(&many) && inside(zone, at) {
            out.push((at, item));
        }
    }
    Ok(out)
}

fn fixed_items(g: &Rom3) -> Res<Vec<u16>> {
    let items = g.item_table()?;
    let pocket = |i: u16| u8_at(&g.rom, items + 44 * usize::from(i) + 26);
    let key = pocket(259)?;
    let mut out: Vec<u16> = HM_ITEMS.chain(377..400).collect();
    for i in 1..377 {
        if pocket(i)? == key {
            out.push(i);
        }
    }
    Ok(out)
}

fn hidden_events(rom: &[u8], at: usize) -> Option<(usize, usize)> {
    let counts = part(rom, at, 4).ok()?;
    let [a, b, c, count] = *counts else {
        return None;
    };
    if count == 0 || a > 80 || b > 64 || c > 64 || count > 64 {
        return None;
    }
    let mut last = 0;
    for (i, count) in counts.iter().enumerate() {
        let value = u32_at(rom, at + 4 + 4 * i).ok()?;
        let real = target(value).filter(|t| *t < rom.len() && t % 4 == 0);
        if real.is_none() && !(*count == 0 && value == 0) {
            return None;
        }
        last = real.unwrap_or(0);
    }
    Some((last, usize::from(count)))
}

fn hidden_sites(rom: &[u8]) -> Vec<usize> {
    let (mut out, mut seen) = (Vec::new(), HashSet::new());
    for at in (0..rom.len().saturating_sub(20)).step_by(4) {
        let Some((base, count)) = hidden_events(rom, at) else {
            continue;
        };
        if seen.contains(&base) {
            continue;
        }
        let Ok(rows) = part(rom, base, 12 * count) else {
            continue;
        };
        let word = |r: &[u8], i: usize| u16::from_le_bytes([r[i], r[i + 1]]);
        let fits =
            |r: &[u8; 12]| word(r, 0) <= 400 && word(r, 2) <= 400 && r[5] <= 8 && word(r, 6) == 0;
        if !rows.as_chunks::<12>().0.iter().all(fits) {
            continue;
        }
        seen.insert(base);
        for (k, r) in rows.as_chunks::<12>().0.iter().enumerate() {
            if r[5] == 7 && (1..377).contains(&word(r, 8)) {
                out.push(base + 12 * k + 8);
            }
        }
    }
    out
}

fn sellable(g: &Rom3) -> Res<Vec<u16>> {
    let items = g.item_table()?;
    let key_pocket = u8_at(&g.rom, items + 44 * 259 + 26)?;
    let mut out = Vec::new();
    for i in 1..377 {
        let row = part(&g.rom, items + 44 * usize::from(i), 44)?;
        let plain = !(121..=132).contains(&i) && !(289..=346).contains(&i);
        if u16_at(row, 14)? == i && row[26] != key_pocket && u16_at(row, 16)? > 0 && plain {
            out.push(i);
        }
    }
    Ok(out)
}

pub fn randomize_field_items(
    g: &mut Rom3,
    run: &mut Run,
    ground: Vec<usize>,
    zone: Zone,
) -> Res<()> {
    let good = sellable(g)?;
    let fixed = fixed_items(g)?;
    let machines: Vec<u16> = TM_ITEMS.collect();
    let hidden = hidden_sites(&g.rom);
    let shuffle = run.opts.is("fieldItems", "shuffle");
    for (label, sites) in [("Objets au sol", ground), ("Objets cachés", hidden)] {
        if sites.is_empty() {
            continue;
        }
        let mut items = sites
            .iter()
            .map(|at| u16_at(&g.rom, *at))
            .collect::<Res<Vec<u16>>>()?;
        let tms = items.iter().filter(|i| TM_ITEMS.contains(i)).count();
        if shuffle {
            items = mix_where(&mut run.picker, &items, |i| !fixed.contains(i));
        } else {
            for item in items.iter_mut().filter(|i| !fixed.contains(i)) {
                let tm = TM_ITEMS.contains(item);
                *item = other(&mut run.picker, if tm { &machines } else { &good }, *item)?;
            }
        }
        for (at, item) in sites.iter().zip(items) {
            put16(&mut g.rom, *at, item)?;
        }
        let how = if shuffle {
            "mélangés".to_string()
        } else {
            format!("aléatoires ({tms} CT restent des CT)")
        };
        run.note(format!("{label} : {} {how}", sites.len()));
    }
    let gifts = gift_sites(g, zone, &good)?;
    let old: Vec<u16> = gifts.iter().map(|(_, item)| *item).collect();
    let new = if shuffle {
        mix(&mut run.picker, &old)
    } else {
        let draw = old.iter().map(|i| other(&mut run.picker, &good, *i));
        draw.collect::<Res<_>>()?
    };
    for ((at, _), item) in gifts.iter().zip(&new) {
        put16(&mut g.rom, *at, *item)?;
    }
    gift_note(run, old.iter().zip(&new).filter(|(a, b)| a != b).count());
    Ok(())
}

fn shop_list(rom: &[u8], at: usize) -> Option<Vec<u16>> {
    let mut items = Vec::new();
    while items.len() <= 40 {
        let v = u16_at(rom, at + 2 * items.len()).ok()?;
        if v == 0 {
            break;
        }
        items.push(v);
    }
    let fine = (1..=40).contains(&items.len()) && items.iter().all(|i| *i < 377);
    fine.then_some(items)
}

fn shop_lists(rom: &[u8], zone: Zone) -> IndexMap<usize, Vec<u16>> {
    let mut out = IndexMap::new();
    for o in find_all(rom, &[0x86]) {
        if !inside(zone, o) {
            continue;
        }
        let place = u32_at(rom, o + 1).ok().and_then(target);
        let place = place.filter(|p| p + 2 < rom.len() && p % 2 == 0);
        let Some(at) = place.filter(|p| !out.contains_key(p)) else {
            continue;
        };
        if let Some(items) = shop_list(rom, at) {
            out.insert(at, items);
        }
    }
    out
}

struct Stock {
    good: Vec<u16>,
    prices: Vec<u32>,
}

impl Stock {
    fn read(g: &Rom3) -> Res<Self> {
        let mut good = sellable(g)?;
        good.retain(|i| *i != 4);
        let items = g.item_table()?;
        let price = |i: usize| Ok(u32::from(u16_at(&g.rom, items + 44 * i + 16)?));
        let prices = (0..377).map(price).collect::<Res<_>>()?;
        Ok(Self { good, prices })
    }

    fn price(&self, item: u16) -> u32 {
        let found = self.prices.get(usize::from(item));
        found.copied().unwrap_or(0)
    }

    fn free(&self, list: &[u16], fits: impl Fn(u32) -> bool) -> Vec<u16> {
        let fresh = |i: &u16| !list.contains(i) && fits(self.price(*i));
        self.good.iter().copied().filter(fresh).collect()
    }
}

pub fn randomize_shops(g: &mut Rom3, run: &mut Run, zone: Zone) -> Res<()> {
    let mut shops = shop_lists(&g.rom, zone);
    let stock = Stock::read(g)?;
    let movable = |i: u16| stock.good.contains(&i);
    let old: Vec<Vec<u16>> = shops.values().cloned().collect();
    let shuffle = run.opts.is("shops", "shuffle");
    if shuffle {
        let mut order: Vec<usize> = shops.keys().copied().collect();
        order.sort_unstable();
        let lists = order.iter().flat_map(|o| &shops[o]);
        let all: Vec<u16> = lists.copied().collect();
        let mut mixed = mix_where(&mut run.picker, &all, |i| movable(*i)).into_iter();
        for at in &order {
            for slot in shops.get_mut(at).into_iter().flatten() {
                *slot = mixed.next().unwrap_or(*slot);
            }
        }
    }
    for list in shops.values_mut() {
        for k in 0..list.len() {
            let item = list[k];
            if !movable(item) || shuffle && !list[..k].contains(&item) {
                continue;
            }
            let price = stock.price(item);
            if shuffle {
                let free = stock.free(list, |p| p <= 4 * price.max(1));
                if !free.is_empty() {
                    list[k] = run.picker.one(&free)?;
                }
            } else {
                let near = stock.free(list, |p| (price / 2..=price * 2).contains(&p));
                let near = or_first(near, || stock.free(list, |_| true));
                list[k] = run.picker.one(&near)?;
            }
        }
    }
    let mut lists: Vec<Vec<u16>> = shops.values().cloned().collect();
    let free = |i: &u16| movable(*i);
    renew_shops(&mut run.picker, &old, &mut lists, free, &stock.good)?;
    for (slot, list) in shops.values_mut().zip(lists) {
        *slot = list;
    }
    let mut changed = 0;
    for (at, list) in &shops {
        for (k, item) in list.iter().enumerate() {
            if u16_at(&g.rom, at + 2 * k)? != *item {
                put16(&mut g.rom, at + 2 * k, *item)?;
                changed += 1;
            }
        }
    }
    run.note(format!(
        "Magasins : {} listes, {changed} objets changés (CT et Poké Ball de base gardés) - {}",
        shops.len(),
        if shuffle {
            "mélangés"
        } else {
            "prix proches"
        }
    ));
    Ok(())
}
