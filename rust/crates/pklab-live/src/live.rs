use crate::ctr::{self, Game as CtrGame};
use crate::engine::{serialize_mon, species_data, species_name, Chart, Player, TypeOverrides};
use crate::held::held_item;
use crate::json::dumps;
use crate::maps::SharedBundle;
use crate::mon::{mon_key, Mon};
use crate::nds::{Cheat, Game as DsGame, Texts, Watch};
use crate::order::{keys, Refusal, Wish};
use crate::tracker::{BattleKind, Boxes, Seen, SoulPlace, Tracker, Trainer};
use crate::{gen2, gen3};
use serde_json::{json, Map, Value};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

const HEARTBEAT: f64 = 0.5;
const EMPTY_BEFORE_CLEAR: u32 = 4;
const IN_BATTLE_FOR: f64 = 5.0;
const PRESSURE: &str = "Pression";
const OWNED_FOR: f64 = 5.0;
const LAST_AREA: i64 = 999;
const ALONE_FOR: f64 = 3.0;
const CATCH_EVERY: f64 = 1.0;
const SPOT_AGE: f64 = 1.0;
const TRAINER_EVERY: f64 = 2.0;
const DS_RATIO: f64 = 0.6667;
const CTR_RATIO: f64 = 0.8333;

pub struct Settings<'a> {
    pub rom: Option<&'a str>,
    pub rom_card: Option<&'a str>,
    pub chart: Chart,
    pub shiny_threshold: u32,
    pub types: &'a TypeOverrides,
    pub season: Option<u8>,
    pub ratio: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Place {
    pub x: i32,
    pub y: i32,
    pub group: u8,
    pub map: u16,
}

pub type Balls = Vec<(u16, u16)>;

pub struct Throw<'a> {
    pub gen: u8,
    pub game: &'a str,
    pub foe: &'a Mon,
    pub lead: Option<&'a Mon>,
    pub status: u32,
    pub balls: Option<&'a Balls>,
    pub owned: Option<&'a BTreeSet<u16>>,
    pub turns: Option<u32>,
    pub fishing: Option<bool>,
    pub contest: bool,
    pub safari: bool,
    pub underwater: Option<Value>,
    pub bundle: Option<&'a SharedBundle>,
    pub clock: Option<(u8, u8)>,
    pub shift: Option<u8>,
}

pub type Odds = Option<Map<String, Value>>;

pub trait Host {
    fn gen2_map(
        &mut self,
        game: &str,
        place: Place,
        time: u8,
    ) -> Result<Option<SharedBundle>, String>;
    fn gen3_map(&mut self, game: &str, place: Place) -> Result<Option<SharedBundle>, String>;
    fn odds(&mut self, throw: &Throw) -> Result<Odds, String>;
    fn log(&mut self, message: &str);

    fn nds_map(
        &mut self,
        _game: &'static DsGame,
        _zone: u16,
        _month: Option<u8>,
    ) -> Result<Option<SharedBundle>, String> {
        Ok(None)
    }

    fn battle_texts(&mut self, _game: &'static DsGame) -> Arc<Texts> {
        Arc::default()
    }

    fn ctr_map(
        &mut self,
        _game: &'static CtrGame,
        _zone: u16,
        _shift: Option<u8>,
    ) -> Result<Option<SharedBundle>, String> {
        Ok(None)
    }

