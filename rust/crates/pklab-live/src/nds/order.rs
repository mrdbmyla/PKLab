use super::ram::{is_pointer, offset, MainRam, Read, Unreadable, View};
use super::reader::{moved, Reader};
use crate::order::{is_moved, shuffled, Refusal, Wish};

const TASK4: u32 = 0x10;
const FIELD: u32 = 0x20;

impl From<Unreadable> for Refusal {
    fn from(_: Unreadable) -> Self {
        Refusal::Unknown
    }
}

type Watched = Vec<(u32, u32)>;

impl Reader {
    fn field4(&self, view: View, party: u32) -> Option<Watched> {
        let (place, running) = match self.game.key {
            "POKEMON D" | "POKEMON P" => (0x1C, 0x64),
            "POKEMON PL" => (0x1C, 0x68),
            _ => (0x20, 0x6C),
        };
        let (zone, _, _) = self.game.place;
        let mut found = view.addresses_of(moved(party, zone)).filter_map(|at| {
            let field = at.wrapping_sub(place);
            let manager = view.u32(field).ok().filter(|at| is_pointer(*at))?;
            let [parent, child] = view.words(manager).ok()?;
            let task = view.u32(field.wrapping_add(TASK4)).ok()?;
            let words = [parent, child, task];
            let sound = words.iter().all(|word| *word == 0 || is_pointer(*word));
            let shown = view.u32(field.wrapping_add(running)).ok()?;
            let watched = vec![
                (manager.wrapping_add(4), 0),
                (field.wrapping_add(TASK4), 0),
                (field.wrapping_add(running), 1),
            ];
            (sound && parent != 0 && shown <= 1).then_some(watched)
        });
        found.next().filter(|_| found.next().is_none())
    }

    fn field5(view: View) -> Option<Watched> {
        let mut found = view.aligned().filter_map(|(at, field)| {
            let system = at.checked_sub(FIELD).filter(|at| is_pointer(*at))?;
            if !is_pointer(field) || field == system {
                return None;
            }
            let [_, back, data] = view.words(field).ok()?;
            let [owner, event, same] = view.words(system.wrapping_add(0x14)).ok()?;
            let linked = back == system && owner == field && same == data && is_pointer(data);
            let sound = event == 0 || is_pointer(event);
            (linked && sound).then(|| vec![(system.wrapping_add(0x18), 0)])
        });
        found.next().filter(|_| found.next().is_none())
    }

    pub fn may_be_naming(&self, ram: &[u8], party: u32) -> bool {
        let is_first = self.game.gen == 5 && !self.game.is_sequel();
        is_first && self.free_player(View::new(ram), party).is_err()
    }

    pub(super) fn free_player(&self, view: View, party: u32) -> Result<Watched, Refusal> {
        let watched = if self.game.gen == 4 {
            self.field4(view, party)
        } else {
            Self::field5(view)
        };
        let watched = watched.ok_or(Refusal::Unknown)?;
        let same = |(at, wanted): &(u32, u32)| view.u32(*at) == Ok(*wanted);
        if watched.iter().all(same) {
            Ok(watched)
        } else {
            Err(Refusal::Busy)
        }
    }

    pub fn reorder(&self, ram: &mut dyn MainRam, party: u32, wish: &Wish) -> Result<(), Refusal> {
        let edits = self.moves(View::new(ram.bytes()), party, wish)?;
        for (at, data) in edits {
            ram.write(offset(at)?, &data);
        }
        Ok(())
    }

    fn moves(&self, view: View, party: u32, wish: &Wish) -> Result<Vec<(u32, Vec<u8>)>, Refusal> {
        if !self.is_party(view, party) {
            return Err(Refusal::NoPlayer);
        }
        let watched = self.free_player(view, party)?;
        let mons = self.read_party(view, party)?.ok_or(Refusal::Unknown)?;
        let plan = wish.plan(&mons)?;
        if !is_moved(&plan) {
            return Ok(vec![]);
        }
        let slot = self.game.slot as usize;
        let count = party.wrapping_sub(4);
        let kept: Read<Vec<(u32, Vec<u8>)>> = watched
            .iter()
            .map(|(at, _)| *at)
            .chain([count])
            .map(|at| Ok((at, view.bytes(at, 4)?.to_vec())))
            .collect();
        let mut edits = kept?;
        let old = view.bytes(party, slot * plan.len())?;
        let new = shuffled(old, slot, &plan).ok_or(Refusal::Invalid)?;
        edits.push((party, new));
        Ok(edits)
    }
}
