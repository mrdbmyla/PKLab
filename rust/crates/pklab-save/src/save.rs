use crate::bytes::View;
use crate::ctr::{gen6_family, gen7_family, Ctr};
use crate::diagnose::box_count;
use crate::error::{Error, Kind, Result};
use crate::family::{gen3_key, gen4_key, gen5_key, Family, GEN3_UNSURE, NDS_UNKNOWN, ROM_MISMATCH};
use crate::gen2::{self, Gen2};
use crate::gen3::{self, Gen3};
use crate::gen4::{self, Gen4};
use crate::gen5::{self, Gen5};
use crate::mon::Decoded;
use crate::pk::decode_pk3;
use serde_json::{json, Map, Value};
use std::cmp::Ordering;

pub type Party = Vec<Option<Decoded>>;
pub type Boxes = Vec<Vec<Option<Decoded>>>;

pub const NDS_SIZE: usize = 0x80000;
pub const GEN3_SIZES: [usize; 2] = [0x20000, 0x20010];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Where {
    Party(u32),
    Box(u32, u32),
}

impl Where {
    pub fn from_json(value: &Value) -> Result<Self> {
        let bad = || Error::value("Emplacement du Pokémon invalide");
        let list = value.as_array().ok_or_else(bad)?;
        let number = |at: usize| {
            list.get(at)
                .and_then(Value::as_u64)
                .and_then(|number| u32::try_from(number).ok())
                .ok_or_else(bad)
        };
        match list.first().and_then(Value::as_str) {
            Some("party") => Ok(Self::Party(number(1)?)),
            Some("box") => Ok(Self::Box(number(1)?, number(2)?)),
            _ => Err(bad()),
        }
    }

    pub fn to_json(self) -> Value {
        match self {
            Self::Party(slot) => json!(["party", slot]),
            Self::Box(b, slot) => json!(["box", b, slot]),
        }
    }

    pub fn is_party(self) -> bool {
        matches!(self, Self::Party(_))
    }
}

pub fn counter_cmp(a: u32, b: u32) -> Ordering {
    match (a, b) {
        (u32::MAX, 0) => Ordering::Less,
        (0, u32::MAX) => Ordering::Greater,
        _ => a.cmp(&b),
    }
}

