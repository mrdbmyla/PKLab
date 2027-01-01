use crate::app::{held, App};
use crate::crew::{Boarding, Crew, Deck, Ground};
use crate::gate::{Loading, Moment, Rule};
use crate::http::{Call, Method, Reply};
use crate::hunt::{self, Seat};
use crate::live::{Launch, Live, Playing};
use crate::log::Log;
use crate::pads::{PadDesk, Pads};
use crate::prefs::{self, Prefs};
use crate::py;
use crate::stage::{areas_3ds, pieces, ratio_3ds, Area, Drawer, KeyShortcut, Stage};
use crate::trades::{self, Booth, Table};
use crate::{coop, dual, gate, screens, settings, shortage, spectate, states};
use chrono::{Local, Timelike};
use pklab_live::live::State;
use pklab_live::minimap;
use pklab_live::nds::{maps4, maps5};
use pklab_live::order::Wish;
use pklab_live::paths::normal_case;
use pklab_live::preview::{game_of, Preview};
use pklab_live::tracker::Tracker;
use pklab_play::live::{Cheat, Live as Reader};
use pklab_play::{Cartridge, Event, Game, Hunt, Link, Model, Setup, Speakers, Speed, Station};
use pklab_rom::bw2_coop_patch::Prepared;
use pklab_rom::report::{side_path, side_threshold};
use pklab_rom::rom_finder::identify_file;
use pklab_save::file::create_dated;
use pklab_save::melonds_states;
use pklab_update::fetch::{self, Failure};
use serde_json::{json, Map, Value};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub const FOREIGN_STATE: &str = "État rapide incompatible ou non vérifié. Charge ta sauvegarde normale ou crée un nouvel état dans PKLab.";
const DOWNLOAD_STEP: Duration = Duration::from_secs(20);
const DOWNLOAD_MAX: u64 = 64 << 20;
const QUIT: &str = "Sauvegarder en Save State 1 avant de quitter ?";
const NO_STATE: &str = "Aucun état rapide pour ce jeu. Crée-en un d'abord.";
const OLD_STATE: &str =
    "Cet état rapide est plus ancien que ta sauvegarde modifiée dans PKLab. Crée un nouvel état.";
const SETTINGS: &str = "Touches et écrans";
const NOT_PLAYING: &str = "Aucun jeu en cours";
const HUNT_FIRST: &str = "Termine la chasse ×4 avant de lancer une autre partie coop";
const NO_GAME: &str = "Aucun jeu détecté";
const NOT_IN_HUNT: &str = "Quitte le ×4 avant de changer l'ordre de l'équipe";
const NOT_IN_COOP: &str = "L'ordre de l'équipe ne se change pas pendant une partie à plusieurs";
const PAUSED: &str = "Reprends la partie avant de changer l'ordre de l'équipe";
const PC: (&str, &str) = ("pc", "Accéder au PC");
const NO_PC_IN_HUNT: &str = "Quitte le ×4 avant d'ouvrir le PC";
const NO_PC_IN_COOP: &str = "Le PC ne s'ouvre pas pendant une partie à plusieurs";
const NO_PC_PAUSED: &str = "Reprends la partie avant d'ouvrir le PC";
const BAD_ORDER: &str = "Ordre d'équipe invalide";
const CHEATS: [(&str, &str); 6] = [
    ("master_ball", "Master Ball"),
    ("rare_candy", "Super Bonbon"),
    ("money", "Argent"),
    ("heal", "Soigner l'équipe"),
    ("repel", "Repousse"),
    ("exp_share", "Multi Exp"),
];
const FROZEN: &str = "Le jeu ne répond plus. Ta dernière sauvegarde est gardée. Retourne à la bibliothèque pour le relancer.";
const SILENCE: Duration = Duration::from_secs(5);
const UNLIMITED: u32 = 100;

fn stepped_speed(current: u32, up: bool) -> u32 {
    let at = Speed::STEPS
        .iter()
        .position(|step| *step == current)
        .unwrap_or_default();
    let next = if up {
        (at + 1).min(Speed::STEPS.len() - 1)
    } else {
        at.saturating_sub(1)
    };
    Speed::STEPS.get(next).copied().unwrap_or(1)
}

fn wish(data: &Value) -> Option<Wish> {
    let keys = |name: &str| -> Option<Vec<String>> {
        let rows = data.get(name)?.as_array()?.iter();
        rows.map(|key| key.as_str().map(String::from)).collect()
    };
    Wish::new(keys("seen")?, keys("wanted")?).ok()
}

const PREVIEW: (i32, i32) = (240, 160);
const COUNTED: Duration = Duration::from_millis(700);
const CONSOLES: &str = "console3ds";
const TROUBLE: &str = "La console 3DS signale un problème :";
const HEAD: u64 = 0x160;
const SAVE_MAX: u64 = 1 << 20;
const PNG: &[u8] = b"\x89PNG";

type Opener = Box<dyn Fn(&Path, &Path) -> Result<Cartridge, String> + Send + Sync>;

struct Pulse {
    frames: u64,
    since: Instant,
    told: bool,
}

struct Session {
    run: String,
    playing: Playing,
    save: PathBuf,
    speakers: Option<Speakers>,
    reader: Reader,
    maps4: maps4::Maps,
    cartridge: Cartridge,
    link: Link,
    seat: Seat,
    crew: Option<Crew>,
    prepared: Option<Prepared>,
    huntable: bool,
    game: Option<&'static str>,
    kept: Option<usize>,
    pace: Mutex<Pace>,
    pulse: Mutex<Pulse>,
}

struct Pace {
    since: Instant,
    frames: u64,
    shown: Option<u64>,
}

#[derive(Debug, Clone, Copy)]
struct Sound {
    volume: u8,
    muted: bool,
}

pub struct Player {
    stage: Arc<Stage>,
    silent: bool,
    rule: Rule,
    opener: Opener,
    session: Mutex<Option<Session>>,
    sound: Mutex<Sound>,
    prefs: Mutex<Option<Prefs>>,
    desk: Arc<PadDesk>,
    pads: Mutex<Option<Pads>>,
    booth: Arc<Booth>,
    app: OnceLock<Weak<App>>,
}

