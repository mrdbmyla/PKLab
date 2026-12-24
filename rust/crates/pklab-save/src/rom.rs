use crate::data::{
    gen4_code, item_pockets_default, trade_evolution_rules_default, ItemPockets, SpeciesNames,
    SpeciesTable, TradeRules,
};
use crate::error::Result;
use crate::family::Family;
use pklab_rom::ctr::family::Family as CtrFamily;
use pklab_rom::rom_finder::is_ctr;
use pklab_rom::rom_read;
use std::path::Path;

pub use rom_read::rom_game_key;

pub fn rom_family(path: &Path) -> Result<Family> {
    Ok(match rom_read::rom_family(path)? {
        CtrFamily::Xy => Family::Xy,
        CtrFamily::Oras => Family::Oras,
        CtrFamily::Sm => Family::Sm,
        CtrFamily::Usum => Family::Usum,
    })
}

pub fn personal_rom(path: &Path) -> Result<SpeciesTable> {
    Ok(rom_read::personal_rom(path)?)
}

pub fn species_table(path: &Path) -> Result<SpeciesTable> {
    Ok(rom_read::species_table(path)?)
}

pub fn item_pockets(path: &Path) -> Result<ItemPockets> {
    if is_ctr(path) {
        return Ok(item_pockets_default(rom_family(path)?));
    }
    Ok(rom_read::item_pockets(path, Path::new(""))?)
}

pub fn species_names_raw(path: &Path) -> Result<Option<SpeciesNames>> {
    let pikachu: Option<Vec<u16>> = "PIKACHU".chars().map(gen4_code).collect();
    Ok(rom_read::species_names_raw(path, pikachu.as_deref())?)
}

pub fn trade_evolution_rules(rom: Option<&Path>, gen: u8, family: Family) -> Result<TradeRules> {
    match rom {
        Some(path) => Ok(rom_read::trade_evolution_rules(path, gen)?),
        None => Ok(trade_evolution_rules_default(gen, family)),
    }
}

pub fn base_stats_rom(rom: &[u8]) -> Result<SpeciesTable> {
    Ok(rom_read::base_stats_rom(rom)?)
}

pub fn moves_offset(rom: &[u8]) -> Result<usize> {
    Ok(rom_read::moves_offset(rom)?)
}

pub fn item_pockets_rom(rom: &[u8]) -> Result<ItemPockets> {
    Ok(rom_read::item_pockets_rom(rom)?)
}

pub fn species_names_rom(rom: &[u8]) -> Result<SpeciesNames> {
    Ok(rom_read::species_names_rom(rom)?)
}