    fn trainer(
        &mut self,
        _game: &'static DsGame,
        _candidates: &[(u32, u32)],
        _species: &[u16],
    ) -> Result<Option<Trainer>, String> {
        Ok(None)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CtrAct {
    Give(Cheat),
    Heal,
    ToggleExpAll,
}

struct Catch {
    gen: u8,
    balls: Option<Balls>,
    owned: Option<BTreeSet<u16>>,
    status: u32,
    fishing: Option<bool>,
    contest: bool,
    safari: bool,
}

enum Storage<'a> {
    Ds(&'a [u8]),
    Ctr(&'static CtrGame, RefCell<&'a mut dyn ctr::Memory>),
}

#[derive(Default)]
struct Console<'a> {
    zone: Option<u16>,
    in_field: Option<bool>,
    boxes: Option<(Storage<'a>, u32)>,
    uncatchable: bool,
    handheld_capture: Option<bool>,
    handheld_boxes: Option<&'a [Mon]>,
}

struct Scene {
    game: &'static str,
    entries: Vec<(String, Mon)>,
    players: Vec<Player>,
    battle: Option<BattleKind>,
    foes: Vec<Mon>,
    trainer: Option<Trainer>,
    catch: Catch,
}

#[derive(Default)]
struct Minimap {
    game: Option<&'static str>,
    map: Option<(u8, u16)>,
    bundle: Option<SharedBundle>,
    place: Option<Place>,
    pending: Option<Place>,
    time: Option<u8>,
}

type Glance = (u16, u16, u32);
type Moves = (Option<[u16; 4]>, Option<[u8; 4]>);
type Held = (Option<Balls>, Option<BTreeSet<u16>>);

#[derive(PartialEq)]
struct Signature {
    foes: Vec<(String, Glance)>,
    status: u32,
    balls: Option<Balls>,
    players: Vec<Glance>,
    moves: Vec<Moves>,
    game: &'static str,
    battle: Option<BattleKind>,
    turns: Option<(Option<u32>, Option<String>)>,
    map: Option<Value>,
    foes_in: Vec<usize>,
    mine_in: Vec<usize>,
    unseen: usize,
    bench: Vec<(u16, u16)>,
}

pub struct State {
    pub tracker: Tracker,
    pub in_field: bool,
    tick: u64,
    signature: Option<Signature>,
    written: f64,
    output: Option<Vec<u8>>,
    players: Vec<Player>,
    empty: u32,
    order: Vec<String>,
    battle: Option<(BattleKind, f64)>,
    flagged: Option<f64>,
    minimap: Minimap,
    pub watch: Watch,
    trainer: Option<Trainer>,
    trainer_tried: f64,
    held: Held,
    held_at: f64,
    clock: Option<(u8, u8)>,
    pub ctr: ctr::Reader,
    spot: Option<(ctr::Spot, f64)>,
    shifts: BTreeMap<&'static str, u8>,
    owned: Option<(BTreeSet<u16>, f64)>,
    alone: Option<f64>,
}

fn glance(mon: &Mon) -> Glance {
    (mon.species, mon.hp, mon.status)
}

pub(crate) fn players(mons: Vec<Mon>, settings: &Settings) -> Vec<Player> {
    let numbered = mons.into_iter().enumerate();
    numbered
        .filter_map(|(i, mon)| {
            let kind = species_data(mon.species, mon.form, settings.chart, settings.types)?;
            let label = (i + 1).to_string();
            Some(Player { label, mon, kind })
        })
        .collect()
}

fn entries(mons: &[Mon], battle: Option<BattleKind>) -> Vec<(String, Mon)> {
    let numbered = mons.iter().cloned().zip(1..);
    match battle {
        Some(BattleKind::Trainer) => numbered.map(|(mon, i)| (i.to_string(), mon)).collect(),
        Some(BattleKind::Wild) => mons
            .iter()
            .take(1)
            .map(|m| ("Wild".into(), m.clone()))
            .collect(),
        None => vec![],
    }
}

fn numbered(foes: &[Mon], battle: Option<BattleKind>) -> Vec<(String, Mon)> {
    match (battle, foes.len()) {
        (None, _) => vec![],
        (Some(BattleKind::Wild), 1) => entries(foes, battle),
        _ => entries(foes, Some(BattleKind::Trainer)),
    }
}

fn target(foes: &[Mon]) -> Option<&Mon> {
    match foes {
        [only] => Some(only),
        _ => match standing(foes.iter()).as_slice() {
            [(_, only)] => Some(*only),
            _ => None,
        },
    }
}

pub fn numbers(raw: &[u8], last: u16) -> BTreeSet<u16> {
    let bit = |number: &u16| {
        let index = usize::from(number - 1);
        raw.get(index >> 3)
            .is_some_and(|byte| byte >> (index & 7) & 1 == 1)
    };
    (1..=last).filter(bit).collect()
}

fn owned_species(raw: &[u8], last: u16, players: &[Player]) -> Option<BTreeSet<u16>> {
    believed(numbers(raw, last), players)
}

fn believed(owned: BTreeSet<u16>, players: &[Player]) -> Option<BTreeSet<u16>> {
    let mine: BTreeSet<u16> = players.iter().map(|player| player.mon.species).collect();
    let sound = 2 * mine.intersection(&owned).count() >= mine.len();
    sound.then_some(owned)
}

fn is_down(mon: &Mon) -> bool {
    mon.hp_max.is_some_and(|most| most > 0) && mon.hp == 0
}

pub(crate) fn visible_foes(entries: &[(String, Mon)], battle: Option<BattleKind>) -> Vec<usize> {
    let mons = || entries.iter().map(|(_, mon)| mon).enumerate();
    let alive = mons().filter(|(_, mon)| !is_down(mon));
    if battle == Some(BattleKind::Trainer) {
        let shown = alive.filter(|(_, mon)| mon.announced.unwrap_or(mon.active));
        return shown.map(|(i, _)| i).collect();
    }
    let alive: Vec<usize> = alive.map(|(i, _)| i).collect();
    if entries.len() > 1 && !alive.is_empty() {
        alive
    } else {
        (0..entries.len()).collect()
    }
}

fn standing<'a>(mons: impl Iterator<Item = &'a Mon>) -> Vec<(usize, &'a Mon)> {
    mons.enumerate().filter(|(_, mon)| mon.hp > 0).collect()
}

fn active_or(mons: &[(usize, &Mon)], other: impl Fn(&Mon) -> bool) -> Vec<usize> {
    let pick = |test: &dyn Fn(&Mon) -> bool| -> Vec<usize> {
        let found = mons.iter().filter(|(_, mon)| test(mon));
        found.map(|(i, _)| *i).collect()
    };
    let active = pick(&|mon| mon.active);
    if active.is_empty() {
        pick(&other)
    } else {
        active
    }
}

pub(crate) fn game_ratio(game: &str, chosen: Option<f64>) -> f64 {
    if let Some(ratio) = chosen {
        ratio
    } else if DsGame::of(game).is_some() {
        DS_RATIO
    } else if CtrGame::of(game).is_some() {
        CTR_RATIO
    } else if matches!(game, "GOLD" | "SILVER" | "CRYSTAL") {
        1.1111
    } else {
        1.5
    }
}

pub fn soul_zone(bundle: &Map<String, Value>) -> Option<i64> {
    let area = bundle.get("soulArea")?.as_i64()?;
    (0..LAST_AREA).contains(&area).then_some(area + 1)
}

fn species_label(species: u16) -> String {
    species_name(species).map_or_else(|| format!("#{species}"), Into::into)
}

pub fn map_species_name(species: u16) -> String {
    species_label(species)
}

fn with_bundle<T>(
    bundle: Option<&SharedBundle>,
    read: impl FnOnce(&Map<String, Value>) -> Option<T>,
) -> Option<T> {
    let bundle = bundle?.lock().unwrap_or_else(|broken| broken.into_inner());
    read(&bundle)
}

fn text(bundle: &Map<String, Value>, key: &str) -> Option<String> {
    let found = bundle.get(key)?.as_str()?;
    (!found.is_empty()).then(|| found.to_string())
}

impl State {
    pub fn new(tracker: Tracker) -> Self {
        Self {
            tracker,
            in_field: false,
            tick: 0,
            signature: None,
            written: 0.0,
            output: None,
            players: vec![],
            empty: 0,
            order: vec![],
            battle: None,
            flagged: None,
            minimap: Minimap::default(),
            watch: Watch::default(),
            trainer: None,
            trainer_tried: 0.0,
            held: (None, None),
            held_at: 0.0,
            clock: None,
            ctr: ctr::Reader::default(),
            spot: None,
            shifts: BTreeMap::new(),
            owned: None,
            alone: None,
        }
    }

    pub fn forget(&mut self) {
        self.signature = None;
        self.output = None;
        self.players.clear();
        self.order.clear();
        let time = self.minimap.time;
        self.minimap = Minimap {
            time,
            ..Minimap::default()
        };
        self.watch = Watch::default();
        self.ctr = ctr::Reader::default();
        self.lose_spot();
        self.held = (None, None);
        self.held_at = 0.0;
        self.owned = None;
        self.alone = None;
    }

