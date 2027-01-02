use super::memory::{block, exactly, store, word, Memory, Span};
use super::order::{check_free, EVENT_BACK, EVENT_SIZE};
use super::reader::{listed, LIST_BACK, LIST_SIZE};
use super::Game;
use crate::request::{PC_BUSY, PC_MISSING};
use pklab_emu::Emulator;

const LOST: &str = "La partie n'a pas pu être remise comme avant : relance le jeu.";
const FAILED: &str = "Le jeu n'a pas ouvert le PC ; la partie a été remise comme avant.";
const QUEUED: u32 = 8;
const STILL: usize = 4;
const WAIT: usize = 8;
const FINISH: usize = 2;

enum Player {
    Gen6 { owner: u32, point: u32 },
    Gen7 { point: u32 },
}

struct Lender {
    site: u32,
    busy: u32,
    free: u32,
}

struct Build {
    keys: [&'static str; 2],
    root: u32,
    manager: u32,
    hook: u32,
    room: u32,
    image: &'static [u8],
    lender: Option<Lender>,
    event: u32,
    player: Player,
    closed: &'static [u16],
    signs: &'static [(u32, [u32; 4])],
}

const BUILDS: [Build; 5] = [
    Build {
        keys: ["POKEMON US", "POKEMON US"],
        root: 0x006A_3984,
        manager: 0x20,
        hook: 0x0040_2D28,
        room: 0x005B_9F00,
        image: include_bytes!("pc/us.bin"),
        lender: None,
        event: 0x0064_9C88,
        player: Player::Gen7 { point: 0x434 },
        closed: &[318, 319, 320],
        signs: &[
            (
                0x0040_2D28,
                [0xE92D_4070, 0xE1A0_4000, 0xE590_0000, 0xE350_0000],
            ),
            (
                0x0037_E4EC,
                [0xE92D_40F8, 0xE1A0_4001, 0xE1A0_7002, 0xE590_6020],
            ),
            (
                0x002D_E6C8,
                [0xE92D_41F0, 0xE590_5020, 0xE1A0_0005, 0xEB04_91D5],
            ),
            (
                0x0064_9C98,
                [0x0039_1454, 0x0039_1410, 0x0040_7024, 0x0000_0000],
            ),
            (
                0x0064_5F3C,
                [0x002D_E9B8, 0x002D_E86C, 0x0043_4680, 0x0043_4688],
            ),
            (
                0x0039_1454,
                [0xE92D_41F0, 0xE1A0_4000, 0xE24D_D018, 0xE590_004C],
            ),
            (
                0x002D_E9B8,
                [0xE92D_5FF0, 0xE1A0_4000, 0xE1A0_5001, 0xE3A0_0005],
            ),
            (
                0x0010_48B4,
                [0xE59F_0004, 0xE590_0000, 0xE12F_FF1E, 0x006A_3984],
            ),
        ],
    },
    Build {
        keys: ["POKEMON UM", "POKEMON UM"],
        root: 0x006A_3984,
        manager: 0x20,
        hook: 0x0040_2D2C,
        room: 0x005B_9F00,
        image: include_bytes!("pc/um.bin"),
        lender: None,
        event: 0x0064_9C88,
        player: Player::Gen7 { point: 0x434 },
        closed: &[318, 319, 320],
        signs: &[
            (
                0x0040_2D2C,
                [0xE92D_4070, 0xE1A0_4000, 0xE590_0000, 0xE350_0000],
            ),
            (
                0x0037_E4EC,
                [0xE92D_40F8, 0xE1A0_4001, 0xE1A0_7002, 0xE590_6020],
            ),
            (
                0x002D_E6C8,
                [0xE92D_41F0, 0xE590_5020, 0xE1A0_0005, 0xEB04_91D6],
            ),
            (
                0x0064_9C98,
                [0x0039_1454, 0x0039_1410, 0x0040_7028, 0x0000_0000],
            ),
            (
                0x0064_5F3C,
                [0x002D_E9B8, 0x002D_E86C, 0x0043_4684, 0x0043_468C],
            ),
            (
                0x0039_1454,
                [0xE92D_41F0, 0xE1A0_4000, 0xE24D_D018, 0xE590_004C],
            ),
            (
                0x002D_E9B8,
                [0xE92D_5FF0, 0xE1A0_4000, 0xE1A0_5001, 0xE3A0_0005],
            ),
            (
                0x0010_48B4,
                [0xE59F_0004, 0xE590_0000, 0xE12F_FF1E, 0x006A_3984],
            ),
        ],
    },
    Build {
        keys: ["POKEMON S", "POKEMON M"],
        root: 0x0067_206C,
        manager: 0x20,
        hook: 0x003F_0AB0,
        room: 0x0059_5F00,
        image: include_bytes!("pc/s.bin"),
        lender: None,
        event: 0x0061_AEBC,
        player: Player::Gen7 { point: 0x428 },
        closed: &[
            281, 282, 284, 285, 286, 287, 288, 289, 290, 291, 292, 293, 294,
        ],
        signs: &[
            (
                0x003F_0AB0,
                [0xE92D_4070, 0xE1A0_4000, 0xE590_0000, 0xE350_0000],
            ),
            (
                0x0037_4C8C,
                [0xE92D_40F8, 0xE1A0_4001, 0xE1A0_7002, 0xE590_6020],
            ),
            (
                0x002D_7E0C,
                [0xE92D_41F0, 0xE590_5020, 0xE1A0_0005, 0xEB04_6366],
            ),
            (
                0x0061_AECC,
                [0x0038_3888, 0x0038_3844, 0x003F_4674, 0x0000_0000],
            ),
            (
                0x0061_71F8,
                [0x002D_80C4, 0x002D_7F78, 0x0042_1A10, 0x0042_1A18],
            ),
            (
                0x0038_3888,
                [0xE92D_41F0, 0xE1A0_4000, 0xE24D_D018, 0xE590_004C],
            ),
            (
                0x002D_80C4,
                [0xE92D_5FF0, 0xE1A0_4000, 0xE1A0_5001, 0xE3A0_0005],
            ),
            (
                0x0010_48B4,
                [0xE59F_0004, 0xE590_0000, 0xE12F_FF1E, 0x0067_206C],
            ),
        ],
    },
    Build {
        keys: ["POKEMON X", "POKEMON Y"],
        root: 0x005E_9E90,
        manager: 0x18,
        hook: 0x0010_8B08,
        room: 0x0053_BF00,
        image: include_bytes!("pc/x.bin"),
        lender: Some(Lender {
            site: 0x004A_1658,
            busy: 0xEA02_6A20,
            free: 0xE92D_4070,
        }),
        event: 0x0059_8F94,
        player: Player::Gen6 {
            owner: 0xF0,
            point: 0x08C6_7190,
        },
        closed: &[],
        signs: &[
            (
                0x0010_8B08,
                [0xE1A0_0004, 0xE320_F000, 0xEB00_1610, 0xE350_0000],
            ),
            (
                0x0012_B27C,
                [0xE3A0_0008, 0xE1A0_0000, 0xE92D_4010, 0xE59F_403C],
            ),
            (
                0x0012_2920,
                [0xE92D_4070, 0xE1A0_5000, 0xE591_0000, 0xE1A0_4001],
            ),
            (
                0x003B_32D8,
                [0xE92D_4010, 0xE1A0_4001, 0xEBF5_586C, 0xE3A0_1000],
            ),
            (
                0x0010_8CF0,
                [0xE590_2000, 0xE581_2004, 0xE580_1000, 0xE12F_FF1E],
            ),
            (
                0x003B_2A00,
                [0xE92D_41F0, 0xE1A0_4000, 0xE1A0_5002, 0xE1A0_6001],
            ),
            (
                0x0059_8FA4,
                [0x003B_3004, 0x003B_2FD4, 0x0000_0000, 0x0057_E68C],
            ),
            (
                0x003B_3004,
                [0xE92D_4070, 0xE1A0_4000, 0xE590_004C, 0xE1A0_5001],
            ),
            (
                0x003B_2A5C,
                [0xE92D_41F0, 0xE3A0_6001, 0xE3A0_7000, 0xED2D_8B02],
            ),
            (
                0x003B_2AB4,
                [0xE5D4_0024, 0xE3A0_1030, 0xE350_0000, 0x0A00_00D3],
            ),
            (
                0x003B_274C,
                [0xE594_1020, 0xE1A0_0005, 0xE8BD_4070, 0xEAFE_750F],
            ),
            (
                0x0034_FB9C,
                [0xE92D_4070, 0xE1A0_4000, 0xE28F_0038, 0xE1A0_5001],
            ),
            (
                0x0014_EB04,
                [0xE59F_0004, 0xE590_0000, 0xE12F_FF1E, 0x005E_9E90],
            ),
        ],
    },
    Build {
        keys: ["POKEMON OR", "POKEMON AS"],
        root: 0x0062_F7C4,
        manager: 0x18,
        hook: 0x0010_8AC8,
        room: 0x0057_9F00,
        image: include_bytes!("pc/or.bin"),
        lender: None,
        event: 0x005D_EC34,
        player: Player::Gen6 {
            owner: 0x100,
            point: 0x08C6_A7C0,
        },
        closed: &[535],
        signs: &[
            (
                0x0010_8AC8,
                [0xE1A0_0004, 0xE320_F000, 0xEB00_161F, 0xE350_0000],
            ),
            (
                0x0012_BB54,
                [0xE3A0_0008, 0xE1A0_0000, 0xE92D_4010, 0xE59F_403C],
            ),
            (
                0x0012_3480,
                [0xE92D_4070, 0xE1A0_5000, 0xE591_0000, 0xE1A0_4001],
            ),
            (
                0x003D_06CC,
                [0xE92D_4010, 0xE1A0_4001, 0xEBF4_E356, 0xE59F_203C],
            ),
            (
                0x0010_8CB0,
                [0xE590_2000, 0xE581_2004, 0xE580_1000, 0xE12F_FF1E],
            ),
            (
                0x003C_FD88,
                [0xE92D_41F0, 0xE1A0_4000, 0xE1A0_5002, 0xE1A0_6001],
            ),
            (
                0x005D_EC44,
                [0x003D_03F4, 0x003D_03C4, 0x0000_0000, 0x005C_3FA8],
            ),
            (
                0x003D_03F4,
                [0xE92D_4070, 0xE1A0_4000, 0xE590_004C, 0xE1A0_5001],
            ),
            (
                0x003C_FDE4,
                [0xE92D_41F0, 0xE1A0_6001, 0xE3A0_8000, 0xE3A0_7001],
            ),
            (
                0x003D_0044,
                [0xE5D4_0024, 0xE3A0_102C, 0xE350_0000, 0x0A00_003D],
            ),
            (
                0x003C_FA04,
                [0xE594_1020, 0xE1A0_0006, 0xEBFE_61D3, 0xE320_F000],
            ),
            (
                0x0036_8160,
                [0xE92D_4070, 0xE1A0_4000, 0xE1A0_5001, 0xE28F_0038],
            ),
            (
                0x0014_E348,
                [0xE59F_0004, 0xE590_0000, 0xE12F_FF1E, 0x0062_F7C4],
            ),
        ],
    },
];

#[cfg(test)]
pub(crate) fn program_is_known(title: u64, code: Vec<u8>) -> bool {
    struct Program(Vec<u8>);
    impl Memory for Program {
        fn read(&mut self, spans: &[Span]) -> Vec<Option<Vec<u8>>> {
            let byte = |at| self.0.get(at).copied().unwrap_or_default();
            let read = |(at, size): &Span| {
                let at = (at - 0x0010_0000) as usize;
                Some((at..at + size).map(byte).collect())
            };
            spans.iter().map(read).collect()
        }
        fn write(&mut self, _: u32, _: &[u8]) -> bool {
            false
        }
    }
    Build::of(title).is_some_and(|(build, _)| build.is_known(&mut Program(code)))
}

#[derive(Debug, PartialEq, Eq)]
struct Rest {
    point: Vec<u8>,
}

impl Build {
    fn of(title: u64) -> Option<(&'static Build, &'static Game)> {
        let game = Game::of_title(title)?;
        let build = BUILDS.iter().find(|build| build.keys.contains(&game.key))?;
        Some((build, game))
    }

