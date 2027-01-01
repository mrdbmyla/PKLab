use super::*;
use pklab_emu::{Error, Frame};
use std::collections::BTreeMap;

const ROOT: u32 = 0x0900_0000;
const FIELD: u32 = 0x0901_0000;
const OWNER: u32 = 0x0902_0000;
const WALKER: u32 = 0x0903_0000;
const TOP: u32 = 0x0904_0000;
const PARENT: u32 = 0x0905_0000;
const SLOT: u32 = 0x1E4;

#[derive(Clone, Copy, PartialEq)]
enum Reply {
    Starts,
    StartsUnder,
    Ignores,
    Interrupts,
    Walks,
    Saves,
}

#[derive(Clone)]
struct Fake {
    words: BTreeMap<u32, u32>,
    branch: (u32, u32),
    event: (u32, u32),
    point: u32,
    mode: Reply,
    frames: u32,
}

impl Fake {
    fn set(&mut self, at: u32, value: u32) {
        assert!(at.is_multiple_of(4));
        self.words.insert(at, value);
    }

    fn half(&mut self, at: u32, value: u16) {
        for (i, byte) in value.to_le_bytes().into_iter().enumerate() {
            self.byte(at + i as u32, byte);
        }
    }

    fn byte(&mut self, at: u32, value: u8) {
        let mut word = self
            .words
            .get(&(at & !3))
            .copied()
            .unwrap_or_default()
            .to_le_bytes();
        word[(at & 3) as usize] = value;
        self.words.insert(at & !3, u32::from_le_bytes(word));
    }

    fn has(&self, at: u32, size: usize) -> bool {
        (at..at + size as u32).all(|at| self.words.contains_key(&(at & !3)))
    }

    fn get(&self, at: u32) -> u8 {
        self.words[&(at & !3)].to_le_bytes()[(at & 3) as usize]
    }
}

impl Memory for Fake {
    fn read(&mut self, spans: &[Span]) -> Vec<Option<Vec<u8>>> {
        let read = |(at, size): &Span| {
            self.has(*at, *size)
                .then(|| (*at..*at + *size as u32).map(|at| self.get(at)).collect())
        };
        spans.iter().map(read).collect()
    }

    fn write(&mut self, _: u32, _: &[u8]) -> bool {
        unreachable!()
    }
}

impl Emulator for Fake {
    fn run_frame(&mut self, keys: u32) {
        assert_eq!(keys, 0);
        self.frames += 1;
        if self.mode == Reply::Walks {
            self.set(self.point, (self.frames as f32).to_bits());
        }
        if self.words[&self.branch.0] != self.branch.1 {
            return;
        }
        let (manager, vtable) = self.event;
        let (top, parent) = match self.mode {
            Reply::Starts => (vtable, 0),
            Reply::StartsUnder => (0x1234, PARENT),
            Reply::Interrupts => (0x1234, 0),
            _ => return,
        };
        self.set(manager, TOP);
        self.set(manager + 0xC, 1);
        self.set(TOP, top);
        self.set(TOP + 4, parent);
        self.set(PARENT, vtable);
    }

    fn frame(&self) -> Frame<'_> {
        unreachable!()
    }

    fn audio_rate(&self) -> u32 {
        unreachable!()
    }

    fn take_audio(&mut self, _: &mut Vec<i16>) {}

    fn read(&mut self, address: u32, out: &mut [u8]) {
        for (i, byte) in out.iter_mut().enumerate() {
            *byte = self.get(address + i as u32);
        }
    }

    fn write(&mut self, address: u32, data: &[u8]) {
        for (i, byte) in data.iter().enumerate() {
            self.byte(address + i as u32, *byte);
        }
    }

    fn save_data(&mut self) -> Option<Vec<u8>> {
        unreachable!()
    }

    fn load_save_data(&mut self, _: &[u8]) -> Result<(), Error> {
        unreachable!()
    }

    fn save_state(&mut self) -> Result<Vec<u8>, Error> {
        if self.mode == Reply::Saves {
            return Err(Error::BadState("the game is saving"));
        }
        let words = self.words.iter();
        Ok(words
            .flat_map(|(at, word)| [at.to_le_bytes(), word.to_le_bytes()].concat())
            .collect())
    }

    fn load_state(&mut self, data: &[u8]) -> Result<(), Error> {
        let words = data
            .as_chunks()
            .0
            .iter()
            .map(|raw| u32::from_le_bytes(*raw));
        let words: Vec<u32> = words.collect();
        self.words = words
            .as_chunks()
            .0
            .iter()
            .map(|[at, word]| (*at, *word))
            .collect();
        Ok(())
    }
}

