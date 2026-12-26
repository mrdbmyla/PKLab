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

fn known_boxes(seen: &Seen) -> Option<(usize, HashSet<String>)> {
    let boxes = seen.handheld_boxes?;
    let known = boxes.iter().filter_map(soul_identity).collect();
    Some((boxes.len(), known))
}

#[derive(Clone)]
pub(super) struct HandheldBattle {
    before: HashSet<String>,
    party_count: usize,
    boxed_before: Option<(usize, HashSet<String>)>,
    enemies: Vec<Fingerprint>,
    body: Option<(Option<u8>, Option<u16>)>,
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
            boxed_before: known_boxes(seen),
            enemies: seen
                .entries
                .iter()
                .filter_map(|mon| fingerprint(mon))
                .collect(),
            body: seen.entries.first().map(|foe| (foe.level, foe.hp_max)),
            confirmed: false,
            credited: false,
        })
    }

    pub fn is_transformed(&self, seen: &Seen, foe: &Mon) -> bool {
        let copied = |mon: &&Mon| mon.species == foe.species && mon.genes == foe.genes;
        foe.pid.is_none()
            && self.body == Some((foe.level, foe.hp_max))
            && !fingerprint(foe).is_some_and(|print| self.enemies.contains(&print))
            && seen.party.iter().any(copied)
    }

    pub fn receipt<'a>(&mut self, seen: &Seen<'a>) -> Option<(&'a Mon, String, bool)> {
        let is_caught = seen.handheld_capture?;
        if self.boxed_before.is_none() && !self.confirmed && !is_caught {
            self.boxed_before = known_boxes(seen);
        }
        self.confirmed |= is_caught;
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
