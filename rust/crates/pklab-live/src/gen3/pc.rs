use super::blocks::FIRST_BLOCK;
use super::config::{Config, Game};
use super::order::field_open;
use super::party::{byte, read_party};
use super::Reader;
use crate::bytes::{find_masked, find_only, mask, u32_at};
use crate::console::Console;
use crate::request::{Answer, PC_BUSY, PC_CHALLENGE, PC_MISSING, PC_NO_TEAM};

const ROM: usize = 0x20_0000;
const ROM_AT: u32 = 0x0800_0000;
const CHALLENGE: u32 = 0xCA8;
const SHUTDOWN: u8 = 2;
const INTERRUPTS_SEEN: u32 = 0x1C;
const BYTECODE: u8 = 1;
const SCRIPT: u32 = 0x4C;
const UNUSED_STACK: usize = 0x40;
const LOCK_ALL: u8 = 0x69;
const CALL_NATIVE: u8 = 0x23;
const WAIT_STATE: u8 = 0x27;
const RELEASE_ALL: u8 = 0x6B;
const END: u8 = 2;

const SETUP_CODE: &str =
    "__4c __49 __4a 201c ____ ____ 201c 291c ____ ____ ____ ____ __49 0020 0870 30bc 01bc 0047";
const SHOW_CODE: &str = "00b5 0948 5021 ____ ____ 0006 000e 074a 8100 0918 c900 8918 0020 0881 4881 ____ ____ 01bc 0047";
const INPUT_CODE: &str = "00b5 __4a 5168 __48 8142";
const KANTO_INPUT_CODE: &str =
    "10b5 __4c 6168 __48 8142 __d1 ____ ____ 0006 000e 0128 __d0 __48 0078 0228";
const AVATAR_CODE: &str =
    "0249 0978 0140 081c 7047 0000 ________ 0148 0078 7047 0000 ________ 0148 0079 7047 0000";
const PLAYBACK: [u8; 2] = [2, 3];
const ON_FOOT: u8 = 1;
const RIDES: u8 = 0x1E;
const FORCED: u8 = 0x40;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Sites {
    context: u32,
    status: u32,
    lock: u32,
    commands: [u32; 2],
    show: u32,
    avatar: u32,
}

fn literal(code: &[u8], at: usize) -> Option<u32> {
    let words = usize::from(*code.get(at)?);
    u32_at(code, (at & !3) + 4 + words * 4)
}

fn branch(code: &[u8], at: usize) -> Option<usize> {
    let pair = u32_at(code, at)?;
    if pair & 0xF800_F800 != 0xF800_F000 {
        return None;
    }
    let far = (pair & 0x7FF) << 12 | (pair >> 16 & 0x7FF) << 1;
    let far = ((far << 9) as i32) >> 9;
    (at + 4).checked_add_signed(far as isize)
}

pub(super) fn sites(rom: &[u8]) -> Option<Sites> {
    let setup = find_only(rom, &mask(SETUP_CODE))?;
    let show = find_only(rom, &mask(SHOW_CODE))?;
    let lock_code = branch(rom, setup + 0x14)?;
    if branch(rom, show + 0x1E)? != lock_code {
        return None;
    }
    let feet = find_only(rom, &mask(AVATAR_CODE))?;
    let avatar = literal(rom, feet)?;
    if [feet + 16, feet + 28].map(|at| literal(rom, at)) != [Some(avatar); 2] {
        return None;
    }
    let found = Sites {
        avatar,
        context: literal(rom, setup)?,
        status: literal(rom, setup + 0x18)?,
        lock: literal(rom, lock_code)?,
        commands: [literal(rom, setup + 2)?, literal(rom, setup + 4)?],
        show: ROM_AT + show as u32 + 1,
    };
    let inner = 0x0300_0000..0x0300_7F00;
    let [first, last] = found.commands;
    let sound = (0x0200_0000..0x0204_0000).contains(&avatar)
        && inner.contains(&found.context)
        && found.context.is_multiple_of(4)
        && inner.contains(&found.status)
        && inner.contains(&found.lock)
        && first.is_multiple_of(4)
        && (ROM_AT..ROM_AT + 0x0200_0000).contains(&first)
        && last
            .checked_sub(first)
            .is_some_and(|size| (0x6C * 4..0x400).contains(&size));
    sound.then_some(found)
}