fn walker(build: &Build) -> u32 {
    match build.player {
        Player::Gen6 { point, .. } => point,
        Player::Gen7 { point } => WALKER + point,
    }
}

fn free(title: u64, mode: Reply) -> Fake {
    let (build, game) = Build::of(title).unwrap();
    let mut fake = Fake {
        words: BTreeMap::new(),
        branch: (build.hook, u32::from_le_bytes(build.branch())),
        event: (game.event, build.event),
        point: walker(build),
        mode,
        frames: 0,
    };
    for (at, words) in build.signs {
        for (i, word) in words.iter().enumerate() {
            fake.set(at + 4 * i as u32, *word);
        }
    }
    for at in (build.room..build.room + build.image.len() as u32).step_by(4) {
        fake.set(at, 0);
    }
    for at in (0..EVENT_SIZE as u32).step_by(4) {
        fake.set(game.event - EVENT_BACK + at, 0);
    }
    fake.set(game.event - 0x20, if game.gen == 6 { 4 } else { 3 });
    fake.set(game.event - 0x1C, 0x20);
    fake.set(game.event + 4, ROOT);
    fake.set(game.event + 0x10, 0x5544);
    fake.set(build.root, ROOT);
    fake.set(ROOT + build.manager, game.event);
    fake.half(game.zone, 77);
    fake.set(game.me, 0x1234_5678);
    for place in 0..6 {
        fake.set(
            game.party - LIST_BACK + 4 * place,
            game.party - 0x40 + SLOT * place,
        );
    }
    fake.byte(game.party - LIST_BACK + 24, 2);
    match build.player {
        Player::Gen6 { owner, .. } => {
            fake.set(ROOT + 0x48, FIELD);
            fake.set(FIELD + owner, OWNER);
            fake.set(OWNER + 0x14, ROOT);
        }
        Player::Gen7 { .. } => {
            fake.set(ROOT + 0x24, FIELD);
            fake.set(FIELD + 0xCC, OWNER);
            fake.set(OWNER + 0xC, WALKER);
        }
    }
    for axis in 0..3 {
        fake.set(walker(build) + 4 * axis, 120f32.to_bits());
    }
    fake
}

fn titles() -> impl Iterator<Item = u64> {
    Game::all()
        .iter()
        .map(|game| game.title)
        .filter(|title| supports(*title))
}

fn launch_in(fake: &mut Fake, title: u64) -> Result<(), &'static str> {
    open(fake, title, Fake::has)
}

#[test]
fn every_game_has_its_own_code_in_the_empty_end_of_the_text() {
    assert_eq!(titles().count(), 8);
    for title in titles() {
        let (build, game) = Build::of(title).unwrap();
        let end = build.room + build.image.len() as u32;
        assert!(end <= build.room.next_multiple_of(0x1000), "{}", game.key);
        assert!(build.image.len().is_multiple_of(4));
        assert_eq!(build.signs[0].0, build.hook);
        let branch = u32::from_le_bytes(build.branch());
        assert_eq!(branch >> 24, 0xEA);
        assert_eq!(build.hook + 8 + ((branch & 0xFF_FFFF) << 2), build.room);
    }
}

