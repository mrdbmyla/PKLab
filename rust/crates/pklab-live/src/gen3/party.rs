use crate::console::Console;
use crate::mon::Spread;
use pklab_save::data::gen3_national;
use serde_json::{json, Map, Value};

pub(super) const MON_SIZE: u32 = 100;
pub(super) const PARTY: u32 = 6;
const BLOCKS: [u8; 4] = *b"GAEM";
const ORDERS: [&[u8; 4]; 24] = [
    b"GAEM", b"GAME", b"GEAM", b"GEMA", b"GMAE", b"GMEA", b"AGEM", b"AGME", b"AEGM", b"AEMG",
    b"AMGE", b"AMEG", b"EGAM", b"EGMA", b"EAGM", b"EAMG", b"EMGA", b"EMAG", b"MGAE", b"MGEA",
    b"MAGE", b"MAEG", b"MEGA", b"MEAG",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawMon {
    pub species: u16,
    pub internal: u16,
    pub level: u8,
    pub hp: u16,
    pub hp_max: u16,
    pub pid: u32,
    pub trainer: u32,
    pub ability_slot: u8,
    pub ivs: Spread,
    pub evs: Spread,
    pub moves: [u16; 4],
    pub pp: [u8; 4],
    pub status: u32,
    pub egg: bool,
    pub item: u16,
}

impl RawMon {
    pub(super) fn to_json(&self) -> Map<String, Value> {
        let out = json!({
            "species": self.species, "level": self.level, "hpCur": self.hp, "hpMax": self.hp_max,
            "pid": self.pid, "otid": self.trainer, "abilitySlot": self.ability_slot,
            "status": self.status, "ivs": self.ivs.to_json(), "moves": self.moves, "pp": self.pp,
        });
        match out {
            Value::Object(out) => out,
            _ => Map::new(),
        }
    }
}

pub(super) fn byte(console: &mut dyn Console, at: u32) -> u8 {
    let mut out = [0];
    console.read(at, &mut out);
    let [byte] = out;
    byte
}

pub(super) struct Secure {
    pub growth: [u16; 6],
    pub attacks: [u16; 6],
    pub efforts: [u16; 6],
    pub misc: [u16; 6],
    places: [usize; 4],
    key: u32,
}

impl Secure {
    pub fn read(console: &mut dyn Console, at: u32) -> Self {
        let pid = console.load32(at);
        let key = console.load32(at.wrapping_add(4)) ^ pid;
        let mut blocks = [[0; 6]; 4];
        let mut from = at.wrapping_add(0x20);
        for pair in blocks.iter_mut().flat_map(|block| block.chunks_mut(2)) {
            let word = console.load32(from) ^ key;
            for (half, value) in pair.iter_mut().zip([word as u16, (word >> 16) as u16]) {
                *half = value;
            }
            from = from.wrapping_add(4);
        }
        let order = ORDERS.iter().cycle().nth((pid % 24) as usize);
        let places = BLOCKS.map(|letter| {
            let place = order.and_then(|order| order.iter().position(|known| *known == letter));
            place.unwrap_or_default()
        });
        let [growth, attacks, efforts, misc] =
            places.map(|place| blocks.get(place).copied().unwrap_or_default());
        Self {
            growth,
            attacks,
            efforts,
            misc,
            places,
            key,
        }
    }

    fn blocks(&self) -> [[u16; 6]; 4] {
        [self.growth, self.attacks, self.efforts, self.misc]
    }

    pub fn checksum(&self) -> u16 {
        let blocks = self.blocks();
        let words = blocks.iter().flatten();
        words.fold(0, |sum: u16, word| sum.wrapping_add(*word))
    }

    pub fn pp(&self) -> [u8; 4] {
        let [.., first, second] = self.attacks;
        let ([a, b], [c, d]) = (first.to_le_bytes(), second.to_le_bytes());
        [a, b, c, d]
    }

    pub fn set_pp(&mut self, [a, b, c, d]: [u8; 4]) {
        let [.., first, second] = &mut self.attacks;
        *first = u16::from_le_bytes([a, b]);
        *second = u16::from_le_bytes([c, d]);
    }

    pub fn write(&self, console: &mut dyn Console, at: u32) {
        console.write(at.wrapping_add(0x1C), &self.checksum().to_le_bytes());
        for (block, place) in self.blocks().iter().zip(self.places) {
            let start = at.wrapping_add(0x20 + place as u32 * 12);
            for (i, pair) in (0..).zip(block.chunks(2)) {
                let halves = pair.iter().rev();
                let word = halves.fold(0, |word, half| word << 16 | u32::from(*half));
                console.write(start.wrapping_add(i * 4), &(word ^ self.key).to_le_bytes());
            }
        }
    }
}

pub(super) fn decode(console: &mut dyn Console, at: u32) -> Option<RawMon> {
    let pid = console.load32(at);
    if pid == 0 {
        return None;
    }
    let raw = Secure::read(console, at);
    if raw.checksum() != console.load16(at.wrapping_add(0x1C)) {
        return None;
    }
    let [internal, item, ..] = raw.growth;
    let species = gen3_national(internal)?;
    let [m1, m2, m3, m4, ..] = raw.attacks;
    let [_, _, low, high, ..] = raw.misc;
    let genes = u32::from(high) << 16 | u32::from(low);
    let iv = |shift: u32| (genes >> shift & 31) as u8;
    let [a, b, c, ..] = raw.efforts.map(u16::to_le_bytes);
    let ([hp, atk], [def, spe], [spa, spd]) = (a, b, c);
    let level = byte(console, at.wrapping_add(0x54));
    let hp_max = console.load16(at.wrapping_add(0x58));
    if !(1..=100).contains(&level) || !(1..=2000).contains(&hp_max) {
        return None;
    }
    Some(RawMon {
        species: species as u16,
        internal,
        level,
        hp: console.load16(at.wrapping_add(0x56)),
        hp_max,
        pid,
        trainer: console.load32(at.wrapping_add(4)),
        ability_slot: (genes >> 31) as u8,
        ivs: Spread {
            hp: iv(0),
            atk: iv(5),
            def: iv(10),
            spe: iv(15),
            spa: iv(20),
            spd: iv(25),
        },
        evs: Spread {
            hp,
            atk,
            def,
            spa,
            spd,
            spe,
        },
        moves: [m1, m2, m3, m4],
        pp: raw.pp(),
        status: console.load32(at.wrapping_add(0x50)),
        egg: genes & (1 << 30) != 0,
        item,
    })
}

pub(super) fn read_party(console: &mut dyn Console, base: u32) -> Vec<RawMon> {
    (0..PARTY)
        .map_while(|slot| decode(console, base.wrapping_add(slot * MON_SIZE)))
        .collect()
}
