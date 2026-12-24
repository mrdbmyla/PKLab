use crate::bytes::{
    bits_at, clip, part, put, put16, put8, put_bits, put_words, u16_at, u8_at, words_at,
};
use crate::error::{refuse, Res, RomError};
use crate::game::{Evo, Game, Learnset, Limits, Move};
use crate::gen3::rom::{to4_method, to4_type, to5_method, to5_type};
use crate::nds::code::Place;
use crate::nds::narc::spans;
use crate::nds::Span;
use crate::tables::gen4::{PATHS4, STARTERS_DP, STARTERS_HGSS};

const TM_MASK: u128 = (1 << 100) - 1;
const EVOLUTIONS: usize = 7;

pub struct Paths4 {
    pub learn: &'static str,
    pub evo: &'static str,
    pub moves: &'static str,
    pub trdata: &'static str,
    pub trpoke: &'static str,
    pub seal: bool,
    pub enc_kind: &'static str,
    pub msg: &'static str,
    pub personal: &'static str,
    pub enc: &'static str,
    pub scripts: &'static str,
    pub trades: &'static str,
    pub eggs: &'static [u16],
    pub shop_count: usize,
    pub shops: &'static [usize],
    pub hidden: usize,
    pub texts: (&'static str, usize),
    pub starter_places: &'static [Option<usize>],
    pub statics: &'static [(u16, u16)],
    pub gifts: &'static [(u16, u16)],
    pub shop_first: &'static [&'static [u16]],
    pub sprite_code: Option<usize>,
}

pub struct Rom4 {
    pub rom: Vec<u8>,
    pub key: String,
    pub p: &'static Paths4,
    pub starters: &'static [u16],
    personal: Vec<Span>,
    learn: Vec<Span>,
    evo: Vec<Span>,
    moves: Vec<Span>,
}

pub fn paths(key: &str) -> Option<&'static Paths4> {
    PATHS4.iter().find(|(k, _)| *k == key).map(|(_, p)| p)
}

pub fn place(overlay: Option<usize>) -> Place {
    overlay.map_or(Place::Arm9, Place::Overlay)
}

fn entry(spans: &[Span], id: u16) -> Res<Span> {
    let found = spans.get(usize::from(id)).copied();
    found.ok_or(RomError::Truncated)
}

impl Rom4 {
    pub fn new(rom: Vec<u8>, key: &str) -> Res<Self> {
        let Some(p) = paths(key) else {
            return refuse("jeu non pris en charge");
        };
        Ok(Self {
            personal: spans(&rom, p.personal)?,
            learn: spans(&rom, p.learn)?,
            evo: spans(&rom, p.evo)?,
            moves: spans(&rom, p.moves)?,
            starters: if p.enc_kind == "hgss" {
                STARTERS_HGSS
            } else {
                STARTERS_DP
            },
            key: key.to_string(),
            p,
            rom,
        })
    }

    pub fn is_johto(&self) -> bool {
        self.p.enc_kind == "hgss"
    }

    pub fn script_files(&self) -> Res<Vec<(usize, Vec<u8>)>> {
        let files = spans(&self.rom, self.p.scripts)?.into_iter();
        Ok(files
            .map(|(start, end)| (start, clip(&self.rom, start, end).to_vec()))
            .collect())
    }

    pub fn personal_at(&self, s: u16) -> Res<usize> {
        Ok(entry(&self.personal, s)?.0)
    }
}

impl Game for Rom4 {
    fn limits(&self) -> Limits {
        Limits {
            species: 493,
            moves: 467,
            abilities: 123,
            types: 17,
        }
    }

    fn tm_count(&self) -> u32 {
        92
    }

    fn hm_count(&self) -> u32 {
        8
    }

    fn max_item(&self) -> u16 {
        536
    }

    fn stats(&self, s: u16) -> Res<Vec<u8>> {
        Ok(part(&self.rom, self.personal_at(s)?, 6)?.to_vec())
    }

    fn set_stats(&mut self, s: u16, stats: &[u8]) -> Res<()> {
        let at = self.personal_at(s)?;
        put(&mut self.rom, at, stats)
    }

    fn types(&self, s: u16) -> Res<(u8, u8)> {
        let raw = part(&self.rom, self.personal_at(s)? + 6, 2)?;
        Ok((to5_type(raw[0]), to5_type(raw[1])))
    }

