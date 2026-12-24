use crate::bytes::{crc16_ccitt, splice, Patch, View};
use crate::error::{Error, Result};
use crate::family::Family;
use crate::pk::{decode_pk45, PK45_BOX};
use crate::save::{box_labels, counter_cmp, Boxes, Party, Trainer, Where};
use crate::text;
use std::cmp::Ordering;

pub const COPY: usize = 0x40000;
pub const MAGIC: u32 = 0x2006_0623;
pub const MAGIC_KOREAN: u32 = 0x2007_0903;
pub const PARTY_MON: usize = 236;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Block {
    General,
    Storage,
}

pub const BLOCKS: [Block; 2] = [Block::General, Block::Storage];

impl Block {
    pub fn name(self) -> &'static str {
        match self {
            Self::General => "general",
            Self::Storage => "storage",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::General => "général",
            Self::Storage => "boîtes",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        BLOCKS.into_iter().find(|block| block.name() == name)
    }

    fn id(self) -> u16 {
        match self {
            Self::General => 0,
            Self::Storage => 1,
        }
    }
}

pub fn block_span(family: Family, block: Block) -> (usize, usize) {
    match (family, block) {
        (Family::Dp, Block::General) => (0, 0xC100),
        (Family::Dp, Block::Storage) => (0xC100, 0x121E0),
        (Family::Hgss, Block::General) => (0, 0xF628),
        (Family::Hgss, Block::Storage) => (0xF700, 0x12310),
        (_, Block::General) => (0, 0xCF2C),
        (_, Block::Storage) => (0xCF2C, 0x121E4),
    }
}

pub fn footer_size(family: Family) -> usize {
    if family == Family::Hgss {
        0x10
    } else {
        0x14
    }
}

pub fn trainer_at(family: Family) -> usize {
    if family == Family::Pt {
        0x68
    } else {
        0x64
    }
}

