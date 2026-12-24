use crate::bytes::{find_all, part, u16_at, u8_at};
use crate::ctr::data::CtrData;
use crate::ctr::disk::Disk;
use crate::ctr::family::Family;
use crate::ctr::Cart;
use crate::error::{refuse, Res, RomError};
use crate::game::Game;
use crate::gen2::data as gen2;
pub use crate::gen2::data::{game_key as rom_game_key, moves_offset};
use crate::gen2::rom::Rom2;
use crate::gen3::rom::{stats_table, Dex, Rom3};
use crate::gen4::rom::{paths, Rom4};
use crate::gen5::rom::Rom5;
use crate::nds::code::arm9_read;
use crate::nds::narc::{spans, Narc};
use crate::nds::text::{decompress, Messages, TextBank};
use crate::rom_finder::identify_file;
use crate::tables::finder::CTR_EXTS;
use crate::{gba, nds};
use std::collections::{BTreeMap, HashMap};
use std::path::Path;

pub type Stats = [u8; 12];
pub type SpeciesTable = BTreeMap<u32, Stats>;
pub type ItemPockets = BTreeMap<u32, u8>;
pub type TradeRules = BTreeMap<u32, Vec<(u32, u16)>>;

const GBC_EXTS: &[&str] = &[".gbc", ".gb"];
const GBA_EXTS: &[&str] = &[".gba"];
const END: u16 = 0xFFFF;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RawName {
    Bytes(Vec<u8>),
    Codes(Vec<u16>),
}

pub type SpeciesNames = BTreeMap<u32, RawName>;

pub(crate) fn ext(path: &Path, exts: &[&str]) -> bool {
    let name = path.to_string_lossy().to_lowercase();
    exts.iter().any(|ext| name.ends_with(ext))
}

fn numbered<T>(rows: impl IntoIterator<Item = T>) -> BTreeMap<u32, T> {
    (1..).zip(rows).collect()
}

pub fn rom_family(path: &Path) -> Res<Family> {
    let game = identify_file(path).map(|(_, game)| game);
    match game.map(Family::of) {
        Some(Ok(family)) => Ok(family),
        _ => refuse("ROM 3DS : jeu de 6G non reconnu"),
    }
}

pub fn personal_rom(path: &Path) -> Res<SpeciesTable> {
    let family = rom_family(path)?;
    let (name, size, last) = if family.is_gen6() {
        let layout = family.layout6()?;
        (layout.personal, layout.personal_size, 721)
    } else {
        let layout = family.layout7()?;
        (layout.personal, 0x54, usize::from(layout.max))
    };
    let cart = Cart::load(Disk::open(path)?)?;
    let files = cart.garc(name)?;
    let blob = files.get(files.len().saturating_sub(1));
    if blob.len() < size * (last + 1) {
        return refuse("ROM 3DS : données des Pokémon introuvables");
    }
    let rows = blob.chunks_exact(size).skip(1).take(last);
    let order = [0, 1, 2, 3, 4, 5, 0x15, 0x12, 0x14, 0x18, 0x19, 0x1A];
    Ok(numbered(rows.map(|p| order.map(|k| p[k]))))
}

fn stats_row(rom: &[u8], at: usize, places: [usize; 3], abilities: &[usize]) -> Res<Stats> {
    let mut out = Stats::default();
    out[..6].copy_from_slice(part(rom, at, 6)?);
    for (k, place) in (6..).zip(places.iter().chain(abilities)) {
        out[k] = u8_at(rom, at + place)?;
    }
    Ok(out)
}

pub fn base_stats_rom(rom: &[u8]) -> Res<SpeciesTable> {
    Ok(numbered(gen2::base_stats(rom)?))
}

pub fn item_pockets_rom(rom: &[u8]) -> Res<ItemPockets> {
    let pockets = gen2::Pockets::read(rom)?;
    Ok(pockets.known().map(|(i, p)| (u32::from(i), p)).collect())
}

pub fn species_names_rom(rom: &[u8]) -> Res<SpeciesNames> {
    let names = gen2::species_names(rom)?;
    Ok(numbered(names.into_iter().map(RawName::Bytes)))
}

