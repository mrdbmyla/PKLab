use crate::cartridge::Model;
use crate::game::{Cabin, Edit, Link, Reading};
use crate::{locked, unix_now};
use pklab_live::ctr;
use pklab_live::engine::{Chart, TypeOverrides};
use pklab_live::gen3;
use pklab_live::json::dumps;
use pklab_live::live::{CtrAct, Host, Settings, State};
use pklab_live::nds::{self, MainRam};
use pklab_live::order::Wish;
use pklab_live::preview::Preview;
use pklab_live::request::{heal_request, PC_BUSY, PC_MISSING};
use pklab_save::file::Pending;
use serde_json::json;
use std::cell::RefCell;
use std::collections::BTreeSet;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

pub use pklab_live::nds::Cheat;

const EVERY: Duration = Duration::from_millis(150);
const LOCATE_EVERY: Duration = Duration::from_millis(500);
pub(crate) const FRESH: f64 = 2.0;
const EXP_RETRY: f64 = 3.0;
const ATTEMPTS: usize = 5;
const REST_LIMIT: Duration = Duration::from_millis(400);
const PC_LIMIT: Duration = Duration::from_millis(1200);
const PC_EVERY: Duration = Duration::from_millis(10);
const PC_LOOK: f64 = 1.0;
const NO_GAME: &str = "Aucun jeu détecté";
const NO_PLAYER: &str = "Partie du joueur non localisée (es-tu bien en jeu ?)";
const IN_BATTLE: &str = "Pas pendant un combat";
const NOT_WRITTEN: &str = "Écriture mémoire impossible";

#[derive(Clone)]
pub struct Setup {
    pub rom: Option<String>,
    pub rom_card: Option<String>,
    pub chart: Chart,
    pub shiny_threshold: u32,
    pub types: TypeOverrides,
    pub season: Option<u8>,
    pub ratio: Option<f64>,
    pub preview: Option<Preview>,
}

impl Default for Setup {
    fn default() -> Self {
        Self {
            rom: None,
            rom_card: None,
            chart: Chart::Classic,
            shiny_threshold: 8,
            types: TypeOverrides::new(),
            season: None,
            ratio: None,
            preview: None,
        }
    }
}

impl Setup {
    pub fn settings(&self) -> Settings<'_> {
        Settings {
            rom: self.rom.as_deref(),
            rom_card: self.rom_card.as_deref(),
            chart: self.chart,
            shiny_threshold: self.shiny_threshold,
            types: &self.types,
            season: self.season,
            ratio: self.ratio,
        }
    }
}

pub(crate) struct Draft {
    pub ram: Arc<Vec<u8>>,
    edits: Vec<Edit>,
}

impl MainRam for Draft {
    fn bytes(&self) -> &[u8] {
        &self.ram
    }

    fn write(&mut self, offset: usize, data: &[u8]) {
        let Some(cells) = Arc::make_mut(&mut self.ram).get_mut(offset..offset + data.len()) else {
            return;
        };
        self.edits.push(Edit {
            at: nds::BASE + offset as u32,
            old: cells.to_vec(),
            new: data.to_vec(),
        });
        cells.copy_from_slice(data);
    }
}

impl Draft {
    pub fn take(link: &Link) -> Result<Self, String> {
        let ram = link.copy()?;
        Ok(Self { ram, edits: vec![] })
    }

    pub fn apply(&mut self, link: &Link) -> Result<bool, String> {
        let edits = std::mem::take(&mut self.edits);
        if edits.is_empty() {
            return Ok(true);
        }
        link.call(move |cabin| cabin.swap(&edits))?
    }
}

pub(crate) struct CtrDraft {
    link: Link,
    seen: Vec<(u32, Vec<u8>)>,
    edits: Vec<Edit>,
}

impl CtrDraft {
    pub fn new(link: &Link) -> Self {
        Self {
            link: link.clone(),
            seen: vec![],
            edits: vec![],
        }
    }

    fn apply(&mut self) -> Result<bool, String> {
        let edits = std::mem::take(&mut self.edits);
        if edits.is_empty() {
            return Ok(true);
        }
        self.link.swap(edits)
    }
}

fn overlay(at: u32, out: &mut [u8], from: u32, data: &[u8]) {
    for (i, byte) in data.iter().enumerate() {
        let place = (from as usize + i).checked_sub(at as usize);
        if let Some(cell) = place.and_then(|place| out.get_mut(place)) {
            *cell = *byte;
        }
    }
}

impl ctr::Memory for CtrDraft {
    fn read(&mut self, spans: &[ctr::Span]) -> Vec<Option<Vec<u8>>> {
        let wanted = spans.to_vec();
        let found = self.link.call(move |cabin| cabin.spans(&wanted));
        let found = found.and_then(|found| found);
        let mut found = found.unwrap_or_else(|_| vec![None; spans.len()]);
        for ((at, _), out) in spans.iter().zip(&mut found) {
            let Some(out) = out else {
                continue;
            };
            self.seen.push((*at, out.clone()));
            for edit in &self.edits {
                overlay(*at, out, edit.at, &edit.new);
            }
        }
        found
    }

    fn write(&mut self, address: u32, data: &[u8]) -> bool {
        let old = self.read(&[(address, data.len())]).pop().flatten();
        let Some(mut old) = old else {
            return false;
        };
        for (from, data) in self.seen.iter().rev() {
            overlay(address, &mut old, *from, data);
        }
        self.edits.push(Edit {
            at: address,
            old,
            new: data.to_vec(),
        });
        true
    }
}

