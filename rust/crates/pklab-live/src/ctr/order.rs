use super::decode::{decode, STATS};
use super::memory::{block, Memory};
use super::reader::{listed, Reader, LIST_BACK, LIST_SIZE, PARTY_MON, PLACES, SLOT};
use super::Game;
use crate::bytes::u32_at;
use crate::mon::Mon;
use crate::order::{is_moved, shuffled, Refusal, Wish};

const EVENT_BACK: u32 = 0x20;
const EVENT_SIZE: usize = 0x34;
const MARK: u32 = 0x5544;

fn check_free(game: &Game, raw: &[u8]) -> Result<(), Refusal> {
    let word = |at: usize| u32_at(raw, at).ok_or(Refusal::Unknown);
    let kind = if game.gen == 6 { 4 } else { 3 };
    let known = word(0)? == kind && word(4)? == 0x20 && word(0x30)? == MARK && word(0x28)? == 0;
    if !known || word(0x24)? == 0 {
        return Err(Refusal::Unknown);
    }
    let free = word(0x20)? == 0 && word(0x2C)? == 0;
    free.then_some(()).ok_or(Refusal::Busy)
}

impl Reader {
    pub fn reorder(&self, memory: &mut dyn Memory, wish: &Wish) -> Result<(), Refusal> {
        let game = self.game().ok_or(Refusal::NoPlayer)?;
        let event_at = game.event - EVENT_BACK;
        let event = block(memory, event_at, EVENT_SIZE).ok_or(Refusal::Unknown)?;
        check_free(game, &event)?;
        let list_at = game.party - LIST_BACK;
        let list = block(memory, list_at, LIST_SIZE).ok_or(Refusal::Unknown)?;
        let order = listed(game, &list).ok_or(Refusal::Unknown)?;
        let mut party: Vec<Mon> = vec![];
        for place in &order {
            let raw = block(memory, game.party + (SLOT * place) as u32, PARTY_MON);
            let mon = raw.and_then(|raw| decode(&raw, STATS));
            party.push(mon.ok_or(Refusal::Unknown)?);
        }
        let plan = wish.plan(&party)?;
        if !is_moved(&plan) {
            return Ok(());
        }
        let words = list.get(..4 * PLACES).ok_or(Refusal::Unknown)?;
        let words = shuffled(words, 4, &plan).ok_or(Refusal::Invalid)?;
        let count = list.get(4 * PLACES..).ok_or(Refusal::Unknown)?;
        let new = [&words, count].concat();
        let written = memory.write(event_at, &event) && memory.write(list_at, &new);
        written.then_some(()).ok_or(Refusal::Write)
    }
}
