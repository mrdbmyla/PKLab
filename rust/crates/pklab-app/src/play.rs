use crate::app::{held, App};
use crate::gate::{Loading, Moment, Rule};
use crate::http::{Call, Method, Reply};
use crate::live::{no_emulator, Launch, Live, Playing};
use crate::log::Log;
use crate::pads::{PadDesk, Pads};
use crate::prefs::Prefs;
use crate::py;
use crate::stage::{pieces, Area, Drawer, Stage};
use crate::{dual, gate, screens, states};
use pklab_live::live::State;
use pklab_live::paths::normal_case;
use pklab_live::tracker::Tracker;
use pklab_play::live::{Cheat, Live as Reader};
use pklab_play::{Cartridge, Event, Game, Model, Setup, Speakers, Speed, Station};
use pklab_rom::report::{side_path, side_threshold};
use pklab_save::file::create_dated;
use pklab_save::melonds_states;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const FOREIGN_STATE: &str = "État rapide incompatible ou non vérifié. Charge ta sauvegarde normale ou crée un nouvel état dans PKLab.";
const QUIT: &str = "Sauvegarder en Save State 1 avant de quitter ?";
const NO_STATE: &str = "Aucun état rapide pour ce jeu. Crée-en un d'abord.";
const OLD_STATE: &str =
    "Cet état rapide est plus ancien que ta sauvegarde modifiée dans PKLab. Crée un nouvel état.";
const SETTINGS: &str = "Touches et écrans";
const NOT_PLAYING: &str = "Aucun jeu en cours";
const NO_GAME: &str = "Aucun jeu détecté";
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
const PREVIEW: (i32, i32) = (240, 160);
const COUNTED: Duration = Duration::from_millis(700);
const PNG: &[u8] = b"\x89PNG";

type Opener = Box<dyn Fn(&Path) -> Result<Cartridge, String> + Send + Sync>;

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
    game: Game,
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
            _ => 1.5,
        }),
        ..Setup::default()
    }
}

