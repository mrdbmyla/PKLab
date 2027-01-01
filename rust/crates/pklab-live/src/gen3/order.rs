use super::blocks::{EMERALD_PARTY, FRENCH_SHIFT};
use super::config::{self, Config, Game};
use super::party::{byte, read_party, MON_SIZE};
use super::{finalize, game_code, Reader, Shown};
use crate::bytes::{find_masked, u32_at};
use crate::console::Console;
use crate::mon::Mon;
use crate::order::{is_moved, shuffled, Refusal, Wish};
use std::collections::BTreeSet;

const ROM: usize = 0x20_0000;
const CHALLENGE: u32 = 0xCA8;
const LOCK_CODE: &[u8] = &[1, 0x49, 1, 0x20, 8, 0x70, 0x70, 0x47];
const UNLOCK_CODE: &[u8] = &[1, 0x49, 0, 0x20, 8, 0x70, 0x70, 0x47];
const IS_LOCKED_CODE: &[u8] = &[1, 0x48, 0, 0x78, 0x70, 0x47, 0, 0];
const FIELD_CALLBACK: &[u8] = &[
    0x10, 0xB5, 0x09, 0x48, 0xC0, 0x79, 0xC0, 0x09, 0x04, 0x1C, 0x00, 0x2C, 0x02, 0xD0, 0x00, 0x20,
];

fn lock_flag(rom: &[u8]) -> Option<u32> {
    let mut pattern: Vec<Option<u8>> = vec![];
    let mut flags = vec![];
    for code in [LOCK_CODE, UNLOCK_CODE, IS_LOCKED_CODE] {
        pattern.extend(code.iter().copied().map(Some));
        flags.push(pattern.len());
        pattern.extend([None; 4]);
    }
    let start = find_masked(rom, &pattern)?;
    let mut flags = flags.into_iter().map(|by| u32_at(rom, start + by));
    let flag = flags.next()??;
    let same = flags.all(|other| other == Some(flag));
    (same && (0x0300_0000..0x0300_8000).contains(&flag)).then_some(flag)
}

pub(super) fn field_open(console: &mut dyn Console, main: u32) -> bool {
    let callback = console.load32(main + 4);
    if !(0x0800_0000..0x0A00_0000).contains(&callback) || callback & 1 == 0 {
        return false;
    }
    let mut asm = [0; 44];
    console.read_rom((callback - 0x0800_0001) as usize, &mut asm);
    let palette = u32_at(&asm, 40);
    asm.starts_with(FIELD_CALLBACK)
        && palette.is_some_and(|palette| {
            (0x0200_0000..=0x0203_FFF8).contains(&palette) && byte(console, palette + 7) & 0x80 == 0
        })
}

impl Reader {
    fn lock_flag(&mut self, console: &mut dyn Console) -> Option<u32> {
        *self.lock.get_or_insert_with(|| {
            let mut rom = vec![0; ROM];
            console.read_rom(0, &mut rom);
            lock_flag(&rom)
        })
    }

    fn check_free(
        &mut self,
        console: &mut dyn Console,
        config: &Config,
        first: u32,
        now: f64,
    ) -> Result<(), Refusal> {
        match self.in_battle(console, config) {
            Some(false) => {}
            Some(true) => return Err(Refusal::InBattle),
            None => return Err(Refusal::Unknown),
        }
        let main = self.main.found().ok_or(Refusal::Unknown)?;
        let lock = self.lock_flag(console).ok_or(Refusal::Unknown)?;
        if console.load32(main) == 0 || byte(console, lock) != 0 {
            return Err(Refusal::Busy);
        }
        if config.game == Game::Emerald {
            let bag = self.resolve_bag(console, config, first, now);
            let (_, second) = bag.ok_or(Refusal::Unknown)?;
            if byte(console, second.wrapping_add(CHALLENGE)) != 0 {
                return Err(Refusal::Challenge);
            }
        }
        Ok(())
    }

    pub(super) fn reorder(
        &mut self,
        console: &mut dyn Console,
        config: &Config,
        wish: &Wish,
        now: f64,
    ) -> Result<(), Refusal> {
        let first = self.first_block(console, config);
        self.check_free(console, config, first, now)?;
        let at = if config.game == Game::Emerald {
            Some(EMERALD_PARTY)
        } else {
            self.live_party(console, config, first, now)
        };
        let at = at.ok_or(Refusal::NoPlayer)?;
        let party = read_party(console, at).into_iter().map(|mon| {
            let shown = Shown {
                mon,
                stages: None,
                announced: false,
            };
            finalize(&shown, 0)
        });
        let party: Vec<Mon> = party.collect();
        let count = byte(console, at.wrapping_add_signed(config.count_from_party));
        if usize::from(count) != party.len() {
            return Err(Refusal::Unknown);
        }
        let plan = wish.plan(&party)?;
        if !is_moved(&plan) {
            return Ok(());
        }
        let mut old = vec![0; MON_SIZE as usize * plan.len()];
        console.read(at, &mut old);
        let new = shuffled(&old, MON_SIZE as usize, &plan).ok_or(Refusal::Invalid)?;
        console.write(at, &new);
        let mut found = vec![0; new.len()];
        console.read(at, &mut found);
        if found == new {
            return Ok(());
        }
        console.write(at, &old);
        Err(Refusal::Write)
    }

    pub fn faint_party(
        &mut self,
        console: &mut dyn Console,
        identities: &BTreeSet<String>,
        now: f64,
    ) -> Result<BTreeSet<String>, Refusal> {
        let config = config::find(&game_code(console)).ok_or(Refusal::Unknown)?;
        let first = self.first_block(console, config);
        self.check_free(console, config, first, now)?;
        if !self
            .main
            .found()
            .is_some_and(|main| field_open(console, main))
        {
            return Err(Refusal::Busy);
        }
        let fixed = config.fixed_party();
        let candidates = [
            Some(fixed.unwrap_or(EMERALD_PARTY)),
            fixed.map(|at| at + FRENCH_SHIFT),
        ];
        let mut valid = candidates.into_iter().flatten().filter_map(|at| {
            let count = usize::from(byte(
                console,
                at.wrapping_add_signed(config.count_from_party),
            ));
            let party = read_party(console, at);
            let sound = party.iter().enumerate().all(|(slot, mon)| {
                mon.hp <= mon.hp_max && byte(console, at + slot as u32 * MON_SIZE + 0x13) & 1 == 0
            });
            (count != 0 && party.len() == count && sound).then_some((at, party))
        });
        let (at, party) = valid.next().ok_or(Refusal::NoPlayer)?;
        if valid.next().is_some() {
            return Err(Refusal::Unknown);
        }
        let mons: Vec<_> = party
            .into_iter()
            .map(|mon| {
                finalize(
                    &Shown {
                        mon,
                        stages: None,
                        announced: false,
                    },
                    0,
                )
            })
            .collect();
        crate::faint::party::<8>(console, &mons, identities, at + 0x50, MON_SIZE, 4)
    }
}
