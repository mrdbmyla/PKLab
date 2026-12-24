use crate::bytes::{splice, Patch, View};
use crate::error::{Error, Result};
use crate::family::{gen2_key, Family};
use crate::mon::{Decoded, Mon, PartyStats, PpUps};
use crate::save::{Boxes, Party, Trainer, Where};
use crate::text::{self, GEN2_NAME};

pub const SIZE: usize = 0x8000;
pub const MON_PARTY: usize = 48;
pub const MON_BOX: usize = 32;
pub const DEX_MAX: u32 = 251;
pub const MOVE_MAX: u16 = 251;
pub const EGG: u8 = 0xFD;
pub const BOX_SLOTS: usize = 20;
pub const BOX_BYTES: usize = 1 + BOX_SLOTS + 1 + BOX_SLOTS * MON_BOX + 2 * BOX_SLOTS * GEN2_NAME;

type Span = (usize, usize, usize);

pub struct Layout {
    pub blocks: &'static [Span],
    pub main: Span,
    pub backup: &'static [Span],
    pub backup_sum: usize,
    pub current_box: usize,
    pub id: usize,
    pub name: usize,
    pub time: usize,
    pub money: usize,
    pub tm: usize,
    pub items: usize,
    pub key: usize,
    pub balls: usize,
    pub pc: usize,
    pub box_number: usize,
    pub box_names: usize,
    pub party: usize,
    pub caught: usize,
    pub seen: usize,
}

static CRYSTAL: Layout = Layout {
    blocks: &[
        (0xD47B, 0xDCA5, 0x2009),
        (0xDCA5, 0xDCD7, 0x2833),
        (0xDCD7, 0xDFF5, 0x2865),
    ],
    main: (0x2009, 0x2B83, 0x2D0D),
    backup: &[
        (0xD47B, 0xDCA5, 0x1209),
        (0xDCA5, 0xDCD7, 0x1A33),
        (0xDCD7, 0xDFF5, 0x1A65),
    ],
    backup_sum: 0x1F0D,
    current_box: 0x2D10,
    id: 0xD47B,
    name: 0xD47D,
    time: 0xD4C4,
    money: 0xD84E,
    tm: 0xD859,
    items: 0xD892,
    key: 0xD8BC,
    balls: 0xD8D7,
    pc: 0xD8F1,
    box_number: 0xDB72,
    box_names: 0xDB75,
    party: 0xDCD7,
    caught: 0xDE99,
    seen: 0xDEB9,
};

static GOLD: Layout = Layout {
    blocks: &[
        (0xD1A1, 0xD9EE, 0x2009),
        (0xD9EE, 0xDA22, 0x2856),
        (0xDA22, 0xDF01, 0x288A),
    ],
    main: (0x2009, 0x2D69, 0x2D69),
    backup: &[
        (0xD571, 0xD9EE, 0x0C6B),
        (0xDA22, 0xDF01, 0x10E8),
        (0xD1A1, 0xD3C7, 0x15C7),
        (0xD3C7, 0xD571, 0x3D96),
        (0xD9EE, 0xDA22, 0x7E39),
    ],
    backup_sum: 0x7E6D,
    current_box: 0x2D6C,
    id: 0xD1A1,
    name: 0xD1A3,
    time: 0xD1EB,
    money: 0xD573,
    tm: 0xD57E,
    items: 0xD5B7,
    key: 0xD5E1,
    balls: 0xD5FC,
    pc: 0xD616,
    box_number: 0xD8BC,
    box_names: 0xD8BF,
    party: 0xDA22,
    caught: 0xDBE4,
    seen: 0xDC04,
};

pub fn layout(family: Family) -> &'static Layout {
    if family == Family::C {
        &CRYSTAL
    } else {
        &GOLD
    }
}

pub fn sum(raw: &[u8], start: usize, end: usize) -> u16 {
    raw.part(start, end)
        .iter()
        .fold(0, |sum, byte| sum.wrapping_add(u16::from(*byte)))
}

