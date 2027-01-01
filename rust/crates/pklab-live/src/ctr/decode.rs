use crate::bytes::{array, u16_at, u32_at};
use crate::engine::{nature_name, slot_ability};
use crate::mon::{Genes, Mon, Sex, Spread};
use crate::nds::{individual_values, party_status};
use pklab_save::pk::{pk6_decrypt, pk6_sum_ok, PK6_BOX};

pub const STATS: usize = 0x158;
pub const STATS_SIZE: usize = 28;
pub const LAST_SPECIES: u16 = 807;
pub(super) const EGG: u32 = 1 << 30;
const SHINY_THRESHOLD: u32 = 16;

pub(super) fn crypt(data: &[u8], mut seed: u32) -> Vec<u8> {
    let mut out = data.to_vec();
    for pair in out.as_chunks_mut().0 {
        seed = seed.wrapping_mul(0x41C6_4E6D).wrapping_add(0x6073);
        *pair = (u16::from_le_bytes(*pair) ^ (seed >> 16) as u16).to_le_bytes();
    }
    out
}

pub fn decode(raw: &[u8], stats_at: usize) -> Option<Mon> {
    let stored = raw.get(..PK6_BOX)?;
    if stored.iter().all(|byte| *byte == 0) {
        return None;
    }
    let pk = pk6_decrypt(stored);
    if !pk6_sum_ok(&pk) {
        return None;
    }
    let species = u16_at(&pk, 8).filter(|id| (1..=LAST_SPECIES).contains(id))?;
    let stats = crypt(raw.get(stats_at..stats_at + STATS_SIZE)?, u32_at(raw, 0)?);
    let [level] = array(&stats, 4)?;
    let (hp, hp_max) = (u16_at(&stats, 8)?, u16_at(&stats, 10)?);
    if !(1..=100).contains(&level) || !(1..=999).contains(&hp_max) || hp > hp_max {
        return None;
    }
    let (tid, sid) = (u16_at(&pk, 0x0C)?, u16_at(&pk, 0x0E)?);
    let pid = u32_at(&pk, 0x18)?;
    let [slot] = array(&pk, 0x15)?;
    let [nature, look, hp_ev, atk_ev, def_ev, spe_ev, spa_ev, spd_ev] = array(&pk, 0x1C)?;
    let genes = u32_at(&pk, 0x74)?;
    let halves = (pid >> 16) ^ (pid & 0xFFFF);
    Some(Mon {
        species,
        form: look >> 3,
        level: Some(level),
        hp,
        hp_max: Some(hp_max),
        ability: slot_ability(species, slot),
        nature: nature_name(nature),
        genes: Some(Genes::Ivs(individual_values(genes))),
        evs: Some(Spread {
            hp: hp_ev,
            atk: atk_ev,
            def: def_ev,
            spa: spa_ev,
            spd: spd_ev,
            spe: spe_ev,
        }),
        fixed_hidden_power: true,
        pid: Some(pid),
        trainer: Some((tid, sid)),
        shiny: u32::from(tid ^ sid) ^ halves < SHINY_THRESHOLD,
        status: party_status(u16_at(&stats, 0)?),
        sex: match look >> 1 & 3 {
            0 => Some(Sex::Male),
            1 => Some(Sex::Female),
            _ => None,
        },
        egg: genes & EGG != 0,
        item: u16_at(&pk, 0x0A)?,
        ..Mon::default()
    })
}
