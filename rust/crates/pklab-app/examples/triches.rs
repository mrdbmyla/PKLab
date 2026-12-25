use pklab_app::desktop::{Ask, Desktop};
use pklab_app::http::{Call, Method};
use pklab_app::paths::Paths;
use pklab_app::play::Player;
use pklab_app::stage::Stage;
use pklab_app::{py, routes, App};
use pklab_net::client::{SocialClient, Transport};
use pklab_play::{Edit, Model};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

struct Quiet;

impl Desktop for Quiet {
    fn has_window(&self) -> bool {
        true
    }

    fn open_file(&self, _ask: Ask) -> Option<String> {
        None
    }

    fn save_file(&self, _ask: Ask) -> Option<String> {
        None
    }

    fn notify(&self, _title: &str, _body: &str) -> bool {
        false
    }

    fn warn(&self, text: &str) {
        println!("avertissement : {text}");
    }

    fn emulators_running(&self) -> bool {
        false
    }
}

fn call(app: &App, method: Method, route: &str, body: &Value) -> Value {
    let mut call = Call::new(method, &format!("/api/{route}"));
    call.body = body.to_string().into_bytes();
    call.kind = Some("application/json".into());
    call.length = Some(call.body.len().to_string());
    serde_json::from_slice(&routes::answer(app, &call).body).unwrap_or_default()
}

fn pause(ms: u64) {
    std::thread::sleep(Duration::from_millis(ms));
}

struct Offline;

impl Transport for Offline {
    fn post(&self, _relay: &str, _token: &str, _body: &str) -> std::io::Result<Vec<u8>> {
        Err(std::io::ErrorKind::NotConnected.into())
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1).map(PathBuf::from);
    let mut next = || args.next().ok_or("dossier, jeu, sortie");
    let (base, rom, out) = (next()?, next()?, next()?);
    let stage = Arc::new(Stage::default());
    let player = Player::new(Arc::clone(&stage), true);
    let paths = Paths::new(&base, Path::new("C:/pkmn"), 9, true)?;
    let profile = paths.file("profil.json");
    let social = SocialClient::with(&paths.res, profile, Box::new(Offline));
    let app = App::new(paths, Box::new(player), Box::new(Quiet), social);
    let on_ds = Model::of(&rom)? == Model::NintendoDs;
    let engine = if on_ds { "melonds" } else { "mgba" };
    let body = json!({"engine": engine, "rom": py::text(&rom), "loadState": true});
    println!("lancé {}", call(&app, Method::Post, "launch", &body));
    let hurt = std::env::args().nth(4).map(std::fs::read).transpose()?;
    let hurt: Vec<(u32, String, String)> = match hurt {
        Some(raw) => serde_json::from_slice(&raw)?,
        None => vec![],
    };
    let extra = std::env::var_os("TRICHES_PLUS")
        .map(std::fs::read)
        .transpose()?;
    let extra: Value = extra.map_or(Ok(json!({})), |raw| serde_json::from_slice(&raw))?;
    let number = |value: &Value| value.as_u64().and_then(|at| u32::try_from(at).ok());
    let link = stage.link().ok_or("pas de partie")?;
    for _ in 0..100 {
        if call(&app, Method::Get, "detect-status", &json!({}))["detected"] == true {
            break;
        }
        pause(100);
    }
    pause(1500);
    let zones: &[(u32, usize)] = match link.model() {
        Model::NintendoDs => &[(0x0200_0000, 0x40_0000)],
        Model::GameBoyAdvance => &[
            (0x0200_0000, 0x4_0000),
            (0x0300_0000, 0x8000),
            (0x0800_0000, 0x100_0000),
        ],
        _ => &[(0, 0x1_0000)],
    };
    let copy = || -> Result<Vec<u8>, String> {
        let parts: Result<Vec<_>, _> = zones
            .iter()
            .map(|(at, size)| link.read(*at, *size))
            .collect();
        Ok(parts?.concat())
    };
    println!("liste {}", call(&app, Method::Get, "cheats", &json!({})));
    std::fs::create_dir_all(&out)?;
    let mut told = vec![];
    let asked = [
        "heal",
        "repel",
        "money",
        "master_ball",
        "rare_candy",
        "master_ball",
        "inconnue",
        "exp_share",
        "exp_share",
    ];
    for (index, cheat) in asked.into_iter().enumerate() {
        pause(if on_ds { 400 } else { 300 });
        link.set_paused(true);
        pause(200);
        if index == 0 && !hurt.is_empty() {
            let bytes = |text: &str| -> Vec<u8> {
                let part = |at: usize| text.get(at..at + 2);
                let parts = (0..text.len()).step_by(2).filter_map(part);
                parts
                    .filter_map(|part| u8::from_str_radix(part, 16).ok())
                    .collect()
            };
            let edits = hurt.iter().map(|(at, old, new)| Edit {
                at: *at,
                old: bytes(old),
                new: bytes(new),
            });
            println!("équipe blessée : {}", link.swap(edits.collect())?);
        }
        if let (7, Some(at), Some(path)) = (index, number(&extra["at"]), extra["code"].as_str()) {
            let new = std::fs::read(path)?;
            let old = link.read(at, new.len())?;
            println!("code posé : {}", link.swap(vec![Edit { at, old, new }])?);
        }
        let before = copy()?;
        let reply = call(&app, Method::Post, "give-cheat", &json!({"cheat": cheat}));
        pause(if cheat == "exp_share" { 500 } else { 0 });
        let after = copy()?;
        std::fs::write(out.join(format!("{index}_avant.bin")), before)?;
        std::fs::write(out.join(format!("{index}_apres.bin")), after)?;
        if extra["at"].is_null() || index < 7 {
            link.set_paused(false);
        }
        println!("{cheat} {reply}");
        told.push(json!({"cheat": cheat, "reply": reply}));
    }
    if let Some(at) = number(&extra["battle"]) {
        let old = link.read(at, 1)?;
        let bit = extra["bit"].as_u64().and_then(|bit| u8::try_from(bit).ok());
        let new = old.iter().map(|byte| byte | bit.unwrap_or(1)).collect();
        println!(
            "combat simulé : {}",
            link.swap(vec![Edit { at, old, new }])?
        );
        pause(1000);
        link.set_paused(true);
        pause(200);
        println!("combat {}", call(&app, Method::Get, "cheats", &json!({})));
        for cheat in ["heal", "repel", "money", "master_ball", "rare_candy"] {
            let before = copy()?;
            let reply = call(&app, Method::Post, "give-cheat", &json!({"cheat": cheat}));
            let same = before == copy()?;
            println!("combat {cheat} {reply} mémoire intacte {same}");
        }
        link.set_paused(false);
    }
    std::fs::write(out.join("reponses.json"), json!(told).to_string())?;
    println!("liste {}", call(&app, Method::Get, "cheats", &json!({})));
    call(&app, Method::Post, "stop", &json!({}));
    println!(
        "arrêtée {}",
        call(&app, Method::Post, "give-cheat", &json!({"cheat": "heal"}))
    );
    Ok(())
}
