pub mod ctr;

use crate::cartridge::{Cartridge, Model};
use crate::controls::Keys;
use crate::game::{Cabin, Game, Link, Origin, Reading, Speed};
use crate::live::{Draft, FRESH};
use crate::luck::{confirm, follows};
use crate::{locked, unix_now};
use pklab_live::engine::species_name;
use pklab_live::gen2;
use pklab_live::gen3;
use pklab_live::json::dumps;
use pklab_live::mon::Mon;
use pklab_live::nds;
use pklab_save::file::{random_word, Pending};
use serde_json::{json, Map, Value};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

pub const GAMES: usize = 4;
const EVERY: Duration = Duration::from_millis(250);
const CONFIRM: f64 = 0.8;
const RELOAD_AFTER: Duration = Duration::from_millis(400);
const SEARCH_EVERY: Duration = Duration::from_secs(1);
const SEARCH_FOR: Duration = Duration::from_secs(900);
const LOCATE_AGAIN: f64 = 1.0;
const TITLE_CODE: usize = 0x3F_FE0C;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Seen {
    pub species: u16,
    pub name: String,
    pub level: Option<u8>,
    pub shiny: bool,
    pub id: Option<u32>,
}

impl Seen {
    fn of(mon: &Mon) -> Self {
        let spread = |mon: &Mon| {
            let genes = mon.genes?.spread();
            let [atk, def, spe, spa] = [genes.atk, genes.def, genes.spe, genes.spa].map(u32::from);
            Some(u32::from(mon.species) << 16 | atk << 12 | def << 8 | spe << 4 | spa)
        };
        Self {
            species: mon.species,
            name: species_name(mon.species).unwrap_or_default().into(),
            level: mon.level,
            shiny: mon.shiny,
            id: mon.pid.or_else(|| spread(mon)),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Look {
    pub party: Vec<Seen>,
    pub foes: Vec<Seen>,
    pub ready: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Slot {
    pub ready: bool,
    pub dead: bool,
    pub shiny: bool,
    pub shiny_at: Option<f64>,
    pub show: Vec<Seen>,
    base: Option<Vec<Option<u32>>>,
    key: Vec<(Option<u32>, u16)>,
    since: f64,
}

impl Slot {
    fn update(&mut self, look: Look, dead: bool, now: f64) {
        let ids = || look.party.iter().map(|mon| mon.id);
        if self.base.is_none() && look.ready && !look.party.is_empty() {
            self.base = Some(ids().collect());
        }
        let base = self.base.as_deref().unwrap_or_default();
        let new = look.party.iter().filter(|mon| !base.contains(&mon.id));
        let show = if look.foes.is_empty() {
            new.cloned().collect()
        } else {
            look.foes
        };
        let shiny = show.iter().filter(|mon| mon.shiny);
        let mut key: Vec<_> = shiny.map(|mon| (mon.id, mon.species)).collect();
        key.sort_unstable();
        if key != self.key {
            self.key = key;
            self.since = now;
        }
        self.shiny = !self.key.is_empty() && now - self.since >= CONFIRM;
        self.shiny_at = self.shiny_at.filter(|_| self.shiny);
        if self.shiny {
            self.shiny_at.get_or_insert(now);
        }
        (self.ready, self.dead, self.show) = (look.ready, dead, show);
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Board {
    pub slots: [Slot; GAMES],
    pub found: Option<usize>,
}

impl Board {
    pub fn update(&mut self, index: usize, look: Look, dead: bool, now: f64) {
        if let Some(slot) = self.slots.get_mut(index) {
            slot.update(look, dead, now);
        }
        let held = |index: &usize| {
            let slot = self.slots.get(*index);
            slot.is_some_and(|slot| slot.shiny_at.is_some())
        };
        self.found = self
            .found
            .filter(held)
            .or_else(|| (0..GAMES).find(|index| held(index)));
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Status {
    pub active: bool,
    pub loading: bool,
    pub kept: Option<usize>,
    pub board: Board,
}

struct Table {
    primary: Game,
    games: Vec<Game>,
}

struct Room {
    links: Vec<Link>,
    table: Mutex<Option<Table>>,
    board: Mutex<Board>,
    origin: Arc<Origin>,
    luck: Mutex<Option<PathBuf>>,
    threshold: AtomicU32,
    keep_found: AtomicBool,
    stop: AtomicBool,
    loading: AtomicBool,
    reload: AtomicBool,
    kept: Mutex<Option<(usize, Option<Game>)>>,
    notes: Mutex<Vec<String>>,
}

#[derive(Default)]
struct Watcher {
    reader: Option<nds::Reader>,
    retry: f64,
    ctr: ctr::Watcher,
}

impl Watcher {
    fn look_ds(&mut self, link: &Link, threshold: u32) -> Look {
        let now = unix_now();
        if self.reader.is_none() && now < self.retry {
            return Look::default();
        }
        let Ok(draft) = Draft::take(link) else {
            return Look::default();
        };
        let ram = draft.ram.as_slice();
        if self.reader.is_none() {
            self.retry = now + LOCATE_AGAIN;
            let game = nds::Game::detect(ram);
            self.reader = game.and_then(|game| nds::Reader::locate(ram, game, threshold));
        }
        let Some(reader) = &mut self.reader else {
            return Look::default();
        };
        reader.shiny_threshold = threshold;
        let Some(found) = reader.snapshot(ram, &mut Arc::default, now) else {
            self.reader = None;
            return Look::default();
        };
        Look {
            party: found.party.iter().map(Seen::of).collect(),
            foes: found.foes.iter().map(Seen::of).collect(),
            ready: true,
        }
    }

    fn look(&mut self, link: &Link, threshold: u32) -> Look {
        if link.model() == Model::NintendoDs {
            return self.look_ds(link, threshold);
        }
        if link.model() == Model::Nintendo3Ds {
            return self.ctr.look(link);
        }
        let reading = link.reading();
        let Some((_, reading)) = reading.filter(|(at, _)| unix_now() - at <= FRESH) else {
            return Look::default();
        };
        let (party, foes): (Vec<Seen>, Vec<Seen>) = match reading {
            Reading::Gen2(snapshot) => {
                let seen = |mons: &[gen2::RawMon]| {
                    let mons = mons.iter().map(gen2::finalize);
                    mons.map(|mon| Seen::of(&mon)).collect()
                };
                let field = snapshot.0.as_ref();
                field.map_or_else(Default::default, |field| {
                    (seen(&field.player), seen(&field.enemy))
                })
            }
            Reading::Gen3(snapshot) => {
                let seen = |mons: &[gen3::Shown]| {
                    let mons = mons.iter().map(|mon| gen3::finalize(mon, threshold));
                    mons.map(|mon| Seen::of(&mon)).collect()
                };
                (seen(&snapshot.player), seen(&snapshot.enemy))
            }
        };
        Look {
            ready: !party.is_empty(),
            party,
            foes,
        }
    }
}

fn seeds() -> [u64; GAMES] {
    let mut seeds = [0; GAMES];
    for i in 0..GAMES {
        let next = loop {
            let word = random_word();
            let fresh = seeds
                .iter()
                .all(|known: &u64| *known as u16 != word as u16 && *known as u32 != word as u32);
            if word as u32 != 0 && fresh {
                break word | 1 << 63;
            }
        };
        if let Some(seed) = seeds.get_mut(i) {
            *seed = next;
        }
    }
    seeds
}

struct Generator {
    name: String,
    wide: bool,
    at: Option<usize>,
    before: Option<Arc<Vec<u8>>>,
    likely: Vec<usize>,
    started: Instant,
    last: Option<Instant>,
}

impl Room {
    fn note(&self, text: String) {
        locked(&self.notes).push(format!("[Shiny x4] {text}"));
    }

    fn is_stopping(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

    fn nap(&self, time: Duration) {
        let end = Instant::now() + time;
        while !self.is_stopping() && !self.reload.load(Ordering::Relaxed) && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn seed_all(&self, step: &str) {
        for ((i, link), seed) in self.links.iter().enumerate().zip(seeds()) {
            let done = link.call(move |cabin| cabin.seed(seed as u32));
            if let Err(error) = done.and_then(|done| done) {
                self.note(format!(
                    "{step} sans effet dans la partie {} : {error}",
                    i + 1
                ));
            }
        }
    }

    fn seed_ds(&self, generator: &Generator) {
        let Some(at) = generator.at else {
            return;
        };
        let size = if generator.wide { 8 } else { 4 };
        for (link, seed) in self.links.iter().zip(seeds()) {
            let raw = seed.to_le_bytes().into_iter().take(size).collect();
            let _ = link.call(move |cabin| cabin.poke(nds::BASE + at as u32, raw));
        }
        self.note("hasard différent dans les 4 parties".into());
    }

    fn seed_ctr(&self) {
        self.links.iter().for_each(|link| link.set_paused(false));
        for (i, link) in self.links.iter().enumerate() {
            if !ctr::reseed(link) {
                self.note(format!(
                    "hasard Azahar introuvable dans la fenêtre {}",
                    i + 1
                ));
            }
        }
    }

    fn is_3ds(&self) -> bool {
        let first = self.links.first();
        first.is_some_and(|link| link.model() == Model::Nintendo3Ds)
    }

    fn load_all(&self, generator: &mut Option<Generator>, watchers: &mut [Watcher]) {
        self.loading.store(true, Ordering::Relaxed);
        self.reload.store(false, Ordering::Relaxed);
        for (i, link) in self.links.iter().enumerate() {
            let origin = Arc::clone(&self.origin);
            let loaded = link.call(move |cabin| cabin.go_back(&origin));
            if let Err(error) = loaded.and_then(|done| done) {
                self.note(format!("état refusé dans la partie {} : {error}", i + 1));
            }
        }
        watchers.fill_with(Watcher::default);
        match generator {
            Some(generator) => {
                generator.before = None;
                self.seed_ds(generator);
            }
            None if self.is_3ds() => self.seed_ctr(),
            None => {
                self.seed_all("premier hasard");
                self.links.iter().for_each(|link| link.set_paused(false));
                self.nap(RELOAD_AFTER);
                self.seed_all("second hasard");
            }
        }
        self.links.iter().for_each(|link| link.set_paused(false));
        *locked(&self.board) = Board::default();
        self.loading.store(false, Ordering::Relaxed);
    }

    fn generator(&self) -> Option<Generator> {
        let first = self.links.first()?;
        if first.model() != Model::NintendoDs {
            return None;
        }
        let mut code = [0; 4];
        let mut name = String::from("?");
        let mut wide = false;
        if let Ok(draft) = Draft::take(first) {
            if let Some(raw) = draft.ram.get(TITLE_CODE..TITLE_CODE + 4) {
                code.copy_from_slice(raw);
            }
            if let Some(game) = nds::Game::detect(&draft.ram) {
                name = game.key.into();
                wide = game.gen == 5;
            }
        }
        Some(Generator {
            name: format!("{name}|{}", String::from_utf8_lossy(&code)),
            wide,
            at: None,
            before: None,
            likely: vec![],
            started: Instant::now(),
            last: None,
        })
    }

    fn known(&self) -> Map<String, Value> {
        let path = locked(&self.luck).clone();
        let raw = path.and_then(|path| std::fs::read(path).ok());
        let known = raw.and_then(|raw| serde_json::from_slice(&raw).ok());
        match known {
            Some(Value::Object(known)) => known,
            _ => Map::new(),
        }
    }

    fn find_generator(&self, generator: &mut Generator) {
        let due = generator
            .last
            .is_none_or(|last| last.elapsed() >= SEARCH_EVERY);
        if generator.at.is_some() || !due || generator.started.elapsed() > SEARCH_FOR {
            return;
        }
        generator.last = Some(Instant::now());
        let Some(Ok(draft)) = self.links.first().map(Draft::take) else {
            return;
        };
        let after = draft.ram;
        if let Some(before) = &generator.before {
            let mut known = self.known();
            let hint = known.get(&generator.name).and_then(Value::as_u64);
            let hint = hint
                .map(|hint| hint as usize)
                .filter(|hint| follows(before, &after, generator.wide, *hint));
            generator.at =
                hint.or_else(|| confirm(&mut generator.likely, before, &after, generator.wide));
            if let Some(at) = generator.at {
                known.insert(generator.name.clone(), json!(at));
                if let Some(path) = &*locked(&self.luck) {
                    let pending = Pending::write(path, &dumps(&Value::Object(known)));
                    let _ = pending.and_then(|pending| pending.replace(path));
                }
                let at = nds::BASE as usize + at;
                self.note(format!("hasard {} trouvé à 0x{at:X}", generator.name));
                self.seed_ds(generator);
            }
        }
        generator.before = Some(after);
    }

    fn watch(&self, watchers: &mut [Watcher]) -> Option<usize> {
        let threshold = self.threshold.load(Ordering::Relaxed);
        for (i, (link, watcher)) in self.links.iter().zip(watchers).enumerate() {
            let dead = link.is_stopped();
            let look = if dead {
                Look::default()
            } else {
                watcher.look(link, threshold)
            };
            locked(&self.board).update(i, look, dead, unix_now());
        }
        locked(&self.board).found
    }

    fn keep(&self, index: usize) -> Result<(), String> {
        let mut table = locked(&self.table);
        let current = table.as_ref().ok_or("Mode shiny ×4 inactif")?;
        let chosen = current.games.get(index).ok_or("Partie inconnue")?;
        if chosen.is_stopped() {
            return Err("Cette partie est arrêtée".into());
        }
        current.primary.give_save(chosen)?;
        self.stop.store(true, Ordering::Relaxed);
        let Some(Table { primary, mut games }) = table.take() else {
            return Ok(());
        };
        let chosen = games.swap_remove(index);
        chosen.track().set_muted(primary.track().is_muted());
        chosen.put_events(primary.events());
        close_all(games);
        drop(primary);
        *locked(&self.kept) = Some((index, Some(chosen)));
        self.note(format!(
            "partie {} gardée, les 3 autres sont fermées",
            index + 1
        ));
        Ok(())
    }

    fn run(&self) {
        let mut watchers: Vec<Watcher> = (0..GAMES).map(|_| Watcher::default()).collect();
        let mut generator = self.generator();
        self.load_all(&mut generator, &mut watchers);
        while !self.is_stopping() {
            if self.reload.load(Ordering::Relaxed) {
                self.load_all(&mut generator, &mut watchers);
            }
            if let Some(generator) = &mut generator {
                self.find_generator(generator);
            }
            let found = self.watch(&mut watchers);
            if let Some(index) = found.filter(|_| self.keep_found.load(Ordering::Relaxed)) {
                match self.keep(index) {
                    Ok(()) => return,
                    Err(error) => self.note(error),
                }
            }
            self.nap(EVERY);
        }
    }
}

fn close_all(games: Vec<Game>) {
    let closing = games
        .into_iter()
        .map(|game| std::thread::spawn(move || drop(game)));
    for thread in closing.collect::<Vec<_>>() {
        let _ = thread.join();
    }
}

pub struct Hunt {
    room: Arc<Room>,
    was_paused: bool,
    thread: Option<JoinHandle<()>>,
}

impl Hunt {
    pub fn start(
        primary: Game,
        cartridge: &Cartridge,
        shiny_threshold: u32,
        luck: Option<&Path>,
    ) -> Result<Self, (Game, String)> {
        let was_paused = primary.is_paused();
        let speed = primary.speed();
        let prepare = || {
            let origin = Arc::new(primary.call(Cabin::origin)??);
            primary.set_paused(true);
            primary.flush()?;
            let mut starting = vec![];
            for _ in 0..GAMES {
                let (cartridge, origin) = (cartridge.clone(), Arc::clone(&origin));
                starting.push(std::thread::spawn(move || {
                    Game::launch(&cartridge, None, Some(origin), true)
                }));
            }
            let mut games = vec![];
            let mut failed = None;
            for thread in starting {
                match thread.join() {
                    Ok(Ok(game)) => games.push(game),
                    Ok(Err(error)) => failed = Some(error),
                    Err(_) => failed = Some("Une des 4 parties ne démarre pas".into()),
                }
            }
            match failed {
                Some(error) => Err(error),
                None => Ok((origin, games)),
            }
        };
        let (origin, games): (_, Vec<Game>) = match prepare() {
            Ok(ready) => ready,
            Err(error) => {
                primary.set_paused(was_paused);
                return Err((primary, error));
            }
        };
        for (i, game) in games.iter().enumerate() {
            game.set_speed(speed);
            let quiet = i > 0 || primary.track().is_muted();
            game.track().set_muted(quiet);
        }
        let room = Arc::new(Room {
            links: games.iter().map(|game| game.link().clone()).collect(),
            table: Mutex::new(Some(Table { primary, games })),
            board: Mutex::default(),
            origin,
            luck: Mutex::new(luck.map(Path::to_owned)),
            threshold: AtomicU32::new(shiny_threshold),
            keep_found: AtomicBool::new(true),
            stop: AtomicBool::new(false),
            loading: AtomicBool::new(true),
            reload: AtomicBool::new(false),
            kept: Mutex::default(),
            notes: Mutex::default(),
        });
        let shared = Arc::clone(&room);
        let work = move || {
            let ran = catch_unwind(AssertUnwindSafe(|| shared.run()));
            if ran.is_err() {
                shared.loading.store(false, Ordering::Relaxed);
                shared.note("la surveillance s'est arrêtée".into());
            }
        };
        let thread = std::thread::Builder::new().name("pklab-hunt".into());
        match thread.spawn(work) {
            Ok(thread) => Ok(Self {
                room,
                was_paused,
                thread: Some(thread),
            }),
            Err(error) => {
                let table = locked(&room.table).take();
                match table {
                    Some(Table { primary, games }) => {
                        close_all(games);
                        primary.set_paused(was_paused);
                        Err((primary, error.to_string()))
                    }
                    None => Ok(Self {
                        room,
                        was_paused,
                        thread: None,
                    }),
                }
            }
        }
    }

    pub fn links(&self) -> &[Link] {
        &self.room.links
    }

    pub fn keys(&self) -> Vec<Arc<Keys>> {
        self.room.links.iter().map(Link::keys).collect()
    }

    pub fn status(&self) -> Status {
        Status {
            active: locked(&self.room.table).is_some(),
            loading: self.room.loading.load(Ordering::Relaxed),
            kept: locked(&self.room.kept).as_ref().map(|(index, _)| *index),
            board: locked(&self.room.board).clone(),
        }
    }

    pub fn notes(&self) -> Vec<String> {
        std::mem::take(&mut *locked(&self.room.notes))
    }

    pub fn set_speed(&self, speed: Speed) {
        self.links().iter().for_each(|link| link.set_speed(speed));
    }

    pub fn set_paused(&self, paused: bool) {
        self.links().iter().for_each(|link| link.set_paused(paused));
    }

    pub fn keep_found(&self, automatic: bool) {
        self.room.keep_found.store(automatic, Ordering::Relaxed);
    }

    pub fn reload(&self) {
        self.room.reload.store(true, Ordering::Relaxed);
    }

    pub fn keep(&self, index: usize) -> Result<(), String> {
        self.room.keep(index)
    }

    pub fn take_kept(&self) -> Option<Game> {
        locked(&self.room.kept).as_mut()?.1.take()
    }

    fn end(&mut self) {
        self.room.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }

    pub fn quit(mut self) -> Option<Game> {
        self.end();
        if let Some(kept) = self.take_kept() {
            return Some(kept);
        }
        let speed = self.links().first().map(Link::speed);
        let Table { primary, games } = locked(&self.room.table).take()?;
        close_all(games);
        if let Some(speed) = speed {
            primary.set_speed(speed);
        }
        primary.set_paused(self.was_paused);
        Some(primary)
    }
}

impl Drop for Hunt {
    fn drop(&mut self) {
        self.end();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mon(id: u32, shiny: bool) -> Seen {
        Seen {
            species: 25,
            name: "Pikachu".into(),
            level: Some(5),
            shiny,
            id: Some(id),
        }
    }

    fn look(party: &[Seen], foes: &[Seen], ready: bool) -> Look {
        Look {
            party: party.to_vec(),
            foes: foes.to_vec(),
            ready,
        }
    }

    fn run(looks: &[Look]) -> Board {
        let mut board = Board::default();
        for (look, now) in looks.iter().zip(1000..) {
            board.update(0, look.clone(), false, f64::from(now));
        }
        board
    }

    #[test]
    fn a_shiny_already_in_the_party_is_not_a_find_when_the_game_loads_late() {
        let loading = look(&[], &[], false);
        let loaded = look(&[mon(1, true), mon(2, false)], &[], true);
        let looks = [
            loading.clone(),
            loading,
            loaded.clone(),
            loaded.clone(),
            loaded,
        ];
        assert_eq!(run(&looks).found, None);
    }

    #[test]
    fn a_new_shiny_after_the_baseline_is_found() {
        let loaded = look(&[mon(1, false)], &[], true);
        let caught = look(&[mon(1, false), mon(9, true)], &[], true);
        let looks = [loaded, caught.clone(), caught.clone(), caught];
        assert_eq!(run(&looks).found, Some(0));
    }

    #[test]
    fn a_new_party_shiny_waits_for_the_end_of_the_fight_like_python() {
        let calm = look(&[mon(1, false)], &[], true);
        let fight = look(&[mon(1, false), mon(9, true)], &[mon(8, false)], true);
        let looks = [calm, fight.clone(), fight.clone(), fight.clone(), fight];
        let mut board = run(&looks);
        assert_eq!(board.found, None);
        let after = look(&[mon(1, false), mon(9, true)], &[], true);
        board.update(0, after.clone(), false, 1010.0);
        board.update(0, after, false, 1011.0);
        assert_eq!(board.found, Some(0));
    }

    #[test]
    fn a_shiny_must_last_and_the_first_found_wins() {
        let shiny = look(&[mon(1, false)], &[mon(9, true)], true);
        let plain = look(&[mon(1, false)], &[mon(8, false)], true);
        let mut board = Board::default();
        board.update(2, shiny.clone(), false, 10.0);
        board.update(2, shiny.clone(), false, 10.7);
        assert_eq!(board.found, None);
        board.update(2, shiny.clone(), false, 10.9);
        board.update(0, shiny.clone(), false, 10.9);
        board.update(0, shiny.clone(), false, 12.0);
        assert_eq!(board.found, Some(2));
        board.update(2, plain, false, 12.1);
        assert_eq!(board.found, Some(0));
        assert!(!board.slots[2].shiny);
    }

    #[test]
    fn four_seeds_are_never_equal_even_for_a_game_boy() {
        for _ in 0..200 {
            let seeds = seeds();
            let mut short: Vec<u16> = seeds.iter().map(|seed| *seed as u16).collect();
            short.sort_unstable();
            short.dedup();
            assert_eq!(short.len(), GAMES);
            assert!(seeds.iter().all(|seed| seed >> 63 == 1));
        }
    }
}