pub fn party_at(family: Family) -> usize {
    if family == Family::Pt {
        0x9C
    } else {
        0x94
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Footer {
    pub valid: bool,
    pub signed: bool,
    pub count: u32,
    pub block: u32,
}

pub fn footer(raw: &[u8], family: Family, block: Block, at: usize) -> Result<Footer> {
    let size = block_span(family, block).1;
    let end = at + size;
    let (count, minor, id) = if family == Family::Hgss {
        (raw.le32(end - 0x10)?, 0, raw.le16(end - 4)?)
    } else {
        let id = u16::from(raw.byte(end - 4)?);
        (raw.le32(end - 0x14)?, raw.le32(end - 0x10)?, id)
    };
    let magic = raw.le32(end - 8)?;
    let signed = raw.le32(end - 12)? as usize == size
        && (magic == MAGIC || magic == MAGIC_KOREAN)
        && id == block.id();
    let data = raw.part(at, end - footer_size(family));
    Ok(Footer {
        valid: signed && raw.le16(end - 2)? == crc16_ccitt(data),
        signed,
        count,
        block: minor,
    })
}

pub fn block_ok(raw: &[u8], family: Family, block: Block, at: usize) -> Result<bool> {
    Ok(footer(raw, family, block, at)?.valid)
}

pub fn copy_footer(raw: &[u8], family: Family, block: Block, copy: usize) -> Result<Footer> {
    footer(
        raw,
        family,
        block,
        copy * COPY + block_span(family, block).0,
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Ok,
    Backup,
    Empty,
    Error,
}

impl Status {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::Backup => "secours",
            Self::Empty => "vide",
            Self::Error => "erreur",
        }
    }
}

pub type Copies = [Footer; 2];

#[derive(Debug, Clone)]
pub struct Selection {
    pub status: Status,
    pub general: Option<usize>,
    pub storage: Option<usize>,
    pub info: [Copies; 2],
    pub newest: [Option<usize>; 2],
}

impl Selection {
    pub fn chosen(&self) -> [Option<usize>; 2] {
        [self.general, self.storage]
    }
}

fn compare([a, b]: &Copies, family: Family) -> (u8, Option<usize>, Option<usize>) {
    match (a.valid, b.valid) {
        (true, true) => {
            let mut order = counter_cmp(a.count, b.count);
            if family != Family::Hgss && order == Ordering::Equal {
                order = counter_cmp(a.block, b.block);
            }
            if order == Ordering::Less {
                (2, Some(1), Some(0))
            } else {
                (2, Some(0), Some(1))
            }
        }
        (true, false) => (1, Some(0), None),
        (false, true) => (1, Some(1), None),
        (false, false) => (0, None, None),
    }
}

pub fn select(raw: &[u8], family: Family) -> Result<Selection> {
    let copies = |block| -> Result<Copies> {
        let counted = |copy| -> Result<Footer> {
            let mut footer = copy_footer(raw, family, block, copy)?;
            if family == Family::Hgss && !footer.valid {
                footer.count = 0;
            }
            Ok(footer)
        };
        Ok([counted(0)?, counted(1)?])
    };
    let (general, storage) = (copies(Block::General)?, copies(Block::Storage)?);
    let (n, cur_n, old_n) = compare(&general, family);
    let (b, cur_b, old_b) = compare(&storage, family);
    let count = |copies: &Copies, copy: Option<usize>| {
        copy.and_then(|copy| copies.get(copy))
            .map(|footer| footer.count)
    };
    let agree = |g: Option<usize>, s: Option<usize>| {
        s.is_some() && count(&general, g) == count(&storage, s)
    };
    let same = |copy: Option<usize>| agree(copy, copy);
    let backup_or_error = |copy: Option<usize>| {
        if same(copy) {
            (Status::Backup, copy, copy)
        } else {
            (Status::Error, None, None)
        }
    };
    let (status, general_copy, storage_copy) = match (n, b) {
        (0, 0) => (Status::Empty, None, None),
        (0, _) | (_, 0) => (Status::Error, None, None),
        (2, _) if family == Family::Hgss => {
            if same(cur_n) {
                (Status::Ok, cur_n, cur_n)
            } else {
                backup_or_error(old_n)
            }
        }
        (_, 2) if family == Family::Hgss => backup_or_error(cur_n),
        _ if family == Family::Hgss => {
            if cur_n == cur_b {
                (Status::Ok, cur_n, cur_n)
            } else {
                (Status::Error, None, None)
            }
        }
        (2, _) => {
            if agree(cur_n, cur_b) {
                (Status::Ok, cur_n, cur_b)
            } else {
                (Status::Backup, old_n, cur_b)
            }
        }
        (_, 2) => {
            if agree(cur_n, cur_b) {
                (Status::Backup, cur_n, cur_b)
            } else if agree(cur_n, old_b) {
                (Status::Backup, cur_n, old_b)
            } else {
                (Status::Error, None, None)
            }
        }
        _ if cur_n == cur_b => (Status::Ok, cur_n, cur_b),
        _ => (Status::Backup, cur_n, cur_b),
    };
    Ok(Selection {
        status,
        general: general_copy,
        storage: storage_copy,
        info: [general, storage],
        newest: [cur_n, cur_b],
    })
}

#[derive(Debug, Clone)]
pub struct Gen4 {
    pub raw: Vec<u8>,
    pub family: Family,
    pub general_at: usize,
    pub storage_at: usize,
}

impl Gen4 {
    pub fn new(raw: &[u8], family: Family) -> Result<(Self, Vec<String>)> {
        let found = select(raw, family)?;
        let mut problems = Vec::new();
        if matches!(found.status, Status::Empty | Status::Error) {
            problems
                .push("aucune copie valide et cohérente des blocs général et boîtes".to_string());
        }
        let at =
            |copy: Option<usize>, block| copy.unwrap_or(0) * COPY + block_span(family, block).0;
        let save = Self {
            raw: raw.to_vec(),
            family,
            general_at: at(found.general, Block::General),
            storage_at: at(found.storage, Block::Storage),
        };
        Ok((save, problems))
    }

    pub fn block_at(&self, block: Block) -> usize {
        match block {
            Block::General => self.general_at,
            Block::Storage => self.storage_at,
        }
    }

    pub fn trainer(&self) -> Trainer {
        let at = self.general_at + trainer_at(self.family);
        Trainer {
            gen: 4,
            name: text::gen4(self.raw.part(at, at + 16)),
            girl: Some(self.raw.peek8(at + 0x18) != 0),
            tid: self.raw.peek16(at + 0x10),
            sid: self.raw.peek16(at + 0x12),
            money: self.raw.peek32(at + 0x14),
            playtime: None,
        }
    }

    pub fn party_count_at(&self) -> usize {
        self.general_at + party_at(self.family)
    }

    pub fn party(&self) -> Party {
        let general_end = self.general_at + block_span(self.family, Block::General).1;
        let count = self.raw.peek32(self.party_count_at()).min(6);
        (0..count)
            .map(|slot| {
                let (at, end) = self.span(Where::Party(slot));
                decode_pk45(self.raw.part(at, end.min(general_end)), 4)
            })
            .collect()
    }

    pub fn pc(&self) -> (Boxes, Vec<String>) {
        let boxes = (0..18)
            .map(|b| {
                (0..30)
                    .map(|i| decode_pk45(&self.read(Where::Box(b, i)), 4))
                    .collect()
            })
            .collect();
        (boxes, box_labels(18))
    }

    fn span(&self, place: Where) -> (usize, usize) {
        match place {
            Where::Party(slot) => {
                let at = self.party_count_at() + 4 + PARTY_MON * slot as usize;
                (at, at + PARTY_MON)
            }
            Where::Box(b, i) => {
                let base = if self.family == Family::Hgss {
                    b as usize * 0x1000
                } else {
                    4 + b as usize * 30 * PK45_BOX
                };
                let at = self.storage_at + base + PK45_BOX * i as usize;
                (at, at + PK45_BOX)
            }
        }
    }

    pub fn read(&self, place: Where) -> Vec<u8> {
        let (at, end) = self.span(place);
        self.raw.part(at, end).to_vec()
    }

    pub fn write(&mut self, place: Where, raw: &[u8]) -> Result<()> {
        let (at, end) = self.span(place);
        splice(&mut self.raw, at, end, raw);
        self.fix(match place {
            Where::Party(_) => Block::General,
            Where::Box(..) => Block::Storage,
        })
    }

    pub fn fix(&mut self, block: Block) -> Result<()> {
        let at = self.block_at(block);
        fix_block(&mut self.raw, self.family, block, at)
    }

    pub fn dex_at(&self) -> Result<usize> {
        let at = self.general_at
            + match self.family {
                Family::Dp => 0x12DC,
                Family::Hgss => 0x12B8,
                _ => 0x1328,
            };
        if self.raw.le32(at)? != 0xBEEF_CAFE {
            return Err(Error::value("Pokédex 4G introuvable"));
        }
        Ok(at)
    }
}

pub fn fix_block(raw: &mut [u8], family: Family, block: Block, at: usize) -> Result<()> {
    let end = at + block_span(family, block).1;
    let sum = crc16_ccitt(raw.part(at, end - footer_size(family)));
    raw.put16(end - 2, sum)
}
