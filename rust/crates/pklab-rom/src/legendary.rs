use crate::capture::tables::ULTRA_BEASTS;
use crate::tables::common::LEGENDARIES;
use crate::tables::ctr::LEGENDARIES_7;

pub fn is_legendary(species: i64) -> bool {
    u16::try_from(species).is_ok_and(|species| {
        let is_listed = LEGENDARIES.contains(&species) || LEGENDARIES_7.contains(&species);
        is_listed && !ULTRA_BEASTS.contains(&species)
    })
}
