use super::ram::{offset, MainRam, Read, Unreadable, View};
use super::reader::{moved, Reader};
use super::PARTY_SLOTS;
use crate::bytes::{u16_at, u32_at};
use crate::tables::{Edits, EXP_CODE4, EXP_CODE5};
use pklab_save::data::move_pp;
use pklab_save::pk::{pk45_pack, pk45_unpack, PK45_BOX};
use regex::bytes::Regex;
use std::collections::BTreeSet;

const GENES: usize = 0x10;
const EGG: u32 = 1 << 30;
const EXP_AT: u32 = 0x0219_0000;
const EXP_SIZE: usize = 0xD_0000;
const MASKED: usize = 10;
const REPEL_STEPS: u8 = 250;
const MOST_MONEY: u32 = 999_999;
const POCKET_SLOTS: u32 = 60;
const GIVEN: u16 = 999;
const MOST_ITEMS: u16 = 99;
const MASTER_BALL: u16 = 1;
const RARE_CANDY: u16 = 50;
const PARTY_EXTRA: usize = 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cheat {
    MasterBall,
    RareCandy,
    Money,
    Repel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    NoPlayer,
    NoParty,
    BadParty,
    Read,
    Write,
    BadMoney,
    FullBag,
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Failure::NoPlayer => "Partie du joueur non localisée (es-tu bien en jeu ?)",
            Failure::NoParty => "Équipe non localisée",
            Failure::BadParty => "Équipe illisible",
            Failure::Read => "Lecture mémoire impossible",
            Failure::Write => "Écriture mémoire impossible",
            Failure::BadMoney => "Adresse argent non confirmée (valeur actuelle improbable)",
            Failure::FullBag => "Sac plein (aucun emplacement libre trouvé)",
        })
    }
}

impl From<Unreadable> for Failure {
    fn from(_: Unreadable) -> Self {
        Failure::Read
    }
}

pub(super) struct Site {
    at: u32,
    old: Vec<u8>,
    new: Vec<u8>,
}

pub(super) type Sites = Vec<Site>;

fn write(ram: &mut dyn MainRam, address: u32, data: &[u8]) -> Read<()> {
    let start = offset(address)?;
    if start + data.len() > View::new(ram.bytes()).len() {
        return Err(Unreadable);
    }
    ram.write(start, data);
    Ok(())
}

fn with_mask(new: &[u8], mask: u8) -> Vec<u8> {
    let rest = new.iter().skip(1).copied();
    std::iter::once(mask).chain(rest).collect()
}

fn sites(code: &[u8], rules: Edits, mask: Option<u8>) -> Option<Sites> {
    let mut out = vec![];
    for (pattern, edits) in rules {
        let pattern = Regex::new(pattern).ok()?;
        let mut hits = pattern.find_iter(code);
        let (Some(hit), None) = (hits.next(), hits.next()) else {
            return None;
        };
        for (by, new) in *edits {
            let start = hit.start() + by;
            let old = code.get(start..start + new.len())?.to_vec();
            let new = match mask.filter(|_| new.len() == MASKED) {
                Some(mask) => with_mask(new, mask),
                None => new.to_vec(),
            };
            let at = EXP_AT + start as u32;
            out.push(Site { at, old, new });
        }
    }
    Some(out)
}

impl Reader {
    fn hatched(&self, view: View, party: u32) -> Read<u8> {
        let mut mask = 0x3F;
        for i in 0..view.u32(party.wrapping_sub(4))?.min(PARTY_SLOTS) {
            let raw = view.bytes(party.wrapping_add(i * self.game.slot), PK45_BOX)?;
            let pk = pk45_unpack(raw).map_err(|_| Unreadable)?;
            let words = pk.parts.iter().flat_map(|part| part.as_chunks::<2>().0);
            let sum = words.fold(0_u16, |sum, word| {
                sum.wrapping_add(u16::from_le_bytes(*word))
            });
            if Some(sum) != u16_at(raw, 6) {
                return Ok(self.exp_mask);
            }
            let [_, attacks, _, _] = &pk.parts;
            if u32_at(attacks, 0x10).is_some_and(|word| word >> 30 & 1 == 1) {
                mask &= !(1 << i);
            }
        }
        Ok(mask)
    }