    fn branch(&self) -> [u8; 4] {
        (0xEA00_0000 | ((self.room - self.hook - 8) >> 2)).to_le_bytes()
    }

    fn lender(&self, memory: &mut dyn Memory) -> Option<&Lender> {
        let lender = self.lender.as_ref()?;
        (word(memory, lender.site) == lender.busy).then_some(lender)
    }

    fn is_known(&self, memory: &mut dyn Memory) -> bool {
        let mut spans: Vec<Span> = self.signs.iter().map(|(at, _)| (*at, 16)).collect();
        spans.push((self.room, self.image.len()));
        let mut found = exactly(memory, &spans);
        let same = self.signs.iter().all(|(_, words)| {
            let raw = found.next().flatten();
            raw.as_deref() == Some(words.map(u32::to_le_bytes).as_flattened())
        });
        let room = found.next().flatten();
        let is_ours = |raw: &[u8]| raw == self.image || raw.iter().all(|byte| *byte == 0);
        same && room.is_some_and(|raw| is_ours(&raw) || self.lender(memory).is_some())
    }

    fn rest(&self, memory: &mut dyn Memory, game: &Game) -> Option<Rest> {
        let event = block(memory, game.event - EVENT_BACK, EVENT_SIZE)?;
        check_free(game, &event).ok()?;
        let list = block(memory, game.party - LIST_BACK, LIST_SIZE)?;
        let has_team = listed(game, &list).is_some_and(|team| !team.is_empty());
        if !has_team || word(memory, game.me) == 0 {
            return None;
        }
        let queued = block(memory, game.event + QUEUED, 4)?;
        let zone = block(memory, game.zone, 2)?;
        let zone = u16::from_le_bytes(zone.try_into().ok()?);
        let is_open = zone != u16::MAX && !self.closed.contains(&zone);
        let root = pointer(memory, self.root)?;
        if queued != [0; 4] || !is_open || word(memory, root + self.manager) != game.event {
            return None;
        }
        let at = match self.player {
            Player::Gen6 { owner, point } => {
                let field = pointer(memory, root + 0x48)?;
                let owner = pointer(memory, field + owner)?;
                (word(memory, owner + 0x14) == root).then_some(point)?
            }
            Player::Gen7 { point } => {
                let field = pointer(memory, root + 0x24)?;
                let walker = pointer(memory, field + 0xCC)?;
                pointer(memory, walker + 0xC)? + point
            }
        };
        let point = block(memory, at, 12)?;
        let is_real = point
            .as_chunks()
            .0
            .iter()
            .all(|axis| f32::from_le_bytes(*axis).is_finite());
        is_real.then_some(Rest { point })
    }

