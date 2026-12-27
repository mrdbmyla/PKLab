#![cfg(windows)]

use pklab_app::crew::message;
use pklab_app::desktop::{Ask, Desktop};
use pklab_app::http::{Call, Method};
use pklab_app::paths::Paths;
use pklab_app::play::Player;
use pklab_app::spectate::share_with_friends;
use pklab_app::stage::Stage;
use pklab_app::{gate, py, routes, server, App};
use pklab_live::mon::Mon;
use pklab_live::tracker::{Seen, Tracker};
use pklab_net::client::{Https, SocialClient};
use pklab_relay::store::SocialStore;
use pklab_relay::{http, stream};
use pklab_wire::value::Dict;
use pklab_wire::video::video_frame_valid;
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tempfile::TempDir;

const MOVING: [u8; 41] = [
    0x3E, 0x00, 0xE0, 0x40, 0x21, 0x00, 0x80, 0x7D, 0x22, 0x7C, 0xFE, 0x9C, 0x20, 0xF9, 0x3E, 0xE4,
    0xE0, 0x47, 0x3E, 0x91, 0xE0, 0x40, 0xF0, 0x44, 0xFE, 0x90, 0x20, 0xFA, 0xF0, 0x43, 0x3C, 0xE0,
    0x43, 0xF0, 0x44, 0xFE, 0x90, 0x28, 0xFA, 0x18, 0xED,
];
const FINISHED: u32 = u32::MAX;

struct Quiet;

impl Desktop for Quiet {
    fn has_window(&self) -> bool {
        false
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
        panic!("{text}");
    }

    fn choose(&self, _text: &str) -> Option<bool> {
        None
    }

    fn emulators_running(&self) -> bool {
        false
    }
}