    pub fn spot(&self, now: f64) -> Option<ctr::Spot> {
        let (spot, read) = self.spot?;
        (now - read < SPOT_AGE).then_some(spot)
    }

    pub fn lose_spot(&mut self) {
        self.spot = None;
    }

    pub fn redraw(&mut self) {
        self.minimap.map = None;
    }

    pub fn clock(&self) -> Option<(u8, u8)> {
        self.clock
    }

    pub fn owned(&self, now: f64) -> Option<&BTreeSet<u16>> {
        let (owned, seen) = self.owned.as_ref()?;
        (now - seen < OWNED_FOR).then_some(owned)
    }

    pub fn output(&self) -> Option<&[u8]> {
        self.output.as_deref()
    }

    pub fn place(&self) -> Option<Place> {
        self.minimap.place
    }

    pub fn map_game(&self) -> Option<&'static str> {
        self.minimap.game
    }

    pub fn bundle(&self) -> Option<&SharedBundle> {
        self.minimap.bundle.as_ref()
    }

    pub fn has_team(&self) -> bool {
        !self.players.is_empty()
    }

    pub fn is_new_run(&self, now: f64) -> bool {
        self.alone.is_some_and(|since| now - since > ALONE_FOR)
    }

    fn follow_run(&mut self, alone: bool, now: f64) {
        self.alone = alone.then(|| self.alone.unwrap_or(now));
    }

    pub fn in_battle(&self, now: f64) -> bool {
        self.shows_battle(now) || self.flagged.is_some_and(|seen| now - seen < IN_BATTLE_FOR)
    }

    pub fn shows_battle(&self, now: f64) -> bool {
        self.battle
            .is_some_and(|(_, seen)| now - seen < IN_BATTLE_FOR)
    }

    pub fn gen2(
        &mut self,
        snapshot: &gen2::Snapshot,
        settings: &Settings,
        host: &mut dyn Host,
        now: f64,
    ) {
        let field = snapshot.0.as_ref();
        let game = field.map_or("CRYSTAL", |field| field.game.key());
        let mons = |raw: &[gen2::RawMon]| raw.iter().map(gen2::finalize).collect::<Vec<Mon>>();
        let players = players(field.map_or(vec![], |field| mons(&field.player)), settings);
        let foes = field.map_or(vec![], |field| mons(&field.enemy));
        let battle = field.and_then(|field| field.battle);
        let battle = battle
            .filter(|_| !foes.is_empty())
            .map(|battle| match battle {
                gen2::Battle::Wild => BattleKind::Wild,
                gen2::Battle::Trainer => BattleKind::Trainer,
            });
        let balls = field.and_then(|field| field.balls.as_ref());
        let widen = |balls: &Vec<(u8, u8)>| {
            let balls = balls.iter();
            balls.map(|(a, b)| (u16::from(*a), u16::from(*b))).collect()
        };
        let catch = Catch {
            gen: 2,
            balls: balls.map(widen),
            owned: field.and_then(|field| owned_species(&field.owned, 251, &players)),
            status: foes.first().map_or(0, |foe| foe.status),
            fishing: field.and_then(gen2::Field::fishing),
            contest: field.and_then(gen2::Field::contest).unwrap_or(false),
            safari: false,
        };
        let scene = Scene {
            game,
            entries: entries(&foes, battle),
            players,
            battle,
            foes: vec![],
            trainer: None,
            catch,
        };
        let time = field.map_or(1, |field| field.time_of_day);
        let time = if time > 2 { 1 } else { time };
        if self.minimap.time != Some(time) {
            self.minimap.time = Some(time);
            if self.minimap.game == Some(game) {
                self.minimap.map = None;
            }
        }
        self.follow_run(field.is_some_and(|field| field.alone), now);
        let place = field.and_then(|field| field.position).map(|at| Place {
            x: at.x.into(),
            y: at.y.into(),
            group: at.group,
            map: at.map.into(),
        });
        let console = Console {
            uncatchable: field.is_some_and(gen2::Field::uncatchable),
            handheld_capture: Some(field.is_some_and(|field| field.capture_success)),
            handheld_boxes: field.and_then(|field| field.capture_boxes.as_deref()),
            ..Console::default()
        };
        if self.needs_battle_map(battle) {
            self.minimap.pending = place;
            self.follow_map(game, place, host, |host, place| {
                host.gen2_map(game, place, time)
            });
            self.publish_from(console, scene, settings, host, now);
        } else {
            self.publish_from(console, scene, settings, host, now);
            self.follow_map(game, place, host, |host, place| {
                host.gen2_map(game, place, time)
            });
        }
    }

    pub fn gen3(
        &mut self,
        snapshot: &gen3::Snapshot,
        settings: &Settings,
        host: &mut dyn Host,
        now: f64,
    ) {
        let mons = |raw: &[gen3::Shown]| -> Vec<Mon> {
            raw.iter()
                .map(|mon| gen3::finalize(mon, settings.shiny_threshold))
                .collect()
        };
        let players = players(mons(&snapshot.player), settings);
        let foes = mons(&snapshot.enemy);
        let marked = foes.iter().zip(&snapshot.enemy).map(|(foe, raw)| Mon {
            active: raw.stages.is_some(),
            announced: raw.announced.then_some(true),
            ..foe.clone()
        });
        let shown: Vec<Mon> = marked.collect();
        let trainer = snapshot.fight.is_some_and(|fight| fight.trainer);
        let battle = (!foes.is_empty()).then_some(if trainer {
            BattleKind::Trainer
        } else {
            BattleKind::Wild
        });
        let game = gen3::Game::from_code(&snapshot.code).map_or("EMERALD", gen3::Game::key);
        let bag = snapshot.bag.as_ref();
        let catch = Catch {
            gen: 3,
            balls: bag.map(|bag| bag.balls.clone()),
            owned: bag.and_then(|bag| owned_species(&bag.owned, 386, &players)),
            status: foes.first().map_or(0, |foe| foe.status),
            fishing: None,
            contest: false,
            safari: snapshot.fight.is_some_and(|fight| fight.safari),
        };
        let scene = Scene {
            game,
            entries: entries(&shown, battle),
            players,
            battle,
            foes,
            trainer: None,
            catch,
        };
        let begun = |at: gen3::Position| (at.group, at.map, at.x, at.y) != (0, 0, 0, 0);
        let alone = snapshot.player.is_empty() && snapshot.position.is_some_and(begun);
        self.follow_run(alone, now);
        let place = snapshot.position.map(|at| Place {
            x: at.x.into(),
            y: at.y.into(),
            group: at.group,
            map: at.map.into(),
        });
        let console = Console {
            uncatchable: snapshot.uncatchable,
            handheld_capture: Some(snapshot.capture_success),
            handheld_boxes: snapshot.capture_boxes.as_deref(),
            ..Console::default()
        };
        if self.needs_battle_map(battle) {
            self.minimap.pending = place;
            self.follow_map(game, place, host, |host, place| host.gen3_map(game, place));
            self.publish_from(console, scene, settings, host, now);
        } else {
            self.publish_from(console, scene, settings, host, now);
            self.follow_map(game, place, host, |host, place| host.gen3_map(game, place));
        }
    }