    pub fn exp_all(
        &mut self,
        ram: &mut dyn MainRam,
        on: bool,
        party: Option<u32>,
    ) -> Result<bool, Failure> {
        let new_game = self.game.gen == 5;
        if let Some(party) = party.filter(|_| on && new_game) {
            self.exp_mask = self.hatched(View::new(ram.bytes()), party)?;
        }
        if let Some(mut sites) = self.exp.take() {
            let view = View::new(ram.bytes());
            let current: Read<Vec<Vec<u8>>> = sites
                .iter()
                .map(|site| Ok(view.bytes(site.at, site.new.len())?.to_vec()))
                .collect();
            let current = match current {
                Ok(current) => current,
                Err(error) => {
                    self.exp = Some(sites);
                    return Err(error.into());
                }
            };
            let mut pairs = current.iter().zip(&sites);
            if pairs.all(|(current, site)| *current == site.old || *current == site.new) {
                if let Some(last) = sites.last_mut().filter(|_| new_game) {
                    last.new = with_mask(&last.new, self.exp_mask);
                }
                for (current, site) in current.iter().zip(&sites) {
                    let wanted = if on { &site.new } else { &site.old };
                    if current != wanted {
                        write(ram, site.at, wanted)?;
                    }
                }
                self.exp = Some(sites);
                return Ok(true);
            }
        }
        if !on {
            return Ok(true);
        }
        let code = View::new(ram.bytes()).bytes(EXP_AT, EXP_SIZE)?;
        let found = if new_game {
            sites(code, EXP_CODE5, Some(self.exp_mask))
        } else {
            sites(code, EXP_CODE4, None)
        };
        let Some(found) = found else {
            return Ok(false);
        };
        for site in &found {
            write(ram, site.at, &site.new)?;
        }
        self.exp = Some(found);
        Ok(true)
    }

    pub fn heal_party(&self, ram: &mut dyn MainRam, party: u32) -> Result<(), Failure> {
        if !self.is_party(View::new(ram.bytes()), party) {
            return Err(Failure::NoPlayer);
        }
        self.heal(ram, party).map_err(|failure| match failure {
            Failure::Read => Failure::Write,
            known => known,
        })
    }

    fn heal(&self, ram: &mut dyn MainRam, party: u32) -> Result<(), Failure> {
        let count = View::new(ram.bytes()).u32(party.wrapping_sub(4))?;
        if !(1..=PARTY_SLOTS).contains(&count) {
            return Err(Failure::NoParty);
        }
        for i in 0..count {
            let at = party.wrapping_add(i * self.game.slot);
            let raw = View::new(ram.bytes())
                .bytes(at, self.game.slot as usize)?
                .to_vec();
            let mut pk = pk45_unpack(&raw).map_err(|_| Failure::BadParty)?;
            if pk45_pack(&pk).ok().as_ref() != Some(&raw) || pk.tail.len() < PARTY_EXTRA {
                return Err(Failure::BadParty);
            }
            let [_, attacks, _, _] = &mut pk.parts;
            for slot in 0..4 {
                let id = u16_at(attacks, 2 * slot).unwrap_or_default();
                let base = u32::from(move_pp(self.game.gen, id));
                let ups = attacks.get(12 + slot).copied().unwrap_or_default();
                if let Some(pp) = attacks.get_mut(8 + slot).filter(|_| base != 0) {
                    *pp = u8::try_from(base + base * u32::from(ups) / 5).unwrap_or(u8::MAX);
                }
            }
            let [_, _, _, hp, most, ..] = pk.tail.as_chunks_mut::<2>().0 else {
                return Err(Failure::BadParty);
            };
            *hp = *most;
            pk.tail.iter_mut().take(4).for_each(|byte| *byte = 0);
            let healed = pk45_pack(&pk).map_err(|_| Failure::BadParty)?;
            if healed != raw {
                write(ram, at, &healed)?;
            }
        }
        Ok(())
    }

