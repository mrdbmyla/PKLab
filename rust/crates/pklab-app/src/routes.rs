use crate::app::App;
use crate::http::{Call, Method, Reply};
use crate::live::Launch;
use crate::paths::VERSION;
use crate::py::{self, Broken, Outcome};
use crate::{library, saves, screens, settings, social, states, statics, tools};
use serde_json::{json, Value};
use std::path::Path;
use std::sync::atomic::Ordering;

const SPEEDS: [u8; 6] = [1, 2, 5, 10, 20, 100];
const COOP_MAX: i64 = 8192;
const LINKS: [(&str, &str); 9] = [
    ("author", "https://github.com/mrdbmyla"),
    ("issues", "https://github.com/mrdbmyla/PKLab/issues"),
    ("mgba", "https://mgba.io"),
    ("melonds", "https://melonds.kuribo64.net"),
    ("melonds-src", "https://github.com/melonDS-emu/melonDS"),
    ("azahar", "https://azahar-emu.org"),
    ("azahar-src", "https://github.com/azahar-emu/azahar"),
    ("pokeapi", "https://pokeapi.co"),
    ("font", "https://fonts.google.com/specimen/Hanken+Grotesk"),
];

pub fn answer(app: &App, call: &Call) -> Reply {
    if let Some(reply) = app.live.answer(app, call) {
        return reply;
    }
    let done = match call.method {
        Method::Get => get(app, call),
        Method::Post => post(app, call),
        Method::Head => Ok(statics::answer(&app.paths, call)),
    };
    done.unwrap_or_else(|error| {
        app.log
            .write(&format!("Erreur {} : {}", call.path(), error.0));
        Reply::broken()
    })
}

fn journal_failed(error: impl std::fmt::Display) -> Broken {
    Broken(error.to_string())
}

fn png(path: &Path) -> Reply {
    std::fs::read(path).map_or_else(|_| Reply::error(404), Reply::png)
}

fn state_screen(app: &App, engine: &str, rom: &str) -> Reply {
    let state = states::state1(app, engine, rom).filter(|state| state.is_file());
    let Some(state) = state else {
        return Reply::error(404);
    };
    if let Ok(body) = std::fs::read(&state) {
        if body.starts_with(b"\x89PNG") {
            return Reply::png(body);
        }
    }
    let shot = screens::state_path(app, rom);
    let time = |path: &Path| std::fs::metadata(path).and_then(|info| py::modified(&info));
    match (time(&shot), time(&state)) {
        (Ok(shown), Ok(saved)) if shown + 5.0 >= saved => {
            screens::recrop(app, &shot, Some(engine));
            png(&shot)
        }
        _ => Reply::error(404),
    }
}

fn asked_rom(app: &App, asked: String) -> Option<String> {
    if asked.is_empty() {
        app.live.playing().map(|game| game.rom)
    } else {
        Some(asked)
    }
}

fn body_rom(app: &App, data: &Value) -> Outcome<Option<String>> {
    match py::given(data, "rom") {
        None => Ok(app.live.playing().map(|game| game.rom)),
        Some(Value::String(rom)) => Ok(Some(rom.clone())),
        Some(_) => Err(Broken::kind("chemin")),
    }
}

