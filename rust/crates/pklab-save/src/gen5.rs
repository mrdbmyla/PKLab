use crate::bytes::{crc16_ccitt, splice, Patch, View};
use crate::error::{Error, Result};
use crate::family::Family;
use crate::pk::{decode_pk45, PK45_BOX};
use crate::save::{box_labels, Boxes, Party, Trainer, Where};
use crate::tables;
use crate::text;
use std::collections::BTreeSet;

pub const PARTY_MON: usize = 220;
pub const PARTY_AT: usize = 0x18E04;
pub const PARTY_BLOCK: (usize, usize, usize) = (0x18E00, 0x534, 0x34);
const DAMAGED: &str = "Bloc de sauvegarde abîmé : lance « Diagnostiquer » et répare la sauvegarde \
                       avant de la modifier.";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Block {
    pub at: usize,
    pub len: usize,
    pub check: usize,
    pub mirror: usize,
}

pub fn table_span(family: Family) -> (usize, usize) {
    if family == Family::B2w2 {
        (0x25F00, 0x94)
    } else {
        (0x23F00, 0x8C)
    }
}

pub fn money_block(family: Family) -> (usize, usize, usize) {
    if family == Family::B2w2 {
        (0x21100, 0xF0, 0x68)
    } else {
        (0x21200, 0xEC, 0x68)
    }
}

pub fn bag_block(family: Family) -> (usize, usize, usize) {
    if family == Family::B2w2 {
        (0x18400, 0x9EC, 0x32)
    } else {
        (0x18400, 0x9C0, 0x32)
    }
}

pub fn dex_block(family: Family) -> (usize, usize, usize) {
    if family == Family::B2w2 {
        (0x21400, 0x4DC, 0x6C)
    } else {
        (0x21600, 0x4D4, 0x6E)
    }
}

pub fn backup_at(family: Family) -> usize {
    if family == Family::B2w2 {
        0x26000
    } else {
        0x24000
    }
}

pub fn data_blocks(family: Family) -> Vec<Block> {
    let table = table_span(family).0;
    let tail = if family == Family::B2w2 {
        tables::GEN5_TAIL_B2W2
    } else {
        tables::GEN5_TAIL_BW
    };
    std::iter::once((0, 0x3E0))
        .chain((0..24).map(|b| (0x400 + b * 0x1000, 0xFF0)))
        .chain(tail.iter().copied())
        .enumerate()
        .map(|(i, (at, len))| Block {
            at,
            len,
            check: at + len + 2,
            mirror: table + 2 * i,
        })
        .collect()
}

pub fn table_block(family: Family) -> Block {
    let (at, len) = table_span(family);
    Block {
        at,
        len,
        check: at + len + 0xE,
        mirror: at + len + 0xE,
    }
}

pub fn block_sum(raw: &[u8], base: usize, block: &Block) -> u16 {
    crc16_ccitt(raw.part(base + block.at, base + block.at + block.len))
}

pub fn block_ok(raw: &[u8], base: usize, block: &Block) -> Result<bool> {
    Ok(block_sum(raw, base, block) == raw.le16(base + block.check)?)
}

pub fn identified(raw: &[u8], family: Family) -> Result<bool> {
    let blocks = data_blocks(family);
    let table = table_block(family);
    let backup = backup_at(family);
    if !block_ok(raw, 0, &table)? && !block_ok(raw, backup, &table)? {
        return Ok(false);
    }
    let mut good = 0;
    for block in &blocks {
        if block_ok(raw, 0, block)? || block_ok(raw, backup, block)? {
            good += 1;
        }
    }
    Ok(2 * good >= blocks.len())
}

#[derive(Debug, Clone)]
pub struct Gen5 {
    pub raw: Vec<u8>,
    pub family: Family,
    pub initial: Vec<u8>,
    pub initial_bad: BTreeSet<usize>,
    pub table_bad: bool,
}

impl Gen5 {
    pub fn new(raw: &[u8], family: Family) -> Result<(Self, Vec<String>)> {
        let mut initial_bad = BTreeSet::new();
        let mut table_bad = !block_ok(raw, 0, &table_block(family))?;
        for (i, block) in data_blocks(family).iter().enumerate() {
            if !block_ok(raw, 0, block)? {
                initial_bad.insert(i);
            } else if raw.le16(block.mirror)? != raw.le16(block.check)? {
                table_bad = true;
            }
        }
        let save = Self {
            raw: raw.to_vec(),
            family,
            initial: raw.to_vec(),
            initial_bad,
            table_bad,
        };
        let mut problems = Vec::new();
        if !save.party_ok() {
            problems.push("équipe illisible".to_string());
        }
        Ok((save, problems))
    }

