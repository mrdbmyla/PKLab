use super::data::{self, in_bank, pointer, BANK, END, LAST};
use crate::base::Labels;
use crate::bytes::{find, find_all, find_in, only, part, put, put8, u16_at, u8_at};
use crate::error::{refuse, Res, RomError};
use crate::game::{Evo, Game, Learnset, Limits, Move};
use crate::py::round;
use crate::tables::gen2::*;

const BY_LEVEL: u8 = 1;
const BY_ITEM: u8 = 2;
const BY_TRADE: u8 = 3;
const BY_HAPPINESS: u8 = 4;
const BY_STATS: u8 = 5;
const TM_COUNT: usize = 50;
const HM_COUNT: usize = 7;

pub struct Ops {
    pub load: u8,
    pub start: u8,
    pub cry: u8,
    pub pic: u8,
    pub sound: u8,
    pub wait: u8,
    pub give: u8,
}

pub struct Slot {
    pub at: usize,
    pub moves: Option<usize>,
}

pub struct Trainer {
    pub name: String,
    pub mons: Vec<Slot>,
}

pub struct Trainers {
    pub groups: Vec<Vec<Trainer>>,
    pub starts: Vec<usize>,
    pub table: usize,
    pub end: usize,
}

pub struct Rom2 {
    pub rom: Vec<u8>,
    pub key: &'static str,
    pub ops: &'static Ops,
    pub trainers: Trainers,
    pub tm_list: Option<usize>,
    stats: usize,
    moves: usize,
    evo: Vec<usize>,
}

fn from_type(t: u8) -> u8 {
    TYPE_MAP
        .iter()
        .find(|(k, _)| *k == t)
        .map_or(0, |(_, v)| *v)
}

fn to_type(t: u8) -> Res<u8> {
    let found = TYPE_MAP.iter().find(|(_, v)| *v == t);
    found.map(|(k, _)| *k).ok_or(RomError::Truncated)
}

fn evo_size(method: u8) -> usize {
    if method == BY_STATS {
        4
    } else {
        3
    }
}

fn chunk_end(rom: &[u8], mut at: usize) -> Option<usize> {
    let mut left = 8;
    loop {
        let method = *rom.get(at)?;
        if method == 0 {
            break;
        }
        left -= 1;
        if method > BY_STATS || left == 0 {
            return None;
        }
        at += evo_size(method);
    }
    at += 1;
    for _ in 0..40 {
        let level = *rom.get(at)?;
        if level == 0 {
            return Some(at + 1);
        }
        if level > 100 || !(1..=251).contains(rom.get(at + 1)?) {
            return None;
        }
        at += 2;
    }
    None
}

fn scan_evolutions(rom: &[u8]) -> Res<(usize, usize)> {
    let count = usize::from(LAST);
    for bank in 1..rom.len() / BANK {
        let low = bank * BANK;
        for table in low..low + BANK - 2 * count {
            let first = u16_at(rom, table)?;
            let gap = i32::from(u16_at(rom, table + 2)?) - i32::from(first);
            if !(0x4000..0x8000).contains(&first) || !(1..120).contains(&gap) {
                continue;
            }
            let places: Option<Vec<usize>> = (0..count)
                .map(|k| pointer(rom, bank, table + 2 * k).ok().flatten())
                .collect();
            let chained = |p: &[usize]| chunk_end(rom, p[0]) == Some(p[1]);
            if places.is_some_and(|p| p.windows(2).all(chained)) {
                return Ok((bank, table));
            }
        }
    }
    refuse("2G : table des évolutions introuvable")
}

fn evolution_places(rom: &[u8]) -> Res<Vec<usize>> {
    let first = [BY_LEVEL, 16, 2, 0, 1, 0x21, 4, 0x2D, 7, 0x49];
    let found = find(rom, &first).and_then(|at| {
        let low = at / BANK * BANK;
        Some((at / BANK, find_in(rom, &in_bank(at), low, low + BANK)?))
    });
    let (bank, table) = match found {
        Some(found) => found,
        None => scan_evolutions(rom)?,
    };
    let mut out = vec![0];
    for i in 0..usize::from(LAST) {
        match pointer(rom, bank, table + 2 * i)? {
            Some(at) => out.push(at),
            None => return refuse("2G : pointeur d'évolution invalide"),
        }
    }
    Ok(out)
}