fn station(app: &App, rom: &str) -> Station {
    let log = Log::new(app.paths.file("detection.log"));
    let fetch = |_: &str| Err("téléchargement des cartes pas encore branché".to_string());
    Station::new(
        &app.paths.base,
        Arc::new(fetch),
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
        let usable = engine != "melonds" || states::made_here(&known);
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

fn keep_lost(app: &App, save: &Path, data: &[u8]) -> Option<PathBuf> {
    let stem = save.file_stem().unwrap_or_default().to_string_lossy();
    let name = format!("{stem}.non-ecrite-");
    [save.with_file_name(&name), app.paths.file(&name)]
        .iter()
        .find_map(|prefix| create_dated(prefix, ".sav", data, None).ok())
}

impl Session {
    fn detected(&self) -> (bool, Value) {
        if self.game.model() == Model::NintendoDs {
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

    fn known_game(&self) -> Value {
        if self.game.model() == Model::NintendoDs {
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
        let shown = CHEATS.iter().map(|(key, label)| match *key {
            "exp_share" => json!({"key": key, "label": label, "on": self.reader.exp_all()}),
            "heal" if fighting => json!({"key": key, "label": label, "off": true}),
            _ => json!({"key": key, "label": label}),
        });
        shown.collect()
    }

    fn give(&self, cheat: &str) -> Result<(), String> {
        self.awake()?;
        let cheat = match cheat {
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

    fn awake(&self) -> Result<(), String> {
        if held(&self.pulse).told {
            return Err(FROZEN.into());
        }
        Ok(())
    }

    fn just_froze(&self) -> bool {
        let mut pulse = held(&self.pulse);
        let frames = self.game.stats().frames;
        if frames != pulse.frames || self.game.is_paused() || self.game.is_stopped() {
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
        let track = self.game.track();
        track.set_volume(f32::from(sound.volume) / 100.0);
        track.set_muted(sound.muted);
    }

    fn save_state(&self, app: &App) -> Result<(), String> {
        self.awake().map_err(|error| app.say(&error))?;
        let rom = Path::new(&self.playing.rom);
        let state = if self.playing.engine == "melonds" {
            melonds_states::slot(&app.paths.base, rom, true)
                .map_err(|error| error.to_string())?
                .ok_or("dossier des états introuvable")?
        } else {
            let state = py::with(py::stem(&self.playing.rom), ".ss1");
            keep_mgba_state(&state)?;
            state
        };
        self.game.save_state_file(&state)?;
        let image = self.game.image();
        let shot = screens::Image::shown(&image.pixels, image.width as usize);
        let kept = shot
            .encode()
            .and_then(|png| screens::keep(&screens::state_path(app, &self.playing.rom), &png));
        if let Err(error) = kept {
            app.log.ignored(&error);
        }
        Ok(())
    }

    fn speed(&self) -> u32 {
        match self.game.speed() {
            Speed::Times(times) => times,
            Speed::Unlimited => UNLIMITED,
        }
    }

    fn set_speed(&self, times: i64) -> bool {
        let known = Speed::STEPS
            .into_iter()
            .find(|step| i64::from(*step) == times);
        let Some(times) = known.filter(|_| !self.game.is_stopped()) else {
            return false;
        };
        self.game.set_speed(if times == UNLIMITED {
            Speed::Unlimited
        } else {
            Speed::Times(times)
        });
        *held(&self.pace) = Pace::new(self.game.stats().frames);
        true
    }

    fn pace(&self) -> Option<u64> {
        let mut pace = held(&self.pace);
        let spent = pace.since.elapsed();
        if spent >= COUNTED {
            let frames = self.game.stats().frames;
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
            rule: gate::open(),
            opener: Box::new(Cartridge::open),
            session: Mutex::default(),
            sound: Mutex::new(Sound {
                volume: 100,
                muted: false,
            }),
            prefs: Mutex::default(),
            desk: Arc::default(),
            pads: Mutex::default(),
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
        self.desk.bind(prefs.pad_masks());
        self.stage.set_screens(prefs.screens);
        let Some(session) = session else {
            return;
        };
        let model = session.game.model();
        self.stage.controls.set_keymap(prefs.keymap(model));
        if model == Model::NintendoDs {
            let ratio = dual::ratio(&prefs.screens);
            session.reader.set_up(|setup| setup.ratio = Some(ratio));
        }
    }

    fn shown_settings(&self, app: &App, done: Result<(), String>) -> Value {
        let prefs = self.prefs(app);
        let model = held(&self.session)
            .as_ref()
            .map(|session| match session.game.model() {
                Model::NintendoDs => "ds",
                _ => "gb",
            });
        let preview = pieces((256, 384), PREVIEW, &prefs.screens);
        let preview = preview.iter().map(|piece| {
            let Area {
                x,
                y,
                width,
                height,
            } = piece.shown;
            json!({"top": piece.first_row == 0, "x": x, "y": y, "width": width, "height": height})
        });
        json!({
            "ok": done.is_ok(), "error": done.err(), "model": model,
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
        let (events, frozen) = match held(&self.session).as_ref() {
            Some(session) => (session.game.events(), session.just_froze()),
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

    fn end(&self, app: &App) -> Option<String> {
        let session = held(&self.session).take()?;
        self.stage.show(None);
        let Session {
            save,
            speakers,
            reader,
            game,
            ..
        } = session;
        drop(speakers);
        drop(reader);
        let link = game.link().clone();
        let closed = game.close();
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
        if launch.coop_session.is_some() {
            return Err("coop_direct_unreachable".into());
        }
        let save = states::battery(app, launch.engine, launch.rom).ok_or("ROM introuvable")?;
        let state = match state {
            Some(path) => {
                let data = std::fs::read(&path).map_err(|error| error.to_string())?;
                Some((path, data))
            }
            None => None,
        };
        let run = gate::new_run()?;
        let cartridge = (self.opener)(Path::new(launch.rom))?;
        let is_ds = cartridge.model == Model::NintendoDs;
        if is_ds != (launch.engine == "melonds") {
            return Err("ROM introuvable".into());
        }
        let foreign = |(_, data): &(PathBuf, Vec<u8>)| !states::is_own(data);
        if is_ds && state.as_ref().is_some_and(foreign) {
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
        let reader = Reader::start(
            game.link(),
            State::new(Tracker::new(&app.paths.base)),
            Box::new(station(app, launch.rom)),
            setup(app, launch.rom, cartridge.model, &prefs),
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
        let session = Session {
            run,
            playing: Playing {
                engine: launch.engine.into(),
                rom: launch.rom.into(),
            },
            save,
            speakers,
            reader,
            pace: Mutex::new(Pace::new(game.stats().frames)),
            pulse: Mutex::new(Pulse {
                frames: 0,
                since: Instant::now(),
                told: false,
            }),
            game,
        };
        session.apply(*held(&self.sound));
        self.follow(&prefs, Some(&session));
        self.stage.show(Some(session.game.link().clone()));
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
        let on_ds = self
            .playing()
            .is_some_and(|playing| playing.engine == "melonds");
        let spectating = is("spectating") && on_ds;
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
            Some(true) => match self.save_state(app) {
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
            "/api/detect-status" => {
                let session = held(&self.session);
                let (detected, game) = session.as_ref().map(Session::detected)?;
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
                    "available": !session.game.is_stopped(), "speed": session.speed(),
                    "speeds": Speed::STEPS, "fps": session.pace(), "autoReset": false,
                }))
            }
            "/api/shiny4-status" => {
                let session = held(&self.session);
                let session = session.as_ref()?;
                Some(json!({
                    "active": false, "found": null, "loading": false, "kept": null, "slots": [],
                    "timing": {"last": 0.0, "max": 0.0, "n": 0}, "speed": session.speed(),
                    "online": false, "available": false,
                    "quickState": session.playing.engine == "melonds",
                }))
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
        json!({"ok": done.is_ok(), "error": done.err()})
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
            "/api/fast-forward" => {
                let times = whole(data.get("speed").unwrap_or(&json!(1))).unwrap_or(1);
                let session = held(&self.session);
                let session = session.as_ref()?;
                json!({"ok": session.set_speed(times), "speed": session.speed()})
            }
            "/api/give-cheat" => {
                let cheat = data.get("cheat").map_or_else(String::new, py::shown);
                let session = held(&self.session);
                let done = session.as_ref()?.give(cheat.trim());
                json!({"ok": done.is_ok(), "error": done.err()})
            }
            "/api/redetect" => {
                let session = held(&self.session);
                let session = session.as_ref()?;
                session.reader.follow(session.game.link());
                json!({"ok": true})
            }
            "/api/nds-quick-state" => {
                let on_ds = self.playing()?.engine == "melonds";
                if on_ds {
                    self.quick(app, &data)
                } else {
                    json!({"ok": false})
                }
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

impl Live for Player {
    fn start(&self, app: &App) {
        self.follow(&self.prefs(app), None);
        match Pads::start(Arc::clone(&self.desk), self.stage.controls.clone()) {
            Ok(pads) => *held(&self.pads) = Some(pads),
            Err(error) => app.log.ignored(&error),
        }
    }

    fn answer(&self, app: &App, call: &Call) -> Option<Reply> {
        self.news(app);
        match call.method {
            Method::Get if call.path() == "/pokemon_battle_data.json" => {
                let output = held(&self.session).as_ref()?.reader.output()?;
                Some(Reply::typed("application/json", output.to_vec()))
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

    fn run(&self) -> Option<String> {
        let session = held(&self.session);
        session.as_ref().map(|session| session.run.clone())
    }

    fn in_game(&self) -> bool {
        let session = held(&self.session);
        session
            .as_ref()
            .is_some_and(|session| !session.game.is_stopped())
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
        if launch.engine == "azahar" {
            return no_emulator(app, launch);
        }
        let state = if !launch.load_state {
            None
        } else if launch.engine == "melonds" {
            Some(states::resume(app, launch.engine, launch.rom).ok_or(FOREIGN_STATE)?)
        } else {
            states::state1(app, launch.engine, launch.rom)
        };
        let _alone = app.launching();
        self.play(app, launch, state)
            .inspect_err(|error| app.log.write(&format!("[Partie] {error}")))
    }

    fn save_state(&self, app: &App) -> Result<(), String> {
        match held(&self.session).as_ref() {
            Some(session) => session.save_state(app),
            None => Ok(()),
        }
    }

    fn load_state(&self, app: &App) -> Result<(), String> {
        let playing = self.playing().ok_or_else(|| app.say(NOT_PLAYING))?;
        let state = quick_state(app, &playing)?;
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
        gate::load(app, &self.rule, &session.game, &loading)
    }

    fn stop(&self, app: &App) -> Option<String> {
        let _alone = app.launching();
        self.end(app)
    }
}