fn plain_field(console: &mut dyn Console, main: u32) -> bool {
    let (input, shown) = (console.load32(main), console.load32(main + 4));
    if !(ROM_AT..ROM_AT + 0x0200_0000).contains(&input) || input % 4 != 1 {
        return false;
    }
    let mut code = [0; 64];
    console.read_rom((input - ROM_AT - 1) as usize, &mut code);
    let starts = |wanted: &str| find_masked(&code, &mask(wanted)) == Some(0);
    let retelling = if starts(KANTO_INPUT_CODE) {
        let story = literal(&code, 0x18);
        story.is_none_or(|at| PLAYBACK.contains(&byte(console, at)))
    } else {
        !starts(INPUT_CODE)
    };
    !retelling && literal(&code, 2) == Some(main) && literal(&code, 6) == Some(shown)
}

fn on_foot(avatar: u8) -> bool {
    avatar & (ON_FOOT | RIDES | FORCED) == ON_FOOT
}

fn special_map(game: Game, group: u8, map: u8) -> bool {
    match game {
        Game::FireRed | Game::LeafGreen => {
            matches!((group, map), (0, _) | (1, 63..=71) | (2, 1..=11))
        }
        _ => matches!(group, 25 | 26),
    }
}

const HOENN_MAPS: [u8; 34] = [
    54, 5, 5, 6, 7, 7, 8, 7, 7, 13, 8, 17, 10, 24, 13, 13, 14, 2, 2, 2, 3, 1, 1, 1, 86, 44, 12, 2,
    1, 13, 1, 1, 3, 1,
];
const EMERALD_MAPS: [u8; 34] = [
    57, 5, 5, 6, 7, 8, 9, 7, 7, 14, 8, 17, 10, 23, 13, 15, 15, 2, 2, 2, 3, 1, 1, 1, 108, 61, 89, 2,
    1, 13, 1, 1, 3, 1,
];
const KANTO_MAPS: [u8; 43] = [
    5, 123, 60, 66, 4, 6, 8, 10, 6, 8, 20, 10, 8, 2, 10, 4, 2, 2, 2, 1, 1, 2, 2, 3, 2, 3, 2, 1, 1,
    1, 1, 7, 5, 5, 8, 8, 5, 5, 1, 1, 1, 2, 1,
];

fn known_map(game: Game, group: u8, map: u8) -> bool {
    let groups: &[u8] = match game {
        Game::FireRed | Game::LeafGreen => &KANTO_MAPS,
        Game::Emerald => &EMERALD_MAPS,
        Game::Ruby | Game::Sapphire => &HOENN_MAPS,
    };
    groups
        .get(usize::from(group))
        .is_some_and(|maps| map < *maps)
}

fn script(show: u32) -> [u8; 16] {
    let [a, b, c, d] = show.to_le_bytes();
    [
        LOCK_ALL,
        CALL_NATIVE,
        a,
        b,
        c,
        d,
        WAIT_STATE,
        RELEASE_ALL,
        END,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
    ]
}

impl Reader {
    fn pc_sites(&mut self, console: &mut dyn Console) -> Option<Sites> {
        *self.pc.get_or_insert_with(|| {
            let mut rom = vec![0; ROM];
            console.read_rom(0, &mut rom);
            sites(&rom)
        })
    }