fn get(app: &App, call: &Call) -> Outcome<Reply> {
    let target = call.target.as_str();
    if call.path() == "/pokemon_battle_data.json" {
        let empty = r#"{"game":null,"tick":0,"battleType":null,"mons":[],"playerMons":[]}"#;
        return Ok(Reply::typed("application/json", empty.into()));
    }
    let reply = match target {
        "/api/crash-setting" => json!({"ok": true, "enabled": app.crashes.enabled()}),
        "/api/emulators" => json!({"embed": cfg!(windows), "engines": library::engines()}),
        "/api/rom-fiche" => json!({"ok": false}),
        "/api/saves" => json!({"saves": saves::list(app)}),
        "/api/rando-roms" => json!({"roms": library::rando_list(app)}),
        "/api/shiny-roms" => json!({"roms": library::shiny_list(app)}),
        "/api/created-roms" => json!({"roms": library::created_list(app)}),
        "/api/shiny4-status" => json!({
            "active": false, "found": null, "loading": false, "kept": null, "slots": [],
            "timing": {"last": 0.0, "max": 0.0, "n": 0}, "speed": 1, "online": false,
            "quickState": false, "available": false,
        }),
        "/api/update-progress" => json!({"done": 0, "total": 0}),
        "/api/embedded-menu" => json!({"menu": []}),
        "/api/cheats" => json!({"cheats": []}),
        "/api/detect-status" => json!({"detected": false, "game": null}),
        "/api/azahar-install" => states::azahar_status(app),
        "/api/volume" => json!({"available": false, "volume": null, "muted": null}),
        "/api/fast-forward" => json!({
            "available": false, "speed": 1, "speeds": SPEEDS, "fps": null, "autoReset": false,
        }),
        "/api/minimap" => json!({}),
        _ if target.starts_with("/api/roms") => roms(app, call),
        _ if target.starts_with("/api/state1") => {
            let state = states::resume(app, &call.query("engine"), &call.query("rom"));
            json!({"exists": state.is_some()})
        }
        _ if target.starts_with("/api/battles") => battles(app, call)?,
        _ if target.starts_with("/api/journal") => {
            let journal = match asked_rom(app, call.query("rom")) {
                Some(rom) => app
                    .journal(&rom, |tracker| tracker.get(&rom))
                    .map_err(journal_failed)?,
                None => None,
            };
            json!({"journal": journal})
        }
        _ if target.starts_with("/api/state-screen") => {
            return Ok(state_screen(app, &call.query("engine"), &call.query("rom")));
        }
        _ if target.starts_with("/api/last-screen") => {
            let (rom, engine) = (call.query("rom"), call.query("engine"));
            if rom.is_empty() {
                return Ok(Reply::error(404));
            }
            let shot = screens::path(app, &rom);
            screens::recrop(app, &shot, Some(engine.as_str()));
            return Ok(png(&shot));
        }
        _ if target.starts_with("/api/check-update") => {
            let mut out = json!({"ok": true, "version": VERSION, "configured": true});
            if !target.contains("local=1") {
                out = json!({
                    "ok": false, "version": VERSION, "configured": true,
                    "error": "Pas de connexion au serveur de mises à jour",
                });
            }
            out
        }
        _ => return Ok(statics::answer(&app.paths, call)),
    };
    Ok(Reply::json(&reply))
}

fn roms(app: &App, call: &Call) -> Value {
    if call.query("rescan") == "1" {
        app.index.start(true);
    }
    let engine = call.query("engine");
    let found = if library::ENGINES.contains(&engine.as_str()) {
        app.index.roms(Some(&engine))
    } else {
        Vec::new()
    };
    let paths: Vec<&str> = found.iter().map(|rom| rom.path.as_str()).collect();
    let rows: Vec<Value> = found
        .iter()
        .map(|rom| {
            json!({
                "path": rom.path, "engine": rom.engine, "game": rom.game,
                "modified": rom.modified,
            })
        })
        .collect();
    json!({"roms": paths, "found": rows, "scanning": app.index.scanning()})
}

fn battles(app: &App, call: &Call) -> Outcome<Value> {
    let playing = app.live.playing().map(|game| game.rom);
    let rom = asked_rom(app, call.query("rom"));
    let battles = match &rom {
        Some(rom) => app
            .journal(rom, |tracker| tracker.battles_of(rom))
            .map_err(journal_failed)?
            .unwrap_or_default(),
        None => Vec::new(),
    };
    if !call.query("count").is_empty() {
        return Ok(json!({"n": battles.len()}));
    }
    Ok(json!({"battles": battles, "live": rom == playing}))
}

fn crash(app: &App, call: &Call) -> Reply {
    let setting = call.target == "/api/crash-setting";
    if !call.small_json(if setting { 128 } else { 65536 }) {
        return Reply::error(400);
    }
    let data = call.data();
    if setting {
        let wanted = py::field(&data, "enabled");
        let done = wanted
            .as_bool()
            .is_some_and(|on| app.crashes.set_enabled(&on.into()).is_ok());
        return Reply::json(&json!({"ok": done, "enabled": app.crashes.enabled()}));
    }
    let text = |key: &str| py::field(&data, key).as_str();
    match (text("kind"), text("message"), text("stack")) {
        (Some("js"), Some(message), Some(stack)) => {
            app.crashes.submit("js", message, stack);
            Reply::ok(true)
        }
        _ => Reply::error(400),
    }
}