#[test]
fn a_free_player_can_open_the_pc_in_every_game() {
    for title in titles() {
        assert!(supports(title));
        assert!(can_open(&mut free(title, Reply::Starts), title));
    }
}

#[test]
fn the_first_zone_of_each_game_is_a_real_place() {
    for title in titles() {
        let mut fake = free(title, Reply::Starts);
        fake.half(Game::of_title(title).unwrap().zone, 0);
        assert!(can_open(&mut fake, title));
    }
}

#[test]
fn an_unknown_game_has_no_pc() {
    assert!(!supports(0x0004_0000_0000_0001));
    let mut fake = free(0x0004_0000_001B_5000, Reply::Starts);
    assert!(!can_open(&mut fake, 1));
    assert_eq!(launch_in(&mut fake, 1), Err(PC_MISSING));
}

#[test]
fn anything_unexpected_closes_the_pc() {
    for title in titles() {
        let (build, game) = Build::of(title).unwrap();
        let mut wrong = vec![
            (game.event, TOP),
            (game.event + 8, TOP),
            (game.event + 0xC, 1),
            (game.event + 4, 0),
            (game.event + 0x10, 0),
            (build.root, 0),
            (ROOT + build.manager, TOP),
            (walker(build), f32::NAN.to_bits()),
            (game.me, 0),
            (game.party - LIST_BACK, 0),
            (build.room, 0xE12F_FF1E),
        ];
        wrong.extend(build.signs.iter().map(|(at, words)| (*at, !words[0])));
        wrong.extend(match build.player {
            Player::Gen6 { owner, .. } => {
                vec![(ROOT + 0x48, 0), (FIELD + owner, 0), (OWNER + 0x14, FIELD)]
            }
            Player::Gen7 { .. } => vec![(ROOT + 0x24, 0), (FIELD + 0xCC, 0), (OWNER + 0xC, 0)],
        });
        for (at, value) in wrong {
            let mut fake = free(title, Reply::Starts);
            fake.set(at, value);
            let before = fake.words.clone();
            assert!(!can_open(&mut fake, title), "{} {at:#x}", game.key);
            assert!(launch_in(&mut fake, title).is_err());
            assert!(fake.words == before);
        }
        let mut fake = free(title, Reply::Starts);
        fake.byte(game.party - LIST_BACK + 24, 0);
        assert!(!can_open(&mut fake, title));
    }
}

#[test]
fn festival_plaza_and_the_open_sky_are_refused() {
    for (key, zones) in [
        ("POKEMON US", 318..=320),
        ("POKEMON UM", 318..=320),
        ("POKEMON S", 281..=282),
        ("POKEMON M", 281..=282),
        ("POKEMON OR", 535..=535),
        ("POKEMON AS", 535..=535),
    ] {
        let game = Game::of(key).unwrap();
        for zone in zones.chain([u16::MAX]) {
            let mut fake = free(game.title, Reply::Starts);
            fake.half(game.zone, zone);
            assert!(!can_open(&mut fake, game.title));
            assert_eq!(launch_in(&mut fake, game.title), Err(PC_BUSY));
        }
    }
}

#[test]
fn opening_puts_the_hook_back_and_can_be_done_again() {
    for title in titles() {
        let (build, game) = Build::of(title).unwrap();
        for mode in [Reply::Starts, Reply::StartsUnder] {
            let mut fake = free(title, mode);
            assert_eq!(launch_in(&mut fake, title), Ok(()));
            assert_eq!(fake.words[&build.hook], build.signs[0].1[0]);
            assert!(!can_open(&mut fake, title));
            fake.set(game.event, 0);
            fake.set(game.event + 0xC, 0);
            assert!(can_open(&mut fake, title));
            assert_eq!(launch_in(&mut fake, title), Ok(()));
        }
    }
}

#[test]
fn a_game_that_does_not_follow_is_put_back_exactly() {
    for title in titles() {
        for mode in [Reply::Ignores, Reply::Interrupts] {
            let mut fake = free(title, mode);
            let before = fake.words.clone();
            assert_eq!(launch_in(&mut fake, title), Err(FAILED));
            assert!(fake.words == before);
        }
    }
}

