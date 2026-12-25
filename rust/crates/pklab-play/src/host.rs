use crate::cartridge::Model;
use chrono::{Datelike, Local, Timelike};
use pklab_live::ctr;
use pklab_live::gen2::maps::Cache;
use pklab_live::gen3::{self, maps::Log};
use pklab_live::live::{map_species_name, Host, Odds, Place, Throw};
use pklab_live::maps::{SharedBundle, Worker};
use pklab_live::mon::{Genes, Mon, Sex};
use pklab_live::nds::{maps4, maps5, Game as DsGame, Texts};
use pklab_live::tracker::Trainer;
use pklab_rom::capture::{self, Fighter, Gender};
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

pub type Fetch = Arc<dyn Fn(&str) -> Result<Option<Vec<u8>>, String> + Send + Sync>;

pub struct Station {
    rom: Option<PathBuf>,
    folders: Vec<PathBuf>,
    log: Log,
    worker: Worker,
    gen2: Cache,
    gen3: gen3::maps::Maps,
    gen4: maps4::Maps,
    gen5: maps5::Maps,
    ctr: ctr::maps::Maps,
}

impl Station {
    pub fn new(base: &Path, fetch: Fetch, log: Log) -> Self {
        let same = Arc::clone(&fetch);
        let found = move |url: &str| same(url)?.ok_or_else(|| format!("introuvable : {url}"));
        Self {
            rom: None,
            folders: vec![],
            log,
            worker: Worker::default(),
            gen2: Cache::default(),
            gen3: gen3::maps::Maps::new(base, Box::new(found)),
            gen4: maps4::Maps::new(base, Box::new(move |url| fetch(url))),
            gen5: maps5::Maps::new(base),
            ctr: ctr::maps::Maps::new(base),
        }
    }

    pub fn with_rom(mut self, rom: &Path) -> Self {
        match Model::of(rom) {
            Ok(Model::GameBoyAdvance) => self.gen3.set_rom(Some(rom.to_owned())),
            Ok(Model::NintendoDs) => {
                for game in DsGame::all() {
                    if let Some(game) = maps4::MapGame::of(game.key) {
                        self.gen4.set_rom(game, Some(rom.to_owned()));
                    }
                    if let Some(game) = maps5::MapGame::of(game.key) {
                        self.gen5.set_rom(game, Some(rom.to_owned()));
                    }
                }
            }
            _ => {}
        }
        self.rom = Some(rom.to_owned());
        self
    }

    pub fn with_folders(mut self, folders: Vec<PathBuf>) -> Self {
        self.folders = folders;
        self
    }

    pub fn gen4_maps(&self) -> maps4::Maps {
        self.gen4.clone()
    }
}

#[derive(Default)]
struct Land {
    cave: Option<bool>,
    encounters: Option<Map<String, Value>>,
    raw: Option<Value>,
}

impl Land {
    fn read(bundle: &Map<String, Value>) -> Self {
        let raw = bundle.get("gen4Raw");
        let raw = raw.filter(|raw| raw.as_object().is_some_and(|raw| !raw.is_empty()));
        Self {
            cave: bundle.get("cave").and_then(Value::as_bool),
            encounters: bundle.get("encounters").and_then(Value::as_object).cloned(),
            raw: raw.cloned(),
        }
    }
}

fn fighter(mon: &Mon) -> Fighter {
    Fighter {
        species: mon.species,
        level: mon.level,
        form: mon.form,
        pid: mon.pid,
        attack_speed: match mon.genes {
            Some(Genes::Dvs(spread)) => Some((spread.atk, spread.spe)),
            _ => None,
        },
        gender: mon.sex.map(|sex| match sex {
            Sex::Male => Gender::Male,
            Sex::Female => Gender::Female,
        }),
    }
}

impl Host for Station {
    fn gen2_map(
        &mut self,
        _game: &str,
        place: Place,
        time: u8,
    ) -> Result<Option<SharedBundle>, String> {
        let Some(rom) = &self.rom else {
            return Ok(None);
        };
        let maps = self.gen2.load(rom).map_err(|error| error.to_string())?;
        let map = u8::try_from(place.map).map_err(|error| error.to_string())?;
        let bundle = maps.map(|maps| maps.bundle(place.group, map, time, &map_species_name));
        Ok(match bundle {
            Some(Value::Object(bundle)) => Some(Arc::new(Mutex::new(bundle))),
            _ => None,
        })
    }

