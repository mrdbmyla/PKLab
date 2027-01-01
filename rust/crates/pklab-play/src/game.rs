use crate::cartridge::{Cartridge, Core, Model};
use crate::controls::Keys;
use crate::guest::{Guest, Sight};
use crate::luck::{seed_game_boy, Luck};
use crate::pace::Pacer;
use crate::sound::Track;
use crate::{locked, unix_now};
use pklab_coop::partner::Screen;
use pklab_emu::ctr::{bring_back, take_extra};
use pklab_emu::save_file::{SaveFile, Saved};
use pklab_emu::{key, Emulator, Error, Frame};
use pklab_live::request::{Answer, PC_MISSING};
use pklab_live::{ctr, gen2, gen3, nds};
use pklab_save::file::{create_dated, with_suffix, Pending};
use std::any::Any;
use std::collections::{BTreeSet, VecDeque};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, RecvTimeoutError, Sender, SyncSender};
use std::sync::{mpsc, Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

const REST_WAIT: u32 = 3;
const PAUSED_CHECK: Duration = Duration::from_millis(16);
const SHOW_EVERY: Duration = Duration::from_millis(15);
const ANSWER_WITHIN: Duration = Duration::from_secs(10);
const STOP_WITHIN: Duration = Duration::from_secs(5);
const SAVE_CHECK: Duration = Duration::from_millis(15);
const SECTOR: usize = 512;
const LOUDEST: u32 = 20;
const INTERVALS: usize = 1200;
const GONE: &str = "La partie est fermée";
const HUNT_BACKUP: &str = ".avant_shiny4_garde";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Speed {
    Times(u32),
    Unlimited,
}

impl Speed {
    pub const STEPS: [u32; 6] = [1, 2, 5, 10, 20, 100];

    fn code(self) -> u32 {
        match self {
            Speed::Times(times) => times.max(1),
            Speed::Unlimited => 0,
        }
    }

    fn of(code: u32) -> Self {
        match code {
            0 => Speed::Unlimited,
            times => Speed::Times(times),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    Saved,
    Recreated,
    Conflict(Vec<PathBuf>),
    SaveFailed(String),
    StateBackup(PathBuf),
    Trouble(String),
    Stopped(String),
}

#[derive(Debug, PartialEq, Eq)]
pub struct Lost {
    pub error: String,
    pub data: Option<Vec<u8>>,
}

#[derive(Debug, Default, Clone)]
pub struct Image {
    pub number: u64,
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u32>,
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct Stats {
    pub frames: u64,
    pub intervals: Vec<Duration>,
}

impl Stats {
    pub fn percentile(&self, part: f64) -> Option<Duration> {
        let mut sorted = self.intervals.clone();
        sorted.sort_unstable();
        let last = sorted.len().checked_sub(1)?;
        sorted.get((last as f64 * part).round() as usize).copied()
    }
}

#[derive(Debug, Clone)]
pub(crate) enum Reading {
    Gen2(gen2::Snapshot),
    Gen3(gen3::Snapshot),
}

pub(crate) struct Shared {
    model: Model,
    rom: Option<Arc<Vec<u8>>>,
    title: AtomicU64,
    keys: Arc<Keys>,
    touch: Mutex<Option<(u16, u16)>>,
    image: Mutex<Arc<Image>>,
    track: Arc<Track>,
    events: Mutex<Vec<Event>>,
    intervals: Mutex<VecDeque<Duration>>,
    reading: Mutex<Option<(f64, Reading)>>,
    frames: AtomicU64,
    speed: AtomicU32,
    paused: AtomicBool,
    lid: AtomicBool,
    sleeping: AtomicBool,
    old_state: AtomicBool,
    stopped: AtomicBool,
    closing: AtomicBool,
}

type Job = Box<dyn FnOnce(&mut Cabin) + Send>;

struct Guarded {
    core: Box<dyn Core>,
    save: Option<Vec<u8>>,
    with_clock: bool,
    broken: Option<String>,
}

fn reason(panic: &(dyn Any + Send)) -> String {
    let known = panic.downcast_ref::<String>().map(String::as_str);
    let known = known.or_else(|| panic.downcast_ref::<&str>().copied());
    format!(
        "Le jeu s'est arrêté : {}",
        known.unwrap_or("erreur interne")
    )
}

impl Guarded {
    fn protect<T>(&mut self, work: impl FnOnce(&mut dyn Core) -> T) -> Result<T, String> {
        if let Some(broken) = &self.broken {
            return Err(broken.clone());
        }
        let core = &mut *self.core;
        catch_unwind(AssertUnwindSafe(|| work(core))).map_err(|panic| {
            let reason = reason(&*panic);
            self.broken = Some(reason.clone());
            reason
        })
    }
}

fn pushed(keys: u32) -> (i16, i16) {
    let along = |plus: u32, minus: u32| match (keys & plus != 0, keys & minus != 0) {
        (true, false) => i16::MAX,
        (false, true) => -i16::MAX,
        _ => 0,
    };
    (
        along(key::STICK_RIGHT, key::STICK_LEFT),
        along(key::STICK_UP, key::STICK_DOWN),
    )
}

fn without_stick(keys: u32) -> u32 {
    let sticks = [
        (key::STICK_RIGHT, key::RIGHT),
        (key::STICK_LEFT, key::LEFT),
        (key::STICK_UP, key::UP),
        (key::STICK_DOWN, key::DOWN),
    ];
    let sticks = sticks.iter().filter(|(stick, _)| keys & stick != 0);
    sticks.fold(keys & 0xFFFF, |keys, (_, cross)| keys | cross)
}

fn note_path(save: &Path) -> Option<PathBuf> {
    Some(save.parent()?.with_extension("metadata"))
}

fn card_of(save: &Path) -> Option<&Path> {
    let titles = save.ancestors().nth(5)?;
    titles.parent().filter(|_| titles.ends_with("title"))
}

fn without_clock(data: &[u8]) -> &[u8] {
    let clock = data.len() % SECTOR;
    data.get(..data.len() - clock).unwrap_or(data)
}

impl Guarded {
    fn mark(&self) -> u64 {
        let mut mark = DefaultHasher::new();
        without_clock(self.save.as_deref().unwrap_or_default()).hash(&mut mark);
        mark.finish()
    }
}

impl Emulator for Guarded {
    fn run_frame(&mut self, keys: u32) {
        let _ = self.protect(|core| core.run_frame(keys));
    }

    fn skip_picture(&mut self) {
        self.core.skip_picture();
    }

    fn frame(&self) -> Frame<'_> {
        self.core.frame()
    }

    fn audio_rate(&self) -> u32 {
        self.core.audio_rate()
    }

    fn take_audio(&mut self, out: &mut Vec<i16>) {
        let _ = self.protect(|core| core.take_audio(out));
    }

    fn read(&mut self, address: u32, out: &mut [u8]) {
        let _ = self.protect(|core| core.read(address, out));
    }

    fn write(&mut self, address: u32, data: &[u8]) {
        let _ = self.protect(|core| core.write(address, data));
    }

    fn save_data(&mut self) -> Option<Vec<u8>> {
        let core = &mut *self.core;
        if let Ok(Some(data)) = catch_unwind(AssertUnwindSafe(|| core.save_data())) {
            let known = self.save.as_deref().map(without_clock);
            if self.with_clock || known != Some(without_clock(&data)) {
                self.save = Some(data);
            }
        }
        self.save.clone()
    }

    fn saves_at_once(&self) -> bool {
        self.core.saves_at_once()
    }

    fn load_save_data(&mut self, data: &[u8]) -> Result<(), Error> {
        let done = self.protect(|core| core.load_save_data(data));
        done.unwrap_or(Err(Error::BadState("the console is stopped")))
    }

    fn save_state(&mut self) -> Result<Vec<u8>, Error> {
        let done = self.protect(|core| core.save_state());
        done.unwrap_or(Err(Error::BadState("the console is stopped")))
    }

    fn load_state(&mut self, data: &[u8]) -> Result<(), Error> {
        let done = self.protect(|core| core.load_state(data));
        done.unwrap_or(Err(Error::BadState("the console is stopped")))
    }
}

pub(crate) struct Origin {
    state: Vec<u8>,
    save: Option<Vec<u8>>,
    format: Option<[u8; 16]>,
    outside: Option<PathBuf>,
}

enum Probe {
    None,
    Gen2(gen2::Reader),
    Gen3(gen3::Reader),
}

pub(crate) struct Cabin {
    core: Guarded,
    save: Option<(PathBuf, SaveFile)>,
    save_error: Option<String>,
    save_seen: Option<Instant>,
    save_mark: u64,
    wanted: Vec<SyncSender<Result<Arc<Vec<u8>>, String>>>,
    copy: Arc<Vec<u8>>,
    late: u32,
    probe: Probe,
    luck: Luck,
    shared: Arc<Shared>,
    samples: Vec<i16>,
    spare: Option<Arc<Image>>,
    shown: Option<Instant>,
    hidden: bool,
    started: Option<Instant>,
    guest: Option<Box<dyn Guest>>,
    home: Option<PathBuf>,
}

impl Cabin {
    fn event(&self, event: Event) {
        locked(&self.shared.events).push(event);
    }

    fn is_stopped(&self) -> bool {
        self.shared.stopped.load(Ordering::Relaxed)
    }

    fn halt(&mut self, reason: String) {
        if !self.shared.stopped.swap(true, Ordering::Relaxed) {
            self.shared.track.clear();
            let _ = self.flush();
            self.event(Event::Stopped(reason));
        }
    }

    fn step(&mut self) {
        let now = Instant::now();
        if let Some(before) = self.started.replace(now) {
            let mut intervals = locked(&self.shared.intervals);
            if intervals.len() == INTERVALS {
                intervals.pop_front();
            }
            intervals.push_back(now - before);
        }
        let shared = Arc::clone(&self.shared);
        let keys = shared.keys.for_frame();
        let keys = self.ask_guest(keys);
        let touch = *locked(&shared.touch);
        let lid = shared.lid.load(Ordering::Relaxed);
        let has_stick = shared.model == Model::Nintendo3Ds;
        self.hidden = self.hides(now);
        let hidden = self.hidden;
        let ran = self.core.protect(|core| {
            core.set_touch(touch);
            core.set_lid_closed(lid);
            if hidden {
                core.skip_picture();
            }
            if has_stick {
                let (x, y) = pushed(keys);
                core.set_circle_pad(x, y);
                core.run_frame(keys & 0xFFFF);
            } else {
                core.run_frame(without_stick(keys));
            }
            let troubles = core.take_errors();
            (troubles, core.is_stopped(), core.is_sleeping())
        });
        let ran = ran.map(|(troubles, stopped, sleeping)| {
            for trouble in troubles {
                self.event(Event::Trouble(trouble));
            }
            (stopped, sleeping)
        });
        match ran {
            Ok((false, sleeping)) => shared.sleeping.store(sleeping, Ordering::Relaxed),
            Ok((true, _)) => return self.halt("La console s'est arrêtée".into()),
            Err(reason) => return self.halt(reason),
        }
        shared.frames.fetch_add(1, Ordering::Relaxed);
        self.look();
        self.listen();
        self.show(now);
        self.keep_save();
    }

    fn ask_guest(&mut self, keys: u32) -> u32 {
        let Some(mut guest) = self.guest.take().filter(|_| self.core.broken.is_none()) else {
            return keys;
        };
        let core = &mut *self.core.core;
        let asked = catch_unwind(AssertUnwindSafe(|| guest.keys(core, keys)));
        match asked {
            Ok(keys) => {
                self.guest = Some(guest);
                keys
            }
            Err(panic) => {
                self.event(Event::Trouble(reason(&*panic)));
                keys
            }
        }
    }

    fn paint_guest(&mut self, image: &mut Image) {
        let Some(mut guest) = self.guest.take() else {
            return;
        };
        let sight = locked(&self.shared.reading)
            .as_ref()
            .map(|(_, reading)| Sight::of(reading));
        let core = &mut *self.core.core;
        let mut screen = Screen {
            width: image.width as usize,
            height: image.height as usize,
            pixels: &mut image.pixels,
        };
        let painted = catch_unwind(AssertUnwindSafe(|| {
            guest.paint(core, sight.unwrap_or_default(), &mut screen);
        }));
        match painted {
            Ok(()) => self.guest = Some(guest),
            Err(panic) => self.event(Event::Trouble(reason(&*panic))),
        }
    }

    fn look(&mut self) {
        let (probe, luck) = (&mut self.probe, &mut self.luck);
        let Some(console) = self.core.core.console() else {
            return;
        };
        let now = unix_now();
        let read = catch_unwind(AssertUnwindSafe(|| {
            luck.watch(console);
            match probe {
                Probe::None => None,
                Probe::Gen2(reader) => reader.frame(console, now).map(Reading::Gen2),
                Probe::Gen3(reader) => reader.frame(console, now).map(Reading::Gen3),
            }
        }));
        match read {
            Ok(None) => {}
            Ok(Some(reading)) => *locked(&self.shared.reading) = Some((now, reading)),
            Err(_) => self.probe = Probe::None,
        }
    }

    fn listen(&mut self) {
        let mut samples = std::mem::take(&mut self.samples);
        samples.clear();
        self.core.take_audio(&mut samples);
        let speed = self.shared.speed.load(Ordering::Relaxed);
        if (1..=LOUDEST).contains(&speed) {
            let rate = self.core.audio_rate();
            self.shared.track.push(&samples, rate, speed);
        }
        self.samples = samples;
    }

    fn hides(&self, now: Instant) -> bool {
        self.shared.speed.load(Ordering::Relaxed) != 1
            && !self.shared.paused.load(Ordering::Relaxed)
            && self.guest.is_none()
            && self.shown.is_some_and(|at| now - at < SHOW_EVERY)
    }

    fn show(&mut self, now: Instant) {
        if self.hidden {
            return;
        }
        self.shown = Some(now);
        let spare = self.spare.take().and_then(Arc::into_inner);
        let mut image = spare.unwrap_or_default();
        let model = self.shared.model;
        let drawn = self.core.protect(|core| {
            let frame = core.frame();
            (image.width, image.height) = (frame.width, frame.height);
            image.pixels.clear();
            image.pixels.extend(frame.pixels.iter().map(|pixel| {
                0xFF00_0000
                    | match model {
                        Model::NintendoDs | Model::Nintendo3Ds => pixel & 0xFF_FFFF,
                        _ => pixel.swap_bytes() >> 8,
                    }
            }));
        });
        if drawn.is_ok() {
            self.paint_guest(&mut image);
            image.number = self.shared.frames.load(Ordering::Relaxed);
            let old = std::mem::replace(&mut *locked(&self.shared.image), Arc::new(image));
            self.spare = Some(old);
        }
    }

    fn report(&mut self, saved: Result<Saved, String>) -> Result<(), String> {
        let event = match saved {
            Ok(Saved::Unchanged) => return Ok(()),
            Ok(Saved::Written) => {
                let mark = self.core.mark();
                if std::mem::replace(&mut self.save_mark, mark) == mark {
                    self.save_error = None;
                    return Ok(());
                }
                Event::Saved
            }
            Ok(Saved::Recreated) => Event::Recreated,
            Ok(Saved::Conflict(copies)) => Event::Conflict(copies),
            Err(error) => {
                if self.save_error.as_ref() != Some(&error) {
                    self.save_error = Some(error.clone());
                    self.event(Event::SaveFailed(error.clone()));
                }
                return Err(error);
            }
        };
        self.save_error = None;
        self.save_mark = self.core.mark();
        self.note_format();
        self.bring_back();
        self.event(event);
        Ok(())
    }

    fn take_extra(&mut self) {
        let user = self.core.core.outside();
        let card = self.save.as_ref().and_then(|(path, _)| card_of(path));
        let taken = card.zip(user).map(|(card, user)| take_extra(card, &user));
        if let Some(Err(error)) = taken {
            self.event(Event::Trouble(error.to_string()));
        }
    }

    fn bring_back(&mut self) {
        let from = self.core.core.outside();
        let brought = from.zip(self.home.as_ref());
        if let Some(Err(error)) = brought.map(|(from, home)| bring_back(&from, home)) {
            self.event(Event::Trouble(error.to_string()));
        }
    }

    fn note_format(&mut self) {
        let format = self.core.protect(|core| core.save_format()).ok().flatten();
        let note = self.save.as_ref().and_then(|(path, _)| note_path(path));
        let Some((format, note)) = format.zip(note).filter(|(_, note)| !note.exists()) else {
            return;
        };
        let written = Pending::write(&note, &format).and_then(|pending| pending.replace(&note));
        if let Err(error) = written {
            self.event(Event::Trouble(error.to_string()));
        }
    }

    fn keep_save(&mut self) {
        let now = Instant::now();
        if self.save_seen.is_some_and(|seen| now - seen < SAVE_CHECK) {
            return;
        }
        self.save_seen = Some(now);
        if let Some((_, save)) = &mut self.save {
            let saved = save.after_frame(&mut self.core);
            let _ = self.report(saved);
        }
    }

    fn flush(&mut self) -> Result<(), String> {
        let Some((_, save)) = &mut self.save else {
            return Ok(());
        };
        self.core.with_clock = true;
        let saved = save.flush(&mut self.core);
        self.core.with_clock = false;
        self.report(saved)
    }

    fn serve(&mut self, job: Job) {
        let done = catch_unwind(AssertUnwindSafe(|| job(self)));
        if let Err(panic) = done {
            let reason = reason(&*panic);
            self.core.broken = Some(reason.clone());
            self.halt(reason);
        }
    }

    fn run(&mut self, jobs: &Receiver<Job>) {
        let mut pacer = Pacer::new();
        while !self.shared.closing.load(Ordering::Relaxed) {
            let paused = self.shared.paused.load(Ordering::Relaxed);
            if self.is_stopped() || paused && !self.hidden {
                match jobs.recv_timeout(PAUSED_CHECK) {
                    Ok(job) => {
                        self.serve(job);
                        self.hand_copy();
                    }
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => return,
                }
                self.keep_save();
                self.started = None;
                pacer.restart();
                continue;
            }
            self.step();
            self.hand_copy_at_rest();
            let speed = Speed::of(self.shared.speed.load(Ordering::Relaxed));
            let Speed::Times(times) = speed else {
                jobs.try_iter().for_each(|job| self.serve(job));
                pacer.restart();
                continue;
            };
            let fps = self.shared.model.frames_per_second() * f64::from(times);
            let due = pacer.next(Duration::from_secs_f64(1.0 / fps), Instant::now());
            Pacer::wait(due, || jobs.try_iter().for_each(|job| self.serve(job)));
        }
    }

    pub(crate) fn read(&mut self, address: u32, out: &mut [u8]) -> Result<(), String> {
        self.core.protect(|core| core.read(address, out))
    }

    fn hand_copy_at_rest(&mut self) {
        if self.wanted.is_empty() {
            return;
        }
        if self.late < REST_WAIT && !self.is_resting() {
            self.late += 1;
            return;
        }
        self.hand_copy();
    }

    fn hand_copy(&mut self) {
        self.late = 0;
        if self.wanted.is_empty() {
            return;
        }
        let mut copy = std::mem::take(&mut self.copy);
        if Arc::get_mut(&mut copy).is_none() {
            copy = Arc::default();
        }
        let ram = Arc::make_mut(&mut copy);
        ram.resize(nds::SIZE, 0);
        let done = self.read(nds::BASE, ram);
        self.copy = copy;
        for wanted in self.wanted.drain(..) {
            let _ = wanted.send(done.clone().map(|()| Arc::clone(&self.copy)));
        }
    }

    pub(crate) fn spans(&mut self, spans: &[(u32, usize)]) -> Result<Vec<Option<Vec<u8>>>, String> {
        self.core.protect(|core| {
            let read = |&(address, size): &(u32, usize)| {
                core.is_mapped(address, size).then(|| {
                    let mut out = vec![0; size];
                    core.read(address, &mut out);
                    out
                })
            };
            spans.iter().map(read).collect()
        })
    }

    pub(crate) fn poke(&mut self, address: u32, data: Vec<u8>) -> Result<(), String> {
        self.core.protect(|core| core.write(address, &data))
    }

    fn is_resting(&self) -> bool {
        self.core.broken.is_some() || self.core.core.is_resting()
    }

    pub(crate) fn open_pc(&mut self) -> Result<(), String> {
        let rom = self.shared.rom.clone().ok_or(PC_MISSING)?;
        let opened = self
            .core
            .protect(|core| nds::pc::open(core, &rom, |core| core.is_resting()))?;
        opened.map_err(str::to_owned)
    }

    pub(crate) fn pc_ctr(&mut self) -> Option<bool> {
        let title = self.core.core.title()?;
        let state = |core: &mut dyn Core| {
            ctr::pc::state(core, title, |core, at, size| core.is_mapped(at, size))
        };
        self.core.protect(state).ok()?
    }

    pub(crate) fn open_pc_ctr(&mut self) -> Result<(), String> {
        let title = self.core.core.title().ok_or(PC_MISSING)?;
        let open = |core: &mut dyn Core| {
            ctr::pc::open(core, title, |core, at, size| core.is_mapped(at, size))
        };
        self.core.protect(open)?.map_err(str::to_owned)
    }

    pub(crate) fn swap_at_rest(&mut self, edits: &[Edit]) -> Result<bool, String> {
        Ok(self.is_resting() && self.swap(edits)?)
    }

    pub(crate) fn swap(&mut self, edits: &[Edit]) -> Result<bool, String> {
        self.core.protect(|core| {
            let same = edits.iter().all(|edit| {
                let mut found = vec![0; edit.old.len()];
                core.read(edit.at, &mut found);
                found == edit.old
            });
            if !same {
                return false;
            }
            let failed = edits.iter().position(|edit| {
                core.write(edit.at, &edit.new);
                let mut found = vec![0; edit.new.len()];
                core.read(edit.at, &mut found);
                found != edit.new
            });
            if let Some(last) = failed {
                let done = edits.iter().take(last + 1).rev();
                done.for_each(|edit| core.write(edit.at, &edit.old));
            }
            failed.is_none()
        })
    }

    pub(crate) fn request(&mut self, text: &str) -> Answer {
        let (probe, now) = (&mut self.probe, unix_now());
        self.core.protect(|core| {
            let console = core.console();
            match (probe, console) {
                (Probe::Gen2(reader), Some(console)) => reader.request(console, text),
                (Probe::Gen3(reader), Some(console)) => reader.request(console, text, now),
                _ => Err("jeu non pris en charge".into()),
            }
        })?
    }

    pub(crate) fn faint_handheld(&mut self, ids: &BTreeSet<String>) -> Option<BTreeSet<String>> {
        let probe = &mut self.probe;
        self.core
            .protect(|core| {
                let console = core.console()?;
                match probe {
                    Probe::Gen2(reader) => reader.faint_party(console, ids).ok(),
                    Probe::Gen3(reader) => reader.faint_party(console, ids, unix_now()).ok(),
                    _ => None,
                }
            })
            .ok()
            .flatten()
    }

    pub(crate) fn seed(&mut self, seed: u32) -> Result<(), String> {
        let (luck, model) = (&mut self.luck, self.shared.model);
        self.core.protect(|core| {
            let console = core.console().ok_or("hasard inconnu")?;
            match model {
                Model::GameBoy => seed_game_boy(console, seed),
                _ => luck.seed_advance(console, seed),
            }
        })?
    }

    pub(crate) fn load_state(&mut self, state: &[u8]) -> Result<(), String> {
        let before = self.save.as_ref().and_then(|_| self.core.save_data());
        if self.save.is_some() && before.is_none() {
            return Err("sauvegarde indisponible avant le chargement de l’état".into());
        }
        let prefix = self
            .save
            .as_ref()
            .map(|(path, _)| with_suffix(&path.with_extension(""), ".avant-etat-"));
        let backup = backup_before_load(
            before.as_deref(),
            |before| {
                let prefix = prefix.as_ref().ok_or("dossier de sauvegarde introuvable")?;
                create_dated(prefix, ".sav", before, None).map_err(|error| error.to_string())
            },
            || {
                self.core
                    .load_state(state)
                    .map_err(|error| error.to_string())
            },
        )?;
        locked(&self.shared.reading).take();
        self.shared.track.clear();
        self.shared.stopped.store(false, Ordering::Relaxed);
        if let Some(before) = before {
            if self.core.save_data().as_ref() != Some(&before) {
                if let Some(backup) = backup {
                    self.event(Event::StateBackup(backup));
                }
            } else if let Some(backup) = backup {
                let _ = std::fs::remove_file(backup);
            }
        }
        Ok(())
    }

    pub(crate) fn origin(&mut self) -> Result<Origin, String> {
        let state = self.core.save_state().map_err(|error| error.to_string())?;
        let save = self.core.save_data();
        let more = |core: &mut dyn Core| (core.save_format(), core.outside());
        let (format, outside) = self.core.protect(more)?;
        Ok(Origin {
            state,
            save,
            format,
            outside,
        })
    }

    fn join(&mut self, origin: &Origin) -> Result<(), String> {
        if let Some(outside) = &origin.outside {
            let copied = self.core.protect(|core| core.copy_outside(outside))?;
            copied.map_err(|error| error.to_string())?;
        }
        self.go_back(origin)
    }

    pub(crate) fn go_back(&mut self, origin: &Origin) -> Result<(), String> {
        let adopted = self.core.protect(|core| {
            core.wipe_save()?;
            core.adopt_save(true, origin.format)
        })?;
        adopted.map_err(|error| error.to_string())?;
        if let Some(save) = &origin.save {
            let _ = self.core.load_save_data(save);
        }
        self.load_state(&origin.state)?;
        let Some(save) = &origin.save else {
            return Ok(());
        };
        let same = |found: Option<Vec<u8>>| {
            found.is_some_and(|found| without_clock(&found) == without_clock(save))
        };
        if same(self.core.save_data()) {
            return Ok(());
        }
        let loaded = self.core.load_save_data(save);
        loaded.map_err(|error| error.to_string())?;
        if !same(self.core.save_data()) {
            return Err("La sauvegarde n'a pas pu être reprise".into());
        }
        Ok(())
    }

    fn finish(&mut self) -> Result<(), Lost> {
        self.bring_back();
        self.flush().map_err(|error| Lost {
            error,
            data: self.core.save_data(),
        })
    }
}

pub struct Scene<'a>(&'a mut Cabin);

impl Scene<'_> {
    pub fn model(&self) -> Model {
        self.0.shared.model
    }

    pub fn read(&mut self, address: u32, length: usize) -> Option<Vec<u8>> {
        let mut out = vec![0; length];
        self.0.read(address, &mut out).ok().map(|()| out)
    }

    pub fn write(&mut self, address: u32, data: &[u8]) -> bool {
        self.0.poke(address, data.to_vec()).is_ok()
    }

    pub fn request(&mut self, text: &str) -> Option<String> {
        self.0.request(text).ok()
    }

    pub fn board(&mut self, guest: Option<Box<dyn Guest>>) {
        self.0.guest = guest;
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edit {
    pub at: u32,
    pub old: Vec<u8>,
    pub new: Vec<u8>,
}

#[derive(Clone)]
pub struct Link {
    jobs: Sender<Job>,
    shared: Arc<Shared>,
}

impl Link {
    pub(crate) fn call<T: Send + 'static>(
        &self,
        work: impl FnOnce(&mut Cabin) -> T + Send + 'static,
    ) -> Result<T, String> {
        let (tell, answer) = sync_channel(1);
        let job: Job = Box::new(move |cabin| {
            let _ = tell.send(work(cabin));
        });
        self.jobs.send(job).map_err(|_| GONE)?;
        let answer = answer.recv_timeout(ANSWER_WITHIN);
        answer.map_err(|_| GONE.to_string())
    }

    pub fn post(&self, work: impl FnOnce(&mut Scene) + Send + 'static) -> bool {
        let job: Job = Box::new(move |cabin| work(&mut Scene(cabin)));
        self.jobs.send(job).is_ok()
    }

    pub(crate) fn copy(&self) -> Result<Arc<Vec<u8>>, String> {
        let (tell, answer) = sync_channel(1);
        let job: Job = Box::new(move |cabin| cabin.wanted.push(tell));
        self.jobs.send(job).map_err(|_| GONE)?;
        answer.recv_timeout(ANSWER_WITHIN).map_err(|_| GONE)?
    }

    pub(crate) fn rom(&self) -> Option<&Arc<Vec<u8>>> {
        self.shared.rom.as_ref()
    }

    pub(crate) fn reading(&self) -> Option<(f64, Reading)> {
        locked(&self.shared.reading).clone()
    }

    pub fn is(&self, other: &Link) -> bool {
        Arc::ptr_eq(&self.shared, &other.shared)
    }

    pub fn title(&self) -> Option<u64> {
        let title = self.shared.title.load(Ordering::Relaxed);
        (title != 0).then_some(title)
    }

    pub fn model(&self) -> Model {
        self.shared.model
    }

    pub fn keys(&self) -> Arc<Keys> {
        Arc::clone(&self.shared.keys)
    }

    pub fn track(&self) -> Arc<Track> {
        Arc::clone(&self.shared.track)
    }

    pub fn image(&self) -> Arc<Image> {
        Arc::clone(&locked(&self.shared.image))
    }

    pub fn set_touch(&self, point: Option<(u16, u16)>) {
        *locked(&self.shared.touch) = point;
    }

    pub fn set_speed(&self, speed: Speed) {
        self.shared.speed.store(speed.code(), Ordering::Relaxed);
        locked(&self.shared.intervals).clear();
        self.shared.track.clear();
    }

    pub fn speed(&self) -> Speed {
        Speed::of(self.shared.speed.load(Ordering::Relaxed))
    }

    pub fn set_paused(&self, paused: bool) {
        self.shared.paused.store(paused, Ordering::Relaxed);
    }

    pub fn is_paused(&self) -> bool {
        self.shared.paused.load(Ordering::Relaxed)
    }

    pub fn set_lid_closed(&self, closed: bool) {
        self.shared.lid.store(closed, Ordering::Relaxed);
    }

    pub fn is_sleeping(&self) -> bool {
        self.shared.sleeping.load(Ordering::Relaxed)
    }

    pub fn is_stopped(&self) -> bool {
        self.shared.stopped.load(Ordering::Relaxed) || self.shared.closing.load(Ordering::Relaxed)
    }

    pub fn stats(&self) -> Stats {
        Stats {
            frames: self.shared.frames.load(Ordering::Relaxed),
            intervals: locked(&self.shared.intervals).iter().copied().collect(),
        }
    }

    pub fn events(&self) -> Vec<Event> {
        std::mem::take(&mut *locked(&self.shared.events))
    }

    pub fn read(&self, address: u32, length: usize) -> Result<Vec<u8>, String> {
        self.call(move |cabin| {
            let mut out = vec![0; length];
            cabin.read(address, &mut out).map(|()| out)
        })?
    }

    pub fn swap_at_rest(&self, edits: Vec<Edit>) -> Result<bool, String> {
        self.call(move |cabin| cabin.swap_at_rest(&edits))?
    }

    pub fn swap(&self, edits: Vec<Edit>) -> Result<bool, String> {
        self.call(move |cabin| cabin.swap(&edits))?
    }

    pub(crate) fn put_events(&self, events: Vec<Event>) {
        locked(&self.shared.events).extend(events);
    }

    pub fn state(&self) -> Result<Vec<u8>, String> {
        self.call(|cabin| cabin.core.save_state())?
            .map_err(|error| error.to_string())
    }

    pub fn load_state(&self, state: Vec<u8>) -> Result<(), String> {
        self.call(move |cabin| cabin.load_state(&state))?
    }

    pub fn save_state_file(&self, path: &Path) -> Result<(), String> {
        let shown = |error: std::io::Error| error.to_string();
        let state = self.state()?;
        if self.model() == Model::NintendoDs {
            let foreign = std::fs::File::open(path).is_ok_and(|mut file| {
                let mut head = [0; 4];
                std::io::Read::read_exact(&mut file, &mut head).is_ok() && &head == b"MELN"
            });
            if foreign {
                let old = std::fs::read(path).map_err(shown)?;
                let prefix = with_suffix(&path.with_extension(""), ".melonds-");
                create_dated(&prefix, ".ml1", &old, None).map_err(|error| error.to_string())?;
            }
        }
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder).map_err(shown)?;
        }
        let pending = Pending::write(path, &state).map_err(shown)?;
        if self.shared.old_state.load(Ordering::Relaxed) && path.is_file() {
            let old = std::fs::read(path).map_err(shown)?;
            let backup = with_suffix(path, HUNT_BACKUP);
            let copy = Pending::write(&backup, &old).map_err(shown)?;
            copy.replace(&backup).map_err(shown)?;
            self.shared.old_state.store(false, Ordering::Relaxed);
        }
        pending.replace(path).map_err(shown)
    }

    pub fn load_state_file(&self, path: &Path) -> Result<(), String> {
        self.load_state(std::fs::read(path).map_err(|error| error.to_string())?)
    }
}

