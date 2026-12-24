use crate::app::{held, App};
use crate::http::{Call, Method, Reply};
use crate::live::{no_emulator, Launch, Live, Playing};
use crate::log::Log;
use crate::py;
use crate::stage::{Drawer, Stage};
use crate::{screens, states};
use pklab_live::live::State;
use pklab_live::paths::normal_case;
use pklab_live::tracker::Tracker;
use pklab_play::live::Live as Reader;
use pklab_play::{Cartridge, Event, Game, Keymap, Model, Setup, Speakers, Station};
use pklab_rom::report::{side_path, side_threshold};
use pklab_save::file::create_dated;
use pklab_save::melonds_states;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

pub const FOREIGN_STATE: &str = "État rapide incompatible ou non vérifié. Charge ta sauvegarde normale ou crée un nouvel état dans PKLab.";
const QUIT: &str = "Sauvegarder en Save State 1 avant de quitter ?";

struct Session {
    playing: Playing,
    save: PathBuf,
    speakers: Option<Speakers>,
    reader: Reader,
    game: Game,
}

#[derive(Debug, Clone, Copy)]
struct Sound {
    volume: u8,
    muted: bool,
}

pub struct Player {
    stage: Arc<Stage>,
    silent: bool,
    session: Mutex<Option<Session>>,
    sound: Mutex<Sound>,
}

fn keymap(app: &App, model: Model) -> Keymap {
    if model == Model::NintendoDs {
        return Keymap::load_melonds(&app.paths.file("melonds").join("melonDS.toml"));
    }
    let folder = if cfg!(windows) {
        std::env::var_os("APPDATA").map(|folder| PathBuf::from(folder).join("mGBA"))
    } else {
        let config = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from);
        config
            .or_else(|| Some(crate::paths::home().join(".config")))
            .map(|folder| folder.join("mgba"))
    };
    Keymap::load_mgba(&folder.unwrap_or_default().join("config.ini"))
}

fn setup(app: &App, rom: &str, model: Model) -> Setup {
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
            Model::NintendoDs => 2.0 / 3.0,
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

    fn apply(&self, sound: Sound) {
        let track = self.game.track();
        track.set_volume(f32::from(sound.volume) / 100.0);
        track.set_muted(sound.muted);
    }

    fn save_state(&self, app: &App) -> Result<(), String> {
        let rom = Path::new(&self.playing.rom);
        let state = if self.playing.engine == "melonds" {
            melonds_states::slot(&app.paths.base, rom, true)
                .map_err(|error| error.to_string())?
                .ok_or("dossier des états introuvable")?
        } else {
            py::with(py::stem(&self.playing.rom), ".ss1")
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
}

impl Player {
    pub fn new(stage: Arc<Stage>, silent: bool) -> Self {
        Self {
            stage,
            silent,
            session: Mutex::default(),
            sound: Mutex::new(Sound {
                volume: 100,
                muted: false,
            }),
        }
    }

    fn news(&self, app: &App) {
        let events = match held(&self.session).as_ref() {
            Some(session) => session.game.events(),
            None => return,
        };
        self.tell(app, &events);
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
            Some(path) => Some(std::fs::read(&path).map_err(|error| error.to_string())?),
            None => None,
        };
        let cartridge = Cartridge::open(Path::new(launch.rom))?;
        let is_ds = cartridge.model == Model::NintendoDs;
        if is_ds != (launch.engine == "melonds") {
            return Err("ROM introuvable".into());
        }
        if is_ds && state.as_deref().is_some_and(|state| !states::is_own(state)) {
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
        if let Some(state) = state {
            game.load_state(state).map_err(|error| {
                app.log.write(&format!("[Partie] état refusé : {error}"));
                FOREIGN_STATE.to_string()
            })?;
        }
        let reader = Reader::start(
            game.link(),
            State::new(Tracker::new(&app.paths.base)),
            Box::new(station(app, launch.rom)),
            setup(app, launch.rom, cartridge.model),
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
            playing: Playing {
                engine: launch.engine.into(),
                rom: launch.rom.into(),
            },
            save,
            speakers,
            reader,
            game,
        };
        session.apply(*held(&self.sound));
        self.stage.controls.set_keymap(keymap(app, cartridge.model));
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

    fn get(&self, call: &Call) -> Option<Value> {
        match call.target.as_str() {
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
            _ => None,
        }
    }

    fn post(&self, app: &App, call: &Call) -> Option<Reply> {
        let data = call.data();
        let given = |key: &str| {
            let value = data.get(key).filter(|value| !value.is_null());
            value.map(py::truthy)
        };
        Some(Reply::json(&match call.target.as_str() {
            "/api/volume" => self.volume(&data),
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
    fn answer(&self, app: &App, call: &Call) -> Option<Reply> {
        self.news(app);
        match call.method {
            Method::Get if call.path() == "/pokemon_battle_data.json" => {
                let output = held(&self.session).as_ref()?.reader.output()?;
                Some(Reply::typed("application/json", output.to_vec()))
            }
            Method::Get => self.get(call).map(|value| Reply::json(&value)),
            Method::Post => self.post(app, call),
            Method::Head => None,
        }
    }

    fn playing(&self) -> Option<Playing> {
        held(&self.session)
            .as_ref()
            .map(|session| session.playing.clone())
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

    fn stop(&self, app: &App) -> Option<String> {
        let _alone = app.launching();
        self.end(app)
    }
}