struct ExpGames {
    path: PathBuf,
    games: BTreeSet<String>,
}

impl ExpGames {
    fn open(path: PathBuf) -> Self {
        let raw = std::fs::read(&path).unwrap_or_default();
        let found: Vec<serde_json::Value> = serde_json::from_slice(&raw).unwrap_or_default();
        let games = found.iter().filter_map(|game| game.as_str());
        Self {
            games: games.map(String::from).collect(),
            path,
        }
    }

    fn set(&mut self, game: &str, on: bool) -> Result<(), String> {
        let mut games = self.games.clone();
        if on {
            games.insert(game.into());
        } else {
            games.remove(game);
        }
        let text = dumps(&json!(games));
        let pending = Pending::write(&self.path, &text);
        pending
            .and_then(|pending| pending.replace(&self.path))
            .map_err(|error| error.to_string())?;
        self.games = games;
        Ok(())
    }
}

struct PcSeen {
    link: Link,
    at: f64,
    supported: bool,
    ready: bool,
}

struct Room {
    target: Mutex<Link>,
    pack: Mutex<Vec<Link>>,
    state: Mutex<State>,
    host: Mutex<Box<dyn Host + Send>>,
    setup: Mutex<Setup>,
    exp: Mutex<ExpGames>,
    exp_retry: Mutex<f64>,
    output: Mutex<Option<Arc<Vec<u8>>>>,
    preview: Mutex<Option<Preview>>,
    fighting: AtomicBool,
    pc: Mutex<Option<PcSeen>>,
}

fn game_key(reading: &Reading) -> Option<&'static str> {
    match reading {
        Reading::Gen2(snapshot) => snapshot.0.as_ref().map(|field| field.game.key()),
        Reading::Gen3(snapshot) => gen3::Game::from_code(&snapshot.code).map(gen3::Game::key),
    }
}

impl Room {
    fn target(&self) -> Link {
        locked(&self.target).clone()
    }

    fn reading(&self) -> Option<Reading> {
        let (at, reading) = self.target().reading()?;
        (unix_now() - at <= FRESH).then_some(reading)
    }

    fn wants_exp(&self, game: Option<&str>) -> bool {
        game.is_some_and(|game| locked(&self.exp).games.contains(game))
    }

    fn with_state<T>(
        &self,
        link: &Link,
        work: impl FnOnce(&mut State, &Settings, &mut dyn Host) -> T,
    ) -> Option<T> {
        let setup = locked(&self.setup).clone();
        let mut state = locked(&self.state);
        if !locked(&self.target).is(link) {
            return None;
        }
        let mut host = locked(&self.host);
        let done = work(&mut state, &setup.settings(), &mut **host);
        let fighting = state.in_battle(unix_now());
        self.fighting.store(fighting, Ordering::Relaxed);
        let output = state.output();
        let mut known = locked(&self.output);
        if known.as_ref().map(|known| known.as_slice()) != output {
            *known = output.map(|output| Arc::new(output.to_vec()));
        }
        drop(known);
        if state.has_team() || state.is_new_run(unix_now()) {
            *locked(&self.preview) = None;
        }
        Some(done)
    }

    fn tick(&self) -> Result<Duration, String> {
        let link = self.target();
        if link.model() == Model::NintendoDs {
            return self.tick_ds(&link);
        }
        if link.model() == Model::Nintendo3Ds {
            return self.tick_ctr(&link);
        }
        let Some((at, reading)) = link.reading() else {
            return Ok(EVERY);
        };
        let now = unix_now();
        if now - at > FRESH {
            return Ok(EVERY);
        }
        self.with_state(&link, |state, settings, host| match &reading {
            Reading::Gen2(snapshot) => state.gen2(snapshot, settings, host, now),
            Reading::Gen3(snapshot) => state.gen3(snapshot, settings, host, now),
        });
        let on = match &reading {
            Reading::Gen2(snapshot) => snapshot.0.as_ref().map(|field| field.exp_all),
            Reading::Gen3(snapshot) => Some(snapshot.exp_all),
        };
        let wanted = self.wants_exp(game_key(&reading));
        let mut retry = locked(&self.exp_retry);
        if on.is_some_and(|on| on != wanted) && now >= *retry {
            *retry = now + EXP_RETRY;
            let _ = request(&link, format!("expall:{}", u8::from(wanted)));
        }
        Ok(EVERY)
    }

    fn tick_ds(&self, link: &Link) -> Result<Duration, String> {
        let mut draft = Draft::take(link)?;
        let now = unix_now();
        let located = self.with_state(link, |state, settings, host| {
            state.nds(&draft.ram, settings, host, now);
            let Some((reader, party)) = state.watch.player() else {
                return false;
            };
            let on = self.wants_exp(Some(reader.game.key));
            let _ = reader.exp_all(&mut draft, on, Some(party));
            true
        });
        draft.apply(link)?;
        self.look_for_pc(link, &draft.ram, located == Some(true), now);
        Ok(if located == Some(false) {
            LOCATE_EVERY
        } else {
            EVERY
        })
    }

    fn tick_ctr(&self, link: &Link) -> Result<Duration, String> {
        let (mut draft, now) = (CtrDraft::new(link), unix_now());
        let found = self.with_state(link, |state, settings, host| {
            state.ctr(&mut draft, link.title(), settings, host, now);
            let game = state.ctr.game().filter(|_| state.has_team())?.key;
            let mut retry = locked(&self.exp_retry);
            if self.wants_exp(Some(game)) && now >= *retry {
                *retry = now + EXP_RETRY;
                state.ctr.keep_exp_all(&mut draft);
            }
            Some(game)
        });
        draft.apply()?;
        Ok(if found.flatten().is_some() {
            EVERY
        } else {
            LOCATE_EVERY
        })
    }

