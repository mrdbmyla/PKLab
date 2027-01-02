use pklab_app::desktop::{Ask, Desktop};
use pklab_app::http::{Call, Method};
use pklab_app::paths::Paths;
use pklab_app::play::Player;
use pklab_app::stage::Stage;
use pklab_app::{gate, py, routes, states, App};
use pklab_emu::{key, Emulator, Error, Frame};
use pklab_net::client::{SocialClient, Transport};
use pklab_play::{Cartridge, Core, Keymap, Link, Model};
use pklab_save::{ctr::Ctr, pk::pk6_decrypt, save::Where};
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tempfile::TempDir;
#[path = "fixtures/palette.rs"]
mod palette;
use palette::palette_rom;

const ONCE: [u8; 12] = [
    0x3E, 0x0A, 0xEA, 0x00, 0x00, 0x3E, 0x42, 0xEA, 0x00, 0xA0, 0x18, 0xFE,
];
const BUTTONS: [u8; 18] = [
    0x3E, 0x0A, 0xEA, 0x00, 0x00, 0x3E, 0x10, 0xE0, 0x00, 0xF0, 0x00, 0xE6, 0x0F, 0xEA, 0x00, 0xA0,
    0x18, 0xF7,
];
const A_KEY: u16 = 0x58;

#[derive(Default)]
struct Seen {
    warned: Mutex<Vec<String>>,
    choice: Mutex<Option<bool>>,
    attracted: Mutex<u32>,
    picked: Mutex<Option<String>>,
}

#[derive(Clone, Default)]
struct Fake(Arc<Seen>);

impl Desktop for Fake {
    fn has_window(&self) -> bool {
        true
    }

    fn open_file(&self, _ask: Ask) -> Option<String> {
        self.0.picked.lock().unwrap().clone()
    }

    fn save_file(&self, _ask: Ask) -> Option<String> {
        None
    }

    fn notify(&self, _title: &str, _body: &str) -> bool {
        false
    }

    fn warn(&self, text: &str) {
        self.0.warned.lock().unwrap().push(text.into());
    }

    fn attract(&self) {
        *self.0.attracted.lock().unwrap() += 1;
    }

    fn choose(&self, _text: &str) -> Option<bool> {
        *self.0.choice.lock().unwrap()
    }

    fn emulators_running(&self) -> bool {
        false
    }
}

struct Offline;

impl Transport for Offline {
    fn post(&self, _relay: &str, _token: &str, _body: &str) -> std::io::Result<Vec<u8>> {
        Err(std::io::ErrorKind::NotConnected.into())
    }
}

struct Bench {
    folder: TempDir,
    fake: Fake,
    stage: Arc<Stage>,
    app: App,
}

