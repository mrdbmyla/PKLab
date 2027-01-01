use super::Shown;
use crate::engine::ability_and_nature;
use crate::mon::{Genes, Mon};

pub fn finalize(shown: &Shown, shiny_threshold: u32) -> Mon {
    let raw = &shown.mon;
    let (ability, nature) = ability_and_nature(raw.species, raw.pid, raw.ability_slot);
    let halves = |value: u32| (value >> 16) ^ (value & 0xFFFF);
    Mon {
        species: raw.species,
        level: Some(raw.level),
        hp: raw.hp,
        hp_max: Some(raw.hp_max),
        ability,
        nature,
        genes: Some(Genes::Ivs(raw.ivs)),
        evs: Some(raw.evs),
        pid: Some(raw.pid),
        shiny: halves(raw.trainer) ^ halves(raw.pid) < shiny_threshold,
        status: raw.status,
        moves: Some(raw.moves),
        pp: Some(raw.pp),
        stages: shown.stages,
        trainer: Some((raw.trainer as u16, (raw.trainer >> 16) as u16)),
        egg: raw.egg,
        item: raw.item,
        ..Mon::default()
    }
}