fn read_trainer(rom: &[u8], start: usize) -> Res<Option<(Trainer, usize)>> {
    let mut at = start;
    while u8_at(rom, at)? != END {
        if u8_at(rom, at)? < 0x7F || at - start > 12 {
            return Ok(None);
        }
        at += 1;
    }
    let kind = u8_at(rom, at + 1)?;
    if kind > 3 {
        return Ok(None);
    }
    at += 2;
    let mut mons = Vec::new();
    while u8_at(rom, at)? != 0xFF {
        let (level, species) = (u8_at(rom, at)?, u8_at(rom, at + 1)?);
        let fits = (1..=100).contains(&level) && (1..=LAST as u8).contains(&species);
        if !fits || mons.len() >= 6 {
            return Ok(None);
        }
        let moves = at + 2 + usize::from(kind >> 1);
        mons.push(Slot {
            at,
            moves: (kind & 1 != 0).then_some(moves),
        });
        at = moves + 4 * usize::from(kind & 1);
    }
    if mons.is_empty() {
        return Ok(None);
    }
    let name = data::text(crate::bytes::clip(rom, start, start + 12));
    Ok(Some((Trainer { name, mons }, at + 1)))
}

type Group = (Vec<Trainer>, usize);

fn read_group(rom: &[u8], start: usize, end: Option<usize>) -> Res<Option<Group>> {
    let (mut out, mut at) = (Vec::new(), start);
    while end.is_none_or(|end| at < end) {
        let Some((trainer, next)) = read_trainer(rom, at)? else {
            let last = end.is_none() && !out.is_empty();
            return Ok(last.then_some((out, at)));
        };
        out.push(trainer);
        at = next;
    }
    Ok((Some(at) == end).then_some((out, at)))
}

fn trainers_at(rom: &[u8], hit: usize) -> Res<Option<Trainers>> {
    let mut name = hit;
    while name > 0 && u8_at(rom, name - 1)? >= 0x7F && hit - name < 11 {
        name -= 1;
    }
    let bank = name / BANK;
    let zone = part(rom, bank * BANK, name - bank * BANK)?;
    let Some(table) = memchr::memmem::rfind(zone, &in_bank(name)) else {
        return Ok(None);
    };
    let table = bank * BANK + table;
    let count = (name - table) / 2;
    if !(name - table).is_multiple_of(2) || !(60..=70).contains(&count) {
        return Ok(None);
    }
    let starts = (0..count).map(|k| pointer(rom, bank, table + 2 * k));
    let Some(starts) = starts.collect::<Res<Option<Vec<usize>>>>()? else {
        return Ok(None);
    };
    if starts.first() != Some(&name) || starts.windows(2).any(|w| w[1] < w[0]) {
        return Ok(None);
    }
    let (mut groups, mut last) = (Vec::new(), 0);
    for (c, start) in starts.iter().enumerate() {
        let Some((group, end)) = read_group(rom, *start, starts.get(c + 1).copied())? else {
            return Ok(None);
        };
        if !group.is_empty() {
            last = last.max(end);
        }
        groups.push(group);
    }
    Ok(Some(Trainers {
        groups,
        starts,
        table,
        end: last,
    }))
}

fn find_trainers(rom: &[u8]) -> Res<Trainers> {
    let first = |o: &usize| part(rom, o.wrapping_sub(2), 2).is_ok_and(|b| b[0] == END && b[1] <= 3);
    for hit in find_all(rom, &[7, 0x10]).into_iter().filter(first) {
        if let Some(found) = trainers_at(rom, hit - 2)? {
            return Ok(found);
        }
    }
    refuse("2G : table des dresseurs introuvable")
}

impl Rom2 {
    pub fn new(rom: Vec<u8>) -> Res<Self> {
        let Some(key) = data::game_key(&rom) else {
            return refuse("ROM 2G non reconnue");
        };
        let out = Self {
            key,
            ops: if key == "CRYSTAL" { &CRYSTAL } else { &GOLD },
            stats: data::stats_offset(&rom)?,
            evo: evolution_places(&rom)?,
            trainers: find_trainers(&rom)?,
            moves: data::moves_offset(&rom)?,
            tm_list: only(&rom, TM_SIG),
            rom,
        };
        part(&out.rom, out.stats, 32 * usize::from(LAST))?;
        part(&out.rom, out.moves, 7 * usize::from(LAST))?;
        Ok(out)
    }

    fn row(&self, s: u16) -> usize {
        self.stats + 32 * usize::from(s.saturating_sub(1))
    }

    fn move_row(&self, m: u16) -> usize {
        self.moves + 7 * usize::from(m.saturating_sub(1))
    }

    fn evo_places(&self, s: u16) -> Res<(Vec<usize>, usize)> {
        let start = self.evo.get(usize::from(s));
        let mut at = start.copied().ok_or(RomError::Truncated)?;
        let mut out = Vec::new();
        loop {
            match u8_at(&self.rom, at)? {
                0 => return Ok((out, at + 1)),
                method => {
                    out.push(at);
                    at += evo_size(method);
                }
            }
        }
    }

