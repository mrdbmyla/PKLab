use pklab_app::desktop::{Ask, Desktop};
use pklab_app::http::{Call, Method, Reply};
use pklab_app::live::{Live, Playing};
use pklab_app::paths::Paths;
use pklab_app::{py, routes, server, App};
use pklab_net::client::{SocialClient, Transport};
use pklab_save::melonds_states;
use pklab_save::repair::sha256;
use serde_json::{json, Value};
use std::collections::{BTreeMap, VecDeque};
use std::fs;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};
use tempfile::TempDir;

const ROM_MISMATCH: &str =
    "La sauvegarde ne correspond pas au jeu de la ROM associée : rien n'est modifié.";

#[derive(Default)]
struct Shared {
    picked: Mutex<Option<String>>,
    asked: Mutex<Vec<Ask>>,
    running: Mutex<VecDeque<bool>>,
    looked: Mutex<usize>,
    playing: Mutex<Option<Playing>>,
    posts: Posts,
}

#[derive(Clone, Default)]
struct Fake(Arc<Shared>);

impl Desktop for Fake {
    fn has_window(&self) -> bool {
        true
    }

    fn open_file(&self, ask: Ask) -> Option<String> {
        self.0.asked.lock().unwrap().push(ask);
        self.0.picked.lock().unwrap().clone()
    }

    fn save_file(&self, _ask: Ask) -> Option<String> {
        None
    }

    fn notify(&self, _title: &str, _body: &str) -> bool {
        false
    }

    fn emulators_running(&self) -> bool {
        *self.0.looked.lock().unwrap() += 1;
        let mut answers = self.0.running.lock().unwrap();
        let next = answers.front().copied().unwrap_or(false);
        if answers.len() > 1 {
            answers.pop_front();
        }
        next
    }
}

impl Live for Fake {
    fn playing(&self) -> Option<Playing> {
        self.0.playing.lock().unwrap().clone()
    }
}

type Posts = Arc<Mutex<Vec<Value>>>;

struct Relay {
    posts: Posts,
    answer: Value,
}

impl Transport for Relay {
    fn post(&self, _relay: &str, _token: &str, body: &str) -> std::io::Result<Vec<u8>> {
        let body = serde_json::from_str(body).unwrap();
        self.posts.lock().unwrap().push(body);
        Ok(self.answer.to_string().into_bytes())
    }
}

struct Bench {
    folder: TempDir,
    fake: Fake,
    app: Arc<App>,
    save: String,
}

fn fixture(name: &str) -> Vec<u8> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data")
        .join(name);
    let raw = fs::read(path).unwrap();
    if !name.ends_with(".gz") {
        return raw;
    }
    let mut out = Vec::new();
    flate2::read::GzDecoder::new(raw.as_slice())
        .read_to_end(&mut out)
        .unwrap();
    out
}

fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .skip(1)
        .find(|path| path.join("pklab.html").is_file())
        .unwrap()
        .to_path_buf()
}

impl Bench {
    fn on_port(port: u16, name: &str, raw: &[u8]) -> Self {
        let folder = tempfile::tempdir().unwrap();
        let paths = Paths::new(folder.path(), &repository(), port, true).unwrap();
        let fake = Fake::default();
        let relay = Relay {
            posts: Arc::clone(&fake.0.posts),
            answer: json!({
                "ok": true, "me": "moi", "avatarChoices": [25],
                "friends": [{"id": "a", "nickname": "Ami", "state": "friend",
                             "team": [{"id": 6, "level": 40}]}],
                "messages": [{"shiny": {"id": 9999}}, {"body": "salut"}],
            }),
        };
        let profile = folder.path().join("profil.json");
        let social = SocialClient::with(&paths.res, profile, Box::new(relay));
        let (live, desktop) = (Box::new(fake.clone()), Box::new(fake.clone()));
        let app = App::new(paths, live, desktop, social);
        let save = folder.path().join("roms").join(name);
        fs::write(&save, raw).unwrap();
        let bench = Self {
            folder,
            fake,
            app: Arc::new(app),
            save: py::text(&save),
        };
        *bench.fake.0.picked.lock().unwrap() = Some(bench.save.clone());
        assert_eq!(bench.post("save-pick", json!({}))["path"], bench.save);
        bench
    }

