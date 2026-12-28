use super::{friends, py, until, Seat};
use pklab_coop::ctr::mail::{address, HEADER, SIZE};
use pklab_coop::ctr::spot_of;
use pklab_emu::{Emulator, Error, Frame};
use pklab_live::ctr::{Game, Spot};
use pklab_net::client::{coop_game_digest, CoopRequest};
use pklab_play::{Cartridge, Core, Model};
use serde_json::{json, Value};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Mutex;
use std::time::Duration;

const Y: u64 = 0x0004_0000_0005_5E00;
const SUN: u64 = 0x0004_0000_0016_4800;
const ONLY_SOULS: &str = "coop_3ds_soul_only";
const WIDTH: usize = 400;
const HEIGHT: usize = 480;
const RUBY: u64 = 0x0004_0000_0011_C400;
const POSITION: u32 = 0x08C6_A7C0;

static STEPS: AtomicU32 = AtomicU32::new(0);
static BUSY: AtomicBool = AtomicBool::new(false);
static BOXES: [Mutex<[u8; SIZE]>; 2] = [Mutex::new([0; SIZE]), Mutex::new([0; SIZE])];

fn mailbox(x: f32) -> &'static Mutex<[u8; SIZE]> {
    &BOXES[usize::from(x > 150.0)]
}

struct Walking(f32);

fn poke(out: &mut [u8], from: u32, at: u32, raw: &[u8]) {
    for (i, byte) in raw.iter().enumerate() {
        let place = (at as usize + i).checked_sub(from as usize);
        if let Some(cell) = place.and_then(|place| out.get_mut(place)) {
            *cell = *byte;
        }
    }
}

fn address_of_mail() -> u32 {
    address("POKEMON OR").unwrap()
}

fn walked() -> [f32; 2] {
    let steps = STEPS.load(Ordering::Relaxed) as f32;
    [3.0, 400.0 + 18.0 * steps]
}

impl Core for Walking {
    fn title(&self) -> Option<u64> {
        Some(RUBY)
    }
}

impl Emulator for Walking {
    fn run_frame(&mut self, _: u32) {}

    fn frame(&self) -> Frame<'_> {
        Frame {
            width: WIDTH as u32,
            height: HEIGHT as u32,
            pixels: &[0; WIDTH * HEIGHT],
        }
    }

    fn audio_rate(&self) -> u32 {
        32_728
    }

    fn take_audio(&mut self, _: &mut Vec<i16>) {}

    fn read(&mut self, address: u32, out: &mut [u8]) {
        out.fill(0);
        let ruby = Game::of("POKEMON OR").unwrap();
        let mail = mailbox(self.0).lock().unwrap();
        poke(out, address, address_of_mail(), &*mail);
        let busy = u32::from(BUSY.load(Ordering::Relaxed));
        let event = [4, 0x20, 0, 0, 0, 0, 0, 0, busy, ruby.event, 0, 0, 0x5544];
        let event: Vec<u8> = event.into_iter().flat_map(u32::to_le_bytes).collect();
        poke(out, address, ruby.event - 0x20, &event);
        poke(out, address, ruby.zone, &6_u16.to_le_bytes());
        let [height, z] = walked();
        let point = [self.0, height, z].map(f32::to_le_bytes).concat();
        poke(out, address, POSITION, &point);
    }

    fn write(&mut self, address: u32, data: &[u8]) {
        let mut mail = mailbox(self.0).lock().unwrap();
        poke(&mut *mail, address_of_mail(), address, data);
    }

    fn save_data(&mut self) -> Option<Vec<u8>> {
        None
    }

    fn load_save_data(&mut self, _: &[u8]) -> Result<(), Error> {
        Ok(())
    }

    fn save_state(&mut self) -> Result<Vec<u8>, Error> {
        Ok(vec![1])
    }

    fn load_state(&mut self, _: &[u8]) -> Result<(), Error> {
        Ok(())
    }
}

struct Blank(u64);

impl Core for Blank {
    fn title(&self) -> Option<u64> {
        Some(self.0)
    }
}