pub struct Game {
    link: Link,
    thread: Option<JoinHandle<Result<(), Lost>>>,
}

impl std::ops::Deref for Game {
    type Target = Link;

    fn deref(&self) -> &Link {
        &self.link
    }
}

fn prepare(
    cartridge: &Cartridge,
    save: Option<&Path>,
    origin: Option<&Origin>,
    shared: &Arc<Shared>,
) -> Result<Cabin, String> {
    let build = catch_unwind(AssertUnwindSafe(|| cartridge.build()));
    let mut core = Guarded {
        core: build.map_err(|panic| reason(&*panic))??,
        save: None,
        with_clock: false,
        broken: None,
    };
    let title = core.core.title().unwrap_or(0);
    shared.title.store(title, Ordering::Relaxed);
    let exists = save.is_some_and(Path::is_file);
    let note = save.filter(|_| exists).and_then(note_path);
    let note = note.and_then(|note| std::fs::read(note).ok()?.try_into().ok());
    if origin.is_none() {
        let adopted = core.protect(|core| core.adopt_save(exists, note))?;
        adopted.map_err(|error| error.to_string())?;
    }
    let save = match save {
        Some(path) => Some((path.to_owned(), SaveFile::open(path, &mut core)?)),
        None => None,
    };
    let probe = match cartridge.model {
        Model::GameBoy => Probe::Gen2(gen2::Reader::default()),
        Model::GameBoyAdvance => Probe::Gen3(gen3::Reader::default()),
        _ => Probe::None,
    };
    let mut cabin = Cabin {
        core,
        save,
        save_error: None,
        save_seen: None,
        save_mark: 0,
        wanted: vec![],
        copy: Arc::default(),
        late: 0,
        probe,
        luck: Luck::default(),
        shared: Arc::clone(shared),
        samples: vec![],
        spare: None,
        shown: None,
        hidden: false,
        started: None,
        guest: None,
        home: None,
    };
    cabin.save_mark = cabin.core.mark();
    if let Some(origin) = origin {
        cabin.join(origin)?;
    } else {
        cabin.take_extra();
    }
    Ok(cabin)
}