    fn new(name: &str, raw: &[u8]) -> Self {
        Self::on_port(9, name, raw)
    }

    fn call(&self, method: Method, path: &str, body: &[u8]) -> Reply {
        let mut call = Call::new(method, path);
        call.kind = Some("application/json".into());
        call.length = Some(body.len().to_string());
        call.body = body.to_vec();
        routes::answer(&self.app, &call)
    }

    fn post(&self, route: &str, body: Value) -> Value {
        let reply = self.call(
            Method::Post,
            &format!("/api/{route}"),
            body.to_string().as_bytes(),
        );
        assert_eq!(reply.status, 200, "{route}");
        serde_json::from_slice(&reply.body).unwrap()
    }

    fn get(&self, route: &str) -> Value {
        let reply = self.call(Method::Get, &format!("/api/{route}"), b"");
        assert_eq!(reply.status, 200, "{route}");
        serde_json::from_slice(&reply.body).unwrap()
    }

    fn register(&self) {
        let profile = json!({"relay": "http://127.0.0.1:9", "nickname": "Moi", "token": "a".repeat(43),
                             "share": false, "registered": true});
        fs::write(self.folder.path().join("profil.json"), profile.to_string()).unwrap();
    }

    fn posts(&self) -> Vec<Value> {
        self.fake.0.posts.lock().unwrap().clone()
    }

    fn roms(&self) -> PathBuf {
        self.folder.path().join("roms")
    }

    fn snapshot(&self) -> BTreeMap<String, Vec<u8>> {
        let rows = fs::read_dir(self.roms()).unwrap().map(|entry| {
            let entry = entry.unwrap();
            let name = entry.file_name().to_string_lossy().into_owned();
            (name, fs::read(entry.path()).unwrap())
        });
        rows.collect()
    }

    fn names(&self) -> Vec<String> {
        self.snapshot().into_keys().collect()
    }

    fn edited(&self) -> bool {
        self.folder.path().join("save-editor-edits.json").exists()
    }

    fn with(&self, extra: Value) -> Value {
        let mut body = json!({"path": self.save});
        for (key, value) in extra.as_object().unwrap() {
            body[key] = value.clone();
        }
        body
    }

    fn play(&self) {
        *self.fake.0.playing.lock().unwrap() = Some(Playing {
            engine: "melonds".into(),
            rom: self.save.replace(".sav", ".nds"),
        });
    }

    fn emulator(&self, answers: &[bool]) {
        *self.fake.0.running.lock().unwrap() = answers.iter().copied().collect();
    }
}

fn damaged() -> Bench {
    Bench::new("Noire.sav", &fixture("abime.sav.gz"))
}

fn text(value: &Value) -> &str {
    value.as_str().unwrap_or_default()
}

#[test]
fn diagnose_flags_missing_rom_and_returns_sha() {
    let bench = damaged();
    let reply = bench.post("save-diagnose", bench.with(json!({})));
    assert_eq!(reply["ok"], true);
    assert_eq!(reply["sha256"], reply["report"]["sha256"]);
    let rows = reply["report"]["structure"].as_array().unwrap();
    assert!(rows.iter().any(|row| row["id"] == "rom"));
    let other = json!({"path": format!("{}x", bench.save)});
    assert_eq!(bench.post("save-diagnose", other)["ok"], false);
}

fn repair_body(bench: &Bench) -> Value {
    let sha = bench.post("save-diagnose", bench.with(json!({})))["sha256"].clone();
    bench.with(json!({"sha256": sha, "fixes": ["g5_restore_4"]}))
}

#[test]
fn repair_goes_through_running_game_guard() {
    let bench = damaged();
    let before = bench.snapshot();
    let body = repair_body(&bench);
    bench.play();
    let reply = bench.post("save-repair", body);
    assert_eq!(reply["ok"], false);
    assert_eq!(
        reply["error"],
        "Quitte la partie avant de modifier cette sauvegarde."
    );
    assert_eq!(bench.snapshot(), before);
}

