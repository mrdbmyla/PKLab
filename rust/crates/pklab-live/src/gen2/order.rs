use super::read::{in_battle, party_ok, read_party, Ram};
use super::{finalize, Game, Layout, Reader, MON_SIZE};
use crate::console::Console;
use crate::mon::Mon;
use crate::order::{is_moved, shuffled, Refusal, Wish, PLACES};
use std::collections::BTreeSet;

const IN_WORLD: u8 = 2;
const SCRIPT_BACK: u32 = 6;
const NAME: usize = 11;
const MAIL: usize = 0x2F;
const MAIL_AT: usize = 0x600;

fn check(ram: &mut Ram, layout: &Layout) -> Result<(), Refusal> {
    if in_battle(ram, layout) {
        return Err(Refusal::InBattle);
    }
    if !party_ok(ram, layout.party) {
        return Err(Refusal::NoPlayer);
    }
    let status = [layout.field, layout.field + SCRIPT_BACK, layout.link].map(|at| ram.u8(at));
    let [status, script, link] = status;
    let free = status == IN_WORLD && script == 0 && link == 0 && ram.u8(layout.battle_mode) == 0;
    free.then_some(()).ok_or(Refusal::Busy)
}

fn put(ram: &mut Ram, at: u32, data: &[u8]) -> bool {
    ram.0.write_work_ram(at, data);
    let mut found = vec![0; data.len()];
    ram.0.read_work_ram(at, &mut found);
    found == data
}

fn put_mail(ram: &mut Ram, data: &[u8]) -> bool {
    let mut found = vec![0; data.len()];
    ram.0.write_save(MAIL_AT, data) && ram.0.read_save(MAIL_AT, &mut found) && found == data
}

pub(super) fn reorder(ram: &mut Ram, layout: &Layout, wish: &Wish) -> Result<(), Refusal> {
    check(ram, layout)?;
    let party: Vec<Mon> = read_party(ram, layout).iter().map(finalize).collect();
    let plan = wish.plan(&party)?;
    if !is_moved(&plan) {
        return Ok(());
    }
    let mons = layout.party + 8;
    let trainers = mons + PLACES as u32 * MON_SIZE;
    let names = trainers + (PLACES * NAME) as u32;
    let mut edits = vec![];
    for (at, size) in [
        (layout.party + 1, 1),
        (mons, MON_SIZE as usize),
        (trainers, NAME),
        (names, NAME),
    ] {
        let mut old = vec![0; size * PLACES];
        ram.0.read_work_ram(at, &mut old);
        let new = shuffled(&old, size, &plan).ok_or(Refusal::Invalid)?;
        edits.push((at, old, new));
    }
    let mut mail = vec![0; MAIL * PLACES];
    if !ram.0.read_save(MAIL_AT, &mut mail) {
        return Err(Refusal::Unknown);
    }
    let moved = shuffled(&mail, MAIL, &plan).ok_or(Refusal::Invalid)?;
    let written = edits.iter().all(|(at, _, new)| put(ram, *at, new)) && put_mail(ram, &moved);
    if written {
        return Ok(());
    }
    for (at, old, _) in &edits {
        ram.0.write_work_ram(*at, old);
    }
    ram.0.write_save(MAIL_AT, &mail);
    Err(Refusal::Write)
}

impl Reader {
    pub fn faint_party(
        &mut self,
        console: &mut dyn Console,
        identities: &BTreeSet<String>,
    ) -> Result<BTreeSet<String>, Refusal> {
        let game = Game::detect(console).ok_or(Refusal::Unknown)?;
        let layout = game.layout();
        let ram = &mut Ram(console);
        check(ram, layout)?;
        if ram.u8(layout.field + 1) != 0 || ram.u8(layout.field + SCRIPT_BACK - 1) != 0 {
            return Err(Refusal::Busy);
        }
        let party = read_party(ram, layout);
        if party.is_empty() {
            return Err(Refusal::NoPlayer);
        }
        let mons: Vec<_> = party.iter().map(finalize).collect();
        crate::faint::party::<4>(
            ram.0,
            &mons,
            identities,
            layout.party + 8 + 0x20,
            MON_SIZE,
            1,
        )
    }
}
