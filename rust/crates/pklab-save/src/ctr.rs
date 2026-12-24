use crate::bytes::{crc16_ccitt, splice, Patch, View};
use crate::error::{Error, Result};
use crate::family::{gen6_key, gen7_key, Family};
use crate::memecrypto;
use crate::pk::{decode_pk6, pk6_decrypt, pk6_encrypt, pk6_sum_ok, stream_xor, PK6_BOX, PK6_PARTY};
use crate::save::{box_labels, Boxes, Party, Trainer, Where};
use crate::text;
use std::collections::HashMap;

pub const SIGN_BLOCK: usize = 36;
pub const MAX_MONEY: i64 = 9_999_999;
pub const ITEM_CAP: i64 = 999;
const TABLE_FROM_END: usize = 0x1F0;
const TABLE_MAGIC: u32 = 0x4245_4546;

pub fn gen6_family(len: usize) -> Option<Family> {
    match len {
        0x65600 => Some(Family::Xy),
        0x76000 => Some(Family::Oras),
        _ => None,
    }
}

pub fn gen7_family(len: usize) -> Option<Family> {
    match len {
        0x6BE00 => Some(Family::Sm),
        0x6CC00 => Some(Family::Usum),
        _ => None,
    }
}

pub const SIZES: [usize; 4] = [0x65600, 0x76000, 0x6BE00, 0x6CC00];

