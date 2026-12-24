use crate::place::{key_of, map_code, Key};
use std::collections::{BTreeMap, HashMap};

pub type MapKey = (u8, u8);
pub type Neighbours = BTreeMap<MapKey, (i32, i32)>;
pub type Links = BTreeMap<MapKey, Neighbours>;

pub fn code(game: &str, (group, map): MapKey) -> u32 {
    map_code(game, &format!("({group}, {map})"))
}

pub fn offsets(game: &str, near: &Neighbours) -> HashMap<Key, (i32, i32)> {
    let near = near.iter();
    near.map(|(map, offset)| (key_of(code(game, *map)), *offset))
        .collect()
}

const ROM_BASE: u32 = 0x0800_0000;
const GEN2_GROUPS: usize = 26;
const BANK: usize = 0x4000;
const MAP_SIZE: usize = 9;

fn array<const N: usize>(rom: &[u8], at: usize) -> Option<[u8; N]> {
    rom.get(at..at.checked_add(N)?)?.try_into().ok()
}

fn half(rom: &[u8], at: usize) -> Option<usize> {
    array(rom, at).map(|raw| usize::from(u16::from_le_bytes(raw)))
}

fn word(rom: &[u8], at: usize) -> Option<i32> {
    array(rom, at).map(i32::from_le_bytes)
}

pub(crate) fn pointer(rom: &[u8], at: usize) -> Option<usize> {
    let value = u32::from_le_bytes(array(rom, at)?);
    let offset = value.checked_sub(ROM_BASE)? as usize;
    (offset < rom.len()).then_some(offset)
}

struct Header {
    width: i32,
    height: i32,
    connections: Option<usize>,
}

fn header(rom: &[u8], at: usize) -> Option<Header> {
    let raw = word(rom, at + 12)?;
    array::<0x1C>(rom, at)?;
    let connections = pointer(rom, at + 12);
    let layout = pointer(rom, at)?;
    pointer(rom, at + 4)?;
    pointer(rom, at + 8)?;
    if raw != 0 && connections.is_none() {
        return None;
    }
    let (width, height) = (word(rom, layout)?, word(rom, layout + 4)?);
    let sound = (1..=255).contains(&width) && (1..=255).contains(&height);
    sound.then_some(Header {
        width,
        height,
        connections,
    })
}

fn group(rom: &[u8], at: usize) -> Option<usize> {
    let first = pointer(rom, at)?;
    header(rom, pointer(rom, first)?)?;
    Some(first)
}

fn groups(rom: &[u8]) -> Option<Vec<usize>> {
    let mut best: Vec<usize> = vec![];
    for start in (0..rom.len().saturating_sub(43)).step_by(4) {
        if rom.get(start + 3) != Some(&8) {
            continue;
        }
        let found: Vec<usize> = (0..64)
            .map_while(|index| group(rom, start + 4 * index))
            .collect();
        if found.len() >= 20 && found.len() > best.len() {
            best = found;
        }
    }
    (!best.is_empty()).then_some(best)
}

fn advance_neighbours(rom: &[u8], maps: &BTreeMap<MapKey, Header>, key: MapKey) -> Neighbours {
    let mut out = Neighbours::new();
    let Some(here) = maps.get(&key) else {
        return out;
    };
    let list = here.connections.and_then(|at| {
        let total = word(rom, at)?;
        let items = pointer(rom, at + 4)?;
        (1..=8).contains(&total).then_some((total as usize, items))
    });
    let (total, items) = list.unwrap_or_default();
    for index in 0..total {
        let Some(entry) = array::<12>(rom, items + 12 * index) else {
            break;
        };
        let [direction, _, _, _, a, b, c, d, group, map, ..] = entry;
        let shift = i32::from_le_bytes([a, b, c, d]);
        let other = (group, map);
        let Some(there) = maps.get(&other).filter(|_| other != key) else {
            continue;
        };
        let offset = match direction {
            1 => (shift, here.height),
            2 => (shift, -there.height),
            3 => (-there.width, shift),
            4 => (here.width, shift),
            _ => continue,
        };
        out.insert(other, offset);
    }
    out
}

