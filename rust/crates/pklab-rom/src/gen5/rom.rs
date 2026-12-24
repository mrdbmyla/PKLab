use crate::bytes::{bits_at, part, put, put16, put8, put_bits, u16_at, u8_at};
use crate::error::{refuse, Res, RomError};
use crate::game::{Evo, Game, Learnset, Limits, Move};
use crate::nds::narc::spans;
use crate::nds::Span;
use crate::tables::gen5::{PATHS_B2W2, PATHS_BW};

pub struct Paths5 {
    pub personal: &'static str,
    pub learn: &'static str,
    pub evo: &'static str,
    pub moves: &'static str,
    pub trdata: &'static str,
    pub trpoke: &'static str,
    pub classes: usize,
    pub scripts: &'static str,
    pub starter_files: &'static [usize],
    pub trainer_names: usize,
    pub species_names: usize,
    pub story_text: &'static str,
    pub starter_text: usize,
    pub trades: &'static str,
    pub static_op: u16,
    pub item_script: usize,
    pub monkey_script: Option<usize>,
    pub starter_overlay: usize,
    pub starter_gfx: &'static str,
    pub zones: &'static str,
    pub text: &'static str,
    pub enc: &'static str,
    pub names_bank: usize,
}

pub fn paths(key: &str) -> Option<&'static Paths5> {
    match key {
        "POKEMON B" | "POKEMON W" => Some(&PATHS_BW),
        "POKEMON B2" | "POKEMON W2" => Some(&PATHS_B2W2),
        _ => None,
    }
}

pub struct Script {
    pub start: usize,
    pub code: Vec<u8>,
}

impl Script {
    pub fn word(&self, at: usize) -> u16 {
        u16_at(&self.code, at).unwrap_or(0)
    }

    pub fn is(&self, at: usize, bytes: &[u8]) -> bool {
        self.code.get(at..).is_some_and(|c| c.starts_with(bytes))
    }

    pub fn places(&self, first: usize, tail: usize) -> std::ops::Range<usize> {
        first..self.code.len().saturating_sub(tail)
    }
}

pub struct Rom5 {
    pub rom: Vec<u8>,
    pub key: String,
    pub p: &'static Paths5,
    pub scripts: Vec<Script>,
    personal: Vec<Span>,
    learn: Vec<Span>,
    evo: Vec<Span>,
    moves: Vec<Span>,
}

fn entry(spans: &[Span], id: u16) -> Res<Span> {
    spans
        .get(usize::from(id))
        .copied()
        .ok_or(RomError::Truncated)
}

impl Rom5 {
    pub fn new(rom: Vec<u8>, key: &str) -> Res<Self> {
        let Some(p) = paths(key) else {
            return refuse("jeu non pris en charge");
        };
        Ok(Self {
            personal: spans(&rom, p.personal)?,
            learn: spans(&rom, p.learn)?,
            evo: spans(&rom, p.evo)?,
            moves: spans(&rom, p.moves)?,
            scripts: Vec::new(),
            key: key.to_string(),
            p,
            rom,
        })
    }

    pub fn snapshot(&mut self) -> Res<()> {
        self.scripts = spans(&self.rom, self.p.scripts)?
            .into_iter()
            .map(|(start, end)| Script {
                start,
                code: crate::bytes::clip(&self.rom, start, end).to_vec(),
            })
            .collect();
        Ok(())
    }

    pub fn is_sequel(&self) -> bool {
        self.key.ends_with('2')
    }

    pub fn personal_at(&self, s: u16) -> Res<usize> {
        Ok(entry(&self.personal, s)?.0)
    }

    pub fn personal_entries(&self) -> Vec<&[u8]> {
        let cut = |span: &Span| crate::bytes::clip(&self.rom, span.0, span.1);
        self.personal.iter().map(cut).collect()
    }

    pub fn form_limit(&self) -> usize {
        self.personal.len().min(self.learn.len())
    }
}

impl Game for Rom5 {
    fn limits(&self) -> Limits {
        Limits {
            species: 649,
            moves: 559,
            abilities: 164,
            types: 17,
        }
    }

    fn tm_count(&self) -> u32 {
        95
    }

    fn hm_count(&self) -> u32 {
        6
    }

    fn max_item(&self) -> u16 {
        638
    }

    fn stats(&self, s: u16) -> Res<Vec<u8>> {
        Ok(part(&self.rom, self.personal_at(s)?, 6)?.to_vec())
    }

    fn set_stats(&mut self, s: u16, stats: &[u8]) -> Res<()> {
        let at = self.personal_at(s)?;
        put(&mut self.rom, at, stats)
    }