impl Game {
    pub fn start(cartridge: &Cartridge, save: Option<&Path>) -> Result<Self, String> {
        Self::launch(cartridge, save, None, false)
    }

    pub(crate) fn launch(
        cartridge: &Cartridge,
        save: Option<&Path>,
        origin: Option<Arc<Origin>>,
        paused: bool,
    ) -> Result<Self, String> {
        let shared = Arc::new(Shared {
            model: cartridge.model,
            rom: cartridge.rom.clone(),
            title: AtomicU64::new(0),
            keys: Arc::default(),
            touch: Mutex::default(),
            image: Mutex::default(),
            track: Arc::default(),
            events: Mutex::default(),
            intervals: Mutex::default(),
            reading: Mutex::default(),
            frames: AtomicU64::new(0),
            speed: AtomicU32::new(1),
            paused: AtomicBool::new(paused),
            lid: AtomicBool::new(false),
            sleeping: AtomicBool::new(false),
            old_state: AtomicBool::new(false),
            stopped: AtomicBool::new(false),
            closing: AtomicBool::new(false),
        });
        let (jobs, received) = mpsc::channel();
        let (tell, ready) = sync_channel(1);
        let (cartridge, save) = (cartridge.clone(), save.map(Path::to_owned));
        let inside = Arc::clone(&shared);
        let work = move || {
            let mut cabin = match prepare(&cartridge, save.as_deref(), origin.as_deref(), &inside) {
                Ok(cabin) => cabin,
                Err(error) => {
                    let _ = tell.send(Err(error));
                    return Ok(());
                }
            };
            let _ = tell.send(Ok(()));
            let ran = catch_unwind(AssertUnwindSafe(|| cabin.run(&received)));
            if let Err(panic) = ran {
                cabin.core.broken = Some(reason(&*panic));
            }
            let end = cabin.finish();
            let _ = catch_unwind(AssertUnwindSafe(|| drop(cabin)));
            end
        };
        let thread = std::thread::Builder::new()
            .name("pklab-game".into())
            .stack_size(8 << 20)
            .spawn(work)
            .map_err(|error| error.to_string())?;
        let mut game = Self {
            link: Link { jobs, shared },
            thread: Some(thread),
        };
        match ready.recv() {
            Ok(Ok(())) => Ok(game),
            Ok(Err(error)) => {
                game.thread = None;
                Err(error)
            }
            Err(_) => Err(GONE.into()),
        }
    }

