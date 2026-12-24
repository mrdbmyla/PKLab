use crate::bytes::{fit16, fit8, Patch, View};
use crate::ctr::{Ctr, ITEM_CAP, MAX_MONEY};
use crate::error::{Error, Result};
use crate::family::Family;
use crate::gen2::Gen2;
use crate::gen3::Gen3;
use crate::gen4::{self, Block};
use crate::gen5;
use crate::save::{type_error, Body, Save};
use serde_json::{json, Value};
use std::collections::BTreeMap;

pub type Wanted = BTreeMap<String, Vec<(i64, i64)>>;

#[derive(Debug, Clone, Copy)]
struct Place {
    key: &'static str,
    label: &'static str,
    at: usize,
    size: usize,
    code: Option<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pocket {
    pub key: &'static str,
    pub label: &'static str,
    pub size: usize,
    pub code: Option<u8>,
    pub items: Vec<(u16, u16)>,
}

impl Pocket {
    pub fn to_json(&self) -> Value {
        json!({
            "key": self.key,
            "label": self.label,
            "size": self.size,
            "code": self.code,
            "items": self.items,
        })
    }
}

pub fn wanted_from_json(value: &Value) -> Result<Wanted> {
    let bad = || type_error("contenu du sac invalide");
    let pair = |item: &Value| -> Option<(i64, i64)> {
        match item.as_array()?.as_slice() {
            [item, count] => Some((item.as_i64()?, count.as_i64()?)),
            _ => None,
        }
    };
    value
        .as_object()
        .ok_or_else(bad)?
        .iter()
        .map(|(key, items)| {
            let items = items.as_array().ok_or_else(bad)?;
            let items: Option<Vec<_>> = items.iter().map(pair).collect();
            Ok((key.clone(), items.ok_or_else(bad)?))
        })
        .collect()
}

const KEY: (&str, &str) = ("key", "Objets rares");
const ITEMS: (&str, &str) = ("items", "Objets");
const TM: (&str, &str) = ("tm", "CT / CS");
const TM7: (&str, &str) = ("tm", "CT");
const BALLS: (&str, &str) = ("balls", "Balls");
const BERRIES: (&str, &str) = ("berries", "Baies");
const MED: (&str, &str) = ("med", "Soins");
const PC: (&str, &str) = ("pc", "PC");

fn at((key, label): (&'static str, &'static str), at: usize, size: usize, code: u8) -> Place {
    Place {
        key,
        label,
        at,
        size,
        code: Some(code),
    }
}

fn storage(at: usize, size: usize) -> Place {
    Place {
        key: PC.0,
        label: PC.1,
        at,
        size,
        code: None,
    }
}

fn chained(start: usize, rows: &[((&'static str, &'static str), usize, u8)]) -> Vec<Place> {
    let mut next = start;
    rows.iter()
        .map(|(name, size, code)| {
            let place = at(*name, next, *size, *code);
            next += 4 * size;
            place
        })
        .collect()
}

fn places(family: Family) -> Vec<Place> {
    match family {
        Family::E => vec![
            storage(0x498, 50),
            at(ITEMS, 0x560, 30, 1),
            at(KEY, 0x5D8, 30, 5),
            at(BALLS, 0x650, 16, 2),
            at(TM, 0x690, 64, 3),
            at(BERRIES, 0x790, 46, 4),
        ],
        Family::Rs | Family::Rse => vec![
            storage(0x498, 50),
            at(ITEMS, 0x560, 20, 1),
            at(KEY, 0x5B0, 20, 5),
            at(BALLS, 0x600, 16, 2),
            at(TM, 0x640, 64, 3),
            at(BERRIES, 0x740, 46, 4),
        ],
        Family::Frlg => vec![
            storage(0x298, 30),
            at(ITEMS, 0x310, 42, 1),
            at(KEY, 0x3B8, 30, 2),
            at(BALLS, 0x430, 13, 3),
            at(TM, 0x464, 58, 4),
            at(BERRIES, 0x54C, 43, 5),
        ],
        Family::Dp | Family::Pt | Family::Hgss => {
            let (start, tm, balls) = match family {
                Family::Dp => (0x624, 100, 15),
                Family::Pt => (0x630, 100, 15),
                _ => (0x644, 101, 24),
            };
            chained(
                start,
                &[
                    (ITEMS, 165, 0),
                    (KEY, 50, 7),
                    (TM, tm, 3),
                    (("mail", "Lettres"), 12, 5),
                    (MED, 40, 1),
                    (BERRIES, 64, 4),
                    (BALLS, balls, 2),
                    (("battle", "Combat"), 30, 6),
                ],
            )
        }
        Family::Bw | Family::B2w2 => chained(
            0,
            &[
                (ITEMS, 310, 0),
                (KEY, 83, 4),
                (TM, 109, 2),
                (MED, 48, 1),
                (BERRIES, 64, 3),
            ],
        ),
        Family::Xy => vec![
            at(ITEMS, 0, 400, 0),
            at(KEY, 0x640, 96, 4),
            at(TM, 0x7C0, 106, 2),
            at(MED, 0x968, 64, 1),
            at(BERRIES, 0xA68, 72, 3),
        ],
        Family::Oras => vec![
            at(ITEMS, 0, 400, 0),
            at(KEY, 0x640, 96, 4),
            at(TM, 0x7C0, 108, 2),
            at(MED, 0x970, 64, 1),
            at(BERRIES, 0xA70, 72, 3),
        ],
        Family::Sm => vec![
            at(ITEMS, 0, 430, 0),
            at(KEY, 0x6B8, 184, 4),
            at(TM7, 0x998, 108, 2),
            at(MED, 0xB48, 64, 1),
            at(BERRIES, 0xC48, 72, 3),
            at(("z", "Cristaux Z"), 0xD68, 30, 5),
        ],
        Family::Usum => vec![
            at(ITEMS, 0, 427, 0),
            at(KEY, 0x6AC, 198, 4),
            at(TM7, 0x9C4, 108, 2),
            at(MED, 0xB74, 60, 1),
            at(BERRIES, 0xC64, 67, 3),
            at(("z", "Cristaux Z"), 0xD70, 35, 5),
            at(("rotom", "Motismart"), 0xDFC, 11, 6),
        ],
        Family::C | Family::Gs => vec![
            at(ITEMS, 0, 20, 1),
            at(KEY, 0, 25, 2),
            at(BALLS, 0, 12, 3),
            at(TM, 0, 57, 4),
            storage(0, 50),
        ],
    }
}

fn too_many(place: &Place, count: usize) -> Result<()> {
    if count > place.size {
        return Err(Error::value(format!(
            "{} : {count} objets pour {} places",
            place.label, place.size
        )));
    }
    Ok(())
}

fn gen3_mask(save: &Gen3, place: &Place) -> u16 {
    if place.code.is_none() {
        0
    } else {
        save.key as u16
    }
}

fn read_pairs(raw: &[u8], base: usize, place: &Place, mask: u16) -> Result<Vec<(u16, u16)>> {
    let mut items = Vec::new();
    for slot in 0..place.size {
        let at = base + place.at + 4 * slot;
        let (item, count) = (raw.le16(at)?, raw.le16(at + 2)?);
        if item != 0 {
            items.push((item, count ^ mask));
        }
    }
    Ok(items)
}

fn write_pairs(
    raw: &mut [u8],
    base: usize,
    place: &Place,
    items: &[(i64, i64)],
    cap: i64,
    mask: u16,
) -> Result<()> {
    too_many(place, items.len())?;
    let padded = items.iter().copied().chain(std::iter::repeat((0, 0)));
    for (slot, (item, count)) in padded.take(place.size).enumerate() {
        let at = base + place.at + 4 * slot;
        raw.put16(at, fit16(item)?)?;
        raw.put16(at + 2, fit16(count.min(cap))? ^ mask)?;
    }
    Ok(())
}

fn kept(wanted: &Wanted, place: &Place) -> Option<Vec<(i64, i64)>> {
    let items = wanted.get(place.key)?.iter().copied();
    Some(
        items
            .filter(|(item, count)| *item != 0 && *count > 0)
            .collect(),
    )
}

fn tm_items() -> impl Iterator<Item = u8> {
    (0xBF..0xFA).filter(|item| !matches!(item, 0xC3 | 0xDC))
}

fn gen2_at(save: &Gen2, place: &Place) -> usize {
    let layout = save.layout();
    save.at(match place.key {
        "items" => layout.items,
        "key" => layout.key,
        "balls" => layout.balls,
        "tm" => layout.tm,
        _ => layout.pc,
    })
}

fn gen2_items(save: &Gen2, place: &Place) -> Result<Vec<(u16, u16)>> {
    let at = gen2_at(save, place);
    let wide = |value: u8| u16::from(value);
    if place.key == "tm" {
        let mut items = Vec::new();
        for (slot, item) in tm_items().enumerate() {
            let count = save.raw.byte(at + slot)?;
            if count != 0 {
                items.push((wide(item), wide(count)));
            }
        }
        return Ok(items);
    }
    let count = usize::from(save.raw.byte(at)?).min(place.size);
    (0..count)
        .map(|slot| {
            if place.key == "key" {
                Ok((wide(save.raw.byte(at + 1 + slot)?), 1))
            } else {
                Ok((
                    wide(save.raw.byte(at + 1 + 2 * slot)?),
                    wide(save.raw.byte(at + 2 + 2 * slot)?),
                ))
            }
        })
        .collect()
}

fn set_gen2_items(save: &mut Gen2, place: &Place, items: &[(i64, i64)]) -> Result<()> {
    let at = gen2_at(save, place);
    if place.key == "tm" {
        let machines: Vec<i64> = tm_items().map(i64::from).collect();
        let mut seen = Vec::new();
        for (item, _) in items {
            if !seen.contains(item) {
                seen.push(*item);
            }
        }
        if let Some(bad) = seen.iter().find(|item| !machines.contains(item)) {
            return Err(Error::value(format!(
                "{} : objet {bad} n'est pas une CT/CS",
                place.label
            )));
        }
        for (slot, machine) in machines.into_iter().enumerate() {
            let count = items.iter().rev().find(|(item, _)| *item == machine);
            let cap = if machine < 0xF3 { 99 } else { 1 };
            let count = count.map_or(0, |(_, count)| (*count).min(cap));
            save.raw.set(at + slot, fit8(count)?)?;
        }
        return Ok(());
    }
    too_many(place, items.len())?;
    save.raw.set(at, items.len() as u8)?;
    for slot in 0..=place.size {
        let (item, count) = match items.get(slot) {
            Some((item, count)) => (*item, (*count).min(99)),
            None if slot == items.len() => (0xFF, 0),
            None => (0, 0),
        };
        let item = fit8(item)?;
        if place.key == "key" {
            save.raw.set(at + 1 + slot, item)?;
        } else {
            save.raw.set(at + 1 + 2 * slot, item)?;
            if slot < place.size {
                save.raw.set(at + 2 + 2 * slot, fit8(count)?)?;
            }
        }
    }
    Ok(())
}

fn gen7_items(save: &Ctr, place: &Place) -> Result<Vec<(u16, u16)>> {
    let mut items = Vec::new();
    for slot in 0..place.size {
        let word = save.raw.le32(save.bag_at + place.at + 4 * slot)?;
        if word & 0x3FF != 0 {
            items.push(((word & 0x3FF) as u16, (word >> 10 & 0x3FF) as u16));
        }
    }
    Ok(items)
}

fn set_gen7_items(save: &mut Ctr, place: &Place, items: &[(i64, i64)]) -> Result<()> {
    too_many(place, items.len())?;
    if items.iter().any(|(item, _)| !(1..0x400).contains(item)) {
        return Err(Error::value(format!(
            "{} : numéro d'objet hors limites",
            place.label
        )));
    }
    let mut left: Vec<(u32, Vec<u32>)> = Vec::new();
    for (item, count) in items {
        let (item, count) = (*item as u32, (*count).min(ITEM_CAP) as u32);
        match left.iter_mut().find(|(known, _)| *known == item) {
            Some((_, counts)) => counts.push(count),
            None => left.push((item, vec![count])),
        }
    }
    let base = save.bag_at + place.at;
    let mut slots = Vec::new();
    for slot in 0..place.size {
        let word = save.raw.le32(base + 4 * slot)?;
        let item = word & 0x3FF;
        let counts = left.iter_mut().find(|(known, _)| *known == item);
        slots.push(match counts {
            Some((_, counts)) if !counts.is_empty() => {
                item | counts.remove(0) << 10 | word & 0xFFF0_0000
            }
            _ => 0,
        });
    }
    let mut rest = left
        .into_iter()
        .flat_map(|(item, counts)| counts.into_iter().map(move |count| item | count << 10));
    for (slot, word) in slots.into_iter().enumerate() {
        let word = if word == 0 {
            rest.next().unwrap_or(0)
        } else {
            word
        };
        save.raw.put32(base + 4 * slot, word)?;
    }
    Ok(())
}

impl Save {
    pub fn bag(&self) -> Result<Vec<Pocket>> {
        places(self.item_family())
            .iter()
            .map(|place| {
                let items = match &self.body {
                    Body::Gen2(save) => gen2_items(save, place),
                    Body::Gen3(save) => {
                        read_pairs(save.section(1), 0, place, gen3_mask(save, place))
                    }
                    Body::Gen4(save) => read_pairs(&save.raw, save.general_at, place, 0),
                    Body::Gen5(save) => {
                        read_pairs(&save.raw, gen5::bag_block(save.family).0, place, 0)
                    }
                    Body::Ctr(save) if save.gen == 6 => {
                        read_pairs(&save.raw, save.bag_at, place, 0)
                    }
                    Body::Ctr(save) => gen7_items(save, place),
                };
                Ok(Pocket {
                    key: place.key,
                    label: place.label,
                    size: place.size,
                    code: place.code,
                    items: items?,
                })
            })
            .collect()
    }