    pub fn nds(&mut self, ram: &[u8], settings: &Settings, host: &mut dyn Host, now: f64) {
        let shiny = settings.shiny_threshold;
        let Some(snapshot) = self.watch.tick(ram, shiny, host, now) else {
            return;
        };
        let Some(reader) = &mut self.watch.reader else {
            return;
        };
        let (game, at, foes) = (reader.game, snapshot.party_at, snapshot.foes);
        let nobody = snapshot.party.is_empty();
        let players = players(snapshot.party, settings);
        self.flagged = snapshot.in_battle.then_some(now);
        let fighting = !foes.is_empty();
        let alone = matches!(foes.as_slice(), [foe] if foe.active && foe.announced.is_none());
        let battle = fighting.then(|| {
            if reader.is_wild(ram, &foes, at).unwrap_or(alone) {
                BattleKind::Wild
            } else {
                BattleKind::Trainer
            }
        });
        if battle != Some(BattleKind::Trainer) || game.gen != 5 {
            self.trainer = None;
            self.trainer_tried = 0.0;
        } else if self.trainer.is_none() && now - self.trainer_tried >= TRAINER_EVERY {
            self.trainer_tried = now;
            let species: Vec<u16> = foes.iter().map(|foe| foe.species).collect();
            match host.trainer(game, &reader.trainer_candidates(ram), &species) {
                Ok(trainer) => self.trainer = trainer,
                Err(error) => host.log(&format!("[Dresseur] {error}")),
            }
        }
        if now - self.held_at >= CATCH_EVERY {
            self.held_at = now;
            self.held = (reader.balls(ram, at), reader.owned(ram, at));
        }
        let target = target(&foes).filter(|_| battle == Some(BattleKind::Wild));
        let (balls, owned) = self.held.clone();
        let catch = Catch {
            gen: game.gen,
            balls,
            owned: owned.and_then(|owned| believed(owned, &players)),
            status: target.map_or(0, |foe| foe.status),
            fishing: None,
            contest: false,
            safari: false,
        };
        let entries = numbered(&foes, battle);
        let place = reader.location(ram, at);
        let clock = reader.clock(ram, now);
        let is_naming = reader.may_be_naming(ram, at);
        self.follow_run(nobody && place.is_some(), now);
        let scene = Scene {
            game: game.key,
            entries,
            players,
            battle,
            foes: vec![],
            trainer: self.trainer.clone(),
            catch,
        };
        let console = Console {
            zone: place.map(|place| place.zone).filter(|_| game.is_sequel()),
            in_field: Some(self.in_field && !is_naming),
            boxes: Some((Storage::Ds(ram), at)),
            ..Console::default()
        };
        self.publish_from(console, scene, settings, host, now);
        self.clock = clock;
        let month = clock.map(|(month, _)| month).filter(|_| game.gen == 5);
        let season = settings.season.filter(|_| game.gen == 5);
        let month = season.map(|season| season + 1).or(month);
        let place = place.map(|place| Place {
            x: place.x.into(),
            y: place.y.into(),
            group: month.unwrap_or(0),
            map: place.zone,
        });
        self.follow_map(game.key, place, host, |host, place| {
            host.nds_map(
                game,
                place.map,
                Some(place.group).filter(|month| *month != 0),
            )
        });
    }

    pub fn ctr(
        &mut self,
        memory: &mut dyn ctr::Memory,
        title: Option<u64>,
        settings: &Settings,
        host: &mut dyn Host,
        now: f64,
    ) {
        let settings = &Settings {
            chart: Chart::Gen6,
            season: None,
            ..*settings
        };
        self.lose_spot();
        let Some((game, found)) = self.ctr.watch(title, now) else {
            return;
        };
        if found {
            host.log(&format!("[3DS] {} détecté", game.key));
        }
        let Some(snapshot) = self.ctr.snapshot(memory, now) else {
            return;
        };
        self.spot = self.ctr.spot(memory).map(|spot| (spot, now));
        let begun = snapshot.zone.is_some_and(|zone| zone != 0);
        self.follow_run(begun && snapshot.party.is_empty(), now);
        let players = players(snapshot.party, settings);
        let foes = snapshot.foes;
        let alone = matches!(foes.as_slice(), [foe] if foe.active);
        let battle = (!foes.is_empty()).then(|| {
            if snapshot.wild.unwrap_or(alone) {
                BattleKind::Wild
            } else {
                BattleKind::Trainer
            }
        });
        if now - self.held_at >= CATCH_EVERY {
            self.held_at = now;
            let held = self.ctr.held(memory);
            self.held = (held.balls, held.owned);
            if let Some(shift) = held.shift {
                self.shifts.insert(game.key, shift);
            }
        }
        let target = target(&foes).filter(|_| battle == Some(BattleKind::Wild));
        let (balls, owned) = self.held.clone();
        let catch = Catch {
            gen: game.gen,
            balls,
            owned: owned.and_then(|owned| believed(owned, &players)),
            status: target.map_or(0, |foe| foe.status),
            fishing: None,
            contest: false,
            safari: false,
        };
        let scene = Scene {
            game: game.key,
            entries: numbered(&foes, battle),
            players,
            battle,
            foes: vec![],
            trainer: None,
            catch,
        };
        self.clock = None;
        let console = Console {
            in_field: Some(self.in_field && battle.is_none() && self.ctr.is_free(memory)),
            boxes: Some((Storage::Ctr(game, RefCell::new(memory)), game.party)),
            ..Console::default()
        };
        self.publish_from(console, scene, settings, host, now);
        let shown = self.minimap.bundle.is_some() && self.minimap.game == Some(game.key);
        if battle.is_some() && shown {
            return;
        }
        let place = snapshot.zone.map(|zone| Place {
            x: 0,
            y: 0,
            group: 0,
            map: zone,
        });
        let shift = self.shifts.get(game.key).copied();
        let last = self.minimap.bundle.clone().filter(|_| shown);
        self.follow_map(game.key, place, host, |host, place| {
            Ok(host.ctr_map(game, place.map, shift)?.or(last))
        });
    }