pub fn advance_links(rom: &[u8]) -> Option<Links> {
    let groups = groups(rom)?;
    let mut maps = BTreeMap::new();
    for (index, base) in groups.iter().enumerate() {
        let next = groups.get(index + 1).filter(|next| *next > base);
        let limit = next.map_or(160, |next| (next - base).div_ceil(4).min(160));
        for map in 0..limit {
            let Some(found) = pointer(rom, base + 4 * map).and_then(|at| header(rom, at)) else {
                break;
            };
            maps.insert((index as u8, map as u8), found);
        }
    }
    let neighbours = |key: &MapKey| (*key, advance_neighbours(rom, &maps, *key));
    Some(maps.keys().map(neighbours).collect())
}

fn color_groups(rom: &[u8]) -> Option<(usize, Vec<usize>)> {
    (0..rom.len().saturating_sub(2 * GEN2_GROUPS)).find_map(|at| {
        if half(rom, at)? != at % BANK + BANK + 2 * GEN2_GROUPS {
            return None;
        }
        let pointers: Vec<usize> = (0..GEN2_GROUPS)
            .map_while(|index| half(rom, at + 2 * index))
            .collect();
        let banked = pointers.iter().all(|at| (BANK..2 * BANK).contains(at));
        let spaced = pointers.windows(2).all(|pair| match pair {
            [a, b] => b > a && (b - a) % MAP_SIZE == 0,
            _ => false,
        });
        (banked && spaced).then_some((at / BANK, pointers))
    })
}

fn last_group_size(rom: &[u8], start: usize) -> usize {
    let sound = |index: &usize| {
        let map = array::<MAP_SIZE>(rom, start + MAP_SIZE * index);
        map.is_some_and(|[bank, _, _, low, high, ..]| {
            let at = usize::from(u16::from_le_bytes([low, high]));
            (1..0x80).contains(&bank) && (BANK..2 * BANK).contains(&at)
        })
    };
    (0..40).take_while(sound).count()
}

fn attributes(rom: &[u8]) -> Option<BTreeMap<MapKey, usize>> {
    let (bank, pointers) = color_groups(rom)?;
    let mut out = BTreeMap::new();
    for (group, pointer) in pointers.iter().enumerate() {
        let start = bank * BANK + pointer - BANK;
        let count = match pointers.get(group + 1) {
            Some(next) => (next - pointer) / MAP_SIZE,
            None => last_group_size(rom, start),
        };
        for map in 0..count {
            let header = start + MAP_SIZE * map;
            let bank = usize::from(*rom.get(header)?);
            let at = (bank * BANK + half(rom, header + 3)?).checked_sub(BANK);
            if let Some(at) = at.filter(|at| at + 12 <= rom.len()) {
                out.insert((group as u8 + 1, map as u8 + 1), at);
            }
        }
    }
    Some(out)
}

fn color_neighbours(rom: &[u8], maps: &BTreeMap<MapKey, usize>, key: MapKey) -> Neighbours {
    let mut out = Neighbours::new();
    let Some(at) = maps.get(&key) else {
        return out;
    };
    let Some([_, height, width, .., flags]) = array::<12>(rom, *at) else {
        return out;
    };
    let mut entries = (1..).map(|index| at + 12 * index);
    for side in [8, 4, 2, 1].into_iter().filter(|side| flags & side != 0) {
        let Some(entry) = entries.next().and_then(|at| array::<12>(rom, at)) else {
            break;
        };
        let [group, map, _, _, _, _, _, _, y, x, _, _] = entry;
        let other = (group, map);
        if !maps.contains_key(&other) || other == key {
            continue;
        }
        let (down, across) = (i32::from(y as i8), i32::from(x as i8));
        let offset = match side {
            8 => (-across, -i32::from(y) - 1),
            4 => (-across, 2 * i32::from(height)),
            2 => (-across - 1, -down),
            _ => (2 * i32::from(width), -down),
        };
        out.insert(other, offset);
    }
    out
}

pub fn color_links(rom: &[u8]) -> Option<Links> {
    let maps = attributes(rom)?;
    let neighbours = |key: &MapKey| (*key, color_neighbours(rom, &maps, *key));
    Some(maps.keys().map(neighbours).collect())
}

pub fn map_links(generation: u8, rom: &[u8]) -> Links {
    let found = match generation {
        2 => color_links(rom),
        3 => advance_links(rom),
        _ => None,
    };
    found.unwrap_or_default()
}
