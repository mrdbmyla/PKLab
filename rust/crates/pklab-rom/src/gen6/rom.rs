use crate::bytes::{clip, find, pack32, u16_at, u8_at};
use crate::ctr::data::{Archives, CtrData};
use crate::ctr::family::Layout6;
use crate::ctr::garc::Garc;
use crate::ctr::{lz11, text, Cart};
use crate::error::{Res, RomError};

pub const FIELD: &str = "DllField.cro";
pub const SELECT: &str = "DllPoke3Select.cro";
pub const LAST: u16 = 721;
const STATIC_SIZE: usize = 0xC;
const ZONE_ROW: usize = 0x38;

pub struct Rom6 {
    pub d: CtrData,
    pub p: &'static Layout6,
    pub personal: Garc,
    pub moves: Garc,
    pub learn: Garc,
    pub evo: Garc,
    pub zones: Garc,
    pub tr_data: Garc,
    pub tr_poke: Garc,
    pub class_names: Vec<String>,
    pub field: Vec<u8>,
    pub select: Vec<u8>,
    pub gifts: Vec<usize>,
    pub statics: Vec<usize>,
    pub cards: Vec<usize>,
    pub zone_names: Vec<String>,
}

fn gifts(field: &[u8], p: &Layout6) -> Vec<usize> {
    let word = |at: usize| u16_at(field, at).unwrap_or(0);
    let byte = |at: usize| u8_at(field, at).unwrap_or(0);
    let starts = |at: &usize| {
        let rows = p.starters.iter().enumerate();
        rows.into_iter()
            .all(|(i, s)| word(at + i * p.gift_size) == *s)
    };
    let places = 0..field.len().saturating_sub(3 * p.gift_size);
    let Some(first) = places.step_by(4).find(starts) else {
        return Vec::new();
    };
    let real = |at: &usize| {
        at + p.gift_size <= field.len()
            && (1..=LAST).contains(&word(*at))
            && word(at + 2) == 0
            && (1..=100).contains(&byte(at + 5))
    };
    (first..).step_by(p.gift_size).take_while(real).collect()
}

fn statics(field: &[u8], anchor: &[u8]) -> Vec<usize> {
    let real = |at: usize| {
        let row = clip(field, at, at + STATIC_SIZE);
        if row.len() < STATIC_SIZE {
            return false;
        }
        let item = u16::from_le_bytes([row[4], row[5]]);
        (1..=LAST).contains(&u16::from_le_bytes([row[0], row[1]]))
            && row[2] < 32
            && (1..=100).contains(&row[3])
            && (item == 0xFFFF || item < 1000)
    };
    let Some(mut first) = find(field, anchor) else {
        return Vec::new();
    };
    while first.checked_sub(STATIC_SIZE).is_some_and(real) {
        first -= STATIC_SIZE;
    }
    let places = (first..).step_by(STATIC_SIZE);
    places.take_while(|at| real(*at)).collect()
}

fn cards(select: &[u8], starters: &[u16]) -> Vec<usize> {
    let mut mark = Vec::new();
    for (i, s) in starters.iter().enumerate() {
        mark.extend(pack32(&[u32::from(*s)]));
        if i + 1 < starters.len() {
            mark.resize(mark.len() + 0x50, 0);
        }
    }
    let first = find(select, &mark);
    let rows = first.into_iter().flat_map(|o| [o, o + 0x54, o + 0xA8]);
    rows.collect()
}

impl Rom6 {
    pub fn read(cart: &Cart) -> Res<Self> {
        let p = cart.family.layout6()?;
        let personal = cart.garc(p.personal)?;
        let moves = cart.garc(cart.family.shared()?.moves)?;
        let (learn, evo) = (cart.garc(p.learnsets)?, cart.garc(p.evolution)?);
        let d = CtrData::new(
            cart.family,
            LAST,
            p.personal_size,
            &Archives {
                personal: &personal,
                moves: &moves,
                learn: &learn,
                evo: &evo,
            },
        )?;
        let texts = cart.garc(p.text)?;
        let field = cart.fs.read(&cart.disk, FIELD)?;
        let select = match cart.fs.files.contains_key(SELECT) {
            true => cart.fs.read(&cart.disk, SELECT)?,
            false => Vec::new(),
        };
        let zones = cart.garc(p.zones)?;
        let last = zones.len().checked_sub(p.zone_table);
        let table = lz11::unpack(zones.get(last.ok_or(RomError::Truncated)?))?;
        let names = text::strings(texts.get(p.zone_names))?;
        let mut zone_names = Vec::new();
        for row in table.as_chunks::<ZONE_ROW>().0 {
            let name = names.get(usize::from(u16_at(row, 0x1C)? & 0x1FF));
            zone_names.push(name.cloned().unwrap_or_default());
        }
        Ok(Self {
            class_names: text::strings(texts.get(p.class_names))?,
            tr_data: cart.garc(p.tr_data)?,
            tr_poke: cart.garc(p.tr_poke)?,
            gifts: gifts(&field, p),
            statics: statics(&field, p.static_anchor),
            cards: cards(&select, p.starters),
            d,
            p,
            personal,
            moves,
            learn,
            evo,
            zones,
            field,
            select,
            zone_names,
        })
    }

    pub fn class_of(&self, trainer: &[u8]) -> &str {
        let at = self.p.tr_class;
        let id = if self.d.family == crate::ctr::family::Family::Oras {
            u16_at(trainer, at).unwrap_or(0)
        } else {
            u16::from(u8_at(trainer, at).unwrap_or(0))
        };
        self.class_names
            .get(usize::from(id))
            .map_or("", String::as_str)
    }
}