    pub fn faint_party(
        &self,
        ram: &mut dyn MainRam,
        party: u32,
        identities: &BTreeSet<String>,
    ) -> Result<BTreeSet<String>, Failure> {
        let count = View::new(ram.bytes()).u32(party.wrapping_sub(4))?;
        if !(1..=PARTY_SLOTS).contains(&count) {
            return Ok(BTreeSet::new());
        }
        let mut slots = vec![];
        for i in 0..count {
            let at = party.wrapping_add(i * self.game.slot);
            let raw = View::new(ram.bytes()).bytes(at, self.game.slot as usize)?;
            let identity = format!("p{}", u32_at(raw, 0).unwrap_or_default());
            slots.push((at, raw.to_vec(), identity));
        }
        if !slots.iter().any(|slot| identities.contains(&slot.2)) {
            return Ok(BTreeSet::new());
        }
        let stays = |(_, raw, identity): &(u32, Vec<u8>, String)| {
            let pk = pk45_unpack(raw).ok();
            !identities.contains(identity)
                && pk.is_some_and(|pk| {
                    let genes = u32_at(&pk.parts[1], GENES).unwrap_or(EGG);
                    genes & EGG == 0 && u16_at(&pk.tail, 6).is_some_and(|hp| hp > 0)
                })
        };
        if !slots.iter().any(stays) {
            return Ok(BTreeSet::new());
        }
        let mut watched = vec![];
        if !self.game.is_sequel() {
            let Ok(free) = self.free_player(View::new(ram.bytes()), party) else {
                return Ok(BTreeSet::new());
            };
            watched = free;
        }
        let mut done = BTreeSet::new();
        for (at, raw, identity) in &slots {
            let twins = slots.iter().filter(|slot| slot.2 == *identity).count();
            if twins > 1 || !identities.contains(identity) {
                continue;
            }
            let mut pk = pk45_unpack(raw).map_err(|_| Failure::BadParty)?;
            if pk45_pack(&pk).ok().as_ref() != Some(raw) || pk.tail.len() < PARTY_EXTRA {
                continue;
            }
            let egg = u32_at(&pk.parts[1], GENES).unwrap_or(EGG) & EGG != 0;
            if egg || u16_at(&pk.tail, 6) == Some(0) {
                continue;
            }
            for (at, byte) in pk.tail.iter_mut().take(8).enumerate() {
                if !(4..6).contains(&at) {
                    *byte = 0;
                }
            }
            let fainted = pk45_pack(&pk).map_err(|_| Failure::BadParty)?;
            for (at, word) in watched.drain(..) {
                write(ram, at, &word.to_le_bytes())?;
            }
            write(ram, *at, &fainted)?;
            done.insert(identity.clone());
        }
        Ok(done)
    }

    fn give(&self, ram: &mut dyn MainRam, pocket: u32, item: u16) -> Result<(), Failure> {
        for slot in 0..POCKET_SLOTS {
            let at = pocket.wrapping_add(4 * slot);
            let view = View::new(ram.bytes());
            let slot = view.u16(at).and_then(|id| Ok((id, view.u16(at + 2)?)));
            let (held, count) = slot.map_err(|_| Failure::FullBag)?;
            if held == item || (held, count) == (0, 0) {
                let count = count.saturating_add(GIVEN).min(MOST_ITEMS);
                let [a, b] = item.to_le_bytes();
                let [c, d] = count.to_le_bytes();
                write(ram, at, &[a, b, c, d])?;
                return Ok(());
            }
        }
        Err(Failure::FullBag)
    }

    pub fn cheat(&self, ram: &mut dyn MainRam, party: u32, cheat: Cheat) -> Result<(), Failure> {
        if !self.is_party(View::new(ram.bytes()), party) {
            return Err(Failure::NoPlayer);
        }
        let candies = self.game.medicine.unwrap_or(self.game.items);
        let balls = self.game.balls.unwrap_or(self.game.items);
        match cheat {
            Cheat::Repel => {
                let at = moved(party, self.game.repel);
                write(ram, at, &[REPEL_STEPS]).map_err(|_| Failure::Write)
            }
            Cheat::Money => {
                let at = moved(party, self.game.money);
                if View::new(ram.bytes()).u32(at)? > MOST_MONEY {
                    return Err(Failure::BadMoney);
                }
                Ok(write(ram, at, &MOST_MONEY.to_le_bytes())?)
            }
            Cheat::MasterBall => self.give(ram, moved(party, balls), MASTER_BALL),
            Cheat::RareCandy => self.give(ram, moved(party, candies), RARE_CANDY),
        }
    }
}