pub fn species_table(path: &Path) -> Res<SpeciesTable> {
    if ext(path, CTR_EXTS) {
        return personal_rom(path);
    }
    let rom = std::fs::read(path)?;
    if ext(path, GBC_EXTS) {
        return base_stats_rom(&rom);
    }
    let mut out = Vec::new();
    if ext(path, GBA_EXTS) {
        let (at, dex) = (stats_table(&rom)?, Dex::read(&rom)?);
        for s in 1..=386 {
            let row = at + 28 * usize::from(dex.internal(s)?);
            out.push(stats_row(&rom, row, [19, 16, 18], &[22, 23])?);
        }
        return Ok(numbered(out));
    }
    let key = nds::title(&rom);
    if paths(&key).is_some() {
        let g = Rom4::new(rom, &key)?;
        for s in 1..=493 {
            let at = g.personal_at(s)?;
            out.push(stats_row(&g.rom, at, [19, 16, 18], &[22, 23])?);
        }
    } else {
        let g = Rom5::new(rom, &key)?;
        for s in 1..=649 {
            let at = g.personal_at(s)?;
            out.push(stats_row(&g.rom, at, [21, 18, 20], &[24, 25, 26])?);
        }
    }
    Ok(numbered(out))
}

pub fn default_pockets(data: &Path, family: &str) -> Res<HashMap<u16, u8>> {
    let raw = std::fs::read(data.join("item_pockets.json"))?;
    let all: Option<HashMap<String, HashMap<u16, u8>>> = serde_json::from_slice(&raw).ok();
    match all.and_then(|mut all| all.remove(family)) {
        Some(pockets) => Ok(pockets),
        None => refuse("item_pockets.json illisible"),
    }
}

fn pockets3(rom: &[u8]) -> Res<ItemPockets> {
    let Some(at) = crate::gen3::rom::find_items(rom) else {
        return refuse("3G : table des objets introuvable");
    };
    let last = match gba::title(rom).as_str() {
        "POKEMON FIRE" | "POKEMON LEAF" => 374,
        "POKEMON RUBY" | "POKEMON SAPP" => 348,
        _ => 376,
    };
    let mut out = ItemPockets::new();
    for i in 1..=last {
        let row = at + 44 * i;
        if usize::from(u16_at(rom, row + 14)?) == i {
            out.insert(i as u32, u8_at(rom, row + 26)?);
        }
    }
    Ok(out)
}

fn pocket(rom: &[u8], at: usize) -> Res<u8> {
    Ok((u16_at(rom, at + 8)? >> 7 & 15) as u8)
}

fn pockets4(rom: &[u8], key: &str) -> Res<ItemPockets> {
    let (path, last) = match key {
        "POKEMON D" | "POKEMON P" => ("itemtool/itemdata/item_data.narc", 464),
        "POKEMON PL" => ("itemtool/itemdata/pl_item_data.narc", 467),
        _ => ("a/0/1/7", 536),
    };
    let files = spans(rom, path)?;
    let code = arm9_read(rom)?.0;
    let entry = |t: usize, k: usize, c: usize| u16_at(&code, t + 8 * k + 2 * c).unwrap_or(0);
    let known = |t: &usize| {
        let icons = [(1, 1), (4, 4), (17, 13), (28, 24)];
        icons.iter().all(|(k, v)| entry(*t, *k, 3) == *v) && entry(*t, 1, 0) == 1
    };
    let places = (0..code.len().saturating_sub(8 * 30)).step_by(2);
    let places: Vec<usize> = places.filter(known).collect();
    let [table] = places[..] else {
        return refuse("4G : table des objets introuvable dans l'ARM9");
    };
    let mut out = ItemPockets::new();
    for i in 1..=last {
        let file = usize::from(u16_at(&code, table + 8 * i)?);
        if let Some((start, _)) = files.get(file).filter(|_| file > 0) {
            out.insert(i as u32, pocket(rom, *start)?);
        }
    }
    Ok(out)
}

pub fn item_pockets(path: &Path, data: &Path) -> Res<ItemPockets> {
    if ext(path, CTR_EXTS) {
        let pockets = default_pockets(data, rom_family(path)?.key())?;
        return Ok(pockets
            .into_iter()
            .map(|(i, p)| (u32::from(i), p))
            .collect());
    }
    let rom = std::fs::read(path)?;
    if ext(path, GBC_EXTS) {
        return item_pockets_rom(&rom);
    }
    if ext(path, GBA_EXTS) {
        return pockets3(&rom);
    }
    let key = nds::title(&rom);
    if paths(&key).is_some() {
        return pockets4(&rom, &key);
    }
    let files = spans(&rom, "a/0/2/4")?;
    let rows = files.iter().skip(1).map(|(start, _)| pocket(&rom, *start));
    Ok(numbered(rows.collect::<Res<Vec<u8>>>()?))
}