    fn has_started(&self, memory: &mut dyn Memory, game: &Game) -> Option<bool> {
        let top = pointer(memory, game.event)?;
        let parent = word(memory, top + 4);
        let is_call =
            word(memory, top) == self.event || (parent != 0 && word(memory, parent) == self.event);
        Some(is_call)
    }
}

fn pointer(memory: &mut dyn Memory, at: u32) -> Option<u32> {
    let value = word(memory, at);
    (value.is_multiple_of(4) && (0x0800_0000..0x4000_0000).contains(&value)).then_some(value)
}

struct Console<'a, C: ?Sized, M>(&'a mut C, M);

impl<C: Emulator + ?Sized, M: Fn(&C, u32, usize) -> bool> Memory for Console<'_, C, M> {
    fn read(&mut self, spans: &[Span]) -> Vec<Option<Vec<u8>>> {
        let Self(core, mapped) = self;
        let mut read = |(at, size): &Span| {
            mapped(core, *at, *size).then(|| {
                let mut raw = vec![0; *size];
                core.read(*at, &mut raw);
                raw
            })
        };
        spans.iter().map(&mut read).collect()
    }

    fn write(&mut self, address: u32, data: &[u8]) -> bool {
        let Self(core, mapped) = self;
        let is_there = mapped(core, address, data.len());
        if is_there {
            core.write(address, data);
        }
        is_there
    }
}

