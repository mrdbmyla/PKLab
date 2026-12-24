use super::device::{byte, work_byte, Device};
use crate::links::code;
use crate::place::{Look, Place};
use pklab_live::{gen2, gen3};
use pklab_save::data::gen3_national;
use std::collections::HashMap;
use std::ops::Range;

const PROBE_FRAMES: i64 = 10;
const PROBE_AGAIN: i64 = 120;
const OBJECT_AGAIN: i64 = 60;
const WORK_RAM: Range<u32> = 0x0200_0000..0x0203_C000;
const HOENN_BLOCK: u32 = 0x0202_5734;
const EMERALD_BLOCK: u32 = 0x0300_5D8C;
const KANTO_BLOCKS: [u32; 3] = [0x0300_378C, 0x0300_4F58, 0x0300_5308];
const KANTO_PARTY: u32 = 0x38;
const COLOR_OBJECTS: [u32; 2] = [0xD4D6, 0xD1FD];
const GROWTH: [u32; 24] = [
    0, 0, 0, 0, 0, 0, 1, 1, 2, 3, 2, 3, 1, 1, 2, 3, 2, 3, 1, 1, 2, 3, 2, 3,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Spot {
    pub x: i32,
    pub y: i32,
    pub map: (u8, u8),
}

impl Spot {
    pub fn place(&self, game: &str, look: Look) -> Place {
        Place {
            code: code(game, self.map),
            x: self.x,
            y: self.y,
            look,
        }
    }
}

pub(super) enum Local {
    None,
    Color(ColorGame),
    Advance(Box<AdvanceGame>),
}

impl Local {
    pub fn new(generation: u8, rom: &[u8]) -> Self {
        match generation {
            2 => Self::Color(ColorGame::default()),
            3 => {
                let code = rom.get(0xAC..0xB0).unwrap_or_default();
                let code = String::from_utf8_lossy(code);
                Self::Advance(Box::new(AdvanceGame::new(gen3::Game::from_code(&code))))
            }
            _ => Self::None,
        }
    }

    pub fn follow(&mut self, console: &mut dyn Device, frame: i64) -> Option<Spot> {
        match self {
            Self::None => None,
            Self::Color(game) => game.follow(console),
            Self::Advance(game) => game.follow(console, frame),
        }
    }

    pub fn look(&mut self, console: &mut dyn Device, place: Spot) -> Look {
        match self {
            Self::None => Look::default(),
            Self::Color(game) => game.look(console, place),
            Self::Advance(game) => game.look(console, place),
        }
    }

    pub fn may_talk(&self, console: &mut dyn Device) -> bool {
        match self {
            Self::None => false,
            Self::Color(game) => game.may_talk(console),
            Self::Advance(game) => game.may_talk(console),
        }
    }
}

struct ColorLayout {
    party: u32,
    battle: u32,
    map: u32,
    script: u32,
}

const CRYSTAL: ColorLayout = ColorLayout {
    party: 0xDCD7,
    battle: 0xD22D,
    map: 0xDCB5,
    script: 0xD437,
};
const GOLD_SILVER: ColorLayout = ColorLayout {
    party: 0xDA22,
    battle: 0xD116,
    map: 0xDA00,
    script: 0xD15E,
};

#[derive(Default)]
pub(super) struct ColorGame {
    layout: Option<&'static ColorLayout>,
    object: Option<u32>,
}

fn color_battle(console: &mut dyn Device, layout: &ColorLayout) -> bool {
    matches!(work_byte(console, layout.battle), 1 | 2)
}

impl ColorGame {
    fn follow(&mut self, console: &mut dyn Device) -> Option<Spot> {
        self.layout = gen2::Game::detect(console).map(|game| match game {
            gen2::Game::Crystal => &CRYSTAL,
            gen2::Game::Gold | gen2::Game::Silver => &GOLD_SILVER,
        });
        let layout = self.layout?;
        if color_battle(console, layout) || work_byte(console, layout.party) == 0 {
            return None;
        }
        let mut raw = [0; 4];
        console.read_work_ram(layout.map, &mut raw);
        let [group, map, y, x] = raw;
        Some(Spot {
            x: x.into(),
            y: y.into(),
            map: (group, map),
        })
    }

    fn look(&mut self, console: &mut dyn Device, place: Spot) -> Look {
        let mut stands = |at: u32| {
            i32::from(work_byte(console, at + 0x10)) == place.x + 4
                && i32::from(work_byte(console, at + 0x11)) == place.y + 4
        };
        if !self.object.is_some_and(&mut stands) {
            let [first, second] = COLOR_OBJECTS.map(stands);
            let mut found = COLOR_OBJECTS.into_iter().zip([first, second]);
            let found = found.find(|(at, stands)| *stands && work_byte(console, *at) > 0);
            self.object = found.map(|(at, _)| at);
        }
        self.object.map_or(Look::default(), |at| {
            let face = (work_byte(console, at + 8) & 0x0C) / 4 + 1;
            Look {
                look: work_byte(console, at).into(),
                face,
                gait: 0,
            }
        })
    }

    fn may_talk(&self, console: &mut dyn Device) -> bool {
        self.layout.is_some_and(|layout| {
            work_byte(console, layout.script) == 0 && !color_battle(console, layout)
        })
    }
}

struct Probe {
    frame: i64,
    seen: Vec<(u32, [u32; 2])>,
}

pub(super) struct AdvanceGame {
    game: Option<gen3::Game>,
    main: Option<u32>,
    probe: Option<Probe>,
    next_probe: i64,
    signs: HashMap<u32, (u32, u16)>,
    picked: Option<u32>,
    object: Option<u32>,
    searches: i64,
    next_search: i64,
}

fn counters(console: &mut dyn Device, at: u32) -> [u32; 2] {
    [0x20, 0x24].map(|field| console.load32(at + field))
}

fn is_mon(console: &mut dyn Device, at: u32) -> bool {
    let pid = console.load32(at);
    if pid == 0 {
        return false;
    }
    let key = console.load32(at.wrapping_add(4)) ^ pid;
    let mut words = [0; 12];
    for (field, word) in (0x20..).step_by(4).zip(&mut words) {
        *word = console.load32(at.wrapping_add(field)) ^ key;
    }
    let sum = words.iter().fold(0_u16, |sum, word| {
        sum.wrapping_add(*word as u16)
            .wrapping_add((word >> 16) as u16)
    });
    let growth = GROWTH.get((pid % 24) as usize).copied().unwrap_or_default();
    let species = words.get(growth as usize * 3).copied().unwrap_or_default() as u16;
    sum == console.load16(at.wrapping_add(0x1C))
        && gen3_national(species).is_some()
        && (1..=100).contains(&byte(console, at.wrapping_add(0x54)))
        && (1..=2000).contains(&console.load16(at.wrapping_add(0x58)))
}

fn stands_at(console: &mut dyn Device, at: u32, place: Spot) -> bool {
    if byte(console, at) & 1 != 1 || byte(console, at + 2) & 1 != 1 {
        return false;
    }
    let mut away = |field: u32, wanted: i32| {
        (i32::from(console.load16(at + field)) - wanted - 7).unsigned_abs()
    };
    let near = away(0x10, place.x) + away(0x12, place.y) <= 1;
    near && (1..=4).contains(&(byte(console, at + 0x18) & 15))
}

impl AdvanceGame {
    fn new(game: Option<gen3::Game>) -> Self {
        Self {
            game,
            main: None,
            probe: None,
            next_probe: 0,
            signs: HashMap::new(),
            picked: None,
            object: None,
            searches: 0,
            next_search: 0,
        }
    }

    fn follow(&mut self, console: &mut dyn Device, frame: i64) -> Option<Spot> {
        self.find_main(console, frame);
        let game = self.game?;
        if self.in_battle(console, game) {
            return None;
        }
        let block = self.block(console, game);
        (block >= WORK_RAM.start).then(|| Spot {
            x: (console.load16(block) as i16).into(),
            y: (console.load16(block.wrapping_add(2)) as i16).into(),
            map: (
                byte(console, block.wrapping_add(4)),
                byte(console, block.wrapping_add(5)),
            ),
        })
    }

    fn in_battle(&self, console: &mut dyn Device, game: gen3::Game) -> bool {
        let flag = match game {
            gen3::Game::Ruby | gen3::Game::Sapphire => 0x43D,
            _ => 0x439,
        };
        let main = self.main;
        main.is_some_and(|main| byte(console, main + flag) & 2 != 0)
    }

    fn find_main(&mut self, console: &mut dyn Device, frame: i64) {
        if self.main.is_some() {
            return;
        }
        let Some(probe) = &self.probe else {
            if frame >= self.next_probe {
                self.probe = Some(Self::start_probe(console, frame));
            }
            return;
        };
        let elapsed = frame - probe.frame;
        if elapsed < PROBE_FRAMES {
            return;
        }
        let (mut both, mut second_only) = (vec![], vec![]);
        for (at, before) in &probe.seen {
            let now = counters(console, *at);
            let ([first, second], [now_first, now_second]) = (*before, now);
            let (first, second) = (
                now_first.wrapping_sub(first),
                now_second.wrapping_sub(second),
            );
            if (elapsed - 1..=elapsed + 1).contains(&i64::from(second)) {
                if first == second {
                    both.push(*at);
                } else if first == 0 {
                    second_only.push(*at);
                }
            }
        }
        self.probe = None;
        let found = if both.is_empty() { second_only } else { both };
        match found.as_slice() {
            [only] => self.main = Some(*only),
            _ => self.next_probe = frame + PROBE_AGAIN,
        }
    }

    fn start_probe(console: &mut dyn Device, frame: i64) -> Probe {
        let rom = |value: u32| (0x0800_0000..0x0A00_0000).contains(&value);
        let mut seen = vec![];
        for at in (0x0300_0000..=0x0300_7800).step_by(4) {
            let [first, second, blank] = [0, 4, 0xC].map(|field| console.load32(at + field));
            let quiet = |value| value == 0 || rom(value);
            if rom(second) && quiet(first) && quiet(blank) {
                seen.push((at, counters(console, at)));
            }
        }
        Probe { frame, seen }
    }

    fn block(&mut self, console: &mut dyn Device, game: gen3::Game) -> u32 {
        match game {
            gen3::Game::Ruby | gen3::Game::Sapphire => HOENN_BLOCK,
            gen3::Game::Emerald => console.load32(EMERALD_BLOCK),
            gen3::Game::FireRed | gen3::Game::LeafGreen => self.kanto_block(console),
        }
    }

    fn kanto_block(&mut self, console: &mut dyn Device) -> u32 {
        let linked = KANTO_BLOCKS.into_iter().find_map(|at| {
            let [first, second, third] = [0, 4, 8].map(|field| console.load32(at + field));
            let linked = WORK_RAM.contains(&first)
                && first.checked_sub(second) == Some(0xFA4)
                && third.checked_sub(first) == Some(0x3DE8);
            linked.then_some(first)
        });
        if let Some(first) = linked {
            return first;
        }
        let values = KANTO_BLOCKS.map(|at| console.load32(at));
        for value in values.into_iter().filter(|value| WORK_RAM.contains(value)) {
            let sign = (console.load32(value), console.load16(value + 4));
            let before = self.signs.insert(value, sign);
            if before.is_some_and(|before| before != sign) {
                self.picked = Some(value);
            }
        }
        if let Some(picked) = self.picked.filter(|picked| values.contains(picked)) {
            return picked;
        }
        let party = |value: &u32| is_mon(console, value.wrapping_add(KANTO_PARTY));
        if let Some(found) = values.into_iter().find(party) {
            return found;
        }
        let placed = |value: &u32| {
            WORK_RAM.contains(value) && {
                let (x, y) = (console.load16(*value), console.load16(value + 2));
                x < 1000 && y < 1000 && byte(console, value + 4) <= 42 && (x > 0 || y > 0)
            }
        };
        let [first, ..] = values;
        values.into_iter().find(placed).unwrap_or(first)
    }

    fn look(&mut self, console: &mut dyn Device, place: Spot) -> Look {
        let known = self.object.filter(|at| stands_at(console, *at, place));
        self.object = known.or_else(|| self.search(console, place));
        self.object.map_or(Look::default(), |at| {
            let face = byte(console, at + 0x18) & 15;
            Look {
                look: u16::from(byte(console, at + 5)) + 1,
                face,
                gait: 0,
            }
        })
    }

    fn search(&mut self, console: &mut dyn Device, place: Spot) -> Option<u32> {
        let waiting = self.searches > 0 && self.searches < self.next_search;
        self.searches += 1;
        if waiting {
            return None;
        }
        self.next_search = self.searches + OBJECT_AGAIN;
        let fast = (0x0300_0000..=0x0300_7FDC).step_by(4);
        let slow = (0..=0x7FF7).map(|word| 0x0203_FFDC - 4 * word);
        let mut places = fast.chain(slow);
        places.find(|at| stands_at(console, *at, place))
    }

    fn may_talk(&self, console: &mut dyn Device) -> bool {
        self.game.is_some_and(|game| {
            let lock = match game {
                gen3::Game::Emerald => 0x0300_0F2C,
                gen3::Game::FireRed | gen3::Game::LeafGreen => 0x0300_0F9C,
                gen3::Game::Ruby | gen3::Game::Sapphire => 0x0300_06A4,
            };
            byte(console, lock) == 0 && !self.in_battle(console, game)
        })
    }
}
