use pklab_coop::partner::Screen;
use pklab_emu::{key, Emulator, Error, Frame};
use pklab_live::live::{Host, Odds, Place, State, Throw};
use pklab_live::maps::SharedBundle;
use pklab_live::order::Wish;
use pklab_live::tracker::Tracker;
use pklab_play::{
    Cartridge, Cheat, Controls, Core, Edit, Event, Game, Guest, Hunt, Keymap, Link, Live, Model,
    Setup, Sight, Speed,
};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

const SIZE: usize = 512;
const CLOCK: usize = 16;
const BUSY: usize = 40;
const SAVED: u32 = key::A;
const PANIC: u32 = key::B;
const STOP: u32 = key::X;
const SLOW: u32 = key::Y;

struct Toy {
    save: Vec<u8>,
    ram: Vec<u8>,
    frames: u32,
    held: u32,
    stopped: bool,
    pixels: Vec<u32>,
    alive: Arc<AtomicUsize>,
    clocked: bool,
    bare: bool,
    dated: Option<Arc<AtomicUsize>>,
    skips: bool,
}

impl Toy {
    fn new(alive: &Arc<AtomicUsize>) -> Self {
        alive.fetch_add(1, Ordering::SeqCst);
        Self {
            save: vec![0; SIZE],
            ram: vec![0; 64],
            frames: 0,
            held: 0,
            stopped: false,
            pixels: vec![0x0011_2233; 4],
            alive: Arc::clone(alive),
            clocked: false,
            bare: false,
            dated: None,
            skips: false,
        }
    }
}

impl Drop for Toy {
    fn drop(&mut self) {
        self.alive.fetch_sub(1, Ordering::SeqCst);
    }
}

impl Emulator for Toy {
    fn run_frame(&mut self, keys: u32) {
        self.frames += 1;
        if let Some(hidden) = &self.dated {
            if std::mem::take(&mut self.skips) {
                hidden.fetch_add(1, Ordering::SeqCst);
                self.pixels.fill(0);
            } else {
                self.pixels.fill(self.frames);
            }
        }
        if keys & SLOW != 0 && self.frames.is_multiple_of(4) {
            std::thread::sleep(Duration::from_millis(40));
        }
        let pressed = keys & !self.held;
        self.held = keys;
        if pressed & SAVED != 0 {
            self.save[0] += 1;
        }
        self.stopped |= pressed & STOP != 0;
        assert!(pressed & PANIC == 0, "panne voulue");
    }

    fn skip_picture(&mut self) {
        self.skips = true;
    }

    fn frame(&self) -> Frame<'_> {
        Frame {
            width: 2,
            height: 2,
            pixels: &self.pixels,
        }
    }

    fn audio_rate(&self) -> u32 {
        32_768
    }

    fn take_audio(&mut self, out: &mut Vec<i16>) {
        out.extend([1000; 1096]);
    }

    fn read(&mut self, address: u32, out: &mut [u8]) {
        for (at, byte) in (address as usize..).zip(out) {
            *byte = self.ram.get(at).copied().unwrap_or(0);
        }
    }

    fn write(&mut self, address: u32, data: &[u8]) {
        for (at, byte) in (address as usize..).zip(data) {
            if let Some(cell) = self.ram.get_mut(at) {
                *cell = *byte;
            }
        }
    }

    fn save_data(&mut self) -> Option<Vec<u8>> {
        let clock = u128::from(self.frames / 60).to_le_bytes();
        let clock = if self.clocked { &clock[..CLOCK] } else { &[] };
        Some([self.save.as_slice(), clock].concat())
    }

    fn load_save_data(&mut self, data: &[u8]) -> Result<(), Error> {
        self.save.copy_from_slice(&data[..SIZE]);
        Ok(())
    }

    fn save_state(&mut self) -> Result<Vec<u8>, Error> {
        Ok([self.save.as_slice(), &self.frames.to_le_bytes()].concat())
    }

    fn load_state(&mut self, data: &[u8]) -> Result<(), Error> {
        let (save, frames) = data
            .split_at_checked(SIZE)
            .ok_or(Error::BadState("court"))?;
        if !self.bare {
            self.save = save.to_vec();
        }
        self.frames = u32::from_le_bytes(frames.try_into().map_err(|_| Error::BadState("court"))?);
        self.stopped = false;
        Ok(())
    }
}