    pub fn set_bag(&mut self, wanted: &Wanted) -> Result<()> {
        for place in &places(self.item_family()) {
            let Some(items) = kept(wanted, place) else {
                continue;
            };
            match &mut self.body {
                Body::Gen2(save) => set_gen2_items(save, place, &items)?,
                Body::Gen3(save) => {
                    let mask = gen3_mask(save, place);
                    let cap = if place.code.is_none() { 999 } else { 99 };
                    write_pairs(save.section_mut(1), 0, place, &items, cap, mask)?;
                }
                Body::Gen4(save) => {
                    let base = save.general_at;
                    write_pairs(&mut save.raw, base, place, &items, 999, 0)?;
                }
                Body::Gen5(save) => {
                    let base = gen5::bag_block(save.family).0;
                    write_pairs(&mut save.raw, base, place, &items, 999, 0)?;
                }
                Body::Ctr(save) if save.gen == 6 => {
                    let base = save.bag_at;
                    write_pairs(&mut save.raw, base, place, &items, ITEM_CAP, 0)?;
                }
                Body::Ctr(save) => {
                    let items: Vec<(i64, i64)> = wanted
                        .get(place.key)
                        .into_iter()
                        .flatten()
                        .copied()
                        .filter(|(item, count)| *item != 0 && *count >= 0)
                        .collect();
                    set_gen7_items(save, place, &items)?;
                }
            }
        }
        match &mut self.body {
            Body::Gen3(save) => save.fix(1),
            Body::Gen4(save) => save.fix(Block::General),
            Body::Gen5(save) => save.fix(gen5::bag_block(save.family)),
            Body::Gen2(_) | Body::Ctr(_) => Ok(()),
        }
    }

    pub fn set_money(&mut self, value: i64) -> Result<()> {
        let cap = match self.body {
            Body::Gen5(_) | Body::Ctr(_) => MAX_MONEY,
            _ => 999_999,
        };
        let value = value.clamp(0, cap) as u32;
        match &mut self.body {
            Body::Gen2(save) => {
                let [_, high, middle, low] = value.to_be_bytes();
                let at = save.at(save.layout().money);
                save.raw.store(at, &[high, middle, low])
            }
            Body::Gen3(save) => {
                let (at, key) = (save.money_at(), save.key);
                save.section_mut(1).put32(at, value ^ key)?;
                save.fix(1)
            }
            Body::Gen4(save) => {
                let at = save.general_at + gen4::trainer_at(save.family) + 0x14;
                save.raw.put32(at, value)?;
                save.fix(Block::General)
            }
            Body::Gen5(save) => {
                let block = gen5::money_block(save.family);
                save.raw.put32(block.0, value)?;
                save.fix(block)
            }
            Body::Ctr(save) => save.raw.put32(save.money_at, value),
        }
    }
}
