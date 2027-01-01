use super::config::Config;
use super::party::{byte, RawMon, MON_SIZE};
use super::Reader;
use crate::console::Console;
use crate::mon::Stages;

const PROBE_FRAMES: u32 = 10;
const PROBE_AGAIN: u32 = 120;
const COUNTERS: [u32; 2] = [0x20, 0x24];

struct Probe {
    frame: u32,
    seen: Vec<(u32, [u32; 2])>,
}

#[derive(Default)]
pub(super) struct MainProbe {
    address: Option<u32>,
    probe: Option<Probe>,
    next: u32,
}

fn is_rom(value: u32) -> bool {
    (0x0800_0000..0x0A00_0000).contains(&value)
}

fn counters(console: &mut dyn Console, at: u32) -> [u32; 2] {
    COUNTERS.map(|field| console.load32(at + field))
}

impl MainProbe {
    pub fn found(&self) -> Option<u32> {
        self.address
    }

    pub fn step(&mut self, console: &mut dyn Console, frame: u32) {
        if self.address.is_some() {
            return;
        }
        let Some(probe) = &self.probe else {
            if frame >= self.next {
                self.probe = Some(Self::start(console, frame));
            }
            return;
        };
        let elapsed = frame.wrapping_sub(probe.frame);
        if elapsed < PROBE_FRAMES {
            return;
        }
        let (mut both, mut second_only) = (vec![], vec![]);
        for (at, [first, second]) in &probe.seen {
            let [now_first, now_second] = counters(console, *at);
            let first = now_first.wrapping_sub(*first);
            let second = now_second.wrapping_sub(*second);
            if (elapsed - 1..=elapsed + 1).contains(&second) {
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
            [only] => self.address = Some(*only),
            _ => self.next = frame + PROBE_AGAIN,
        }
    }

    fn start(console: &mut dyn Console, frame: u32) -> Probe {
        let mut seen = vec![];
        for at in (0x0300_0000..=0x0300_7800).step_by(4) {
            let [first, second, vblank] = [0, 4, 0xC].map(|field| console.load32(at + field));
            let empty_or_rom = |value| value == 0 || is_rom(value);
            if is_rom(second) && empty_or_rom(first) && empty_or_rom(vblank) {
                seen.push((at, counters(console, at)));
            }
        }
        Probe { frame, seen }
    }
}

const BATTLE_MONS: [u32; 3] = [0x0202_4084, 0x0202_3BE4, 0x0202_4A80];
const BATTLE_MON_SIZE: u32 = 0x58;
const LAST_ITEM: u16 = 376;

fn fighter_at(console: &mut dyn Console, base: u32, mon: &RawMon) -> Option<u32> {
    (0..4).map(|i| base + i * BATTLE_MON_SIZE).find(|at| {
        console.load32(at + 0x48) == mon.pid
            && console.load16(*at) == mon.internal
            && console.load16(at + 0x2C) == mon.hp_max
    })
}

fn stages_at(console: &mut dyn Console, base: u32, mon: &RawMon) -> Option<Option<Stages>> {
    let at = fighter_at(console, base, mon)?;
    let mut raw = [0_u8; 7];
    console.read(at + 0x19, &mut raw);
    let sound = raw.iter().all(|value| *value <= 12);
    Some(sound.then(|| raw.map(|value| value as i8 - 6)))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Language {
    French,
    English,
}

impl Language {
    pub fn of(letter: u8, config: &Config) -> Option<Self> {
        match letter {
            b'F' => Some(Self::French),
            b'E' if config.english_text => Some(Self::English),
            _ => None,
        }
    }
}

const SENT_FR: [&[u8]; 2] = [
    &[
        0, 234, 213, 0, 28, 232, 230, 217, 0, 217, 226, 234, 227, 237, 27, 0, 228, 213, 230, 254,
    ],
    &[
        0, 217, 231, 232, 0, 217, 226, 234, 227, 237, 27, 0, 228, 213, 230, 254,
    ],
];
const SENT_EN: [(&[u8], u8); 2] = [
    (
        &[
            0, 221, 231, 254, 213, 214, 227, 233, 232, 0, 232, 227, 0, 233, 231, 217, 0,
        ],
        173,
    ),
    (&[0, 231, 217, 226, 232, 254, 227, 233, 232, 0], 171),
];

fn text(console: &mut dyn Console, at: u32, limit: u32) -> Vec<u8> {
    let bytes = (0..limit).map(|i| byte(console, at.wrapping_add(i)));
    bytes.take_while(|value| *value != 0xFF).collect()
}

fn names_foe(text: &[u8], name: &[u8], language: Language) -> bool {
    match language {
        Language::French => {
            let rest = text.strip_prefix(name);
            rest.is_some_and(|rest| SENT_FR.iter().any(|ending| rest.starts_with(ending)))
        }
        Language::English => SENT_EN.iter().any(|(before, after)| {
            let wanted = [before, name, &[*after]].concat();
            text.windows(wanted.len()).any(|part| part == wanted)
        }),
    }
}

impl Reader {
    pub(super) fn stages(&mut self, console: &mut dyn Console, mon: &RawMon) -> Option<Stages> {
        let known = self.battle_mons.map(|base| vec![base]);
        for bases in known.into_iter().chain([BATTLE_MONS.to_vec()]) {
            let mut bases = bases.into_iter();
            let found = bases.find_map(|base| Some((base, stages_at(console, base, mon)?)));
            if let Some((base, Some(stages))) = found {
                self.battle_mons = Some(base);
                return Some(stages);
            }
        }
        None
    }

    pub(super) fn held_in_battle(&self, console: &mut dyn Console, mon: &RawMon) -> Option<u16> {
        let at = fighter_at(console, self.battle_mons?, mon)?;
        let is_standing = console.load16(at + 0x28) != 0;
        let item = Some(console.load16(at + 0x2E)).filter(|_| is_standing);
        item.filter(|item| *item <= LAST_ITEM)
    }

    pub(super) fn announced(
        &mut self,
        console: &mut dyn Console,
        config: &Config,
        enemy_at: u32,
        enemy: &[RawMon],
        language: Language,
    ) -> Option<usize> {
        let limit = if language == Language::French { 32 } else { 80 };
        let shown = text(console, config.battle_text, limit);
        let mut found = None;
        for (slot, mon) in enemy.iter().enumerate() {
            if mon.hp > 0 && self.stages(console, mon).is_some() {
                return None;
            }
            let name_at = enemy_at.wrapping_add(slot as u32 * MON_SIZE + 8);
            let name = text(console, name_at, 10);
            if !name.is_empty() && names_foe(&shown, &name, language) {
                if found.is_some() {
                    return None;
                }
                found = Some((slot, mon));
            }
        }
        found.filter(|(_, mon)| mon.hp > 0).map(|(slot, _)| slot)
    }
}