pub fn supports(title: u64) -> bool {
    Build::of(title).is_some()
}

pub fn state<C: Emulator + ?Sized>(
    core: &mut C,
    title: u64,
    mapped: impl Fn(&C, u32, usize) -> bool,
) -> Option<bool> {
    let (build, game) = Build::of(title)?;
    let mut console = Console(core, mapped);
    let is_known = build.is_known(&mut console);
    is_known.then(|| build.rest(&mut console, game).is_some())
}

pub fn can_open(memory: &mut dyn Memory, title: u64) -> bool {
    Build::of(title)
        .is_some_and(|(build, game)| build.rest(memory, game).is_some() && build.is_known(memory))
}

pub fn open<C: Emulator + ?Sized>(
    core: &mut C,
    title: u64,
    mapped: impl Fn(&C, u32, usize) -> bool,
) -> Result<(), &'static str> {
    let (build, game) = Build::of(title).ok_or(PC_MISSING)?;
    let mut console = Console(core, mapped);
    if !build.is_known(&mut console) {
        return Err(PC_MISSING);
    }
    let first = build.rest(&mut console, game).ok_or(PC_BUSY)?;
    for _ in 0..STILL {
        console.0.run_frame(0);
        if build.rest(&mut console, game).as_ref() != Some(&first) {
            return Err(PC_BUSY);
        }
    }
    let before = console.0.save_state().map_err(|_| PC_BUSY)?;
    if launch(&mut console, build, game) {
        return Ok(());
    }
    console.0.load_state(&before).map_err(|_| LOST)?;
    Err(FAILED)
}

