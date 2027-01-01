use super::RawMon;
use crate::mon::{Genes, Mon, Spread};

const SHINY_ATTACK: [u8; 8] = [2, 3, 6, 7, 10, 11, 14, 15];

pub fn finalize(raw: &RawMon) -> Mon {
    let [atk, def, spe, spc] = raw.dvs();
    let hp = (atk & 1) << 3 | (def & 1) << 2 | (spe & 1) << 1 | (spc & 1);
    Mon {
        species: raw.species.into(),
        level: Some(raw.level),
        hp: raw.hp,
        hp_max: Some(raw.hp_max),
        genes: Some(Genes::Dvs(Spread {
            hp,
            atk,
            def,
            spa: spc,
            spd: spc,
            spe,
        })),
        shiny: [def, spe, spc] == [10; 3] && SHINY_ATTACK.contains(&atk),
        status: raw.status.into(),
        moves: Some(raw.moves.map(u16::from)),
        pp: Some(raw.pp),
        stages: raw.stages,
        active: raw.active,
        trainer: raw.trainer.map(|trainer| (trainer, 0)),
        original_trainer: raw.original_trainer,
        egg: raw.egg,
        item: raw.item.into(),
        ..Mon::default()
    }
}
