use crate::data::{exp_for_level, level_for_exp, ItemPockets, SpeciesTable, GROWTH};
use crate::error::Result;
use crate::family::{dex_max, Family};
use crate::gen2;
use crate::mon::{Decoded, Mon};
use crate::save::type_error;
use std::collections::BTreeSet;

pub fn move_max(gen: u8, family: Family) -> u16 {
    match gen {
        2 => gen2::MOVE_MAX,
        3 => 354,
        4 => 467,
        5 => 559,
        6 => 621,
        _ if family == Family::Sm => 719,
        _ => 728,
    }
}

fn is_held_z(family: Family, item: u16) -> bool {
    matches!(item, 776..=794 | 798..=806 | 836)
        || (family != Family::Sm && (921..927).contains(&item))
}

pub fn unknown_species() -> crate::error::Error {
    type_error("'<=' not supported between instances of 'int' and 'NoneType'")
}

fn mon_warnings(
    gen: u8,
    mon: &Mon,
    table: Option<&SpeciesTable>,
    pockets: Option<&ItemPockets>,
    family: Family,
) -> Result<Vec<String>> {
    let mut out = Vec::new();
    if gen != 2 {
        let species = mon.species.ok_or_else(unknown_species)?;
        let max = match gen {
            7 if family == Family::Sm => 802,
            7 => 807,
            _ => dex_max(gen),
        };
        if !(1..=max).contains(&species) {
            out.push(format!("espèce {species} inconnue en {gen}G"));
        }
        let effort: u32 = mon.evs.iter().map(|ev| u32::from(*ev)).sum();
        if effort > 510 {
            out.push(format!("EV : {effort} au total (510 maximum)"));
        }
    }
    let moves: Vec<u16> = mon.moves.iter().copied().filter(|mv| *mv != 0).collect();
    if moves.is_empty() {
        out.push("aucune attaque".into());
    }
    if moves.iter().collect::<BTreeSet<_>>().len() != moves.len() {
        out.push("la même attaque deux fois".into());
    }
    if moves.iter().any(|mv| *mv > move_max(gen, family)) {
        out.push("attaque inconnue dans ce jeu".into());
    }
    if let Some(pockets) = pockets.filter(|_| mon.item != 0) {
        let known =
            pockets.contains_key(&u32::from(mon.item)) || (gen == 7 && is_held_z(family, mon.item));
        if !known {
            out.push("objet tenu inconnu dans ce jeu".into());
        }
    }
    if gen != 2 && mon.nature.is_some_and(|nature| nature >= 25) {
        out.push("nature invalide".into());
    }
    let stats = mon
        .species
        .and_then(|species| table?.get(&species))
        .filter(|_| !mon.egg);
    if let Some(stats) = stats {
        let level = level_for_exp(stats[GROWTH], mon.exp);
        if let Some(shown) = mon.level.filter(|shown| *shown != 0) {
            if u32::from(shown) != level {
                out.push(format!("niveau {shown} mais expérience du niveau {level}"));
            }
        }
        if mon.exp > exp_for_level(stats[GROWTH], 100) {
            out.push("expérience au-delà du niveau 100".into());
        }
    }
    Ok(out)
}

pub fn check_mon(
    gen: u8,
    mon: Option<&Decoded>,
    table: Option<&SpeciesTable>,
    pockets: Option<&ItemPockets>,
    family: Family,
) -> Result<Vec<String>> {
    match mon {
        None => Ok(Vec::new()),
        Some(Decoded::Good(mon)) => mon_warnings(gen, mon, table, pockets, family),
        Some(Decoded::Bad { .. }) if gen == 2 => Ok(vec!["données illisibles".into()]),
        Some(Decoded::Bad { .. }) => Ok(vec!["données abîmées (somme de contrôle fausse)".into()]),
    }
}