    fn act_ctr(&self, act: CtrAct) -> Result<Option<bool>, String> {
        let link = self.target();
        for _ in 0..ATTEMPTS {
            let mut draft = CtrDraft::new(&link);
            let (done, game) = {
                let mut state = locked(&self.state);
                let done = state.ctr_act(&mut draft, act, unix_now());
                let done = done.map_err(|failure| failure.to_string())?;
                (done, state.ctr.game().map(|game| game.key))
            };
            if draft.apply()? {
                if let Some((on, game)) = done.zip(game) {
                    locked(&self.exp).set(game, on)?;
                }
                return Ok(done);
            }
        }
        Err(NOT_WRITTEN.into())
    }

    fn reorder_ctr(&self, wish: &Wish) -> Result<(), String> {
        let link = self.target();
        for _ in 0..ATTEMPTS {
            let mut draft = CtrDraft::new(&link);
            let done = locked(&self.state).ctr_reorder(&mut draft, wish, unix_now());
            done.map_err(|refusal| refusal.to_string())?;
            if draft.apply()? {
                return Ok(());
            }
        }
        Err(NOT_WRITTEN.into())
    }

    fn reorder_ds(&self, wish: &Wish) -> Result<(), String> {
        let link = self.target();
        let end = Instant::now() + REST_LIMIT;
        loop {
            let mut draft = Draft::take(&link)?;
            let asked = {
                let mut state = locked(&self.state);
                let (reader, party) = state.watch.player().ok_or(NO_PLAYER)?;
                reader.reorder(&mut draft, party, wish)
            };
            let failure = match asked {
                Ok(()) if draft.edits.is_empty() => return Ok(()),
                Ok(()) if link.swap_at_rest(draft.edits)? => return Ok(()),
                Ok(()) => NOT_WRITTEN.into(),
                Err(refusal) => refusal.to_string(),
            };
            if Instant::now() >= end {
                return Err(failure);
            }
        }
    }

    fn pc_gb(&self) -> Option<bool> {
        let (at, reading) = self.target().reading()?;
        let ready = match reading {
            Reading::Gen2(snapshot) => snapshot.0?.pc,
            Reading::Gen3(snapshot) => snapshot.pc,
        };
        ready.map(|ready| ready && unix_now() - at <= FRESH)
    }

    fn open_pc_gb(&self) -> Result<(), String> {
        self.reading().ok_or(NO_GAME)?;
        let link = self.target();
        let end = Instant::now() + PC_LIMIT;
        loop {
            match request(&link, "pc".into()) {
                Err(why) if why == PC_BUSY && Instant::now() < end => std::thread::sleep(PC_EVERY),
                done => return done,
            }
        }
    }

    fn look_for_pc(&self, link: &Link, ram: &[u8], has_player: bool, now: f64) {
        let mut seen = locked(&self.pc);
        let known = seen.as_ref().filter(|seen| seen.link.is(link));
        if known.is_some_and(|seen| (0.0..PC_LOOK).contains(&(now - seen.at))) {
            return;
        }
        let supported = match known {
            Some(seen) => seen.supported,
            None if !has_player => return,
            None => link.rom().is_some_and(|rom| nds::pc::supports(rom)),
        };
        *seen = Some(PcSeen {
            link: link.clone(),
            at: now,
            supported,
            ready: supported && link.rom().is_some_and(|rom| nds::pc::can_open(ram, rom)),
        });
    }

    fn pc_ds(&self) -> Option<bool> {
        let link = self.target();
        let seen = locked(&self.pc);
        let seen = seen.as_ref().filter(|seen| seen.link.is(&link))?;
        seen.supported.then_some(seen.ready)
    }

    fn open_pc_ds(&self) -> Result<(), String> {
        let link = self.target();
        self.pc_ds().ok_or(PC_MISSING)?;
        let rom = link.rom().ok_or(PC_MISSING)?;
        let end = Instant::now() + PC_LIMIT;
        while !nds::pc::can_open(&link.copy()?, rom) {
            if Instant::now() >= end {
                return Err(PC_BUSY.into());
            }
            std::thread::sleep(PC_EVERY);
        }
        link.call(Cabin::open_pc)?
    }

    fn pc_ctr(&self) -> Option<bool> {
        self.target().call(Cabin::pc_ctr).ok()?
    }

    fn open_pc_ctr(&self) -> Result<(), String> {
        let link = self.target();
        let end = Instant::now() + PC_LIMIT;
        loop {
            match link.call(Cabin::open_pc_ctr)? {
                Err(why) if why == PC_BUSY && Instant::now() < end => std::thread::sleep(PC_EVERY),
                done => return done,
            }
        }
    }

    fn act_ds<E: std::fmt::Display>(
        &self,
        act: impl Fn(&mut nds::Reader, &mut Draft, u32) -> Result<(), E>,
    ) -> Result<(), String> {
        let link = self.target();
        for _ in 0..ATTEMPTS {
            let mut draft = Draft::take(&link)?;
            {
                let mut state = locked(&self.state);
                let (reader, party) = state.watch.player().ok_or(NO_PLAYER)?;
                act(reader, &mut draft, party).map_err(|failure| failure.to_string())?;
            }
            if draft.apply(&link)? {
                return Ok(());
            }
        }
        Err(NOT_WRITTEN.into())
    }
}