pub fn family_size(family: Family) -> Option<usize> {
    SIZES
        .into_iter()
        .find(|size| gen6_family(*size).or_else(|| gen7_family(*size)) == Some(family))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Block {
    pub at: usize,
    pub len: usize,
    pub check: usize,
}

#[derive(Debug, Clone)]
pub struct Ctr {
    pub raw: Vec<u8>,
    pub gen: u8,
    pub family: Family,
    pub blocks: Vec<Block>,
    pub party_at: usize,
    pub trainer_at: usize,
    pub money_at: usize,
    pub bag_at: usize,
    pub dex_at: usize,
    pub box_at: usize,
    pub names_at: Option<usize>,
    pub boxes: u32,
    pub dex_max: u32,
    pub move_max: u16,
    pub version: u8,
}

pub fn crc_gen7(data: &[u8]) -> u16 {
    static TABLE: std::sync::OnceLock<[u16; 256]> = std::sync::OnceLock::new();
    let table = TABLE.get_or_init(|| {
        std::array::from_fn(|index| {
            (0..8).fold(index as u16, |crc, _| {
                if crc & 1 == 1 {
                    crc >> 1 ^ 0xA001
                } else {
                    crc >> 1
                }
            })
        })
    });
    let crc = data.iter().fold(0xFFFF, |crc: u16, byte| {
        let index = usize::from(crc as u8 ^ byte);
        crc >> 8 ^ table.get(index).copied().unwrap_or(0)
    });
    crc ^ 0xFFFF
}

fn read_blocks(raw: &[u8], gen: u8) -> Result<Vec<Block>> {
    let mut place = raw.len().saturating_sub(TABLE_FROM_END);
    if raw.le32(place)? != TABLE_MAGIC {
        return Err(Error::value(format!(
            "sauvegarde {gen}G vide : sauvegarde d'abord une fois dans le jeu"
        )));
    }
    place += 4;
    let mut blocks = Vec::new();
    let mut at = 0;
    while place + 8 <= raw.len() {
        let len = raw.le32(place)? as usize;
        if len == 0 {
            break;
        }
        blocks.push(Block {
            at,
            len,
            check: place + 6,
        });
        at = (at + len + 0x1FF) & !0x1FF;
        place += 8;
    }
    Ok(blocks)
}

impl Ctr {
    pub fn gen6(raw: &[u8], family: Family) -> Result<(Self, Vec<String>)> {
        let save = Self {
            raw: raw.to_vec(),
            gen: 6,
            family,
            blocks: read_blocks(raw, 6)?,
            party_at: 0x14200,
            trainer_at: 0x14000,
            money_at: 0x4208,
            bag_at: 0x400,
            dex_at: 0x15000,
            box_at: if family == Family::Xy {
                0x22600
            } else {
                0x33000
            },
            names_at: None,
            boxes: 31,
            dex_max: 721,
            move_max: 621,
            version: if family == Family::Xy { 24 } else { 26 },
        };
        let problems = save.problems()?;
        Ok((save, problems))
    }

    pub fn gen7(raw: &[u8], family: Family, key: Option<&str>) -> Result<(Self, Vec<String>)> {
        let blocks = read_blocks(raw, 7)?;
        if blocks.len() <= SIGN_BLOCK {
            return Err(Error::value("sauvegarde 7G : table des blocs incomplète"));
        }
        let at = |index: usize| blocks.get(index).map_or(0, |block| block.at);
        let (dex_max, move_max, version) = if family == Family::Sm {
            (802, 719, 31)
        } else {
            (807, 728, 33)
        };
        let save = Self {
            raw: raw.to_vec(),
            gen: 7,
            family,
            party_at: at(4),
            trainer_at: at(3),
            money_at: at(9) + 4,
            bag_at: at(0),
            dex_at: at(6),
            box_at: at(14),
            names_at: Some(at(13)),
            boxes: 32,
            dex_max,
            move_max,
            version: match key {
                Some("POKEMON S") => 30,
                Some("POKEMON M") => 31,
                Some("POKEMON US") => 32,
                Some("POKEMON UM") => 33,
                _ => version,
            },
            blocks,
        };
        let problems = save.problems()?;
        Ok((save, problems))
    }

    pub fn open(raw: &[u8], gen: u8, key: Option<&str>) -> Result<(Self, Vec<String>)> {
        let family = if gen == 6 {
            gen6_key(key).or_else(|| gen6_family(raw.len()))
        } else {
            gen7_key(key).or_else(|| gen7_family(raw.len()))
        };
        match family.filter(|family| family_size(*family) == Some(raw.len())) {
            Some(family) if gen == 6 => Self::gen6(raw, family),
            Some(family) => Self::gen7(raw, family, key),
            None => Err(Error::value(format!(
                "Format de sauvegarde {gen}G inconnu ({} octets)",
                raw.len()
            ))),
        }
    }

    fn block_sum(&self, block: &Block) -> u16 {
        let data = self.raw.part(block.at, block.at + block.len);
        if self.gen == 6 {
            crc16_ccitt(data)
        } else {
            crc_gen7(data)
        }
    }

    fn problems(&self) -> Result<Vec<String>> {
        let mut problems = Vec::new();
        let mut bad = 0;
        for (i, block) in self.blocks.iter().enumerate() {
            if (self.gen == 6 || i != SIGN_BLOCK)
                && self.block_sum(block) != self.raw.le16(block.check)?
            {
                bad += 1;
            }
        }
        if bad > 0 {
            problems.push(format!("{bad} bloc(s) avec une somme de contrôle fausse"));
        }
        if self.gen == 7 && !memecrypto::check_save(&self.raw) {
            problems.push("signature de la sauvegarde invalide".to_string());
        }
        if self.party_count()? > 6 {
            problems.push("équipe illisible".to_string());
        }
        Ok(problems)
    }

    fn fix(&mut self) -> Result<()> {
        if self.gen == 7 {
            let (at, _) = memecrypto::signature_place(self.raw.len())
                .ok_or_else(|| Error::key(self.raw.len()))?;
            self.raw.store(at, &[0; 0x80])?;
        }
        for block in self.blocks.clone() {
            let sum = self.block_sum(&block);
            self.raw.put16(block.check, sum)?;
        }
        Ok(())
    }

    pub fn finish(&mut self) -> Result<Vec<u8>> {
        self.fix()?;
        if self.gen == 7 {
            memecrypto::resign_save(&mut self.raw)?;
        }
        Ok(self.raw.clone())
    }

    fn count_at(&self) -> usize {
        self.party_at + 6 * PK6_PARTY
    }

    pub fn party_count(&self) -> Result<u32> {
        self.raw.byte(self.count_at()).map(u32::from)
    }

    pub fn set_party_count(&mut self, count: u32) -> Result<()> {
        let at = self.count_at();
        self.raw.set(at, count as u8)
    }

    pub fn trainer(&self) -> Result<Trainer> {
        let at = self.trainer_at;
        let name = at + if self.gen == 6 { 0x48 } else { 0x38 };
        Ok(Trainer {
            gen: self.gen,
            tid: self.raw.le16(at)?,
            sid: self.raw.le16(at + 2)?,
            name: text::gen6(self.raw.part(name, name + 0x1A)),
            money: self.raw.le32(self.money_at)?,
            girl: Some(self.raw.byte(at + 5)? != 0),
            playtime: None,
        })
    }

    fn span(&self, place: Where) -> (usize, usize) {
        match place {
            Where::Party(slot) => (self.party_at + PK6_PARTY * slot as usize, PK6_PARTY),
            Where::Box(b, i) => (
                self.box_at + PK6_BOX * (b as usize * 30 + i as usize),
                PK6_BOX,
            ),
        }
    }

    pub fn read(&self, place: Where) -> Vec<u8> {
        let (at, size) = self.span(place);
        self.raw.part(at, at + size).to_vec()
    }

    pub fn write(&mut self, place: Where, raw: &[u8]) -> Result<()> {
        let (at, size) = self.span(place);
        if raw.len() != size {
            return Err(Error::value("taille de Pokémon incorrecte"));
        }
        splice(&mut self.raw, at, at + size, raw);
        Ok(())
    }

    pub fn unpack(&self, place: Where) -> (Vec<u8>, Option<Vec<u8>>) {
        let raw = self.read(place);
        let pk = pk6_decrypt(&raw);
        let stats = match place {
            Where::Party(_) => Some(stream_xor(raw.part(PK6_BOX, raw.len()), pk.peek32(0))),
            Where::Box(..) => None,
        };
        (pk, stats)
    }

    pub fn store(&mut self, place: Where, pk: &[u8], stats: Option<&[u8]>) -> Result<()> {
        let mut out = pk6_encrypt(pk)?;
        if let Some(stats) = stats {
            out.extend(stream_xor(stats, pk.peek32(0)));
        }
        self.write(place, &out)
    }

    pub fn party(&self) -> Party {
        let count = self.party_count().unwrap_or(0).min(6);
        (0..count)
            .map(|slot| decode_pk6(&self.read(Where::Party(slot))))
            .collect()
    }

    pub fn pc(&self) -> (Boxes, Vec<String>) {
        let boxes = (0..self.boxes)
            .map(|b| {
                (0..30)
                    .map(|i| decode_pk6(&self.read(Where::Box(b, i))))
                    .collect()
            })
            .collect();
        let mut names = box_labels(self.boxes);
        if let Some(at) = self.names_at {
            for (b, name) in names.iter_mut().enumerate() {
                let given = text::gen6(self.raw.part(at + 0x22 * b, at + 0x22 * (b + 1)));
                if !given.is_empty() {
                    *name = given;
                }
            }
        }
        (boxes, names)
    }

    pub fn empty_slot(&self) -> Result<Vec<u8>> {
        let mut order: Vec<(Vec<u8>, usize)> = Vec::new();
        let mut known: HashMap<Vec<u8>, usize> = HashMap::new();
        for b in 0..self.boxes {
            for i in 0..30 {
                let raw = self.read(Where::Box(b, i));
                if decode_pk6(&raw).is_some() {
                    continue;
                }
                let index = *known.entry(raw.clone()).or_insert(order.len());
                match order.get_mut(index) {
                    Some((_, count)) => *count += 1,
                    None => order.push((raw, 1)),
                }
            }
        }
        let most = order.iter().map(|(_, count)| *count).max();
        match order.into_iter().find(|(_, count)| Some(*count) == most) {
            Some((raw, _)) => Ok(raw),
            None => empty_box_mon(),
        }
    }

    pub fn template(&self) -> Result<Vec<u8>> {
        let trainer = self.trainer()?;
        let good: Vec<Vec<u8>> = (0..self.party_count()?)
            .map(|slot| pk6_decrypt(&self.read(Where::Party(slot))))
            .filter(|pk| pk6_sum_ok(pk) && pk.peek16(8) != 0)
            .collect();
        let own = good
            .iter()
            .find(|pk| pk.peek16(0x0C) == trainer.tid && pk.peek16(0x0E) == trainer.sid);
        own.or(good.first()).cloned().ok_or_else(|| {
            Error::value("aucun Pokémon lisible dans l'équipe pour servir de modèle")
        })
    }
}

pub fn empty_box_mon() -> Result<Vec<u8>> {
    pk6_encrypt(&[0; PK6_BOX])
}