    fn set_types(&mut self, s: u16, types: (u8, u8)) -> Res<()> {
        let at = self.personal_at(s)? + 6;
        put(&mut self.rom, at, &[to4_type(types.0), to4_type(types.1)])
    }

    fn abilities(&self, s: u16) -> Res<[u16; 3]> {
        let raw = part(&self.rom, self.personal_at(s)? + 22, 2)?;
        Ok([u16::from(raw[0]), u16::from(raw[1]), 0])
    }

    fn set_abilities(&mut self, s: u16, abilities: [u16; 3]) -> Res<()> {
        let at = self.personal_at(s)? + 22;
        put(&mut self.rom, at, &[abilities[0] as u8, abilities[1] as u8])
    }

    fn tm_bits(&self, s: u16) -> Res<u128> {
        Ok(bits_at(&self.rom, self.personal_at(s)? + 28, 13)? & TM_MASK)
    }

    fn set_tm_bits(&mut self, s: u16, bits: u128) -> Res<()> {
        let at = self.personal_at(s)? + 28;
        let new = bits_at(&self.rom, at, 13)? & !TM_MASK | bits & TM_MASK;
        put_bits(&mut self.rom, at, 13, new)
    }

    fn set_growth(&mut self, s: u16, curve: u8) -> Res<()> {
        let at = self.personal_at(s)? + 19;
        put8(&mut self.rom, at, curve)
    }

    fn raise_catch_rate(&mut self, s: u16, rate: u8) -> Res<()> {
        let at = self.personal_at(s)? + 8;
        let new = u8_at(&self.rom, at)?.max(rate);
        put8(&mut self.rom, at, new)
    }

    fn set_held_items(&mut self, s: u16, items: [u16; 3]) -> Res<()> {
        let at = self.personal_at(s)? + 12;
        put_words(&mut self.rom, at, &items[..2])
    }

    fn learnset(&self, s: u16) -> Res<Learnset> {
        let (start, end) = entry(&self.learn, s)?;
        let words = words_at(&self.rom, start, end.saturating_sub(start) / 2)?;
        let real = words.into_iter().take_while(|v| *v != 0xFFFF);
        Ok(real.map(|v| (v & 0x1FF, v >> 9)).collect())
    }

    fn set_learnset(&mut self, s: u16, entries: &[(u16, u16)]) -> Res<()> {
        let (start, _) = entry(&self.learn, s)?;
        let words: Vec<u16> = entries.iter().map(|(m, lv)| m & 0x1FF | lv << 9).collect();
        put_words(&mut self.rom, start, &words)
    }

    fn evolutions(&self, s: u16) -> Res<Vec<Evo>> {
        let (start, _) = entry(&self.evo, s)?;
        (0..EVOLUTIONS)
            .map(|i| {
                let at = start + 6 * i;
                Ok(Evo {
                    method: to5_method(u16_at(&self.rom, at)?),
                    param: u16_at(&self.rom, at + 2)?,
                    target: u16_at(&self.rom, at + 4)?,
                })
            })
            .collect()
    }

    fn set_evo(&mut self, s: u16, slot: usize, evo: Evo) -> Res<()> {
        let at = entry(&self.evo, s)?.0 + 6 * slot;
        let words = [to4_method(evo.method), evo.param, evo.target];
        put_words(&mut self.rom, at, &words)
    }

    fn set_evo_target(&mut self, s: u16, slot: usize, target: u16) -> Res<()> {
        let at = entry(&self.evo, s)?.0 + 6 * slot + 4;
        put16(&mut self.rom, at, target)
    }

    fn clear_evolutions(&mut self, s: u16) -> Res<()> {
        let at = entry(&self.evo, s)?.0;
        put(&mut self.rom, at, &[0; 6 * EVOLUTIONS])
    }

    fn move_data(&self, m: u16) -> Res<Move> {
        let raw = part(&self.rom, entry(&self.moves, m)?.0, 7)?;
        Ok(Move {
            kind: to5_type(raw[4]),
            cat: match raw[2] {
                0 => 1,
                1 => 2,
                _ => 0,
            },
            power: raw[3],
            acc: raw[5],
            pp: raw[6],
        })
    }

    fn set_move(&mut self, m: u16, data: Move) -> Res<()> {
        let at = entry(&self.moves, m)?.0 + 2;
        let cat = match data.cat {
            1 => 0,
            2 => 1,
            _ => 2,
        };
        let new = [cat, data.power, to4_type(data.kind), data.acc, data.pp];
        put(&mut self.rom, at, &new)
    }
}