impl Emulator for Blank {
    fn run_frame(&mut self, _: u32) {}

    fn frame(&self) -> Frame<'_> {
        Frame {
            width: WIDTH as u32,
            height: HEIGHT as u32,
            pixels: &[0; WIDTH * HEIGHT],
        }
    }

    fn audio_rate(&self) -> u32 {
        32_728
    }

    fn take_audio(&mut self, _: &mut Vec<i16>) {}

    fn read(&mut self, _: u32, out: &mut [u8]) {
        out.fill(0);
    }

    fn write(&mut self, _: u32, _: &[u8]) {}

    fn save_data(&mut self) -> Option<Vec<u8>> {
        None
    }

    fn load_save_data(&mut self, _: &[u8]) -> Result<(), Error> {
        Ok(())
    }

    fn save_state(&mut self) -> Result<Vec<u8>, Error> {
        Ok(vec![1])
    }

    fn load_state(&mut self, _: &[u8]) -> Result<(), Error> {
        Ok(())
    }
}

pub fn opener(path: &Path, consoles: &Path) -> Result<Cartridge, String> {
    if path.extension().is_none_or(|kind| kind != "3ds") {
        return Cartridge::open(path, consoles);
    }
    for (name, x) in [("MarcheA.3ds", 100.0), ("MarcheB.3ds", 200.0)] {
        if path.ends_with(name) {
            return Ok(Cartridge::with_core(Model::Nintendo3Ds, move || {
                Ok(Box::new(Walking(x)))
            }));
        }
    }
    let title = if path.ends_with("Soleil.3ds") { SUN } else { Y };
    Ok(Cartridge::with_core(Model::Nintendo3Ds, move || {
        Ok(Box::new(Blank(title)))
    }))
}

fn game(seat: &Seat, name: &str, title: u64) -> String {
    let mut head = vec![0; 0x200];
    head[0x100..0x104].copy_from_slice(b"NCSD");
    head[0x108..0x110].copy_from_slice(&title.to_le_bytes());
    let path = seat.folder.path().join("roms").join(name);
    std::fs::write(&path, head).unwrap();
    py::text(&path)
}

fn create(seat: &Seat, game: &str, rom: &str, peer: &str, soul: bool) -> Value {
    seat.coop(
        json!({"action": "create", "game": game, "rom": rom, "peer": peer,
                     "soul": soul}),
    )
}

fn launch(seat: &Seat, rom: &str, session: &Value) -> Value {
    seat.post(
        "launch",
        json!({"engine": "azahar", "rom": rom, "coopSession": session}),
    )
}

fn is_marked(seat: &Seat) -> bool {
    let image = seat.stage.link().unwrap().image();
    image.pixels.iter().any(|pixel| pixel & 0xFF_FFFF != 0)
}

#[test]
fn a_3ds_session_exists_only_as_a_soul_link() {
    let (_folder, alice, bob) = friends();
    let name = "POKEMON S";
    let (first, second) = (
        game(&alice, "Soleil.3ds", SUN),
        game(&bob, "Soleil.3ds", SUN),
    );
    let seen = alice.coop(json!({"action": "validate", "rom": first}));
    assert_eq!((&seen["ok"], &seen["game"]), (&json!(true), &json!(name)));
    assert_eq!(seen["soulOnly"], true, "{seen}");
    let gold = bob.coop(json!({"action": "validate", "rom": bob.game()}));
    assert_eq!(gold["soulOnly"], false, "{gold}");

    let refused = create(&alice, name, &first, &bob.me, false);
    assert_eq!(refused, json!({"ok": false, "error": ONLY_SOULS}));
    let sessions = |seat: &Seat| seat.coop(json!({"action": "list"}))["sessions"].clone();
    assert_eq!(sessions(&alice), json!([]));

    let digest = coop_game_digest(name);
    let request = CoopRequest {
        peer: Some(&bob.me),
        nonce: Some("0123456789abcdef0123456789abcdef"),
        rom_path: Some(Path::new(&first)),
        game: Some(name),
        expected_rom: Some(&digest),
        ..CoopRequest::default()
    };
    let bare = alice.app.social.coop_request("coop_create", request);
    let bare = bare.unwrap().get("session").as_dict().cloned().unwrap();
    let bare = json!(bare.str("id").unwrap());
    let joined = bob.coop(json!({"action": "join", "game": name, "rom": second,
                                 "session": bare}));
    assert_eq!(joined, json!({"ok": false, "error": ONLY_SOULS}));
    let started = launch(&alice, &first, &bare);
    assert_eq!(
        (&started["ok"], alice.stage.link().is_none()),
        (&json!(false), true)
    );
    assert!(started.to_string().contains(ONLY_SOULS), "{started}");
    assert_eq!(sessions(&alice)[0]["id"], bare);
    let closed = alice.coop(json!({"action": "close", "session": bare}));
    assert_eq!(closed["ok"], true, "{closed}");

    let made = create(&alice, name, &first, &bob.me, true);
    assert_eq!(made["session"]["soulPlanned"], true, "{made}");
    assert_eq!(sessions(&bob)[0]["soulPlanned"], true);
}