    pub fn ctr_act(
        &mut self,
        memory: &mut dyn ctr::Memory,
        act: CtrAct,
        now: f64,
    ) -> Result<Option<bool>, ctr::Failure> {
        let found = self.ctr.game().is_some();
        match act {
            CtrAct::Heal if self.in_battle(now) => return Err(ctr::Failure::InBattle),
            CtrAct::Give(_) if !found => return Err(ctr::Failure::NoGame),
            _ if !found || self.players.is_empty() => return Err(ctr::Failure::NoPlayer),
            _ => {}
        }
        match act {
            CtrAct::Give(cheat) => self.ctr.cheat(memory, cheat).map(|()| None),
            CtrAct::Heal => self.ctr.heal_party(memory).map(|()| None),
            CtrAct::ToggleExpAll => {
                let on = !self.ctr.exp_all(memory).ok_or(ctr::Failure::Read)?;
                self.ctr.set_exp_all(memory, on).map(|()| Some(on))
            }
        }
    }

    fn needs_battle_map(&self, battle: Option<BattleKind>) -> bool {
        battle == Some(BattleKind::Wild) && self.tracker.soul_is_active()
    }

    fn follow_map(
        &mut self,
        game: &'static str,
        place: Option<Place>,
        host: &mut dyn Host,
        fetch: impl FnOnce(&mut dyn Host, Place) -> Result<Option<SharedBundle>, String>,
    ) {
        let minimap = &mut self.minimap;
        let Some(place) = place else {
            minimap.place = None;
            minimap.pending = None;
            return;
        };
        if minimap.game != Some(game) {
            minimap.game = Some(game);
            minimap.map = None;
            minimap.bundle = None;
        }
        if minimap.pending != Some(place) {
            minimap.pending = Some(place);
            return;
        }
        let same_map = minimap.map == Some((place.group, place.map));
        let outside = with_bundle(minimap.bundle.as_ref(), |bundle| {
            let number = |key: &str| bundle.get(key).and_then(Value::as_i64).unwrap_or(0);
            let (width, height) = (number("width"), number("height"));
            let x = i64::from(place.x) - number("originX");
            let y = i64::from(place.y) - number("originY");
            let inside = (0..width).contains(&x) && (0..height).contains(&y);
            Some(width != 0 && height != 0 && !inside)
        });
        if same_map && outside == Some(true) {
            return;
        }
        minimap.place = Some(place);
        if same_map {
            return;
        }
        minimap.map = Some((place.group, place.map));
        minimap.bundle = fetch(host, place).unwrap_or_else(|error| {
            host.log(&format!("Erreur rendu minimap: {error}"));
            None
        });
    }

