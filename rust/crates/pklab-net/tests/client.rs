use std::collections::BTreeSet;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use pklab_live::engine::Chart;
use pklab_net::client::{lock, CoopRequest, SocialClient, Transport};
use pklab_net::crash::{prepare, Place, Reporter};
use pklab_net::soul_link::{Broker, Edit, Own, Report, SoulLink, Tracker};
use pklab_relay::store::SocialStore;
use pklab_rom::i18n::Lang;
use pklab_wire::error::{refuse, Error, Result};
use pklab_wire::value::{loads, Dict, Value};
use tempfile::TempDir;

type Answer = Box<dyn Fn(&Dict) -> io::Result<String> + Send + Sync>;

struct Fake {
    sent: Mutex<Vec<Dict>>,
    answer: Mutex<Answer>,
}

struct Wire(Arc<Fake>);

impl Transport for Wire {
    fn post(&self, _: &str, _: &str, body: &str) -> io::Result<Vec<u8>> {
        let data = loads(body).unwrap().as_dict().unwrap().clone();
        lock(&self.0.sent).push(data.clone());
        lock(&self.0.answer)(&data).map(String::into_bytes)
    }
}

impl Fake {
    fn says(&self, answer: impl Fn(&Dict) -> io::Result<String> + Send + Sync + 'static) {
        *lock(&self.answer) = Box::new(answer);
    }

    fn count(&self) -> usize {
        lock(&self.sent).len()
    }
}

fn token() -> String {
    "a".repeat(43)
}

struct Bench {
    folder: TempDir,
    fake: Arc<Fake>,
    client: Arc<SocialClient>,
}

