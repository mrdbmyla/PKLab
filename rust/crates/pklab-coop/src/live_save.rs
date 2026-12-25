use crate::door::{Door, Machine};
use pklab_live::nds::Game;
use pklab_net::trade_any::{gen_of, Edit, LiveSave};
use pklab_save::family::{gen2_key, gen4_key, gen5_key};
use pklab_save::gen2::{self, Gen2};
use pklab_save::gen3::{self, Gen3};
use pklab_save::gen4::{self, Block, Gen4};
use pklab_save::{gen5, Family};
use pklab_wire::error::{refuse, Error, Result};
use std::ops::Range;

const FIELD: &str = "coop_trade_live_field";
const CHANGED: &str = "coop_trade_changed";
const BROKEN: &str = "coop_trade_rollback_failed";
const JOIN: usize = 8;
const SECTOR: usize = 0xF80;
const CHECKSUM3: usize = 0xFF6;
const PARTY3: usize = 600;
const BAG5: u32 = 0x18400;
const PARTY5: u32 = 0x18E08;
const TRAINER5: usize = 0x19414;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Region {
    pub offset: usize,
    pub len: usize,
    pub at: u32,
}

impl Region {
    fn span(&self) -> Range<usize> {
        self.offset..self.offset + self.len
    }

    fn holds(&self, at: u32, len: usize) -> bool {
        let (at, base) = (u64::from(at), u64::from(self.at));
        base <= at && at + len as u64 <= base + self.len as u64
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Seal {
    #[default]
    None,
    Gen2(Family),
    Gen3(Vec<(usize, usize)>),
    Gen4(Family, usize),
}

impl Seal {
    fn close(&self, raw: &mut [u8]) -> Result<()> {
        match self {
            Self::None => {}
            Self::Gen2(family) => {
                let (start, end, at) = gen2::layout(*family).main;
                put16(raw, at, gen2::sum(raw, start, end));
            }
            Self::Gen3(sections) => {
                for (at, size) in sections {
                    let sum = gen3::checksum(raw.get(*at..at + size).unwrap_or_default());
                    put16(raw, at + CHECKSUM3, sum);
                }
            }
            Self::Gen4(family, at) => {
                gen4::fix_block(raw, *family, Block::General, *at).map_err(unreadable)?;
            }
        }
        Ok(())
    }
}

fn put16(raw: &mut [u8], at: usize, value: u16) {
    if let Some(cell) = raw.get_mut(at..at + 2) {
        cell.copy_from_slice(&value.to_le_bytes());
    }
}

fn unreadable(error: pklab_save::Error) -> Error {
    Error::Storage(error.to_string())
}

pub struct Live {
    door: Door,
    disk: Vec<u8>,
    regions: Vec<Region>,
    seal: Seal,
    run: Option<String>,
}

type Write = (u32, Vec<u8>, Vec<u8>);

pub fn swap_all(machine: &mut dyn Machine, writes: &[Write]) -> Result<()> {
    let holds = |machine: &mut dyn Machine, at: u32, data: &[u8]| {
        machine.read(at, data.len()).as_deref() == Some(data)
    };
    if machine.in_battle() {
        return refuse(FIELD);
    }
    if !writes.iter().all(|(at, old, _)| holds(machine, *at, old)) {
        return refuse(CHANGED);
    }
    let written = writes
        .iter()
        .position(|(at, _, new)| !machine.write(*at, new));
    let done = written.is_none() && writes.iter().all(|(at, _, new)| holds(machine, *at, new));
    if done {
        return Ok(());
    }
    let tried = written.map_or(writes.len(), |failed| failed + 1);
    let mut restored = true;
    for (at, old, _) in writes.iter().take(tried).rev() {
        if !holds(machine, *at, old) {
            machine.write(*at, old);
        }
        restored &= holds(machine, *at, old);
    }
    refuse(if restored { CHANGED } else { BROKEN })
}

fn runs(old: &[u8], new: &[u8]) -> Vec<Range<usize>> {
    let mut runs: Vec<Range<usize>> = Vec::new();
    for (index, _) in old.iter().zip(new).enumerate().filter(|(_, (a, b))| a != b) {
        match runs.last_mut() {
            Some(run) if index - run.end <= JOIN => run.end = index + 1,
            _ => runs.push(index..index + 1),
        }
    }
    runs
}

impl Live {
    pub fn new(door: Door, disk: &[u8], regions: Vec<Region>, seal: Seal) -> Self {
        Self {
            door,
            disk: disk.to_vec(),
            regions,
            seal,
            run: None,
        }
    }

    pub fn named(mut self, run: &str) -> Self {
        self.run = Some(run.into());
        self
    }

    fn write_of(&self, (at, old, new): &Edit) -> Option<Write> {
        let at = u32::try_from(*at).ok()?;
        let known = self
            .regions
            .iter()
            .any(|region| region.holds(at, old.len()));
        let sound = !old.is_empty() && old.len() == new.len();
        (known && sound).then(|| (at, old.clone(), new.clone()))
    }

    fn peek(&self, at: u32, len: usize) -> Option<Vec<u8>> {
        self.door
            .run(move |machine| machine.read(at, len))
            .flatten()
    }

    fn matches_disk(&self, at: u32, offset: usize, len: usize) -> Result<()> {
        let known = self.disk.get(offset..offset + len);
        if known.is_some() && self.peek(at, len).as_deref() == known {
            Ok(())
        } else {
            refuse(FIELD)
        }
    }
}

impl LiveSave for Live {
    fn snapshot(&self) -> Result<Vec<u8>> {
        let regions = self.regions.clone();
        let found = self.door.run(move |machine| {
            let mut found = regions
                .iter()
                .map(|region| machine.read(region.at, region.len));
            found.by_ref().collect::<Option<Vec<_>>>()
        });
        let Some(found) = found.flatten() else {
            return refuse(FIELD);
        };
        let mut raw = self.disk.clone();
        for (region, data) in self.regions.iter().zip(found) {
            match raw.get_mut(region.span()) {
                Some(cells) if cells.len() == data.len() => cells.copy_from_slice(&data),
                _ => return refuse(FIELD),
            }
        }
        self.seal.close(&mut raw)?;
        Ok(raw)
    }

    fn changes(&self, before: &[u8], after: &[u8]) -> Result<Vec<Edit>> {
        let mut found = Vec::new();
        for region in &self.regions {
            let (Some(old), Some(new)) = (before.get(region.span()), after.get(region.span()))
            else {
                return refuse(FIELD);
            };
            found.extend(runs(old, new).into_iter().map(|run| {
                let at = u64::from(region.at) + run.start as u64;
                let part = |data: &[u8]| data.get(run.clone()).unwrap_or_default().to_vec();
                (at, part(old), part(new))
            }));
        }
        Ok(found)
    }

    fn read(&self, address: u64, length: usize) -> Result<Vec<u8>> {
        let at = u32::try_from(address).ok();
        match at.and_then(|at| self.peek(at, length)) {
            Some(data) => Ok(data),
            None => refuse(CHANGED),
        }
    }

    fn apply(&self, changes: &[Edit]) -> Result<()> {
        let writes: Option<Vec<Write>> = changes.iter().map(|edit| self.write_of(edit)).collect();
        let Some(writes) = writes else {
            return refuse(CHANGED);
        };
        let mut spans: Vec<(u64, u64)> = writes
            .iter()
            .map(|(at, old, _)| (u64::from(*at), u64::from(*at) + old.len() as u64))
            .collect();
        spans.sort_unstable();
        let mut spans = spans.windows(2);
        if spans.any(|pair| matches!(pair, [first, second] if second.0 < first.1)) {
            return refuse(CHANGED);
        }
        let applied = self.door.run(move |machine| swap_all(machine, &writes));
        applied.unwrap_or_else(|| refuse(CHANGED))
    }

    fn session(&self) -> Option<String> {
        self.run.clone()
    }
}

pub fn open(door: &Door, game: &str, party: Option<u32>, disk: &[u8]) -> Result<Option<Live>> {
    match gen_of(game) {
        Some(2 | 3) => handheld(door, game, disk),
        Some(4) => gen4(door, game, party, disk).map(Some),
        Some(5) if gen5_key(Some(game)) == Some(Family::Bw) => {
            gen5(door, game, party, disk).map(Some)
        }
        _ => Ok(None),
    }
}

fn gen4(door: &Door, game: &str, party: Option<u32>, disk: &[u8]) -> Result<Live> {
    let (Some(family), Some(party)) = (gen4_key(Some(game)), party) else {
        return refuse(FIELD);
    };
    let (save, _) = Gen4::new(disk, family).map_err(unreadable)?;
    let at = party.wrapping_sub(gen4::party_at(family) as u32 + 4);
    let region = Region {
        offset: save.general_at,
        len: gen4::block_span(family, Block::General).1 - gen4::footer_size(family),
        at,
    };
    let seal = Seal::Gen4(family, save.general_at);
    let live = Live::new(door.clone(), disk, vec![region], seal);
    let number = gen4::trainer_at(family) + 0x10;
    live.matches_disk(at.wrapping_add(number as u32), save.general_at + number, 4)?;
    Ok(live)
}

fn gen5(door: &Door, game: &str, party: Option<u32>, disk: &[u8]) -> Result<Live> {
    let (Some(game), Some(party)) = (Game::of(game), party) else {
        return refuse(FIELD);
    };
    let at = party.wrapping_add_signed(game.items).wrapping_sub(BAG5);
    if at.wrapping_add(PARTY5) != party {
        return refuse(FIELD);
    }
    let region = Region {
        offset: 0,
        len: gen5::table_span(Family::Bw).0,
        at,
    };
    let live = Live::new(door.clone(), disk, vec![region], Seal::None);
    live.matches_disk(at.wrapping_add(TRAINER5 as u32), TRAINER5, 4)?;
    Ok(live)
}

fn handheld(door: &Door, game: &str, disk: &[u8]) -> Result<Option<Live>> {
    let Some(layout) = door.run(|machine| machine.layout()).flatten() else {
        return refuse(FIELD);
    };
    if (gen2::SIZE..=gen2::SIZE + 0x40).contains(&disk.len()) {
        return gen2(door, game, disk).map(Some);
    }
    if !matches!(disk.len(), 0x20000 | 0x20010) {
        return Ok(None);
    }
    gen3(door, &layout, disk).map(Some)
}

fn gen2(door: &Door, game: &str, disk: &[u8]) -> Result<Live> {
    let (save, _) = Gen2::open(disk, Some(game)).map_err(unreadable)?;
    let layout = save.layout();
    let regions = layout.blocks.iter().map(|(start, end, offset)| Region {
        offset: *offset,
        len: end - start,
        at: *start as u32,
    });
    let seal = Seal::Gen2(gen2_key(Some(game)).unwrap_or(save.family));
    let live = Live::new(door.clone(), disk, regions.collect(), seal);
    live.matches_disk(layout.id as u32, save.at(layout.id), 2)?;
    Ok(live)
}

fn words(layout: &str) -> Option<[u32; 5]> {
    let words: Option<Vec<u32>> = layout
        .split(',')
        .map(|word| u32::from_str_radix(word, 16).ok())
        .collect();
    words?.try_into().ok()
}

fn gen3(door: &Door, layout: &str, disk: &[u8]) -> Result<Live> {
    let Some([first, second, party, count, inside]) = words(layout) else {
        return refuse(FIELD);
    };
    let (save, _) = Gen3::new(disk.get(..gen3::SIZE).unwrap_or(disk)).map_err(unreadable)?;
    let sections: Vec<(usize, usize)> = (0..)
        .zip(save.sections.iter().take(5))
        .map(|(id, section)| (section.at, gen3::section_size(id)))
        .collect();
    let [small, big @ ..] = sections.as_slice() else {
        return refuse(FIELD);
    };
    let room = match first.checked_sub(second) {
        Some(room @ 1..) => room as usize,
        _ => small.1,
    };
    let inside = inside as usize;
    let Some(head) = inside.checked_sub(4).filter(|_| inside + PARTY3 <= SECTOR) else {
        return refuse(FIELD);
    };
    let mut regions = vec![Region {
        offset: small.0,
        len: small.1.min(room),
        at: second,
    }];
    for (index, (offset, size)) in big.iter().enumerate() {
        let start = index * SECTOR;
        let end = start + size;
        for (a, b) in [(start, end.min(head)), (start.max(inside + PARTY3), end)] {
            if a < b {
                regions.push(Region {
                    offset: offset + a - start,
                    len: b - a,
                    at: first.wrapping_add(a as u32),
                });
            }
        }
    }
    let start = big.first().map_or(0, |section| section.0);
    regions.extend([
        Region {
            offset: start + head,
            len: 1,
            at: count,
        },
        Region {
            offset: start + inside,
            len: PARTY3,
            at: party,
        },
    ]);
    let known = small.0 + 0xA;
    let live = Live::new(door.clone(), disk, regions, Seal::Gen3(sections));
    live.matches_disk(second.wrapping_add(0xA), known, 4)?;
    Ok(live)
}