fn setup(app: &App, rom: &str, model: Model, prefs: &Prefs) -> Setup {
    let side = side_path(Path::new(py::stem(rom)));
    let data = std::fs::read(&side)
        .ok()
        .and_then(|raw| serde_json::from_slice::<Value>(&raw).ok());
    if side.is_file() && data.is_none() {
        app.log.write(&format!(
            "[rando] fichier de données illisible : {}",
            py::text(&side)
        ));
    }
    let types = data.as_ref().and_then(|data| data.get("engineTypes"));
    let types = types.and_then(Value::as_object).into_iter().flatten();
    let kind = |value: Option<&Value>| value?.as_u64().and_then(|kind| u8::try_from(kind).ok());
    Setup {
        rom: Some(rom.into()),
        rom_card: data.is_some().then(|| py::text(&side)),
        shiny_threshold: u32::try_from(side_threshold(Path::new(rom))).unwrap_or(8),
        types: types
            .filter_map(|(species, pair)| {
                let first = kind(pair.get(0))?;
                Some((species.parse().ok()?, (first, kind(pair.get(1)))))
            })
            .collect(),
        ratio: Some(match model {
            Model::GameBoy => 10.0 / 9.0,
            Model::NintendoDs => dual::ratio(&prefs.screens),
            Model::Nintendo3Ds => ratio_3ds(&prefs.screens_3ds),
            _ => 1.5,
        }),
        season: identify_file(Path::new(rom)).and_then(|(_, game)| settings::season(app, game)),
        ..Setup::default()
    }
}

fn known_rom(rom: &Path) -> Option<&'static str> {
    let mut head = Vec::new();
    let file = std::fs::File::open(rom).ok()?;
    file.take(HEAD).read_to_end(&mut head).ok()?;
    game_of(&head)
}

fn refusal(app: &App, done: Result<(), String>) -> Option<String> {
    done.err().map(|error| app.say(&error))
}

fn download(url: &str) -> Result<Option<Vec<u8>>, String> {
    let mut reply = match fetch::get(url, "*/*", DOWNLOAD_STEP) {
        Ok(reply) => reply,
        Err(Failure::Status(404)) => return Ok(None),
        Err(Failure::Status(status)) => return Err(format!("{url} : HTTP {status}")),
        Err(Failure::Link(error)) => return Err(format!("{url} : {error}")),
    };
    let wanted = reply.announced;
    let mut data = Vec::new();
    let mut bounded = (&mut reply).take(DOWNLOAD_MAX + 1);
    bounded
        .read_to_end(&mut data)
        .map_err(|error| format!("{url} : {error}"))?;
    let size = data.len() as u64;
    if size > DOWNLOAD_MAX || wanted != 0 && size != wanted {
        return Err(format!("{url} : {size} octets reçus sur {wanted}"));
    }
    Ok(Some(data))
}

fn station(app: &App, rom: &str) -> Station {
    let log = Log::new(app.paths.file("detection.log"));
    Station::new(
        &app.paths.base,
        Arc::new(download),
        Arc::new(move |line: &str| log.write(line)),
    )
    .with_rom(Path::new(rom))
    .with_folders(app.paths.rom_folders())
}

fn names(paths: &[PathBuf]) -> String {
    let names = paths.iter().filter_map(|path| path.file_name());
    let names: Vec<_> = names.map(|name| name.to_string_lossy()).collect();
    names.join(", ")
}

fn told(app: &App, event: &Event) -> Option<String> {
    let sorry = match event {
        Event::Saved => return None,
        Event::Recreated => "[Sauvegarde] le fichier avait disparu, il est recréé".into(),
        Event::StateBackup(copy) => {
            format!(
                "[Sauvegarde] remplacée par celle de l'état rapide, l'ancienne est dans {}",
                py::text(copy)
            )
        }
        Event::Conflict(copies) => {
            let text = app.say("Ta sauvegarde a été modifiée hors de cette partie. L'autre version est gardée à côté :");
            return Some(format!("{text} {}", names(copies)));
        }
        Event::SaveFailed(error) => {
            let text = app.say(
                "Ta sauvegarde n'a pas pu être écrite. Ne ferme pas la partie, PKLab réessaie :",
            );
            return Some(format!("{text} {error}"));
        }
        Event::Trouble(error) => return Some(format!("{} {error}", app.say(TROUBLE))),
        Event::Stopped(reason) => {
            let text = app.say(
                "Le jeu s'est arrêté. Ta dernière sauvegarde est gardée. Retourne à la bibliothèque pour le relancer.",
            );
            return Some(format!("{text} ({reason})"));
        }
    };
    app.log.write(&sorry);
    None
}

fn whole(value: &Value) -> Option<i64> {
    match value {
        Value::Bool(on) => Some(i64::from(*on)),
        Value::Number(number) => number
            .as_i64()
            .or_else(|| number.as_f64().map(|number| number as i64)),
        Value::String(text) => text.trim().parse().ok(),
        _ => None,
    }
}

fn quick_state(app: &App, playing: &Playing) -> Result<PathBuf, String> {
    let Playing { engine, rom } = playing;
    let known = states::state1(app, engine, rom).filter(|state| state.is_file());
    let known = known.ok_or_else(|| app.say(NO_STATE))?;
    states::resume(app, engine, rom).ok_or_else(|| {
        let usable = engine == "mgba" || states::made_here(&known);
        app.say(if usable { OLD_STATE } else { FOREIGN_STATE })
    })
}

fn keep_mgba_state(state: &Path) -> Result<(), String> {
    let old = match std::fs::read(state) {
        Ok(old) if old.starts_with(PNG) => old,
        _ => return Ok(()),
    };
    let stem = state.file_stem().unwrap_or_default().to_string_lossy();
    let prefix = state.with_file_name(format!("{stem}.mgba-"));
    create_dated(&prefix, ".ss1", &old, None)
        .map(drop)
        .map_err(|error| error.to_string())
}

fn keep_azahar_state(state: &Path) -> Result<(), String> {
    let old = match std::fs::read(state) {
        Ok(old) if !states::is_own(&old) => old,
        _ => return Ok(()),
    };
    let stem = state.file_stem().unwrap_or_default().to_string_lossy();
    let prefix = state.with_file_name(format!("{stem}.azahar-"));
    create_dated(&prefix, ".cst", &old, None)
        .map(drop)
        .map_err(|error| error.to_string())
}

fn engine_of(model: Model) -> &'static str {
    match model {
        Model::NintendoDs => "melonds",
        Model::Nintendo3Ds => "azahar",
        _ => "mgba",
    }
}

fn keep_lost(app: &App, save: &Path, data: &[u8]) -> Option<PathBuf> {
    let stem = save.file_stem().unwrap_or_default().to_string_lossy();
    let name = format!("{stem}.non-ecrite-");
    [save.with_file_name(&name), app.paths.file(&name)]
        .iter()
        .find_map(|prefix| create_dated(prefix, ".sav", data, None).ok())
}