pub(crate) fn box_labels(count: u32) -> Vec<String> {
    (1..=count)
        .map(|number| format!("Boîte {number}"))
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Trainer {
    pub gen: u8,
    pub name: String,
    pub girl: Option<bool>,
    pub tid: u16,
    pub sid: u16,
    pub money: u32,
    pub playtime: Option<[u16; 3]>,
}

impl Trainer {
    pub fn to_json(&self) -> Value {
        let mut out = Map::new();
        let gender = self
            .girl
            .map(|girl| Value::from(if girl { "fille" } else { "garçon" }));
        out.insert("name".into(), json!(self.name));
        if self.gen == 3 {
            out.extend(gender.clone().map(|gender| ("gender".to_string(), gender)));
        }
        out.insert("tid".into(), json!(self.tid));
        out.insert("sid".into(), json!(self.sid));
        out.insert("money".into(), json!(self.money));
        if self.gen != 3 {
            out.extend(gender.map(|gender| ("gender".to_string(), gender)));
        }
        if let Some([h, m, s]) = self.playtime {
            out.insert(
                "playtime".into(),
                format!("{h} h {m:02} min {s:02} s").into(),
            );
        }
        Value::Object(out)
    }
}

#[derive(Debug, Clone)]
pub enum Body {
    Gen2(Gen2),
    Gen3(Gen3),
    Gen4(Gen4),
    Gen5(Gen5),
    Ctr(Ctr),
}

#[derive(Debug, Clone)]
pub struct Save {
    pub body: Body,
    pub problems: Vec<String>,
    pub read_only: Option<&'static str>,
    pub shiny_threshold: u32,
}

impl Save {
    pub(crate) fn from_body(body: Body) -> Self {
        Self::build(body, Vec::new())
    }

    fn build(body: Body, problems: Vec<String>) -> Self {
        Self {
            body,
            problems,
            read_only: None,
            shiny_threshold: 8,
        }
    }

    fn locked(mut self, reason: Option<&'static str>) -> Self {
        self.read_only = reason;
        self.problems.extend(reason.map(String::from));
        self
    }

    pub fn gen2(raw: &[u8], key: Option<&str>) -> Result<Self> {
        Gen2::open(raw, key).map(|(save, problems)| Self::build(Body::Gen2(save), problems))
    }

    pub fn gen3(raw: &[u8]) -> Result<Self> {
        Gen3::new(raw).map(|(save, problems)| Self::build(Body::Gen3(save), problems))
    }

    pub fn gen4(raw: &[u8], family: Family) -> Result<Self> {
        Gen4::new(raw, family).map(|(save, problems)| Self::build(Body::Gen4(save), problems))
    }

    pub fn gen5(raw: &[u8], family: Family) -> Result<Self> {
        Gen5::new(raw, family).map(|(save, problems)| Self::build(Body::Gen5(save), problems))
    }

    pub fn ctr(raw: &[u8], gen: u8, key: Option<&str>) -> Result<Self> {
        Ctr::open(raw, gen, key).map(|(save, problems)| Self::build(Body::Ctr(save), problems))
    }

    fn nds(raw: &[u8], gen: u8, family: Family) -> Result<Self> {
        if gen == 4 {
            Self::gen4(raw, family)
        } else {
            Self::gen5(raw, family)
        }
    }

    pub fn open(raw: &[u8], key: Option<&str>) -> Result<Self> {
        let len = raw.len();
        if gen6_family(len).is_some() {
            return Self::ctr(raw, 6, key);
        }
        if gen7_family(len).is_some() {
            return Self::ctr(raw, 7, key);
        }
        if (gen2::SIZE..=gen2::SIZE + 0x40).contains(&len) {
            return Self::gen2(raw, key);
        }
        if GEN3_SIZES.contains(&len) {
            let save = Self::gen3(raw.part(0, gen3::SIZE))?;
            let reason = match &save.body {
                Body::Gen3(body) => gen3_identity_problem(body, key),
                _ => None,
            };
            return Ok(save.locked(reason));
        }
        if len == NDS_SIZE {
            let expected = nds_key(key);
            if let Some(found) = nds_identify(raw)? {
                let save = Self::nds(raw, found.0, found.1)?;
                if save.problems.is_empty() {
                    let other = expected.is_some_and(|expected| expected != found);
                    return Ok(save.locked(other.then_some(ROM_MISMATCH)));
                }
            } else {
                let guesses = [
                    (4, Family::Pt),
                    (4, Family::Hgss),
                    (4, Family::Dp),
                    (5, Family::Bw),
                    (5, Family::B2w2),
                ];
                for (gen, family) in expected.into_iter().chain(guesses) {
                    let save = Self::nds(raw, gen, family)?;
                    if save.problems.is_empty() {
                        return Ok(save.locked(Some(NDS_UNKNOWN)));
                    }
                }
            }
        }
        Err(Error::value(format!(
            "Format de sauvegarde pas encore pris en charge ({len} octets)"
        )))
    }

    pub fn gen(&self) -> u8 {
        match &self.body {
            Body::Gen2(_) => 2,
            Body::Gen3(_) => 3,
            Body::Gen4(_) => 4,
            Body::Gen5(_) => 5,
            Body::Ctr(save) => save.gen,
        }
    }

    pub fn family(&self) -> Family {
        match &self.body {
            Body::Gen2(save) => save.family,
            Body::Gen3(save) => save.family,
            Body::Gen4(save) => save.family,
            Body::Gen5(save) => save.family,
            Body::Ctr(save) => save.family,
        }
    }

    pub fn item_family(&self) -> Family {
        match &self.body {
            Body::Gen3(save) if save.is_emerald() => Family::E,
            Body::Gen3(save) if !save.is_frlg() => Family::Rs,
            _ => self.family(),
        }
    }

    pub fn trainer(&self) -> Result<Trainer> {
        match &self.body {
            Body::Gen2(save) => Ok(save.trainer()),
            Body::Gen3(save) => Ok(save.trainer()),
            Body::Gen4(save) => Ok(save.trainer()),
            Body::Gen5(save) => Ok(save.trainer()),
            Body::Ctr(save) => save.trainer(),
        }
    }

    pub fn party(&self) -> Party {
        match &self.body {
            Body::Gen2(save) => save.party(),
            Body::Gen3(save) => save.party(),
            Body::Gen4(save) => save.party(),
            Body::Gen5(save) => save.party(),
            Body::Ctr(save) => save.party(),
        }
    }

    pub fn pc(&self) -> (Boxes, Vec<String>) {
        match &self.body {
            Body::Gen2(save) => save.pc(),
            Body::Gen3(save) => save.pc(),
            Body::Gen4(save) => save.pc(),
            Body::Gen5(save) => save.pc(),
            Body::Ctr(save) => save.pc(),
        }
    }

    pub fn read_mon(&self, place: Where) -> Vec<u8> {
        match &self.body {
            Body::Gen2(save) => save.read(place).map(|mon| mon.raw).unwrap_or_default(),
            Body::Gen3(save) => save.read(place),
            Body::Gen4(save) => save.read(place),
            Body::Gen5(save) => save.read(place),
            Body::Ctr(save) => save.read(place),
        }
    }

    pub(crate) fn within(&self, place: Where) -> Result<()> {
        let (boxes, slots) = match &self.body {
            Body::Gen2(_) => (14, 20),
            Body::Ctr(save) => (save.boxes, 30),
            _ => (box_count(self.gen()), 30),
        };
        let is_inside = match place {
            Where::Party(slot) => slot < 6,
            Where::Box(b, slot) => b < boxes && slot < slots,
        };
        if is_inside {
            Ok(())
        } else {
            Err(Error::value("Emplacement du Pokémon invalide"))
        }
    }

    pub fn write_mon(&mut self, place: Where, raw: &[u8]) -> Result<()> {
        self.within(place)?;
        let gen = self.gen();
        if (3..=5).contains(&gen) && raw.len() != mon_size(gen, place) {
            return Err(Error::value("Pokémon de taille invalide"));
        }
        match &mut self.body {
            Body::Gen2(save) => {
                let mut mon = save.read(place)?;
                mon.raw = raw.to_vec();
                save.write(place, &mon)
            }
            Body::Gen3(save) => save.write(place, raw),
            Body::Gen4(save) => save.write(place, raw),
            Body::Gen5(save) => save.write(place, raw),
            Body::Ctr(save) => save.write(place, raw),
        }
    }

    pub fn party_count(&self) -> Result<u32> {
        match &self.body {
            Body::Gen2(save) => Ok(u32::from(save.raw.peek8(save.party_base()))),
            Body::Gen3(save) => save.section(1).le32(save.party_at()),
            Body::Gen4(save) => save.raw.le32(save.party_count_at()),
            Body::Gen5(save) => save.raw.le32(gen5::PARTY_AT),
            Body::Ctr(save) => save.party_count(),
        }
    }

    pub fn set_party_count(&mut self, count: u32) -> Result<()> {
        use crate::bytes::Patch;
        match &mut self.body {
            Body::Gen2(save) => {
                let at = save.party_base();
                save.raw.set(at, count as u8)
            }
            Body::Gen3(save) => {
                let at = save.party_at();
                save.section_mut(1).put32(at, count)
            }
            Body::Gen4(save) => {
                let at = save.party_count_at();
                save.raw.put32(at, count)
            }
            Body::Gen5(save) => save.raw.put32(gen5::PARTY_AT, count),
            Body::Ctr(save) => save.set_party_count(count),
        }
    }

    pub fn to_bytes(&mut self, old: &[u8]) -> Result<Vec<u8>> {
        if let Some(reason) = self.read_only {
            return Err(Error::value(reason));
        }
        let mut raw = match &mut self.body {
            Body::Gen2(save) => return save.finish(),
            Body::Ctr(save) => return save.finish(),
            Body::Gen3(save) => save.raw.clone(),
            Body::Gen4(save) => save.raw.clone(),
            Body::Gen5(save) => save.finish()?,
        };
        if old.len() == 0x20010 {
            raw.extend(old.part(0x20000, old.len()));
        }
        Ok(raw)
    }
}

pub(crate) fn mon_size(gen: u8, place: Where) -> usize {
    match (gen, place.is_party()) {
        (3, false) => 80,
        (3, true) => 100,
        (4, true) => gen4::PARTY_MON,
        (5, true) => gen5::PARTY_MON,
        _ => 136,
    }
}

pub fn nds_key(key: Option<&str>) -> Option<(u8, Family)> {
    gen4_key(key)
        .map(|family| (4, family))
        .or_else(|| gen5_key(key).map(|family| (5, family)))
}

pub fn nds_identify(raw: &[u8]) -> Result<Option<(u8, Family)>> {
    let mut found = Vec::new();
    for family in [Family::Dp, Family::Pt, Family::Hgss] {
        let mut signed = false;
        for block in gen4::BLOCKS {
            for copy in [0, 1] {
                signed |= gen4::copy_footer(raw, family, block, copy)?.signed;
            }
        }
        if signed {
            found.push((4, family));
        }
    }
    for family in [Family::Bw, Family::B2w2] {
        if gen5::identified(raw, family)? {
            found.push((5, family));
        }
    }
    Ok(match found.as_slice() {
        [only] => Some(*only),
        _ => None,
    })
}

fn gen3_party_plausible(big: &[u8], at: usize) -> bool {
    let count = big.peek32(at) as usize;
    count <= 6
        && (0..count).all(|slot| {
            let start = at + 4 + 100 * slot;
            decode_pk3(big.part(start, start + 100)).is_some_and(|mon| !mon.is_bad())
        })
}

pub fn gen3_identity_problem(save: &Gen3, key: Option<&str>) -> Option<&'static str> {
    let expected = gen3_key(key);
    if expected.is_some_and(|expected| expected != save.family) {
        return Some(ROM_MISMATCH);
    }
    let big = save.section(1);
    if save.family == Family::Rse {
        let emerald = key.is_some_and(|key| key.starts_with("POKEMON EMER"));
        if expected.is_some() && emerald != save.is_emerald() {
            return Some(ROM_MISMATCH);
        }
        if big.peek32(0x490) ^ save.key > 999_999 {
            return Some(GEN3_UNSURE);
        }
    }
    let filled = |at| big.peek32(at) != 0 && gen3_party_plausible(big, at);
    (save.is_frlg() && filled(0x234) && !filled(0x34)).then_some(GEN3_UNSURE)
}

pub(crate) fn type_error(message: &str) -> Error {
    Error::new(Kind::Type, message)
}