#[test]
fn repair_writes_backup_and_records_edit() {
    let bench = damaged();
    let reply = bench.post("save-repair", repair_body(&bench));
    assert_eq!(reply["ok"], true, "{reply}");
    assert_eq!(reply["changed"], true);
    assert!(bench.roms().join(text(&reply["backup"])).is_file());
    assert_eq!(reply["report"]["state"], "ok");
    let edits = fs::read(bench.folder.path().join("save-editor-edits.json")).unwrap();
    let edits: Value = serde_json::from_slice(&edits).unwrap();
    assert_eq!(edits.as_object().unwrap().len(), 1);
}

#[test]
fn any_running_emulator_refuses_repair() {
    let bench = damaged();
    let before = bench.snapshot();
    let body = repair_body(&bench);
    bench.emulator(&[true]);
    let reply = bench.post("save-repair", body);
    assert_eq!(reply["ok"], false);
    assert!(text(&reply["error"]).contains("Quitte"));
    assert_eq!(bench.snapshot(), before);
    assert_eq!(bench.names(), ["Noire.sav"]);
}

#[test]
fn normal_editing_does_not_look_for_other_emulators() {
    let bench = Bench::new("Noire.sav", &fixture("recent.sav.gz"));
    bench.emulator(&[true]);
    assert_eq!(bench.post("save-load", bench.with(json!({})))["ok"], true);
    let reply = bench.post("save-write", bench.with(json!({"money": 5})));
    assert_eq!(reply["ok"], true, "{reply}");
    assert_eq!(*bench.fake.0.looked.lock().unwrap(), 0);
    assert!(bench.edited());
}

#[test]
fn places_outside_the_save_are_refused() {
    let bench = Bench::new("Noire.sav", &fixture("recent.sav.gz"));
    let loaded = bench.post("save-load", bench.with(json!({})));
    assert_eq!(loaded["ok"], true, "{loaded}");
    let exported = bench.roms().join("un.pk5");
    fs::write(&exported, [0; 136]).unwrap();
    let before = bench.snapshot();
    for place in [
        json!(["box", 99, 0]),
        json!(["box", 24, 0]),
        json!(["box", 0, 30]),
        json!(["party", 6]),
    ] {
        let edit = json!({"where": place, "changes": {"friendship": 10}});
        let evolution = json!({"where": place, "tradeEvolution": [64, 65]});
        for (route, body) in [
            ("save-write", json!({"edits": [edit]})),
            ("save-write", json!({"edits": [evolution]})),
            (
                "save-import-mon",
                json!({"where": place, "file": py::text(&exported)}),
            ),
            ("save-create-mon", json!({"where": place, "species": 1})),
            ("save-remove-mon", json!({"where": place})),
            ("save-export-mon", json!({"where": place})),
        ] {
            let reply = bench.post(route, bench.with(body));
            assert_eq!(reply["ok"], false, "{route} {place}");
            assert_eq!(
                reply["error"], "Emplacement du Pokémon invalide",
                "{route} {place}"
            );
        }
    }
    assert_eq!(bench.snapshot(), before);
    assert!(!bench.edited());
}