pub fn shiny_dvs([atk, def, spe, spc]: [u8; 4]) -> bool {
    def == 10 && spe == 10 && spc == 10 && matches!(atk, 2 | 3 | 6 | 7 | 10 | 11 | 14 | 15)
}

pub fn hp_dv([atk, def, spe, spc]: [u8; 4]) -> u8 {
    (atk & 1) << 3 | (def & 1) << 2 | (spe & 1) << 1 | (spc & 1)
}

pub fn dvs(raw: &[u8]) -> [u8; 4] {
    let (a, b) = (raw.peek8(21), raw.peek8(22));
    [a >> 4, a & 15, b >> 4, b & 15]
}

#[derive(Debug, Clone)]
pub struct Gen2 {
    pub raw: Vec<u8>,
    pub tail: Vec<u8>,
    pub family: Family,
}

#[derive(Debug, Clone, Copy)]
pub struct Slot {
    pub species: usize,
    pub mon: usize,
    pub ot: usize,
    pub nick: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stored {
    pub raw: Vec<u8>,
    pub ot: Vec<u8>,
    pub nick: Vec<u8>,
    pub egg: bool,
}

impl Gen2 {
    pub fn shell(raw: &[u8], family: Family) -> Self {
        let mut body = raw.part(0, SIZE).to_vec();
        body.resize(SIZE, 0);
        Self {
            raw: body,
            tail: raw.part(SIZE, raw.len()).to_vec(),
            family,
        }
    }

    pub fn new(raw: &[u8], family: Family) -> Result<(Self, Vec<String>)> {
        let mut save = Self::shell(raw, family);
        let mut problems = Vec::new();
        if !save.main_ok() {
            if !save.backup_ok() {
                return Err(Error::value(
                    "Sauvegarde 2G non reconnue (somme de contrôle fausse)",
                ));
            }
            save.restore_from_backup();
            problems.push("copie principale abîmée : copie de secours utilisée".to_string());
        }
        Ok((save, problems))
    }

    pub fn open(raw: &[u8], key: Option<&str>) -> Result<(Self, Vec<String>)> {
        match gen2_key(key) {
            Some(family) => Self::new(raw, family),
            None => Self::new(raw, Family::C).or_else(|_| Self::new(raw, Family::Gs)),
        }
    }

    pub fn layout(&self) -> &'static Layout {
        layout(self.family)
    }

    pub fn main_ok(&self) -> bool {
        let (start, end, check) = self.layout().main;
        sum(&self.raw, start, end) == self.raw.peek16(check)
    }

    pub fn backup_ok(&self) -> bool {
        let layout = self.layout();
        let total = layout.backup.iter().fold(0u16, |total, (first, last, at)| {
            total.wrapping_add(sum(&self.raw, *at, at + last - first))
        });
        total == self.raw.peek16(layout.backup_sum)
    }

    pub fn restore_from_backup(&mut self) {
        for (first, last, at) in self.layout().backup {
            let start = self.at(*first);
            self.raw.copy_within(*at..at + last - first, start);
        }
    }

    pub fn at(&self, address: usize) -> usize {
        self.layout()
            .blocks
            .iter()
            .find(|(first, last, _)| (*first..*last).contains(&address))
            .map_or(0, |(first, _, at)| at + address - first)
    }

    pub fn trainer(&self) -> Trainer {
        let layout = self.layout();
        let (time, name, money) = (
            self.at(layout.time),
            self.at(layout.name),
            self.at(layout.money),
        );
        Trainer {
            gen: 2,
            name: text::gen2(self.raw.part(name, name + GEN2_NAME)),
            girl: None,
            tid: self.raw.peek_be16(self.at(layout.id)),
            sid: 0,
            money: big24(self.raw.part(money, money + 3)),
            playtime: Some([
                self.raw.peek_be16(time),
                u16::from(self.raw.peek8(time + 2)),
                u16::from(self.raw.peek8(time + 3)),
            ]),
        }
    }