impl Session {
    fn minimap(&self, app: &App) -> Value {
        let now = SystemTime::now().duration_since(UNIX_EPOCH);
        let now = now.unwrap_or_default().as_secs_f64();
        let hour = Local::now().hour() as u8;
        let (shown, game) = self.reader.with_state(|state| {
            let hour = state.clock().map_or(hour, |(_, hour)| hour);
            let shown = state.bundle().zip(state.place()).map(|(source, place)| {
                let source = held(source).clone();
                minimap::shown(&source, place, &self.maps4, hour, state.owned(now))
            });
            (shown.unwrap_or_else(|| Ok(Map::new())), state.map_game())
        });
        let mut shown = shown.unwrap_or_else(|error| {
            app.log.write(&format!("[Carte] {error}"));
            Map::new()
        });
        let game = game.and_then(maps5::MapGame::of);
        if let Some(game) = game.filter(|_| shown.contains_key("season")) {
            let chosen = settings::season(app, game.key).is_some();
            shown.insert("seasonChosen".into(), chosen.into());
        }
        shown.into()
    }

    fn choose_season(&self, app: &App, season: &Value) -> bool {
        let game = self.detected().1;
        let Some(game) = game.as_str().and_then(maps5::MapGame::of) else {
            return false;
        };
        let chosen = season.as_u64().and_then(|season| u8::try_from(season).ok());
        let chosen = chosen.filter(|season| *season <= 3);
        if chosen.is_none() && !season.is_null() {
            return false;
        }
        if let Err(error) = settings::set_season(app, game.key, chosen) {
            app.log.write(&format!("[Saison] {error}"));
            return false;
        }
        self.reader.set_up(|setup| setup.season = chosen);
        self.reader.with_state(|state| state.redraw());
        true
    }

    fn detected(&self) -> (bool, Value) {
        if self.link.model() == Model::NintendoDs {
            let key = self
                .reader
                .with_state(|state| state.watch.player().map(|(reader, _)| reader.game.key));
            return (key.is_some(), json!(key));
        }
        let output = self.reader.output();
        let output = output.and_then(|raw| serde_json::from_slice::<Value>(&raw).ok());
        let field = |key: &str| output.as_ref().and_then(|data| data.get(key)).cloned();
        let game = field("game").unwrap_or_default();
        let team = field("playerMons").is_some_and(|mons| py::truthy(&mons));
        (!game.is_null() && team, game)
    }

    fn shown_game(&self) -> (bool, Value) {
        match self.game {
            Some(game) => (true, game.into()),
            None => self.detected(),
        }
    }

    fn known_game(&self) -> Value {
        if self.link.model() == Model::NintendoDs {
            return self.detected().1;
        }
        let output = self.reader.output();
        let output = output.and_then(|raw| serde_json::from_slice::<Value>(&raw).ok());
        output
            .and_then(|data| data.get("game").cloned())
            .unwrap_or_default()
    }

    fn cheats(&self) -> Value {
        if self.known_game().is_null() {
            return json!([]);
        }
        let fighting = self.reader.with_state(|state| state.in_battle(py::now()));
        let mut cheats = CHEATS;
        if self.link.model() == Model::Nintendo3Ds {
            cheats.sort_by_key(|(key, _)| *key == "heal");
        }
        let shown = cheats.iter().map(|(key, label)| match *key {
            "exp_share" => json!({"key": key, "label": label, "on": self.reader.exp_all()}),
            "heal" if fighting => json!({"key": key, "label": label, "off": true}),
            _ => json!({"key": key, "label": label}),
        });
        let pc = self.reader.pc().map(|ready| {
            let (key, label) = PC;
            let free = ready && !self.link.is_paused() && self.alone(["", ""]).is_ok();
            if free {
                json!({"key": key, "label": label})
            } else {
                json!({"key": key, "label": label, "off": true})
            }
        });
        shown.chain(pc).collect()
    }

    fn alone(&self, [in_hunt, in_coop]: [&str; 2]) -> Result<(), String> {
        if self.seat.hunt().is_some() {
            return Err(in_hunt.into());
        }
        if self.crew.as_ref().is_some_and(Crew::is_open) {
            return Err(in_coop.into());
        }
        Ok(())
    }

    fn open_pc(&self, app: &App) -> Result<(), String> {
        if !self.running() {
            return Err(NOT_PLAYING.into());
        }
        self.alone([NO_PC_IN_HUNT, NO_PC_IN_COOP])?;
        if trades::waiting(app, &self.save) {
            return Err(trades::SAVE_FIRST.into());
        }
        if self.link.is_paused() {
            return Err(NO_PC_PAUSED.into());
        }
        self.reader.open_pc()
    }

    fn give(&self, app: &App, cheat: &str) -> Result<(), String> {
        self.awake()?;
        let cheat = match cheat {
            "pc" => return self.open_pc(app),
            "heal" => return self.reader.heal(),
            "exp_share" => return self.reader.toggle_exp_all().map(drop),
            "master_ball" => Cheat::MasterBall,
            "rare_candy" => Cheat::RareCandy,
            "money" => Cheat::Money,
            "repel" => Cheat::Repel,
            _ if self.known_game().is_null() => return Err(NO_GAME.into()),
            _ => return Err("Triche inconnue".into()),
        };
        self.reader.give(cheat)
    }

    fn reorder(&self, app: &App, data: &Value) -> Result<(), String> {
        if !self.running() {
            return Err(NOT_PLAYING.into());
        }
        self.awake()?;
        self.alone([NOT_IN_HUNT, NOT_IN_COOP])?;
        if trades::waiting(app, &self.save) {
            return Err(trades::SAVE_FIRST.into());
        }
        if self.link.is_paused() {
            return Err(PAUSED.into());
        }
        self.reader.reorder(&wish(data).ok_or(BAD_ORDER)?)
    }

    fn awake(&self) -> Result<(), String> {
        if held(&self.pulse).told {
            return Err(FROZEN.into());
        }
        Ok(())
    }

    fn just_froze(&self) -> bool {
        let mut pulse = held(&self.pulse);
        let frames = self.link.stats().frames;
        let idle = self.link.is_paused() || self.link.is_stopped();
        if frames != pulse.frames || idle || self.seat.hunt().is_some() {
            *pulse = Pulse {
                frames,
                since: Instant::now(),
                told: false,
            };
            return false;
        }
        let frozen = !pulse.told && pulse.since.elapsed() > SILENCE;
        pulse.told |= frozen;
        frozen
    }