#[test]
fn a_broken_patched_state_is_recovered_before_resuming() {
    let bench = Bench::new("Noire.sav", &fixture("recent.sav.gz"));
    let rom = bench.roms().join("Noire.nds");
    let mut raw = b"POKEMON B".to_vec();
    raw.resize(0x4000, 0);
    fs::write(&rom, raw).unwrap();
    let state = melonds_states::slot(bench.folder.path(), &rom, true)
        .unwrap()
        .unwrap();
    fs::create_dir_all(state.parent().unwrap()).unwrap();
    let good = [b"MELN".as_slice(), &[7; 60]].concat();
    let kept = PathBuf::from(format!("{}.avant_jit", py::text(&state)));
    let later = SystemTime::now() + Duration::from_secs(5);
    let write = |path: &Path, data: &[u8], time: SystemTime| {
        fs::write(path, data).unwrap();
        let file = fs::OpenOptions::new().write(true).open(path).unwrap();
        file.set_modified(time).unwrap();
    };
    write(&state, &good, later);
    melonds_states::seal(&state).unwrap();
    let query = format!(
        "state1?engine=melonds&rom={}",
        percent_encoding::utf8_percent_encode(&py::text(&rom), percent_encoding::NON_ALPHANUMERIC)
    );
    assert_eq!(bench.get(&query)["exists"], false);
    let later = later + Duration::from_secs(5);
    let broken = [b"MELN".as_slice(), &[9; 60]].concat();
    write(&state, &broken, later);
    assert_eq!(bench.get(&query)["exists"], false);
    write(&kept, &good, later - Duration::from_secs(60));
    assert_eq!(bench.get(&query)["exists"], false);
    assert_eq!(fs::read(&state).unwrap(), broken);
    write(&kept, &good, later);
    assert_eq!(bench.get(&query)["exists"], false);
    assert_eq!(fs::read(&state).unwrap(), good);
    write(&state, b"PKLABNDS et la suite", later);
    assert_eq!(bench.get(&query)["exists"], true);
}

#[test]
fn gba_rom_title_reaches_the_save_list() {
    let bench = Bench::new("Emeraude.sav", &[0; 16]);
    let mut rom = vec![0; 0xA0];
    rom.extend(b"POKEMON EMER");
    rom.extend([0; 0x60]);
    fs::write(bench.roms().join("Emeraude.gba"), rom).unwrap();
    let saves = bench.get("saves");
    assert_eq!(saves["saves"][0]["game"], "EMERALD");
}

#[test]
fn save_load_reports_read_only() {
    for (title, expected) in [
        ("POKEMON B", json!(ROM_MISMATCH)),
        ("POKEMON W2", Value::Null),
    ] {
        let bench = Bench::new("Noire.sav", &fixture("blanche2.sav.gz"));
        let mut rom = title.as_bytes().to_vec();
        rom.resize(0x4000, 0);
        fs::write(bench.roms().join("Noire.nds"), rom).unwrap();
        let reply = bench.post("save-load", bench.with(json!({})));
        assert_eq!(reply["ok"], true, "{reply}");
        assert_eq!(reply["readOnly"], expected, "{title}");
    }
}

#[test]
fn invalid_repair_request_is_refused() {
    let bench = damaged();
    for body in [
        json!({"sha256": "x", "fixes": "g5_restore_4"}),
        json!({"sha256": null, "fixes": []}),
        json!({"sha256": "x", "fixes": [1]}),
    ] {
        assert_eq!(bench.post("save-repair", bench.with(body))["ok"], false);
    }
}

fn copied() -> (Bench, Value) {
    let (now, old) = (fixture("recent.sav.gz"), fixture("ancien.sav.gz"));
    let bench = Bench::new("Noire.sav", &now);
    fs::write(bench.roms().join("Noire.sav.bak"), &old).unwrap();
    let body = json!({
        "name": "Noire.sav.bak", "sha256": sha256(&now), "copySha256": sha256(&old),
    });
    let body = bench.with(body);
    (bench, body)
}

#[test]
fn copies_are_listed_and_restored() {
    let (bench, body) = copied();
    let reply = bench.post("save-copies", bench.with(json!({})));
    assert_eq!(reply["ok"], true, "{reply}");
    assert_eq!(reply["copies"].as_array().unwrap().len(), 1);
    assert_eq!(reply["copies"][0]["name"], "Noire.sav.bak");
    let folder = bench.folder.path().file_name().unwrap().to_string_lossy();
    assert!(!reply["copies"].to_string().contains(folder.as_ref()));
    let reply = bench.post("save-copy-restore", body);
    assert_eq!(reply["ok"], true, "{reply}");
    let kept = fs::read(bench.roms().join(text(&reply["backup"]))).unwrap();
    assert_eq!(kept, fixture("recent.sav.gz"));
    assert_eq!(fs::read(&bench.save).unwrap(), fixture("ancien.sav.gz"));
    assert!(bench.edited());
}

