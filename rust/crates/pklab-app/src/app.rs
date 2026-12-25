use crate::desktop::Desktop;
use crate::lang::Speech;
use crate::live::Live;
use crate::log::Log;
use crate::paths::{Paths, VERSION};
use crate::py;
use crate::settings::Edits;
use crate::spectate::Friend;
use crate::trades;
use pklab_live::tracker::Tracker;
use pklab_net::client::SocialClient;
use pklab_net::crash::Reporter;
use pklab_net::trade::Trades;
use pklab_rom::rom_index::RomIndex;
use pklab_rom::run::Resources;
use pklab_save::data::{ItemPockets, SpeciesNames, SpeciesTable};
use pklab_update::Updater;
use std::collections::HashMap;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::SystemTime;

type RomStamp = (String, SystemTime);

pub struct Kept<T>(Mutex<HashMap<RomStamp, Option<Arc<T>>>>);

impl<T> Default for Kept<T> {
    fn default() -> Self {
        Self(Mutex::default())
    }
}

impl<T> Kept<T> {
    pub fn get(
        &self,
        rom: &str,
        build: impl FnOnce() -> pklab_save::Result<Option<T>>,
        log: &Log,
    ) -> std::io::Result<Option<Arc<T>>> {
        let stamp = std::fs::metadata(rom)?.modified()?;
        let key = (pklab_live::paths::normal_case(rom), stamp);
        if let Some(found) = held(&self.0).get(&key) {
            return Ok(found.clone());
        }
        let made = build().unwrap_or_else(|error| {
            log.write(&format!(
                "Éditeur : données illisibles dans {} ({error}), données d'origine utilisées",
                py::base_name(rom)
            ));
            None
        });
        let made = made.map(Arc::new);
        held(&self.0).insert(key, made.clone());
        Ok(made)
    }
}

#[derive(Default)]
pub struct Picked {
    pub rando: Vec<String>,
    pub shiny: Vec<String>,
    pub saves: Vec<String>,
}

pub fn remember(list: &mut Vec<String>, path: &str) {
    if !list.iter().any(|known| known == path) {
        list.push(path.to_string());
    }
}

pub fn held<T: ?Sized>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(PoisonError::into_inner)
}

pub struct App {
    pub paths: Paths,
    pub log: Arc<Log>,
    pub speech: Speech,
    pub index: Arc<RomIndex>,
    pub tracker: Mutex<Tracker>,
    pub social: Arc<SocialClient>,
    pub crashes: Arc<Reporter>,
    pub live: Box<dyn Live>,
    pub desktop: Box<dyn Desktop>,
    pub launched: AtomicBool,
    pub tables: Kept<SpeciesTable>,
    pub pockets: Kept<ItemPockets>,
    pub names: Kept<SpeciesNames>,
    pub deleting: Mutex<()>,
    pub trading: Mutex<()>,
    pub edits: Arc<Edits>,
    pub trades: Trades,
    pub friend: Friend,
    pub updates: Arc<OnceLock<Arc<Updater>>>,
    picked: Mutex<Picked>,
    launching: Mutex<()>,
}

impl App {
    pub fn new(
        paths: Paths,
        live: Box<dyn Live>,
        desktop: Box<dyn Desktop>,
        social: SocialClient,
    ) -> Self {
        let social = Arc::new(social);
        let updates: Arc<OnceLock<Arc<Updater>>> = Arc::default();
        let known = Arc::clone(&updates);
        let crashes = Reporter::new(&paths.base, Arc::clone(&social), move || {
            known
                .get()
                .map_or_else(|| VERSION.into(), |updater| updater.version())
        });
        let drives = if paths.test_roms.is_some() {
            Vec::new()
        } else {
            pklab_rom::system::drives()
        };
        let edits = Arc::new(Edits::new(&paths));
        let trades = trades::open(&paths, &social, live.booth(), Arc::clone(&edits));
        let index = RomIndex::new(paths.file("rom_index.json"), paths.rom_folders(), drives);
        Self {
            log: Arc::new(Log::new(paths.file("detection.log"))),
            speech: Speech::new(paths.resource("data")),
            tracker: Mutex::new(Tracker::new(&paths.base)),
            crashes: Arc::new(crashes),
            social,
            index,
            live,
            desktop,
            paths,
            launched: AtomicBool::default(),
            tables: Kept::default(),
            pockets: Kept::default(),
            names: Kept::default(),
            deleting: Mutex::default(),
            trading: Mutex::default(),
            edits,
            trades,
            friend: Friend::default(),
            updates,
            picked: Mutex::default(),
            launching: Mutex::default(),
        }
    }

    pub fn picked(&self) -> MutexGuard<'_, Picked> {
        held(&self.picked)
    }

    pub fn launching(&self) -> MutexGuard<'_, ()> {
        held(&self.launching)
    }

    pub fn journal<T>(&self, rom: &str, mut work: impl FnMut(&mut Tracker) -> T) -> T {
        let mut done = None;
        self.live
            .journal(rom, &mut |tracker| done = Some(work(tracker)));
        done.unwrap_or_else(|| work(&mut held(&self.tracker)))
    }

    pub fn say(&self, text: &str) -> String {
        self.speech.say(text, &self.log)
    }

    pub fn rom_resources(&self) -> Resources {
        let charmap = self.paths.resource("map_cache/pokeplatinum/charmap.txt");
        let charmap = std::fs::read_to_string(charmap).unwrap_or_else(|error| {
            self.log.ignored(&error);
            String::new()
        });
        Resources {
            data: self.paths.resource("data"),
            lang: self.speech.dictionary(&self.log),
            charmap: pklab_rom::nds::text::Charmap::parse(&charmap),
        }
    }
}