    pub fn party_base(&self) -> usize {
        self.at(self.layout().party)
    }

    pub fn party_count(&self) -> usize {
        match usize::from(self.raw.peek8(self.party_base())) {
            count @ 0..=6 => count,
            _ => 0,
        }
    }

    pub fn current_box(&self) -> usize {
        usize::from(self.raw.peek8(self.at(self.layout().box_number)) & 0x7F)
    }

    pub fn box_base(&self, b: usize) -> usize {
        if b == self.current_box() {
            self.layout().current_box
        } else if b < 7 {
            2 * 0x2000 + b * 0x450
        } else {
            3 * 0x2000 + (b - 7) * 0x450
        }
    }

    pub fn box_count(&self, b: usize) -> usize {
        let count = usize::from(self.raw.peek8(self.box_base(b)));
        if count <= BOX_SLOTS {
            count
        } else {
            0
        }
    }

    pub fn slot(&self, place: Where) -> Slot {
        let (base, i, cap, size) = match place {
            Where::Party(i) => (self.party_base(), i as usize, 6, MON_PARTY),
            Where::Box(b, i) => (self.box_base(b as usize), i as usize, BOX_SLOTS, MON_BOX),
        };
        let mons = base + 2 + cap;
        let ots = mons + size * cap;
        Slot {
            species: base + 1 + i,
            mon: mons + size * i,
            ot: ots + GEN2_NAME * i,
            nick: ots + GEN2_NAME * (cap + i),
        }
    }

    pub fn count_at(&self, place: Where) -> (usize, usize) {
        match place {
            Where::Party(_) => (self.party_base(), 6),
            Where::Box(b, _) => (self.box_base(b as usize), BOX_SLOTS),
        }
    }

    fn mon_size(place: Where) -> usize {
        match place {
            Where::Party(_) => MON_PARTY,
            Where::Box(..) => MON_BOX,
        }
    }

    fn decoded(&self, place: Where) -> Option<Decoded> {
        let slot = self.slot(place);
        decode(
            self.raw.part(slot.mon, slot.mon + Self::mon_size(place)),
            self.raw.part(slot.ot, slot.ot + GEN2_NAME),
            self.raw.part(slot.nick, slot.nick + GEN2_NAME),
            self.raw.peek8(slot.species) == EGG,
        )
    }

    pub fn party(&self) -> Party {
        (0..self.party_count() as u32)
            .map(|i| self.decoded(Where::Party(i)))
            .collect()
    }

    pub fn pc(&self) -> (Boxes, Vec<String>) {
        let boxes = (0..14)
            .map(|b| {
                let count = self.box_count(b as usize) as u32;
                (0..BOX_SLOTS as u32)
                    .map(|i| {
                        if i < count {
                            self.decoded(Where::Box(b, i))
                        } else {
                            None
                        }
                    })
                    .collect()
            })
            .collect();
        let at = self.at(self.layout().box_names);
        let names = (0..14)
            .map(|b| {
                let name = text::gen2(self.raw.part(at + 9 * b, at + 9 * b + 9));
                if name.is_empty() {
                    format!("Boîte {}", b + 1)
                } else {
                    name
                }
            })
            .collect();
        (boxes, names)
    }

    pub fn read(&self, place: Where) -> Result<Stored> {
        let slot = self.slot(place);
        Ok(Stored {
            raw: self
                .raw
                .part(slot.mon, slot.mon + Self::mon_size(place))
                .to_vec(),
            ot: self.raw.part(slot.ot, slot.ot + GEN2_NAME).to_vec(),
            nick: self.raw.part(slot.nick, slot.nick + GEN2_NAME).to_vec(),
            egg: self.raw.byte(slot.species)? == EGG,
        })
    }

