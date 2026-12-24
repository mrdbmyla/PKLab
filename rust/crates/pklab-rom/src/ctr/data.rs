use super::family::{Family, Shared};
use super::garc::{mini_split, Changes, Garc};
use super::Cart;
use crate::bytes::{bits_at, part, put, put8, put_bits, put_words, u16_at, u8_at};
use crate::error::{Res, RomError};
use crate::game::{Evo, Game, Learnset, Limits, Move};
use crate::tables::common::LEGENDARIES;
use crate::tables::ctr::{FORM_ABILITIES, LEGENDARIES_6, LEGENDARIES_7, LEVEL_IN_BYTE7, Z_MOVES};

type Files = Vec<Vec<u8>>;

struct Kept {
    now: Files,
    old: Files,
}

impl Kept {
    fn new(files: Files) -> Self {
        Self {
            old: files.clone(),
            now: files,
        }
    }

    fn get(&self, i: u16) -> Res<&[u8]> {
        let found = self.now.get(usize::from(i));
        found.map(Vec::as_slice).ok_or(RomError::Truncated)
    }

    fn get_mut(&mut self, i: u16) -> Res<&mut Vec<u8>> {
        let found = self.now.get_mut(usize::from(i));
        found.ok_or(RomError::Truncated)
    }

    fn changes(&self) -> Changes {
        let rows = self.now.iter().zip(&self.old).enumerate();
        rows.filter(|(_, (a, b))| a != b)
            .map(|(i, (a, _))| (i, a.clone()))
            .collect()
    }
}

pub struct CtrData {
    pub family: Family,
    pub shared: &'static Shared,
    pub max: u16,
    record: usize,
    personal: Kept,
    moves: Kept,
    mini: Option<(Vec<u8>, Vec<u8>)>,
    learn: Kept,
    evo: Kept,
    evo_size: usize,
    banned: Vec<u16>,
}

pub struct Archives<'a> {
    pub personal: &'a Garc,
    pub moves: &'a Garc,
    pub learn: &'a Garc,
    pub evo: &'a Garc,
}

impl CtrData {
    pub fn new(family: Family, max: u16, record: usize, from: &Archives) -> Res<Self> {
        let mut moves = from.moves.members();
        let mut mini = None;
        if moves.len() == 1 && moves[0].starts_with(b"WD") {
            let (head, pieces, tail) = mini_split(&moves[0])?;
            mini = Some((head, tail));
            moves = pieces;
        }
        let last = (moves.len() as u16).saturating_sub(1);
        Ok(Self {
            family,
            shared: family.shared()?,
            max,
            record,
            personal: Kept::new(from.personal.members()),
            moves: Kept::new(moves),
            mini,
            learn: Kept::new(from.learn.members()),
            evo: Kept::new(from.evo.members()),
            evo_size: if family.is_gen6() { 6 } else { 8 },
            banned: Z_MOVES.iter().copied().filter(|m| *m <= last).collect(),
        })
    }

    pub fn open(cart: &Cart) -> Res<Self> {
        let family = cart.family;
        let (max, record, personal, learn) = if family.is_gen6() {
            let p = family.layout6()?;
            (721, p.personal_size, p.personal, p.learnsets)
        } else {
            let p = family.layout7()?;
            (p.max, 0x54, p.personal, p.learnsets)
        };
        let from = Archives {
            personal: &cart.garc(personal)?,
            moves: &cart.garc(family.shared()?.moves)?,
            learn: &cart.garc(learn)?,
            evo: &cart.garc(family.evolution()?)?,
        };
        Self::new(family, max, record, &from)
    }

    pub fn evolution_count(&self) -> usize {
        self.evo.now.len()
    }

    pub fn personal(&self, s: u16) -> Res<&[u8]> {
        self.personal.get(s)
    }

    pub fn personal_mut(&mut self, s: u16) -> Res<&mut Vec<u8>> {
        self.personal.get_mut(s)
    }

    pub fn forms(&self) -> crate::hardcore::Forms {
        let entries: Vec<&[u8]> = self.personal.now.iter().map(Vec::as_slice).collect();
        let limit = entries.len().saturating_sub(1).min(self.learn.now.len());
        crate::hardcore::Forms::read(&entries, limit)
    }

