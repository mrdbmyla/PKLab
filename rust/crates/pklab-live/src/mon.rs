use serde_json::{json, Value};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Spread {
    pub hp: u8,
    pub atk: u8,
    pub def: u8,
    pub spa: u8,
    pub spd: u8,
    pub spe: u8,
}

impl Spread {
    pub fn to_json(self) -> Value {
        json!({"hp": self.hp, "atk": self.atk, "def": self.def,
               "spa": self.spa, "spd": self.spd, "spe": self.spe})
    }

    pub fn in_game_order(self) -> [u8; 6] {
        [self.hp, self.atk, self.def, self.spe, self.spa, self.spd]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Genes {
    Ivs(Spread),
    Dvs(Spread),
}

impl Genes {
    pub fn spread(self) -> Spread {
        match self {
            Genes::Ivs(spread) | Genes::Dvs(spread) => spread,
        }
    }

    pub fn to_json(self) -> Value {
        let mut out = self.spread().to_json();
        if let (Genes::Dvs(_), Value::Object(map)) = (self, &mut out) {
            map.insert("dv".into(), true.into());
        }
        out
    }
}

pub type Stages = [i8; 7];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sex {
    Male,
    Female,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Mon {
    pub species: u16,
    pub form: u8,
    pub level: Option<u8>,
    pub hp: u16,
    pub hp_max: Option<u16>,
    pub ability: Option<&'static str>,
    pub nature: Option<&'static str>,
    pub genes: Option<Genes>,
    pub evs: Option<Spread>,
    pub fixed_hidden_power: bool,
    pub pid: Option<u32>,
    pub shiny: bool,
    pub status: u32,
    pub moves: Option<[u16; 4]>,
    pub pp: Option<[u8; 4]>,
    pub stages: Option<Stages>,
    pub active: bool,
    pub announced: Option<bool>,
    pub trainer: Option<(u16, u16)>,
    pub original_trainer: Option<[u8; 11]>,
    pub egg: bool,
    pub ability_id: Option<u8>,
    pub pp_max: Option<[u8; 4]>,
    pub sex: Option<Sex>,
    pub item: u16,
}

pub fn identity(mon: &Mon) -> String {
    if let Some(pid) = mon.pid {
        return format!("p{pid}");
    }
    match mon.genes {
        Some(genes) => {
            let s = genes.spread();
            let values = [s.hp, s.atk, s.def, s.spa, s.spd, s.spe];
            format!("d{}", values.map(|v| v.to_string()).join(","))
        }
        None => {
            let most = mon.hp_max.map_or("None".into(), |hp| hp.to_string());
            format!("s{}:{most}", mon.species)
        }
    }
}

pub fn soul_identity(mon: &Mon) -> Option<String> {
    if mon.egg {
        return None;
    }
    if mon.pid.is_some() {
        return Some(identity(mon));
    }
    let Some(Genes::Dvs(dvs)) = mon.genes else {
        return None;
    };
    let (trainer, _) = mon.trainer?;
    let name = mon.original_trainer?;
    let length = name.iter().position(|byte| *byte == 0x50)?;
    if length == 0 {
        return None;
    }
    let mut id = format!(
        "g2{:x}{:x}{:x}{:x}{trainer:04x}",
        dvs.atk, dvs.def, dvs.spe, dvs.spa
    );
    use std::fmt::Write;
    for byte in name.get(..length)? {
        let _ = write!(id, "{byte:02x}");
    }
    Some(id)
}

pub fn mon_key(mon: &Mon) -> String {
    let identity = identity(mon);
    match mon.pid {
        Some(_) => identity,
        None => format!("{identity}:{}", mon.species),
    }
}

pub fn status_key(status: u32) -> Option<&'static str> {
    const FLAGS: [(u32, &str); 6] = [
        (0x07, "slp"),
        (0x20, "frz"),
        (0x80, "tox"),
        (0x08, "psn"),
        (0x10, "brn"),
        (0x40, "par"),
    ];
    FLAGS
        .iter()
        .find(|(mask, _)| status & mask != 0)
        .map(|(_, name)| *name)
}
