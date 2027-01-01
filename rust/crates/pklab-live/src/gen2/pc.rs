use super::read::{in_battle, party_ok, Ram};
use super::{Layout, Reader};
use crate::bytes::{array, find_only, mask, u16_at};
use crate::console::Console;
use crate::request::{Answer, PC_BUSY, PC_CHALLENGE, PC_MISSING, PC_NO_TEAM};

const ROM: usize = 0x20_0000;
const BANK: usize = 0x4000;
const MOST_SPECIALS: usize = 0x100;
const CONTEST: u8 = 1 << 2;
const HANDLE_MAP: u8 = 2;
const EVENTS_ON: u8 = 0;
const PATIENCE: u32 = 30;

const QUEUE_CODE: &str = "21____ 7e a7 c0 3601 23 70 23 73 23 72 37 c9";
const TAKE_CODE: &str = "fa____ a7 c8 21____ 2a 66 6f fa____ cd____ 37";
const LOOP_CODE: &str = "af ea____ fa____ 21____ __ fa____ fe03 20";
const EVENTS_CODE: &str = "af fa____ a7 c0 cd____ cd____ 38__ cd____ 38__ cd____ 38";
const MODE_CODE: &str = "f5 3e01 ea____ f1 c9";
const TIME_CODE: &str = "fa____ a7 20__ 21____ cb56 28__ 3e__ 21____ cf";
const CENTER_CODE: &str =
    "cd____ d8 cd____ 21____ cd____ 21____ cd____ 21____ cd____ af e0__ cd____ ea____ cd____ 38";
const FEET_CODE: &str = "fa____ fe04 28__ fe08 28__ fa____ cb57 20";
const SPECIAL_CODE: &str = "21____ 19 19 19 46 23 2a 66 6f 78";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Sites {
    queue: u32,
    map_status: u32,
    script_running: u32,
    script_mode: u32,
    flags: u32,
    ride: u32,
    script: [u8; 3],
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Queued {
    sites: Sites,
    since: u32,
}

fn place(at: usize) -> [u8; 3] {
    let [low, high] = ((at % BANK + BANK) as u16).to_le_bytes();
    [(at / BANK) as u8, low, high]
}

fn work_ram(rom: &[u8], at: usize) -> Option<u32> {
    let found = u32::from(u16_at(rom, at)?);
    (0xC000..0xDFFC).contains(&found).then_some(found)
}

fn center_script(rom: &[u8]) -> Option<[u8; 3]> {
    let center = place(find_only(rom, &mask(CENTER_CODE))?);
    let code = find_only(rom, &mask(SPECIAL_CODE))?;
    let table = usize::from(u16_at(rom, code + 1)?).checked_sub(BANK)?;
    let table = code / BANK * BANK + table;
    let mut entries = (0..MOST_SPECIALS).filter(|i| array(rom, table + i * 3) == Some(center));
    let special = entries.next().filter(|_| entries.next().is_none())?;
    let wanted = [0x47, 0x0F, special as u8, 0, 0x49].map(Some);
    let ends = [0x90, 0x91].map(|end| [&wanted[..], &[Some(end)]].concat());
    let mut found = ends.iter().filter_map(|script| find_only(rom, script));
    let script = found.next().filter(|_| found.next().is_none())?;
    Some(place(script))
}

pub(super) fn sites(rom: &[u8], layout: &Layout) -> Option<Sites> {
    let only = |code: &str| find_only(rom, &mask(code));
    let (queue, take) = (only(QUEUE_CODE)?, only(TAKE_CODE)?);
    let (turn, time) = (only(LOOP_CODE)?, only(TIME_CODE)?);
    let feet = only(FEET_CODE)?;
    let found = Sites {
        queue: work_ram(rom, queue + 1)?,
        map_status: work_ram(rom, turn + 2)?,
        script_running: work_ram(rom, only(EVENTS_CODE)? + 2)?,
        script_mode: work_ram(rom, only(MODE_CODE)? + 4)?,
        flags: work_ram(rom, time + 7)?,
        ride: work_ram(rom, feet + 1)?,
        script: center_script(rom)?,
    };
    let same = work_ram(rom, take + 1) == Some(found.queue)
        && work_ram(rom, take + 6) == Some(found.queue + 2)
        && work_ram(rom, take + 12) == Some(found.queue + 1)
        && work_ram(rom, turn + 5) == Some(found.map_status)
        && work_ram(rom, turn + 12) == Some(found.map_status)
        && work_ram(rom, feet + 12) == Some(found.flags)
        && work_ram(rom, time + 1) == Some(layout.link);
    same.then_some(found)
}

fn check(ram: &mut Ram, layout: &Layout, sites: &Sites) -> Result<(), &'static str> {
    let idle = [
        layout.link,
        sites.script_running,
        sites.script_mode,
        sites.queue,
        sites.ride,
    ];
    if in_battle(ram, layout)
        || ram.u8(sites.map_status) != HANDLE_MAP
        || idle.into_iter().any(|at| ram.u8(at) != 0)
    {
        return Err(PC_BUSY);
    }
    if ram.u8(sites.flags) & CONTEST != 0 {
        return Err(PC_CHALLENGE);
    }
    if !party_ok(ram, layout.party) {
        return Err(PC_NO_TEAM);
    }
    Ok(())
}

impl Reader {
    fn pc_sites(&mut self, console: &mut dyn Console, layout: &Layout) -> Option<Sites> {
        *self.pc.get_or_insert_with(|| {
            let mut rom = vec![0; ROM];
            console.read_rom(0, &mut rom);
            sites(&rom, layout)
        })
    }

    pub(super) fn pc_ready(&mut self, console: &mut dyn Console, layout: &Layout) -> Option<bool> {
        let sites = self.pc_sites(console, layout)?;
        Some(check(&mut Ram(console), layout, &sites).is_ok())
    }

    pub(super) fn open_pc(&mut self, console: &mut dyn Console, layout: &Layout) -> Answer {
        let sites = self.pc_sites(console, layout).ok_or(PC_MISSING)?;
        let ram = &mut Ram(console);
        check(ram, layout, &sites)?;
        if ram.u8(sites.map_status + 1) != EVENTS_ON {
            return Err(PC_BUSY.into());
        }
        for (at, value) in (sites.queue + 1..).zip(sites.script) {
            ram.write(at, value);
        }
        ram.write(sites.queue, 1);
        self.queued = Some(Queued {
            sites,
            since: self.frames,
        });
        Ok(String::new())
    }

    pub(super) fn watch_pc(&mut self, console: &mut dyn Console, layout: &Layout) {
        let Some(Queued { sites, since }) = self.queued else {
            return;
        };
        let ram = &mut Ram(console);
        let [flag, script @ ..] = ram.bytes::<4>(sites.queue);
        if flag == 0 || script != sites.script {
            self.queued = None;
            return;
        }
        let late = self.frames.wrapping_sub(since) > PATIENCE;
        if late || in_battle(ram, layout) || ram.u8(sites.map_status) != HANDLE_MAP {
            ram.write(sites.queue, 0);
            self.queued = None;
        }
    }
}