    fn apply(&self, sound: Sound) {
        for (i, link) in self.seat.links().iter().enumerate() {
            let track = link.track();
            track.set_volume(f32::from(sound.volume) / 100.0);
            track.set_muted(sound.muted || i > 0);
        }
    }

    fn save_state(&self, app: &App) -> Result<(), String> {
        if self.seat.hunt().is_some() {
            return Err(app.say(hunt::NO_STATE));
        }
        self.awake().map_err(|error| app.say(&error))?;
        let rom = Path::new(&self.playing.rom);
        let state = if self.playing.engine == "melonds" {
            melonds_states::slot(&app.paths.base, rom, true)
                .map_err(|error| error.to_string())?
                .ok_or("dossier des états introuvable")?
        } else if self.playing.engine == "azahar" {
            let state = states::state1(app, "azahar", &self.playing.rom);
            let state = state.ok_or("dossier des états introuvable")?;
            keep_azahar_state(&state)?;
            state
        } else {
            let state = py::with(py::stem(&self.playing.rom), ".ss1");
            keep_mgba_state(&state)?;
            state
        };
        self.link.save_state_file(&state)?;
        let image = self.link.image();
        let shot = screens::Image::shown(&image.pixels, image.width as usize);
        let Some(shot) = shot.shot(&self.playing.engine) else {
            return Ok(());
        };
        let kept = shot
            .encode()
            .and_then(|png| screens::keep(&screens::state_path(app, &self.playing.rom), &png));
        if let Err(error) = kept {
            app.log.ignored(&error);
        }
        Ok(())
    }

    fn running(&self) -> bool {
        self.seat.hunt().is_some() || !self.link.is_stopped()
    }

    fn speed(&self) -> u32 {
        match self.link.speed() {
            Speed::Times(times) => times,
            Speed::Unlimited => UNLIMITED,
        }
    }

    fn set_speed(&self, times: i64) -> bool {
        let known = Speed::STEPS
            .into_iter()
            .find(|step| i64::from(*step) == times);
        let Some(times) = known.filter(|_| self.running()) else {
            return false;
        };
        let speed = if times == UNLIMITED {
            Speed::Unlimited
        } else {
            Speed::Times(times)
        };
        for link in self.seat.links() {
            link.set_speed(speed);
        }
        *held(&self.pace) = Pace::new(self.link.stats().frames);
        true
    }

    fn step_speed(&self, up: bool) {
        self.set_speed(i64::from(stepped_speed(self.speed(), up)));
    }

    fn pace(&self) -> Option<u64> {
        let mut pace = held(&self.pace);
        let spent = pace.since.elapsed();
        if spent >= COUNTED {
            let frames = self.link.stats().frames;
            let made = frames.saturating_sub(pace.frames) as f64;
            *pace = Pace {
                shown: Some((made / spent.as_secs_f64()).round() as u64),
                ..Pace::new(frames)
            };
        }
        pace.shown.filter(|shown| *shown > 0)
    }
}

impl Pace {
    fn new(frames: u64) -> Self {
        Self {
            since: Instant::now(),
            frames,
            shown: None,
        }
    }
}

impl Player {
    pub fn new(stage: Arc<Stage>, silent: bool) -> Self {
        Self {
            stage,
            silent,
            rule: gate::settled(),
            opener: Box::new(Cartridge::open),
            session: Mutex::default(),
            sound: Mutex::new(Sound {
                volume: 100,
                muted: false,
            }),
            prefs: Mutex::default(),
            desk: Arc::default(),
            pads: Mutex::default(),
            booth: Arc::default(),
            app: OnceLock::new(),
        }
    }

    pub fn with_opener(mut self, opener: Opener) -> Self {
        self.opener = opener;
        self
    }

    pub fn with_rule(mut self, rule: Rule) -> Self {
        self.rule = rule;
        self
    }

    fn prefs(&self, app: &App) -> Prefs {
        let mut prefs = held(&self.prefs);
        prefs.get_or_insert_with(|| Prefs::load(app)).clone()
    }

    fn follow(&self, prefs: &Prefs, session: Option<&Session>) {
        self.desk
            .bind(prefs.pad_masks(session.is_some_and(|s| s.link.model() == Model::Nintendo3Ds)));
        self.desk.bind_actions(
            prefs::ACTIONS
                .iter()
                .zip(&prefs.shortcuts)
                .filter_map(|((_, wanted), shortcut)| {
                    shortcut.pad.as_ref().map(|input| (input.clone(), *wanted))
                })
                .collect(),
        );
        self.stage.set_key_shortcuts(
            prefs::ACTIONS
                .iter()
                .zip(&prefs.shortcuts)
                .filter_map(|((_, wanted), shortcut)| {
                    shortcut.key.map(|code| KeyShortcut {
                        code,
                        wanted: *wanted,
                    })
                })
                .collect(),
        );
        let model = session.map(|session| session.link.model());
        self.stage.set_screens(prefs.screens_of(model));
        let Some(session) = session else {
            return;
        };
        let model = session.link.model();
        self.stage.controls.set_keymap(prefs.keymap(model));
        let ratio = match model {
            Model::NintendoDs => Some(dual::ratio(&prefs.screens)),
            Model::Nintendo3Ds => Some(ratio_3ds(&prefs.screens_3ds)),
            _ => None,
        };
        if let Some(ratio) = ratio {
            session.reader.set_up(|setup| setup.ratio = Some(ratio));
        }
    }

    fn shown_settings(&self, app: &App, done: Result<(), String>) -> Value {
        let prefs = self.prefs(app);
        let console = held(&self.session)
            .as_ref()
            .map(|session| session.link.model());
        let model = console.map(|model| match model {
            Model::NintendoDs | Model::Nintendo3Ds => "ds",
            _ => "gb",
        });
        let on_3ds = console == Some(Model::Nintendo3Ds);
        let preview: Vec<(bool, Area)> = if on_3ds {
            let [top, bottom] = areas_3ds(PREVIEW, &prefs.screens_3ds);
            let top = top.map(|shown| (true, shown));
            top.into_iter()
                .chain(bottom.map(|shown| (false, shown)))
                .collect()
        } else {
            let shown = pieces((256, 384), PREVIEW, &prefs.screens);
            let shown = shown
                .iter()
                .map(|piece| (piece.first_row == 0, piece.shown));
            shown.collect()
        };
        let preview = preview.into_iter().map(|(top, shown)| {
            let Area {
                x,
                y,
                width,
                height,
            } = shown;
            json!({"top": top, "x": x, "y": y, "width": width, "height": height})
        });
        json!({
            "ok": done.is_ok(), "error": done.err(), "model": model, "on3ds": on_3ds,
            "settings": prefs.json(), "preview": preview.collect::<Vec<_>>(),
        })
    }