#[test]
fn copies_refusals_write_nothing() {
    let (bench, body) = copied();
    let before = bench.snapshot();
    bench.play();
    let reply = bench.post("save-copy-restore", body.clone());
    assert!(text(&reply["error"]).contains("Quitte"), "{reply}");
    *bench.fake.0.playing.lock().unwrap() = None;
    bench.emulator(&[true]);
    let reply = bench.post("save-copy-restore", body.clone());
    assert!(text(&reply["error"]).contains("Quitte"), "{reply}");
    bench.emulator(&[false]);
    for (key, value) in [
        ("path", json!(format!("{}x", bench.save))),
        ("path", json!(3)),
        ("name", Value::Null),
        ("name", json!(["a"])),
        ("sha256", json!(1)),
        ("copySha256", Value::Null),
    ] {
        let mut bad = body.clone();
        bad[key] = value;
        let reply = bench.post("save-copy-restore", bad);
        assert_eq!(reply["ok"], false, "{key}");
    }
    for bad in [
        json!({}),
        json!({"path": 3}),
        json!({"path": format!("{}x", bench.save)}),
    ] {
        assert_eq!(bench.post("save-copies", bad)["ok"], false);
    }
    assert_eq!(bench.snapshot(), before);
}

#[test]
fn emulator_is_checked_again_before_writing() {
    let (bench, body) = copied();
    bench.emulator(&[false, true]);
    assert_eq!(bench.post("save-copy-restore", body)["ok"], false);
    assert_eq!(fs::read(&bench.save).unwrap(), fixture("recent.sav.gz"));
}

fn container() -> (Bench, Vec<u8>) {
    let mut raw = fixture("noire.sav.gz");
    raw.extend(fixture("desmume.bin"));
    (Bench::new("Noire.dsv", &raw), raw)
}

#[test]
fn check_then_convert_adds_the_copy_to_the_list() {
    let (bench, raw) = container();
    let reply = bench.post("save-size", bench.with(json!({})));
    assert_eq!(reply["ok"], true, "{reply}");
    let asked = bench.with(json!({"sha256": reply["sha256"]}));
    let reply = bench.post("save-convert", asked);
    assert_eq!(reply["ok"], true, "{reply}");
    let saves = bench.get("saves");
    let mut listed = saves["saves"].as_array().unwrap().iter();
    assert!(listed.any(|row| row["path"] == reply["path"]));
    let path = PathBuf::from(text(&reply["path"]));
    assert_eq!(
        reply["name"],
        py::text(Path::new(path.file_name().unwrap()))
    );
    assert_eq!(reply["folder"], py::folder(&bench.save));
    assert!(!bench.edited());
    assert_eq!(fs::read(path).unwrap(), fixture("noire.sav.gz"));
    assert_eq!(fs::read(&bench.save).unwrap(), raw);
}

#[test]
fn convert_refuses_bad_requests() {
    let (bench, raw) = container();
    for body in [
        json!({}),
        json!({"path": 3}),
        json!({"path": format!("{}x", bench.save)}),
    ] {
        assert_eq!(bench.post("save-size", body.clone())["ok"], false);
        let mut body = body;
        body["sha256"] = sha256(&raw).into();
        assert_eq!(bench.post("save-convert", body)["ok"], false);
    }
    for bad in [Value::Null, json!(3), json!("0".repeat(64))] {
        let body = bench.with(json!({"sha256": bad}));
        assert_eq!(bench.post("save-convert", body)["ok"], false);
    }
    assert_eq!(bench.get("saves")["saves"].as_array().unwrap().len(), 1);
    assert_eq!(bench.names(), ["Noire.dsv"]);
}

#[test]
fn every_save_kind_is_offered() {
    let bench = damaged();
    let asked = bench.fake.0.asked.lock().unwrap();
    assert_eq!(asked[0].kinds[0].1, ["*"]);
    assert_eq!(
        asked[0].kinds[1].1,
        ["sav", "dsv", "duc", "srm", "sps", "gsv"]
    );
}

