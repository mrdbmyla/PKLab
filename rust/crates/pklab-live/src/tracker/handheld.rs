use super::soul::party_identities;
use super::{BattleKind, Seen};
use crate::mon::{soul_identity, Genes, Mon};
use std::collections::HashSet;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Fingerprint {
    Dvs(u16, [u8; 4]),
    Pid(u16, u32),
}

fn fingerprint(mon: &Mon) -> Option<Fingerprint> {
    if mon.egg {
        return None;
    }
    if let Some(pid) = mon.pid {
        return Some(Fingerprint::Pid(mon.species, pid));
    }
    let Some(Genes::Dvs(dvs)) = mon.genes else {
        return None;
    };
    Some(Fingerprint::Dvs(
        mon.species,
        [dvs.atk, dvs.def, dvs.spe, dvs.spa],
    ))
}

#[derive(Clone)]
pub(super) struct HandheldBattle {
    before: HashSet<String>,
    party_count: usize,
    enemies: Vec<Fingerprint>,
    confirmed: bool,
    credited: bool,
}

impl HandheldBattle {
    pub fn start(seen: &Seen) -> Option<Self> {
        seen.handheld_capture?;
        (seen.battle == Some(BattleKind::Wild)).then(|| Self {
            before: seen
                .party
                .iter()
                .filter_map(|mon| soul_identity(mon))
                .collect(),
            party_count: seen.party.len(),
            enemies: seen
                .entries
                .iter()
                .filter_map(|mon| fingerprint(mon))
                .collect(),
            confirmed: false,
            credited: false,
        })
    }

    pub fn receipt<'a>(&mut self, seen: &Seen<'a>) -> Option<(&'a Mon, String)> {
        self.confirmed |= seen.handheld_capture?;
        if !self.confirmed || self.credited || seen.party.len() != self.party_count + 1 {
            return None;
        }
        let mut new = seen
            .party
            .iter()
            .zip(party_identities(&seen.party))
            .filter_map(|(mon, id)| {
                let id = id?;
                let caught =
                    !self.before.contains(&id) && self.enemies.contains(&fingerprint(mon)?);
                caught.then_some((*mon, id))
            });
        let mon = new.next()?;
        if new.next().is_some() {
            return None;
        }
        self.credited = true;
        Some(mon)
    }
}
