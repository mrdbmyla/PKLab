use crate::error::Res;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Move {
    pub kind: u8,
    pub cat: u8,
    pub power: u8,
    pub acc: u8,
    pub pp: u8,
}

impl Move {
    pub fn attacks(&self) -> bool {
        self.cat != 0 && self.power > 1
    }

    pub fn strong(&self) -> bool {
        self.cat != 0 && self.power >= 70
    }

    pub fn accuracy(&self) -> f64 {
        if (1..=100).contains(&self.acc) {
            f64::from(self.acc)
        } else {
            100.0
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Evo {
    pub method: u16,
    pub param: u16,
    pub target: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    pub species: u16,
    pub moves: u16,
    pub abilities: u16,
    pub types: u8,
}

pub type Learnset = Vec<(u16, u16)>;

pub trait Game {
    fn limits(&self) -> Limits;
    fn tm_count(&self) -> u32;
    fn hm_count(&self) -> u32;
    fn max_item(&self) -> u16;
    fn has_move_category(&self) -> bool {
        true
    }
    fn banned_moves(&self) -> &[u16] {
        &[]
    }
    fn banned_abilities(&self) -> &[u16] {
        &[]
    }
    fn legendaries(&self) -> Vec<u16> {
        crate::tables::common::LEGENDARIES.to_vec()
    }
    fn held_item_pool(&self) -> Res<Vec<u16>> {
        Ok(crate::tables::common::HELD_ITEMS
            .iter()
            .copied()
            .filter(|i| *i <= self.max_item())
            .collect())
    }

    fn stats(&self, s: u16) -> Res<Vec<u8>>;
    fn set_stats(&mut self, s: u16, stats: &[u8]) -> Res<()>;
    fn types(&self, s: u16) -> Res<(u8, u8)>;
    fn set_types(&mut self, s: u16, types: (u8, u8)) -> Res<()>;
    fn abilities(&self, s: u16) -> Res<[u16; 3]>;
    fn set_abilities(&mut self, s: u16, abilities: [u16; 3]) -> Res<()>;
    fn tm_bits(&self, s: u16) -> Res<u128>;
    fn set_tm_bits(&mut self, s: u16, bits: u128) -> Res<()>;
    fn set_growth(&mut self, s: u16, curve: u8) -> Res<()>;
    fn raise_catch_rate(&mut self, s: u16, rate: u8) -> Res<()>;
    fn set_held_items(&mut self, s: u16, items: [u16; 3]) -> Res<()>;
    fn learnset(&self, s: u16) -> Res<Learnset>;
    fn set_learnset(&mut self, s: u16, entries: &[(u16, u16)]) -> Res<()>;
    fn evolutions(&self, s: u16) -> Res<Vec<Evo>>;
    fn set_evo(&mut self, s: u16, slot: usize, evo: Evo) -> Res<()>;
    fn set_evo_target(&mut self, s: u16, slot: usize, target: u16) -> Res<()>;
    fn clear_evolutions(&mut self, s: u16) -> Res<()>;
    fn move_data(&self, m: u16) -> Res<Move>;
    fn set_move(&mut self, m: u16, data: Move) -> Res<()>;

    fn bst(&self, s: u16) -> Res<i64> {
        Ok(self.stats(s)?.into_iter().map(i64::from).sum())
    }

    fn type_list(&self, s: u16) -> Res<Vec<u8>> {
        let (a, b) = self.types(s)?;
        Ok(if a == b { vec![a] } else { vec![a, b] })
    }

    fn next_stages(&self, s: u16) -> Res<Vec<u16>> {
        let last = self.limits().species;
        Ok(self
            .evolutions(s)?
            .into_iter()
            .filter(|e| e.method != 0 && (1..=last).contains(&e.target))
            .map(|e| e.target)
            .collect())
    }
}