fn coop(app: &App, data: &Value) -> Value {
    let refused = |error: &str| json!({"ok": false, "error": error});
    let action = match py::field(data, "action") {
        Value::String(action) => action.as_str(),
        _ => return refused("invalid"),
    };
    match action {
        "collision" => {
            if let Some(enabled) = data.get("enabled") {
                let enabled = enabled == &Value::Bool(true);
                if let Err(error) = settings::set_collision(app, enabled) {
                    return refused(&error.to_string());
                }
            }
            json!({"ok": true, "collision": settings::collision(app)})
        }
        _ if !cfg!(windows) => json!({"ok": true, "available": false, "sessions": []}),
        "talk" => json!({"ok": true}),
        "partners" => json!({"ok": true, "partners": []}),
        "spectate_list" => json!({"ok": true, "session": null, "battles": []}),
        "spectate_chat" => refused("spectate_unavailable"),
        "validate" => validate(data),
        "list" | "create" | "join" | "invite" | "kick" | "close" => refused(coop_refusal(data)),
        _ if action.starts_with("soul_") => refused("coop_soul_duo"),
        _ => match action.strip_prefix("trade_") {
            Some("begin" | "state" | "inventory" | "offer" | "prepare" | "cancel" | "resolve") => {
                refused("identity")
            }
            _ => refused("invalid"),
        },
    }
}

fn is_paused(game: &str) -> bool {
    ["X", "Y", "OR", "AS", "S", "M", "US", "UM"]
        .iter()
        .any(|name| game.strip_prefix("POKEMON ") == Some(name))
}

fn coop_refusal(data: &Value) -> &'static str {
    if !matches!(py::field(data, "action").as_str(), Some("create" | "join")) {
        return "identity";
    }
    match data.get("game") {
        None => "identity",
        Some(Value::String(game)) if is_paused(game) => "coop_3ds_paused",
        Some(Value::String(game)) if is_game(game) => "identity",
        Some(_) => "coop_incompatible_rom",
    }
}

fn is_game(game: &str) -> bool {
    pklab_rom::gen5::rom::paths(game).is_some()
        || pklab_rom::gen4::rom::paths(game).is_some()
        || [
            "EMERALD",
            "FIRERED",
            "LEAFGREEN",
            "RUBY",
            "SAPPHIRE",
            "GOLD",
            "SILVER",
            "CRYSTAL",
        ]
        .contains(&game)
}

fn coop_identity(rom: &str) -> Result<(&'static str, &'static str), &'static str> {
    if !Path::new(rom).is_file() {
        return Err("coop_rom_required");
    }
    let found = pklab_rom::rom_finder::identify_file(Path::new(rom));
    let (engine, game) = found.ok_or("coop_incompatible_rom")?;
    if engine == "azahar" {
        return Err("coop_3ds_paused");
    }
    Ok((game, engine))
}

fn validate(data: &Value) -> Value {
    let rom = py::field(data, "rom").as_str().ok_or("coop_rom_required");
    let known = rom.and_then(|rom| {
        let (game, engine) = coop_identity(rom)?;
        if matches!(game, "POKEMON B2" | "POKEMON W2") {
            let verified = pklab_rom::bw2_coop_rom::verified_bw2_rom(Path::new(rom));
            verified.ok().flatten().ok_or("coop_incompatible_rom")?;
        }
        Ok((game, engine))
    });
    match known {
        Ok((game, engine)) => json!({"ok": true, "game": game, "engine": engine}),
        Err(error) => json!({"ok": false, "error": error}),
    }
}

fn launch(app: &App, data: &Value) -> Outcome<Value> {
    let text = |key: &str| {
        let text = data.get(key).map_or_else(String::new, py::shown);
        text.trim().to_string()
    };
    let (engine, rom) = (text("engine"), text("rom"));
    let load_state = py::given(data, "loadState").is_some();
    let session = data.get("coopSession").filter(|session| !session.is_null());
    if session.is_some()
        && app.live.playing().is_some()
        && data.get("coopReplace") != Some(&Value::Bool(true))
    {
        return Ok(json!({"ok": false, "error": "coop_game_open"}));
    }
    let new_game = !load_state && !saves::has_save(app, &rom);
    let done = start(app, &engine, &rom, load_state, session)?;
    if done.is_ok() {
        app.launched.store(true, Ordering::SeqCst);
    }
    let started = done.as_ref().ok().unwrap_or(&rom);
    Ok(json!({
        "ok": done.is_ok(),
        "error": done.as_ref().err(),
        "newGame": done.is_ok() && new_game,
        "rom": started,
    }))
}