fn request(link: &Link, text: String) -> Result<(), String> {
    link.call(move |cabin| cabin.request(&text))?.map(drop)
}

fn faint_ctr(link: &Link, identities: &BTreeSet<String>) -> Option<BTreeSet<String>> {
    for _ in 0..ATTEMPTS {
        let mut draft = CtrDraft::new(link);
        let mut reader = ctr::Reader::default();
        reader.watch(link.title(), unix_now())?;
        let done = reader.faint_party(&mut draft, identities).ok()?;
        if draft.apply().ok()? {
            return Some(done);
        }
    }
    None
}

fn faint_in(link: &Link, identities: &BTreeSet<String>) -> Option<BTreeSet<String>> {
    if matches!(link.model(), Model::GameBoy | Model::GameBoyAdvance) {
        let identities = identities.clone();
        return link
            .call(move |cabin| cabin.faint_handheld(&identities))
            .ok()
            .flatten();
    }
    if link.model() == Model::Nintendo3Ds {
        return faint_ctr(link, identities);
    }
    for _ in 0..ATTEMPTS {
        let mut draft = Draft::take(link).ok()?;
        let game = nds::Game::detect(&draft.ram)?;
        let mut reader = nds::Reader::locate(&draft.ram, game, 8)?;
        let seen = reader.snapshot(&draft.ram, &mut Arc::default, unix_now())?;
        if seen.in_battle {
            return None;
        }
        let done = reader.faint_party(&mut draft, seen.party_at, identities);
        let done = done.ok()?;
        if draft.apply(link).ok()? {
            return Some(done);
        }
    }
    None
}

#[derive(Clone)]
pub struct Glance(Arc<Room>);

impl Glance {
    pub fn in_battle(&self) -> bool {
        self.0.fighting.load(Ordering::Relaxed)
    }

    pub fn output(&self) -> Option<Arc<Vec<u8>>> {
        locked(&self.0.output).clone()
    }

    pub fn with_state<T>(&self, work: impl FnOnce(&mut State) -> T) -> T {
        work(&mut locked(&self.0.state))
    }

    pub fn faint(&self, identities: &BTreeSet<String>) -> usize {
        let pack = locked(&self.0.pack).clone();
        if !pack.is_empty() {
            let done = pack.iter().filter_map(|link| faint_in(link, identities));
            return done.flatten().collect::<BTreeSet<_>>().len();
        }
        let link = self.0.target();
        if matches!(link.model(), Model::GameBoy | Model::GameBoyAdvance) {
            return faint_in(&link, identities).map_or(0, |done| done.len());
        }
        if self.in_battle() {
            return 0;
        }
        if link.model() == Model::Nintendo3Ds {
            return faint_ctr(&link, identities).map_or(0, |done| done.len());
        }
        let done = RefCell::default();
        let written = self.0.act_ds(|reader, ram, party| {
            done.replace(reader.faint_party(ram, party, identities)?);
            Ok::<(), nds::Failure>(())
        });
        written.map_or(0, |()| done.into_inner().len())
    }

    pub fn spot(&self) -> Option<ctr::Spot> {
        self.with_state(|state| state.spot(unix_now()))
    }

    pub fn party_at(&self) -> Option<u32> {
        let mut state = locked(&self.0.state);
        state.watch.player().map(|(_, party)| party)
    }
}

pub struct Live {
    room: Arc<Room>,
    stop: Option<Sender<()>>,
    thread: Option<JoinHandle<()>>,
}

impl Live {
    pub fn start(
        link: &Link,
        state: State,
        host: Box<dyn Host + Send>,
        mut setup: Setup,
        exp_games: &Path,
    ) -> Result<Self, String> {
        let room = Arc::new(Room {
            target: Mutex::new(link.clone()),
            pack: Mutex::default(),
            state: Mutex::new(state),
            host: Mutex::new(host),
            preview: Mutex::new(setup.preview.take()),
            setup: Mutex::new(setup),
            exp: Mutex::new(ExpGames::open(exp_games.to_owned())),
            exp_retry: Mutex::new(0.0),
            output: Mutex::default(),
            fighting: AtomicBool::default(),
            pc: Mutex::default(),
        });
        let (stop, stopped) = channel();
        let shared = Arc::clone(&room);
        let work = move || {
            let mut delay = Duration::ZERO;
            while stopped.recv_timeout(delay) == Err(RecvTimeoutError::Timeout) {
                let done = catch_unwind(AssertUnwindSafe(|| shared.tick()));
                delay = done.map_or(EVERY, |done| done.unwrap_or(LOCATE_EVERY));
            }
        };
        let thread = std::thread::Builder::new().name("pklab-live".into());
        let thread = thread.spawn(work).map_err(|error| error.to_string())?;
        Ok(Self {
            room,
            stop: Some(stop),
            thread: Some(thread),
        })
    }

    pub fn follow(&self, link: &Link) {
        let mut state = locked(&self.room.state);
        *locked(&self.room.target) = link.clone();
        *locked(&self.room.exp_retry) = 0.0;
        state.forget();
    }

    pub fn hunt_with(&self, links: &[Link]) {
        *locked(&self.room.pack) = links.to_vec();
    }

    pub fn glance(&self) -> Glance {
        Glance(Arc::clone(&self.room))
    }

    pub fn output(&self) -> Option<Arc<Vec<u8>>> {
        locked(&self.room.output).clone()
    }