    fn evo_place(&self, s: u16, slot: usize) -> Res<usize> {
        let places = self.evo_places(s)?.0;
        places.get(slot).copied().ok_or(RomError::Truncated)
    }

    pub fn moves_at(&self, s: u16, level: u8) -> Res<[u16; 4]> {
        let mut moves: Vec<u16> = Vec::new();
        for (m, lv) in self.learnset(s)? {
            if lv > u16::from(level) {
                break;
            }
            moves.retain(|x| *x != m);
            moves.push(m);
        }
        let last = &moves[moves.len().saturating_sub(4)..];
        Ok(std::array::from_fn(|i| last.get(i).copied().unwrap_or(0)))
    }

    pub fn tm_labels(&self) -> Res<Labels> {
        let Some(at) = self.tm_list else {
            return Ok(Labels::new());
        };
        let raw = part(&self.rom, at, TM_COUNT + HM_COUNT)?;
        let label = |i: usize| match i.checked_sub(TM_COUNT) {
            None => format!("CT{:02}", i + 1),
            Some(i) => format!("CS{:02}", i + 1),
        };
        let all = raw.iter().enumerate();
        Ok(all.map(|(i, m)| (label(i), u16::from(*m))).collect())
    }

    pub fn learned(&self) -> Res<Vec<Learnset>> {
        (1..=LAST).map(|s| self.learnset(s)).collect()
    }

    pub fn evolved(&self) -> Res<Vec<Vec<Evo>>> {
        (1..=LAST).map(|s| self.evolutions(s)).collect()
    }

    pub fn stats_block(&self) -> Res<&[u8]> {
        part(&self.rom, self.stats, 32 * usize::from(LAST))
    }

    pub fn moves_block(&self) -> Res<&[u8]> {
        part(&self.rom, self.moves, 7 * usize::from(LAST))
    }
}

static GOLD: Ops = OPS_GOLD;
static CRYSTAL: Ops = OPS_CRYSTAL;

fn low(value: u16) -> Res<u8> {
    u8::try_from(value).map_err(|_| RomError::Truncated)
}

impl Game for Rom2 {
    fn limits(&self) -> Limits {
        Limits {
            species: LAST,
            moves: LAST,
            abilities: 0,
            types: 17,
        }
    }

    fn tm_count(&self) -> u32 {
        TM_COUNT as u32
    }

    fn hm_count(&self) -> u32 {
        HM_COUNT as u32
    }

    fn max_item(&self) -> u16 {
        0xFF
    }

    fn has_move_category(&self) -> bool {
        false
    }

    fn held_item_pool(&self) -> Res<Vec<u16>> {
        Ok(HELD2.to_vec())
    }

    fn stats(&self, s: u16) -> Res<Vec<u8>> {
        Ok(part(&self.rom, self.row(s) + 1, 6)?.to_vec())
    }

    fn set_stats(&mut self, s: u16, stats: &[u8]) -> Res<()> {
        let new: Vec<u8> = stats.iter().map(|v| (*v).max(1)).collect();
        let at = self.row(s) + 1;
        put(&mut self.rom, at, &new)
    }

    fn types(&self, s: u16) -> Res<(u8, u8)> {
        let raw = part(&self.rom, self.row(s) + 7, 2)?;
        Ok((from_type(raw[0]), from_type(raw[1])))
    }

    fn set_types(&mut self, s: u16, types: (u8, u8)) -> Res<()> {
        let at = self.row(s) + 7;
        put(&mut self.rom, at, &[to_type(types.0)?, to_type(types.1)?])
    }

    fn abilities(&self, _: u16) -> Res<[u16; 3]> {
        Ok([0; 3])
    }

    fn set_abilities(&mut self, _: u16, _: [u16; 3]) -> Res<()> {
        Ok(())
    }

    fn tm_bits(&self, s: u16) -> Res<u128> {
        crate::bytes::bits_at(&self.rom, self.row(s) + 24, 8)
    }

    fn set_tm_bits(&mut self, s: u16, bits: u128) -> Res<()> {
        let keep = (1_u128 << (TM_COUNT + HM_COUNT)) - 1;
        let new = bits & keep | self.tm_bits(s)? & !keep;
        let at = self.row(s) + 24;
        crate::bytes::put_bits(&mut self.rom, at, 8, new)
    }

    fn set_growth(&mut self, s: u16, curve: u8) -> Res<()> {
        let at = self.row(s) + 22;
        put8(&mut self.rom, at, curve)
    }

    fn raise_catch_rate(&mut self, s: u16, rate: u8) -> Res<()> {
        let at = self.row(s) + 9;
        let new = u8_at(&self.rom, at)?.max(rate);
        put8(&mut self.rom, at, new)
    }

    fn set_held_items(&mut self, s: u16, items: [u16; 3]) -> Res<()> {
        let at = self.row(s) + 11;
        put(&mut self.rom, at, &[low(items[0])?, low(items[1])?])
    }

