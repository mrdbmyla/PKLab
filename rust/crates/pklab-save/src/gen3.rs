use crate::bytes::{splice, Patch, View};
use crate::error::{Error, Result};
use crate::family::Family;
use crate::pk::{decode_pk3, PK3_BOX};
use crate::save::{counter_cmp, Boxes, Party, Trainer, Where};
use crate::text;
use std::cmp::Ordering;

pub const SIZE: usize = 0x20000;
pub const SIGNATURE: u32 = 0x0801_2025;
pub const SECTIONS: usize = 14;
const SECTION_BYTES: usize = 0xF80;

pub fn section_size(id: usize) -> usize {
    match id {
        0 => 3884,
        13 => 2000,
        _ => 3968,
    }
}

pub fn checksum(data: &[u8]) -> u16 {
    let sum = data.as_chunks().0.iter().fold(0u32, |sum, word| {
        sum.wrapping_add(u32::from_le_bytes(*word))
    });
    ((sum >> 16) as u16).wrapping_add(sum as u16)
}

#[derive(Debug, Clone, Default)]
pub struct Section {
    pub at: usize,
    pub data: Vec<u8>,
}

#[derive(Debug, Clone)]
pub struct Gen3 {
    pub raw: Vec<u8>,
    pub slot: usize,
    pub sections: Vec<Section>,
    pub family: Family,
    pub key: u32,
}

struct Candidate {
    counter: u32,
    slot: usize,
    sections: Vec<Section>,
    problems: Vec<String>,
}

fn candidate(raw: &[u8], slot: usize) -> Option<Candidate> {
    let mut found: Vec<Option<Section>> = vec![None; SECTIONS];
    let mut counter = 0;
    for k in 0..SECTIONS {
        let at = slot * 0xE000 + k * 0x1000;
        let id = usize::from(raw.peek16(at + 0xFF4));
        if raw.peek32(at + 0xFF8) != SIGNATURE {
            return None;
        }
        *found.get_mut(id)? = Some(Section {
            at,
            data: raw.part(at, at + SECTION_BYTES).to_vec(),
        });
        counter = raw.peek32(at + 0xFFC);
    }
    let sections: Vec<Section> = found.into_iter().collect::<Option<_>>()?;
    let problems = sections
        .iter()
        .enumerate()
        .filter(|(id, section)| {
            checksum(section.data.part(0, section_size(*id))) != raw.peek16(section.at + 0xFF6)
        })
        .map(|(id, _)| format!("section {id} : somme de contrôle fausse"))
        .collect();
    Some(Candidate {
        counter,
        slot,
        sections,
        problems,
    })
}

impl Gen3 {
    pub fn new(raw: &[u8]) -> Result<(Self, Vec<String>)> {
        if raw.len() < 2 * 0xE000 {
            return Err(Error::buffer("unpack_from", 0xFF4, 12, raw.len()));
        }
        let found: Vec<Candidate> = (0..2).filter_map(|slot| candidate(raw, slot)).collect();
        let any_clean = found.iter().any(|found| found.problems.is_empty());
        let mut best: Option<Candidate> = None;
        for next in found {
            if any_clean && !next.problems.is_empty() {
                continue;
            }
            let newer = best
                .as_ref()
                .is_none_or(|best| counter_cmp(next.counter, best.counter) == Ordering::Greater);
            if newer {
                best = Some(next);
            }
        }
        let best = best
            .ok_or_else(|| Error::value("Sauvegarde 3G non reconnue (aucun emplacement valide)"))?;
        let mut save = Self {
            raw: raw.to_vec(),
            slot: best.slot,
            sections: best.sections,
            family: Family::Rse,
            key: 0,
        };
        let word = save.section(0).peek32(0xAC);
        if word == 1 {
            save.family = Family::Frlg;
            save.key = save.section(0).peek32(0xF20);
        } else if save.is_emerald() {
            save.key = word;
        }
        Ok((save, best.problems))
    }

    pub fn section(&self, id: usize) -> &[u8] {
        self.sections.get(id).map_or(&[], |section| &section.data)
    }

    pub fn section_mut(&mut self, id: usize) -> &mut [u8] {
        self.sections
            .get_mut(id)
            .map_or(&mut [], |section| &mut section.data)
    }

    pub fn is_frlg(&self) -> bool {
        self.family == Family::Frlg
    }

    pub fn is_emerald(&self) -> bool {
        !self.is_frlg()
            && self
                .section(0)
                .part(0x890, 0xF2C)
                .iter()
                .any(|byte| *byte != 0)
    }

    pub fn money_at(&self) -> usize {
        if self.is_frlg() {
            0x290
        } else {
            0x490
        }
    }

    pub fn party_at(&self) -> usize {
        if self.is_frlg() {
            0x34
        } else {
            0x234
        }
    }