    fn publish_from(
        &mut self,
        console: Console,
        scene: Scene,
        settings: &Settings,
        host: &mut dyn Host,
        now: f64,
    ) {
        let Scene {
            game,
            entries,
            mut players,
            battle,
            foes,
            trainer,
            catch,
        } = scene;
        self.battle = battle.map(|battle| (battle, now));
        self.owned = catch.owned.clone().map(|owned| (owned, now));
        players.retain(|player| {
            player.is_known()
                || (catch.gen == 3 && player.mon.species == 292 && player.mon.hp_max == Some(1))
        });
        self.keep_order(&mut players, battle.is_some());
        let visible = visible_foes(&entries, battle);
        let visible: Vec<(usize, &str, &Mon)> = entries
            .iter()
            .enumerate()
            .filter(|(i, _)| visible.contains(i))
            .map(|(i, (label, mon))| (i, label.as_str(), mon))
            .collect();
        let bundle = self.minimap.bundle.clone();
        let area = with_bundle(bundle.as_ref(), |bundle| {
            text(bundle, "displayName").or_else(|| text(bundle, "name"))
        });
        let zone = console.zone.map(i64::from);
        let label = with_bundle(bundle.as_ref(), |bundle| {
            let here = zone.map(|zone| format!("G5_ZONE_{zone}"));
            let same = here.is_none() || text(bundle, "name") == here;
            text(bundle, "displayName").filter(|_| same)
        });
        let (source, reader) = (console.boxes, self.watch.reader.as_ref());
        let matches = |targets: &HashMap<u32, u16>| match source.as_ref()? {
            (Storage::Ds(ram), party) => reader?.boxed_matches(ram, *party, targets),
            (Storage::Ctr(game, memory), _) => {
                game.boxed_matches(&mut **memory.borrow_mut(), targets)
            }
        };
        let has_soul_map = catch.gen > 3 || self.minimap.place.is_some();
        let soul = SoulPlace {
            zone: zone
                .or_else(|| with_bundle(bundle.as_ref().filter(|_| has_soul_map), soul_zone))
                .filter(|_| !console.uncatchable),
            label: label.as_deref(),
            in_field: console.in_field.unwrap_or(self.in_field),
            boxes: source.as_ref().map(|(_, party)| Boxes {
                party: *party,
                matches: &matches,
            }),
        };
        let seen = Seen {
            entries: entries.iter().map(|(_, mon)| mon).collect(),
            visible: Some(visible.iter().map(|(_, _, mon)| *mon).collect()),
            foes: foes.iter().collect(),
            party: players.iter().map(|player| &player.mon).collect(),
            battle,
            area: area.as_deref(),
            game: Some(game),
            trainer: trainer.as_ref(),
            soul,
            handheld_capture: console.handheld_capture,
            handheld_boxes: console.handheld_boxes,
        };
        if let Err(error) = self.tracker.update(settings.rom, &seen, now) {
            host.log(&format!("[Journal] {error}"));
        }
        drop(seen);
        let players = self.steady(players);

        let me = battle.and_then(|_| self.tracker.fight(false, false).1);
        let (mut foes_in, mut mine_in, mut sent_in) = (vec![], vec![], vec![]);
        if battle.is_some() {
            foes_in = active_or(&standing(visible.iter().map(|(_, _, mon)| *mon)), |_| true);
            let mine = standing(players.iter().map(|player| &player.mon));
            mine_in = active_or(&mine, |mon| me.is_some_and(|me| mon_key(mon) == me));
            sent_in = active_or(&mine, |mon| catch.gen < 4 && mon.stages.is_some());
        }
        if sent_in.is_empty() {
            sent_in.clone_from(&mine_in);
        }
        let known = if battle == Some(BattleKind::Trainer) {
            self.tracker.seen_foes()
        } else {
            &[]
        };
        let shown = |i: usize| visible.iter().any(|(slot, _, _)| *slot == i);
        let bench: Vec<&(String, Mon)> = entries
            .iter()
            .enumerate()
            .filter(|(i, (_, mon))| known.contains(&mon_key(mon)) && !shown(*i))
            .map(|(_, entry)| entry)
            .collect();
        let unseen = entries.len().min(6);
        let unseen = unseen.saturating_sub(visible.len() + bench.len());

        let turns = || {
            let (turns, me) = self.tracker.fight(false, false);
            (turns, me.map(String::from))
        };
        let signature = Signature {
            foes: visible
                .iter()
                .map(|(_, label, mon)| (label.to_string(), glance(mon)))
                .collect(),
            status: catch.status,
            balls: catch.balls.clone(),
            players: players.iter().map(|player| glance(&player.mon)).collect(),
            moves: players
                .iter()
                .filter(|_| battle.is_some() && DsGame::of(game).is_some_and(DsGame::is_sequel))
                .map(|player| (player.mon.moves, player.mon.pp))
                .collect(),
            game,
            battle,
            turns: (battle == Some(BattleKind::Wild)).then(turns),
            map: with_bundle(bundle.as_ref(), |bundle| bundle.get("name").cloned()),
            foes_in,
            mine_in,
            unseen,
            bench: bench.iter().map(|(_, m)| (m.species, m.hp)).collect(),
        };
        if self.signature.as_ref() == Some(&signature) && now - self.written < HEARTBEAT {
            return;
        }
        self.written = now;
        self.tick += 1;
        let show = |label: &str, mon: &Mon, players: Option<&[Player]>| {
            let mut row = serialize_mon(label, mon, settings.chart, settings.types, players)?;
            row.extend(held_item(game, mon).map(|item| ("item".into(), item)));
            Some(row)
        };
        let mut mons: Vec<_> = visible
            .iter()
            .map(|(_, label, mon)| show(label, mon, Some(&players)))
            .collect();
        if battle == Some(BattleKind::Wild) {
            let targets: Vec<usize> = if visible.len() == 1 {
                vec![0]
            } else {
                let alive = standing(visible.iter().map(|(_, _, mon)| *mon));
                alive.into_iter().map(|(i, _)| i).collect()
            };
            let alone = targets.len() == 1;
            let underwater = with_bundle(bundle.as_ref(), |b| b.get("underwater").cloned());
            for (i, (_, _, foe)) in visible.iter().enumerate() {
                let Some(Some(row)) = mons.get_mut(i).filter(|_| targets.contains(&i)) else {
                    continue;
                };
                let presses = |mon: &Mon| mon.ability == Some(PRESSURE);
                let pressed = players.iter().any(|player| presses(&player.mon));
                let (turns, active) = self.tracker.fight(presses(foe), pressed);
                let mut mine = players.iter().map(|player| &player.mon);
                let lead = mine
                    .clone()
                    .find(|mon| active.is_some_and(|key| !key.is_empty() && mon_key(mon) == key))
                    .or_else(|| mine.find(|mon| mon.hp > 0));
                let throw = Throw {
                    gen: catch.gen,
                    game,
                    foe,
                    lead,
                    status: if alone { catch.status } else { foe.status },
                    balls: catch.balls.as_ref(),
                    owned: catch.owned.as_ref(),
                    turns,
                    fishing: catch.fishing,
                    contest: catch.contest,
                    safari: catch.safari,
                    underwater: underwater.clone(),
                    bundle: bundle.as_ref(),
                    clock: self.clock,
                    shift: self.shifts.get(game).copied(),
                };
                match shown_odds(throw, host) {
                    Ok(odds) => {
                        row.insert("catch".into(), json!(odds));
                    }
                    Err(error) => host.log(&format!("[Capture] {error}")),
                }
            }
        }
        let mut mine: Vec<_> = players
            .iter()
            .map(|player| show(&player.label, &player.mon, None))
            .collect();
        for (rows, inside) in [(&mut mons, &signature.foes_in), (&mut mine, &sent_in)] {
            for i in inside {
                if let Some(Some(row)) = rows.get_mut(*i) {
                    row.insert("active".into(), true.into());
                }
            }
        }
        let names = keys(players.iter().map(|player| &player.mon));
        for (row, name) in mine.iter_mut().zip(names) {
            if let Some(row) = row {
                row.insert("key".into(), name.into());
            }
        }
        let bench = bench.iter().map(|(label, mon)| show(label, mon, None));
        let bench: Vec<_> = bench.flatten().collect();
        let mons: Vec<_> = mons.into_iter().flatten().collect();
        let mine: Vec<_> = mine.into_iter().flatten().collect();
        self.output = Some(dumps(&json!({
            "game": game,
            "romFiche": settings.rom_card,
            "updated": now as i64,
            "tick": self.tick,
            "battleType": battle.map(BattleKind::key),
            "mons": mons,
            "playerMons": mine,
            "foeBench": bench,
            "foeUnseen": unseen,
            "gameRatio": game_ratio(game, settings.ratio),
        })));
        self.signature = Some(signature);
    }