#[test]
fn an_exported_3ds_save_opens_and_keeps_its_money() {
    for (size, gen) in [(0x65600, 6), (0x76000, 6)] {
        let mut raw = vec![0; size];
        raw[size - 0x1F0..size - 0x1EC].copy_from_slice(b"FEEB");
        let bench = Bench::new("main", &raw);
        let listed = bench.get("saves")["saves"][0].clone();
        assert_eq!(listed["name"], "roms/main");
        assert_eq!(bench.post("save-load", bench.with(json!({})))["gen"], gen);
        let reply = bench.post("save-write", bench.with(json!({"money": 4321})));
        assert_eq!(reply["ok"], true, "{reply}");
        let loaded = bench.post("save-load", bench.with(json!({})));
        assert_eq!(loaded["trainer"]["money"], 4321);
        assert_eq!(bench.snapshot()["main.bak"], raw);
        assert_eq!(bench.snapshot()["main"].len(), size);
    }
}

#[test]
fn choosing_a_3ds_rom_opens_its_save() {
    let mut raw = vec![0; 0x65600];
    raw[0x65600 - 0x1F0..0x65600 - 0x1EC].copy_from_slice(b"FEEB");
    let mut rom = vec![0; 0x4200];
    rom[0x100..0x104].copy_from_slice(b"NCSD");
    rom[0x108..0x110].copy_from_slice(&0x0004_0000_0005_5D00_u64.to_le_bytes());
    let bench = Bench::new("autre.sav", &[0; 16]);
    let path = bench.roms().join("Pokemon X.3ds");
    fs::write(&path, rom).unwrap();
    *bench.fake.0.picked.lock().unwrap() = Some(py::text(&path));
    let reply = bench.post("save-pick", json!({}));
    assert_eq!(
        (&reply["ok"], text(&reply["error"]).is_empty()),
        (&json!(false), false)
    );
    let mut save = bench.app.paths.azahar();
    save.push("user/sdmc/Nintendo 3DS");
    save.push(format!(
        "{0}/{0}/title/00040000/00055d00/data/00000001",
        "0".repeat(32)
    ));
    fs::create_dir_all(&save).unwrap();
    fs::write(save.join("main"), &raw).unwrap();
    let reply = bench.post("save-pick", json!({}));
    assert_eq!(reply["ok"], true, "{reply}");
    let loaded = bench.post("save-load", json!({"path": reply["path"]}));
    assert_eq!(
        (&loaded["ok"], &loaded["gen"]),
        (&json!(true), &json!(6)),
        "{loaded}"
    );
}

#[test]
fn crash_consent_and_routes() {
    let bench = damaged();
    bench.register();
    let state = |ok: bool, enabled: bool| json!({"ok": ok, "enabled": enabled});
    let pause = || std::thread::sleep(Duration::from_millis(300));
    let good = json!({"kind": "js", "message": "broken", "stack": "frames"});
    assert_eq!(bench.get("crash-setting"), state(true, false));
    bench.post("crash", good.clone());
    pause();
    assert!(bench.posts().is_empty());
    for bad in [json!("false"), json!(1), Value::Null] {
        let reply = bench.post("crash-setting", json!({"enabled": bad}));
        assert_eq!(reply, state(false, false));
    }
    bench.post("crash-setting", json!({"enabled": true}));
    assert_eq!(bench.get("crash-setting"), state(true, true));
    let fake = br#"{"kind": "python", "message": "fake", "stack": ""}"#;
    assert_eq!(bench.call(Method::Post, "/api/crash", fake).status, 400);
    assert!(bench.posts().is_empty());
    bench.post("crash", good.clone());
    let end = std::time::Instant::now() + Duration::from_secs(5);
    while bench.posts().is_empty() && std::time::Instant::now() < end {
        std::thread::sleep(Duration::from_millis(5));
    }
    let sent = bench.posts();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["action"], "crash_report");
    assert_eq!(
        (&sent[0]["kind"], &sent[0]["message"], &sent[0]["stack"]),
        (&json!("js"), &json!("broken"), &json!("frames"))
    );
    let path = bench.folder.path().join("crash-setting.json");
    let again = || {
        let client = Arc::clone(&bench.app.social);
        pklab_net::crash::Reporter::new(bench.folder.path(), client, String::new).enabled()
    };
    assert!(again());
    bench.post("crash-setting", json!({"enabled": false}));
    bench.post("crash", good);
    pause();
    assert_eq!(bench.posts().len(), 1);
    assert!(!again());
    fs::write(&path, br#"{"enabled": "true"}"#).unwrap();
    assert!(!again());
}

