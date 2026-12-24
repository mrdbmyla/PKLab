#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Family {
    C,
    Gs,
    Frlg,
    Rse,
    Rs,
    E,
    Dp,
    Pt,
    Hgss,
    Bw,
    B2w2,
    Xy,
    Oras,
    Sm,
    Usum,
}

pub const ROM_MISMATCH: &str =
    "La sauvegarde ne correspond pas au jeu de la ROM associée : rien n'est modifié.";
pub const NDS_UNKNOWN: &str = "Sauvegarde DS non reconnue avec certitude : lecture seule.";
pub const GEN3_UNSURE: &str =
    "Rouge Feu/Vert Feuille ou Rubis/Saphir/Émeraude : jeu incertain, lecture seule.";

impl Family {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::C => "C",
            Self::Gs => "GS",
            Self::Frlg => "FRLG",
            Self::Rse => "RSE",
            Self::Rs => "RS",
            Self::E => "E",
            Self::Dp => "DP",
            Self::Pt => "PT",
            Self::Hgss => "HGSS",
            Self::Bw => "BW",
            Self::B2w2 => "B2W2",
            Self::Xy => "XY",
            Self::Oras => "ORAS",
            Self::Sm => "SM",
            Self::Usum => "USUM",
        }
    }
}

pub fn gen2_key(key: Option<&str>) -> Option<Family> {
    match key? {
        "CRYSTAL" => Some(Family::C),
        "GOLD" | "SILVER" => Some(Family::Gs),
        _ => None,
    }
}

pub fn gen3_key(key: Option<&str>) -> Option<Family> {
    let key = key?;
    let starts = |names: &[&str]| names.iter().any(|name| key.starts_with(name));
    if starts(&["POKEMON FIRE", "POKEMON LEAF"]) {
        Some(Family::Frlg)
    } else if starts(&["POKEMON RUBY", "POKEMON SAPP", "POKEMON EMER"]) {
        Some(Family::Rse)
    } else {
        None
    }
}

pub fn gen4_key(key: Option<&str>) -> Option<Family> {
    match key? {
        "POKEMON D" | "POKEMON P" => Some(Family::Dp),
        "POKEMON PL" => Some(Family::Pt),
        "POKEMON HG" | "POKEMON SS" => Some(Family::Hgss),
        _ => None,
    }
}

pub fn gen5_key(key: Option<&str>) -> Option<Family> {
    match key? {
        "POKEMON B" | "POKEMON W" => Some(Family::Bw),
        "POKEMON B2" | "POKEMON W2" => Some(Family::B2w2),
        _ => None,
    }
}

pub fn gen6_key(key: Option<&str>) -> Option<Family> {
    match key? {
        "POKEMON X" | "POKEMON Y" => Some(Family::Xy),
        "POKEMON OR" | "POKEMON AS" => Some(Family::Oras),
        _ => None,
    }
}

pub fn gen7_key(key: Option<&str>) -> Option<Family> {
    match key? {
        "POKEMON S" | "POKEMON M" => Some(Family::Sm),
        "POKEMON US" | "POKEMON UM" => Some(Family::Usum),
        _ => None,
    }
}

pub fn key_family(key: Option<&str>) -> Option<(u8, Family)> {
    let found = |gen, family: Option<Family>| family.map(|family| (gen, family));
    found(2, gen2_key(key))
        .or_else(|| found(3, gen3_key(key)))
        .or_else(|| found(4, gen4_key(key)))
        .or_else(|| found(5, gen5_key(key)))
        .or_else(|| found(6, gen6_key(key)))
        .or_else(|| found(7, gen7_key(key)))
}

pub fn dex_max(gen: u8) -> u32 {
    match gen {
        2 => 251,
        3 => 386,
        4 => 493,
        5 => 649,
        _ => 721,
    }
}

pub fn mon_extension(gen: u8) -> &'static str {
    match gen {
        2 => ".pk2",
        3 => ".pk3",
        4 => ".pk4",
        5 => ".pk5",
        6 => ".pk6",
        _ => ".pk7",
    }
}