fn launch<C: Emulator + ?Sized, M: Fn(&C, u32, usize) -> bool>(
    console: &mut Console<'_, C, M>,
    build: &Build,
    game: &Game,
) -> bool {
    let original = word(console, build.hook).to_le_bytes();
    let lender = build.lender(console);
    let lent = lender.and_then(|_| block(console, build.room, build.image.len()));
    if !lender.is_none_or(|lender| store(console, lender.site, &lender.free.to_le_bytes()))
        || !store(console, build.room, build.image)
        || !store(console, build.hook, &build.branch())
    {
        return false;
    }
    for _ in 0..WAIT {
        console.0.run_frame(0);
        if let Some(has_started) = build.has_started(console, game) {
            return store(console, build.hook, &original)
                && has_started
                && block(console, build.room, build.image.len()).as_deref() == Some(build.image)
                && give_back(console, build, lender.zip(lent));
        }
    }
    false
}

fn give_back<C: Emulator + ?Sized, M: Fn(&C, u32, usize) -> bool>(
    console: &mut Console<'_, C, M>,
    build: &Build,
    loan: Option<(&Lender, Vec<u8>)>,
) -> bool {
    let Some((lender, lent)) = loan else {
        return true;
    };
    for _ in 0..FINISH {
        console.0.run_frame(0);
    }
    store(console, build.room, &lent) && store(console, lender.site, &lender.busy.to_le_bytes())
}

#[cfg(test)]
mod tests;
