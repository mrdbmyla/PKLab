use super::battle::find_table;
use super::decode::{crypt, decode, STATS, STATS_SIZE};
use super::memory::{block, store, Memory};
use super::order::Rest;
use super::reader::{places, Reader, PARTY_MON, SLOT};
use super::Game;
use crate::bytes::{array, u16_at, u32_at};
use crate::mon::{identity, Mon};
use crate::nds::Cheat;
use crate::tables::CTR_EXP_CODE;
use pklab_save::data::move_pp;
use pklab_save::pk::{pk6_decrypt, pk6_encrypt, PK6_BOX};
use regex::bytes::Regex;
use std::collections::BTreeSet;
use std::sync::LazyLock;

const CODE: u32 = 0x30_0000;
const CODE_SIZE: usize = 0x8_0000;
const CHECK: usize = 20;
const SKIP: u32 = 12;
const NOTHING: [u8; 8] = [0x00, 0xF0, 0x20, 0xE3, 0x00, 0xF0, 0x20, 0xE3];
const EXP_SHARE: u16 = 216;
const MOST_MONEY: u32 = 9_999_999;
const MOST_ITEMS: u16 = 999;
const GIVEN: u16 = 999;
const MASTER_BALL: u16 = 1;
const RARE_CANDY: u16 = 50;

static EXP_CHECK: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(CTR_EXP_CODE).ok());

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    NoGame,
    NoPlayer,
    InBattle,
    NoParty,
    Read,
    Write,
    NoExpCode,
    BadMoney,
    BadBag,
    FullBag,
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Failure::NoGame => "Aucun jeu 3DS détecté",
            Failure::NoPlayer => "Partie du joueur non localisée (es-tu bien en jeu ?)",
            Failure::InBattle => "Pas pendant un combat",
            Failure::NoParty => "Équipe non localisée",
            Failure::Read => "Lecture mémoire impossible",
            Failure::Write => "Écriture impossible",
            Failure::NoExpCode => "calcul d'expérience introuvable",
            Failure::BadMoney => "Adresse argent non confirmée (valeur actuelle improbable)",
            Failure::BadBag => "Sac non reconnu (valeurs improbables)",
            Failure::FullBag => "Poche pleine (aucun emplacement libre)",
        })
    }
}

type Done = Result<(), Failure>;

fn written(memory: &mut dyn Memory, address: u32, data: &[u8]) -> Done {
    store(memory, address, data)
        .then_some(())
        .ok_or(Failure::Write)
}

fn with_full_pp(pk: &mut [u8], gen: u8) {
    for slot in 0..4 {
        let id = u16_at(pk, 0x5A + 2 * slot).unwrap_or_default();
        let base = u32::from(move_pp(gen, id));
        let ups = pk.get(0x66 + slot).copied().unwrap_or_default();
        if let Some(pp) = pk.get_mut(0x62 + slot).filter(|_| id != 0 && base != 0) {
            *pp = u8::try_from(base + base * u32::from(ups) / 5).unwrap_or(u8::MAX);
        }
    }
}

impl Reader {
    fn exp_code(&mut self, memory: &mut dyn Memory, game: &Game) -> Option<(u32, [u8; 8])> {
        let check = EXP_CHECK.as_ref()?;
        let tail = |raw: &[u8]| array(raw, SKIP as usize);
        if let Some(at) = self.exp_at {
            let raw = block(memory, at, CHECK).filter(|raw| check.is_match(raw))?;
            return Some((at, tail(&raw)?));
        }
        for (at, size) in [(game.exp_code, CHECK), (CODE, CODE_SIZE)] {
            let code = block(memory, at, size)?;
            let hits = check.find_iter(&code);
            let mut hits = hits.filter(|hit| hit.start().is_multiple_of(4));
            if let (Some(hit), None) = (hits.next(), hits.next()) {
                let at = at + hit.start() as u32;
                self.exp_at = Some(at);
                return Some((at, tail(hit.as_bytes())?));
            }
        }
        None
    }

    fn patch_exp(&mut self, memory: &mut dyn Memory, game: &Game, on: bool) -> bool {
        let Some((at, code)) = self.exp_code(memory, game) else {
            return false;
        };
        if on == (code == NOTHING) {
            return true;
        }
        if on {
            self.exp_old = Some(code);
        }
        let wanted = if on { Some(NOTHING) } else { self.exp_old };
        wanted.is_some_and(|code| store(memory, at + SKIP, &code))
    }

    pub fn exp_all(&mut self, memory: &mut dyn Memory) -> Option<bool> {
        let game = self.game?;
        let (at, flag) = game.exp_all;
        let [current, ..] = array::<4>(&block(memory, at, 4)?, 0)?;
        if current & flag == 0 {
            return Some(false);
        }
        let patched = self.exp_code(memory, game);
        if patched.is_some_and(|(_, code)| code == NOTHING) {
            return Some(true);
        }
        let (at, count) = game.key_items;
        let raw = block(memory, at, 4 * count as usize);
        Some(raw.is_some_and(|raw| game.slots(&raw).any(|(id, _)| id == EXP_SHARE)))
    }

    pub fn set_exp_all(&mut self, memory: &mut dyn Memory, on: bool) -> Done {
        let game = self.game.ok_or(Failure::Read)?;
        let (at, flag) = game.exp_all;
        let mut raw = block(memory, at, 4).ok_or(Failure::Read)?;
        if !self.patch_exp(memory, game, on) && on {
            return Err(Failure::NoExpCode);
        }
        if let Some(current) = raw.first_mut() {
            *current = if on {
                *current | flag
            } else {
                *current & !flag
            };
        }
        written(memory, at, &raw)
    }