    fn keep_order(&mut self, players: &mut [Player], fighting: bool) {
        let now = keys(players.iter().map(|player| &player.mon));
        if !fighting {
            if !now.is_empty() {
                self.order = now;
            }
            return;
        }
        let place = |key: &String| self.order.iter().position(|known| known == key);
        let places: Vec<usize> = now.iter().filter_map(place).collect();
        let same = places.len() == now.len() && now.len() == self.order.len();
        if !same || places.is_sorted() {
            return;
        }
        let labels: Vec<String> = players.iter().map(|player| player.label.clone()).collect();
        let mut sorted: Vec<_> = places.into_iter().zip(players.iter().cloned()).collect();
        sorted.sort_by_key(|(place, _)| *place);
        for ((old, (_, player)), label) in players.iter_mut().zip(sorted).zip(labels) {
            *old = Player { label, ..player };
        }
    }

    pub fn ctr_reorder(
        &mut self,
        memory: &mut dyn ctr::Memory,
        wish: &Wish,
        now: f64,
    ) -> Result<(), Refusal> {
        if self.in_battle(now) {
            return Err(Refusal::InBattle);
        }
        self.ctr.reorder(memory, wish)
    }

    fn steady(&mut self, players: Vec<Player>) -> Vec<Player> {
        if !players.is_empty() {
            self.players.clone_from(&players);
            self.empty = 0;
            return players;
        }
        self.empty = self.empty.saturating_add(1);
        if self.empty < EMPTY_BEFORE_CLEAR {
            return self.players.clone();
        }
        self.players.clear();
        self.order.clear();
        players
    }
}