#[test]
fn friends_are_answered_by_the_relay_with_names() {
    let bench = damaged();
    let ready = bench.post("social", json!({"action": "sync"}));
    assert_eq!(ready, json!({"ok": true, "ready": false}));
    assert!(bench.posts().is_empty());
    bench.register();
    let state = bench.post("social", json!({"action": "sync"}));
    assert_eq!(
        (&state["ok"], &state["ready"]),
        (&json!(true), &json!(true))
    );
    assert_eq!(state["nickname"], "Moi");
    let names = json!({"6": "Dracaufeu", "25": "Pikachu", "9999": "#9999"});
    assert_eq!(state["names"], names);
    let refused = bench.post("social", json!({"action": "nothing"}));
    assert_eq!(refused, json!({"ok": false, "error": "invalid"}));
    let sent = bench.posts();
    assert_eq!(sent.len(), 1);
    assert_eq!(
        (&sent[0]["action"], &sent[0]["team"]),
        (&json!("sync"), &Value::Null)
    );
}

#[test]
fn every_nature_is_translated_inside_a_report_line() {
    let bench = damaged();
    let data = repository().join("data");
    for lang in ["en", "es"] {
        let raw = fs::read_to_string(data.join(format!("i18n_{lang}.js"))).unwrap();
        let (start, end) = (raw.find('{').unwrap(), raw.rfind('}').unwrap());
        let exact: Value = serde_json::from_str(&raw[start..=end]).unwrap();
        bench.app.speech.set(lang);
        for name in natures() {
            let translated = text(&exact["exact"][name]);
            assert!(!translated.is_empty(), "{name}");
            assert_eq!(
                bench.app.say(&format!("(IV 16, {name}, #1)")),
                format!("(IV 16, {translated}, #1)")
            );
        }
    }
}

fn natures() -> [&'static str; 25] {
    [
        "Hardi", "Solo", "Brave", "Rigide", "Mauvais", "Assuré", "Docile", "Relax", "Malin",
        "Lâche", "Timide", "Pressé", "Sérieux", "Jovial", "Naïf", "Modeste", "Doux", "Discret",
        "Pudique", "Foufou", "Calme", "Gentil", "Malpoli", "Prudent", "Bizarre",
    ]
}

fn send(port: u16, request: &[u8]) -> String {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream.write_all(request).unwrap();
    let mut out = Vec::new();
    let _ = stream.read_to_end(&mut out);
    String::from_utf8_lossy(&out).into_owned()
}

fn served() -> (Bench, u16, tokio::runtime::Runtime) {
    let listener = server::bind(0).unwrap();
    let port = listener.local_addr().unwrap().port();
    let bench = Bench::on_port(port, "Noire.sav", &fixture("abime.sav.gz"));
    let runtime = tokio::runtime::Runtime::new().unwrap();
    runtime.spawn(server::serve(Arc::clone(&bench.app), listener));
    (bench, port, runtime)
}

#[test]
fn folders_are_never_listed() {
    let (_bench, port, _runtime) = served();
    for method in ["GET", "HEAD"] {
        for (path, status) in [("/", 404), ("/data/", 404), ("/pklab.html", 200)] {
            let request = format!(
                "{method} {path} HTTP/1.1\r\nHost: localhost:{port}\r\nConnection: close\r\n\r\n"
            );
            let reply = send(port, request.as_bytes());
            let wanted = format!("HTTP/1.1 {status} ");
            assert!(reply.starts_with(&wanted), "{method} {path}");
        }
    }
}