#[test]
fn a_3ds_soul_link_lives_through_a_hunt_and_a_return() {
    let (_folder, alice, bob) = friends();
    let (first, second) = (game(&alice, "Y.3ds", Y), game(&bob, "Y.3ds", Y));
    let made = create(&alice, "POKEMON Y", &first, &bob.me, true);
    let session = made["session"]["id"].clone();
    let joined = bob.coop(json!({"action": "join", "game": "POKEMON Y", "rom": second,
                                 "session": session}));
    assert_eq!(joined["ok"], true, "{joined}");
    for (seat, rom) in [(&alice, &first), (&bob, &second)] {
        let started = launch(seat, rom, &session);
        assert_eq!(started["ok"], true, "{started}");
    }
    let soul = |seat: &Seat, action: &str| {
        seat.coop(json!({"action": format!("soul_{action}"), "session": session}))
    };
    let trade = alice.coop(json!({"action": "trade_state", "session": session,
                                  "peer": bob.me, "rom": first}));
    assert_eq!(trade, json!({"ok": false, "error": ONLY_SOULS}));
    let watch = json!({"action": "spectate_chat", "session": session, "peer": bob.me});
    let refused = json!({"ok": false, "error": ONLY_SOULS});
    assert_eq!(alice.coop(watch), refused);
    let nothing = json!({"ok": true, "session": null, "battles": []});
    assert_eq!(alice.coop(json!({"action": "spectate_list"})), nothing);

    for seat in [&alice, &bob] {
        until("lien rejoint", || {
            (soul(seat, "join")["ok"] == true).then_some(())
        });
    }
    for (seat, rom, species) in [(&alice, &first, 650), (&bob, &second, 656)] {
        let starter = json!({"action": "soul_starter", "session": session, "starter": "p5"});
        until("starter choisi", || {
            seat.carries(rom, 5, species, 20);
            let chosen = seat.coop(starter.clone());
            (chosen["soul"]["starter"] == species).then_some(())
        });
    }
    let pair = |seat: &Seat| soul(seat, "state")["soul"]["pairs"][0]["status"].clone();
    until("couple formé", || (pair(&alice) == "linked").then_some(()));

    let deck = alice.app.live.deck().unwrap();
    std::thread::sleep(Duration::from_millis(1700));
    assert!(!is_marked(&alice));
    let hunt = alice.post("shiny4-start", json!({}));
    assert_eq!(hunt["ok"], true, "{hunt}");
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(alice.app.live.deck().unwrap().session, session);
    until("mort apprise pendant la chasse", || {
        bob.carries(&second, 5, 656, 0);
        (pair(&alice) == "lost").then_some(())
    });
    until("chasse prête", || {
        let status = alice.post("shiny4-keep", json!({"i": 2}));
        (status["ok"] == true).then_some(())
    });
    assert!(!deck.is_closed());
    until("avis dans la fenêtre gardée", || {
        is_marked(&alice).then_some(())
    });
    let again = alice.post("shiny4-start", json!({}));
    assert_eq!(again["ok"], true, "{again}");
    alice.post("shiny4-quit", json!({}));
    assert_eq!(pair(&alice), "lost");

    alice.post("stop", json!({}));
    assert!(deck.is_closed());
    assert_eq!(soul(&alice, "state")["error"], "coop_soul_duo");
    assert_eq!(launch(&alice, &first, &session)["ok"], true);
    until("lien retrouvé", || (pair(&alice) == "lost").then_some(()));

    let closed = alice.coop(json!({"action": "close", "session": session}));
    assert_eq!(closed["ok"], true, "{closed}");
    for seat in [&alice, &bob] {
        until("équipage descendu", || {
            seat.app.live.deck().is_none().then_some(())
        });
    }
}