    pub fn link(&self) -> &Link {
        &self.link
    }

    pub fn flush(&self) -> Result<(), String> {
        self.call(Cabin::flush)?
    }

    pub(crate) fn give_save(&self, chosen: &Game) -> Result<(), String> {
        let held = Arc::new(Mutex::new(None));
        let taken = Arc::clone(&held);
        let home = self.call(move |cabin| {
            if let Some((path, save)) = &mut cabin.save {
                save.back_up_first(with_suffix(path, HUNT_BACKUP));
            }
            let _ = cabin.flush();
            *locked(&taken) = cabin.save.take();
            cabin.core.core.outside()
        })?;
        let given = Arc::clone(&held);
        let done = chosen.call(move |cabin| {
            cabin.save = locked(&given).take();
            cabin.home = home;
        });
        done.inspect_err(|_| {
            let _ = self.call(move |cabin| {
                if let Some(save) = locked(&held).take() {
                    cabin.save = Some(save);
                }
            });
        })?;
        chosen.shared.old_state.store(true, Ordering::Relaxed);
        Ok(())
    }

    fn shut(&mut self) -> Result<(), Lost> {
        let Some(thread) = self.thread.take() else {
            return Ok(());
        };
        self.link.shared.closing.store(true, Ordering::Relaxed);
        let _ = self.link.jobs.send(Box::new(|_| {}));
        let limit = Instant::now() + STOP_WITHIN;
        while !thread.is_finished() {
            if Instant::now() > limit {
                return Err(Lost {
                    error: "Le jeu ne répond plus".into(),
                    data: None,
                });
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        thread.join().unwrap_or_else(|panic| {
            Err(Lost {
                error: reason(&*panic),
                data: None,
            })
        })
    }

    pub fn close(mut self) -> Result<(), Lost> {
        self.shut()
    }
}

fn backup_before_load(
    before: Option<&[u8]>,
    backup: impl FnOnce(&[u8]) -> Result<PathBuf, String>,
    load: impl FnOnce() -> Result<(), String>,
) -> Result<Option<PathBuf>, String> {
    let copy = before.map(backup).transpose()?;
    if let Err(error) = load() {
        if let Some(copy) = &copy {
            let _ = std::fs::remove_file(copy);
        }
        return Err(error);
    }
    Ok(copy)
}

impl Drop for Game {
    fn drop(&mut self) {
        let _ = self.shut();
    }
}

#[cfg(test)]
mod state_backup_tests {
    use super::*;

    #[test]
    fn a_failed_before_image_stops_state_loading() {
        let loaded = std::cell::Cell::new(false);
        let result = backup_before_load(
            Some(&[1, 2, 3]),
            |_| Err("disk full".to_string()),
            || {
                loaded.set(true);
                Ok(())
            },
        );
        assert_eq!(result, Err("disk full".into()));
        assert!(!loaded.get());
    }

    #[test]
    fn the_before_image_is_written_before_loading_the_state() {
        let order = std::cell::RefCell::new(Vec::new());
        let result = backup_before_load(
            Some(&[1, 2, 3]),
            |_| {
                order.borrow_mut().push("backup");
                Ok(PathBuf::from("before.sav"))
            },
            || {
                order.borrow_mut().push("load");
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(result, Some(PathBuf::from("before.sav")));
        assert_eq!(*order.borrow(), ["backup", "load"]);
    }
}