fn start(
    app: &App,
    engine: &str,
    rom: &str,
    load_state: bool,
    session: Option<&Value>,
) -> Outcome<Result<String, String>> {
    let refused = |text: &str| Ok(Err(text.to_string()));
    if !library::ENGINES.contains(&engine) {
        return refused("Moteur inconnu");
    }
    if rom.is_empty() || !Path::new(rom).is_file() {
        return refused("ROM introuvable");
    }
    if !app.paths.in_test_library(rom) {
        return refused("Choisis une copie de la ROM dans le dossier roms de PKLab Test.");
    }
    if let Some(save) = states::battery(app, engine, rom) {
        if saves::has_pending_trade(app, &py::text(&save))? {
            return refused("identity");
        }
    }
    let mut coop_session = None;
    if let Some(session) = session {
        let known = session.as_str().filter(|session| {
            session.len() == 32 && session.bytes().all(|b| b"0123456789abcdef".contains(&b))
        });
        if known.is_none() {
            return refused("Session coopérative invalide");
        }
        if !cfg!(windows) {
            return refused("La coop exige Windows");
        }
        match coop_identity(rom) {
            Err(error) => return refused(error),
            Ok((_, needed)) if needed != engine => return refused("coop_incompatible_rom"),
            Ok(_) => coop_session = known,
        }
    }
    if load_state {
        if engine == "melonds" {
            if states::resume(app, engine, rom).is_none() {
                return refused("État rapide incompatible ou non vérifié. Charge ta sauvegarde normale ou crée un nouvel état dans PKLab.");
            }
        } else if !states::state1(app, engine, rom).is_some_and(|state| state.is_file()) {
            return refused("Aucune sauvegarde dans le state 1 pour ce jeu");
        }
    }
    let launch = Launch {
        engine,
        rom,
        load_state,
        coop_session,
    };
    Ok(app.live.launch(app, &launch))
}

fn edit_journal(app: &App, data: &Value) -> Outcome<Value> {
    let rom = body_rom(app, data)?;
    let Some(rom) = rom else {
        return Ok(json!({"ok": false, "journal": null}));
    };
    let nuzlocke = data.get("nuzlocke").filter(|value| !value.is_null());
    let route = match (py::field(data, "route"), py::field(data, "status")) {
        (Value::String(route), Value::String(status)) => Some((route.as_str(), status.as_str())),
        (Value::Array(_) | Value::Object(_), _) => return Err(Broken::kind("lieu")),
        _ => None,
    };
    let edited = app.journal(&rom, |tracker| {
        let done = tracker.edit(&rom, nuzlocke.map(py::truthy), route, py::now())?;
        let journal = if done { tracker.get(&rom)? } else { None };
        Ok::<_, pklab_live::tracker::Error>((done, journal))
    });
    let (done, journal) = edited.map_err(journal_failed)?;
    Ok(json!({"ok": done, "journal": journal}))
}

fn social_layout(data: &Value) -> Reply {
    let known = match data.get("drawer") {
        None | Some(Value::Null) => true,
        Some(drawer) => drawer
            .as_f64()
            .is_some_and(|part| part > 0.0 && part <= 0.75),
    };
    if known {
        Reply::ok(true)
    } else {
        Reply::error(400)
    }
}

fn notify(app: &App, data: &Value) -> bool {
    let text = |key: &str, most: usize| {
        let text = py::field(data, key).as_str()?;
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        let text: String = text.chars().take(most).collect();
        Some(text).filter(|text| !text.is_empty())
    };
    match (text("title", 63), text("body", 255)) {
        (Some(title), Some(body)) if app.launched.load(Ordering::SeqCst) => {
            app.desktop.notify(&title, &body)
        }
        _ => false,
    }
}

fn open_link(app: &App, data: &Value) -> Outcome<bool> {
    let key = match py::field(data, "key") {
        Value::Array(_) | Value::Object(_) => return Err(Broken::kind("lien")),
        key => key.as_str(),
    };
    let link = LINKS.iter().find(|(name, _)| Some(*name) == key);
    if let Some((_, url)) = link {
        app.desktop.browse(url);
    }
    Ok(link.is_some())
}