    pub fn output_or_preview(&self) -> Option<Arc<Vec<u8>>> {
        let ratio = locked(&self.room.setup).ratio;
        let preview = locked(&self.room.preview);
        let shown = preview.as_ref().map(|found| found.shown(ratio, unix_now()));
        drop(preview);
        match shown {
            Some(shown) => Some(Arc::new(dumps(&shown))),
            None => self.output(),
        }
    }

    pub fn drop_preview(&self) {
        *locked(&self.room.preview) = None;
    }

    pub fn with_state<T>(&self, work: impl FnOnce(&mut State) -> T) -> T {
        work(&mut locked(&self.room.state))
    }

    pub fn set_up(&self, change: impl FnOnce(&mut Setup)) {
        change(&mut locked(&self.room.setup));
    }

    fn on_3ds(&self) -> bool {
        self.room.target().model() == Model::Nintendo3Ds
    }

    fn out_of_battle(&self) -> Result<(), String> {
        let state = locked(&self.room.state);
        let now = unix_now();
        if state.shows_battle(now) {
            return Err(IN_BATTLE.into());
        }
        if state.in_battle(now) {
            return Err(PC_BUSY.into());
        }
        Ok(())
    }

    pub fn heal(&self) -> Result<(), String> {
        if self.on_3ds() {
            return self.room.act_ctr(CtrAct::Heal).map(drop);
        }
        self.out_of_battle()?;
        if self.room.target().model() == Model::NintendoDs {
            return self
                .room
                .act_ds(|reader, ram, party| reader.heal_party(ram, party));
        }
        let text = match self.room.reading().ok_or(NO_PLAYER)? {
            Reading::Gen2(snapshot) => {
                let party = snapshot.0.map(|field| field.player).unwrap_or_default();
                heal_request(2, party.iter().flat_map(|mon| mon.moves).map(u16::from))
            }
            Reading::Gen3(snapshot) => {
                let party = snapshot.player.iter();
                heal_request(3, party.flat_map(|shown| shown.mon.moves))
            }
        };
        request(&self.room.target(), text)
    }

    pub fn reorder(&self, wish: &Wish) -> Result<(), String> {
        self.out_of_battle()?;
        match self.room.target().model() {
            Model::Nintendo3Ds => self.room.reorder_ctr(wish),
            Model::NintendoDs => self.room.reorder_ds(wish),
            _ => {
                self.room.reading().ok_or(NO_PLAYER)?;
                request(&self.room.target(), format!("order:{wish}"))
            }
        }
    }

    pub fn give(&self, cheat: Cheat) -> Result<(), String> {
        if self.on_3ds() {
            return self.room.act_ctr(CtrAct::Give(cheat)).map(drop);
        }
        if self.room.target().model() == Model::NintendoDs {
            return self
                .room
                .act_ds(|reader, ram, party| reader.cheat(ram, party, cheat));
        }
        self.room.reading().ok_or(NO_GAME)?;
        let text = match cheat {
            Cheat::MasterBall => "master_ball",
            Cheat::RareCandy => "rare_candy",
            Cheat::Money => "money",
            Cheat::Repel => "repel",
        };
        request(&self.room.target(), text.into())
    }

    pub fn pc(&self) -> Option<bool> {
        let ready = match self.room.target().model() {
            Model::NintendoDs => self.room.pc_ds(),
            Model::Nintendo3Ds => self.room.pc_ctr(),
            _ => self.room.pc_gb(),
        };
        ready.map(|ready| ready && !locked(&self.room.state).in_battle(unix_now()))
    }

    pub fn open_pc(&self) -> Result<(), String> {
        self.out_of_battle()?;
        match self.room.target().model() {
            Model::NintendoDs => self.room.open_pc_ds(),
            Model::Nintendo3Ds => self.room.open_pc_ctr(),
            _ => self.room.open_pc_gb(),
        }
    }