    fn change_settings(&self, app: &App, data: &Value) -> Value {
        let done = {
            let mut prefs = held(&self.prefs);
            let prefs = prefs.get_or_insert_with(|| Prefs::load(app));
            prefs.change(app, data).map(|()| prefs.clone())
        };
        let done = done.map(|prefs| self.follow(&prefs, held(&self.session).as_ref()));
        self.shown_settings(app, done)
    }

    fn news(&self, app: &App) {
        let (events, frozen) = match held(&self.session).as_mut() {
            Some(session) => {
                self.settle(app, session);
                let hunting = session.seat.hunt().is_some();
                let events = if hunting {
                    vec![]
                } else {
                    session.link.events()
                };
                (events, session.just_froze())
            }
            None => return,
        };
        self.tell(app, &events);
        if frozen {
            app.log.write("[Partie] le jeu ne répond plus");
            app.desktop.warn(&app.say(FROZEN));
        }
    }

    fn tell(&self, app: &App, events: &[Event]) {
        for text in events.iter().filter_map(|event| told(app, event)) {
            app.log.write(&format!("[Partie] {text}"));
            app.desktop.warn(&text);
        }
    }

    fn seat(&self, session: &mut Session, seat: Seat) {
        session.seat = seat;
        let links = session.seat.links();
        if let Some(link) = links.first() {
            session.link = link.clone();
        }
        session.apply(*held(&self.sound));
        session.reader.drop_preview();
        session.reader.follow(&session.link);
        *held(&session.pace) = Pace::new(session.link.stats().frames);
        if let Some(speakers) = &session.speakers {
            speakers.play(Some(session.link.track()));
        }
        let hunting = session.seat.hunt().is_some();
        let pack = if hunting { links.as_slice() } else { &[] };
        session.reader.hunt_with(pack);
        self.booth.change(|table| {
            table.link = session.link.clone();
            table.hunting = hunting;
        });
        self.stage.show(links);
    }

    fn settle(&self, app: &App, session: &mut Session) {
        let Some(hunt) = session.seat.hunt() else {
            return;
        };
        for note in hunt.notes() {
            app.log.write(&note);
        }
        let kept = hunt.status().kept;
        if let Some((index, game)) = kept.zip(hunt.take_kept()) {
            session.kept = Some(index);
            self.seat(session, Seat::One(game));
            self.wake(app, session);
            app.desktop.attract();
        }
    }

    fn berth(&self, session: &Session) {
        let tale = session.crew.as_ref().and_then(Crew::tale);
        self.booth.change(|table| table.tale = tale);
    }

    fn wake(&self, app: &App, session: &mut Session) {
        if let Some(crew) = &mut session.crew {
            if let Err(error) = crew.wake(&session.link) {
                app.log.write(&format!("[Coop] {error}"));
                session.crew = None;
            }
        }
        self.berth(session);
    }

    fn hunt(&self, app: &App) -> Result<(), String> {
        let _alone = app.launching();
        let mut session = held(&self.session);
        let session = session.as_mut().ok_or(hunt::NO_GAME)?;
        if session.seat.hunt().is_some() {
            return Ok(());
        }
        if !session.huntable || session.link.is_stopped() {
            return Err(hunt::NO_GAME.into());
        }
        let is_open = session.crew.as_ref().is_some_and(Crew::is_open);
        if is_open && session.playing.engine == "mgba" {
            return Err(hunt::COOP_FIRST.into());
        }
        let goes_on = session.crew.as_ref().is_some_and(Crew::can_rest);
        if goes_on && trades::waiting(app, &session.save) {
            return Err(hunt::TRADE_FIRST.into());
        }
        if session.link.model() == Model::Nintendo3Ds {
            shortage::check(&app.paths.base)?;
        }
        session.awake()?;
        let allowed = Loading {
            run: &session.run,
            moment: Moment::Hunt,
            engine: &session.playing.engine,
            rom: &session.playing.rom,
            save: &session.save,
            state: &session.save,
            data: &[],
        };
        gate::allowed(app, &self.rule, &allowed)?;
        if goes_on {
            let rested = session.crew.as_mut().map_or(Ok(()), Crew::rest);
            self.berth(session);
            rested?;
        } else if !is_open {
            session.crew = None;
        }
        let Seat::One(game) = session.seat.take() else {
            return Err(hunt::NO_GAME.into());
        };
        self.tell(app, &game.events());
        let threshold = side_threshold(Path::new(&session.playing.rom));
        let threshold = u32::try_from(threshold).unwrap_or(8);
        let luck = app.paths.file("shiny4_hasard.json");
        match Hunt::start(game, &session.cartridge, threshold, Some(&luck)) {
            Ok(hunt) => {
                session.kept = None;
                self.seat(session, Seat::Four(hunt));
                if !goes_on {
                    session.crew = None;
                }
                self.berth(session);
                Ok(())
            }
            Err((game, error)) => {
                session.seat = Seat::One(game);
                if goes_on {
                    self.wake(app, session);
                }
                Err(error)
            }
        }
    }

    fn keep(&self, app: &App, index: Option<usize>) -> Result<(), String> {
        let _alone = app.launching();
        let mut session = held(&self.session);
        let session = session.as_mut().ok_or(hunt::NO_HUNT)?;
        let hunt = session.seat.hunt().ok_or(hunt::NO_HUNT)?;
        hunt.keep(index.ok_or(hunt::NO_HUNT)?)?;
        self.settle(app, session);
        Ok(())
    }

    fn leave_hunt(&self, app: &App) -> Result<(), String> {
        let _alone = app.launching();
        let mut session = held(&self.session);
        let Some(session) = session.as_mut() else {
            return Ok(());
        };
        if session.seat.hunt().is_some() {
            let game = session.seat.take().alone().ok_or(NO_GAME)?;
            self.seat(session, Seat::One(game));
            self.wake(app, session);
        }
        Ok(())
    }