    fn learnset(&self, s: u16) -> Res<Learnset> {
        let mut at = self.evo_places(s)?.1;
        let mut out = Vec::new();
        loop {
            let level = u8_at(&self.rom, at)?;
            if level == 0 {
                return Ok(out);
            }
            out.push((u16::from(u8_at(&self.rom, at + 1)?), u16::from(level)));
            at += 2;
        }
    }

    fn set_learnset(&mut self, s: u16, entries: &[(u16, u16)]) -> Res<()> {
        let mut at = self.evo_places(s)?.1;
        for (m, level) in entries {
            if u8_at(&self.rom, at)? == 0 {
                break;
            }
            put(&mut self.rom, at, &[low(*level)?, low(*m)?])?;
            at += 2;
        }
        Ok(())
    }

    fn evolutions(&self, s: u16) -> Res<Vec<Evo>> {
        let places = self.evo_places(s)?.0.into_iter();
        places
            .map(|at| {
                let raw = part(&self.rom, at, 4)?;
                let [kind, param, third, fourth] = std::array::from_fn(|i| raw[i]);
                let (method, param, target) = match (kind, param) {
                    (BY_LEVEL, _) => (4, param, third),
                    (BY_ITEM, _) => (8, param, third),
                    (BY_TRADE, 0xFF) => (5, 0, third),
                    (BY_TRADE, _) => (6, param, third),
                    (BY_HAPPINESS, 1..=3) => (param, 0, third),
                    (BY_HAPPINESS, _) => (1, 0, third),
                    _ => match third {
                        2 => (11, param, fourth),
                        3 => (10, param, fourth),
                        _ => (9, param, fourth),
                    },
                };
                let [method, param, target] = [method, param, target].map(u16::from);
                Ok(Evo {
                    method,
                    param,
                    target,
                })
            })
            .collect()
    }

    fn set_evo(&mut self, s: u16, slot: usize, evo: Evo) -> Res<()> {
        let at = self.evo_place(s, slot)?;
        let stats = u8_at(&self.rom, at)? == BY_STATS;
        let (mut method, mut param, target) = (evo.method, low(evo.param)?, low(evo.target)?);
        let order = match method {
            9 => 1,
            10 => 3,
            11 => 2,
            _ => 0,
        };
        if order != 0 {
            return if stats {
                put(&mut self.rom, at + 1, &[param, order, target])
            } else {
                Ok(())
            };
        }
        if stats {
            return Ok(());
        }
        if method == 8 && !STONES.contains(&evo.param) {
            (method, param) = (4, 37);
        }
        let (kind, param) = match method {
            4 => (BY_LEVEL, param),
            8 => (BY_ITEM, param),
            5 => (BY_TRADE, 0xFF),
            6 => (BY_TRADE, param),
            1..=3 => (BY_HAPPINESS, method as u8),
            _ => return Ok(()),
        };
        put(&mut self.rom, at, &[kind, param, target])
    }

    fn set_evo_target(&mut self, s: u16, slot: usize, target: u16) -> Res<()> {
        let at = self.evo_place(s, slot)?;
        let size = evo_size(u8_at(&self.rom, at)?);
        put8(&mut self.rom, at + size - 1, low(target)?)
    }

    fn clear_evolutions(&mut self, _: u16) -> Res<()> {
        refuse("2G : évolutions à chaque niveau impossibles")
    }

    fn move_data(&self, m: u16) -> Res<Move> {
        let raw = part(&self.rom, self.move_row(m), 7)?;
        Ok(Move {
            kind: from_type(raw[3]),
            cat: match (raw[2], raw[3]) {
                (0, _) => 0,
                (_, ..=19) => 1,
                _ => 2,
            },
            power: raw[2],
            acc: round(f64::from(u32::from(raw[4]) * 100) / 255.0) as u8,
            pp: raw[5],
        })
    }

    fn set_move(&mut self, m: u16, data: Move) -> Res<()> {
        let at = self.move_row(m);
        let old = self.move_data(m)?;
        put8(&mut self.rom, at + 2, data.power)?;
        let known = u8_at(&self.rom, at + 3)?;
        if data.kind != old.kind && TYPE_MAP.iter().any(|(k, _)| *k == known) {
            put8(&mut self.rom, at + 3, to_type(data.kind)?)?;
        }
        if data.acc != old.acc {
            let raw = round(f64::from(u32::from(data.acc) * 255) / 100.0);
            put8(&mut self.rom, at + 4, raw.clamp(1, 255) as u8)?;
        }
        let pp = if data.pp == 0 { 0 } else { data.pp.min(63) };
        put8(&mut self.rom, at + 5, pp)
    }
}