    fn pc_free(
        &mut self,
        console: &mut dyn Console,
        config: &Config,
        now: f64,
    ) -> Result<Sites, &'static str> {
        let sites = self.pc_sites(console).ok_or(PC_MISSING)?;
        let main = self.main.found().ok_or(PC_BUSY)?;
        let busy = self.in_battle(console, config) != Some(false)
            || byte(console, sites.lock) != 0
            || byte(console, sites.status) != SHUTDOWN
            || !on_foot(byte(console, sites.avatar))
            || !field_open(console, main)
            || !plain_field(console, main);
        if busy {
            return Err(PC_BUSY);
        }
        let first = self.first_block(console, config);
        if !FIRST_BLOCK.contains(&first) {
            return Err(PC_BUSY);
        }
        let (safari, bit) = config.safari;
        let (group, map) = (byte(console, first + 4), byte(console, first + 5));
        if byte(console, first + safari) & bit != 0 || special_map(config.game, group, map) {
            return Err(PC_CHALLENGE);
        }
        if !known_map(config.game, group, map) {
            return Err(PC_MISSING);
        }
        if config.game == Game::Emerald {
            let (_, second) = self
                .resolve_bag(console, config, first, now)
                .ok_or(PC_BUSY)?;
            if byte(console, second.wrapping_add(CHALLENGE)) != 0 {
                return Err(PC_CHALLENGE);
            }
        }
        let at = if config.game == Game::Emerald {
            Some(super::blocks::EMERALD_PARTY)
        } else {
            self.live_party(console, config, first, now)
        };
        let at = at.ok_or(PC_NO_TEAM)?;
        let count = usize::from(byte(
            console,
            at.wrapping_add_signed(config.count_from_party),
        ));
        if count == 0 || read_party(console, at).len() != count {
            return Err(PC_NO_TEAM);
        }
        Ok(sites)
    }

    pub(super) fn pc_ready(
        &mut self,
        console: &mut dyn Console,
        config: &Config,
        now: f64,
    ) -> Option<bool> {
        self.pc_sites(console)?;
        Some(self.pc_free(console, config, now).is_ok())
    }

    pub(super) fn open_pc(
        &mut self,
        console: &mut dyn Console,
        config: &Config,
        now: f64,
    ) -> Answer {
        let sites = self.pc_free(console, config, now)?;
        let main = self.main.found().ok_or(PC_BUSY)?;
        if console.load16(main + INTERRUPTS_SEEN) & 1 != 0 {
            return Err(PC_BUSY.into());
        }
        let [first, last] = sites.commands.map(u32::to_le_bytes);
        let script_at = (sites.context + SCRIPT).to_le_bytes();
        let script = script(sites.show);
        let context: [&[u8]; 8] = [
            &[0, BYTECODE, 0, 0],
            &[0; 4],
            &script_at,
            &[0; UNUSED_STACK],
            &script,
            &first,
            &last,
            &[0; 16],
        ];
        let context = context.concat();
        console.write(sites.context, &context);
        console.write(sites.lock, &[1]);
        console.write(sites.status, &[0]);
        Ok(String::new())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_map_added_by_a_hack_is_refused() {
        for (game, groups, maps) in [
            (Game::Ruby, 34, 394),
            (Game::Sapphire, 34, 394),
            (Game::Emerald, 34, 518),
            (Game::FireRed, 43, 425),
            (Game::LeafGreen, 43, 425),
        ] {
            let all = (0..=u8::MAX).flat_map(|group| (0..=u8::MAX).map(move |map| (group, map)));
            let known: Vec<_> = all
                .filter(|(group, map)| known_map(game, *group, *map))
                .collect();
            assert_eq!(known.len(), maps, "{game:?}");
            assert_eq!(known.last().unwrap().0 + 1, groups, "{game:?}");
        }
        assert!(known_map(Game::Emerald, 0, 56) && !known_map(Game::Emerald, 0, 57));
        assert!(known_map(Game::Ruby, 0, 53) && !known_map(Game::Ruby, 0, 54));
        assert!(known_map(Game::FireRed, 3, 65) && !known_map(Game::FireRed, 3, 66));
    }
}