#[test]
fn an_ordinary_3ds_coop_shows_the_partner_where_the_game_can() {
    let (_folder, alice, bob) = friends();
    let (first, second) = (
        game(&alice, "MarcheA.3ds", RUBY),
        game(&bob, "MarcheB.3ds", RUBY),
    );
    let seen = alice.coop(json!({"action": "validate", "rom": first}));
    assert_eq!(seen["soulOnly"], false, "{seen}");
    let made = create(&alice, "POKEMON OR", &first, &bob.me, false);
    assert_eq!(made["ok"], true, "{made}");
    let session = made["session"]["id"].clone();
    let joined = bob.coop(
        json!({"action": "join", "game": "POKEMON OR", "rom": second,
                                  "session": session}),
    );
    assert_eq!(joined["ok"], true, "{joined}");
    for (seat, rom) in [(&alice, &first), (&bob, &second)] {
        let started = launch(seat, rom, &session);
        assert_eq!(started["ok"], true, "{started}");
    }
    let decks = [&alice, &bob].map(|seat| seat.app.live.deck().unwrap());
    std::thread::sleep(Duration::from_millis(2_600));
    for deck in &decks {
        assert_eq!(deck.far(), []);
    }

    STEPS.store(1, Ordering::Relaxed);
    let heard = |of: usize, from: &Seat, x: f32| {
        let [height, z] = walked();
        let wanted = Some(Spot {
            zone: 6,
            point: [x, height, z],
            is_girl: false,
        });
        until("position reçue", || {
            let found = decks[of].far();
            let (peer, pose) = found.first()?;
            (*peer == from.me && spot_of(pose) == wanted && pose.facing == 1).then_some(())
        });
    };
    heard(1, &alice, 100.0);
    heard(0, &bob, 200.0);

    STEPS.store(2, Ordering::Relaxed);
    heard(1, &alice, 100.0);

    let count = || u32::from_le_bytes(mailbox(200.0).lock().unwrap()[12..16].try_into().unwrap());
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(*mailbox(100.0).lock().unwrap(), [0; SIZE]);
    assert_eq!(*mailbox(200.0).lock().unwrap(), [0; SIZE]);
    mailbox(200.0).lock().unwrap()[..HEADER.len()].copy_from_slice(&HEADER);
    until("partenaire écrit dans la boîte", || {
        (count() == 1).then_some(())
    });
    let written = *mailbox(200.0).lock().unwrap();
    assert_eq!(written[24..28], 100.0_f32.to_le_bytes());
    assert_eq!(*mailbox(100.0).lock().unwrap(), [0; SIZE]);

    for (deck, seat) in decks.iter().zip([&alice, &bob]) {
        assert!(deck.shares().is_empty());
        let nothing = json!({"ok": true, "session": null, "battles": []});
        assert_eq!(seat.coop(json!({"action": "spectate_list"})), nothing);
        assert_eq!(deck.partners(), []);
    }
    BUSY.store(true, Ordering::Relaxed);
    until("boîte vidée", || (count() == 0).then_some(()));
    assert!(decks.iter().all(|deck| deck.far().len() == 1));
    let emptied = *mailbox(200.0).lock().unwrap();
    assert!(emptied[16..].iter().all(|byte| *byte == 0));
    bob.post("stop", json!({}));
    until("position retirée", || {
        decks[0].far().is_empty().then_some(())
    });
    alice.post("stop", json!({}));
}
