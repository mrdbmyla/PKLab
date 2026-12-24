use crate::bytes::{clip, off_at, u16_at, u32_at, u8_at};
use crate::ctr::data::{Archives, CtrData};
use crate::ctr::family::Layout7;
use crate::ctr::garc::{Garc, GarcFile};
use crate::ctr::text::{self, Line};
use crate::ctr::{lz11, Cart};
use crate::error::Res;
use crate::tables::ctr::{AREAS, STARTERS7};
use std::collections::{BTreeMap, BTreeSet};

pub const SHOP: &str = "Shop.cro";
pub const GIFT: usize = 0x14;
pub const AREA_STEP: usize = 11;
pub const AREA_FIRST: usize = 9;

pub struct Story {
    pub file: GarcFile,
    pub lines: Vec<Line>,
    pub species: Vec<Vec<u16>>,
    pub types: Vec<Vec<u16>>,
}

pub struct Rom7 {
    pub d: CtrData,
    pub p: &'static Layout7,
    pub personal: GarcFile,
    pub moves: GarcFile,
    pub learn: GarcFile,
    pub evo: GarcFile,
    pub tr_data: Garc,
    pub tr_data_file: GarcFile,
    pub tr_poke: Garc,
    pub tr_poke_file: GarcFile,
    pub teams: Vec<Vec<u8>>,
    pub statics_file: GarcFile,
    pub gifts: Vec<u8>,
    pub statics: Vec<u8>,
    pub trades: Vec<u8>,
    pub shop: Vec<u8>,
    pub class_names: Vec<String>,
    pub areas: GarcFile,
    pub area_raw: BTreeMap<usize, Vec<u8>>,
    pub area_names: BTreeMap<usize, String>,
    pub stories: BTreeMap<usize, Story>,
    pub gift_places: Vec<usize>,
}

fn blocks(data: &[u8], out: &mut BTreeMap<usize, Vec<usize>>) -> Res<()> {
    let data = lz11::unpack(data)?;
    if !data.starts_with(b"WD") {
        return Ok(());
    }
    let zone = clip(&data, off_at(&data, 4)?, off_at(&data, 8)?);
    let (first, last) = (off_at(zone, 8)?, off_at(zone, 12)?);
    for at in (first..last.saturating_sub(3)).step_by(4) {
        let place = usize::from(u16_at(zone, at)?);
        let block = usize::from(u16_at(zone, at + 2)?);
        out.entry(place).or_default().push(block);
    }
    Ok(())
}

fn area_names(cart: &Cart, p: &Layout7) -> Res<BTreeMap<usize, String>> {
    let table = lz11::unpack(cart.garc(p.zones)?.get(p.zone_table))?;
    let names = text::strings(cart.garc(p.text)?.get(p.zone_names))?;
    let worlds = cart.garc(p.worlds)?;
    let mut zones = BTreeMap::new();
    for i in 0..worlds.len() {
        let _ = blocks(worlds.get(i), &mut zones);
    }
    let mut out = BTreeMap::<usize, BTreeSet<&str>>::new();
    for (zone, blocks) in zones {
        if (zone + 1) * p.stride > table.len() {
            continue;
        }
        let id = usize::from(u16_at(&table, zone * p.stride + 0x1C)? & 0x1FF);
        if let Some(name) = names.get(id).filter(|n| !n.is_empty()) {
            for block in blocks {
                let area = block * AREA_STEP + AREA_FIRST;
                out.entry(area).or_default().insert(name);
            }
        }
    }
    let joined = |v: BTreeSet<&str>| v.into_iter().collect::<Vec<_>>().join(" / ");
    Ok(out.into_iter().map(|(k, v)| (k, joined(v))).collect())
}

fn story(cart: &Cart, p: &Layout7, lang: usize) -> Res<Story> {
    let file = GarcFile::open(&cart.disk, &cart.fs, &format!("a/0/4/{lang}"))?;
    let raw = file.read(&cart.disk, p.story[0])?.unwrap_or_default();
    let names = cart.garc(&format!("a/0/3/{lang}"))?;
    Ok(Story {
        file,
        lines: text::lines(&raw)?,
        species: text::cleaned(names.get(p.story[1]))?,
        types: text::cleaned(names.get(p.story[2]))?,
    })
}