fn names3(rom: &[u8]) -> Res<SpeciesNames> {
    let mut wanted = gba::encode("PIKACHU");
    wanted.push(0xFF);
    let starts = find_all(rom, &wanted).into_iter();
    let mut starts = starts.filter_map(|at| at.checked_sub(11 * 25));
    let first = starts.find(|at| {
        let before = rom.get(at + 10).copied();
        matches!(before, Some(0xFF | 0)) && rom.get(at + 11) != Some(&0xFF)
    });
    let Some(at) = first else {
        return refuse("3G : noms des Pokémon introuvables");
    };
    let dex = Dex::read(rom)?;
    let mut out = Vec::new();
    for s in 1..=386 {
        let row = part(rom, at + 11 * usize::from(dex.internal(s)?), 11)?;
        let name = row.iter().take_while(|b| **b != 0xFF).take(10);
        out.push(RawName::Bytes(name.copied().collect()));
    }
    Ok(numbered(out))
}

fn shown(line: &[u16]) -> Vec<u16> {
    line.iter().copied().filter(|c| *c != END).collect()
}

fn short(lines: &[Vec<u16>], last: usize, read: impl Fn(&[u16]) -> Vec<u16>) -> SpeciesNames {
    let names = lines.iter().skip(1).take(last).map(|line| {
        let mut name = read(line);
        name.truncate(10);
        RawName::Codes(name)
    });
    numbered(names)
}

fn names4(rom: &[u8], path: &str, pikachu: Option<&[u16]>) -> Res<SpeciesNames> {
    for bank in Narc::open(rom, path)?.members {
        let Ok(bank) = Messages::parse(&bank) else {
            continue;
        };
        if bank.lines.len() > 493 && Some(&shown(&bank.lines[25])[..]) == pikachu {
            return Ok(short(&bank.lines, 493, shown));
        }
    }
    refuse("4G : noms des Pokémon introuvables")
}

fn names5(rom: &[u8], path: &str) -> Res<SpeciesNames> {
    let read = |line: &[u16]| shown(&decompress(line));
    let wanted: Vec<u16> = "Pikachu".encode_utf16().collect();
    for bank in Narc::open(rom, path)?.members {
        let Ok(bank) = TextBank::parse(&bank) else {
            continue;
        };
        let names = bank.blocks.first().filter(|b| b.len() > 649);
        if let Some(names) = names.filter(|n| read(&n[25]) == wanted) {
            return Ok(short(names, 649, read));
        }
    }
    refuse("5G : noms des Pokémon introuvables")
}

pub fn species_names_raw(path: &Path, pikachu: Option<&[u16]>) -> Res<Option<SpeciesNames>> {
    if ext(path, CTR_EXTS) {
        return Ok(None);
    }
    let rom = std::fs::read(path)?;
    if ext(path, GBC_EXTS) {
        return species_names_rom(&rom).map(Some);
    }
    if ext(path, GBA_EXTS) {
        return names3(&rom).map(Some);
    }
    let key = nds::title(&rom);
    if let Some(p) = paths(&key) {
        return names4(&rom, p.msg, pikachu).map(Some);
    }
    match crate::gen5::rom::paths(&key) {
        Some(_) => names5(&rom, "a/0/0/2").map(Some),
        None => Err(RomError::Missing(key)),
    }
}

pub(crate) enum Reader {
    Two(Rom2),
    Three(Rom3),
    Four(Rom4),
    Five(Rom5),
}

impl Reader {
    pub(crate) fn open(rom: Vec<u8>, generation: u8) -> Res<Self> {
        let key = nds::title(&rom);
        Ok(match generation {
            2 => Self::Two(Rom2::new(rom)?),
            3 => {
                let key = gba::title(&rom);
                Self::Three(Rom3::new(rom, &key)?)
            }
            4 => Self::Four(Rom4::new(rom, &key)?),
            _ => Self::Five(Rom5::new(rom, &key)?),
        })
    }

    pub(crate) fn rom(&self) -> &[u8] {
        match self {
            Self::Two(g) => &g.rom,
            Self::Three(g) => &g.rom,
            Self::Four(g) => &g.rom,
            Self::Five(g) => &g.rom,
        }
    }
}

fn rules(g: &impl Game) -> Res<TradeRules> {
    let last = g.limits().species;
    let mut out = TradeRules::new();
    for s in 1..=last {
        for evo in g.evolutions(s)? {
            if (5..=7).contains(&evo.method) && (1..=last).contains(&evo.target) {
                let item = if evo.method == 6 { evo.param } else { 0 };
                let row = out.entry(u32::from(s)).or_default();
                row.push((u32::from(evo.target), item));
            }
        }
    }
    Ok(out)
}

pub fn trade_evolution_rules(path: &Path, generation: u8) -> Res<TradeRules> {
    if generation >= 6 {
        let cart = Cart::load(Disk::open(path)?)?;
        return rules(&CtrData::open(&cart)?);
    }
    match Reader::open(std::fs::read(path)?, generation)? {
        Reader::Two(g) => rules(&g),
        Reader::Three(g) => rules(&g),
        Reader::Four(g) => rules(&g),
        Reader::Five(g) => rules(&g),
    }
}
