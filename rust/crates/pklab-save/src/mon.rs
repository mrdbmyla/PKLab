use serde_json::{json, Map, Value};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PpUps {
    Packed(u8),
    Slots(Vec<u8>),
}

impl PpUps {
    pub fn of(&self, slot: usize) -> u8 {
        match self {
            Self::Packed(bits) => bits >> (2 * slot.min(3)) & 3,
            Self::Slots(list) => list.get(slot).copied().unwrap_or(0),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mon {
    pub gen: u8,
    pub pid: u32,
    pub ec: u32,
    pub species: Option<u32>,
    pub species_raw: u16,
    pub item: u16,
    pub tid: u16,
    pub sid: u16,
    pub exp: u32,
    pub friendship: u8,
    pub ability: u8,
    pub ability_slot: u8,
    pub nature: Option<u8>,
    pub form: u8,
    pub evs: Vec<u16>,
    pub ivs: Vec<u8>,
    pub moves: Vec<u16>,
    pub pp: Vec<u8>,
    pub pp_ups: PpUps,
    pub egg: bool,
    pub shiny: bool,
    pub nickname: String,
    pub ot: String,
    pub met_location: u8,
    pub met_level: u8,
    pub ball: u8,
    pub language: u8,
    pub pokerus: u8,
    pub hp_dv: u8,
    pub level: Option<u8>,
    pub party: Option<PartyStats>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PartyStats {
    pub hp: u16,
    pub hp_max: u16,
    pub stats: Vec<u16>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decoded {
    Bad {
        pid: Option<u32>,
        species: Option<u32>,
    },
    Good(Box<Mon>),
}

impl Decoded {
    pub fn good(&self) -> Option<&Mon> {
        match self {
            Self::Good(mon) => Some(mon),
            Self::Bad { .. } => None,
        }
    }

    pub fn is_bad(&self) -> bool {
        self.good().is_none()
    }

    pub fn species(&self) -> Option<u32> {
        match self {
            Self::Good(mon) => mon.species,
            Self::Bad { species, .. } => *species,
        }
    }

    pub fn nickname(&self) -> &str {
        self.good().map_or("", |mon| &mon.nickname)
    }

    pub fn to_json(&self) -> Value {
        match self {
            Self::Good(mon) => mon.to_json(),
            Self::Bad { pid, species } => {
                let mut out = Map::new();
                out.insert("bad".into(), true.into());
                if let Some(pid) = pid {
                    out.insert("pid".into(), (*pid).into());
                }
                if let Some(species) = species {
                    out.insert("species".into(), (*species).into());
                }
                Value::Object(out)
            }
        }
    }
}

impl Mon {
    fn field(&self, name: &str) -> Value {
        match name {
            "pid" => json!(self.pid),
            "ec" => json!(self.ec),
            "species" => json!(self.species),
            "species_raw" => json!(self.species_raw),
            "item" => json!(self.item),
            "tid" => json!(self.tid),
            "sid" => json!(self.sid),
            "exp" => json!(self.exp),
            "friendship" => json!(self.friendship),
            "ability" => json!(self.ability),
            "ability_slot" => json!(self.ability_slot),
            "nature" => json!(self.nature),
            "form" => json!(self.form),
            "evs" => json!(self.evs),
            "ivs" => json!(self.ivs),
            "moves" => json!(self.moves),
            "pp" => json!(self.pp),
            "pp_ups" => match &self.pp_ups {
                PpUps::Packed(bits) => json!(bits),
                PpUps::Slots(list) => json!(list),
            },
            "egg" => json!(self.egg),
            "shiny" => json!(self.shiny),
            "bad" => json!(false),
            "dv" => json!(true),
            "nickname" => json!(self.nickname),
            "ot" => json!(self.ot),
            "met_location" => json!(self.met_location),
            "met_level" => json!(self.met_level),
            "ball" => json!(self.ball),
            "language" => json!(self.language),
            "pokerus" => json!(self.pokerus),
            "hp_dv" => json!(self.hp_dv),
            "level" => json!(self.level),
            _ => Value::Null,
        }
    }

    pub fn to_json(&self) -> Value {
        let names: &[&str] = match self.gen {
            2 => &[
                "species",
                "item",
                "moves",
                "tid",
                "sid",
                "exp",
                "evs",
                "ivs",
                "dv",
                "hp_dv",
                "pp",
                "pp_ups",
                "friendship",
                "pokerus",
                "level",
                "nature",
                "egg",
                "shiny",
                "bad",
                "ot",
                "nickname",
            ],
            3 => &[
                "pid",
                "tid",
                "sid",
                "nickname",
                "ot",
                "species",
                "species_raw",
                "item",
                "exp",
                "friendship",
                "moves",
                "pp",
                "pp_ups",
                "evs",
                "ivs",
                "egg",
                "ability_slot",
                "nature",
                "met_location",
                "ball",
                "met_level",
                "language",
                "shiny",
                "bad",
            ],
            4 | 5 => &[
                "pid",
                "species",
                "item",
                "tid",
                "sid",
                "exp",
                "friendship",
                "ability",
                "evs",
                "moves",
                "pp",
                "pp_ups",
                "ivs",
                "egg",
                "nature",
                "form",
                "nickname",
                "ot",
                "shiny",
                "bad",
            ],
            _ => &[
                "pid",
                "ec",
                "species",
                "item",
                "tid",
                "sid",
                "exp",
                "ability",
                "ability_slot",
                "nature",
                "form",
                "evs",
                "moves",
                "pp",
                "pp_ups",
                "ivs",
                "egg",
                "friendship",
                "nickname",
                "ot",
                "shiny",
                "bad",
            ],
        };
        let mut out: Map<String, Value> = names
            .iter()
            .map(|name| (name.to_string(), self.field(name)))
            .collect();
        if let Some(party) = &self.party {
            if self.gen != 2 {
                out.insert("level".into(), self.field("level"));
            }
            out.insert("hp".into(), party.hp.into());
            out.insert("hp_max".into(), party.hp_max.into());
            out.insert("stats".into(), party.stats.clone().into());
        }
        Value::Object(out)
    }
}

impl Default for Mon {
    fn default() -> Self {
        Self {
            gen: 0,
            pid: 0,
            ec: 0,
            species: None,
            species_raw: 0,
            item: 0,
            tid: 0,
            sid: 0,
            exp: 0,
            friendship: 0,
            ability: 0,
            ability_slot: 0,
            nature: None,
            form: 0,
            evs: Vec::new(),
            ivs: Vec::new(),
            moves: Vec::new(),
            pp: Vec::new(),
            pp_ups: PpUps::Packed(0),
            egg: false,
            shiny: false,
            nickname: String::new(),
            ot: String::new(),
            met_location: 0,
            met_level: 0,
            ball: 0,
            language: 0,
            pokerus: 0,
            hp_dv: 0,
            level: None,
            party: None,
        }
    }
}