    pub fn personal_changes(&self) -> Changes {
        let mut out = self.personal.changes();
        let last = self.personal.now.len().saturating_sub(1);
        let Some(mut table) = self
            .personal
            .now
            .last()
            .cloned()
            .filter(|_| !out.is_empty())
        else {
            return out;
        };
        for (s, new) in out.range(..last) {
            let at = self.record * s;
            if let Some(row) = table.get_mut(at..at + self.record) {
                if row.len() == new.len() {
                    row.copy_from_slice(new);
                }
            }
        }
        if self.personal.old.last() != Some(&table) {
            out.insert(last, table);
        }
        out
    }

    pub fn move_changes(&self) -> Changes {
        let changes = self.moves.changes();
        match &self.mini {
            Some((head, tail)) if !changes.is_empty() => {
                let mut whole = head.clone();
                whole.extend(self.moves.now.iter().flatten());
                whole.extend(tail);
                Changes::from([(0, whole)])
            }
            _ => changes,
        }
    }

    pub fn learn_changes(&self) -> Changes {
        self.learn.changes()
    }

    pub fn evo_changes(&self) -> Changes {
        self.evo.changes()
    }

    fn read_evolutions(&self, raw: Option<&Vec<u8>>) -> Res<Vec<Evo>> {
        let raw = raw.map_or(&[][..], Vec::as_slice);
        let rows = raw.chunks_exact(self.evo_size).map(|row| {
            let method = u16_at(row, 0)?;
            let short = self.evo_size == 8 && LEVEL_IN_BYTE7.contains(&method);
            Ok(Evo {
                method,
                param: if short {
                    u16::from(row[7])
                } else {
                    u16_at(row, 2)?
                },
                target: u16_at(row, 4)?,
            })
        });
        rows.collect()
    }

    pub fn first_evolutions(&self, s: u16) -> Res<Vec<Evo>> {
        self.read_evolutions(self.evo.old.get(usize::from(s)))
    }

    pub fn chain(&self, first: u16) -> Res<Vec<u16>> {
        let mut out = vec![first];
        while let (Some(last), true) = (out.last().copied(), out.len() < 3) {
            let next = self.next_stages(last)?.into_iter().find(|t| *t != last);
            match next.filter(|t| !out.contains(t)) {
                Some(next) => out.push(next),
                None => break,
            }
        }
        Ok(out)
    }

    pub fn moves_at(&self, s: u16, level: u8) -> Res<[u16; 4]> {
        let mut known = Vec::new();
        for (m, at) in self.learnset(s)? {
            if at as i16 <= i16::from(level) {
                known.retain(|x| *x != m);
                known.push(m);
            }
        }
        let last = &known[known.len().saturating_sub(4)..];
        Ok(std::array::from_fn(|i| last.get(i).copied().unwrap_or(0)))
    }
}

impl Game for CtrData {
    fn limits(&self) -> Limits {
        Limits {
            species: self.max,
            moves: (self.moves.now.len() as u16).saturating_sub(1),
            abilities: self.shared.max_ability,
            types: 18,
        }
    }

    fn tm_count(&self) -> u32 {
        100
    }

    fn hm_count(&self) -> u32 {
        self.shared.hm_count
    }

    fn max_item(&self) -> u16 {
        self.shared.max_item
    }

    fn banned_moves(&self) -> &[u16] {
        &self.banned
    }

    fn banned_abilities(&self) -> &[u16] {
        FORM_ABILITIES
    }

    fn legendaries(&self) -> Vec<u16> {
        let more = if self.family.is_gen6() {
            LEGENDARIES_6
        } else {
            LEGENDARIES_7
        };
        LEGENDARIES.iter().chain(more).copied().collect()
    }

    fn stats(&self, s: u16) -> Res<Vec<u8>> {
        Ok(part(self.personal(s)?, 0, 6)?.to_vec())
    }

    fn set_stats(&mut self, s: u16, stats: &[u8]) -> Res<()> {
        put(self.personal_mut(s)?, 0, stats)
    }

    fn types(&self, s: u16) -> Res<(u8, u8)> {
        let raw = part(self.personal(s)?, 6, 2)?;
        Ok((raw[0], raw[1]))
    }

    fn set_types(&mut self, s: u16, types: (u8, u8)) -> Res<()> {
        put(self.personal_mut(s)?, 6, &[types.0, types.1])
    }