fn shown_odds(throw: Throw, host: &mut dyn Host) -> Result<Odds, String> {
    let odds = host.odds(&throw)?;
    let has_balls = |odds: &Map<String, Value>| {
        let balls = odds.get("balls").and_then(Value::as_array);
        balls.is_some_and(|balls| !balls.is_empty())
    };
    let missing = |odds: &Map<String, Value>| !odds.is_empty() && !has_balls(odds);
    if !odds.as_ref().is_some_and(missing) {
        return Ok(odds);
    }
    let reason = if throw.balls.is_none() {
        "unread"
    } else {
        "none"
    };
    let plain = vec![(if throw.gen == 2 { 5 } else { 4 }, 1)];
    let odds = host.odds(&Throw {
        balls: Some(&plain),
        ..throw
    })?;
    Ok(odds.map(|mut odds| {
        if !odds.is_empty() {
            odds.insert("noBall".into(), reason.into());
        }
        odds
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mon::{Genes, Spread};

    struct Fixed(bool);

    impl Host for Fixed {
        fn gen2_map(&mut self, _: &str, _: Place, _: u8) -> Result<Option<SharedBundle>, String> {
            Ok(None)
        }

        fn gen3_map(&mut self, _: &str, _: Place) -> Result<Option<SharedBundle>, String> {
            Ok(None)
        }

        fn odds(&mut self, throw: &Throw) -> Result<Odds, String> {
            let held = throw.balls.into_iter().flatten();
            let held: Vec<_> = held.filter(|(_, count)| *count > 0).collect();
            let shown = json!({"gen": throw.gen, "balls": held});
            Ok(shown.as_object().filter(|_| self.0).cloned())
        }

        fn log(&mut self, message: &str) {
            panic!("{message}");
        }
    }

    fn mon(species: u16, hp: u16, active: bool) -> Mon {
        let one = Spread {
            hp: 1,
            atk: 1,
            def: 1,
            spa: 1,
            spd: 1,
            spe: 1,
        };
        Mon {
            species,
            level: Some(5),
            hp,
            hp_max: Some(20),
            genes: Some(Genes::Ivs(one)),
            pid: Some(species.into()),
            moves: Some([33, 0, 0, 0]),
            pp: Some([35, 0, 0, 0]),
            active,
            ..Mon::default()
        }
    }

    struct Table {
        _folder: tempfile::TempDir,
        state: State,
        now: f64,
    }

    impl Table {
        fn new(party: &[Mon]) -> Self {
            let folder = tempfile::tempdir().unwrap();
            let state = State::new(Tracker::new(folder.path()));
            let mut table = Self {
                _folder: folder,
                state,
                now: 1000.0,
            };
            table.write(&[], party, None);
            table
        }

        fn write(&mut self, foes: &[Mon], party: &[Mon], battle: Option<BattleKind>) -> Value {
            let types = TypeOverrides::new();
            let settings = Settings {
                rom: Some("jeu.gba"),
                rom_card: None,
                chart: Chart::Classic,
                shiny_threshold: 8,
                types: &types,
                season: None,
                ratio: None,
            };
            let entries = (0..)
                .map(|i: usize| i.to_string())
                .zip(foes.iter().cloned());
            let scene = Scene {
                game: "EMERALD",
                entries: entries.collect(),
                players: players(party.to_vec(), &settings),
                battle,
                foes: vec![],
                trainer: None,
                catch: Catch {
                    gen: 3,
                    balls: None,
                    owned: None,
                    status: 0,
                    fishing: None,
                    contest: false,
                    safari: false,
                },
            };
            self.now += 1.0;
            self.state.publish_from(
                Console::default(),
                scene,
                &settings,
                &mut Fixed(false),
                self.now,
            );
            serde_json::from_slice(self.state.output().unwrap()).unwrap()
        }
    }

    fn ids(rows: &Value, only_active: bool) -> Vec<u64> {
        let rows = rows.as_array().unwrap().iter();
        rows.filter(|row| !only_active || row.get("active").is_some())
            .map(|row| row["id"].as_u64().unwrap())
            .collect()
    }

    fn active(shown: &Value) -> [Vec<u64>; 2] {
        ["mons", "playerMons"].map(|side| ids(&shown[side], true))
    }

    #[test]
    fn a_double_battle_flags_both_sides() {
        let party = [mon(7, 20, false), mon(25, 20, true), mon(6, 20, true)];
        let foes = [mon(1, 20, true), mon(4, 20, true)];
        let shown = Table::new(&party).write(&foes, &party, Some(BattleKind::Wild));
        assert_eq!(active(&shown), [vec![1, 4], vec![25, 6]]);
    }

    #[test]
    fn the_tracker_names_the_active_one_when_the_game_does_not() {
        let mut party = [mon(7, 20, false), mon(25, 20, false)];
        let foes = [mon(1, 20, false)];
        let mut table = Table::new(&party);
        let wild = Some(BattleKind::Wild);
        assert_eq!(
            active(&table.write(&foes, &party, wild)),
            [vec![1], vec![7]]
        );
        party[1].pp = Some([34, 0, 0, 0]);
        table.write(&foes, &party, wild);
        let shown = table.write(&foes, &party, wild);
        assert_eq!(active(&shown), [vec![1], vec![25]]);
    }

    #[test]
    fn a_battle_keeps_the_order_of_the_world() {
        let [a, b, c] = [7, 25, 6].map(|species| mon(species, 20, false));
        let world = [a.clone(), b.clone(), c.clone()];
        let foes = [mon(1, 20, false)];
        let wild = Some(BattleKind::Wild);
        let mut table = Table::new(&world);
        table.write(&foes, &world, wild);
        let mut out = b.clone();
        (out.active, out.hp) = (true, 3);
        let shown = table.write(&foes, &[out, a.clone(), c.clone()], wild);
        assert_eq!(ids(&shown["playerMons"], false), [7, 25, 6]);
        assert_eq!(ids(&shown["playerMons"], true), [25]);
        let labels = shown["playerMons"].as_array().unwrap().iter();
        let labels: Vec<_> = labels.map(|row| row["label"].clone()).collect();
        assert_eq!(labels, ["1", "2", "3"]);
        let shown = table.write(&[], &[b.clone(), a.clone(), c.clone()], None);
        assert_eq!(ids(&shown["playerMons"], false), [25, 7, 6]);
        let shown = table.write(&foes, &[a, b], wild);
        assert_eq!(ids(&shown["playerMons"], false), [7, 25]);
    }

    #[test]
    fn the_pokemon_with_stat_changes_is_the_one_sent_out() {
        let mut party = [mon(7, 20, false), mon(25, 20, false)];
        let foes = [mon(1, 20, false)];
        let mut table = Table::new(&party);
        let wild = Some(BattleKind::Wild);
        party[1].stages = Some([0; 7]);
        let shown = table.write(&foes, &party, wild);
        assert_eq!(ids(&shown["playerMons"], true), [25]);
    }

    #[test]
    fn each_pokemon_has_a_steady_key() {
        let names = |shown: &Value| -> Vec<String> {
            let rows = shown["playerMons"].as_array().unwrap().iter();
            rows.map(|row| row["key"].as_str().unwrap().into())
                .collect()
        };
        let party = [mon(7, 20, false), mon(25, 20, false)];
        let mut table = Table::new(&party);
        let before = names(&table.write(&[], &party, None));
        let [a, mut b] = party;
        (b.hp, b.level) = (1, Some(6));
        let after = names(&table.write(&[], &[b, a], None));
        assert_eq!(before, [after[1].clone(), after[0].clone()]);
    }

    #[test]
    fn fainted_or_outside_battle_is_never_active() {
        let down = [mon(7, 0, true)];
        let shown = Table::new(&down).write(&[mon(1, 20, false)], &down, Some(BattleKind::Wild));
        assert_eq!(ids(&shown["playerMons"], true), Vec::<u64>::new());
        let up = [mon(7, 20, true)];
        let shown = Table::new(&up).write(&[], &up, None);
        assert_eq!(ids(&shown["playerMons"], true), Vec::<u64>::new());
    }

    #[test]
    fn a_trainer_never_reveals_an_unseen_pokemon() {
        let party = [mon(7, 20, false)];
        let foes = |first, active| {
            let hidden = [mon(150, 20, false), mon(151, 20, false)];
            let [a, b] = hidden;
            [first, mon(4, 20, active), a, b]
        };
        let mut table = Table::new(&party);
        let trainer = Some(BattleKind::Trainer);
        table.write(&foes(mon(1, 20, true), false), &party, trainer);
        let shown = table.write(&foes(mon(1, 0, false), true), &party, trainer);
        assert_eq!(ids(&shown["mons"], false), vec![4]);
        assert_eq!(ids(&shown["foeBench"], false), vec![1]);
        assert_eq!(shown["foeUnseen"], 2);
    }

    fn shown(gen: u8, balls: Option<&Balls>, known: bool) -> Odds {
        let foe = mon(1, 20, false);
        let throw = Throw {
            gen,
            game: "JEU",
            foe: &foe,
            lead: None,
            status: 0,
            balls,
            owned: None,
            turns: None,
            fishing: None,
            contest: false,
            safari: false,
            underwater: None,
            bundle: None,
            clock: None,
            shift: None,
        };
        shown_odds(throw, &mut Fixed(known)).unwrap()
    }

    #[test]
    fn bag_balls_are_used_when_present() {
        let odds = shown(3, Some(&vec![(2, 3)]), true).unwrap();
        assert_eq!(odds["balls"], json!([[2, 3]]));
        assert!(!odds.contains_key("noBall"));
    }

    #[test]
    fn the_poke_ball_is_the_reference_without_balls() {
        for (gen, ball) in [(2, 5), (3, 4), (5, 4), (7, 4)] {
            for (balls, why) in [
                (Some(vec![]), "none"),
                (Some(vec![(2, 0)]), "none"),
                (None, "unread"),
            ] {
                let odds = shown(gen, balls.as_ref(), true).unwrap();
                assert_eq!(
                    (&odds["balls"], &odds["noBall"]),
                    (&json!([[ball, 1]]), &json!(why))
                );
            }
        }
    }

    #[test]
    fn an_unknown_species_shows_nothing() {
        assert_eq!(shown(5, Some(&vec![]), false), None);
    }
}
