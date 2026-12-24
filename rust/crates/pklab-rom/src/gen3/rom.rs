use super::scan;
use crate::bytes::{
    bits_at, clip, find_all, pack16, part, put, put16, put8, put_bits, put_words, u16_at, u8_at,
};
use crate::error::{refuse, Res, RomError};
use crate::game::{Evo, Game, Learnset, Limits, Move};
use crate::gba::{pointer, GBA};
use crate::tables::gen3::*;

pub const LAST_SPECIES: u16 = 386;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family3 {
    RubySapphire,
    Emerald,
    FireLeaf,
}

pub struct Tables3 {
    pub starters: &'static [u16],
    pub eggs: &'static [u16],
    pub gifts: &'static [(u16, u8)],
    pub statics: &'static [(u16, u8)],
    pub events: &'static [(u16, u8)],
    pub trade: (u16, u16, usize),
    pub run_code: &'static [u8],
}

static RUBY: Tables3 = Tables3 {
    starters: STARTERS3_RS,
    eggs: EGGS3_RS,
    gifts: GIFTS3_RS,
    statics: STATICS3_RS,
    events: EVENTMONS3_RS,
    trade: TRADES3_RS,
    run_code: RUN_SIG3_RS,
};
static EMERALD: Tables3 = Tables3 {
    starters: STARTERS3_E,
    eggs: EGGS3_E,
    gifts: GIFTS3_E,
    statics: STATICS3_E,
    events: EVENTMONS3_E,
    trade: TRADES3_E,
    run_code: RUN_SIG3_E,
};
static FIRE: Tables3 = Tables3 {
    starters: STARTERS3_FRLG,
    eggs: EGGS3_FRLG,
    gifts: GIFTS3_FRLG,
    statics: STATICS3_FRLG,
    events: EVENTMONS3_FRLG,
    trade: TRADES3_FRLG,
    run_code: RUN_SIG3_FRLG,
};

pub fn family(title: &str) -> Option<Family3> {
    match title {
        "POKEMON EMER" => Some(Family3::Emerald),
        "POKEMON FIRE" | "POKEMON LEAF" => Some(Family3::FireLeaf),
        "POKEMON RUBY" | "POKEMON SAPP" => Some(Family3::RubySapphire),
        _ => None,
    }
}

pub fn to5_type(t: u8) -> u8 {
    match t {
        0..=8 => t,
        9 => 0,
        _ => t - 1,
    }
}

pub fn to4_type(t: u8) -> u8 {
    if t < 9 {
        t
    } else {
        t + 1
    }
}

pub fn to5_method(m: u16) -> u16 {
    if m < 7 {
        m
    } else {
        m.saturating_add(1)
    }
}

pub fn to4_method(m: u16) -> u16 {
    match m {
        7 => 5,
        0..=6 => m,
        _ => m - 1,
    }
}

pub struct Dex {
    nat_of: Vec<u16>,
    int_of: Vec<u16>,
}

impl Dex {
    pub fn read(rom: &[u8]) -> Res<Self> {
        let first: Vec<u16> = (1..252).collect();
        let at = one(rom, &pack16(&first), "Pokédex national", 0)?;
        let mut dex = Self {
            nat_of: vec![0; 412],
            int_of: vec![0; usize::from(LAST_SPECIES) + 1],
        };
        for i in 1..412_u16 {
            let n = u16_at(rom, at + 2 * (usize::from(i) - 1))?;
            if (1..=LAST_SPECIES).contains(&n) {
                dex.nat_of[usize::from(i)] = n;
                dex.int_of[usize::from(n)] = i;
            }
        }
        Ok(dex)
    }

    pub fn nat(&self, internal: u16) -> u16 {
        let found = self.nat_of.get(usize::from(internal));
        found.copied().unwrap_or(0)
    }

    pub fn internal(&self, nat: u16) -> Res<u16> {
        let found = self.int_of.get(usize::from(nat)).copied();
        found.filter(|i| *i != 0).ok_or(RomError::Truncated)
    }
}

pub fn stats_table(rom: &[u8]) -> Res<usize> {
    one(rom, &[45, 49, 49, 45, 65, 65, 12, 3, 45], "stats", 28)
}