    fn end(&self, app: &App) -> Option<String> {
        let session = held(&self.session).take()?;
        self.stage.show(vec![]);
        let Session {
            save,
            speakers,
            reader,
            crew,
            seat,
            prepared,
            ..
        } = session;
        drop(crew);
        drop(speakers);
        drop(reader);
        let game = seat.alone();
        let closed = game.map(|game| (game.link().clone(), game.close()));
        drop(prepared);
        self.booth.set(None);
        let (link, closed) = closed?;
        self.tell(app, &link.events());
        let lost = closed.err()?;
        let kept = lost.data.and_then(|data| keep_lost(app, &save, &data));
        let text = app.say("Ta sauvegarde n'a pas pu être écrite :");
        let mut text = format!("{text} {}", lost.error);
        if let Some(kept) = kept {
            let copy = app.say("Elle est gardée dans ce fichier :");
            text.push_str(&format!("\n{copy} {}", py::text(&kept)));
        }
        app.log.write(&format!("[Partie] {text}"));
        Some(text)
    }

    fn play(&self, app: &App, launch: &Launch, state: Option<PathBuf>) -> Result<String, String> {
        let hunting = |session: &Session| session.seat.hunt().is_some();
        let mut boarding = match launch.coop_session {
            Some(_) if held(&self.session).as_ref().is_some_and(hunting) => {
                return Err(HUNT_FIRST.into());
            }
            Some(session) => {
                let (rom, collide) = (Path::new(launch.rom), settings::collision(app));
                let (game, _) = coop::identity(launch.rom).map_err(|error| error.to_string())?;
                let boarding = Boarding::open(&app.social, session, game, rom, collide);
                let mut boarding = boarding.map_err(|error| error.to_string())?;
                boarding.prepare(&app.paths.base, &|line| app.log.write(line));
                Some(boarding)
            }
            None => None,
        };
        let save = states::battery(app, launch.engine, launch.rom).ok_or("ROM introuvable")?;
        let state = match state {
            Some(path) => {
                let data = std::fs::read(&path).map_err(|error| error.to_string())?;
                Some((path, data))
            }
            None => None,
        };
        let run = gate::new_run()?;
        let consoles = app.paths.file(CONSOLES);
        let rom = Path::new(launch.rom);
        let open = |rom: &Path| (self.opener)(rom, &consoles);
        let cartridge = match &boarding {
            Some(boarding) => boarding.cartridge(rom, open)?,
            None => open(rom)?,
        };
        let is_ds = cartridge.model == Model::NintendoDs;
        if engine_of(cartridge.model) != launch.engine {
            return Err("ROM introuvable".into());
        }
        let foreign = |(_, data): &(PathBuf, Vec<u8>)| !states::is_own(data);
        if launch.engine != "mgba" && state.as_ref().is_some_and(foreign) {
            return Err(FOREIGN_STATE.into());
        }
        if let Some(lost) = self.end(app) {
            app.desktop.warn(&lost);
        }
        if is_ds {
            let mut log = |line: &str| app.log.write(line);
            let busy = || Ok(app.desktop.emulators_running());
            melonds_states::adopt_relocated_save(Some(&save), &mut log, Some(&busy))
                .map_err(|error| error.to_string())?;
        }
        let known = known_rom(rom);
        let fresh = state.is_none() && boarding.is_none();
        let stored = known.filter(|_| fresh).and_then(|game| {
            let mut raw = Vec::new();
            let file = std::fs::File::open(&save).ok()?;
            file.take(SAVE_MAX).read_to_end(&mut raw).ok()?;
            Some((game, raw))
        });
        let game = Game::start(&cartridge, Some(&save))?;
        if let Some((state, data)) = &state {
            let loading = Loading {
                run: &run,
                moment: Moment::Launch,
                engine: launch.engine,
                rom: launch.rom,
                save: &save,
                state,
                data,
            };
            gate::load(app, &self.rule, &game, &loading)?;
        }
        let prefs = self.prefs(app);
        let station = station(app, launch.rom);
        let maps4 = station.gen4_maps();
        let mut setup = setup(app, launch.rom, cartridge.model, &prefs);
        setup.preview = stored.and_then(|(game, raw)| Preview::read(&raw, game, &setup.settings()));
        let reader = Reader::start(
            game.link(),
            State::new(Tracker::new(&app.paths.base)),
            Box::new(station),
            setup,
            &app.paths.file("multi_exp.json"),
        )?;
        let speakers = if self.silent {
            Speakers::silent()
        } else {
            Speakers::open()
        };
        let speakers = speakers
            .inspect_err(|error| app.log.write(&format!("[Son] {error}")))
            .ok();
        if let Some(speakers) = &speakers {
            speakers.play(Some(game.track()));
        }
        let prepared = boarding.as_mut().and_then(Boarding::take_prepared);
        let crew = match boarding {
            Some(boarding) => {
                let log = Arc::clone(&app.log);
                let log = Arc::new(move |line: &str| log.write(line));
                let owner = self.app.get().cloned().unwrap_or_default();
                let ground = Ground {
                    app: owner,
                    rom: launch.rom.into(),
                    stage: Arc::clone(&self.stage),
                };
                Some(boarding.sail(game.link(), reader.glance(), log, &ground)?)
            }
            None => None,
        };
        let session = Session {
            run,
            crew,
            prepared,
            playing: Playing {
                engine: launch.engine.into(),
                rom: launch.rom.into(),
            },
            save,
            speakers,
            reader,
            maps4,
            huntable: hunt::supported(launch.engine, launch.rom),
            game: known,
            kept: None,
            cartridge,
            link: game.link().clone(),
            pace: Mutex::new(Pace::new(game.stats().frames)),
            pulse: Mutex::new(Pulse {
                frames: 0,
                since: Instant::now(),
                told: false,
            }),
            seat: Seat::One(game),
        };
        session.apply(*held(&self.sound));
        self.follow(&prefs, Some(&session));
        self.stage.show(session.seat.links());
        self.booth.set(Some(Table {
            save: session.save.clone(),
            run: session.run.clone(),
            link: session.link.clone(),
            glance: session.reader.glance(),
            hunting: false,
            tale: session.crew.as_ref().and_then(Crew::tale),
        }));
        *held(&self.session) = Some(session);
        Ok(launch.rom.into())
    }

    fn volume(&self, data: &Value) -> Value {
        let mut sound = held(&self.sound);
        let volume = py::field(data, "volume");
        let volume = volume
            .as_f64()
            .or_else(|| volume.as_str()?.trim().parse().ok());
        if let Some(volume) = volume {
            sound.volume = volume.clamp(0.0, 100.0) as u8;
        }
        if let Some(muted) = data.get("muted").filter(|muted| !muted.is_null()) {
            sound.muted = py::truthy(muted);
        }
        let session = held(&self.session);
        if let Some(session) = session.as_ref() {
            session.apply(*sound);
        }
        json!({"ok": session.is_some(), "available": session.is_some()})
    }

