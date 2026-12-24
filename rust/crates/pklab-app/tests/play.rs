use pklab_app::desktop::{Ask, Desktop};
use pklab_app::http::{Call, Method};
use pklab_app::paths::Paths;
use pklab_app::play::Player;
use pklab_app::stage::Stage;
use pklab_app::{py, routes, App};
use pklab_play::Keymap;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tempfile::TempDir;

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
}

#[derive(Clone, Default)]
struct Fake(Arc<Seen>);

impl Desktop for Fake {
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
        self.0.warned.lock().unwrap().push(text.into());
    }

    fn choose(&self, _text: &str) -> Option<bool> {
        *self.0.choice.lock().unwrap()
    }

    fn emulators_running(&self) -> bool {
        false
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
        let folder = tempfile::tempdir().unwrap();
        let resources = Path::new(env!("CARGO_MANIFEST_DIR"));
        let resources = resources
            .ancestors()
            .skip(1)
            .find(|path| path.join("pklab.html").is_file())
            .unwrap();
        let paths = Paths::new(folder.path(), resources, 9, true).unwrap();
        let (fake, stage) = (Fake::default(), Arc::new(Stage::default()));
        let player = Player::new(Arc::clone(&stage), true);
        let app = App::new(paths, Box::new(player), Box::new(fake.clone()));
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