pub struct Tutors {
    pub at: usize,
    pub count: usize,
    pub compat: usize,
    pub width: usize,
}

pub struct Rom3 {
    pub rom: Vec<u8>,
    pub key: String,
    pub family: Family3,
    pub t: &'static Tables3,
    pub dex: Dex,
    pub tm_lists: Vec<usize>,
    pub items: Option<usize>,
    pub tutors: Option<Tutors>,
    pub trainers: Vec<usize>,
    base: usize,
    moves: usize,
    evo: usize,
    learn: usize,
    compat: usize,
}

fn one(rom: &[u8], pattern: &[u8], what: &str, back: usize) -> Res<usize> {
    let hits = find_all(rom, pattern);
    match hits[..] {
        [at] => at.checked_sub(back).ok_or(RomError::Truncated),
        _ => refuse(format!(
            "3G : table {what} introuvable ({} résultats)",
            hits.len()
        )),
    }
}

fn single(hits: Vec<usize>, back: usize, message: &str) -> Res<usize> {
    match hits[..] {
        [at] => at.checked_sub(back).ok_or(RomError::Truncated),
        _ => refuse(message),
    }
}

pub fn find_items(rom: &[u8]) -> Option<usize> {
    let id = |at: usize, i: usize| u16_at(rom, at + 44 * i + 14).is_ok_and(|v| usize::from(v) == i);
    let end = rom.len().saturating_sub(44 * 12);
    let order = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 0];
    (0..end)
        .step_by(4)
        .find(|at| order.iter().all(|i| id(*at, *i)))
}

fn find_tutors(rom: &[u8], family: Family3) -> Option<Tutors> {
    let at = crate::bytes::only(rom, &pack16(&[5, 14, 25, 34, 38]))?;
    let (count, width) = if family == Family3::Emerald {
        (30, 4)
    } else {
        (15, 2)
    };
    let compat = (at + 2 * count).next_multiple_of(width);
    let empty = part(rom, compat, width).is_ok_and(|b| b.iter().all(|v| *v == 0));
    empty.then_some(Tutors {
        at,
        count,
        compat,
        width,
    })
}

fn first_compat() -> [u8; 8] {
    let tms = [6, 9, 10, 11, 17, 19, 21, 22, 27, 32, 36, 42, 43, 44, 45];
    let hms = [1, 4, 5, 6].map(|h| 50 + h);
    let bits = tms.iter().chain(&hms).fold(0_u64, |b, t| b | 1 << (t - 1));
    bits.to_le_bytes()
}

impl Rom3 {
    pub fn new(rom: Vec<u8>, key: &str) -> Res<Self> {
        let Some(family) = family(key) else {
            return refuse("jeu non pris en charge");
        };
        let r = &rom[..];
        let is = |at: usize, bytes: &[u8]| r.get(at..).is_some_and(|z| z.starts_with(bytes));
        let base = stats_table(r)?;
        let mut moves = find_all(r, &[0, 40, 0, 100, 35]);
        moves.retain(|o| is(o + 13, &[50, 1, 100, 25]));
        let moves = single(moves, 12, "3G : table des attaques introuvable")?;
        let mut evo = find_all(r, &pack16(&[4, 16, 2, 0]));
        evo.retain(|o| is(o + 40, &pack16(&[4, 32, 3])));
        let evo = single(evo, 40, "3G : table des évolutions introuvable")?;
        let first = pack16(&[33 | 1 << 9, 45 | 4 << 9, 73 | 7 << 9]);
        let learned = one(r, &first, "attaques par niveau", 0)?;
        let learn = match find_all(r, &(GBA + learned as u32).to_le_bytes())[..] {
            [a, b] if b - a == 4 => a,
            [a] if a >= 4 => a - 4,
            _ => return refuse("3G : pointeurs des attaques par niveau introuvables"),
        };
        let mut compat = find_all(r, &first_compat());
        compat.retain(|o| *o >= 8 && is(o - 8, &[0; 8]));
        let compat = single(compat, 8, "3G : table de compatibilité CT introuvable")?;
        let tm_lists = find_all(r, &pack16(&[264, 337, 352, 347, 46]));
        let list = tm_lists.first().map(|o| clip(r, *o, o + 116));
        if !list.is_some_and(|l| tm_lists.iter().all(|o| is(*o, l))) {
            return refuse("3G : liste des CT introuvable");
        }
        let dex = Dex::read(r)?;
        if dex.int_of.iter().skip(1).any(|i| *i == 0) {
            return refuse("3G : correspondance des numéros d'espèces incomplète");
        }
        Ok(Self {
            items: find_items(r),
            tutors: find_tutors(r, family),
            t: match family {
                Family3::RubySapphire => &RUBY,
                Family3::Emerald => &EMERALD,
                Family3::FireLeaf => &FIRE,
            },
            key: key.to_string(),
            trainers: Vec::new(),
            family,
            dex,
            tm_lists,
            base,
            moves,
            evo,
            learn,
            compat,
            rom,
        })
    }