#[test]
fn only_a_dated_image_is_kept_by_the_browser() {
    const PACKED: &str = "Tue, 01 Jan 1980 00:00:00 GMT";
    let (bench, port, _runtime) = served();
    let now = SystemTime::now();
    let packed = SystemTime::UNIX_EPOCH + Duration::from_secs(315_532_800);
    for (name, date) in [
        ("page.html", now),
        ("code.js", now),
        ("liste.json", now),
        ("vieille.html", packed),
        ("vieux.js", packed),
        ("vieille.png", packed),
        ("neuve.png", now),
    ] {
        let path = bench.folder.path().join(name);
        fs::write(&path, b"contenu").unwrap();
        let file = fs::File::options().write(true).open(&path).unwrap();
        file.set_modified(date).unwrap();
        let dated = name == "neuve.png";
        let ask = |since: &str| {
            let request = format!(
                "GET /{name} HTTP/1.1\r\nHost: localhost:{port}\r\n{since}Connection: close\r\n\r\n"
            );
            let reply = send(port, request.as_bytes());
            let (head, body) = reply.split_once("\r\n\r\n").unwrap();
            (head.to_lowercase(), body.to_string())
        };
        let (head, body) = ask("");
        assert!(head.starts_with("http/1.1 200 "), "{name} : {head}");
        assert!(
            head.contains("\r\ncache-control: no-cache"),
            "{name} : {head}"
        );
        assert_eq!(
            head.contains("\r\nlast-modified: "),
            dated,
            "{name} : {head}"
        );
        assert_eq!(body, "contenu", "{name}");

        let today = httpdate::fmt_http_date(now);
        let (head, body) = ask(&format!("If-Modified-Since: {today}\r\n"));
        let status = if dated { "304" } else { "200" };
        assert!(
            head.starts_with(&format!("http/1.1 {status} ")),
            "{name} : {head}"
        );
        assert_eq!(body.is_empty(), dated, "{name}");

        let (head, body) = ask(&format!("If-Modified-Since: {PACKED}\r\n"));
        assert!(head.starts_with("http/1.1 200 "), "{name} : {head}");
        assert_eq!(body, "contenu", "{name}");
    }
}

#[test]
fn bad_lengths_never_change_anything() {
    let (bench, port, _runtime) = served();
    let send_with = |length: &str, body: &str| {
        let request = format!(
            "POST /api/coop HTTP/1.1\r\nHost: localhost:{port}\r\nConnection: close\r\n\
             Content-Type: application/json\r\nContent-Length: {length}\r\n\r\n{body}"
        );
        send(port, request.as_bytes())
    };
    let body = r#"{"action": "collision", "enabled": false}"#;
    let setting = bench.folder.path().join("coop_collision.json");
    for length in ["-1", "abc", "1099511627776", ""] {
        let reply = send_with(length, body);
        assert!(!reply.starts_with("HTTP/1.1 200"), "{length}");
        assert!(!setting.exists(), "{length}");
    }
    let reply = send_with(&body.len().to_string(), body);
    assert!(reply.starts_with("HTTP/1.1 200"), "{reply}");
    assert!(setting.exists());
}

#[test]
fn a_busy_port_is_refused() {
    let first = server::bind(0).unwrap();
    let port = first.local_addr().unwrap().port();
    assert!(server::bind(port).is_err());
}

#[test]
fn a_port_left_by_a_dead_pklab_is_awaited() {
    let dying = server::bind(0).unwrap();
    let port = dying.local_addr().unwrap().port();
    let end = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(600));
        drop(dying);
    });
    assert!(server::claim(port, Duration::from_secs(20)).is_some());
    end.join().unwrap();
}

#[test]
fn a_living_pklab_keeps_its_port() {
    let (_bench, port, _runtime) = served();
    let begin = std::time::Instant::now();
    assert!(server::claim(port, Duration::from_secs(20)).is_none());
    assert!(begin.elapsed() < Duration::from_secs(10));
}