    fn exp_game(&self) -> Option<&'static str> {
        if self.room.target().model() == Model::NintendoDs {
            let mut state = locked(&self.room.state);
            return state.watch.player().map(|(reader, _)| reader.game.key);
        }
        game_key(&self.room.reading()?)
    }

    pub fn exp_all(&self) -> bool {
        if self.on_3ds() {
            let mut draft = CtrDraft::new(&self.room.target());
            let mut state = locked(&self.room.state);
            return state.ctr.exp_all(&mut draft).unwrap_or(false);
        }
        self.room.wants_exp(self.exp_game())
    }

    pub fn toggle_exp_all(&self) -> Result<bool, String> {
        if self.on_3ds() {
            let on = self.room.act_ctr(CtrAct::ToggleExpAll)?;
            return on.ok_or_else(|| NOT_WRITTEN.into());
        }
        let game = self.exp_game().ok_or(NO_GAME)?;
        let on = !self.room.wants_exp(Some(game));
        if self.room.target().model() != Model::NintendoDs {
            request(&self.room.target(), format!("expall:{}", u8::from(on)))?;
        }
        locked(&self.room.exp).set(game, on)?;
        Ok(on)
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        drop(self.stop.take());
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        let mut state = locked(&self.room.state);
        state.lose_spot();
        state.tracker.save(true, unix_now());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Cartridge, Core, Game};
    use pklab_emu::{Emulator, Error, Frame};
    use pklab_live::ctr::Memory;
    use pklab_live::live::{Odds, Place, Throw};
    use pklab_live::maps::SharedBundle;
    use pklab_save::pk::{pk45_pack, pk6_encrypt, Unpacked};

    const BASE: u32 = 0x0800_0000;
    const PARTY: u32 = 0x08CE_1CE8;
    const SLOT: usize = 0x1E4;

    #[derive(Clone)]
    struct Toy(Vec<(u32, Vec<u8>)>);

    impl Toy {
        fn cell(&mut self, address: u32, size: usize) -> Option<&mut [u8]> {
            self.0.iter_mut().find_map(|(start, data)| {
                let from = address.checked_sub(*start)? as usize;
                data.get_mut(from..from + size)
            })
        }
    }

    impl Emulator for Toy {
        fn run_frame(&mut self, _: u32) {}

        fn frame(&self) -> Frame<'_> {
            Frame {
                width: 1,
                height: 1,
                pixels: &[0],
            }
        }

        fn audio_rate(&self) -> u32 {
            32_728
        }

        fn take_audio(&mut self, _: &mut Vec<i16>) {}

        fn read(&mut self, address: u32, out: &mut [u8]) {
            match self.cell(address, out.len()) {
                Some(cell) => out.copy_from_slice(cell),
                None => out.fill(0),
            }
        }

        fn write(&mut self, address: u32, data: &[u8]) {
            if let Some(cell) = self.cell(address, data.len()) {
                cell.copy_from_slice(data);
            }
        }

        fn save_data(&mut self) -> Option<Vec<u8>> {
            None
        }

        fn load_save_data(&mut self, _: &[u8]) -> Result<(), Error> {
            Ok(())
        }

        fn save_state(&mut self) -> Result<Vec<u8>, Error> {
            Err(Error::BadState("toy"))
        }

        fn load_state(&mut self, _: &[u8]) -> Result<(), Error> {
            Err(Error::BadState("toy"))
        }
    }

    impl Core for Toy {
        fn title(&self) -> Option<u64> {
            Some(0x0004_0000_0005_5E00)
        }

        fn is_mapped(&self, address: u32, size: usize) -> bool {
            self.clone().cell(address, size).is_some()
        }
    }

    fn toy() -> Game {
        started(vec![(BASE, (0..64).collect())])
    }

    fn started(ram: Vec<(u32, Vec<u8>)>) -> Game {
        started_as(Model::Nintendo3Ds, ram)
    }

    fn started_as(model: Model, ram: Vec<(u32, Vec<u8>)>) -> Game {
        let build = move || Ok(Box::new(Toy(ram.clone())) as Box<dyn Core>);
        let cartridge = Cartridge::with_core(model, build);
        Game::start(&cartridge, None).unwrap()
    }

    fn stored(pid: u32) -> Vec<u8> {
        let mut pk = vec![0; 232];
        pk[..4].copy_from_slice(&pid.to_le_bytes());
        pk[8] = 25;
        pk[0x18..0x1C].copy_from_slice(&pid.to_le_bytes());
        let mut raw = pk6_encrypt(&pk).unwrap();
        raw.resize(SLOT, 0);
        raw[0x158..0x174].copy_from_slice(&stats(pid, 40));
        raw
    }

    fn stats(pid: u32, hp: u8) -> Vec<u8> {
        let mut stats = [0; 28];
        (stats[4], stats[8], stats[10]) = (50, hp, 40);
        let mut seed = pid;
        for pair in stats.as_chunks_mut::<2>().0 {
            seed = seed.wrapping_mul(0x41C6_4E6D).wrapping_add(0x6073);
            *pair = (u16::from_le_bytes(*pair) ^ (seed >> 16) as u16).to_le_bytes();
        }
        stats.to_vec()
    }

    #[test]
    fn a_lost_partner_faints_in_a_3ds_game_and_once_more_after_a_heal() {
        let words = |words: &[u32]| -> Vec<u8> {
            words.iter().flat_map(|word| word.to_le_bytes()).collect()
        };
        let mut list = words(&[0, 1, 2, 3, 4, 5].map(|i| PARTY - 0x40 + SLOT as u32 * i));
        list.extend([2, 0, 0, 0]);
        let mut party = [stored(7), stored(8)].concat();
        party.resize(6 * SLOT, 0);
        let event = 0x08C6_701C;
        let state = words(&[4, 0x20, 0, 0, 0, 0, 0, 0, 0, event, 0, 0, 0x5544]);
        let game = started(vec![
            (PARTY - 0x8C, list),
            (PARTY, party),
            (event - 0x20, state),
            (0x081F_0000, vec![0; 0x3_0000]),
        ]);
        let link = game.link();
        let ids = |pids: &[u32]| pids.iter().map(|pid| format!("p{pid}")).collect();
        let hp = || link.read(PARTY + 0x158, 28).unwrap();
        for _ in 0..2 {
            assert_eq!(faint_in(link, &ids(&[7])), Some(ids(&[7])));
            assert_eq!(hp(), stats(7, 0));
            assert_eq!(faint_in(link, &ids(&[7])), Some(ids(&[])));
            game_writes(link, PARTY + 0x158, &stats(7, 40));
        }
        game_writes(link, event, &[0, 0x3D, 0x80, 8]);
        assert_eq!(faint_in(link, &ids(&[7])), Some(ids(&[])));
        assert_eq!(hp(), stats(7, 40));
    }

    fn stored5(pid: u32, hp: u8) -> Vec<u8> {
        let mut pk = Unpacked {
            head: [pid.to_le_bytes(), [0; 4]].concat(),
            parts: std::array::from_fn(|_| vec![0; 32]),
            tail: vec![0; 84],
        };
        pk.parts[0][0] = 25;
        (pk.tail[4], pk.tail[6], pk.tail[8]) = (50, hp, 40);
        pk45_pack(&pk).unwrap()
    }

    fn white_game() -> (Vec<u8>, &'static nds::Game, u32) {
        let game = nds::Game::of("POKEMON W").unwrap();
        let nds::Battle::Fixed {
            flag: Some(flag), ..
        } = game.battle
        else {
            panic!("5G");
        };
        let mut ram = vec![0; nds::SIZE];
        let mut put = |at: u32, data: &[u8]| {
            let at = (at - nds::BASE) as usize;
            ram[at..at + data.len()].copy_from_slice(data);
        };
        let (field, system) = (nds::BASE + 0x29_0000, nds::BASE + 0x29_1000);
        for (at, word) in [
            (field + 4, system),
            (field + 8, system + 0x200),
            (system + 0x14, field),
            (system + 0x1C, system + 0x200),
            (system + 0x20, field),
            (game.root - 4, 2),
            (flag, 1),
        ] {
            put(at, &word.to_le_bytes());
        }
        put(0x023F_FE00, b"POKEMON W");
        put(game.root, &stored5(7, 30));
        put(game.root + game.slot, &stored5(8, 30));
        (ram, game, flag)
    }

    fn white_rom() -> Vec<u8> {
        let mut script = vec![0; 0x44c];
        let start = b"\x1a\0\0\0\x13\xfd\x28\0\x20\x80\0\0\x28\0\x21\x80\0\0\x28\0\x22\x80\0\0\x28\0\x23\x80\0\0\x2e\0\x28\0\x24\x80\0\0";
        let parts: [(usize, &[u8]); 7] = [
            (0, start),
            (84, &[48, 1]),
            (0x226, &[50, 1]),
            (0x23c, &[0x30, 0, 0x2f, 0, 2, 0]),
            (0x3a7, &[0xae, 1, 0xb1, 1]),
            (0x3fc, &[0x4f, 1, 0x29, 0x80, 2, 0]),
            (0x446, &[49, 1, 0xad, 1, 0xb1, 1]),
        ];
        for (at, part) in parts {
            script[at..at + part.len()].copy_from_slice(part);
        }
        let words = |words: &[u32]| -> Vec<u8> {
            words.iter().flat_map(|word| word.to_le_bytes()).collect()
        };
        let size = script.len() as u32;
        let narc = [
            b"NARC".to_vec(),
            words(&[0x0100_FFFE, 0x3C + 8 + size - 16, 0x0003_0010]),
            b"BTAF".to_vec(),
            words(&[20, 1, 0, size]),
            b"BTNF".to_vec(),
            words(&[16, 4, 0x1_0000]),
            b"GMIF".to_vec(),
            words(&[8 + size]),
            script,
        ]
        .concat();
        let mut names = vec![];
        let folders = [
            (40, 5),
            (44, 0xF000),
            (48, 0xF001),
            (52, 0xF002),
            (56, 0xF003),
        ];
        for (at, up) in folders {
            names.extend(words(&[at, up << 16]));
        }
        for (name, id) in [(b'a', 0xF001_u16), (b'0', 0xF002), (b'5', 0xF003)] {
            let [low, high] = id.to_le_bytes();
            names.extend([0x81, name, low, high, 0]);
        }
        names.extend([1, b'7', 0]);
        let mut at = 40_u32;
        for (i, size) in [5, 5, 5, 3].into_iter().enumerate() {
            names[8 * i..8 * i + 4].copy_from_slice(&at.to_le_bytes());
            at += size;
        }
        names.truncate(at as usize);
        let mut rom = vec![0; 0x400];
        rom[..16].copy_from_slice(b"POKEMON W\0\0\0IRAF");
        rom[0x40..0x50].copy_from_slice(&words(&[0x200, names.len() as u32, 0x300, 8]));
        rom[0x200..0x200 + names.len()].copy_from_slice(&names);
        rom[0x300..0x308].copy_from_slice(&words(&[0x400, 0x400 + narc.len() as u32]));
        rom.extend(narc);
        rom
    }

    #[test]
    fn the_ds_button_waits_greyed_as_soon_as_a_player_is_seen() {
        let rom = white_rom();
        let mut patched = rom.clone();
        *patched.last_mut().unwrap() ^= 1;
        for (rom, shown) in [(rom, Some(false)), (patched, None)] {
            let (ram, _, _) = white_game();
            let build = move || Ok(Box::new(Toy(vec![(nds::BASE, ram.clone())])) as Box<dyn Core>);
            let mut cartridge = Cartridge::with_core(Model::NintendoDs, build);
            cartridge.rom = Some(Arc::new(rom));
            let game = Game::start(&cartridge, None).unwrap();
            let folder = tempfile::tempdir().unwrap();
            let live = Live::start(
                game.link(),
                State::new(pklab_live::tracker::Tracker::new(folder.path())),
                Box::new(Silent),
                Setup::default(),
                &folder.path().join("multi_exp.json"),
            )
            .unwrap();
            let glance = live.glance();
            let end = Instant::now() + Duration::from_secs(10);
            while glance.output().is_none() {
                assert!(Instant::now() < end);
                std::thread::sleep(Duration::from_millis(10));
            }
            std::thread::sleep(2 * EVERY);
            assert_eq!(live.pc(), shown);
        }
    }

    #[test]
    fn nothing_is_written_while_a_ds_battle_is_only_announced() {
        let (ram, game, flag) = white_game();
        let toy = started_as(Model::NintendoDs, vec![(nds::BASE, ram)]);
        let link = toy.link();
        let lost: BTreeSet<String> = ["p7".to_owned()].into();
        let first = || link.read(game.root, 220).unwrap();

        assert_eq!(faint_in(link, &lost), None);
        assert_eq!(first(), stored5(7, 30));

        let folder = tempfile::tempdir().unwrap();
        let live = Live::start(
            link,
            State::new(pklab_live::tracker::Tracker::new(folder.path())),
            Box::new(Silent),
            Setup::default(),
            &folder.path().join("multi_exp.json"),
        )
        .unwrap();
        let glance = live.glance();
        let until = |done: &dyn Fn() -> bool| {
            let end = Instant::now() + Duration::from_secs(10);
            while !done() {
                assert!(Instant::now() < end);
                std::thread::sleep(Duration::from_millis(10));
            }
        };
        until(&|| glance.output().is_some());
        let shown = glance.output().unwrap();
        let shown: serde_json::Value = serde_json::from_slice(&shown).unwrap();
        assert_eq!(shown["battleType"], serde_json::Value::Null);
        assert_eq!(live.heal(), Err(PC_BUSY.into()));
        assert_eq!(live.open_pc(), Err(PC_BUSY.into()));
        assert_eq!(glance.faint(&lost), 0);
        assert_eq!(first(), stored5(7, 30));

        game_writes(link, flag, &[0]);
        until(&|| !glance.in_battle());
        assert_eq!(live.heal(), Ok(()));
        assert_eq!(first(), stored5(7, 40));
        assert_eq!(glance.faint(&lost), 1);
        assert_eq!(first(), stored5(7, 0));
    }

    struct Silent;

    impl Host for Silent {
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
    fn a_3ds_position_is_no_longer_told_once_the_following_stops() {
        let event = 0x08C6_701C;
        let state: Vec<u8> = [4, 0x20, 0, 0, 0, 0, 0, 0, 0, event, 0, 0, 0x5544]
            .into_iter()
            .flat_map(u32::to_le_bytes)
            .collect();
        let mut place = vec![0; 28];
        place[0] = 6;
        let game = started(vec![
            (PARTY, vec![0; 6 * SLOT]),
            (event - 0x20, state),
            (0x08C6_7180, place),
        ]);
        let folder = tempfile::tempdir().unwrap();
        let state = State::new(pklab_live::tracker::Tracker::new(folder.path()));
        let live = Live::start(
            game.link(),
            state,
            Box::new(Silent),
            Setup::default(),
            &folder.path().join("multi_exp.json"),
        )
        .unwrap();
        let glance = live.glance();
        let end = Instant::now() + Duration::from_secs(10);
        while glance.with_state(|state| state.spot(unix_now())).is_none() {
            assert!(Instant::now() < end);
            std::thread::sleep(Duration::from_millis(10));
        }
        drop(live);
        assert_eq!(glance.with_state(|state| state.spot(unix_now())), None);
    }

    fn game_writes(link: &Link, at: u32, new: &[u8]) {
        let old = link.read(at, new.len()).unwrap();
        let new = new.to_vec();
        assert!(link.swap(vec![Edit { at, old, new }]).unwrap());
    }

    #[test]
    fn what_the_game_changed_since_the_first_read_is_never_overwritten() {
        for changed in [8, 9, 11] {
            let game = toy();
            let link = game.link();
            let mut draft = CtrDraft::new(link);
            assert!(draft.read(&[(BASE + 4, 16)])[0].is_some());
            game_writes(link, BASE + changed, &[0xEE]);
            assert!(draft.write(BASE + 8, &[1, 2, 3, 4]));
            assert!(draft.write(BASE + 40, &[7]));
            assert_eq!(draft.apply(), Ok(false));
            let mut wanted: Vec<u8> = (0..64).collect();
            wanted[changed as usize] = 0xEE;
            assert_eq!(link.read(BASE, 64).unwrap(), wanted);
        }
    }

    #[test]
    fn a_calm_memory_takes_every_edit_even_on_the_same_bytes() {
        let game = toy();
        let link = game.link();
        let mut draft = CtrDraft::new(link);
        assert!(draft.read(&[(BASE + 4, 6)])[0].is_some());
        game_writes(link, BASE + 30, &[0xEE]);
        assert!(draft.write(BASE + 8, &[1, 2, 3, 4]));
        assert!(draft.write(BASE + 9, &[5]));
        assert_eq!(draft.read(&[(BASE + 8, 4)]), [Some(vec![1, 5, 3, 4])]);
        assert!(!draft.write(BASE + 62, &[0; 4]));
        assert_eq!(draft.apply(), Ok(true));
        assert_eq!(link.read(BASE + 7, 6).unwrap(), [7, 1, 5, 3, 4, 12]);
    }

    #[test]
    fn exp_all_games_are_remembered_and_the_file_follows() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("multi_exp.json");
        std::fs::write(&path, "[\"B2\"]").unwrap();
        let mut games = ExpGames::open(path.clone());
        assert!(games.games.contains("B2"));
        games.set("B2", false).unwrap();
        games.set("B4", true).unwrap();
        assert_eq!(games.games, ExpGames::open(path.clone()).games);
        assert_eq!(games.games, BTreeSet::from(["B4".to_owned()]));
        std::fs::write(&path, "[\"B").unwrap();
        assert!(ExpGames::open(path).games.is_empty());
    }
}