#[test]
fn a_moving_player_is_refused_without_any_write() {
    for title in titles() {
        let mut fake = free(title, Reply::Walks);
        let (build, _) = Build::of(title).unwrap();
        assert_eq!(launch_in(&mut fake, title), Err(PC_BUSY));
        assert_eq!(fake.words[&build.hook], build.signs[0].1[0]);
        assert_eq!(fake.words[&build.room], 0);
    }
}

#[test]
fn a_game_that_is_saving_is_left_alone() {
    for title in titles() {
        let mut fake = free(title, Reply::Saves);
        let before = fake.words.clone();
        assert_eq!(launch_in(&mut fake, title), Err(PC_BUSY));
        assert!(fake.words == before);
    }
}

#[test]
fn a_patched_game_has_no_button_and_a_busy_one_waits() {
    let see = |fake: &mut Fake, title| state(fake, title, Fake::has);
    for title in titles() {
        let (build, game) = Build::of(title).unwrap();
        let mut fake = free(title, Reply::Starts);
        assert_eq!(see(&mut fake, title), Some(true));
        fake.set(game.event, TOP);
        assert_eq!(see(&mut fake, title), Some(false));
        for (at, words) in build.signs {
            let mut fake = free(title, Reply::Starts);
            fake.set(at + 12, !words[3]);
            assert_eq!(see(&mut fake, title), None);
        }
        for at in [build.room, build.room + build.image.len() as u32 - 4] {
            let mut fake = free(title, Reply::Starts);
            fake.set(at, 1);
            assert_eq!(see(&mut fake, title), None);
        }
        assert_eq!(see(&mut fake, 1), None);
    }
}

const LEVEL_CAP: [(&str, u32, u32); 8] = [
    ("POKEMON X", 0x0053_BEE0, 0xF4),
    ("POKEMON Y", 0x0053_BEE0, 0xF4),
    ("POKEMON OR", 0x0057_9610, 0xF4),
    ("POKEMON AS", 0x0057_9600, 0xF4),
    ("POKEMON S", 0x0059_57B0, 0x110),
    ("POKEMON M", 0x0059_57B0, 0x110),
    ("POKEMON US", 0x005B_9A00, 0x110),
    ("POKEMON UM", 0x005B_9A00, 0x110),
];

#[test]
fn the_level_cap_of_the_randomizer_and_the_pc_live_together() {
    for (key, at, size) in LEVEL_CAP {
        let title = Game::of(key).unwrap().title;
        let (build, _) = Build::of(title).unwrap();
        let mut fake = free(title, Reply::Starts);
        for at in (at..at + size).step_by(4) {
            fake.set(at, 0xE1A0_0000 | at);
        }
        if let Some(lender) = &build.lender {
            fake.set(lender.site, lender.free);
            assert_eq!(state(&mut fake, title, Fake::has), None);
            fake.set(lender.site, lender.busy);
            let to = lender.site + 8 + ((lender.busy & 0xFF_FFFF) << 2);
            assert_eq!(to, at);
        } else {
            assert!(build.room >= at + size, "{key}");
        }
        for mode in [Reply::Ignores, Reply::Starts] {
            fake.mode = mode;
            let before = fake.words.clone();
            assert_eq!(launch_in(&mut fake, title).is_ok(), mode == Reply::Starts);
            let code = |words: &BTreeMap<u32, u32>| -> Vec<_> {
                let image = build.room..build.room + build.image.len() as u32;
                let kept = |at: &u32| build.lender.is_some() || !image.contains(at);
                let code = words.range(..0x0800_0000);
                code.filter(|(at, _)| kept(at))
                    .map(|(at, word)| (*at, *word))
                    .collect()
            };
            assert!(code(&fake.words) == code(&before), "{key}");
        }
    }
}