    fn abilities(&self, s: u16) -> Res<[u16; 3]> {
        let raw = part(self.personal(s)?, 0x18, 3)?;
        Ok([raw[0], raw[1], raw[2]].map(u16::from))
    }

    fn set_abilities(&mut self, s: u16, abilities: [u16; 3]) -> Res<()> {
        let [first, ..] = abilities;
        let row = abilities.map(|a| if a == 0 { first as u8 } else { a as u8 });
        put(self.personal_mut(s)?, 0x18, &row)
    }

    fn tm_bits(&self, s: u16) -> Res<u128> {
        bits_at(self.personal(s)?, 0x28, 16)
    }

    fn set_tm_bits(&mut self, s: u16, bits: u128) -> Res<()> {
        put_bits(self.personal_mut(s)?, 0x28, 16, bits)
    }

    fn set_growth(&mut self, s: u16, curve: u8) -> Res<()> {
        put8(self.personal_mut(s)?, 0x15, curve)
    }

    fn raise_catch_rate(&mut self, s: u16, rate: u8) -> Res<()> {
        let old = u8_at(self.personal(s)?, 8)?;
        put8(self.personal_mut(s)?, 8, old.max(rate))
    }

    fn set_held_items(&mut self, s: u16, items: [u16; 3]) -> Res<()> {
        put_words(self.personal_mut(s)?, 0xC, &items)
    }

    fn learnset(&self, s: u16) -> Res<Learnset> {
        let raw = self.learn.now.get(usize::from(s));
        let mut out = Vec::new();
        for pair in raw.map_or(&[][..], Vec::as_slice).as_chunks::<4>().0 {
            let m = u16_at(pair, 0)?;
            if m >= 0x8000 {
                break;
            }
            out.push((m, u16_at(pair, 2)?));
        }
        Ok(out)
    }

    fn set_learnset(&mut self, s: u16, entries: &[(u16, u16)]) -> Res<()> {
        if entries.is_empty() {
            return Ok(());
        }
        let raw = self.learn.get_mut(s)?;
        for (i, (m, level)) in entries.iter().enumerate() {
            put_words(raw, 4 * i, &[*m, *level])?;
        }
        Ok(())
    }

    fn evolutions(&self, s: u16) -> Res<Vec<Evo>> {
        self.read_evolutions(self.evo.now.get(usize::from(s)))
    }

    fn set_evo(&mut self, s: u16, slot: usize, evo: Evo) -> Res<()> {
        let at = slot * self.evo_size;
        let small = self.evo_size == 6;
        let raw = self.evo.get_mut(s)?;
        if small {
            return put_words(raw, at, &[evo.method, evo.param, evo.target]);
        }
        let old = part(raw, at, 8)?.to_vec();
        let same = u16_at(&old, 0)? == evo.method;
        let by_level = LEVEL_IN_BYTE7.contains(&evo.method);
        let (arg, level) = match (by_level, same) {
            (true, true) => (u16_at(&old, 2)?, evo.param),
            (true, false) => (0, evo.param),
            (false, true) => (evo.param, u16::from(old[7])),
            (false, false) => (evo.param, 0),
        };
        put_words(raw, at, &[evo.method, arg, evo.target])?;
        let form = if u16_at(&old, 4)? == evo.target {
            old[6]
        } else {
            0xFF
        };
        put(raw, at + 6, &[form, level.min(100) as u8])
    }

    fn set_evo_target(&mut self, s: u16, slot: usize, target: u16) -> Res<()> {
        let old = self.evolutions(s)?.get(slot).copied();
        let old = old.ok_or(RomError::Truncated)?;
        self.set_evo(s, slot, Evo { target, ..old })
    }

    fn clear_evolutions(&mut self, s: u16) -> Res<()> {
        self.evo.get_mut(s)?.fill(0);
        Ok(())
    }

    fn move_data(&self, m: u16) -> Res<Move> {
        let raw = part(self.moves.get(m)?, 0, 6)?;
        Ok(Move {
            kind: raw[0],
            cat: raw[2],
            power: raw[3],
            acc: raw[4],
            pp: raw[5],
        })
    }

    fn set_move(&mut self, m: u16, data: Move) -> Res<()> {
        let raw = self.moves.get_mut(m)?;
        put8(raw, 0, data.kind)?;
        put(raw, 2, &[data.cat, data.power, data.acc, data.pp])
    }
}