fn gift_places(gifts: &[u8], last: u16) -> Vec<usize> {
    let species = |at: usize| u16_at(gifts, at).unwrap_or(0);
    let mut starters = STARTERS7.iter().enumerate();
    if !starters.all(|(i, s)| species(GIFT * i) == *s) {
        return Vec::new();
    }
    let real = |at: &usize| {
        let level = u8_at(gifts, at + 3).unwrap_or(0);
        (1..=last).contains(&species(*at)) && (1..=100).contains(&level)
    };
    let places = (0..gifts.len() / GIFT).map(|i| i * GIFT);
    places.filter(real).collect()
}

impl Rom7 {
    pub fn read(cart: &Cart) -> Res<Self> {
        let p = cart.family.layout7()?;
        let (disk, fs) = (&cart.disk, &cart.fs);
        let file = |name: &str| GarcFile::open(disk, fs, name);
        let moves = cart.family.shared()?.moves;
        let d = CtrData::new(
            cart.family,
            p.max,
            0x54,
            &Archives {
                personal: &cart.garc(p.personal)?,
                moves: &cart.garc(moves)?,
                learn: &cart.garc(p.learnsets)?,
                evo: &cart.garc(p.evolution)?,
            },
        )?;
        let tr_poke_file = file(p.tr_poke)?;
        let teams = (0..tr_poke_file.len())
            .map(|i| Ok(tr_poke_file.read(disk, i)?.unwrap_or_default()))
            .collect::<Res<_>>()?;
        let statics_file = file(p.statics)?;
        let part =
            |i: usize| Ok::<_, crate::RomError>(statics_file.read(disk, i)?.unwrap_or_default());
        let (gifts, statics, trades) = (part(0)?, part(1)?, part(4)?);
        let size = |name: &str| fs.files.get(name).map_or(0, |e| e.size);
        let largest = if size(AREAS[1]) > size(AREAS[0]) {
            AREAS[1]
        } else {
            AREAS[0]
        };
        let areas = file(largest)?;
        let mut area_raw = BTreeMap::new();
        for i in (AREA_FIRST..areas.len()).step_by(AREA_STEP) {
            let raw = areas.read(disk, i)?.unwrap_or_default();
            if raw.first() == Some(&0x11) {
                area_raw.insert(i, raw);
            }
        }
        let stories = (0..10).filter_map(|lang| Some((lang, story(cart, p, lang).ok()?)));
        Ok(Self {
            personal: file(p.personal)?,
            moves: file(moves)?,
            learn: file(p.learnsets)?,
            evo: file(p.evolution)?,
            tr_data: cart.garc(p.tr_data)?,
            tr_data_file: file(p.tr_data)?,
            tr_poke: cart.garc(p.tr_poke)?,
            tr_poke_file,
            teams,
            gift_places: gift_places(&gifts, p.max),
            statics_file,
            gifts,
            statics,
            trades,
            shop: match fs.files.contains_key(SHOP) {
                true => fs.read(disk, SHOP)?,
                false => Vec::new(),
            },
            class_names: text::strings(cart.garc("a/0/3/3")?.get(p.class_names))?,
            areas,
            area_raw,
            area_names: area_names(cart, p).unwrap_or_default(),
            stories: stories.collect(),
            d,
            p,
        })
    }

    pub fn class_of(&self, trainer: &[u8]) -> &str {
        let id = usize::from(u8_at(trainer, 0).unwrap_or(0));
        self.class_names.get(id).map_or("", String::as_str)
    }
}

pub struct Table {
    pub at: usize,
    pub water: bool,
}

impl Table {
    pub fn spots(&self) -> impl Iterator<Item = usize> {
        let at = self.at;
        let calm = (0..80).map(move |k| at + 0xC + 4 * k);
        calm.chain((0..6).map(move |k| at + 0x14C + 4 * k))
    }
}

pub fn tables(data: &[u8]) -> Res<Vec<Table>> {
    if !data.starts_with(b"EA") {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    for i in 0..usize::from(u16_at(data, 2)?) {
        let (start, end) = (off_at(data, 4 + 4 * i)?, off_at(data, 8 + 4 * i)?);
        if end.saturating_sub(start) < 0x2CC {
            continue;
        }
        let water = matches!(u32_at(data, start)?, 4 | 6);
        for half in [0, 0x164] {
            let at = start + 4 + half;
            out.push(Table { at, water });
        }
    }
    Ok(out)
}