    pub fn find_trainers(&mut self) {
        self.trainers = scan::trainers(&self.rom, &self.dex);
    }

    pub fn species_at(&self, at: usize) -> Res<u16> {
        Ok(self.dex.nat(u16_at(&self.rom, at)?))
    }

    pub fn put_species(&mut self, at: usize, nat: u16) -> Res<()> {
        let value = self.dex.internal(nat)?;
        put16(&mut self.rom, at, value)
    }

    pub fn item_table(&self) -> Res<usize> {
        match self.items {
            Some(at) => Ok(at),
            None => refuse("3G : table des objets introuvable"),
        }
    }

    pub fn raw_type(&self, s: u16) -> Res<u8> {
        u8_at(&self.rom, self.stats_at(s)? + 6)
    }

    fn row(&self, table: usize, size: usize, s: u16) -> Res<usize> {
        Ok(table + size * usize::from(self.dex.internal(s)?))
    }

    fn stats_at(&self, s: u16) -> Res<usize> {
        self.row(self.base, 28, s)
    }

    fn evo_at(&self, s: u16) -> Res<usize> {
        self.row(self.evo, 40, s)
    }

    fn learn_at(&self, s: u16) -> Res<usize> {
        pointer(&self.rom, self.row(self.learn, 4, s)?)
    }
}

impl Game for Rom3 {
    fn limits(&self) -> Limits {
        Limits {
            species: LAST_SPECIES,
            moves: 354,
            abilities: 77,
            types: 17,
        }
    }

    fn tm_count(&self) -> u32 {
        50
    }

    fn hm_count(&self) -> u32 {
        8
    }

    fn max_item(&self) -> u16 {
        376
    }

    fn has_move_category(&self) -> bool {
        false
    }

    fn held_item_pool(&self) -> Res<Vec<u16>> {
        let mut out = Vec::new();
        let Some(items) = self.items else {
            return Ok(out);
        };
        for i in 1..400 {
            let at = items + 44 * usize::from(i);
            let Ok(row) = part(&self.rom, at, 44) else {
                break;
            };
            let id = u16_at(row, 14)?;
            if id != i && id != 0 {
                break;
            }
            if id == i && row[18] != 0 {
                out.push(i);
            }
        }
        Ok(out)
    }

    fn stats(&self, s: u16) -> Res<Vec<u8>> {
        Ok(part(&self.rom, self.stats_at(s)?, 6)?.to_vec())
    }

    fn set_stats(&mut self, s: u16, stats: &[u8]) -> Res<()> {
        let at = self.stats_at(s)?;
        put(&mut self.rom, at, stats)
    }

    fn types(&self, s: u16) -> Res<(u8, u8)> {
        let at = self.stats_at(s)? + 6;
        let (a, b) = (u8_at(&self.rom, at)?, u8_at(&self.rom, at + 1)?);
        Ok((to5_type(a), to5_type(b)))
    }

    fn set_types(&mut self, s: u16, types: (u8, u8)) -> Res<()> {
        let at = self.stats_at(s)? + 6;
        put(&mut self.rom, at, &[to4_type(types.0), to4_type(types.1)])
    }