impl Bench {
    fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let fake = Arc::new(Fake {
            sent: Mutex::default(),
            answer: Mutex::new(Box::new(|_| Ok(r#"{"ok": true}"#.into()))),
        });
        let path = folder.path().join("profile.json");
        let client = SocialClient::with(folder.path(), path, Box::new(Wire(fake.clone())));
        Self {
            folder,
            fake,
            client: Arc::new(client),
        }
    }

    fn register(&self) {
        let profile = Dict::new()
            .with("relay", "https://example.invalid")
            .with("nickname", "PlayerTest")
            .with("token", token())
            .with("share", false)
            .with("registered", true);
        self.client.save(&profile).unwrap();
    }

    fn reporter(&self) -> Arc<Reporter> {
        let client = self.client.clone();
        Arc::new(Reporter::new(self.folder.path(), client, || "1.2.3".into()))
    }
}

fn submit(reporter: &Arc<Reporter>, message: &str) {
    if let Some(worker) = reporter.submit("js", message, "frame") {
        worker.join().unwrap();
    }
}

fn report(message: &str, stack: &str) -> Dict {
    let place = Place {
        home: r"C:\Users\Alice",
        username: "Alice",
        base: r"D:\My Games\PKLab",
    };
    prepare("js", message, stack, "1.2.3", "windows", place, &[])
}

fn text(report: &Dict, key: &str) -> String {
    report.str(key).unwrap().to_string()
}

#[test]
fn scrub_and_lengths() {
    let stack = format!(
        "File \"D:\\My Games\\PKLab\\hidden.py\", line 7\n/var/lib/test path/secret.txt\n\
         at [2001:db8::1]:80 ::1\n\\\\server\\share\\secret\nBearer {}",
        "x".repeat(43)
    );
    let value = report(
        r"ALICE C:\Users\Alice\private.txt alice@example.org 192.0.2.3:4321",
        &stack,
    );
    let all = (text(&value, "message") + &text(&value, "stack")).to_lowercase();
    let long = "x".repeat(43);
    for secret in [
        "alice",
        "private",
        "example.org",
        "192.0",
        "db8",
        "::1",
        "my games",
        "hidden",
        "var/lib",
        "secret",
        "server",
        &long,
    ] {
        assert!(!all.contains(secret), "{secret} : {all}");
    }
    assert!(all.contains("<home>") && all.contains("<path>"));
    let value = report(&"!".repeat(350), &"?".repeat(4200));
    assert_eq!(text(&value, "message").chars().count(), 300);
    assert_eq!(text(&value, "stack").chars().count(), 4000);
}

#[test]
fn signature() {
    let mark = |message, stack| text(&report(message, stack), "signature");
    assert_eq!(mark("bug1", "a\nb2\nc\nd"), mark("bug9", "x\nb3\nc\nd"));
    let stack = "first\nsecond\nthird";
    assert_ne!(mark("bug", stack), mark("other", stack));
    let mark = mark("broken", stack);
    let hex = |c: char| c.is_ascii_digit() || ('a'..='f').contains(&c);
    assert!(mark.len() == 64 && mark.chars().all(hex));
}

#[test]
fn independent_sensitive_values() {
    assert!(!text(&report("::ffff:192.0.2.1", ""), "message").contains(".0.2.1"));
    for value in [
        "mail+tag@example.net",
        "192.168.10.22",
        "fe80::abcd:1234",
        "::ffff:192.0.2.1",
        "alice",
        "/opt/Private Folder/user.txt",
        r"E:\Private Folder\user.txt",
    ] {
        let result = report(value, value);
        assert!(!text(&result, "message").contains(value), "{value}");
        assert!(!text(&result, "stack").contains(value), "{value}");
    }
}

#[test]
fn consent_and_registration() {
    let bench = Bench::new();
    let reporter = bench.reporter();
    assert!(!reporter.enabled());
    submit(&reporter, "off");
    reporter.set_enabled(&true.into()).unwrap();
    assert!(bench.reporter().enabled());
    submit(&reporter, "no profile");
    let unregistered = Dict::new().with("registered", false).with("token", token());
    bench.client.save(&unregistered).unwrap();
    submit(&reporter, "unregistered");
    bench.register();
    reporter.set_enabled(&false.into()).unwrap();
    submit(&reporter, "disabled");
    assert_eq!(bench.fake.count(), 0);
    assert!(!bench.reporter().enabled());
    assert!(matches!(
        reporter.set_enabled(&1.into()),
        Err(Error::Invalid)
    ));
}

#[test]
fn atomic_failure_and_corruption() {
    let bench = Bench::new();
    let path = bench.folder.path().join("crash-setting.json");
    std::fs::create_dir(&path).unwrap();
    std::fs::write(path.join("plein"), "x").unwrap();
    let reporter = bench.reporter();
    assert!(matches!(
        reporter.set_enabled(&true.into()),
        Err(Error::Storage(_))
    ));
    assert!(!reporter.enabled());
    assert_eq!(std::fs::read_dir(bench.folder.path()).unwrap().count(), 1);
    std::fs::remove_dir_all(&path).unwrap();
    std::fs::write(&path, r#"{"enabled": "true"}"#).unwrap();
    assert!(!bench.reporter().enabled());
}

#[test]
fn background_failure_and_profile_scrubbing() {
    let bench = Bench::new();
    bench.register();
    let reporter = bench.reporter();
    reporter.set_enabled(&true.into()).unwrap();
    let gate = Arc::new(Mutex::new(()));
    let held = lock(&gate);
    let door = gate.clone();
    bench.fake.says(move |_| {
        drop(lock(&door));
        Err(io::ErrorKind::ConnectionRefused.into())
    });
    let message = format!("PlayerTest {}", token());
    let worker = reporter.submit("js", &message, "trace").unwrap();
    let limit = Instant::now() + Duration::from_secs(5);
    while bench.fake.count() == 0 {
        assert!(Instant::now() < limit);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(!worker.is_finished());
    drop(held);
    worker.join().unwrap();
    let payload = Value::from(lock(&bench.fake.sent)[0].clone()).dumps();
    assert!(!payload.contains("PlayerTest") && !payload.contains(&token()));
}

fn alone(name: &str, clock: Option<&Path>) {
    let mut child = Command::new(std::env::current_exe().unwrap());
    child.args(["--exact", name, "--ignored", "--nocapture"]);
    if let Some(clock) = clock {
        child.env("PKLAB_RELAY_CLOCK", clock);
        child.env("PKLAB_RELAY_MONOTONE", "1");
    }
    let output = child.output().unwrap();
    let text = String::from_utf8_lossy(&output.stdout).into_owned();
    assert!(output.status.success(), "{text}");
    assert!(text.contains("1 passed"), "{text}");
}

#[cfg(feature = "horloge-essai")]
#[test]
fn session_limits() {
    let folder = tempfile::tempdir().unwrap();
    let clock = folder.path().join("horloge");
    std::fs::write(&clock, "0").unwrap();
    alone("session_limits_alone", Some(&clock));
}

#[test]
#[ignore = "lancé seul par session_limits, horloge figée"]
fn session_limits_alone() {
    let Some(clock) = std::env::var_os("PKLAB_RELAY_CLOCK").map(PathBuf::from) else {
        return;
    };
    let at = |moment: u32| std::fs::write(&clock, moment.to_string()).unwrap();
    let bench = Bench::new();
    bench.register();
    let reporter = bench.reporter();
    reporter.set_enabled(&true.into()).unwrap();
    submit(&reporter, "first1");
    at(9);
    submit(&reporter, "early");
    at(10);
    submit(&reporter, "first2");
    assert_eq!(bench.fake.count(), 1);
    for (turn, letter) in (1..).zip("abcdefghijk".chars()) {
        at(10 * turn);
        submit(&reporter, &letter.to_string());
    }
    assert_eq!(bench.fake.count(), 10);
    let sent = lock(&bench.fake.sent);
    assert_eq!(text(&sent[9], "action"), "crash_report");
}

#[test]
fn hooks_chain() {
    alone("hooks_chain_alone", None);
}

#[test]
#[ignore = "lancé seul par hooks_chain, crochet de panique du processus"]
fn hooks_chain_alone() {
    static OLD: AtomicUsize = AtomicUsize::new(0);
    std::panic::set_hook(Box::new(|_| {
        OLD.fetch_add(1, Ordering::SeqCst);
    }));
    let bench = Bench::new();
    bench.register();
    let reporter = bench.reporter();
    reporter.set_enabled(&true.into()).unwrap();
    reporter.install();
    assert!(std::thread::spawn(|| panic!("oops")).join().is_err());
    let limit = Instant::now() + Duration::from_secs(5);
    while bench.fake.count() == 0 && Instant::now() < limit {
        std::thread::sleep(Duration::from_millis(5));
    }
    let _ = std::panic::take_hook();
    assert_eq!(OLD.load(Ordering::SeqCst), 1);
    let sent = lock(&bench.fake.sent);
    assert_eq!(text(&sent[0], "kind"), "python");
    assert!(text(&sent[0], "message").contains("oops"));
}

fn action(name: &str) -> Dict {
    Dict::new().with("action", name)
}

#[test]
fn identity_unknown_to_relay_counts_as_already_deleted() {
    let bench = Bench::new();
    bench.register();
    let refusal = r#"{"ok": false, "error": "identity"}"#;
    bench.fake.says(move |_| Ok(refusal.into()));
    let result = bench.client.request(&action("delete_account"), None, None);
    let gone = Dict::new().with("ok", true).with("ready", false);
    assert_eq!(
        Value::from(result.unwrap()).dumps(),
        Value::from(gone).dumps()
    );
    assert!(!bench.client.path().exists());
    bench.fake.says(|_| Ok(r#"{"ok": true}"#.into()));
    let setup = action("setup").with("nickname", "x");
    let result = bench.client.request(&setup, None, None).unwrap();
    assert_eq!(Value::from(result).dumps(), r#"{"ok": true}"#);
}

#[test]
fn network_error_keeps_local_profile() {
    let bench = Bench::new();
    bench.register();
    let down = |_: &Dict| Err(io::ErrorKind::ConnectionRefused.into());
    bench.fake.says(down);
    let result = bench.client.request(&action("delete_account"), None, None);
    assert!(matches!(result, Err(Error::Refused(reason)) if reason == "unavailable"));
    assert!(bench.client.path().exists());
    assert!(bench.client.load().unwrap().get("registered").is_true());
}

#[test]
fn other_relay_refusal_keeps_local_profile() {
    let bench = Bench::new();
    bench.register();
    let refusal = r#"{"ok": false, "error": "rate"}"#;
    bench.fake.says(move |_| Ok(refusal.into()));
    let result = bench.client.request(&action("delete_account"), None, None);
    assert!(matches!(result, Err(Error::Refused(_))));
    assert!(bench.client.path().exists());
}

#[test]
fn truncated_profile_is_set_aside_instead_of_breaking_friends() {
    let bench = Bench::new();
    let path = bench.client.path();
    for broken in [&b"{"[..], b"", b"[1, 2]", b"\xff\xfe"] {
        std::fs::write(path, broken).unwrap();
        assert!(bench.client.load().unwrap().is_empty());
        assert!(!path.exists());
        let aside = std::fs::read(path.with_extension("corrompu")).unwrap();
        assert_eq!(aside, broken);
    }
}

#[test]
fn profile_replaces_the_old_one_without_leftovers() {
    let bench = Bench::new();
    bench.register();
    let wanted = Dict::new().with("token", "t");
    bench.client.save(&wanted).unwrap();
    let found = bench.client.load().unwrap();
    assert_eq!(Value::from(found).dumps(), r#"{"token": "t"}"#);
    assert_eq!(std::fs::read_dir(bench.folder.path()).unwrap().count(), 1);
}

#[test]
fn client_rejects_downgrade_and_malformed_links() {
    let bench = Bench::new();
    bench.register();
    let relay = bench.folder.path().join("relay.db");
    let store = SocialStore::open(&relay.to_string_lossy()).unwrap();
    let ask = |token: &str, action: &str, data: Dict| {
        store.request(token, &action.into(), &data, None).unwrap()
    };
    let tokens = ["b".repeat(43), "c".repeat(43)];
    for token in &tokens {
        ask(token, "register", Dict::new().with("nickname", "user"));
    }
    let db = store.connect().unwrap();
    let find = |rank: u32| {
        let sql = "SELECT id FROM profiles ORDER BY rowid LIMIT 1 OFFSET ?";
        db.query_row(sql, [rank], |row| row.get::<_, String>(0))
            .unwrap()
    };
    let ids = [find(0), find(1)];
    db.execute("INSERT INTO friends VALUES (?, ?, 1)", [&ids[0], &ids[1]])
        .unwrap();
    let game = Dict::new()
        .with("game", "POKEMON B2")
        .with("rom", "c".repeat(64));
    let created = game
        .clone()
        .with("peer", ids[1].as_str())
        .with("nonce", "4".repeat(32));
    let created = ask(&tokens[0], "coop_create", created);
    let session = created.get("session").as_dict().unwrap();
    let session = session.str("id").unwrap().to_string();
    ask(
        &tokens[1],
        "coop_join",
        game.with("session", session.as_str()),
    );
    let state = ask(
        &tokens[0],
        "coop_state",
        Dict::new().with("session", session.as_str()),
    );
    let state = state.get("session").as_dict().unwrap().clone();
    let link = state.get("links").as_list().unwrap()[0].as_dict().unwrap();
    let request = |action: &str, state: Dict| {
        let answer = Dict::new().with("ok", true).with("session", state);
        let answer = Value::from(answer).dumps();
        bench.fake.says(move |_| Ok(answer.clone()));
        let request = CoopRequest {
            session: Some(&session),
            ..CoopRequest::default()
        };
        bench.client.coop_request(action, request)
    };
    let found = request("coop_state", state.clone()).unwrap();
    assert!(found.get("session").same(&state.clone().into()));
    let own = link.clone().with("id", session.as_str());
    for (key, bad) in [
        ("transport_version", Value::from(1)),
        ("links", Value::Null),
        ("links", vec![Dict::new()].into()),
        ("links", vec![own].into()),
    ] {
        for action in ["coop_state", "coop_live_win", "coop_saved"] {
            let result = request(action, state.clone().with(key, bad.clone()));
            let refused = matches!(&result, Err(Error::Refused(reason)) if reason == "coop_transport_unsupported");
            assert!(refused, "{action} {key}");
        }
    }
}

#[derive(Default)]
struct Office(Mutex<Vec<(String, Value, Option<Dict>)>>);

impl Broker for Office {
    fn me(&self) -> String {
        "A".into()
    }

    fn soul(&self, action: &str, _: &str, encounters: Value, fix: Option<Dict>) -> Result<Dict> {
        lock(&self.0).push((action.into(), encounters, fix));
        Ok(Dict::new()
            .with("ready", vec!["A", "B"])
            .with("started", true)
            .with("pairs", Vec::<Value>::new()))
    }
}

struct Team(Vec<(&'static str, i64)>, Mutex<Vec<Value>>);

impl Tracker for Team {
    fn set_rules(&self, _: Dict) {}

    fn status(&self, _: &str, report: Report) -> Result<Dict> {
        let mut chosen = lock(&self.1);
        match report.team {
            None => {}
            Some(Value::List(team)) => *chosen = team.clone(),
            Some(_) => return refuse("coop_soul_team"),
        }
        let areas = (1..).zip(chosen.iter()).map(|(slot, id)| {
            let (_, species) = self.0.iter().find(|(own, _)| id.equals_str(own)).unwrap();
            Dict::new()
                .with("area", format!("t{slot}"))
                .with("label", "Équipe")
                .with("species", *species)
                .with("status", "alive")
        });
        Ok(Dict::new()
            .with("encounters", areas.collect::<Vec<_>>())
            .with("starters", Vec::<Value>::new())
            .with("starter", Value::Null)
            .with("teamFree", 6 - chosen.len() as i64))
    }

    fn edit(&self, _: &str, edit: Edit) -> Result<Option<Dict>> {
        let mon = self.0.iter().find(|(own, _)| edit.identity.equals_str(own));
        Ok(mon.map(|(_, species)| {
            Dict::new()
                .with("area", edit.area)
                .with("label", edit.label)
                .with("species", *species)
                .with("status", "alive")
        }))
    }

    fn party(&self) -> Vec<Own> {
        let own = |species| Own { species, form: 0 };
        self.0.iter().map(|(_, species)| own(*species)).collect()
    }

    fn chart(&self) -> Chart {
        Chart::Classic
    }

    fn name(&self, _: i64) -> Option<String> {
        None
    }

    fn faint(&self, _: BTreeSet<String>) {}
}

fn soul(team: &[(&'static str, i64)]) -> (Arc<Office>, SoulLink) {
    let office = Arc::new(Office::default());
    let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../data");
    let lang = Lang::load(&data, "fr").unwrap();
    let link = SoulLink::new(
        office.clone(),
        Arc::new(Team(team.to_vec(), Mutex::default())),
        "S",
        lang,
    );
    let nothing = &Value::Null;
    link.menu("join", nothing, nothing).unwrap();
    lock(&office.0).clear();
    (office, link)
}

#[test]
fn manual_area_is_accepted() {
    let (office, link) = soul(&[("p1", 4)]);
    let data = Dict::new()
        .with("area", "m42")
        .with("kind", "mon")
        .with("identity", "p1")
        .with("label", "Grotte");
    link.menu("fix", &Value::Null, &data.into()).unwrap();
    let sent = lock(&office.0);
    let fixes: Vec<String> = sent
        .iter()
        .filter(|(action, ..)| action.ends_with("fix"))
        .map(|(_, _, fix)| Value::from(fix.clone()).dumps_raw())
        .collect();
    let wanted = r#"{"area": "m42", "label": "Grotte", "species": 4, "status": "alive"}"#;
    assert_eq!(fixes, [wanted]);
}

#[test]
fn menu_team_sends_team_links_to_relay() {
    let (office, link) = soul(&[("p1", 4), ("p2", 7)]);
    let team = |value: Value| Value::from(Dict::new().with("team", value));
    let result = link
        .menu("team", &Value::Null, &team(vec!["p2", "p1"].into()))
        .unwrap();
    {
        let sent = lock(&office.0);
        let synced = sent
            .iter()
            .find(|(action, ..)| action.ends_with("sync"))
            .unwrap();
        let areas: Vec<(&str, i64)> = synced
            .1
            .as_list()
            .unwrap()
            .iter()
            .filter_map(Value::as_dict)
            .map(|entry| (entry.str("area").unwrap(), entry.int("species").unwrap()))
            .collect();
        assert_eq!(areas, [("t1", 7), ("t2", 4)]);
    }
    let soul = result.get("soul").as_dict().unwrap();
    assert_eq!(soul.int("teamFree").unwrap(), 4);
    let refused = link.menu("team", &Value::Null, &team("all".into()));
    assert!(matches!(refused, Err(Error::Refused(_))));
}

struct Pair(Mutex<&'static str>);

impl Broker for Pair {
    fn me(&self) -> String {
        "A".into()
    }

    fn soul(&self, _: &str, _: &str, _: Value, _: Option<Dict>) -> Result<Dict> {
        let pair = Dict::new()
            .with("area", "starter")
            .with("status", *lock(&self.0))
            .with("players", Dict::new().with("A", Dict::new()));
        Ok(Dict::new()
            .with("ready", vec!["A", "B"])
            .with("started", true)
            .with("pairs", vec![pair]))
    }
}

#[test]
fn a_loss_is_told_when_the_player_already_saw_the_pair_alive() {
    let nothing = &Value::Null;
    for (seen, told) in [("linked", 1), ("lost", 0)] {
        let pair = Arc::new(Pair(Mutex::new(seen)));
        let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../data");
        let lang = Lang::load(&data, "fr").unwrap();
        let team = Arc::new(Team(vec![], Mutex::default()));
        let link = SoulLink::new(pair.clone(), team, "S", lang);
        link.menu("state", nothing, nothing).unwrap();
        *lock(&pair.0) = "lost";
        let state = Dict::new()
            .with("soulReady", vec!["A", "B"])
            .with("soulStarted", true);
        link.pulse(&state).unwrap();
        assert_eq!(link.take_notices().len(), told, "{seen}");
    }
}

struct Squad(Vec<Own>, Chart);

struct Law(&'static str);

impl Broker for Law {
    fn me(&self) -> String {
        "A".into()
    }

    fn soul(&self, _: &str, _: &str, _: Value, _: Option<Dict>) -> Result<Dict> {
        Ok(Dict::new()
            .with("ready", vec!["A", "B"])
            .with("started", true)
            .with("rules", Dict::new().with(self.0, true))
            .with("pairs", Vec::<Value>::new()))
    }
}

impl Tracker for Squad {
    fn set_rules(&self, _: Dict) {}

    fn status(&self, _: &str, _: Report) -> Result<Dict> {
        Ok(Dict::new())
    }

    fn edit(&self, _: &str, _: Edit) -> Result<Option<Dict>> {
        Ok(None)
    }

    fn party(&self) -> Vec<Own> {
        self.0.clone()
    }

    fn chart(&self) -> Chart {
        self.1
    }

    fn name(&self, _: i64) -> Option<String> {
        None
    }

    fn faint(&self, _: BTreeSet<String>) {}
}

fn warnings(rule: &'static str, chart: Chart, team: &[(i64, u8)]) -> usize {
    let own = team.iter().map(|&(species, form)| Own { species, form });
    let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../data");
    let link = SoulLink::new(
        Arc::new(Law(rule)),
        Arc::new(Squad(own.collect(), chart)),
        "S",
        Lang::load(&data, "fr").unwrap(),
    );
    let coop = Dict::new()
        .with("soulReady", vec!["A", "B"])
        .with("soulStarted", true);
    let nothing = &Value::Null;
    link.menu("join", nothing, nothing).unwrap();
    link.pulse(&coop).unwrap();
    link.pulse(&coop).unwrap();
    let told = link.menu("state", nothing, nothing).unwrap();
    let soul = told.get("soul").as_dict().unwrap();
    soul.get("warnings").as_list().unwrap().len()
}

#[test]
fn every_generation_has_its_legendaries() {
    let old = [
        144..=146,
        150..=151,
        243..=245,
        249..=251,
        377..=386,
        480..=494,
        638..=649,
    ];
    let new = [716..=721, 772..=773, 785..=792, 800..=802, 807..=807];
    let known: BTreeSet<i64> = old.into_iter().chain(new).flatten().collect();
    for species in 1..=807 {
        let told = warnings("legend", Chart::Gen6, &[(150, 0), (species, 0)]);
        assert_eq!(told == 1, known.contains(&species), "{species}");
    }
}

#[test]
fn the_main_type_is_the_one_of_the_game() {
    let clash = |chart, team: &[(i64, u8)]| warnings("types", chart, team) == 1;
    assert!(clash(Chart::Classic, &[(35, 0), (16, 0)]));
    assert!(!clash(Chart::Gen6, &[(35, 0), (16, 0)]));
    assert!(clash(Chart::Gen6, &[(35, 0), (669, 0)]));
    assert!(clash(Chart::Gen6, &[(37, 0), (4, 0)]));
    assert!(!clash(Chart::Gen6, &[(37, 1), (4, 0)]));
    assert!(clash(Chart::Gen6, &[(37, 1), (582, 0)]));
}
