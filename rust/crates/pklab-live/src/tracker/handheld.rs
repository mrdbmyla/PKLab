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
    boxed_before: Option<(usize, HashSet<String>)>,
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
            boxed_before: seen.handheld_boxes.map(|boxes| {
                (
                    boxes.len(),
                    boxes.iter().filter_map(soul_identity).collect(),
                )
            }),
            enemies: seen
                .entries
                .iter()
                .filter_map(|mon| fingerprint(mon))
                .collect(),
            confirmed: false,
            credited: false,
        })
    }

    pub fn receipt<'a>(&mut self, seen: &Seen<'a>) -> Option<(&'a Mon, String, bool)> {
        self.confirmed |= seen.handheld_capture?;
        if !self.confirmed || self.credited {
            return None;
        }
        let matches = |mon: &Mon, id: &str| {
            !self.before.contains(id)
                && fingerprint(mon).is_some_and(|fingerprint| self.enemies.contains(&fingerprint))
        };
        let boxed = self.party_count == 6;
        let mut new = vec![];
        if boxed {
            let (count, before) = self.boxed_before.as_ref()?;
            let boxes = seen.handheld_boxes?;
            if seen.party.len() != self.party_count || boxes.len() != count + 1 {
                return None;
            }
            for mon in boxes {
                if let Some(id) =
                    soul_identity(mon).filter(|id| !before.contains(id) && matches(mon, id))
                {
                    new.push((mon, id));
                }
            }
        } else if seen.party.len() == self.party_count + 1 {
            for (mon, id) in seen.party.iter().zip(party_identities(&seen.party)) {
                if let Some(id) = id.filter(|id| matches(mon, id)) {
                    new.push((*mon, id));
                }
            }
        }
        let [receipt] = new.try_into().ok()?;
        self.credited = true;
        let (mon, id) = receipt;
        Some((mon, id, boxed))
    }
}