impl Core for Toy {
    fn is_stopped(&self) -> bool {
        self.stopped
    }

    fn is_resting(&self) -> bool {
        self.ram[BUSY] == 0
    }
}

struct Bench {
    folder: tempfile::TempDir,
    cartridge: Cartridge,
    alive: Arc<AtomicUsize>,
    controls: Controls,
}

impl Bench {
    fn new() -> Self {
        let alive = Arc::new(AtomicUsize::new(0));
        let counted = Arc::clone(&alive);
        let bench = Self {
            folder: tempfile::tempdir().unwrap(),
            cartridge: Cartridge::with_core(Model::NintendoDs, move || {
                Ok(Box::new(Toy::new(&counted)))
            }),
            alive,
            controls: Controls::new(Keymap::default()),
        };
        std::fs::write(bench.path(), vec![7; SIZE]).unwrap();
        bench
    }

    fn path(&self) -> PathBuf {
        self.folder.path().join("jeu.sav")
    }

    fn first(&self) -> u8 {
        std::fs::read(self.path()).unwrap()[0]
    }

    fn starts_with(&self, byte: u8) -> bool {
        match std::fs::read(self.path()) {
            Ok(data) => data[0] == byte,
            Err(error) if is_locked(&error) => false,
            Err(error) => panic!("{error}"),
        }
    }

    fn old(&self) -> Option<Vec<u8>> {
        std::fs::read(self.folder.path().join("jeu.sav.avant_shiny4_garde")).ok()
    }

    fn files(&self) -> usize {
        std::fs::read_dir(self.folder.path()).unwrap().count()
    }

    fn start(&self) -> Game {
        let game = Game::start(&self.cartridge, Some(&self.path())).unwrap();
        self.controls.aim(vec![game.keys()]);
        game
    }

    fn press(&self, code: u16) {
        self.controls.key(code, true);
        std::thread::sleep(Duration::from_millis(60));
        self.controls.key(code, false);
        std::thread::sleep(Duration::from_millis(60));
    }

    fn hunt(&self) -> Hunt {
        let hunt = Hunt::start(self.start(), &self.cartridge, 8, None);
        let hunt = hunt.map_err(|(_, error)| error).unwrap();
        self.controls.aim(hunt.keys());
        until(|| !hunt.status().loading);
        hunt
    }
}

