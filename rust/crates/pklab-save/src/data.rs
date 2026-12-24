use crate::error::{Error, Result};
use crate::family::Family;
use crate::tables;
use std::collections::BTreeMap;
use std::sync::OnceLock;

#[allow(clippy::type_complexity)]
mod built {
    include!(concat!(env!("OUT_DIR"), "/game_data.rs"));
}

pub type Stats = [u8; 12];
pub type SpeciesTable = BTreeMap<u32, Stats>;
pub type ItemPockets = BTreeMap<u32, u8>;
pub type TradeRules = BTreeMap<u32, Vec<(u32, u16)>>;

pub const GROWTH: usize = 6;
pub const GENDER: usize = 7;
pub const FRIENDSHIP: usize = 8;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RawName {
    Bytes(Vec<u8>),
    Codes(Vec<u16>),
}

pub type SpeciesNames = BTreeMap<u32, RawName>;

fn by_key<K: Ord + Copy, V>(table: &'static [(K, V)], key: K) -> Option<&'static V> {
    table
        .binary_search_by_key(&key, |(known, _)| *known)
        .ok()
        .and_then(|at| table.get(at))
        .map(|(_, value)| value)
}

fn listed<K: PartialEq, V: Copy>(table: &'static [(K, V)], key: &K) -> Option<V> {
    table
        .iter()
        .find(|(known, _)| known == key)
        .map(|(_, value)| *value)
}

pub fn base_table(gen: u8) -> &'static SpeciesTable {
    static TABLES: OnceLock<BTreeMap<u8, SpeciesTable>> = OnceLock::new();
    static EMPTY: SpeciesTable = SpeciesTable::new();
    TABLES
        .get_or_init(|| {
            built::BASE_STATS
                .iter()
                .map(|(gen, rows)| (*gen, rows.iter().copied().collect()))
                .collect()
        })
        .get(&gen)
        .unwrap_or(&EMPTY)
}

pub fn chosen_table(gen: u8, table: Option<&SpeciesTable>) -> &SpeciesTable {
    table
        .filter(|table| !table.is_empty())
        .unwrap_or_else(|| base_table(gen))
}

pub fn move_pp(gen: u8, number: u16) -> u8 {
    listed(built::MOVE_PP, &gen)
        .and_then(|moves| by_key(moves, number))
        .copied()
        .unwrap_or(0)
}

pub fn moves_pp(gen: u8, moves: &[u16; 4]) -> [u8; 4] {
    moves.map(|number| if number == 0 { 0 } else { move_pp(gen, number) })
}

pub fn item_pockets_default(family: Family) -> ItemPockets {
    listed(built::ITEM_POCKETS, &family.as_str())
        .unwrap_or_default()
        .iter()
        .map(|(item, pocket)| (u32::from(*item), *pocket))
        .collect()
}

pub fn gen4_char(code: u16) -> Option<char> {
    by_key(built::GEN4_CHARS, code).copied()
}

pub fn gen4_code(glyph: char) -> Option<u16> {
    by_key(built::GEN4_CODES, glyph).copied()
}

fn version_group(gen: u8, family: Family) -> u8 {
    match gen {
        2 => 4,
        3 => 6,
        4 => 9,
        5 => 14,
        6 if family == Family::Xy => 15,
        6 => 16,
        _ if family == Family::Sm => 17,
        _ => 18,
    }
}

pub fn species_name(gen: u8, family: Family, species: u32) -> Result<&'static str> {
    listed(built::NAMES, &version_group(gen, family))
        .and_then(|names| by_key(names, species))
        .copied()
        .ok_or_else(|| Error::key(format!("'{species}'")))
}

pub fn trade_evolution_rules_default(gen: u8, family: Family) -> TradeRules {
    listed(built::TRADES, &version_group(gen, family))
        .unwrap_or_default()
        .iter()
        .map(|(species, rules)| (*species, rules.to_vec()))
        .collect()
}

pub fn gen3_national(internal: u16) -> Option<u32> {
    match internal {
        0 => None,
        1..=251 => Some(u32::from(internal)),
        _ => by_key(tables::GEN3_TO_NATIONAL, internal).map(|national| u32::from(*national)),
    }
}

pub fn gen3_internal(national: i64) -> Result<u16> {
    (1..412)
        .find(|internal| gen3_national(*internal).map(i64::from) == Some(national))
        .ok_or_else(|| Error::value(format!("espèce {national} inconnue en 3G")))
}

pub fn exp_for_level(growth: u8, level: u32) -> u32 {
    if level <= 1 {
        return level;
    }
    let n = i64::from(level.min(1000));
    let cube = n * n * n;
    let exp = match growth {
        0 => cube,
        1 if n <= 50 => cube * (100 - n) / 50,
        1 if n <= 68 => cube * (150 - n) / 100,
        1 if n <= 98 => cube * ((1911 - 10 * n) / 3) / 500,
        1 => (cube * (160 - n)).div_euclid(100),
        2 if n <= 15 => cube * ((n + 1) / 3 + 24) / 50,
        2 if n <= 36 => cube * (n + 14) / 50,
        2 => cube * (n / 2 + 32) / 50,
        3 => (6 * cube / 5 - 15 * n * n + 100 * n - 140).max(0),
        4 => 4 * cube / 5,
        _ => 5 * cube / 4,
    };
    exp.max(0) as u32
}

pub fn level_for_exp(growth: u8, exp: u32) -> u32 {
    let mut level = 1;
    while level < 100 && exp_for_level(growth, level + 1) <= exp {
        level += 1;
    }
    level
}
