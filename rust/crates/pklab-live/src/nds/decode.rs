use crate::bytes::{array, u16_at, u32_at};
use crate::engine::{modern_ability, nature_name};
use crate::mon::{Genes, Mon, Spread};
use pklab_save::pk::pk45_unpack;

pub const HEAD: usize = 0x94;
const LAST_SPECIES: u16 = 649;

pub(crate) fn party_status(number: u16) -> u32 {
    match number & 0xFF {
        1 => 0x40,
        2 => 1,
        3 => 0x20,
        4 => 0x10,
        5 => 0x08,
        _ => 0,
    }
}

pub(crate) fn individual_values(word: u32) -> Spread {
    let value = |index: u32| (word >> (5 * index) & 31) as u8;
    Spread {
        hp: value(0),
        atk: value(1),
        def: value(2),
        spe: value(3),
        spa: value(4),
        spd: value(5),
    }
}

pub fn decode(raw: &[u8], gen: u8, shiny_threshold: u32) -> Option<Mon> {
    let pk = pk45_unpack(raw.get(..HEAD)?).ok()?;
    let pid = u32_at(raw, 0).filter(|pid| *pid != 0)?;
    let ([growth, attacks, _, _], extra) = (&pk.parts, &pk.tail);
    let species = u16_at(growth, 0).filter(|id| (1..=LAST_SPECIES).contains(id))?;
    let (tid, sid) = (u16_at(growth, 4)?, u16_at(growth, 6)?);
    let [hp_ev, atk_ev, def_ev, spe_ev, spa_ev, spd_ev] = array(growth, 0x10)?;
    let status = u16_at(extra, 0)?;
    let hp_max = u16_at(extra, 8)?;
    let [level] = array(extra, 4)?;
    let nature = if gen == 4 {
        (pid % 25) as u8
    } else {
        *attacks.get(0x19)?
    };
    let hidden = attacks.get(0x1A)? & 1 == 1;
    let halves = |value: u32| (value >> 16) ^ (value & 0xFFFF);
    Some(Mon {
        species,
        level: (1..=100).contains(&level).then_some(level),
        hp: u16_at(extra, 6)?,
        hp_max: (1..=2000).contains(&hp_max).then_some(hp_max),
        ability: modern_ability(species, pid, gen, hidden),
        ability_id: growth.get(13).copied(),
        nature: nature_name(nature),
        genes: Some(Genes::Ivs(individual_values(u32_at(attacks, 0x10)?))),
        evs: Some(Spread {
            hp: hp_ev,
            atk: atk_ev,
            def: def_ev,
            spa: spa_ev,
            spd: spd_ev,
            spe: spe_ev,
        }),
        pid: Some(pid),
        trainer: Some((tid, sid)),
        item: u16_at(growth, 2)?,
        egg: u32_at(attacks, 0x10)? & (1 << 30) != 0,
        shiny: u32::from(tid ^ sid) ^ halves(pid) < shiny_threshold,
        status: if gen == 5 {
            party_status(status)
        } else {
            u32::from(status & 0xFF)
        },
        moves: Some([0, 2, 4, 6].map(|at| u16_at(attacks, at).unwrap_or_default())),
        pp: array(attacks, 8),
        ..Mon::default()
    })
}