fn until(mut done: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(10);
    while !done() {
        assert!(Instant::now() < end, "trop long");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn is_locked(error: &std::io::Error) -> bool {
    const LOCK_VIOLATION: i32 = 33;
    cfg!(windows) && error.raw_os_error() == Some(LOCK_VIOLATION)
}

fn told(game: &Game, count: usize) -> Vec<Event> {
    let mut events = game.events();
    until(|| {
        events.extend(game.events());
        events.len() >= count
    });
    events
}

fn save_byte(link: &Link) -> u8 {
    link.state().unwrap()[0]
}

const KEY_SAVE: u16 = 0x58;
const KEY_PANIC: u16 = 0x5A;
const KEY_STOP: u16 = 0x53;

#[test]
fn a_game_saves_by_itself_then_on_close() {
    let bench = Bench::new();
    let game = bench.start();
    bench.press(KEY_SAVE);
    until(|| bench.starts_with(8));
    assert_eq!(told(&game, 1), [Event::Saved]);
    bench.press(KEY_SAVE);
    game.close().unwrap();
    assert_eq!((bench.first(), bench.files()), (9, 1));
    assert_eq!(bench.alive.load(Ordering::SeqCst), 0);
}

#[test]
fn a_running_cartridge_clock_is_not_a_save() {
    let bench = Bench::new();
    let alive = Arc::clone(&bench.alive);
    let cartridge = Cartridge::with_core(Model::GameBoyAdvance, move || {
        let mut toy = Toy::new(&alive);
        toy.clocked = true;
        Ok(Box::new(toy))
    });
    let game = Game::start(&cartridge, Some(&bench.path())).unwrap();
    bench.controls.aim(vec![game.keys()]);
    game.set_speed(Speed::Times(2));
    let size = || std::fs::metadata(bench.path()).unwrap().len();
    std::thread::sleep(Duration::from_millis(1600));
    assert_eq!((size(), game.events()), (SIZE as u64, vec![]));
    let pressed = Instant::now();
    bench.press(KEY_SAVE);
    until(|| bench.starts_with(8));
    assert!(pressed.elapsed() < Duration::from_secs(3));
    assert_eq!(told(&game, 1), [Event::Saved]);
    let before = std::fs::read(bench.path()).unwrap();
    std::thread::sleep(Duration::from_millis(700));
    game.close().unwrap();
    let after = std::fs::read(bench.path()).unwrap();
    assert_eq!(before[..SIZE], after[..SIZE]);
    assert_ne!(before[SIZE..], after[SIZE..]);
}

#[test]
fn a_save_made_just_before_a_pause_reaches_the_disk() {
    let bench = Bench::new();
    let game = bench.start();
    bench.press(KEY_SAVE);
    game.set_paused(true);
    until(|| bench.starts_with(8));
    let frames = game.stats().frames;
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(game.stats().frames, frames);
    game.set_paused(false);
    until(|| game.stats().frames > frames);
}

#[test]
fn a_panic_keeps_the_save_and_the_program() {
    let bench = Bench::new();
    let game = bench.start();
    bench.press(KEY_SAVE);
    bench.press(KEY_PANIC);
    until(|| game.is_stopped());
    let events = told(&game, 2);
    assert_eq!(bench.first(), 8);
    assert_eq!(events[0], Event::Saved);
    assert!(matches!(&events[1], Event::Stopped(why) if why.contains("panne voulue")));
    assert!(game.state().is_err());
    game.close().unwrap();
    assert_eq!(bench.first(), 8);
    let again = bench.start();
    assert_eq!(save_byte(&again), 8);
}

#[test]
fn a_stopped_console_keeps_the_save_and_restarts_from_a_state() {
    let bench = Bench::new();
    let game = bench.start();
    let state = game.state().unwrap();
    bench.press(KEY_SAVE);
    bench.press(KEY_STOP);
    until(|| game.is_stopped());
    told(&game, 2);
    assert_eq!(bench.first(), 8);
    game.load_state(state).unwrap();
    assert!(!game.is_stopped());
    let copies = game.events();
    let [Event::StateBackup(copy)] = copies.as_slice() else {
        panic!("{copies:?}");
    };
    assert_eq!(std::fs::read(copy).unwrap()[0], 8);
    game.close().unwrap();
    assert_eq!(bench.first(), 7);
}

#[test]
fn an_external_change_is_kept_and_told() {
    let bench = Bench::new();
    let game = bench.start();
    std::fs::write(bench.path(), vec![99; SIZE]).unwrap();
    bench.press(KEY_SAVE);
    until(|| bench.starts_with(8));
    let events = told(&game, 1);
    let [Event::Conflict(copies)] = events.as_slice() else {
        panic!("{events:?}");
    };
    assert_eq!(std::fs::read(&copies[0]).unwrap(), [99; SIZE]);
    std::fs::remove_file(bench.path()).unwrap();
    game.flush().unwrap();
    assert_eq!(game.events(), [Event::Recreated]);
}

#[test]
fn an_impossible_write_gives_the_data_back() {
    let bench = Bench::new();
    let game = bench.start();
    let path = bench.path();
    std::fs::remove_file(&path).unwrap();
    std::fs::create_dir(&path).unwrap();
    bench.press(KEY_SAVE);
    until(|| {
        let events = game.events();
        events
            .iter()
            .any(|event| matches!(event, Event::SaveFailed(_)))
    });
    let lost = game.close().unwrap_err();
    assert_eq!(lost.data.unwrap()[0], 8);
}

#[test]
fn a_bad_game_or_save_never_starts() {
    let bench = Bench::new();
    let refused = |cartridge: &Cartridge, save: &Path| Game::start(cartridge, Some(save)).err();
    let panics = Cartridge::with_core(Model::GameBoy, || panic!("pas de cœur"));
    let error = refused(&panics, &bench.path()).unwrap();
    assert!(error.contains("pas de cœur"), "{error}");
    let folder = bench.folder.path().join("dossier.sav");
    std::fs::create_dir(&folder).unwrap();
    assert!(refused(&bench.cartridge, &folder).is_some());
    assert_eq!(bench.first(), 7);
    assert!(Cartridge::open(Path::new("rien.nds"), Path::new("consoles")).is_err());
    assert!(Cartridge::open(Path::new("rien.3ds"), Path::new("consoles")).is_err());
    assert_eq!(Model::of(Path::new("jeu.3DS")), Ok(Model::Nintendo3Ds));
    assert!(Model::of(Path::new("jeu.zip")).is_err());
}

#[test]
fn speeds_follow_the_console_clock() {
    let bench = Bench::new();
    let game = bench.start();
    let rate = |speed: Speed| {
        game.set_speed(speed);
        std::thread::sleep(Duration::from_millis(50));
        let (from, start) = (game.stats().frames, Instant::now());
        std::thread::sleep(Duration::from_millis(1000));
        (game.stats().frames - from) as f64 / start.elapsed().as_secs_f64()
    };
    let fps = Model::NintendoDs.frames_per_second();
    for times in [1, 2, 10] {
        let found = rate(Speed::Times(times));
        let wanted = fps * f64::from(times);
        assert!((found / wanted - 1.0).abs() < 0.08, "x{times} : {found}");
    }
    assert!(rate(Speed::Unlimited) > fps * 100.0);
}

#[test]
fn the_picture_and_the_sound_are_shared_without_the_core() {
    let bench = Bench::new();
    let game = bench.start();
    until(|| game.image().number > 3);
    let kept = game.image();
    assert_eq!((kept.width, kept.height), (2, 2));
    assert_eq!(kept.pixels, [0xFF11_2233; 4]);
    until(|| game.image().number > kept.number + 5);
    assert!(game.track().buffered() > Duration::from_millis(10));
    game.track().set_muted(true);
    let mut out = [1.0; 64];
    game.track().fill(&mut out, 2, 48_000);
    assert_eq!(out, [0.0; 64]);
}

struct Painter;

impl Guest for Painter {
    fn keys(&mut self, _: &mut dyn Core, keys: u32) -> u32 {
        keys & !SAVED
    }

    fn paint(&mut self, _: &mut dyn Core, _: Sight, screen: &mut Screen) {
        screen.blend(0, 0, [0xAA, 0xBB, 0xCC, 255]);
    }
}

struct Clumsy;

impl Guest for Clumsy {
    fn keys(&mut self, _: &mut dyn Core, _: u32) -> u32 {
        panic!("invité en panne")
    }

    fn paint(&mut self, _: &mut dyn Core, _: Sight, _: &mut Screen) {}
}

#[test]
fn a_guest_paints_in_console_colors_and_may_hold_a_key() {
    let bench = Bench::new();
    let game = bench.start();
    assert!(game.post(|scene| scene.board(Some(Box::new(Painter)))));
    until(|| game.image().pixels.first() == Some(&0xFFCC_BBAA));
    assert_eq!(game.image().pixels.get(1), Some(&0xFF11_2233));
    let saved = save_byte(&game);
    game.keys().hold(SAVED);
    let seen = game.image().number;
    until(|| game.image().number > seen + 5);
    assert_eq!(save_byte(&game), saved);
}

#[test]
fn a_broken_guest_leaves_and_the_game_goes_on() {
    let bench = Bench::new();
    let game = bench.start();
    game.post(|scene| scene.board(Some(Box::new(Clumsy))));
    until(|| {
        let events = game.events();
        events
            .iter()
            .any(|event| matches!(event, Event::Trouble(_)))
    });
    let seen = game.image().number;
    until(|| game.image().number > seen + 5);
    assert!(!game.is_stopped());
}

#[test]
fn a_foreign_quick_state_is_moved_aside() {
    let bench = Bench::new();
    let game = bench.start();
    let path = bench.folder.path().join("etats").join("jeu.ml1");
    game.save_state_file(&path).unwrap();
    game.load_state_file(&path).unwrap();
    std::fs::write(&path, b"MELN ancien").unwrap();
    assert!(game.load_state_file(&path).is_err());
    game.save_state_file(&path).unwrap();
    let files = std::fs::read_dir(path.parent().unwrap()).unwrap().flatten();
    let old = files.filter(|file| std::fs::read(file.path()).unwrap() == b"MELN ancien");
    assert_eq!(old.count(), 1);
    game.load_state_file(&path).unwrap();
}

#[test]
fn a_refused_state_changes_nothing() {
    let bench = Bench::new();
    let game = bench.start();
    assert!(game.load_state(vec![1, 2, 3]).is_err());
    assert_eq!(save_byte(&game), 7);
    game.close().unwrap();
    assert_eq!((bench.first(), bench.files()), (7, 1));
}

#[test]
fn a_hunt_never_writes_the_save_until_a_game_is_kept() {
    let bench = Bench::new();
    let hunt = bench.hunt();
    assert_eq!(bench.alive.load(Ordering::SeqCst), 5);
    bench.press(KEY_SAVE);
    let saves: Vec<u8> = hunt.links().iter().map(save_byte).collect();
    assert_eq!(saves, [8; 4]);
    std::thread::sleep(Duration::from_millis(1500));
    assert_eq!((bench.first(), bench.files()), (7, 1));
    hunt.keep(2).unwrap();
    assert!(hunt.keep(1).is_err());
    let status = hunt.status();
    assert_eq!((status.active, status.kept), (false, Some(2)));
    let kept = hunt.take_kept().unwrap();
    drop(hunt);
    assert_eq!(bench.alive.load(Ordering::SeqCst), 1);
    bench.controls.aim(vec![kept.keys()]);
    until(|| bench.starts_with(8));
    bench.press(KEY_SAVE);
    kept.close().unwrap();
    assert_eq!((bench.first(), bench.files()), (9, 2));
    assert_eq!(bench.old(), Some(vec![7; SIZE]));
}

#[test]
fn every_console_keeps_the_save_and_the_state_of_before_the_hunt() {
    for (model, end) in [
        (Model::GameBoy, "ss1"),
        (Model::GameBoyAdvance, "ss1"),
        (Model::NintendoDs, "ml1"),
        (Model::Nintendo3Ds, "00.cst"),
    ] {
        let mut bench = Bench::new();
        let counted = Arc::clone(&bench.alive);
        bench.cartridge = Cartridge::with_core(model, move || Ok(Box::new(Toy::new(&counted))));
        let state = bench.folder.path().join(format!("jeu.{end}"));
        let copy = bench
            .folder
            .path()
            .join(format!("jeu.{end}.avant_shiny4_garde"));
        std::fs::write(&state, b"ancien").unwrap();
        let hunt = bench.hunt();
        hunt.keep(1).unwrap();
        let kept = hunt.take_kept().unwrap();
        std::thread::sleep(Duration::from_millis(700));
        assert_eq!((bench.old(), copy.exists()), (None, false));
        bench.controls.aim(vec![kept.keys()]);
        for byte in [8, 9] {
            bench.press(KEY_SAVE);
            until(|| bench.starts_with(byte));
            kept.save_state_file(&state).unwrap();
            assert_eq!(bench.old(), Some(vec![7; SIZE]));
            assert_eq!(std::fs::read(&copy).unwrap(), b"ancien");
        }
        kept.close().unwrap();
        assert_eq!(bench.files(), 4);
    }
}

#[test]
fn a_state_whose_backup_fails_is_not_replaced() {
    let bench = Bench::new();
    let state = bench.folder.path().join("jeu.ml1");
    let copy = bench.folder.path().join("jeu.ml1.avant_shiny4_garde");
    let hunt = bench.hunt();
    hunt.keep(0).unwrap();
    let kept = hunt.take_kept().unwrap();
    kept.save_state_file(&state).unwrap();
    assert!(!copy.exists());
    std::fs::write(&state, b"autre").unwrap();
    std::fs::create_dir(&copy).unwrap();
    assert!(kept.save_state_file(&state).is_err());
    assert_eq!(std::fs::read(&state).unwrap(), b"autre");
    std::fs::remove_dir(&copy).unwrap();
    kept.save_state_file(&state).unwrap();
    assert_eq!(std::fs::read(&copy).unwrap(), b"autre");
}

#[test]
fn a_hunt_carries_the_save_that_a_state_leaves_out() {
    let mut bench = Bench::new();
    let counted = Arc::clone(&bench.alive);
    bench.cartridge = Cartridge::with_core(Model::GameBoyAdvance, move || {
        let mut toy = Toy::new(&counted);
        toy.bare = true;
        Ok(Box::new(toy))
    });
    let hunt = bench.hunt();
    hunt.reload();
    until(|| !hunt.status().loading);
    hunt.keep(3).unwrap();
    hunt.take_kept().unwrap().close().unwrap();
    assert_eq!(std::fs::read(bench.path()).unwrap(), vec![7; SIZE]);
    assert_eq!(bench.files(), 1);
}

#[test]
fn a_left_hunt_gives_the_first_game_back_untouched() {
    let bench = Bench::new();
    let hunt = bench.hunt();
    bench.press(KEY_SAVE);
    hunt.set_speed(Speed::Times(5));
    let game = hunt.quit().unwrap();
    assert_eq!(bench.alive.load(Ordering::SeqCst), 1);
    assert_eq!((save_byte(&game), game.speed()), (7, Speed::Times(5)));
    assert!(!game.is_paused());
    let frames = game.stats().frames;
    until(|| game.stats().frames > frames);
    game.close().unwrap();
    assert_eq!((bench.first(), bench.files()), (7, 1));
}

#[test]
fn a_save_changed_outside_during_the_hunt_is_not_lost() {
    let bench = Bench::new();
    let hunt = bench.hunt();
    bench.press(KEY_SAVE);
    std::fs::write(bench.path(), vec![55; SIZE]).unwrap();
    hunt.keep(0).unwrap();
    let kept = hunt.take_kept().unwrap();
    kept.close().unwrap();
    assert_eq!((bench.first(), bench.files()), (8, 3));
    assert_eq!(bench.old(), Some(vec![55; SIZE]));
}

#[test]
fn a_broken_game_in_the_hunt_is_refused_and_the_others_live() {
    let bench = Bench::new();
    let hunt = bench.hunt();
    let only = Controls::new(Keymap::default());
    only.aim(vec![hunt.links()[1].keys()]);
    only.key(KEY_PANIC, true);
    until(|| hunt.links()[1].is_stopped());
    until(|| hunt.status().board.slots[1].dead);
    assert!(hunt.keep(1).is_err());
    assert!(hunt.status().active);
    hunt.keep(3).unwrap();
    hunt.take_kept().unwrap().close().unwrap();
    assert_eq!(bench.first(), 7);
}

#[test]
fn reset_reaches_the_four_games_together_and_only_the_first_is_heard() {
    let bench = Bench::new();
    let hunt = bench.hunt();
    let muted: Vec<bool> = hunt
        .links()
        .iter()
        .map(|link| link.track().is_muted())
        .collect();
    assert_eq!(muted, [false, true, true, true]);
    bench.press(KEY_SAVE);
    hunt.reload();
    until(|| hunt.links().iter().all(|link| save_byte(link) == 7));
    hunt.keep(3).unwrap();
    assert!(!hunt.take_kept().unwrap().track().is_muted());
}

#[test]
fn a_dropped_hunt_closes_everything() {
    let bench = Bench::new();
    drop(bench.hunt());
    assert_eq!(bench.alive.load(Ordering::SeqCst), 0);
    assert_eq!((bench.first(), bench.files()), (7, 1));
}

#[test]
fn a_memory_change_is_all_or_nothing() {
    let bench = Bench::new();
    let game = bench.start();
    let edit = |at, old: u8, new: u8| Edit {
        at,
        old: vec![old],
        new: vec![new],
    };
    assert!(game.swap(vec![edit(1, 0, 5), edit(2, 0, 6)]).unwrap());
    assert_eq!(game.read(0, 4).unwrap(), [0, 5, 6, 0]);
    assert!(!game.swap(vec![edit(3, 0, 9), edit(1, 0, 9)]).unwrap());
    assert_eq!(game.read(0, 4).unwrap(), [0, 5, 6, 0]);
    let outside = SIZE as u32;
    assert!(!game.swap(vec![edit(1, 5, 9), edit(outside, 0, 9)]).unwrap());
    assert_eq!(game.read(0, 4).unwrap(), [0, 5, 6, 0]);
}

#[test]
fn a_careful_change_waits_for_a_console_at_rest() {
    let bench = Bench::new();
    let game = bench.start();
    let edit = |at, old: u8, new: u8| Edit {
        at,
        old: vec![old],
        new: vec![new],
    };
    let busy = BUSY as u32;
    assert!(game.swap(vec![edit(busy, 0, 1)]).unwrap());
    assert!(!game.swap_at_rest(vec![edit(1, 0, 5)]).unwrap());
    assert_eq!(game.read(1, 1).unwrap(), [0]);
    assert!(game.swap(vec![edit(busy, 1, 0)]).unwrap());
    assert!(game.swap_at_rest(vec![edit(1, 0, 5)]).unwrap());
    assert_eq!(game.read(1, 1).unwrap(), [5]);
}

struct Nothing;

impl Host for Nothing {
    fn gen2_map(&mut self, _: &str, _: Place, _: u8) -> Result<Option<SharedBundle>, String> {
        Ok(None)
    }

    fn gen3_map(&mut self, _: &str, _: Place) -> Result<Option<SharedBundle>, String> {
        Ok(None)
    }

    fn odds(&mut self, _: &Throw) -> Result<Odds, String> {
        Err(String::new())
    }

    fn log(&mut self, _: &str) {}
}

#[test]
fn no_action_is_accepted_without_a_known_player() {
    let bench = Bench::new();
    let game = bench.start();
    let state = State::new(Tracker::new(bench.folder.path()));
    let path = bench.folder.path().join("multi_exp.json");
    std::fs::write(&path, "[\"B2\"]").unwrap();
    let live = Live::start(&game, state, Box::new(Nothing), Setup::default(), &path).unwrap();
    let before = game.read(0, 64).unwrap();
    for cheat in [
        Cheat::MasterBall,
        Cheat::RareCandy,
        Cheat::Money,
        Cheat::Repel,
    ] {
        assert!(live.give(cheat).is_err());
    }
    assert!(live.heal().is_err());
    let wish = "0000000000000001,0000000000000002:0000000000000002,0000000000000001";
    assert!(live.reorder(&Wish::parse(wish).unwrap()).is_err());
    assert!(live.toggle_exp_all().is_err());
    assert!(!live.exp_all());
    assert_eq!(game.read(0, 64).unwrap(), before);
    assert_eq!(std::fs::read(&path).unwrap(), b"[\"B2\"]");
}

#[test]
fn a_fast_game_only_draws_the_pictures_it_shows() {
    let bench = Bench::new();
    let alive = Arc::clone(&bench.alive);
    let hidden = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&hidden);
    let cartridge = Cartridge::with_core(Model::NintendoDs, move || {
        let mut toy = Toy::new(&alive);
        toy.dated = Some(Arc::clone(&counted));
        Ok(Box::new(toy))
    });
    let game = Game::start(&cartridge, None).unwrap();
    let look = |time: u64| {
        let end = Instant::now() + Duration::from_millis(time);
        while Instant::now() < end {
            let image = game.image();
            let dated = image.pixels.first().map(|pixel| pixel & 0xFF_FFFF);
            assert!(dated.is_none_or(|dated| u64::from(dated) == image.number & 0xFF_FFFF));
        }
    };
    game.keys().hold(SLOW);
    look(300);
    assert_eq!(hidden.load(Ordering::SeqCst), 0);
    game.keys().hold(0);
    game.set_speed(Speed::Unlimited);
    look(300);
    let (made, skipped) = (game.stats().frames, hidden.load(Ordering::SeqCst) as u64);
    assert!(skipped > made * 9 / 10, "{skipped}/{made}");
    for _ in 0..20 {
        game.set_paused(true);
        std::thread::sleep(Duration::from_millis(40));
        assert_eq!(game.image().number, game.stats().frames);
        game.set_paused(false);
        look(5);
    }
    game.set_speed(Speed::Times(1));
    std::thread::sleep(Duration::from_millis(50));
    let before = hidden.load(Ordering::SeqCst);
    look(300);
    assert_eq!(hidden.load(Ordering::SeqCst), before);
}