    pub fn keep_exp_all(&mut self, memory: &mut dyn Memory) -> bool {
        match self.game {
            Some(game) if self.exp_kept => {
                self.patch_exp(memory, game, true);
            }
            Some(_) => self.exp_kept = self.set_exp_all(memory, true).is_ok(),
            None => {}
        }
        self.exp_kept
    }

    pub fn heal_party(&self, memory: &mut dyn Memory) -> Done {
        let game = self.game.ok_or(Failure::NoGame)?;
        let mut healed = 0;
        for at in places(memory, game) {
            let raw = block(memory, at, PARTY_MON);
            let Some(raw) = raw.filter(|raw| decode(raw, STATS).is_some()) else {
                break;
            };
            let stored = raw.get(..PK6_BOX).ok_or(Failure::Read)?;
            let stats = raw.get(STATS..STATS + STATS_SIZE).ok_or(Failure::Read)?;
            let seed = u32_at(&raw, 0).ok_or(Failure::Read)?;
            let mut pk = pk6_decrypt(stored);
            with_full_pp(&mut pk, game.gen);
            let mut stats = crypt(stats, seed);
            if let [a, b, _, _, hp, most, ..] = stats.as_chunks_mut::<2>().0 {
                (*a, *b, *hp) = ([0; 2], [0; 2], *most);
            }
            let pk = pk6_encrypt(&pk).map_err(|_| Failure::Write)?;
            if pk != stored {
                written(memory, at, &pk)?;
            }
            written(memory, at + STATS as u32, &crypt(&stats, seed))?;
            healed += 1;
        }
        if healed == 0 {
            return Err(Failure::NoParty);
        }
        Ok(())
    }

    pub fn faint_party(
        &self,
        memory: &mut dyn Memory,
        identities: &BTreeSet<String>,
    ) -> Result<BTreeSet<String>, Failure> {
        let game = self.game.ok_or(Failure::NoGame)?;
        let mut done = BTreeSet::new();
        let Ok(rest) = Rest::read(memory, game) else {
            return Ok(done);
        };
        let mut team = vec![];
        for place in &rest.order {
            let at = game.party + (SLOT * place) as u32;
            let raw = block(memory, at, PARTY_MON).ok_or(Failure::Read)?;
            let mon = decode(&raw, STATS).ok_or(Failure::Read)?;
            team.push((at, identity(&mon), mon, raw));
        }
        let stays = |(_, id, mon, _): &(u32, String, Mon, Vec<u8>)| {
            !identities.contains(id) && !mon.egg && mon.hp > 0
        };
        if !team.iter().any(stays) {
            return Ok(done);
        }
        let lost = team.iter().filter(|(_, id, mon, _)| {
            let twins = team.iter().filter(|(_, other, ..)| other == id).count();
            identities.contains(id) && twins == 1 && !mon.egg && mon.hp > 0
        });
        let mut lost = lost.peekable();
        if lost.peek().is_none() || find_table(memory, game).is_some() {
            return Ok(done);
        }
        if !rest.guard(memory, game) {
            return Err(Failure::Write);
        }
        for (at, id, _, raw) in lost {
            let stats = raw.get(STATS..STATS + STATS_SIZE).ok_or(Failure::Read)?;
            let seed = u32_at(raw, 0).ok_or(Failure::Read)?;
            let mut stats = crypt(stats, seed);
            if let [a, b, _, _, hp, ..] = stats.as_chunks_mut::<2>().0 {
                (*a, *b, *hp) = ([0; 2], [0; 2], [0; 2]);
            }
            written(memory, at + STATS as u32, &crypt(&stats, seed))?;
            done.insert(id.clone());
        }
        Ok(done)
    }

    pub fn cheat(&self, memory: &mut dyn Memory, cheat: Cheat) -> Done {
        let game = self.game.ok_or(Failure::NoGame)?;
        match cheat {
            Cheat::Repel => {
                let (at, steps) = game.repel;
                written(memory, at, &steps.to_le_bytes())
            }
            Cheat::Money => {
                let raw = block(memory, game.money, 4).ok_or(Failure::Read)?;
                if u32_at(&raw, 0).is_none_or(|money| money > MOST_MONEY) {
                    return Err(Failure::BadMoney);
                }
                written(memory, game.money, &MOST_MONEY.to_le_bytes())
            }
            Cheat::MasterBall => give(memory, game, game.items, MASTER_BALL),
            Cheat::RareCandy => give(memory, game, game.medicine, RARE_CANDY),
        }
    }
}

fn give(memory: &mut dyn Memory, game: &Game, (at, count): (u32, u32), item: u16) -> Done {
    let raw = block(memory, at, 4 * count as usize).ok_or(Failure::Read)?;
    let slots: Vec<(u16, u16)> = game.slots(&raw).collect();
    if slots
        .iter()
        .any(|(id, count)| *count > MOST_ITEMS || (*id == 0 && *count != 0))
    {
        return Err(Failure::BadBag);
    }
    let place = |wanted: u16| slots.iter().position(|(id, _)| *id == wanted);
    let place = place(item).or_else(|| place(0)).ok_or(Failure::FullBag)?;
    let held = slots.get(place).map_or(0, |(_, count)| *count);
    let count = u32::from(held.saturating_add(GIVEN).min(MOST_ITEMS));
    let kept =
        u32_at(&raw, 4 * place).filter(|_| game.gen == 7 && slots.get(place) != Some(&(0, 0)));
    let word = if game.gen == 7 {
        kept.unwrap_or(0) & !0xF_FFFF | u32::from(item) | count << 10
    } else {
        u32::from(item) | count << 16
    };
    written(memory, at + 4 * place as u32, &word.to_le_bytes())
}