    pub fn trainer(&self) -> Trainer {
        let small = self.section(0);
        Trainer {
            gen: 3,
            name: text::gen3(small.part(0, 7)),
            girl: Some(small.peek8(8) != 0),
            tid: small.peek16(0xA),
            sid: small.peek16(0xC),
            money: self.section(1).peek32(self.money_at()) ^ self.key,
            playtime: Some([
                small.peek16(0xE),
                u16::from(small.peek8(0x10)),
                u16::from(small.peek8(0x11)),
            ]),
        }
    }

    pub fn party(&self) -> Party {
        let count = self.section(1).peek32(self.party_at()).min(6);
        (0..count)
            .map(|slot| decode_pk3(&self.read(Where::Party(slot))))
            .collect()
    }

    fn storage(&self) -> Vec<u8> {
        (5..SECTIONS)
            .flat_map(|id| self.section(id).part(0, section_size(id)))
            .copied()
            .collect()
    }

    pub fn pc(&self) -> (Boxes, Vec<String>) {
        let storage = self.storage();
        let boxes = (0..14)
            .map(|b| {
                (0..30)
                    .map(|i| {
                        let at = 4 + (b * 30 + i) * PK3_BOX;
                        decode_pk3(storage.part(at, at + PK3_BOX))
                    })
                    .collect()
            })
            .collect();
        let names = (0..14)
            .map(|b| {
                let at = 4 + 420 * PK3_BOX + 9 * b;
                text::gen3(storage.part(at, at + 9))
            })
            .collect();
        (boxes, names)
    }

    pub fn read(&self, place: Where) -> Vec<u8> {
        match place {
            Where::Party(slot) => {
                let at = self.party_at() + 4 + 100 * slot as usize;
                self.section(1).part(at, at + 100).to_vec()
            }
            Where::Box(b, i) => {
                let at = 4 + (b as usize * 30 + i as usize) * PK3_BOX;
                self.storage().part(at, at + PK3_BOX).to_vec()
            }
        }
    }

    pub fn write(&mut self, place: Where, raw: &[u8]) -> Result<()> {
        match place {
            Where::Party(slot) => {
                let at = self.party_at() + 4 + 100 * slot as usize;
                if let Some(section) = self.sections.get_mut(1) {
                    splice(&mut section.data, at, at + 100, raw);
                }
                self.fix(1)
            }
            Where::Box(b, i) => {
                let mut storage = self.storage();
                let at = 4 + (b as usize * 30 + i as usize) * PK3_BOX;
                splice(&mut storage, at, at + PK3_BOX, raw);
                let mut start = 0;
                for id in 5..SECTIONS {
                    let size = section_size(id);
                    self.section_mut(id)
                        .store(0, storage.part(start, start + size))?;
                    start += size;
                    self.fix(id)?;
                }
                Ok(())
            }
        }
    }

    pub fn fix(&mut self, id: usize) -> Result<()> {
        let Some(section) = self.sections.get(id) else {
            return Ok(());
        };
        splice(
            &mut self.raw,
            section.at,
            section.at + SECTION_BYTES,
            &section.data,
        );
        let sum = checksum(section.data.part(0, section_size(id)));
        self.raw.put16(section.at + 0xFF6, sum)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlotStatus {
    Empty,
    Ok,
    Error,
}

#[derive(Debug, Clone)]
pub struct SlotReport {
    pub status: SlotStatus,
    pub counter: u32,
    pub sectors: Vec<(usize, usize)>,
    pub complete: bool,
    pub bad: Vec<usize>,
    pub missing: Vec<usize>,
}

pub fn slot_report(raw: &[u8], slot: usize) -> Result<SlotReport> {
    let mut sectors = Vec::new();
    let mut signed = [false; SECTIONS];
    let mut valid = [false; SECTIONS];
    let mut counter = None;
    for k in 0..SECTIONS {
        let at = slot * 0xE000 + k * 0x1000;
        let id = usize::from(raw.le16(at + 0xFF4)?);
        let count = raw.le32(at + 0xFFC)?;
        let (Some(signed), Some(valid)) = (signed.get_mut(id), valid.get_mut(id)) else {
            continue;
        };
        if raw.le32(at + 0xFF8)? != SIGNATURE {
            continue;
        }
        sectors.push((at, id));
        *signed = true;
        if checksum(raw.part(at, at + section_size(id))) == raw.le16(at + 0xFF6)? {
            *valid = true;
            counter = Some(count);
        } else if counter.is_none() {
            counter = Some(count);
        }
    }
    let listed = |keep: &dyn Fn(bool, bool) -> bool| -> Vec<usize> {
        signed
            .iter()
            .zip(&valid)
            .enumerate()
            .filter(|(_, (signed, valid))| keep(**signed, **valid))
            .map(|(id, _)| id)
            .collect()
    };
    let missing = listed(&|signed, _| !signed);
    let status = if sectors.is_empty() {
        SlotStatus::Empty
    } else if valid.iter().all(|ok| *ok) {
        SlotStatus::Ok
    } else {
        SlotStatus::Error
    };
    Ok(SlotReport {
        status,
        counter: counter.unwrap_or(0),
        complete: missing.is_empty() && sectors.len() == SECTIONS,
        bad: listed(&|signed, valid| signed && !valid),
        missing,
        sectors,
    })
}
