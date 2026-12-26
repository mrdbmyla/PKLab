use super::blocks::EMERALD_PARTY;
use super::config::{Config, Game};
use super::party::{byte, read_party, MON_SIZE};
use super::{finalize, Reader, Shown};
use crate::bytes::{find_masked, u32_at};
use crate::console::Console;
use crate::mon::Mon;
use crate::order::{is_moved, shuffled, Refusal, Wish};

const ROM: usize = 0x20_0000;
const CHALLENGE: u32 = 0xCA8;
const LOCK_CODE: &[u8] = &[1, 0x49, 1, 0x20, 8, 0x70, 0x70, 0x47];
const UNLOCK_CODE: &[u8] = &[1, 0x49, 0, 0x20, 8, 0x70, 0x70, 0x47];
const IS_LOCKED_CODE: &[u8] = &[1, 0x48, 0, 0x78, 0x70, 0x47, 0, 0];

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
}