fn until<T>(what: &str, mut found: impl FnMut() -> Option<T>) -> T {
    let limit = Instant::now() + Duration::from_secs(20);
    loop {
        if let Some(found) = found() {
            return found;
        }
        assert!(Instant::now() < limit, "{what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn pump(mut from: TcpStream, mut to: TcpStream) {
    let _ = std::io::copy(&mut from, &mut to);
    let _ = to.shutdown(Shutdown::Both);
}

fn relay(folder: &Path) -> (String, Arc<SocialStore>) {
    let store = SocialStore::open(&folder.join("relais.db").to_string_lossy()).unwrap();
    let store = Arc::new(store);
    let spare = TcpListener::bind("127.0.0.1:0").unwrap();
    let flows = spare.local_addr().unwrap();
    drop(spare);
    let plain = TcpListener::bind("127.0.0.1:0").unwrap();
    let requests = plain.local_addr().unwrap();
    let shared = Arc::clone(&store);
    std::thread::spawn(move || http::serve(&plain, &shared));
    let shared = Arc::clone(&store);
    std::thread::spawn(move || {
        let runtime = tokio::runtime::Builder::new_current_thread();
        let runtime = { runtime }.enable_all().build().unwrap();
        let served = stream::stream_server(shared, flows.port(), || {});
        runtime.block_on(tokio::task::LocalSet::new().run_until(served))
    });
    let front = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", front.local_addr().unwrap());
    std::thread::spawn(move || {
        for link in front.incoming().flatten() {
            std::thread::spawn(move || {
                let mut head = [0; 14];
                let Ok(size) = link.peek(&mut head) else {
                    return;
                };
                let is_flow = head[..size].starts_with(b"GET /v1/coop");
                let back = TcpStream::connect(if is_flow { flows } else { requests }).unwrap();
                let (from, to) = (link.try_clone().unwrap(), back.try_clone().unwrap());
                std::thread::spawn(move || pump(from, to));
                pump(back, link);
            });
        }
    });
    (url, store)
}

#[path = "real/white2.rs"]
mod white2;

#[path = "coop/ctr.rs"]
mod ctr;

struct Seat {
    folder: TempDir,
    stage: Arc<Stage>,
    app: Arc<App>,
    me: String,
    port: u16,
}

impl Seat {
    fn new(name: &str, letter: &str, url: &str, store: &SocialStore) -> Self {
        let folder = tempfile::tempdir().unwrap();
        let resources = Path::new(env!("CARGO_MANIFEST_DIR"));
        let resources = resources
            .ancestors()
            .skip(1)
            .find(|path| path.join("pklab.html").is_file())
            .unwrap();
        let listener = server::bind(0).unwrap();
        let port = listener.local_addr().unwrap().port();
        let paths = Paths::new(folder.path(), resources, port, true).unwrap();
        let profile = folder.path().join("profil.json");
        let social = SocialClient::with(&paths.res, profile, Box::new(Https::default()));
        let token = letter.repeat(43);
        let register = Dict::new().with("nickname", name);
        store
            .request(&token, &"register".into(), &register, None)
            .unwrap();
        let known = Dict::new()
            .with("relay", url)
            .with("nickname", name)
            .with("token", token)
            .with("share", false)
            .with("registered", true);
        social.save(&known).unwrap();
        let stage = Arc::new(Stage::default());
        let player = Player::new(Arc::clone(&stage), true).with_rule(gate::open());
        let player = player.with_opener(Box::new(ctr::opener));
        let app = App::new(paths, Box::new(player), Box::new(Quiet), social);
        app.speech.set("fr");
        let app = Arc::new(app);
        let served = Arc::clone(&app);
        std::thread::spawn(move || {
            let runtime = tokio::runtime::Runtime::new().unwrap();
            runtime.block_on(server::serve(served, listener))
        });
        let mut seat = Self {
            folder,
            stage,
            app,
            me: String::new(),
            port,
        };
        let me = seat.post("social", json!({"action": "sync"}))["me"].clone();
        seat.me = me.as_str().unwrap().into();
        seat
    }

    fn post(&self, route: &str, body: Value) -> Value {
        let mut call = Call::new(Method::Post, &format!("/api/{route}"));
        call.body = body.to_string().into_bytes();
        call.kind = Some("application/json".into());
        call.length = Some(call.body.len().to_string());
        let reply = routes::answer(&self.app, &call);
        assert_eq!(reply.status, 200, "{route}");
        serde_json::from_slice(&reply.body).unwrap()
    }

    fn coop(&self, body: Value) -> Value {
        self.post("coop", body)
    }

    fn game(&self) -> String {
        let mut rom = vec![0; 0x8000];
        rom[0x100..0x104].copy_from_slice(&[0x00, 0xC3, 0x50, 0x01]);
        rom[0x104..0x108].copy_from_slice(&[0xCE, 0xED, 0x66, 0x66]);
        rom[0x134..0x13E].copy_from_slice(b"PM_CRYSTAL");
        rom[0x150..0x150 + MOVING.len()].copy_from_slice(&MOVING);
        rom[0x147] = 0x03;
        rom[0x149] = 0x02;
        let sum = rom[0x134..0x14D].iter();
        rom[0x14D] = sum.fold(0_u8, |sum, byte| sum.wrapping_sub(*byte).wrapping_sub(1));
        let path = self.folder.path().join("roms").join("Cristal.gbc");
        std::fs::write(&path, rom).unwrap();
        py::text(&path)
    }

    fn carries(&self, rom: &str, pid: u32, species: u16, hp: u16) {
        let mon = Mon {
            pid: Some(pid),
            species,
            level: Some(5),
            hp,
            hp_max: Some(20),
            ..Mon::default()
        };
        let seen = Seen {
            party: vec![&mon],
            ..Seen::default()
        };
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
        let mut update = |tracker: &mut Tracker| {
            tracker.update(Some(rom), &seen, now.as_secs_f64()).unwrap();
        };
        assert!(self.app.live.journal(rom, &mut update));
    }

    fn launch(&self, rom: &str, session: &Value) {
        let body = json!({"engine": "mgba", "rom": rom, "coopSession": session});
        let reply = self.post("launch", body);
        assert_eq!(reply["ok"], true, "{reply}");
    }

    fn video(&self, body: &Value) -> TcpStream {
        let body = body.to_string();
        let mut link = TcpStream::connect(("127.0.0.1", self.port)).unwrap();
        link.set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        write!(
            link,
            "POST /api/coop/battle-video HTTP/1.0\r\nHost: localhost:{}\r\n\
             Content-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
            self.port,
            body.len()
        )
        .unwrap();
        link
    }

    fn opened(&self, body: &Value) -> TcpStream {
        let mut link = self.video(body);
        let mut head = vec![];
        while !head.ends_with(b"\r\n\r\n") {
            let mut byte = [0];
            link.read_exact(&mut byte).unwrap();
            head.extend(byte);
        }
        let head = String::from_utf8(head).unwrap().to_lowercase();
        assert!(head.contains(" 200 ok"), "{head}");
        assert!(head.contains("content-type: application/octet-stream"));
        assert!(head.contains("cache-control: no-store"));
        assert!(head.contains("x-content-type-options: nosniff"));
        link
    }
}

fn chunk(link: &mut TcpStream) -> Option<Vec<u8>> {
    let mut size = [0; 4];
    link.read_exact(&mut size).unwrap();
    let size = u32::from_be_bytes(size);
    if size == FINISHED {
        return None;
    }
    let mut frame = vec![0; size as usize];
    link.read_exact(&mut frame).unwrap();
    Some(frame)
}

fn pictures(link: &mut TcpStream, count: usize) {
    let mut seen = vec![];
    let limit = Instant::now() + Duration::from_secs(15);
    while seen.len() < count {
        assert!(Instant::now() < limit, "{} images", seen.len());
        let frame = chunk(link).unwrap();
        if !frame.is_empty() {
            assert!(video_frame_valid(&frame) && frame.starts_with(b"RIFF"));
            assert!(seen.last() != Some(&frame));
            seen.push(frame);
        }
    }
}

fn finished(link: &mut TcpStream) {
    while chunk(link).is_some() {}
    assert_eq!(link.read(&mut [0]).unwrap(), 0);
}

fn friends() -> (TempDir, Seat, Seat) {
    let folder = tempfile::tempdir().unwrap();
    let (url, store) = relay(folder.path());
    let alice = Seat::new("Alice", "a", &url, &store);
    let bob = Seat::new("Bob", "b", &url, &store);
    let db = store.connect().unwrap();
    let pair = if alice.me < bob.me {
        [&alice.me, &bob.me]
    } else {
        [&bob.me, &alice.me]
    };
    db.execute("INSERT INTO friends VALUES (?, ?, 1)", pair)
        .unwrap();
    for seat in [&alice, &bob] {
        seat.post("social", json!({"action": "sync"}));
    }
    (folder, alice, bob)
}

#[test]
fn a_partner_watches_talks_and_shares_a_soul_link() {
    let (_folder, alice, bob) = friends();
    let (first, second) = (alice.game(), bob.game());
    let made = alice.coop(json!({"action": "create", "game": "CRYSTAL", "rom": first,
                                 "peer": bob.me}));
    let session = made["session"]["id"].clone();
    assert!(session.is_string(), "{made}");
    let joined = bob.coop(json!({"action": "join", "game": "CRYSTAL", "rom": second,
                                 "session": session}));
    assert_eq!(joined["ok"], true, "{joined}");
    let nothing = json!({"ok": true, "session": null, "battles": []});
    assert_eq!(bob.coop(json!({"action": "spectate_list"})), nothing);
    let soul = |seat: &Seat, action: &str| {
        seat.coop(json!({"action": format!("soul_{action}"), "session": session}))
    };
    assert_eq!(soul(&bob, "state")["error"], "coop_soul_duo");

    alice.launch(&first, &session);
    bob.launch(&second, &session);
    let list = until("joueur en direct", || {
        let list = bob.coop(json!({"action": "spectate_list"}));
        (list["players"].as_array()?.len() == 1).then_some(list)
    });
    let row = json!([{"peer": alice.me, "nickname": "Alice", "battle": false}]);
    assert_eq!(list["players"], row);
    assert_eq!(list["session"], session);

    let ask = |peer: &str, order: u32| json!({"session": session, "peer": peer, "order": order});
    let mut answer = String::new();
    let mut refused = bob.video(&ask("inconnu", 1));
    refused.read_to_string(&mut answer).unwrap();
    assert!(answer.starts_with("HTTP/1.0 404"), "{answer}");
    let mut old = bob.opened(&ask(&alice.me, 2));
    pictures(&mut old, 5);
    let mut link = bob.opened(&ask(&alice.me, 3));
    finished(&mut old);
    pictures(&mut link, 5);

    let drain = link.try_clone().unwrap();
    let watching = std::thread::spawn(move || {
        let mut link = drain;
        finished(&mut link);
    });
    let mut talk = json!({"action": "spectate_chat", "session": session, "peer": alice.me});
    until("salon du combat", || {
        bob.coop(talk.clone())["group"].as_str().map(drop)
    });
    talk["body"] = "à l'attaque".into();
    let sent = bob.coop(talk.clone());
    assert_eq!(sent["ok"], true, "{sent}");
    let deck = alice.app.live.deck().unwrap();
    let spectator = deck.spectator.get().unwrap();
    until("message reçu", || {
        let chat = spectator.room_chat(None).ok()?;
        let text = pklab_wire::value::Value::from(chat).dumps_raw();
        text.contains("à l'attaque").then_some(())
    });
    spectator.room_chat(Some(&"reçu".into())).unwrap();
    talk.as_object_mut().unwrap().remove("body");
    until("réponse reçue", || {
        let chat = bob.coop(talk.clone());
        chat["groupMessages"]
            .to_string()
            .contains("reçu")
            .then_some(())
    });

    let watcher = bob.app.live.deck().unwrap();
    let share = watcher.shares().remove(0);
    let private = Dict::new()
        .with("body", "bien joué")
        .with("nonce", "7".repeat(16));
    let sent = bob.app.social.coop_battle_chat(&share.id, private).unwrap();
    let last = sent.get("messages").as_list().unwrap().last().unwrap();
    let last = last.as_dict().unwrap().get("id").clone();
    let watcher = watcher.spectator.get().unwrap();
    watcher.notify_watched_player(&share.id, last);
    let mut notes = vec![];
    until("bulles reçues", || {
        notes.extend(spectator.take_notices().iter().map(message));
        (notes.len() == 2).then_some(())
    });
    for (note, body) in notes.iter().zip(["à l'attaque", "bien joué"]) {
        let found = (&note.peer, note.nickname.as_str(), note.body.as_str());
        assert_eq!(found, (&bob.me, "Bob", body));
    }

    for seat in [&alice, &bob] {
        let joined = soul(seat, "join");
        assert_eq!(joined["ok"], true, "{joined}");
    }
    let state = soul(&alice, "state");
    assert_eq!(state["soul"]["started"], true, "{state}");
    assert_eq!(soul(&alice, "autre")["error"], "coop_soul_duo");
    for (seat, rom, species) in [(&alice, &first, 25), (&bob, &second, 7)] {
        let starter = json!({"action": "soul_starter", "session": session, "starter": "p5"});
        until("starter choisi", || {
            seat.carries(rom, 5, species, 20);
            let chosen = seat.coop(starter.clone());
            (chosen["soul"]["starter"] == species).then_some(())
        });
    }
    let pair = |seat: &Seat| soul(seat, "state")["soul"]["pairs"][0]["status"].clone();
    until("couple formé", || (pair(&bob) == "linked").then_some(()));
    let hunt = alice.post("shiny4-start", json!({}));
    let first_stop = "Termine la partie coop avant de lancer le ×4";
    assert_eq!(hunt, json!({"ok": false, "error": first_stop}));
    assert_eq!(alice.app.live.deck().unwrap().session, session);
    until("couple perdu", || {
        alice.carries(&first, 5, 25, 0);
        (pair(&bob) == "lost").then_some(())
    });

    let leaving = Instant::now();
    alice.post("stop", json!({}));
    assert!(leaving.elapsed() < Duration::from_secs(3));
    assert!(deck.is_closed() && spectator.closed());
    watching.join().unwrap();
    assert_eq!(alice.coop(json!({"action": "spectate_list"})), nothing);
    assert_eq!(soul(&alice, "state")["error"], "coop_soul_duo");
}

#[test]
fn a_soul_link_and_a_coop_live_side_by_side() {
    let (_folder, alice, bob) = friends();
    let (coop_rom, theirs) = (alice.game(), bob.game());
    let soul_rom = Path::new(&coop_rom).with_file_name("Cristal soul.gbc");
    std::fs::copy(&coop_rom, &soul_rom).unwrap();
    let soul_rom = py::text(&soul_rom);
    let made = |rom: &str, soul: bool| {
        let made = alice.coop(json!({"action": "create", "game": "CRYSTAL", "rom": rom,
                                     "peer": bob.me, "soul": soul}));
        let session = made["session"]["id"].clone();
        let joined = bob.coop(json!({"action": "join", "game": "CRYSTAL", "rom": theirs,
                                     "session": session}));
        assert_eq!(joined["ok"], true, "{made} {joined}");
        session
    };
    let coop = made(&coop_rom, false);
    let first = made(&soul_rom, true);
    let second = made(&soul_rom, true);
    let list = |seat: &Seat| {
        let list = seat.coop(json!({"action": "list"}));
        let rows = list["sessions"].as_array().unwrap().iter();
        let rows = rows.map(|row| (row["id"].clone(), row["soulPlanned"].clone()));
        (list["active"].clone(), rows.collect::<Vec<_>>())
    };
    let [plain, soul, other] = [(&coop, false), (&first, true), (&second, true)]
        .map(|(id, planned)| (id.clone(), Value::from(planned)));
    let all = vec![other.clone(), soul.clone(), plain.clone()];

    alice.launch(&coop_rom, &coop);
    assert_eq!(list(&alice), (coop.clone(), all.clone()));
    let body = json!({"engine": "mgba", "rom": soul_rom, "coopSession": first});
    assert_eq!(
        alice.post("launch", body.clone())["error"],
        "coop_game_open"
    );
    assert_eq!(list(&alice).0, coop);
    let mut body = body;
    body["coopReplace"] = true.into();
    let reply = alice.post("launch", body);
    assert_eq!(reply["ok"], true, "{reply}");
    assert_eq!(list(&alice), (first.clone(), all.clone()));
    assert_eq!(list(&bob), (Value::Null, all));

    let closed = alice.coop(json!({"action": "close", "session": second}));
    assert_eq!(closed["ok"], true, "{closed}");
    assert_eq!(list(&alice), (first.clone(), vec![soul, plain.clone()]));
    alice.post("stop", json!({}));
    let closed = alice.coop(json!({"action": "close", "session": first}));
    assert_eq!(closed["ok"], true, "{closed}");
    assert_eq!(list(&alice), (Value::Null, vec![plain]));
    alice.launch(&coop_rom, &coop);
    assert_eq!(list(&alice).0, coop);
}

#[test]
fn a_friend_is_watched_without_a_coop_game() {
    let (_folder, alice, bob) = friends();
    let ask = json!({"session": null, "peer": alice.me, "order": 1});
    let stranger = json!({"session": null, "peer": "inconnu"});
    let mut answer = String::new();
    let mut refused = bob.video(&stranger);
    refused.read_to_string(&mut answer).unwrap();
    assert!(answer.starts_with("HTTP/1.0 404"), "{answer}");
    share_with_friends(Arc::downgrade(&alice.app)).unwrap();
    alice.launch(&alice.game(), &Value::Null);
    let mut link = bob.opened(&ask);
    alice.post("social", json!({"action": "sync"}));
    pictures(&mut link, 5);
    let chat = json!({"action": "spectate_chat", "peer": alice.me, "body": "bravo"});
    let chat = bob.coop(chat);
    assert_eq!(chat["ok"], true, "{chat}");
    assert_eq!((&chat["group"], &chat["names"]), (&Value::Null, &json!({})));
    alice.post("stop", json!({}));
    finished(&mut link);
}