    fn abilities(&self, s: u16) -> Res<[u16; 3]> {
        let at = self.stats_at(s)? + 22;
        let (a, b) = (u8_at(&self.rom, at)?, u8_at(&self.rom, at + 1)?);
        Ok([a.into(), b.into(), 0])
    }

    fn set_abilities(&mut self, s: u16, abilities: [u16; 3]) -> Res<()> {
        let at = self.stats_at(s)? + 22;
        put(&mut self.rom, at, &[abilities[0] as u8, abilities[1] as u8])
    }

    fn tm_bits(&self, s: u16) -> Res<u128> {
        bits_at(&self.rom, self.row(self.compat, 8, s)?, 8)
    }

    fn set_tm_bits(&mut self, s: u16, bits: u128) -> Res<()> {
        let at = self.row(self.compat, 8, s)?;
        put_bits(&mut self.rom, at, 8, bits)
    }

    fn set_growth(&mut self, s: u16, curve: u8) -> Res<()> {
        let at = self.stats_at(s)? + 19;
        put8(&mut self.rom, at, curve)
    }

    fn raise_catch_rate(&mut self, s: u16, rate: u8) -> Res<()> {
        let at = self.stats_at(s)? + 8;
        let old = u8_at(&self.rom, at)?;
        put8(&mut self.rom, at, old.max(rate))
    }

    fn set_held_items(&mut self, s: u16, items: [u16; 3]) -> Res<()> {
        let at = self.stats_at(s)? + 12;
        put_words(&mut self.rom, at, &items[..2])
    }

    fn learnset(&self, s: u16) -> Res<Learnset> {
        let mut at = self.learn_at(s)?;
        let mut out = Vec::new();
        loop {
            let v = u16_at(&self.rom, at)?;
            if v == 0xFFFF {
                return Ok(out);
            }
            out.push((v & 0x1FF, v >> 9));
            at += 2;
        }
    }

    fn set_learnset(&mut self, s: u16, entries: &[(u16, u16)]) -> Res<()> {
        let at = self.learn_at(s)?;
        let words: Vec<u16> = entries.iter().map(|(m, lv)| m | lv << 9).collect();
        put_words(&mut self.rom, at, &words)
    }

    fn evolutions(&self, s: u16) -> Res<Vec<Evo>> {
        let at = self.evo_at(s)?;
        (0..5)
            .map(|i| {
                let word = |k: usize| u16_at(&self.rom, at + 8 * i + 2 * k);
                Ok(Evo {
                    method: to5_method(word(0)?),
                    param: word(1)?,
                    target: self.dex.nat(word(2)?),
                })
            })
            .collect()
    }

    fn set_evo(&mut self, s: u16, slot: usize, evo: Evo) -> Res<()> {
        let at = self.evo_at(s)? + 8 * slot;
        let target = if evo.target == 0 {
            0
        } else {
            self.dex.internal(evo.target)?
        };
        let row = [to4_method(evo.method), evo.param, target, 0];
        put_words(&mut self.rom, at, &row)
    }

    fn set_evo_target(&mut self, s: u16, slot: usize, target: u16) -> Res<()> {
        let at = self.evo_at(s)? + 8 * slot + 4;
        self.put_species(at, target)
    }

    fn clear_evolutions(&mut self, s: u16) -> Res<()> {
        let at = self.evo_at(s)?;
        put(&mut self.rom, at, &[0; 40])
    }

    fn move_data(&self, m: u16) -> Res<Move> {
        let raw = part(&self.rom, self.moves + 12 * usize::from(m), 5)?;
        let (power, kind) = (raw[1], raw[2]);
        Ok(Move {
            kind: to5_type(kind),
            cat: match (power, kind) {
                (0, _) => 0,
                (_, 0..=8) => 1,
                _ => 2,
            },
            power,
            acc: raw[3],
            pp: raw[4],
        })
    }

    fn set_move(&mut self, m: u16, data: Move) -> Res<()> {
        let at = self.moves + 12 * usize::from(m) + 1;
        let raw = [data.power, to4_type(data.kind), data.acc, data.pp];
        put(&mut self.rom, at, &raw)
    }
}
