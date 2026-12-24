use crate::error::{refuse, Res, RomError};
use crate::tables::ctr::{LAYOUTS6, LAYOUTS7, SHARED};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    Xy,
    Oras,
    Sm,
    Usum,
}

pub struct Shared {
    pub moves: &'static str,
    pub max_ability: u16,
    pub hm_count: u32,
    pub max_item: u16,
    pub tm_order: &'static [&'static str],
    pub field_tms: &'static [&'static str],
    pub shop_sig: &'static [u16],
    pub names: &'static str,
    pub langs: &'static [u8],
    pub name_texts: &'static [usize],
    pub steps: &'static [&'static [usize]],
    pub text_end: usize,
}

pub struct StarterText {
    pub text: &'static [&'static str],
    pub game: &'static [&'static str],
    pub species: usize,
    pub types: usize,
    pub edits: &'static [(usize, &'static [usize])],
}

pub struct Layout6 {
    pub personal: &'static str,
    pub personal_size: usize,
    pub evolution: &'static str,
    pub learnsets: &'static str,
    pub zones: &'static str,
    pub zone_table: usize,
    pub zone_start: usize,
    pub text: &'static str,
    pub zone_names: usize,
    pub tr_data: &'static str,
    pub tr_poke: &'static str,
    pub tr_count: usize,
    pub tr_class: usize,
    pub class_names: usize,
    pub battle_type: usize,
    pub starters: &'static [u16],
    pub gift_size: usize,
    pub trade_first: &'static [u16],
    pub scripts: &'static str,
    pub slots: &'static [(usize, bool)],
    pub static_anchor: &'static [u8],
    pub starter_text: StarterText,
}

pub struct Layout7 {
    pub max: u16,
    pub personal: &'static str,
    pub evolution: &'static str,
    pub learnsets: &'static str,
    pub tr_data: &'static str,
    pub tr_poke: &'static str,
    pub statics: &'static str,
    pub class_names: usize,
    pub story: &'static [usize],
    pub zones: &'static str,
    pub zone_table: usize,
    pub stride: usize,
    pub text: &'static str,
    pub zone_names: usize,
    pub worlds: &'static str,
}

fn found<T>(rows: &'static [(Family, T)], family: Family) -> Res<&'static T> {
    let row = rows.iter().find(|(f, _)| *f == family);
    row.map(|(_, x)| x)
        .ok_or_else(|| RomError::Missing(family.key().into()))
}

impl Family {
    pub fn of(game: &str) -> Res<Self> {
        Ok(match game {
            "POKEMON X" | "POKEMON Y" => Self::Xy,
            "POKEMON OR" | "POKEMON AS" => Self::Oras,
            "POKEMON S" | "POKEMON M" => Self::Sm,
            "POKEMON US" | "POKEMON UM" => Self::Usum,
            _ => return refuse("ROM 3DS : jeu non reconnu"),
        })
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::Xy => "XY",
            Self::Oras => "ORAS",
            Self::Sm => "SM",
            Self::Usum => "USUM",
        }
    }

    pub fn evolution(self) -> Res<&'static str> {
        if self.is_gen6() {
            Ok(self.layout6()?.evolution)
        } else {
            Ok(self.layout7()?.evolution)
        }
    }

    pub fn is_gen6(self) -> bool {
        matches!(self, Self::Xy | Self::Oras)
    }

    pub fn shared(self) -> Res<&'static Shared> {
        found(SHARED, self)
    }

    pub fn layout6(self) -> Res<&'static Layout6> {
        found(LAYOUTS6, self)
    }

    pub fn layout7(self) -> Res<&'static Layout7> {
        found(LAYOUTS7, self)
    }
}