    fn gen3_map(&mut self, game: &str, place: Place) -> Result<Option<SharedBundle>, String> {
        let known = [
            gen3::Game::Emerald,
            gen3::Game::FireRed,
            gen3::Game::LeafGreen,
            gen3::Game::Ruby,
            gen3::Game::Sapphire,
        ];
        let Some(game) = known.into_iter().find(|known| known.key() == game) else {
            return Ok(None);
        };
        let map = u8::try_from(place.map).map_err(|error| error.to_string())?;
        let place = (place.group, map);
        let worker = Some(&self.worker);
        self.gen3
            .bundle(game, place, &self.folders, &self.log, worker)
    }

    fn odds(&mut self, throw: &Throw) -> Result<Odds, String> {
        let mut land = Land::default();
        if let Some(bundle) = throw.bundle {
            let bundle = bundle.lock().unwrap_or_else(PoisonError::into_inner);
            land = Land::read(&bundle);
        }
        let now = Local::now();
        let local = (now.month() as u8, now.hour() as u8);
        let clock = throw.clock.unwrap_or(local);
        let (month, hour) = match throw.gen {
            4 => (local.0, clock.1),
            5 => clock,
            _ => (
                local.0,
                ctr::maps::game_hour(throw.game, local.1, throw.shift),
            ),
        };
        if let Some((game, raw)) = maps4::MapGame::of(throw.game).zip(land.raw.as_ref()) {
            land.encounters = self.gen4.encounters(game, raw, hour)?;
        }
        let odds = capture::odds(&capture::Throw {
            gen: throw.gen,
            game: throw.game,
            rom: self.rom.as_deref(),
            foe: fighter(throw.foe),
            hp: throw.foe.hp,
            hp_max: throw.foe.hp_max.unwrap_or(0),
            lead: throw.lead.map(fighter),
            status: throw.status,
            balls: throw.balls.map(Vec::as_slice),
            owned: throw.owned,
            turns: throw.turns,
            fishing: throw.fishing,
            contest: throw.contest,
            safari: throw.safari,
            underwater: throw.underwater.as_ref().and_then(Value::as_bool),
            encounters: land.encounters.as_ref(),
            cave: land.cave,
            hour,
            month,
        });
        odds.map_err(|error| error.to_string())
    }

    fn log(&mut self, message: &str) {
        (self.log)(message);
    }

    fn nds_map(
        &mut self,
        game: &'static DsGame,
        zone: u16,
        month: Option<u8>,
    ) -> Result<Option<SharedBundle>, String> {
        let (folders, log, worker) = (&self.folders, &self.log, Some(&self.worker));
        if let Some(game) = maps4::MapGame::of(game.key) {
            return self.gen4.bundle(game, zone.into(), folders, log, worker);
        }
        let Some(game) = maps5::MapGame::of(game.key) else {
            return Ok(None);
        };
        let month = month.unwrap_or_else(|| Local::now().month() as u8);
        self.gen5
            .bundle(game, zone.into(), month, folders, log, worker)
    }

    fn battle_texts(&mut self, game: &'static DsGame) -> Arc<Texts> {
        let game = maps5::MapGame::of(game.key);
        game.map_or_else(Arc::default, |game| self.gen5.texts(game))
    }

    fn ctr_map(
        &mut self,
        game: &'static ctr::Game,
        zone: u16,
        shift: Option<u8>,
    ) -> Result<Option<SharedBundle>, String> {
        let Some((rom, map)) = self.rom.as_ref().zip(ctr::maps::MapGame::of(game.key)) else {
            return Ok(None);
        };
        let hour = ctr::maps::game_hour(game.key, Local::now().hour() as u8, shift);
        self.ctr.bundle(map, rom, zone, ctr::maps::is_night(hour))
    }

    fn trainer(
        &mut self,
        game: &'static DsGame,
        candidates: &[(u32, u32)],
        species: &[u16],
    ) -> Result<Option<Trainer>, String> {
        let game = maps5::MapGame::of(game.key);
        Ok(game.and_then(|game| self.gen5.trainer(game, candidates, species)))
    }
}