    fn types(&self, s: u16) -> Res<(u8, u8)> {
        let at = self.personal_at(s)?;
        Ok((u8_at(&self.rom, at + 6)?, u8_at(&self.rom, at + 7)?))
    }

    fn set_types(&mut self, s: u16, types: (u8, u8)) -> Res<()> {
        let at = self.personal_at(s)?;
        put(&mut self.rom, at + 6, &[types.0, types.1])
    }

    fn abilities(&self, s: u16) -> Res<[u16; 3]> {
        let at = self.personal_at(s)? + 24;
        let mut out = [0; 3];
        for (i, slot) in out.iter_mut().enumerate() {
            *slot = u16::from(u8_at(&self.rom, at + i)?);
        }
        Ok(out)
    }

    fn set_abilities(&mut self, s: u16, abilities: [u16; 3]) -> Res<()> {
        let at = self.personal_at(s)? + 24;
        put(&mut self.rom, at, &abilities.map(|a| a as u8))
    }

    fn tm_bits(&self, s: u16) -> Res<u128> {
        bits_at(&self.rom, self.personal_at(s)? + 40, 16)
    }

    fn set_tm_bits(&mut self, s: u16, bits: u128) -> Res<()> {
        let at = self.personal_at(s)? + 40;
        put_bits(&mut self.rom, at, 16, bits)
    }

    fn set_growth(&mut self, s: u16, curve: u8) -> Res<()> {
        let at = self.personal_at(s)? + 21;
        put8(&mut self.rom, at, curve)
    }

    fn raise_catch_rate(&mut self, s: u16, rate: u8) -> Res<()> {
        let at = self.personal_at(s)? + 8;
        let old = u8_at(&self.rom, at)?;
        put8(&mut self.rom, at, old.max(rate))
    }

    fn set_held_items(&mut self, s: u16, items: [u16; 3]) -> Res<()> {
        let at = self.personal_at(s)? + 12;
        crate::bytes::put_words(&mut self.rom, at, &items)
    }

    fn learnset(&self, s: u16) -> Res<Learnset> {
        let (start, end) = entry(&self.learn, s)?;
        let mut out = Vec::new();
        for pair in crate::bytes::clip(&self.rom, start, end).as_chunks::<4>().0 {
            let m = u16_at(pair, 0)?;
            if m == 0xFFFF {
                break;
            }
            out.push((m, u16_at(pair, 2)?));
        }
        Ok(out)
    }

    fn set_learnset(&mut self, s: u16, entries: &[(u16, u16)]) -> Res<()> {
        let start = entry(&self.learn, s)?.0;
        for (i, (m, level)) in entries.iter().enumerate() {
            crate::bytes::put_words(&mut self.rom, start + 4 * i, &[*m, *level])?;
        }
        Ok(())
    }

    fn evolutions(&self, s: u16) -> Res<Vec<Evo>> {
        let start = entry(&self.evo, s)?.0;
        (0..7)
            .map(|i| {
                let word = |k: usize| u16_at(&self.rom, start + 6 * i + 2 * k);
                Ok(Evo {
                    method: word(0)?,
                    param: word(1)?,
                    target: word(2)?,
                })
            })
            .collect()
    }

    fn set_evo(&mut self, s: u16, slot: usize, evo: Evo) -> Res<()> {
        let at = entry(&self.evo, s)?.0 + 6 * slot;
        crate::bytes::put_words(&mut self.rom, at, &[evo.method, evo.param, evo.target])
    }

    fn set_evo_target(&mut self, s: u16, slot: usize, target: u16) -> Res<()> {
        let at = entry(&self.evo, s)?.0 + 6 * slot + 4;
        put16(&mut self.rom, at, target)
    }

    fn clear_evolutions(&mut self, s: u16) -> Res<()> {
        let at = entry(&self.evo, s)?.0;
        put(&mut self.rom, at, &[0; 42])
    }

    fn move_data(&self, m: u16) -> Res<Move> {
        let raw = part(&self.rom, entry(&self.moves, m)?.0, 6)?;
        Ok(Move {
            kind: raw[0],
            cat: raw[2],
            power: raw[3],
            acc: raw[4],
            pp: raw[5],
        })
    }

    fn set_move(&mut self, m: u16, data: Move) -> Res<()> {
        let at = entry(&self.moves, m)?.0;
        put8(&mut self.rom, at, data.kind)?;
        put(
            &mut self.rom,
            at + 2,
            &[data.cat, data.power, data.acc, data.pp],
        )
    }
}