    pub fn write(&mut self, place: Where, mon: &Stored) -> Result<()> {
        self.put(place, mon, true)
    }

    pub fn write_edited(&mut self, place: Where, mon: &Stored) -> Result<()> {
        self.put(place, mon, false)
    }

    fn put(&mut self, place: Where, mon: &Stored, owner: bool) -> Result<()> {
        let slot = self.slot(place);
        let mut raw = mon.raw.clone();
        raw.resize(Self::mon_size(place), 0);
        splice(&mut self.raw, slot.mon, slot.mon + raw.len(), &raw);
        if owner {
            splice(&mut self.raw, slot.ot, slot.ot + GEN2_NAME, &mon.ot);
        }
        splice(&mut self.raw, slot.nick, slot.nick + GEN2_NAME, &mon.nick);
        let species = if mon.egg { EGG } else { raw.peek8(0) };
        self.raw.set(slot.species, species)
    }

    pub fn clear(&mut self, place: Where, mark: u8) -> Result<()> {
        let slot = self.slot(place);
        self.raw.store(slot.mon, &vec![0; Self::mon_size(place)])?;
        self.raw.store(slot.ot, &[0; GEN2_NAME])?;
        self.raw.store(slot.nick, &[0; GEN2_NAME])?;
        self.raw.set(slot.species, mark)
    }

    pub fn finish(&mut self) -> Result<Vec<u8>> {
        let layout = self.layout();
        let (start, end, check) = layout.main;
        let main = sum(&self.raw, start, end);
        self.raw.put16(check, main)?;
        let mut total = 0u16;
        for (first, last, at) in layout.backup {
            let from = self.at(*first);
            let len = last - first;
            self.raw.copy_within(from..from + len, *at);
            total = total.wrapping_add(sum(&self.raw, *at, at + len));
        }
        self.raw.put16(layout.backup_sum, total)?;
        let mut out = self.raw.clone();
        out.extend(&self.tail);
        Ok(out)
    }
}

pub(crate) fn big24(raw: &[u8]) -> u32 {
    raw.iter()
        .fold(0, |value, byte| value << 8 | u32::from(*byte))
}

pub fn decode(raw: &[u8], ot: &[u8], nick: &[u8], egg: bool) -> Option<Decoded> {
    let species = raw.peek8(0);
    if !(1..=DEX_MAX).contains(&u32::from(species)) {
        return Some(Decoded::Bad {
            pid: None,
            species: Some(u32::from(species)),
        });
    }
    let dvs = dvs(raw);
    let be16s = |start: usize, count: usize| -> Vec<u16> {
        (0..count).map(|k| raw.peek_be16(start + 2 * k)).collect()
    };
    Some(Decoded::Good(Box::new(Mon {
        gen: 2,
        species: Some(u32::from(species)),
        item: u16::from(raw.peek8(1)),
        moves: raw.part(2, 6).iter().map(|m| u16::from(*m)).collect(),
        tid: raw.peek_be16(6),
        sid: 0,
        exp: big24(raw.part(8, 11)),
        evs: be16s(11, 5),
        ivs: dvs.to_vec(),
        hp_dv: hp_dv(dvs),
        pp: raw.part(23, 27).iter().map(|pp| pp & 63).collect(),
        pp_ups: PpUps::Slots(raw.part(23, 27).iter().map(|pp| pp >> 6).collect()),
        friendship: raw.peek8(27),
        pokerus: raw.peek8(28),
        level: Some(raw.peek8(31)),
        nature: None,
        egg,
        shiny: shiny_dvs(dvs),
        ot: text::gen2(ot),
        nickname: text::gen2(nick),
        party: (raw.len() >= MON_PARTY).then(|| PartyStats {
            hp: raw.peek_be16(34),
            hp_max: raw.peek_be16(36),
            stats: be16s(38, 5),
        }),
        ..Mon::default()
    })))
}