    fn party_ok(&self) -> bool {
        let count = self.raw.peek32(PARTY_AT);
        count <= 6
            && (0..count).all(|slot| {
                decode_pk45(&self.read(Where::Party(slot)), 5).is_some_and(|mon| !mon.is_bad())
            })
    }

    pub fn badge_mask(&self) -> Result<u8> {
        let (at, len, mirror) = money_block(self.family);
        let table = table_span(self.family).0;
        let sum = crc16_ccitt(self.raw.part(at, at + len));
        if self.raw.le16(at + len + 2)? != sum
            || self.raw.le16(table + mirror)? != sum
            || !block_ok(&self.raw, 0, &table_block(self.family))?
        {
            return Err(Error::value("Bloc des badges de la sauvegarde invalide"));
        }
        self.raw.byte(at + 4)
    }

    pub fn trainer(&self) -> Trainer {
        Trainer {
            gen: 5,
            name: text::gen5(self.raw.part(0x19404, 0x19414)),
            girl: None,
            tid: self.raw.peek16(0x19414),
            sid: self.raw.peek16(0x19416),
            money: self.raw.peek32(money_block(self.family).0),
            playtime: None,
        }
    }

    pub fn party(&self) -> Party {
        (0..self.raw.peek32(PARTY_AT).min(6))
            .map(|slot| decode_pk45(&self.read(Where::Party(slot)), 5))
            .collect()
    }

    pub fn pc(&self) -> (Boxes, Vec<String>) {
        let boxes = (0..24)
            .map(|b| {
                (0..30)
                    .map(|i| decode_pk45(&self.read(Where::Box(b, i)), 5))
                    .collect()
            })
            .collect();
        (boxes, box_labels(24))
    }

    fn span(place: Where) -> (usize, usize) {
        match place {
            Where::Party(slot) => {
                let at = PARTY_AT + 4 + PARTY_MON * slot as usize;
                (at, at + PARTY_MON)
            }
            Where::Box(b, i) => {
                let at = 0x400 + b as usize * 0x1000 + PK45_BOX * i as usize;
                (at, at + PK45_BOX)
            }
        }
    }

    pub fn read(&self, place: Where) -> Vec<u8> {
        let (at, end) = Self::span(place);
        self.raw.part(at, end).to_vec()
    }

    pub fn write(&mut self, place: Where, raw: &[u8]) -> Result<()> {
        let (at, end) = Self::span(place);
        splice(&mut self.raw, at, end, raw);
        match place {
            Where::Party(_) => self.fix(PARTY_BLOCK),
            Where::Box(b, _) => {
                let b = b as usize;
                self.fix((0x400 + b * 0x1000, 0xFF0, 2 + 2 * b))
            }
        }
    }

    pub fn fix(&mut self, (at, len, mirror): (usize, usize, usize)) -> Result<()> {
        let table = table_block(self.family);
        let sum = crc16_ccitt(self.raw.part(at, at + len));
        self.raw.put16(at + len + 2, sum)?;
        self.raw.put16(table.at + mirror, sum)?;
        let sum = block_sum(&self.raw, 0, &table);
        self.raw.put16(table.check, sum)
    }

    pub fn dex_at(&self) -> Result<usize> {
        let at = dex_block(self.family).0;
        if self.raw.le32(at)? != 0xBEEF_CAFE {
            return Err(Error::value("Pokédex 5G introuvable"));
        }
        Ok(at)
    }

    fn mirror(&mut self) -> Result<()> {
        let d = backup_at(self.family);
        let old = self.raw.part(d, 2 * d).to_vec();
        let main = self.raw.part(0, d).to_vec();
        splice(&mut self.raw, d, 2 * d, &main);
        for (i, block) in data_blocks(self.family).iter().enumerate() {
            let (at, end) = (block.at, block.check + 2);
            if self.initial_bad.contains(&i)
                || (!block_ok(&self.raw, 0, block)? && block_ok(&old, 0, block)?)
            {
                splice(&mut self.raw, d + at, d + end, old.part(at, end));
            }
            let sum = self.raw.le16(d + block.check)?;
            self.raw.put16(d + block.mirror, sum)?;
        }
        let table = table_block(self.family);
        let sum = block_sum(&self.raw, d, &table);
        self.raw.put16(d + table.check, sum)
    }

    pub fn finish(&mut self) -> Result<Vec<u8>> {
        if self.table_bad {
            return Err(Error::value(DAMAGED));
        }
        let blocks = data_blocks(self.family);
        for block in self.initial_bad.iter().filter_map(|i| blocks.get(*i)) {
            let (at, end) = (block.at, block.check + 2);
            if self.raw.part(at, end) != self.initial.part(at, end) {
                return Err(Error::value(DAMAGED));
            }
        }
        self.mirror()?;
        Ok(self.raw.clone())
    }
}