    fn layout(&self, data: &Value) -> Reply {
        let part = match py::field(data, "drawer") {
            Value::Null => None,
            part => match part.as_f64().filter(|part| *part > 0.0 && *part <= 0.75) {
                Some(part) => Some(part),
                None => return Reply::error(400),
            },
        };
        let is = |key: &str| data.get(key) == Some(&Value::Bool(true));
        let spectating = is("spectating");
        self.stage.arrange(|layout| {
            layout.spectating = spectating;
            layout.drawer = part.filter(|_| !spectating).map(|part| Drawer {
                part,
                compact: is("compact"),
            });
        });
        Reply::ok(true)
    }

    fn confirm(&self, app: &App) -> Value {
        if !self.in_game() {
            return json!({"choice": "nosave"});
        }
        let choice = match app.desktop.choose(&app.say(QUIT)) {
            None => "cancel",
            Some(false) => "nosave",
            Some(true) => match self.leave_hunt(app).and_then(|()| self.save_state(app)) {
                Ok(()) => "save",
                Err(error) => {
                    app.desktop.warn(&error);
                    "cancel"
                }
            },
        };
        json!({"choice": choice})
    }

    fn get(&self, app: &App, call: &Call) -> Option<Value> {
        match call.target.as_str() {
            "/api/game-settings" => Some(self.shown_settings(app, Ok(()))),
            "/api/game-pads" => {
                let (held, pads) = self.desk.listen();
                Some(json!({"held": held, "pads": pads}))
            }
            "/api/embedded-menu" => {
                self.playing()?;
                Some(json!({"menu": [{"label": app.say(SETTINGS), "items": []}]}))
            }
            "/api/rom-fiche" => {
                let side = side_path(Path::new(py::stem(&self.playing()?.rom)));
                serde_json::from_slice(&std::fs::read(side).ok()?).ok()
            }
            "/api/detect-status" => {
                let session = held(&self.session);
                let (detected, game) = session.as_ref().map(Session::shown_game)?;
                Some(json!({"detected": detected, "game": game}))
            }
            "/api/volume" => {
                let sound = *held(&self.sound);
                held(&self.session).as_ref()?;
                Some(json!({"available": true, "volume": sound.volume, "muted": sound.muted}))
            }
            "/api/cheats" => {
                let session = held(&self.session);
                Some(json!({"cheats": session.as_ref()?.cheats()}))
            }
            "/api/fast-forward" => {
                let session = held(&self.session);
                let session = session.as_ref()?;
                Some(json!({
                    "available": session.running(), "speed": session.speed(),
                    "speeds": Speed::STEPS, "fps": session.pace(), "autoReset": false,
                }))
            }
            "/api/minimap" => {
                let session = held(&self.session);
                Some(session.as_ref()?.minimap(app))
            }
            "/api/shiny4-status" => {
                let session = held(&self.session);
                let session = session.as_ref()?;
                let hunt = session.seat.hunt();
                let around = hunt::Around {
                    kept: session.kept,
                    speed: session.speed(),
                    available: session.huntable && session.running(),
                    quick_state: hunt.is_none() && session.running(),
                    online: hunt.is_some() && session.crew.as_ref().is_some_and(Crew::is_open),
                };
                Some(hunt::status(hunt, &around))
            }
            _ => None,
        }
    }

    fn quick(&self, app: &App, data: &Value) -> Value {
        let done = match data.get("action").and_then(Value::as_str) {
            Some("save") => self.save_state(app),
            Some("load") => self.load_state(app),
            _ => return json!({"ok": false}),
        };
        json!({"ok": done.is_ok(), "error": refusal(app, done)})
    }

    fn post(&self, app: &App, call: &Call) -> Option<Reply> {
        let data = call.data();
        let given = |key: &str| {
            let value = data.get(key).filter(|value| !value.is_null());
            value.map(py::truthy)
        };
        Some(Reply::json(&match call.target.as_str() {
            "/api/volume" => self.volume(&data),
            "/api/game-settings" => self.change_settings(app, &data),
            "/api/quick-state" => self.quick(app, &data),
            "/api/shiny4-start" => {
                self.playing()?;
                let done = self.hunt(app);
                json!({"ok": done.is_ok(), "error": refusal(app, done)})
            }
            "/api/shiny4-keep" => {
                self.playing()?;
                let index = data.get("i").and_then(whole);
                let done = self.keep(app, index.and_then(|index| usize::try_from(index).ok()));
                json!({"ok": done.is_ok(), "error": refusal(app, done)})
            }
            "/api/shiny4-quit" => {
                let done = self.leave_hunt(app);
                json!({"ok": done.is_ok(), "error": refusal(app, done)})
            }
            "/api/shiny4-reset" => {
                let session = held(&self.session);
                if let Some(hunt) = session.as_ref()?.seat.hunt() {
                    hunt.reload();
                }
                json!({"ok": true})
            }
            "/api/season5" => {
                let session = held(&self.session);
                json!({"ok": session.as_ref()?.choose_season(app, py::field(&data, "season"))})
            }
            "/api/fast-forward" => {
                let times = whole(data.get("speed").unwrap_or(&json!(1))).unwrap_or(1);
                let session = held(&self.session);
                let session = session.as_ref()?;
                json!({"ok": session.set_speed(times), "speed": session.speed()})
            }
            "/api/give-cheat" => {
                let cheat = data.get("cheat").map_or_else(String::new, py::shown);
                let session = held(&self.session);
                let done = session.as_ref()?.give(app, cheat.trim());
                json!({"ok": done.is_ok(), "error": refusal(app, done)})
            }
            "/api/party-order" => {
                let _alone = app.launching();
                let session = held(&self.session);
                let done = session.as_ref()?.reorder(app, &data);
                json!({"ok": done.is_ok(), "error": refusal(app, done)})
            }
            "/api/redetect" => {
                let session = held(&self.session);
                let session = session.as_ref()?;
                session.reader.follow(&session.link);
                json!({"ok": true})
            }
            "/api/nds-quick-state" => {
                self.playing()?;
                self.quick(app, &data)
            }
            "/api/attention" => {
                self.playing()?;
                app.desktop.attract();
                json!({"ok": true})
            }
            "/api/embed-visibility" => {
                self.stage.arrange(|layout| {
                    layout.visible = given("visible").unwrap_or(layout.visible);
                    layout.overlay = given("overlay").unwrap_or(layout.overlay);
                });
                json!({"ok": held(&self.session).is_some()})
            }
            "/api/sidebar" => {
                let band = py::field(&data, "band").as_f64();
                let band = band.filter(|band| (0.0..=4000.0).contains(band));
                self.stage.arrange(|layout| {
                    layout.collapsed = given("collapsed").unwrap_or(false);
                    layout.band = band.unwrap_or(0.0).trunc();
                });
                json!({"ok": true})
            }
            "/api/social-game-layout" => return Some(self.layout(&data)),
            "/api/confirm-quit-to-library" => self.confirm(app),
            "/api/stop" => {
                if let Some(lost) = self.stop(app) {
                    app.desktop.warn(&lost);
                }
                json!({"ok": true})
            }
            _ => return None,
        }))
    }
}