fn until(what: &str, mut done: impl FnMut() -> bool) {
    let limit = Instant::now() + Duration::from_secs(20);
    while !done() {
        assert!(Instant::now() < limit, "{what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

impl Bench {
    fn new() -> Self {
        Self::ruled(gate::open())
    }

    fn ruled(rule: gate::Rule) -> Self {
        Self::with(|player| player.with_rule(rule))
    }

    fn with(change: impl FnOnce(Player) -> Player) -> Self {
        let folder = tempfile::tempdir().unwrap();
        let resources = Path::new(env!("CARGO_MANIFEST_DIR"));
        let resources = resources
            .ancestors()
            .skip(1)
            .find(|path| path.join("pklab.html").is_file())
            .unwrap();
        let paths = Paths::new(folder.path(), resources, 9, true).unwrap();
        let (fake, stage) = (Fake::default(), Arc::new(Stage::default()));
        let player = change(Player::new(Arc::clone(&stage), true));
        let profile = folder.path().join("profil.json");
        let social = SocialClient::with(&paths.res, profile, Box::new(Offline));
        let desktop = Box::new(fake.clone());
        let app = App::new(paths, Box::new(player), desktop, social);
        app.speech.set("fr");
        Self {
            folder,
            fake,
            stage,
            app,
        }
    }

    fn file(&self, name: &str) -> PathBuf {
        self.folder.path().join("roms").join(name)
    }

    fn cartridge(&self, name: &str, program: &[u8]) -> String {
        let mut rom = vec![0; 0x8000];
        rom[0x100..0x104].copy_from_slice(&[0x00, 0xC3, 0x50, 0x01]);
        rom[0x150..0x150 + program.len()].copy_from_slice(program);
        rom[0x147] = 0x03;
        rom[0x149] = 0x02;
        let sum = rom[0x134..0x14D]
            .iter()
            .fold(0_u8, |sum, byte| sum.wrapping_sub(*byte).wrapping_sub(1));
        rom[0x14D] = sum;
        let path = self.file(&format!("{name}.gbc"));
        fs::write(&path, rom).unwrap();
        py::text(&path)
    }

    fn call(&self, method: Method, route: &str, body: &Value) -> Value {
        let mut call = Call::new(method, &format!("/api/{route}"));
        call.body = body.to_string().into_bytes();
        call.kind = Some("application/json".into());
        call.length = Some(call.body.len().to_string());
        let reply = routes::answer(&self.app, &call);
        assert_eq!(reply.status, 200, "{route}");
        serde_json::from_slice(&reply.body).unwrap()
    }

    fn page(&self) -> Value {
        let call = Call::new(Method::Get, "/pokemon_battle_data.json");
        let reply = routes::answer(&self.app, &call);
        serde_json::from_slice(&reply.body).unwrap()
    }

    fn team(&self) -> Vec<i64> {
        let page = self.page();
        let mons = page["playerMons"].as_array().into_iter().flatten();
        mons.map(|mon| mon["level"].as_i64().unwrap()).collect()
    }

    fn post(&self, route: &str, body: Value) -> Value {
        self.call(Method::Post, route, &body)
    }

    fn get(&self, route: &str) -> Value {
        self.call(Method::Get, route, &json!({}))
    }

    fn launch(&self, rom: &str, state: bool) -> Value {
        self.post(
            "launch",
            json!({"engine": "mgba", "rom": rom, "loadState": state}),
        )
    }

    fn first_byte(&self, name: &str) -> Option<u8> {
        fs::read(self.file(name)).ok()?.first().copied()
    }

    fn warned(&self) -> Vec<String> {
        self.fake.0.warned.lock().unwrap().clone()
    }
}

#[test]
fn handmade_ds_rom_draws_and_reads_a_key_and_the_stylus() {
    let bench = Bench::new();
    let path = bench.file("Palette.nds");
    fs::write(&path, palette_rom()).unwrap();
    let result = bench.post("launch", json!({"engine":"melonds","rom":py::text(&path)}));
    assert_eq!(result["ok"], true, "{result}");
    let stage = &bench.stage;
    let link = stage.link().unwrap();
    let frame = || link.image();
    until("nonuniform image", || {
        let image = frame();
        image.width == 256 && image.height == 384 && image.pixels.windows(2).any(|p| p[0] != p[1])
    });
    let first = frame();
    until("different image", || {
        let next = frame();
        first.number != next.number && first.pixels != next.pixels
    });
    let inputs = || {
        let bytes = link.read(0x0220_0000, 8).unwrap();
        (bytes[0] & 1, bytes[6] & 64)
    };
    until("released", || inputs() == (1, 64));
    stage.controls.set_keymap(Keymap::default());
    stage.controls.key(A_KEY, true);
    until("A", || inputs() == (0, 64));
    stage.press((128, 288), (256, 384));
    until("A plus stylus", || inputs() == (0, 0));
    stage.lift();
    stage.controls.key(A_KEY, false);
    until("released again", || inputs() == (1, 64));
    bench.post("stop", json!({}));
}

#[test]
fn a_game_is_launched_saved_and_left() {
    let bench = Bench::new();
    let rom = bench.cartridge("Un", &ONCE);
    assert_eq!(bench.post("embed-visibility", json!({}))["ok"], false);
    let reply = bench.launch(&rom, false);
    assert_eq!(reply["ok"], true, "{reply}");
    assert_eq!(reply["newGame"], true);
    assert_eq!(reply["rom"], rom);
    until("sauvegarde écrite", || {
        bench.first_byte("Un.sav") == Some(0x42)
    });
    let stage = &bench.stage;
    until("image", || stage.link().unwrap().image().width == 160);
    assert_eq!(bench.get("detect-status")["detected"], false);
    assert_eq!(bench.get("volume")["available"], true);
    bench.post("volume", json!({"muted": true}));
    assert!(stage.link().unwrap().track().is_muted());
    let save = py::text(&bench.file("Un.sav"));
    let refused = bench.post("save-write", json!({"path": save, "money": 1}));
    assert_eq!(
        refused["error"],
        "Quitte la partie avant de modifier cette sauvegarde."
    );
    let hidden = bench.post("embed-visibility", json!({"visible": false}));
    assert_eq!(hidden["ok"], true);
    assert!(!stage.layout().shown());
    bench.post("stop", json!({}));
    assert!(stage.link().is_none());
    assert_eq!(bench.first_byte("Un.sav"), Some(0x42));
    assert_eq!(bench.get("volume")["available"], false);
    assert_eq!(bench.launch(&rom, false)["newGame"], false);
    assert!(stage.layout().shown());
    assert!(bench.warned().is_empty());
}

#[test]
fn a_new_game_replaces_the_first_one() {
    let bench = Bench::new();
    let (one, two) = (
        bench.cartridge("Un", &ONCE),
        bench.cartridge("Deux", &BUTTONS),
    );
    assert_eq!(bench.launch(&one, false)["ok"], true);
    let first = bench.stage.link().unwrap();
    until("sauvegarde écrite", || {
        bench.first_byte("Un.sav") == Some(0x42)
    });
    assert_eq!(bench.launch(&two, false)["ok"], true);
    assert!(first.is_stopped());
    assert_eq!(bench.app.live.playing().unwrap().rom, two);
    fs::write(bench.file("Faux.gba"), [0; 4]).unwrap();
    let broken = py::text(&bench.file("Faux.gbc"));
    fs::write(&broken, [0; 4]).unwrap();
    assert_eq!(bench.launch(&broken, false)["ok"], false);
}

#[test]
fn the_quick_state_asked_when_leaving_can_be_resumed() {
    let bench = Bench::new();
    let rom = bench.cartridge("Un", &ONCE);
    let ask = || bench.post("confirm-quit-to-library", json!({}))["choice"].clone();
    assert_eq!(ask(), "nosave");
    bench.launch(&rom, false);
    until("sauvegarde écrite", || {
        bench.first_byte("Un.sav") == Some(0x42)
    });
    assert_eq!(ask(), "cancel");
    *bench.fake.0.choice.lock().unwrap() = Some(false);
    assert_eq!(ask(), "nosave");
    assert!(!bench.file("Un.ss1").exists());
    *bench.fake.0.choice.lock().unwrap() = Some(true);
    assert_eq!(ask(), "save");
    assert!(bench.file("Un.ss1").is_file());
    bench.post("stop", json!({}));
    let reply = bench.launch(&rom, true);
    assert_eq!(reply["ok"], true, "{reply}");
    assert_eq!(reply["newGame"], false);
    bench.post("stop", json!({}));
    fs::write(bench.file("Un.ss1"), b"abime").unwrap();
    assert_eq!(bench.launch(&rom, true)["ok"], false);
    assert!(bench.app.live.playing().is_none());
    assert_eq!(bench.first_byte("Un.sav"), Some(0x42));
}

#[test]
fn the_speed_follows_the_page_and_starts_again_at_one() {
    let bench = Bench::new();
    assert_eq!(bench.get("fast-forward")["available"], false);
    assert_eq!(bench.post("fast-forward", json!({"speed": 5}))["ok"], false);
    let rom = bench.cartridge("Un", &ONCE);
    bench.launch(&rom, false);
    let speed = |speed: Value| bench.post("fast-forward", json!({"speed": speed}));
    assert_eq!(speed(json!(5)), json!({"ok": true, "speed": 5}));
    assert_eq!(speed(json!("10")), json!({"ok": true, "speed": 10}));
    assert_eq!(speed(json!(3)), json!({"ok": false, "speed": 10}));
    assert_eq!(speed(json!(2.0)), json!({"ok": true, "speed": 2}));
    until("images comptées", || {
        let shown = bench.get("fast-forward");
        shown["fps"]
            .as_u64()
            .is_some_and(|fps| (90..=150).contains(&fps))
    });
    assert_eq!(speed(json!(100)), json!({"ok": true, "speed": 100}));
    until("sans limite", || {
        let shown = bench.get("fast-forward");
        shown["fps"].as_u64().is_some_and(|fps| fps > 130)
    });
    assert_eq!(speed(json!(null)), json!({"ok": true, "speed": 1}));
    speed(json!(20));
    bench.launch(&rom, false);
    let shown = bench.get("fast-forward");
    assert_eq!(
        (&shown["speed"], &shown["available"]),
        (&json!(1), &json!(true))
    );
    assert_eq!(bench.get("shiny4-status")["quickState"], true);
}

#[test]
fn a_quick_state_is_loaded_while_playing_and_the_mgba_one_is_kept() {
    let bench = Bench::new();
    let rom = bench.cartridge("Un", &BUTTONS);
    let live = &bench.app.live;
    assert_eq!(
        live.load_state(&bench.app),
        Err("Aucun jeu en cours".into())
    );
    bench.launch(&rom, false);
    let none = live.load_state(&bench.app).unwrap_err();
    assert!(none.starts_with("Aucun état rapide"), "{none}");
    let state = bench.file("Un.ss1");
    fs::write(&state, b"\x89PNG ancien").unwrap();
    assert!(live
        .load_state(&bench.app)
        .unwrap_err()
        .contains("incompatible"));
    live.save_state(&bench.app).unwrap();
    let kept = fs::read_dir(bench.folder.path().join("roms")).unwrap();
    let kept: Vec<_> = kept
        .map(|entry| entry.unwrap().path())
        .filter(|path| py::text(path).contains("Un.mgba-"))
        .collect();
    assert_eq!(kept.len(), 1);
    assert_eq!(fs::read(&kept[0]).unwrap(), b"\x89PNG ancien");
    let frames = || bench.stage.link().unwrap().stats().frames;
    until("la partie avance", || frames() > 30);
    live.load_state(&bench.app).unwrap();
    live.save_state(&bench.app).unwrap();
    assert!(bench.get("fast-forward")["available"] == true);
}

#[test]
fn every_state_goes_through_the_same_gate_and_each_run_is_new() {
    let seen: Arc<Mutex<Vec<(gate::Moment, String)>>> = Arc::default();
    let shut = Arc::new(Mutex::new(false));
    let (notes, door) = (Arc::clone(&seen), Arc::clone(&shut));
    let bench = Bench::ruled(Box::new(move |_, loading| {
        assert!(!loading.data.is_empty() && loading.state.is_file());
        assert!(loading.rom.ends_with("Un.gbc") && loading.save.ends_with("Un.sav"));
        let note = (loading.moment, loading.run.to_string());
        notes.lock().unwrap().push(note);
        if *door.lock().unwrap() {
            Err("échange pas encore sauvegardé".into())
        } else {
            Ok(())
        }
    }));
    let rom = bench.cartridge("Un", &BUTTONS);
    let live = &bench.app.live;
    assert_eq!(live.run(), None);
    bench.launch(&rom, false);
    let first = live.run().unwrap();
    assert_eq!(first.len(), 32);
    live.save_state(&bench.app).unwrap();
    live.load_state(&bench.app).unwrap();
    *shut.lock().unwrap() = true;
    let refused = live.load_state(&bench.app).unwrap_err();
    assert_eq!(refused, "échange pas encore sauvegardé");
    assert!(live.in_game());
    bench.post("stop", json!({}));
    let reply = bench.launch(&rom, true);
    assert_eq!(
        (&reply["ok"], &reply["error"]),
        (&json!(false), &json!("échange pas encore sauvegardé"))
    );
    assert!(live.playing().is_none());
    *shut.lock().unwrap() = false;
    assert_eq!(bench.launch(&rom, true)["ok"], true);
    let second = live.run().unwrap();
    assert_ne!(first, second);
    let seen = seen.lock().unwrap();
    let moments: Vec<_> = seen.iter().map(|(moment, _)| *moment).collect();
    use gate::Moment::{Launch, Playing};
    assert_eq!(moments, [Playing, Playing, Launch, Launch]);
    assert_eq!((&seen[0].1, &seen[3].1), (&first, &second));
    assert_ne!(seen[2].1, second);
}

#[test]
fn an_inversion_kept_from_melonds_by_an_older_version_is_forgotten() {
    let bench = Bench::new();
    let old = json!({"screens": {"ScreenSwap": true, "IntegerScaling": true}});
    let file = bench.folder.path().join("reglages_jeu.json");
    fs::write(file, old.to_string()).unwrap();
    let screens = bench.get("game-settings")["settings"]["screens"].clone();
    assert_eq!(screens["ScreenSwap"], false);
    assert_eq!(screens["IntegerScaling"], true);
}

#[test]
fn movement_profiles_and_circle_keys_survive_reload() {
    use pklab_app::prefs::Prefs;
    use pklab_play::Button;
    let bench = Bench::new();
    let path = bench.folder.path().join("reglages_jeu.json");
    fs::write(&path, br#"{"pad":{"A":"StickLeft"},"ds":{"Up":85}}"#).unwrap();
    let old = bench.get("game-settings");
    assert_eq!(old["settings"]["ctr"]["CircleUp"], 85);
    assert_eq!(old["settings"]["ctr"]["Up"], 84);
    assert_eq!(old["settings"]["pad3ds"]["A"], "StickLeft");
    assert_eq!(old["settings"]["pad3ds"]["CircleLeft"], Value::Null);
    let set = |body: Value| bench.post("game-settings", body);
    let keys = set(json!({"action":"set","part":"ctr","button":"CircleUp","code":84}));
    assert_eq!(keys["settings"]["ctr"]["Up"], 85);
    assert_eq!(keys["settings"]["ds"]["Up"], 85);
    let swapped = set(json!({"action":"move","part":"pad3ds","mode":"cross"}));
    assert_eq!(swapped["settings"]["pad3ds"]["CircleUp"], "DPadUp");
    assert_eq!(swapped["settings"]["pad3ds"]["Up"], "StickUp");
    let prefs = Prefs::load(&bench.app);
    let masks = prefs.pad_masks(true);
    assert!(masks.contains(&("DPadUp".into(), Button::Up.stick())));
    assert!(masks.contains(&("StickUp".into(), Button::Up.mask())));
    let keyboard = prefs.keymap(Model::Nintendo3Ds);
    assert_eq!(keyboard.mask(84), Button::Up.stick());
    assert_eq!(keyboard.mask(85), Button::Up.mask());
    let both = set(json!({"action":"move","part":"pad3ds","mode":"both"}));
    assert_eq!(
        both["settings"]["pad3ds"]["CircleUp"],
        json!(["StickUp", "DPadUp"])
    );
    let again = Bench::new();
    fs::copy(path, again.folder.path().join("reglages_jeu.json")).unwrap();
    let loaded = again.get("game-settings");
    assert_eq!(loaded["settings"], both["settings"]);
    let single = set(json!({"action":"move","part":"pad","mode":"cross"}));
    assert_eq!(single["settings"]["pad"]["Up"], "DPadUp");
    assert_eq!(single["settings"]["pad"]["CircleUp"], Value::Null);
    assert!(Prefs::load(&bench.app)
        .pad_masks(false)
        .contains(&("StickUp".into(), 0)));
    let pair =
        set(json!({"action":"set","part":"pad3ds","button":"B","input":"StickUp","index":1}));
    assert_eq!(pair["settings"]["pad3ds"]["B"], json!(["South", "StickUp"]));
    assert_eq!(pair["settings"]["pad3ds"]["CircleUp"], "DPadUp");
    let cleared = set(json!({"action":"set","part":"pad3ds","button":"B","index":1,"input":null}));
    assert_eq!(cleared["settings"]["pad3ds"]["B"], "South");
    let reset = set(json!({"action":"reset","part":"pad3ds"}));
    assert_eq!(reset["settings"]["pad3ds"]["CircleUp"], "StickUp");
    assert_eq!(reset["settings"]["pad"], single["settings"]["pad"]);
    fs::write(bench.folder.path().join("reglages_jeu.json"), b"{").unwrap();
    assert_eq!(
        Prefs::load(&bench.app).json()["pad3ds"]["CircleUp"],
        "StickUp"
    );
}

#[test]
fn keys_pad_and_screens_are_chosen_and_kept_without_touching_the_emulators() {
    let bench = Bench::new();
    let melon = bench.folder.path().join("melonds");
    fs::create_dir_all(&melon).unwrap();
    let theirs =
        "[Instance0.Keyboard]\nA = 74\n[Instance0.Window0]\nScreenLayout = 2\nScreenSizing = 1\n";
    fs::write(melon.join("melonDS.toml"), theirs).unwrap();
    let set = |body: Value| bench.post("game-settings", body);
    let shown = bench.get("game-settings");
    assert_eq!(shown["model"], Value::Null);
    let settings = &shown["settings"];
    assert_eq!(
        (&settings["ds"]["A"], &settings["ds"]["B"]),
        (&json!(74), &json!(0x5A))
    );
    assert_eq!(settings["screens"]["ScreenLayout"], 2);
    assert_eq!(settings["gb"].get("X"), None);
    assert_eq!(settings["shortcuts"]["save"]["key"], Value::Null);
    assert_eq!(shown["preview"].as_array().unwrap().len(), 2);
    let after = set(json!({"action": "set", "part": "ds", "button": "A", "code": 0x5A}));
    assert_eq!(after["ok"], true, "{after}");
    let ds = &after["settings"]["ds"];
    assert_eq!((&ds["A"], &ds["B"]), (&json!(0x5A), &json!(74)));
    let pad = set(json!({"action": "set", "part": "pad", "button": "A", "input": "South"}));
    let pad = &pad["settings"]["pad"];
    assert_eq!((&pad["A"], &pad["B"]), (&json!("South"), &json!("East")));
    let stick = set(json!({"action": "set", "part": "pad", "button": "A", "input": "StickLeft"}));
    assert_eq!(stick["settings"]["pad"]["A"], "StickLeft");
    let shortcut = set(json!({
        "action": "set", "part": "shortcuts", "shortcut": "speedUp", "device": "key", "code": 85
    }));
    assert_eq!(shortcut["settings"]["shortcuts"]["speedUp"]["key"], 85);
    let shortcut = set(json!({
        "action": "set", "part": "shortcuts", "shortcut": "speedUp", "device": "pad", "input": "StickRight"
    }));
    assert_eq!(
        shortcut["settings"]["shortcuts"]["speedUp"]["pad"],
        "StickRight"
    );
    let duplicate = set(json!({
        "action": "set", "part": "shortcuts", "shortcut": "speedDown", "device": "key", "code": 85
    }));
    assert_eq!(duplicate["ok"], false);
    let duplicate = set(json!({
        "action": "set", "part": "shortcuts", "shortcut": "load", "device": "pad", "input": "StickRight"
    }));
    assert_eq!(duplicate["ok"], false);
    for wrong in [
        json!({"action": "set", "part": "ds", "button": "A", "code": 0x70}),
        json!({"action": "set", "part": "shortcuts", "shortcut": "save", "device": "key", "code": 16}),
        json!({"action": "set", "part": "gb", "button": "X", "code": 0x41}),
        json!({"action": "set", "part": "ds", "button": "Z", "code": 0x41}),
        json!({"action": "set", "part": "ds", "button": "A", "code": 70000}),
        json!({"action": "set", "part": "pad", "button": "A", "input": "Nez"}),
        json!({"action": "set", "part": "pad", "button": "A", "input": "StickDiagonal"}),
        json!({"action": "set", "part": "screens", "screens": {"ScreenSizing": 3}}),
        json!({"action": "set", "part": "autre"}),
        json!([]),
    ] {
        let refused = set(wrong);
        assert!(
            refused["ok"] == false && refused["error"].is_string(),
            "{refused}"
        );
        assert_eq!(refused["settings"]["ds"], *ds);
    }
    let screens = json!({"ScreenSizing": 4, "ScreenSwap": true});
    let single = set(json!({"action": "set", "part": "screens", "screens": screens}));
    assert_eq!(single["preview"].as_array().unwrap().len(), 1);
    assert_eq!(bench.stage.screens().sizing, 4);
    let beside = json!({"ScreenLayout": 1, "ScreenGap": 32});
    let other = set(json!({"action": "set", "part": "screens3ds", "screens": beside}));
    assert_eq!(other["settings"]["screens3ds"]["ScreenGap"], 32);
    assert_eq!(other["settings"]["screens"]["ScreenGap"], 0);
    assert_eq!(other["settings"]["screens"]["ScreenSizing"], 4);
    let kept = fs::read(bench.folder.path().join("reglages_jeu.json")).unwrap();
    let again = Bench::new();
    fs::write(again.folder.path().join("reglages_jeu.json"), kept).unwrap();
    let settings = again.get("game-settings")["settings"].clone();
    assert_eq!(
        (&settings["ds"]["A"], &settings["pad"]["A"]),
        (&json!(0x5A), &json!("StickLeft"))
    );
    assert_eq!(settings["screens"]["ScreenSwap"], true);
    assert_eq!(settings["screens3ds"]["ScreenLayout"], 1);
    assert_eq!(settings["shortcuts"]["speedUp"]["key"], 85);
    assert_eq!(settings["shortcuts"]["speedUp"]["pad"], "StickRight");
    let back = set(json!({"action": "reset", "part": "ds"}));
    assert_eq!(back["settings"]["ds"]["A"], 74);
    assert_eq!(back["settings"]["pad"]["A"], "StickLeft");
    let defaults = set(json!({"action": "reset", "part": "shortcuts"}));
    assert_eq!(
        defaults["settings"]["shortcuts"]["speedUp"]["key"],
        Value::Null
    );
    assert_eq!(
        fs::read_to_string(melon.join("melonDS.toml")).unwrap(),
        theirs
    );
    let rom = bench.cartridge("Un", &BUTTONS);
    set(json!({"action": "set", "part": "gb", "button": "A", "code": 0x4D}));
    assert_eq!(bench.get("embedded-menu")["menu"], json!([]));
    bench.launch(&rom, false);
    assert_eq!(
        bench.get("embedded-menu")["menu"].as_array().unwrap().len(),
        1
    );
    assert_eq!(bench.get("game-settings")["model"], "gb");
    until("repos", || bench.first_byte("Un.sav") == Some(0x0F));
    bench.stage.controls.key(0x4D, true);
    until("nouvelle touche", || {
        bench.first_byte("Un.sav") == Some(0x0E)
    });
    bench.stage.controls.key(0x4D, false);
    set(json!({"action": "set", "part": "gb", "button": "A", "code": 0x4B}));
    until("repos", || bench.first_byte("Un.sav") == Some(0x0F));
    bench.stage.controls.key(0x4B, true);
    until("touche changée en jeu", || {
        bench.first_byte("Un.sav") == Some(0x0E)
    });
    assert_eq!(
        bench.post("quick-state", json!({"action": "save"}))["ok"],
        true
    );
    assert!(bench.file("Un.ss1").is_file());
}

struct Stuck {
    frames: u32,
    freed: Arc<Mutex<bool>>,
}

impl Core for Stuck {}

impl Emulator for Stuck {
    fn run_frame(&mut self, _keys: u32) {
        self.frames += 1;
        while self.frames > 20 && !*self.freed.lock().unwrap() {
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn frame(&self) -> Frame<'_> {
        Frame {
            width: 1,
            height: 1,
            pixels: &[0],
        }
    }

    fn audio_rate(&self) -> u32 {
        32768
    }

    fn take_audio(&mut self, _out: &mut Vec<i16>) {}

    fn read(&mut self, _address: u32, out: &mut [u8]) {
        out.fill(0);
    }

    fn write(&mut self, _address: u32, _data: &[u8]) {}

    fn save_data(&mut self) -> Option<Vec<u8>> {
        None
    }

    fn load_save_data(&mut self, _data: &[u8]) -> Result<(), Error> {
        Ok(())
    }

    fn save_state(&mut self) -> Result<Vec<u8>, Error> {
        Ok(vec![1])
    }

    fn load_state(&mut self, _data: &[u8]) -> Result<(), Error> {
        Ok(())
    }
}

#[test]
fn a_stuck_game_never_holds_the_page_nor_the_way_out() {
    let freed = Arc::new(Mutex::new(false));
    let end = Arc::clone(&freed);
    let bench = Bench::with(|player| {
        player.with_opener(Box::new(move |path, consoles| {
            if !path.ends_with("Fige.gbc") {
                return Cartridge::open(path, consoles);
            }
            let freed = Arc::clone(&end);
            Ok(Cartridge::with_core(Model::GameBoy, move || {
                let freed = Arc::clone(&freed);
                Ok(Box::new(Stuck { frames: 0, freed }))
            }))
        }))
    });
    let stuck = bench.cartridge("Fige", &BUTTONS);
    let sound = bench.cartridge("Un", &ONCE);
    assert_eq!(bench.launch(&stuck, false)["ok"], true);
    let link = bench.stage.link().unwrap();
    until("cœur figé", || link.stats().frames >= 20);
    let mut slowest = Duration::ZERO;
    until("le joueur est prévenu", || {
        let asked = Instant::now();
        for route in [
            "volume",
            "fast-forward",
            "detect-status",
            "cheats",
            "game-settings",
        ] {
            bench.get(route);
        }
        slowest = slowest.max(asked.elapsed());
        !bench.warned().is_empty()
    });
    assert!(slowest < Duration::from_millis(500), "{slowest:?}");
    assert!(bench.warned()[0].starts_with("Le jeu ne répond plus."));
    let asked = Instant::now();
    assert!(bench.app.live.save_state(&bench.app).is_err());
    assert_eq!(
        bench.post("give-cheat", json!({"cheat": "heal"}))["ok"],
        false
    );
    assert!(asked.elapsed() < Duration::from_millis(500));
    let asked = Instant::now();
    assert_eq!(bench.launch(&sound, false)["ok"], true);
    assert!(asked.elapsed() < Duration::from_secs(7));
    until("sauvegarde écrite", || {
        bench.first_byte("Un.sav") == Some(0x42)
    });
    assert_eq!(bench.warned().len(), 2);
    bench.post("stop", json!({}));
    *freed.lock().unwrap() = true;
}

fn crystal_team(bench: &Bench) -> String {
    let mut team = vec![3, 25, 155, 81, 0xFF, 0, 0, 0];
    for (slot, species) in (0..).zip([25, 155, 81]) {
        let mut mon = [0; 48];
        (mon[0], mon[0x15], mon[0x1F]) = (species, 0x11 * (slot + 1), 10 + slot);
        (mon[0x23], mon[0x25]) = (20, 30);
        team.extend(mon);
    }
    team.resize(8 + 288, 0);
    team.extend((0..132).map(|by| by / 11 + 0x80));
    let places = [
        (0xD432_u16, vec![2, 0, 0, 0, 0, 0, 0]),
        (0xD22D, vec![0]),
        (0xC2DC, vec![0]),
        (0xDCD7, team),
    ];
    let mut program = vec![];
    for (at, data) in places {
        let [low, high] = at.to_le_bytes();
        program.extend([0x21, low, high]);
        program.extend(data.iter().flat_map(|byte| [0x3E, *byte, 0x22]));
    }
    program.extend([0x18, 0xFE]);
    let path = bench.cartridge("Cristal", &program);
    let mut rom = fs::read(&path).unwrap();
    rom[0x134..0x13E].copy_from_slice(b"PM_CRYSTAL");
    fs::write(&path, rom).unwrap();
    path
}

#[test]
fn the_page_changes_the_order_of_the_team() {
    let bench = Bench::new();
    let ask = |seen: &Value, wanted: &Value| {
        bench.post("party-order", json!({"seen": seen, "wanted": wanted}))
    };
    let none = json!(["0000000000000001", "0000000000000002"]);
    assert_eq!(ask(&none, &none)["error"], "Aucun jeu détecté");
    let rom = crystal_team(&bench);
    assert_eq!(bench.launch(&rom, false)["ok"], true);
    until("équipe lue", || bench.team() == [10, 11, 12]);
    let keys = || -> Vec<Value> {
        let page = bench.page();
        let mons = page["playerMons"].as_array().unwrap().iter();
        mons.map(|mon| mon["key"].clone()).collect()
    };
    let seen = keys();
    let [a, b, c] = [0, 1, 2].map(|i| seen[i].clone());
    for (seen, wanted) in [
        (json!(null), json!(null)),
        (json!([a, b, c]), json!([a, b])),
        (json!([a, b, c]), json!([a, b, b])),
        (json!([a, b, c]), json!([a, b, "x"])),
        (json!([a, b, c]), json!([a, b, 7])),
        (json!([a, b, c]), json!({"0": a})),
    ] {
        let refused = ask(&seen, &wanted);
        assert_eq!(refused["error"], "Ordre d'équipe invalide", "{wanted}");
    }
    let stale = ask(&json!([b, a, c]), &json!([a, b, c]));
    assert_eq!(stale["error"], "L'équipe vient de changer, réessaie");
    let link = bench.stage.link().unwrap();
    link.set_paused(true);
    let paused = ask(&json!([a, b, c]), &json!([c, a, b]));
    assert_eq!(paused["ok"], false);
    link.set_paused(false);
    assert_eq!(bench.team(), [10, 11, 12]);
    let done = ask(&json!([a, b, c]), &json!([c, a, b]));
    assert_eq!(done, json!({"ok": true, "error": null}));
    until("nouvel ordre", || bench.team() == [12, 10, 11]);
    assert_eq!(keys(), [c, a, b]);
    bench.post("stop", json!({}));
}

fn burn_pc(path: &str) {
    let mut rom = fs::read(path).unwrap();
    let codes: [(usize, &[u8]); 11] = [
        (
            0x5200,
            &[
                0xFA, 0x5D, 0xD9, 0xFE, 4, 0x28, 18, 0xFE, 8, 0x28, 14, 0xFA, 0x4D, 0xD8, 0xCB,
                0x57, 0x20,
            ],
        ),
        (
            0x5000,
            &[
                0x21, 0x5C, 0xD4, 0x7E, 0xA7, 0xC0, 0x36, 1, 0x23, 0x70, 0x23, 0x73, 0x23, 0x72,
                0x37, 0xC9,
            ],
        ),
        (
            0x5040,
            &[
                0xFA, 0x5C, 0xD4, 0xA7, 0xC8, 0x21, 0x5E, 0xD4, 0x2A, 0x66, 0x6F, 0xFA, 0x5D, 0xD4,
                0xCD, 0, 0x26, 0x37,
            ],
        ),
        (
            0x5080,
            &[
                0xAF, 0xEA, 0x32, 0xD4, 0xFA, 0x32, 0xD4, 0x21, 1, 1, 0xEF, 0xFA, 0x32, 0xD4, 0xFE,
                3, 0x20,
            ],
        ),
        (
            0x50C0,
            &[
                0xAF, 0xFA, 0x38, 0xD4, 0xA7, 0xC0, 0xCD, 1, 1, 0xCD, 1, 1, 0x38, 27, 0xCD, 1, 1,
                0x38, 22, 0xCD, 1, 1, 0x38,
            ],
        ),
        (0x5100, &[0xF5, 0x3E, 1, 0xEA, 0x37, 0xD4, 0xF1, 0xC9]),
        (
            0x5140,
            &[
                0xFA, 0xDC, 0xC2, 0xA7, 0x20, 0x24, 0x21, 0x4D, 0xD8, 0xCB, 0x56, 0x28, 10, 0x3E,
                4, 0x21, 1, 1, 0xCF,
            ],
        ),
        (
            0x5180,
            &[
                0xCD, 1, 1, 0xD8, 0xCD, 1, 1, 0x21, 1, 1, 0xCD, 1, 1, 0x21, 1, 1, 0xCD, 1, 1, 0x21,
                1, 1, 0xCD, 1, 1, 0xAF, 0xE0, 0xD4, 0xCD, 1, 1, 0xEA, 1, 1, 0xCD, 1, 1, 0x38,
            ],
        ),
        (
            0x51C0,
            &[
                0x21, 0, 0x53, 0x19, 0x19, 0x19, 0x46, 0x23, 0x2A, 0x66, 0x6F, 0x78, 0xCF,
            ],
        ),
        (0x5300 + 28 * 3, &[1, 0x80, 0x51]),
        (0x6000, &[0x47, 0x0F, 28, 0, 0x49, 0x91]),
    ];
    for (at, code) in codes {
        rom[at..at + code.len()].copy_from_slice(code);
    }
    fs::write(path, rom).unwrap();
}

#[test]
fn the_page_opens_the_pc_of_the_game() {
    let bench = Bench::new();
    let give = || bench.post("give-cheat", json!({"cheat": "pc"}));
    let shown = || -> Value {
        let cheats = bench.get("cheats")["cheats"].clone();
        let pc = cheats.as_array().unwrap().iter();
        pc.filter(|cheat| cheat["key"] == "pc").cloned().collect()
    };
    let rom = crystal_team(&bench);
    assert_eq!(bench.launch(&rom, false)["ok"], true);
    until("équipe lue", || bench.team() == [10, 11, 12]);
    assert_eq!(shown(), json!([]));
    assert_eq!(give()["error"], "Le PC de ce jeu n'a pas été trouvé");
    bench.post("stop", json!({}));
    burn_pc(&rom);
    assert_eq!(bench.launch(&rom, false)["ok"], true);
    until("équipe lue", || bench.team() == [10, 11, 12]);
    let ready = json!([{"key": "pc", "label": "Accéder au PC"}]);
    until("bouton affiché", || shown() == ready);
    let link = bench.stage.link().unwrap();
    link.set_paused(true);
    let off = json!([{"key": "pc", "label": "Accéder au PC", "off": true}]);
    assert_eq!(shown(), off);
    assert_eq!(give()["error"], "Reprends la partie avant d'ouvrir le PC");
    link.set_paused(false);
    until("lecture reprise", || shown() == ready);
    assert_eq!(give(), json!({"ok": true, "error": null}));
    bench.post("stop", json!({}));
}

struct RealDs<'a> {
    bench: &'a Bench,
    link: Link,
    name: &'a str,
}

impl<'a> RealDs<'a> {
    fn start(bench: &'a Bench, rom: &Path, name: &'a str) -> Self {
        let begun = bench.post("launch", json!({"engine": "melonds", "rom": py::text(rom)}));
        assert_eq!(begun["ok"], true, "{begun}");
        let link = bench.stage.link().unwrap();
        let game = Self { bench, link, name };
        assert_eq!(game.shown(), None, "{name}");
        game.wait(1000);
        if name.starts_with("pt") {
            for rest in [25, 155, 235, 700] {
                game.press(1, rest);
            }
        } else {
            let found = (0..14).find(|_| {
                game.press(1, 150);
                game.shown() == Some(true)
            });
            println!("{name} bouton après {found:?} appuis");
        }
        game
    }

    fn wait(&self, frames: u64) {
        let end = self.link.image().number + frames;
        until("images du jeu", || self.link.image().number >= end);
        assert!(self.bench.page()["battleType"].is_null(), "{}", self.name);
    }

    fn steps(&self, script: &str) {
        for step in script.split_whitespace() {
            let (name, rest) = step.split_at(1);
            let key = match name {
                "A" => key::A,
                "B" => key::B,
                "X" => key::X,
                "Y" => key::Y,
                "L" => key::LEFT,
                "R" => key::RIGHT,
                _ => key::DOWN,
            };
            self.press(key, rest.parse().unwrap_or(36));
        }
    }

    fn leave(&self) {
        let found = (0..40).any(|_| {
            let ready = self.shown() == Some(true);
            if !ready {
                self.press(key::B, 60);
            }
            ready
        });
        assert!(found, "{} toujours pas sur le terrain", self.name);
    }

    fn start_ctr(bench: &'a Bench, rom: &str, name: &'a str) -> Self {
        let begun = bench.post("launch", json!({"engine": "azahar", "rom": rom}));
        assert_eq!(begun["ok"], true, "{begun}");
        let link = bench.stage.link().unwrap();
        let game = Self { bench, link, name };
        game.wait(600);
        game.press(key::START, 600);
        game.press(key::A, 600);
        game.press(key::A, 600);
        game.leave();
        game.wait(120);
        game.leave();
        game
    }

    fn press(&self, key: u32, rest: u64) {
        self.link.keys().hold(key);
        self.wait(5);
        self.link.keys().release();
        self.wait(rest);
    }

    fn play(&self, script: &str) {
        for word in script.split_whitespace() {
            if let Ok(frames) = word.parse() {
                self.wait(frames);
                continue;
            }
            for key in word.chars() {
                let key = match key {
                    'A' => 1,
                    'B' => 2,
                    'R' => 16,
                    'L' => 32,
                    'U' => 64,
                    'D' => 128,
                    _ => 1024,
                };
                self.press(key, 25);
            }
        }
    }

    fn give(&self) -> Value {
        self.bench.post("give-cheat", json!({"cheat": "pc"}))
    }

    fn open(&self) {
        until("bouton prêt", || self.shown() == Some(true));
        assert_eq!(self.give(), json!({"ok": true, "error": null}));
        self.wait(250);
    }

    fn shown(&self) -> Option<bool> {
        let cheats = self.bench.get("cheats")["cheats"].clone();
        let mut cheats = cheats.as_array().unwrap().iter();
        let pc = cheats.find(|cheat| cheat["key"] == "pc");
        pc.map(|pc| pc.get("off").is_none())
    }

    fn photo(&self, folder: &Path, step: &str) {
        let image = self.link.image();
        let pixels = image.pixels.iter();
        let raw: Vec<u8> = pixels.flat_map(|pixel| pixel.to_le_bytes()).collect();
        fs::write(folder.join(format!("{}_{step}.raw", self.name)), raw).unwrap();
    }
}

fn copied_ds(bench: &Bench, source: &Path, name: &str) -> PathBuf {
    let rom = bench.file(&format!("{name}.nds"));
    for kind in ["nds", "sav"] {
        let copy = rom.with_extension(kind);
        fs::copy(source.join(format!("{name}.{kind}")), copy).unwrap();
    }
    rom
}

#[test]
#[ignore = "requires PKLAB_PC_DS, a folder of DS games with their saves"]
fn real_ds_games_open_their_pc_through_the_page() {
    let source = PathBuf::from(std::env::var_os("PKLAB_PC_DS").unwrap());
    let busy = "Le jeu est occupé : finis ton pas, ferme le menu ou le dialogue, puis réessaie";
    for name in ["pt", "dp", "ss", "bw", "b2", "w2", "pe"] {
        let bench = Bench::new();
        let rom = copied_ds(&bench, &source, name);
        let game = RealDs::start(&bench, &rom, name);
        game.photo(&source, "terrain");
        game.open();
        game.photo(&source, "pc");
        assert_eq!(game.give()["error"], busy);
        game.play("BBBBBB 120");
        until("bouton revenu", || game.shown() == Some(true));
        game.link.keys().hold(128);
        game.wait(48);
        game.link.keys().release();
        game.wait(60);
        game.photo(&source, "marche");
        game.play("X 60");
        assert_eq!(game.give()["error"], busy);
        until("bouton éteint", || game.shown() == Some(false));
        game.play("B 60");
        game.open();
        game.photo(&source, "pc2");
        game.play("BBBBBB 120");
        until("bouton revenu", || game.shown() == Some(true));
        bench.post("stop", json!({}));
    }
}

#[test]
#[ignore = "requires PKLAB_PC_CYCLE, a folder of DS games whose saves hold two Pokemon"]
fn real_ds_games_keep_every_pokemon_through_the_page() {
    let source = PathBuf::from(std::env::var_os("PKLAB_PC_CYCLE").unwrap());
    let names = std::env::var("PKLAB_PC_GAMES").unwrap_or("pt dp ss pe bw b2 w2".into());
    for name in names.split_whitespace() {
        let bench = Bench::new();
        let rom = copied_ds(&bench, &source, name);
        let unova = ["bw", "b2", "w2"].iter().any(|game| name.starts_with(game));
        let (put, take, save) = if unova {
            (
                "UUA 60 RAA 40 LL 50 A 50 R 40 LAA 50 LDA 40 B 50 BB 80 BB 240",
                "RRRRR 40 A 50 A 50 UUA 60 RA 50 BBBBB 240",
                "X 60 DDDA 250 A 1000 1000 1000 500 BB 200",
            )
        } else if name.starts_with("ss") {
            (
                "UUA 60 RAA 50 R 50 A 60 LL 50 A 50 RRD 60 A 50 BBBBBBB 240",
                "AA 60 L 60 A 50 BBBBBB 240",
                "X RA 200 A 200 A 800 800 BB 60",
            )
        } else {
            (
                "UUA 40 RADDDA 60 A 120 LAA 30 BB 60 BB 210",
                "ADDDA 120 BB 240",
                "X DDDDA 200 A 200 A 800 800 BB 60",
            )
        };
        let disk = || fs::read(rom.with_extension("sav")).unwrap();
        let keep = |step: &str| {
            fs::write(source.join(format!("{name}_{step}.sav")), disk()).unwrap();
        };
        let start = || RealDs::start(&bench, &rom, name);
        let stop = || {
            bench.post("stop", json!({}));
        };

        let game = start();
        let team = bench.team();
        assert_eq!(team.len(), 2, "{name}");
        let size = |wanted: usize| bench.team().len() == wanted;
        game.open();
        game.play(put);
        game.photo(&source, "depose");
        until("dépôt lu", || size(1));
        game.play(save);
        game.photo(&source, "sauve");
        stop();
        keep("depose");

        let game = start();
        assert!(size(1), "{name}");
        game.open();
        game.play(take);
        game.photo(&source, "retire");
        until("retrait lu", || size(2));
        game.play(save);
        stop();
        keep("retire");

        let before = disk();
        let game = start();
        assert_eq!(bench.team(), team, "{name}");
        game.open();
        let state = source.join(format!("{name}.etat"));
        game.link.save_state_file(&state).unwrap();
        game.play(put);
        until("dépôt lu", || size(1));
        game.open();
        stop();
        assert!(disk() == before, "{name}");

        let game = start();
        game.link.load_state_file(&state).unwrap();
        game.wait(60);
        game.photo(&source, "etat");
        assert_ne!(game.shown(), Some(true), "{name}");
        assert_eq!(bench.team(), team, "{name}");
        game.play("BBBBBB 120");
        until("bouton revenu", || game.shown() == Some(true));
        game.play(save);
        game.photo(&source, "etat_sauve");
        stop();
        keep("etat");

        start();
        assert_eq!(bench.team(), team, "{name}");
        stop();
        println!("{name} cycle complet");
    }
}

fn plain(raw: &[u8]) -> Vec<u8> {
    let mut mon = pk6_decrypt(&raw[..232]);
    if mon[8..10] == [0; 2] {
        return vec![];
    }
    for at in [0xA2, 0xCA] {
        mon[at] = 0;
    }
    mon[6..8].fill(0);
    mon[0x62..0x66].fill(0);
    mon
}

fn stored(save: &[u8], gen: u8) -> [Vec<Vec<u8>>; 2] {
    let (save, notes) = Ctr::open(save, gen, None).unwrap();
    assert!(notes.is_empty(), "{notes:?}");
    let party = 0..save.party_count().unwrap();
    let mut party: Vec<_> = party.map(|i| plain(&save.read(Where::Party(i)))).collect();
    party.sort();
    let boxes = (0..save.boxes).flat_map(|b| (0..30).map(move |slot| (b, slot)));
    let boxes = boxes.map(|(b, slot)| plain(&save.read(Where::Box(b, slot))));
    [party, boxes.collect()]
}

fn with_two_left(save: &[u8], gen: u8) -> Vec<u8> {
    let (mut save, _) = Ctr::open(save, gen, None).unwrap();
    let empty = save.empty_slot().unwrap();
    save.set_party_count(2).unwrap();
    for i in 2..6 {
        let mut raw = empty.clone();
        raw.resize(save.read(Where::Party(i)).len(), 0);
        save.write(Where::Party(i), &raw).unwrap();
    }
    for b in 0..save.boxes {
        save.write(Where::Box(b, 0), &empty).unwrap();
    }
    save.finish().unwrap()
}

fn linked(from: &Path, to: &Path) {
    if from.is_file() {
        fs::hard_link(from, to).unwrap();
    } else if from.is_dir() {
        fs::create_dir(to).unwrap();
        for entry in fs::read_dir(from).unwrap() {
            let entry = entry.unwrap();
            linked(&entry.path(), &to.join(entry.file_name()));
        }
    }
}

#[test]
#[ignore = "requires PKLAB_PC_CTR, a folder with roms and saves of 3DS games"]
fn real_3ds_games_keep_every_pokemon_through_the_page() {
    let source = PathBuf::from(std::env::var_os("PKLAB_PC_CTR").unwrap());
    let names = std::env::var("PKLAB_PC_GAMES").unwrap();
    let busy = "Le jeu est occupé : finis ton pas, ferme le menu ou le dialogue, puis réessaie";
    for name in names.split_whitespace() {
        let bench = Bench::new();
        let file = bench.file(&format!("{name}.3ds"));
        let model = source.join(format!("roms/{name}.3ds"));
        linked(&model, &file);
        for side in [".exefsdir", ".romfsdir"] {
            let beside = |path: &Path| PathBuf::from(format!("{}{side}", path.display()));
            linked(&beside(&model), &beside(&file));
        }
        let rom = py::text(&file);
        let kind = name.split('-').next().unwrap();
        let (from, gen) = match kind {
            "X" | "Y" => ("Y", 6),
            "RO" | "AS" => ("RO", 6),
            "S" | "M" => ("S", 7),
            _ => ("US", 7),
        };
        let raw = fs::read(source.join(format!("saves/{from}.main"))).unwrap();
        let first = with_two_left(&raw, gen);
        let wanted = stored(&first, gen);
        let save = states::battery(&bench.app, "azahar", &rom).unwrap();
        fs::create_dir_all(save.parent().unwrap()).unwrap();
        fs::write(&save, &first).unwrap();
        let note = save.parent().unwrap().with_extension("metadata");
        fs::copy(source.join(format!("saves/{from}.format")), note).unwrap();
        let pids = || {
            let page = bench.page();
            let mons = page["playerMons"].as_array().into_iter().flatten();
            let mut pids: Vec<_> = mons.map(|mon| mon["pid"].as_u64()).collect();
            pids.sort();
            pids
        };
        let journal = || {
            let told = bench.post("journal", json!({"rom": rom, "nuzlocke": true}));
            let told = &told["journal"];
            let kept = [
                "captures",
                "encounters",
                "trainers",
                "routes",
                "events",
                "deaths",
            ];
            assert_eq!(told["captures"], 0, "{told}");
            kept.map(|key| told[key].clone())
        };
        let stop = || {
            bench.post("stop", json!({}));
        };

        let game = RealDs::start_ctr(&bench, &rom, name);
        until("équipe lue", || pids().len() == 2);
        let (team, before) = (pids(), journal());
        game.photo(&source, "terrain");
        game.open();
        assert_eq!(game.shown(), Some(false), "{name}");
        assert_eq!(game.give()["error"], busy, "{name}");
        let put = |photo: bool| {
            if gen == 6 {
                game.steps("A120 A120 A150 A60 A90 A90");
            } else {
                game.steps("R R R R R R A60 A60 L L L L L L A60");
            }
            if photo {
                game.photo(&source, "depose");
            }
            game.leave();
            until("dépôt lu", || pids().len() == 1);
        };
        put(true);
        game.link.keys().hold(key::STICK_DOWN);
        game.wait(20);
        let walking = game.give();
        game.link.keys().release();
        if walking["ok"] == false {
            assert_eq!(walking["error"], busy, "{name}");
            assert_eq!(game.give()["ok"], true, "{name}");
        } else {
            println!("{name} ouvert contre un mur");
        }
        game.wait(300);
        if gen == 6 {
            game.steps("A120 A120 D20 A150 A60 A90");
        } else {
            game.steps("A60 A60 R R R R R R R A60");
        }
        game.photo(&source, "retire");
        game.leave();
        until("retrait lu", || pids() == team);

        game.open();
        let state = source.join(format!("{name}.etat"));
        game.link.save_state_file(&state).unwrap();
        put(false);
        game.link.load_state_file(&state).unwrap();
        game.wait(60);
        game.photo(&source, "etat");
        assert_eq!(game.shown(), Some(false), "{name}");
        until("équipe de l'état", || pids() == team);
        game.leave();
        game.open();
        game.leave();

        game.wait(60);
        game.steps("X90");
        assert_eq!(game.shown(), Some(false), "{name}");
        assert_eq!(game.give()["error"], busy, "{name}");
        let touch = |x, y| {
            game.link.set_touch(Some((x, y)));
            game.wait(8);
            game.link.set_touch(None);
            game.wait(120);
        };
        match kind {
            "US" | "UM" => game.steps("Y120"),
            "S" | "M" => touch(240, 115),
            _ => touch(80, 185),
        }
        game.steps("A300 A300");
        game.leave();
        assert_eq!(journal(), before, "{name}");
        stop();
        let after = fs::read(&save).unwrap();
        assert!(after != first, "{name} sans sauvegarde");
        assert!(stored(&after, gen) == wanted, "{name}");

        let game = RealDs::start_ctr(&bench, &rom, name);
        until("équipe relue", || pids() == team);
        game.open();
        game.photo(&source, "reprise");
        game.leave();
        assert_eq!(journal(), before, "{name}");
        let rate = |ask: bool| {
            let (from, began) = (game.link.image().number, Instant::now());
            while began.elapsed() < Duration::from_secs(10) {
                if ask {
                    assert!(game.shown().is_some());
                }
                std::thread::sleep(Duration::from_millis(if ask { 1 } else { 50 }));
            }
            (game.link.image().number - from) as f64 / began.elapsed().as_secs_f64()
        };
        bench.post("fast-forward", json!({"speed": 100}));
        let speeds = [false, true, false, true].map(rate);
        bench.post("fast-forward", json!({"speed": 1}));
        let asked = Instant::now();
        (0..100).for_each(|_| assert!(game.shown().is_some()));
        println!(
            "{name} images/s sans, avec : {speeds:.1?} ; 100 lectures {:?}",
            asked.elapsed()
        );
        stop();
        println!("{name} cycle complet, {} cases", wanted[1].len());
    }
}

#[test]
fn a_randomized_game_shows_its_own_cards_and_a_shiny_calls_the_player() {
    let bench = Bench::new();
    let plain = bench.cartridge("Un", &BUTTONS);
    let mixed = bench.cartridge("Deux", &BUTTONS);
    let sheet =
        json!({"species": {"1": {"name": "Bulbizarre", "bs": [1, 2, 3]}}, "engineTypes": {}});
    fs::write(bench.file("Deux.pklab.json"), sheet.to_string()).unwrap();
    assert_eq!(bench.get("rom-fiche"), json!({"ok": false}));
    assert_eq!(bench.post("attention", json!({}))["ok"], false);
    bench.launch(&plain, false);
    assert_eq!(bench.get("rom-fiche"), json!({"ok": false}));
    bench.launch(&mixed, false);
    assert_eq!(bench.get("rom-fiche"), sheet);
    assert_eq!(bench.post("attention", json!({}))["ok"], true);
    assert_eq!(*bench.fake.0.attracted.lock().unwrap(), 1);
    fs::write(bench.file("Deux.pklab.json"), b"{").unwrap();
    assert_eq!(bench.get("rom-fiche"), json!({"ok": false}));
    bench.post("stop", json!({}));
}

#[test]
fn a_refusal_is_told_in_the_language_of_the_player() {
    let bench = Bench::new();
    let rom = bench.cartridge("Un", &BUTTONS);
    bench.launch(&rom, false);
    for (lang, wanted) in [
        ("fr", "Lance d'abord un jeu compatible dans PKLab"),
        ("en", "Start a compatible game in PKLab first"),
        ("es", "Primero inicia un juego compatible en PKLab"),
    ] {
        bench.app.speech.set(lang);
        assert_eq!(bench.post("shiny4-start", json!({}))["error"], wanted);
    }
    bench.post("stop", json!({}));
}

#[test]
fn any_game_leaves_the_screen_while_a_friend_is_watched() {
    let bench = Bench::new();
    let rom = bench.cartridge("Un", &BUTTONS);
    bench.launch(&rom, false);
    bench.post(
        "social-game-layout",
        json!({"spectating": true, "drawer": 0.4}),
    );
    let layout = bench.stage.layout();
    assert!(layout.spectating && !layout.shown() && layout.drawer.is_none());
    bench.post("social-game-layout", json!({"drawer": null}));
    assert!(!bench.stage.layout().spectating);
    bench.post("stop", json!({}));
}

#[test]
fn an_unwritable_save_is_told_and_kept_elsewhere() {
    let bench = Bench::new();
    let rom = bench.cartridge("Un", &BUTTONS);
    bench.launch(&rom, false);
    let controls = &bench.stage.controls;
    controls.set_keymap(Keymap::default());
    let saved = |byte| until("touche lue", || bench.first_byte("Un.sav") == Some(byte));
    saved(0x0F);
    controls.key(A_KEY, true);
    saved(0x0E);
    bench.post("social-game-layout", json!({"drawer": 0.4}));
    saved(0x0F);
    bench.post("social-game-layout", json!({"drawer": null}));
    controls.key(A_KEY, true);
    saved(0x0E);
    let save = bench.file("Un.sav");
    until("fichier remplacé par un dossier", || {
        let _ = fs::remove_file(&save);
        fs::create_dir(&save).is_ok()
    });
    fs::write(save.join("occupe"), b"x").unwrap();
    controls.key(A_KEY, false);
    until("avertissement", || {
        bench.get("volume");
        !bench.warned().is_empty()
    });
    assert!(bench.warned()[0].starts_with("Ta sauvegarde n'a pas pu être écrite."));
    bench.post("stop", json!({}));
    assert!(bench.app.live.playing().is_none());
    let kept = fs::read_dir(bench.folder.path().join("roms")).unwrap();
    let kept: Vec<PathBuf> = kept
        .map(|entry| entry.unwrap().path())
        .filter(|path| py::text(path).contains("Un.non-ecrite-"))
        .collect();
    assert_eq!(kept.len(), 1, "{:?}", bench.warned());
    assert!(fs::read(&kept[0]).unwrap().len() >= 0x2000);
    assert!(bench
        .warned()
        .iter()
        .any(|text| text.contains("non-ecrite")));
}

fn gold(bench: &Bench, name: &str) -> String {
    let rom = bench.cartridge(name, &ONCE);
    let mut raw = fs::read(&rom).unwrap();
    raw[0x104..0x108].copy_from_slice(&[0xCE, 0xED, 0x66, 0x66]);
    raw[0x134..0x13F].copy_from_slice(b"POKEMON_GLD");
    let sum = raw[0x134..0x14D]
        .iter()
        .fold(0_u8, |sum, byte| sum.wrapping_sub(*byte).wrapping_sub(1));
    raw[0x14D] = sum;
    fs::write(&rom, raw).unwrap();
    rom
}

#[test]
fn only_a_known_game_can_be_hunted() {
    let bench = Bench::new();
    let start = || bench.post("shiny4-start", json!({}));
    assert_eq!(start()["ok"], false);
    let rom = bench.cartridge("Un", &ONCE);
    bench.launch(&rom, false);
    assert_eq!(bench.get("shiny4-status")["available"], false);
    assert_eq!(start()["ok"], false);
    assert_eq!(bench.stage.links().len(), 1);
    assert_eq!(bench.post("shiny4-keep", json!({"i": 0}))["ok"], false);
}

#[test]
fn a_hunt_is_left_where_it_started() {
    let bench = Bench::new();
    let rom = gold(&bench, "Or");
    bench.launch(&rom, false);
    until("sauvegarde écrite", || {
        bench.first_byte("Or.sav") == Some(0x42)
    });
    let first = bench.stage.link().unwrap();
    assert_eq!(bench.get("shiny4-status")["available"], true);
    bench.post("volume", json!({"volume": 50}));
    let reply = bench.post("shiny4-start", json!({}));
    assert_eq!(reply["ok"], true, "{reply}");
    assert_eq!(bench.post("shiny4-start", json!({}))["ok"], true);
    let status = bench.get("shiny4-status");
    assert_eq!(status["active"], true);
    assert_eq!(status["slots"].as_array().unwrap().len(), 4);
    let four = bench.stage.links();
    assert_eq!(four.len(), 4);
    let quiet: Vec<bool> = four.iter().map(|link| link.track().is_muted()).collect();
    assert_eq!(quiet, [false, true, true, true]);
    assert_eq!(
        bench.post("quick-state", json!({"action": "save"}))["ok"],
        false
    );
    assert!(!bench.file("Or.ss1").exists());
    assert_eq!(bench.post("fast-forward", json!({"speed": 5}))["ok"], true);
    assert_eq!(bench.post("shiny4-reset", json!({}))["ok"], true);
    assert_eq!(bench.post("shiny4-quit", json!({}))["ok"], true);
    assert_eq!(bench.get("shiny4-status")["active"], false);
    assert_eq!(bench.stage.links().len(), 1);
    assert!(four.iter().all(|link| link.is_stopped()));
    assert!(!first.is_stopped() && !first.is_paused());
    bench.post("stop", json!({}));
    assert_eq!(bench.first_byte("Or.sav"), Some(0x42));
    assert!(bench.warned().is_empty(), "{:?}", bench.warned());
}

#[test]
fn the_kept_game_becomes_the_only_one() {
    let bench = Bench::new();
    let rom = gold(&bench, "Or");
    bench.launch(&rom, false);
    until("sauvegarde écrite", || {
        bench.first_byte("Or.sav") == Some(0x42)
    });
    let first = bench.stage.link().unwrap();
    assert_eq!(bench.post("shiny4-start", json!({}))["ok"], true);
    let four = bench.stage.links();
    assert_eq!(bench.post("shiny4-keep", json!({"i": -1}))["ok"], false);
    assert_eq!(bench.post("shiny4-keep", json!({"i": 9}))["ok"], false);
    let reply = bench.post("shiny4-keep", json!({"i": 2}));
    assert_eq!(reply["ok"], true, "{reply}");
    let status = bench.get("shiny4-status");
    assert_eq!(
        (&status["active"], &status["kept"]),
        (&json!(false), &json!(2))
    );
    let ended: Vec<bool> = four.iter().map(|link| link.is_stopped()).collect();
    assert_eq!(ended, [true, true, false, true]);
    assert!(first.is_stopped());
    assert!(!four[2].track().is_muted());
    assert_eq!(bench.stage.links().len(), 1);
    assert_eq!(
        bench.post("quick-state", json!({"action": "save"}))["ok"],
        true
    );
    bench.post("stop", json!({}));
    assert!(four[2].is_stopped());
    assert_eq!(bench.first_byte("Or.sav"), Some(0x42));
}

#[test]
fn a_refused_hunt_leaves_the_game_running() {
    let bench = Bench::ruled(Box::new(|_, loading| match loading.moment {
        gate::Moment::Hunt => Err("échange en cours".into()),
        _ => Ok(()),
    }));
    let rom = gold(&bench, "Or");
    bench.launch(&rom, false);
    let reply = bench.post("shiny4-start", json!({}));
    assert_eq!(reply["error"], "échange en cours");
    assert_eq!(bench.stage.links().len(), 1);
    assert!(!bench.stage.link().unwrap().is_stopped());
}

#[test]
fn a_trade_waiting_for_the_save_keeps_states_hunt_and_launch_safe() {
    let bench = Bench::with(|player| player);
    let rom = bench.cartridge("Un", &BUTTONS);
    let live = &bench.app.live;
    bench.launch(&rom, false);
    live.save_state(&bench.app).unwrap();
    let save = bench.file("Un.sav");
    until("sauvegarde écrite", || save.is_file());
    let journal = bench.folder.path().join("coop-trades");
    let journal = journal.join(format!("{}.json", "a".repeat(32)));
    fs::create_dir_all(journal.parent().unwrap()).unwrap();
    let record = |live: bool| {
        let save = py::real(&py::text(&save));
        let record = json!({
            "trade": "a".repeat(32), "session": "b".repeat(32), "peer": "C", "game": "GOLD",
            "generic": true, "live": live, "prepared": true, "revision": 1, "save": save,
        });
        fs::write(&journal, record.to_string()).unwrap();
    };
    record(true);
    let wait = "Un échange attend ta sauvegarde. Sauvegarde dans le jeu, puis réessaie.";
    assert_eq!(live.save_state(&bench.app).unwrap_err(), wait);
    assert_eq!(live.load_state(&bench.app).unwrap_err(), wait);
    let before = fs::read(&journal).unwrap();
    bench.post("stop", json!({}));
    let reply = bench.launch(&rom, true);
    assert_eq!(reply["error"], "coop_trade_pending");
    assert_eq!(bench.launch(&rom, false)["ok"], true);
    bench.post("stop", json!({}));
    record(false);
    let reply = bench.launch(&rom, false);
    assert_eq!(
        (&reply["ok"], &reply["error"]),
        (&json!(false), &json!("identity"))
    );
    record(true);
    assert_eq!(fs::read(&journal).unwrap(), before);
    fs::remove_file(&journal).unwrap();
    assert_eq!(bench.launch(&rom, true)["ok"], true);
}

const TAKE: [u8; 21] = [
    0x21, 0x8A, 0xA8, 0x11, 0x22, 0xDA, 0x01, 0x28, 0x01, 0x2A, 0x12, 0x13, 0x0B, 0x78, 0xB1, 0x20,
    0xF8, 0x3E, 0x07, 0xEA, 0x49,
];
const NEW_RUN: [u8; 10] = [0x3E, 0x18, 0xEA, 0x00, 0xDA, 0x3E, 0xFF, 0xEA, 0x23, 0xDA];
const STAY: [u8; 2] = [0x18, 0xFE];
const PARTY: usize = 0x288A;
const LEVEL: i64 = 42;

fn waiting_gold(bench: &Bench, name: &str, after_a: &[u8]) -> String {
    let mut program = vec![
        0x3E, 0x0A, 0xEA, 0x00, 0x00, 0x3E, 0x01, 0xEA, 0x00, 0x60, 0x3E, 0x01, 0xEA, 0x00, 0x40,
        0x3E, 0x10, 0xE0, 0x00, 0xF0, 0x00, 0xE6, 0x01, 0x20, 0xFA,
    ];
    program.extend(after_a);
    program.extend(STAY);
    let rom = bench.cartridge(name, &program);
    let mut raw = fs::read(&rom).unwrap();
    raw[0x104..0x108].copy_from_slice(&[0xCE, 0xED, 0x66, 0x66]);
    raw[0x134..0x13F].copy_from_slice(b"POKEMON_GLD");
    raw[0x149] = 0x03;
    let sum = raw[0x134..0x14D]
        .iter()
        .fold(0_u8, |sum, byte| sum.wrapping_sub(*byte).wrapping_sub(1));
    raw[0x14D] = sum;
    fs::write(&rom, raw).unwrap();
    rom
}

fn gold_save(team: u8) -> Vec<u8> {
    let mut raw = vec![0; 0x8000];
    raw[PARTY] = team;
    raw[PARTY + 1 + usize::from(team)] = 0xFF;
    for slot in 0..usize::from(team) {
        raw[PARTY + 1 + slot] = 152;
        let mon = PARTY + 8 + 48 * slot;
        raw[mon] = 152;
        raw[mon + 2] = 33;
        raw[mon + 21..mon + 23].copy_from_slice(&[0xAA, 0xAA]);
        raw[mon + 23] = 35;
        raw[mon + 31] = LEVEL as u8;
        raw[mon + 35] = 30;
        raw[mon + 37] = 60;
    }
    let sum = raw[0x2009..0x2D69]
        .iter()
        .fold(0_u16, |sum, byte| sum.wrapping_add((*byte).into()));
    raw[0x2D69..0x2D6B].copy_from_slice(&sum.to_le_bytes());
    raw
}

fn take() -> Vec<u8> {
    [&TAKE[..], &[0xDA]].concat()
}

fn live_team(bench: &Bench) -> usize {
    let output = bench.app.live.output();
    let output = output.map(|raw| serde_json::from_slice::<Value>(&raw).unwrap());
    output.map_or(0, |data| data["playerMons"].as_array().unwrap().len())
}

fn press_a(bench: &Bench) {
    bench.stage.controls.set_keymap(Keymap::default());
    bench.stage.controls.key(A_KEY, true);
}

#[test]
fn a_known_game_is_shown_at_once_with_the_team_of_its_save() {
    let bench = Bench::new();
    let rom = waiting_gold(&bench, "Or", &take());
    let save = gold_save(1);
    fs::write(bench.file("Or.sav"), &save).unwrap();
    assert_eq!(bench.launch(&rom, false)["ok"], true);
    let found = json!({"detected": true, "game": "GOLD"});
    assert_eq!(bench.get("detect-status"), found);
    let first = bench.page();
    assert_eq!(first["game"], "GOLD");
    assert_eq!(
        (&first["mons"], &first["battleType"]),
        (&json!([]), &json!(null))
    );
    let mon = &first["playerMons"][0];
    assert_eq!(
        (&mon["id"], &mon["hpCur"], &mon["hpMax"], &mon["shiny"]),
        (&json!(152), &json!(30), &json!(60), &json!(true))
    );
    until("l'aperçu reste vivant", || {
        bench.page()["tick"] != first["tick"]
    });
    assert_eq!((bench.team(), live_team(&bench)), (vec![LEVEL], 0));
    assert_eq!(bench.post("redetect", json!({}))["ok"], true);
    assert_eq!(bench.team(), [LEVEL]);
    assert!(bench.app.live.sight().is_none());
    assert_eq!(fs::read(bench.file("Or.sav")).unwrap(), save);
    press_a(&bench);
    until("vraie équipe", || bench.team() == [7]);
    let real = bench.page();
    assert!(real["tick"].as_i64() > Some(0));
    for key in ["game", "romFiche", "gameRatio"] {
        assert_eq!(first[key], real[key], "{key}");
    }
    bench.post("redetect", json!({}));
    assert_ne!(bench.team(), [LEVEL]);
    let other = bench.cartridge("Un", &ONCE);
    bench.launch(&other, false);
    assert_eq!(bench.team(), [0_i64; 0]);
    assert_eq!(bench.get("detect-status")["detected"], false);
    bench.post("stop", json!({}));
    assert_eq!(bench.get("detect-status")["detected"], false);
}

#[test]
fn a_new_run_forgets_the_team_of_the_old_save() {
    let bench = Bench::new();
    let rom = waiting_gold(&bench, "Or", &NEW_RUN);
    fs::write(bench.file("Or.sav"), gold_save(2)).unwrap();
    bench.launch(&rom, false);
    std::thread::sleep(Duration::from_secs(4));
    assert_eq!(bench.team(), [LEVEL; 2]);
    press_a(&bench);
    let asked = Instant::now();
    until("aperçu retiré", || bench.team().is_empty());
    assert!(asked.elapsed() > Duration::from_secs(2), "trop tôt");
    std::thread::sleep(Duration::from_millis(500));
    assert!(bench.team().is_empty());
    assert_eq!(bench.get("detect-status")["detected"], true);
}

#[test]
fn a_save_without_a_sound_team_gives_no_preview() {
    let bench = Bench::new();
    let rom = waiting_gold(&bench, "Or", &take());
    let mut wrong = gold_save(1);
    wrong[PARTY + 20] ^= 1;
    let cut = gold_save(1)[..0x7000].to_vec();
    for save in [
        None,
        Some(vec![]),
        Some(wrong),
        Some(cut),
        Some(gold_save(0)),
    ] {
        let path = bench.file("Or.sav");
        let _ = fs::remove_file(&path);
        if let Some(save) = save {
            fs::write(&path, save).unwrap();
        }
        let launched = bench.launch(&rom, false)["ok"].clone();
        assert_eq!(bench.get("detect-status")["detected"], launched);
        assert!(bench.team().is_empty());
        bench.post("stop", json!({}));
    }
}

#[test]
fn a_quick_state_waits_for_the_real_team() {
    let bench = Bench::new();
    let rom = waiting_gold(&bench, "Or", &take());
    fs::write(bench.file("Or.sav"), gold_save(1)).unwrap();
    bench.launch(&rom, false);
    let live = &bench.app.live;
    live.save_state(&bench.app).unwrap();
    assert_eq!(bench.team(), [LEVEL]);
    live.load_state(&bench.app).unwrap();
    assert!(bench.team().is_empty());
    bench.post("stop", json!({}));
    assert_eq!(bench.launch(&rom, true)["ok"], true);
    assert!(bench.team().is_empty());
    assert_eq!(bench.get("detect-status")["detected"], true);
    bench.post("stop", json!({}));
    bench.launch(&rom, false);
    assert_eq!(bench.team(), [LEVEL]);
    assert_eq!(bench.post("shiny4-start", json!({}))["ok"], true);
    assert!(bench.team().is_empty());
}

#[test]
#[ignore = "requires PKLAB_PC_SHINY, a folder of games with their saves, and PKLAB_PC_GAMES"]
fn randomized_and_shiny_games_open_their_pc() {
    let source = PathBuf::from(std::env::var_os("PKLAB_PC_SHINY").unwrap());
    let kept = std::env::var_os("PKLAB_PC_KEEP").map(PathBuf::from);
    let options = include_str!("../../pklab-live/src/pc_options.json");
    let mut options: Value = serde_json::from_str(options).unwrap();
    options["seed"] = json!(2027);
    for word in std::env::var("PKLAB_PC_GAMES").unwrap().split_whitespace() {
        let (name, tools) = word.split_once(':').unwrap();
        let (stem, kind) = name.split_once('.').unwrap();
        let bench = Bench::new();
        let mut rom = bench.file(name);
        linked(&source.join(name), &rom);
        if kind != "3ds" {
            let save = source.join(name).with_extension("sav");
            fs::copy(save, rom.with_extension("sav")).unwrap();
        }
        for (i, tool) in tools.chars().enumerate() {
            *bench.fake.0.picked.lock().unwrap() = Some(py::text(&rom));
            let (pick, list, make) = match tool {
                's' => ("shiny-pick", "shiny-roms", "shiny-make"),
                _ => ("rando-pick", "rando-roms", "randomize"),
            };
            let picked = bench.post(pick, json!({}));
            assert_eq!(picked["ok"], true, "{word} {picked}");
            let listed = bench.get(list)["roms"].clone();
            let file = rom.file_name().unwrap().to_str().unwrap();
            let mut paths = listed.as_array().unwrap().iter();
            let path =
                paths.find_map(|rom| rom["path"].as_str().filter(|path| path.ends_with(file)));
            let made = bench.post(
                make,
                json!({
                    "path": path, "value": "100", "options": options,
                    "name": format!("{stem}-{i}"), "copySave": true,
                }),
            );
            assert_eq!(made["ok"], true, "{word} {made}");
            rom = PathBuf::from(made["out"].as_str().unwrap());
        }
        if let Some(kept) = &kept {
            let copy = kept.join(format!("{stem}-{tools}.{kind}"));
            linked(&rom, &copy);
            for side in [".exefsdir", ".romfsdir"] {
                let beside = |path: &Path| PathBuf::from(format!("{}{side}", path.display()));
                linked(&beside(&rom), &beside(&copy));
            }
        }
        let engine = match kind {
            "nds" => "melonds",
            "3ds" => "azahar",
            _ => "mgba",
        };
        if kind == "3ds" {
            let (from, gen) = match stem {
                "X" | "Y" => ("Y", 6),
                "RO" | "AS" => ("RO", 6),
                "S" | "M" => ("S", 7),
                _ => ("US", 7),
            };
            let saves = source.parent().unwrap().join("saves");
            let raw = fs::read(saves.join(format!("{from}.main"))).unwrap();
            let save = states::battery(&bench.app, engine, &py::text(&rom)).unwrap();
            fs::create_dir_all(save.parent().unwrap()).unwrap();
            fs::write(&save, with_two_left(&raw, gen)).unwrap();
            let note = save.parent().unwrap().with_extension("metadata");
            fs::copy(saves.join(format!("{from}.format")), note).unwrap();
        }
        let begun = bench.post("launch", json!({"engine": engine, "rom": py::text(&rom)}));
        assert_eq!(begun["ok"], true, "{word} {begun}");
        bench.post("fast-forward", json!({"speed": "max"}));
        let link = bench.stage.link().unwrap();
        let game = RealDs {
            bench: &bench,
            link,
            name: stem,
        };
        game.wait(1000);
        if kind != "nds" {
            game.press(key::START, 600);
        }
        let ready = (0..40).any(|i| {
            game.press(if i < 9 { key::A } else { key::B }, 200);
            std::thread::sleep(Duration::from_millis(1100));
            game.shown() == Some(true)
        });
        assert!(ready, "{word} : bouton {:?}", game.shown());
        let team = bench.team();
        game.open();
        assert_eq!(game.shown(), Some(false), "{word}");
        if let Some(kept) = &kept {
            game.photo(kept, &format!("{tools}_pc"));
        }
        game.leave();
        assert_eq!(bench.team(), team, "{word}");
        println!("{word} PC ouvert et refermé, équipe {team:?}");
        bench.post("stop", json!({}));
    }
}

#[test]
fn the_names_of_a_4g_game_are_found_without_any_download() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR"));
    let source = source.ancestors().nth(3).unwrap();
    for name in ["dp", "pt", "ss"] {
        let source = source.join(format!("_3dstest/exe2m/ds_walk/{name}.nds"));
        if !source.is_file() {
            continue;
        }
        let bench = Bench::new();
        let rom = bench.file(&format!("{name}.nds"));
        fs::copy(source, &rom).unwrap();
        let options = json!({"seed": 7, "shuffleTrainerNames": true, "shuffleClassNames": true});
        *bench.fake.0.picked.lock().unwrap() = Some(py::text(&rom));
        assert_eq!(bench.post("rando-pick", json!({}))["ok"], true, "{name}");
        let path = bench.get("rando-roms")["roms"][0]["path"].clone();
        let made = bench.post("randomize", json!({"path": path, "options": options}));
        assert_eq!(made["ok"], true, "{made}");
        let told = made["changes"].to_string();
        for names in ["noms des dresseurs (", "noms des classes ("] {
            assert!(told.contains(names), "{name} : {told}");
        }
        assert!(!bench.folder.path().join("map_cache").exists(), "{name}");
    }
}