fn post(app: &App, call: &Call) -> Outcome<Reply> {
    let target = call.target.as_str();
    if matches!(target, "/api/crash" | "/api/crash-setting") {
        return Ok(crash(app, call));
    }
    if matches!(
        target,
        "/api/coop" | "/api/coop/battle-video" | "/api/social"
    ) && !call.small_json(COOP_MAX)
    {
        return Ok(Reply::error(400));
    }
    let data = call.data();
    let reply = match target {
        "/api/season5"
        | "/api/embed-visibility"
        | "/api/attention"
        | "/api/open-update"
        | "/api/embedded-menu-command"
        | "/api/nds-quick-state" => json!({"ok": false}),
        "/api/redetect"
        | "/api/stop"
        | "/api/sidebar"
        | "/api/update-reloading"
        | "/api/shiny4-reset"
        | "/api/shiny4-quit" => json!({"ok": true}),
        "/api/coop/battle-video" => return Ok(Reply::error(404)),
        "/api/coop" => coop(app, &data),
        "/api/social" => social::answer(app, &data)?,
        "/api/lang" => {
            let lang = data.get("lang").map_or_else(String::new, py::shown);
            json!({"ok": true, "lang": app.speech.set(&lang)})
        }
        "/api/give-cheat" => json!({"ok": false, "error": "Aucun jeu détecté"}),
        "/api/volume" => json!({"ok": false, "available": false}),
        "/api/fast-forward" => json!({"ok": false, "speed": 1}),
        "/api/social-game-layout" => return Ok(social_layout(&data)),
        "/api/confirm-quit-to-library" => json!({"choice": "nosave"}),
        "/api/state1-batch" => states::batch(app, &data)?,
        "/api/launch" => launch(app, &data)?,
        "/api/save-load" => saves::load(app, &data)?,
        "/api/save-reveal" => json!({"ok": saves::reveal(app, &data)}),
        "/api/save-write" => saves::change(app, &data, saves::write)?,
        "/api/save-export-mon" => saves::export_mon(app, &data)?,
        "/api/save-import-mon" => saves::change(app, &data, saves::import_mon)?,
        "/api/save-create-mon" => saves::change(app, &data, saves::create_mon)?,
        "/api/save-remove-mon" => saves::change(app, &data, saves::remove_mon)?,
        "/api/save-restore" => saves::change(app, &data, saves::restore)?,
        "/api/save-diagnose" => saves::diagnose(app, &data)?,
        "/api/save-repair" => saves::change(app, &data, saves::repair)?,
        "/api/save-size" => saves::check_size(app, &data)?,
        "/api/save-convert" => saves::convert(app, &data)?,
        "/api/save-copies" => saves::list_copies(app, &data)?,
        "/api/save-copy-restore" => saves::change(app, &data, saves::restore_copy)?,
        "/api/save-pick" => saves::pick(app),
        "/api/rando-pick" => library::pick_rando(app),
        "/api/pick-rom" => json!({"path": library::pick_rom(app)}),
        "/api/trade-rom" => tools::trade(app, &data)?,
        "/api/randomize" => tools::randomize(app, &data)?,
        "/api/battles/clear" => {
            let done = match body_rom(app, &data)? {
                Some(rom) => app
                    .journal(&rom, |tracker| tracker.clear_battles(&rom, py::now()))
                    .map_err(journal_failed)?,
                None => false,
            };
            json!({"ok": done})
        }
        "/api/journal" => edit_journal(app, &data)?,
        "/api/notify" => json!({"ok": notify(app, &data)}),
        "/api/shiny-pick" => library::pick_shiny(app),
        "/api/shiny-make" => tools::make_shiny(app, &data)?,
        "/api/created-rom-delete" => library::delete_created(app, &data),
        "/api/created-rom-action" => json!({"ok": library::act_on_created(app, &data)?}),
        "/api/open-link" => json!({"ok": open_link(app, &data)?}),
        "/api/open-report" => json!({"ok": library::open_report(app, &data)?}),
        "/api/apply-update" => json!({
            "ok": false, "needExe": true, "error": "Aucune mise à jour automatique disponible",
        }),
        "/api/update-ok" => json!({"ok": true, "confirmed": false}),
        "/api/azahar-install" => {
            let mut status = states::azahar_status(app);
            if let Some(status) = status.as_object_mut() {
                status.remove("installed");
            }
            status
        }
        "/api/shiny4-start" => json!({
            "ok": false,
            "error": if cfg!(windows) {
                "Lance d'abord un jeu compatible dans PKLab"
            } else {
                "Mode shiny ×4 : Windows seulement pour l'instant"
            },
        }),
        "/api/shiny4-keep" => json!({"ok": false, "error": "Mode shiny ×4 inactif"}),
        _ => return Ok(Reply::empty(404)),
    };
    Ok(Reply::json(&reply))
}