impl Player {
    fn page(&self) -> Option<Arc<Vec<u8>>> {
        held(&self.session).as_ref()?.reader.output_or_preview()
    }
}

impl Live for Player {
    fn start(&self, app: &Arc<App>) {
        let _ = self.app.set(Arc::downgrade(app));
        self.follow(&self.prefs(app), None);
        #[cfg(windows)]
        if let Err(error) = crate::win::prevent_gamebar_controller_launch() {
            app.log.ignored(&error);
        }
        match Pads::start(Arc::clone(&self.desk), Arc::clone(&self.stage)) {
            Ok(pads) => *held(&self.pads) = Some(pads),
            Err(error) => app.log.ignored(&error),
        }
        if let Err(error) = spectate::share_with_friends(Arc::downgrade(app)) {
            app.log.ignored(&error);
        }
    }

    fn answer(&self, app: &App, call: &Call) -> Option<Reply> {
        self.news(app);
        match call.method {
            Method::Get if call.path() == "/pokemon_battle_data.json" => {
                Some(Reply::typed("application/json", self.page()?.to_vec()))
            }
            Method::Get => self.get(app, call).map(|value| Reply::json(&value)),
            Method::Post => self.post(app, call),
            Method::Head => None,
        }
    }

    fn playing(&self) -> Option<Playing> {
        held(&self.session)
            .as_ref()
            .map(|session| session.playing.clone())
    }

    fn deck(&self) -> Option<Arc<Deck>> {
        let session = held(&self.session);
        let deck = session.as_ref()?.crew.as_ref()?.deck();
        Some(deck).filter(|deck| !deck.is_closed())
    }

    fn alone(&self) -> Option<Link> {
        let session = held(&self.session);
        let session = session.as_ref().filter(|session| session.running())?;
        let is_busy =
            session.crew.as_ref().is_some_and(Crew::is_open) || session.seat.hunt().is_some();
        (!is_busy).then(|| session.link.clone())
    }

    fn booth(&self) -> Arc<Booth> {
        Arc::clone(&self.booth)
    }

    fn sight(&self) -> Option<screens::Image> {
        if !self.stage.layout().shown() || self.stage.ear.is_open() {
            return None;
        }
        let session = held(&self.session);
        let session = session.as_ref().filter(|session| session.running())?;
        let has_team = session.reader.with_state(|state| state.has_team());
        let image = has_team.then(|| session.link.image())?;
        Some(screens::Image::shown(&image.pixels, image.width as usize))
    }

    fn output(&self) -> Option<Arc<Vec<u8>>> {
        held(&self.session).as_ref()?.reader.output()
    }

    fn run(&self) -> Option<String> {
        let session = held(&self.session);
        session.as_ref().map(|session| session.run.clone())
    }

    fn in_game(&self) -> bool {
        let session = held(&self.session);
        session.as_ref().is_some_and(Session::running)
    }

    fn journal(&self, rom: &str, work: &mut dyn FnMut(&mut Tracker)) -> bool {
        let session = held(&self.session);
        let session = session
            .as_ref()
            .filter(|session| normal_case(&session.playing.rom) == normal_case(rom));
        session
            .map(|session| session.reader.with_state(|state| work(&mut state.tracker)))
            .is_some()
    }

    fn launch(&self, app: &App, launch: &Launch) -> Result<String, String> {
        let state = if !launch.load_state {
            None
        } else if launch.engine != "mgba" {
            Some(states::resume(app, launch.engine, launch.rom).ok_or(FOREIGN_STATE)?)
        } else {
            states::state1(app, launch.engine, launch.rom)
        };
        let _alone = app.launching();
        self.play(app, launch, state)
            .inspect_err(|error| app.log.write(&format!("[Partie] {error}")))
    }

    fn save_state(&self, app: &App) -> Result<(), String> {
        let _alone = app.launching();
        match held(&self.session).as_ref() {
            Some(session) if trades::waiting(app, &session.save) => {
                Err(app.say(trades::SAVE_FIRST))
            }
            Some(session) => session.save_state(app),
            None => Ok(()),
        }
    }

    fn load_state(&self, app: &App) -> Result<(), String> {
        let hunting = |session: &Session| session.seat.hunt().map(Hunt::reload).is_some();
        if held(&self.session).as_ref().is_some_and(hunting) {
            return Ok(());
        }
        let playing = self.playing().ok_or_else(|| app.say(NOT_PLAYING))?;
        let state = quick_state(app, &playing)?;
        let _alone = app.launching();
        let session = held(&self.session);
        let session = session.as_ref().filter(|now| now.playing == playing);
        let session = session.ok_or_else(|| app.say(NOT_PLAYING))?;
        session.awake().map_err(|error| app.say(&error))?;
        let data = std::fs::read(&state).map_err(|error| error.to_string())?;
        let loading = Loading {
            run: &session.run,
            moment: Moment::Playing,
            engine: &playing.engine,
            rom: &playing.rom,
            save: &session.save,
            state: &state,
            data: &data,
        };
        gate::load(app, &self.rule, &session.link, &loading)?;
        session.reader.drop_preview();
        Ok(())
    }

    fn adjust_speed(&self, _app: &App, up: bool) {
        if let Some(session) = held(&self.session).as_ref() {
            session.step_speed(up);
        }
    }

    fn stop(&self, app: &App) -> Option<String> {
        let _alone = app.launching();
        self.end(app)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speed_shortcuts_move_one_step_and_stay_within_limits() {
        assert_eq!(stepped_speed(1, false), 1);
        assert_eq!(stepped_speed(1, true), 2);
        assert_eq!(stepped_speed(5, true), 10);
        assert_eq!(stepped_speed(20, false), 10);
        assert_eq!(stepped_speed(100, true), 100);
    }
}
