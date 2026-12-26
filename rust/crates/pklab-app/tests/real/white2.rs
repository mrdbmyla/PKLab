use super::*;
use pklab_coop::bw2::field::{Field, Mem};
use pklab_live::nds::{self, BASE, SIZE};
use pklab_play::Link;
use pklab_rom::bw2_coop_rom::verified_bw2_rom;
use pklab_save::Save;
use std::path::PathBuf;

const A: u32 = 1;
const B: u32 = 2;
const START: u32 = 8;
const RIGHT: u32 = 16;
const LEFT: u32 = 32;
const UP: u32 = 64;
const DOWN: u32 = 128;
const X: u32 = 1024;
const PARTNERS: std::ops::RangeInclusive<u16> = 0xFA..=0xFD;
type Mon = (u32, u8);

fn source() -> PathBuf {
    PathBuf::from(std::env::var_os("PKLAB_B2").expect("PKLAB_B2 : dossier de b2.nds et b2.sav"))
}

impl Seat {
    fn white2(&self, save: &str) -> String {
        let rom = self.folder.path().join("roms").join("Blanche 2.nds");
        std::fs::hard_link(source().join("b2.nds"), &rom).unwrap();
        std::fs::copy(source().join(save), rom.with_extension("sav")).unwrap();
        py::text(&rom)
    }

    fn battery(&self) -> Vec<u8> {
        std::fs::read(self.folder.path().join("roms").join("Blanche 2.sav")).unwrap()
    }

    fn on_disk(&self) -> Vec<Mon> {
        let save = Save::open(&self.battery(), Some("POKEMON B2")).unwrap();
        assert!(save.problems.is_empty(), "{:?}", save.problems);
        let party = save.party();
        let mons = party.iter().flatten().filter_map(|mon| mon.good());
        mons.map(|mon| (mon.species.unwrap_or(0), mon.level.unwrap_or(0)))
            .collect()
    }

    fn health(&self) -> u16 {
        lead(&self.game_link()).0
    }

    fn hunt(&self, action: &str, more: Value) -> Value {
        self.post(&format!("shiny4-{action}"), more)
    }

    fn hunt_status(&self) -> Value {
        let call = Call::new(Method::Get, "/api/shiny4-status");
        serde_json::from_slice(&routes::answer(&self.app, &call).body).unwrap()
    }

    fn hunts(&self) {
        let reply = self.hunt("start", json!({}));
        assert_eq!(reply["ok"], true, "{reply}");
        assert_eq!(self.stage.links().len(), 4);
        until("quatre jeux prêts", || {
            let status = self.hunt_status();
            let slots = status["slots"].as_array()?;
            let ready = slots.iter().all(|slot| slot["ready"] == true);
            (ready && status["loading"] == false).then_some(())
        });
        assert_eq!(self.hunt_status()["online"], true);
        assert!(self
            .stage
            .links()
            .iter()
            .all(|link| partners_in(link) == Some(vec![])));
        assert_eq!(self.prepared(), 1);
    }

    fn in_game(&self) -> Vec<Mon> {
        let mut found = vec![];
        let rom = self.folder.path().join("roms").join("Blanche 2.nds");
        self.app.live.journal(&py::text(&rom), &mut |tracker| {
            found = tracker
                .soul_party()
                .into_iter()
                .map(|mon| (u32::from(mon.0), 0))
                .collect();
        });
        found
    }

    fn prepared(&self) -> usize {
        let files = std::fs::read_dir(&self.app.paths.base).unwrap().flatten();
        files
            .filter(|file| file.file_name().to_string_lossy().starts_with("bw2-"))
            .count()
    }

    fn told(&self, text: &str) -> bool {
        let log = std::fs::read(self.app.paths.file("detection.log")).unwrap_or_default();
        String::from_utf8_lossy(&log).contains(text)
    }

    fn game_link(&self) -> Link {
        self.stage.link().unwrap()
    }

    fn picture(&self, name: &str) {
        let image = self.game_link().image();
        let mut out = format!("P6\n{} {}\n255\n", image.width, image.height).into_bytes();
        for pixel in &image.pixels {
            out.extend(&pixel.to_le_bytes()[..3]);
        }
        std::fs::write(source().join(format!("{name}.ppm")), out).unwrap();
    }

    fn partners(&self) -> Option<Vec<u16>> {
        partners_in(&self.game_link())
    }

    fn speed(&self, times: u32) {
        self.post("fast-forward", json!({"speed": times}));
    }
}

fn lead(link: &Link) -> (u16, bool) {
    until("équipe lisible", || {
        let ram = link.read(BASE, SIZE).ok()?;
        let mut reader = nds::Reader::locate(&ram, nds::Game::detect(&ram)?, 8)?;
        let seen = reader.snapshot(&ram, &mut Arc::default, 0.0)?;
        Some((seen.party.first()?.hp, seen.in_battle))
    })
}

fn partners_in(link: &Link) -> Option<Vec<u16>> {
    let rom = verified_bw2_rom(&source().join("b2.nds")).unwrap().unwrap();
    let ram = link.read(BASE, SIZE).unwrap();
    let (mem, mut field) = (Mem(&ram), Field::new(rom)?);
    let active = field.read(&ram, 0.0)?;
    let manager = mem.past(active.actor, 0x88)?;
    let (count, first) = (mem.u16(manager + 4)?, mem.past(manager, 0x1C)?);
    let actors = (0..u32::from(count)).map(|at| first + 0x100 * at);
    let used = actors.filter(|at| mem.u32(*at).is_some_and(|flags| flags & 1 != 0));
    let ids = used.filter_map(|at| mem.u16(at + 8));
    Some(ids.filter(|id| PARTNERS.contains(id)).collect())
}

fn play(seats: [&Seat; 2], keys: u32, images: u64) {
    let ends = seats.map(|seat| {
        seat.stage.controls.pad(keys);
        seat.game_link().stats().frames + images
    });
    for (seat, end) in seats.iter().zip(ends) {
        until("images", || {
            (seat.game_link().stats().frames >= end).then_some(())
        });
    }
}

fn act(seats: [&Seat; 2], script: &str) {
    for word in script.split_whitespace() {
        if let Ok(images) = word.parse() {
            play(seats, 0, images);
        } else if let Some((x, y)) = word.split_once(',') {
            let point = Some((x.parse().unwrap(), y.parse().unwrap()));
            let touch = |point| {
                let links = seats.iter().flat_map(|seat| seat.stage.links());
                links.for_each(|link| link.set_touch(point));
            };
            touch(point);
            play(seats, 0, 8);
            touch(None);
            play(seats, 0, 20);
        } else {
            let key = match word {
                "A" => A,
                "B" => B,
                "S" => START,
                "X" => X,
                _ => LEFT,
            };
            play(seats, key, 7);
            play(seats, 0, 20);
        }
    }
}

fn boot(seats: [&Seat; 2]) {
    seats.iter().for_each(|seat| seat.speed(100));
    act(
        seats,
        "600 A 300 A 200 S 150 A 200 A 200 A 200 A 200 A 300 B 30 B 30",
    );
    for _ in 0..20 {
        if seats.iter().all(|seat| seat.partners().is_some()) {
            break;
        }
        act(seats, "B 60");
    }
    seats.iter().for_each(|seat| seat.speed(1));
}

fn save_in_game(seats: [&Seat; 2]) {
    let before = seats.map(Seat::battery);
    for _ in 0..6 {
        act(
            seats,
            "X 60 62,136 90 A 150 A 150 A 400 A 300 B 60 B 60 B 60",
        );
        if seats
            .iter()
            .zip(&before)
            .all(|(seat, before)| seat.battery() != *before)
        {
            return;
        }
    }
    panic!("sauvegarde en jeu");
}

struct Pair {
    _folder: TempDir,
    seats: [Seat; 2],
    roms: [String; 2],
    session: Value,
}

impl Pair {
    fn new() -> Self {
        let (folder, alice, bob) = friends();
        let roms = [alice.white2("alice.sav"), bob.white2("bob.sav")];
        let made = alice.coop(
            json!({"action": "create", "game": "POKEMON B2", "rom": roms[0],
                                     "peer": bob.me}),
        );
        let session = made["session"]["id"].clone();
        assert!(session.is_string(), "{made}");
        let joined = bob.coop(
            json!({"action": "join", "game": "POKEMON B2", "rom": roms[1],
                                     "session": session}),
        );
        assert_eq!(joined["ok"], true, "{joined}");
        pklab_app::trades::watch(&alice.app);
        pklab_app::trades::watch(&bob.app);
        Self {
            _folder: folder,
            seats: [alice, bob],
            roms,
            session,
        }
    }

    fn seats(&self) -> [&Seat; 2] {
        self.seats.each_ref()
    }

    fn launch(&self) {
        for (seat, rom) in self.seats.iter().zip(&self.roms) {
            let body = json!({"engine": "melonds", "rom": rom, "coopSession": self.session});
            let reply = seat.post("launch", body);
            assert_eq!(reply["ok"], true, "{reply}");
            assert_eq!(reply["rom"], *rom);
            assert_eq!(seat.prepared(), 1);
        }
    }

    fn meet(&self) {
        boot(self.seats());
        for seat in self.seats() {
            until("partenaire dans le jeu", || {
                (seat.partners()?.len() == 1).then_some(())
            });
        }
    }

    fn stop(&self) {
        for seat in &self.seats {
            seat.post("stop", json!({}));
            assert_eq!(seat.prepared(), 0);
        }
    }

    fn trade(&self, who: usize, action: &str, more: Value) -> Value {
        let mut body = json!({"action": format!("trade_{action}"), "session": self.session,
                              "peer": self.seats[1 - who].me, "rom": self.roms[who]});
        body.as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        self.seats[who].coop(body)
    }

    fn offers(&self) {
        let sent = |who: usize, action: &str, more: Value| {
            let reply = self.trade(who, action, more);
            assert_eq!(reply["ok"], true, "{action} {who} {reply}");
        };
        sent(0, "begin", json!({}));
        for who in [0, 1] {
            sent(
                who,
                "offer",
                json!({"selection": {"kind": "pokemon", "slot": "p:0"}}),
            );
        }
    }

    fn accept(&self, who: usize) -> Value {
        let revision = self.trade(who, "state", json!({}))["trade"]["revision"].clone();
        self.trade(who, "prepare", json!({"revision": revision}))
    }

    fn soul(&self, who: usize, action: &str, more: Value) -> Value {
        let mut body = json!({"action": format!("soul_{action}"), "session": self.session});
        body.as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        self.seats[who].coop(body)["soul"].clone()
    }
}

fn hold(seat: &Seat, keys: u32, time: u64) {
    seat.stage.controls.pad(keys);
    std::thread::sleep(Duration::from_millis(time));
    seat.stage.controls.pad(0);
    std::thread::sleep(Duration::from_millis(250));
}

#[test]
#[ignore = "vrai jeu : PKLAB_B2"]
fn two_players_meet_trade_fight_and_leave_in_the_real_white_2() {
    let pair = Pair::new();
    let seats = pair.seats();
    let [alice, bob] = seats;
    let before = seats.map(Seat::battery);
    let teams = seats.map(Seat::on_disk);
    bob.post("social", json!({"action": "coop_cap", "cap": 3}));
    pair.launch();
    assert!(!alice.told("sans crochet"));
    pair.meet();
    assert!(seats
        .iter()
        .all(|seat| seat.told("[Coop] Partenaire sur la carte.")));
    assert_eq!(seats.map(Seat::battery), before);
    hold(alice, LEFT, 500);
    hold(alice, RIGHT, 40);
    std::thread::sleep(Duration::from_millis(700));
    alice.picture("rencontre_alice");
    bob.picture("rencontre_bob");

    hold(alice, A, 120);
    until("dialogue par A", || alice.stage.ear.is_open().then_some(()));
    std::thread::sleep(Duration::from_millis(300));
    alice.picture("dialogue");
    hold(alice, B, 120);
    until("dialogue fermé", || {
        (!alice.stage.ear.is_open()).then_some(())
    });

    pair.offers();
    let state = [pair.accept(0), pair.accept(1)];
    println!("échange {}", state[1]["trade"]["phase"]);
    let first = teams.each_ref().map(|team| team[0].0);
    until("échange appliqué", || {
        (seats.map(|seat| seat.in_game()[0].0) == [first[1], first[0]]).then_some(())
    });
    assert_eq!(seats.map(Seat::on_disk), teams);
    pair.stop();
    assert_eq!(seats.map(Seat::on_disk), teams);
    pair.launch();
    let mut swapped = teams.clone();
    let (left, right) = swapped.split_at_mut(1);
    std::mem::swap(&mut left[0][0], &mut right[0][0]);
    assert_eq!(seats.map(Seat::on_disk), swapped);
    pair.meet();
    save_in_game(seats);
    assert_eq!(seats.map(Seat::on_disk), swapped);

    let limit = Instant::now() + Duration::from_secs(150);
    let fighting = || {
        let list = bob.coop(json!({"action": "spectate_list"}));
        list["battles"]
            .as_array()
            .is_some_and(|battles| battles.len() == 1)
    };
    let mut steps = [RIGHT, RIGHT, UP, RIGHT, LEFT, UP, RIGHT, DOWN, RIGHT, LEFT]
        .iter()
        .cycle();
    while !fighting() {
        assert!(Instant::now() < limit, "aucun combat");
        hold(alice, *steps.next().unwrap(), 300);
    }
    println!("combat trouvé");
    std::thread::sleep(Duration::from_secs(5));
    alice.picture("combat_alice");
    bob.picture("combat_bob");
    pair.trade(1, "begin", json!({}));
    let refused = pair.trade(
        0,
        "offer",
        json!({"selection": {"kind": "pokemon", "slot": "p:0"}}),
    );
    assert_eq!(
        (&refused["ok"], &refused["error"]),
        (&json!(false), &json!("coop_trade_live_field"))
    );
    assert!(!alice.stage.ear.is_open());

    for who in [0, 1] {
        pair.soul(who, "join", json!({}));
    }
    let mut starters = vec![];
    for who in [0, 1] {
        let starter = until("starter possible", || {
            let soul = pair.soul(who, "state", json!({}));
            Some(soul["starters"].as_array()?.first()?.clone())
        });
        let id = starter
            .get("id")
            .or(starter.get("identity"))
            .cloned()
            .unwrap_or(starter);
        let soul = pair.soul(who, "starter", json!({"starter": id}));
        assert!(!soul["starter"].is_null(), "{soul} {id}");
        starters.push(id);
    }
    let status = || pair.soul(1, "state", json!({}))["pairs"][0]["status"].clone();
    until("couple formé", || (status() == "linked").then_some(()));
    assert!(bob.health() > 0);
    let pid = starters[0].as_str().unwrap()[1..].parse().unwrap();
    until("couple perdu", || {
        alice.carries(&pair.roms[0], pid, swapped[0][0].0 as u16, 0);
        (status() == "lost").then_some(())
    });
    until("Pokémon lié mis K.O. en jeu", || {
        (bob.health() == 0).then_some(())
    });
    assert!(bob.told("[Soul Link] 1 Pokémon d'un groupe perdu mis K.O."));

    assert_eq!(
        bob.post("quick-state", json!({"action": "save"}))["ok"],
        true
    );
    let closed = alice.coop(json!({"action": "close", "session": pair.session}));
    assert_eq!(closed["ok"], true, "{closed}");
    until("partenaire retiré", || {
        bob.partners()?.is_empty().then_some(())
    });
    assert!(bob.app.live.in_game());
    bob.post("stop", json!({}));
    let body = json!({"engine": "melonds", "rom": pair.roms[1], "loadState": true});
    let reply = bob.post("launch", body);
    assert_eq!((&reply["ok"], bob.prepared()), (&json!(true), 0), "{reply}");
    println!(
        "état coop repris seul, partenaires restants {:?}",
        until("carte", || bob.partners())
    );
    play([bob, bob], 0, 120);
    bob.picture("seul_apres");
    assert_eq!(bob.health(), 0);
    pair.stop();
    assert_eq!(seats.map(Seat::on_disk), swapped);
}

#[test]
#[ignore = "vrai jeu : PKLAB_B2"]
fn closing_in_the_middle_of_a_trade_never_loses_nor_doubles_a_pokemon() {
    let pair = Pair::new();
    let seats = pair.seats();
    let all = || {
        let mut all: Vec<_> = seats.iter().flat_map(|seat| seat.on_disk()).collect();
        all.sort_unstable();
        all
    };
    let whole = all();
    for delay in [0, 25, 60, 150, 400] {
        pair.launch();
        pair.meet();
        let before = seats.map(|seat| seat.on_disk()[0]);
        pair.offers();
        assert_eq!(pair.accept(0)["ok"], true);
        let last = std::thread::scope(|scope| {
            let last = scope.spawn(|| pair.accept(1));
            std::thread::sleep(Duration::from_millis(delay));
            let started = Instant::now();
            pair.stop();
            assert!(started.elapsed() < Duration::from_secs(8));
            last.join().unwrap()
        });
        for (seat, rom) in seats.iter().zip(&pair.roms) {
            let body = json!({"engine": "melonds", "rom": rom, "coopSession": pair.session});
            let mut reply = seat.post("launch", body.clone());
            if reply["error"] == "coop_trade_pending" {
                assert_eq!(pair.accept(1)["ok"], true);
                reply = seat.post("launch", body);
            }
            assert_eq!(reply["ok"], true, "{reply}");
        }
        pair.stop();
        let after = seats.map(|seat| seat.on_disk()[0]);
        println!(
            "{delay} ms : {} {} {before:?} -> {after:?}",
            last["ok"], last["error"]
        );
        assert_eq!(all(), whole);
        if after != before {
            assert_eq!(after, [before[1], before[0]]);
        } else {
            pair.trade(0, "cancel", json!({}));
        }
    }
}

#[test]
fn an_unknown_rom_is_refused_and_leaves_no_trace() {
    let (_folder, alice, _bob) = friends();
    let rom = alice.folder.path().join("roms").join("Blanche 2.nds");
    let mut image = vec![0; 0x8000];
    image[..10].copy_from_slice(b"POKEMON B2");
    image[12..16].copy_from_slice(b"IREF");
    std::fs::write(&rom, &image).unwrap();
    std::fs::write(rom.with_extension("sav"), [7; 0x8_0000]).unwrap();
    let session = "ab".repeat(16);
    let body = json!({"engine": "melonds", "rom": py::text(&rom), "coopSession": session});
    let reply = alice.post("launch", body);
    assert_eq!(
        (&reply["ok"], &reply["error"]),
        (&json!(false), &json!("coop_incompatible_rom"))
    );
    assert!(alice.stage.link().is_none());
    assert_eq!(alice.prepared(), 0);
    assert!(alice.battery() == [7; 0x8_0000] && std::fs::read(&rom).unwrap() == image);
}

fn team_of(folder: &str) -> (Vec<u8>, Vec<Mon>) {
    let raw = std::fs::read(Path::new(folder).join("roms").join("Blanche 2.sav")).unwrap();
    let save = Save::open(&raw, Some("POKEMON B2")).unwrap();
    assert!(save.problems.is_empty(), "{:?}", save.problems);
    let party = save.party();
    let mons = party.iter().flatten().filter_map(|mon| mon.good());
    let team = mons.map(|mon| (mon.species.unwrap_or(0), mon.level.unwrap_or(0)));
    let team = team.collect();
    (raw, team)
}

#[test]
#[ignore = "processus tué par l'essai suivant"]
fn victim() {
    let Some(note) = std::env::var_os("PKLAB_VICTIM") else {
        return;
    };
    let pair = Pair::new();
    pair.launch();
    pair.meet();
    save_in_game(pair.seats());
    let folders = pair.seats().map(|seat| py::text(seat.folder.path()));
    std::fs::write(note, folders.join("\n")).unwrap();
    std::thread::sleep(Duration::from_secs(120));
}

#[test]
#[ignore = "vrai jeu : PKLAB_B2"]
fn a_killed_program_keeps_the_save_of_the_original_rom() {
    let folder = tempfile::tempdir().unwrap();
    let note = folder.path().join("note");
    let mut child = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--ignored", "--exact", "white2::victim"])
        .env("PKLAB_VICTIM", &note)
        .spawn()
        .unwrap();
    let limit = Instant::now() + Duration::from_secs(150);
    while !note.exists() && child.try_wait().unwrap().is_none() && Instant::now() < limit {
        std::thread::sleep(Duration::from_millis(20));
    }
    std::thread::sleep(Duration::from_millis(300));
    child.kill().unwrap();
    child.wait().unwrap();
    let folders = std::fs::read_to_string(&note).unwrap();
    let teams = [[(25, 12), (133, 11)], [(7, 13), (52, 10)]];
    for ((folder, name), team) in folders.lines().zip(["alice.sav", "bob.sav"]).zip(teams) {
        let (raw, found) = team_of(folder);
        assert_eq!(found, team);
        assert!(raw != std::fs::read(source().join(name)).unwrap());
        let mut left = 0;
        for entry in std::fs::read_dir(folder).unwrap().flatten() {
            if entry.file_name().to_string_lossy().starts_with("bw2-") {
                let inside = std::fs::read_dir(entry.path()).unwrap().flatten();
                let names: Vec<_> = inside.map(|file| file.file_name()).collect();
                println!("copie laissée : {names:?}");
                left += 1;
            }
        }
        assert_eq!(left, 1);
        std::fs::remove_dir_all(folder).unwrap();
    }
}

#[test]
#[ignore = "vrai jeu : PKLAB_B2"]
fn a_hunt_rests_the_coop_game_and_gives_it_back_in_the_real_white_2() {
    let pair = Pair::new();
    let seats = pair.seats();
    let [alice, bob] = seats;
    let refused = |reply: Value, error: &str| {
        assert_eq!(
            (&reply["ok"], &reply["error"]),
            (&json!(false), &json!(error))
        );
    };
    let met = || {
        for seat in seats {
            until("partenaire dans le jeu", || {
                (seat.partners()?.len() == 1).then_some(())
            });
        }
    };
    let active = || alice.coop(json!({"action": "list"}))["active"].clone();
    pair.launch();
    refused(
        alice.hunt("start", json!({})),
        "Reviens sur la carte avant de lancer le ×4 en coop",
    );
    pair.meet();
    let before = seats.map(Seat::battery);

    pair.offers();
    assert_eq!(pair.accept(0)["ok"], true);
    refused(
        alice.hunt("start", json!({})),
        "Sauvegarde en jeu pour terminer l’échange avant de lancer le ×4",
    );
    assert_eq!(alice.partners().map(|found| found.len()), Some(1));
    let undone = pair.trade(0, "cancel", json!({}));
    assert_eq!(undone["ok"], true, "{undone}");
    println!("refus vérifiés");

    for who in [0, 1] {
        pair.soul(who, "join", json!({}));
    }
    let mut starters = vec![];
    for who in [0, 1] {
        let starter = until("starter possible", || {
            let soul = pair.soul(who, "state", json!({}));
            Some(soul["starters"].as_array()?.first()?["id"].clone())
        });
        pair.soul(who, "starter", json!({"starter": starter}));
        starters.push(starter);
    }
    let status = || pair.soul(0, "state", json!({}))["pairs"][0]["status"].clone();
    until("couple formé", || (status() == "linked").then_some(()));

    let started = Instant::now();
    alice.hunts();
    println!("chasse prête en {:.1} s", started.elapsed().as_secs_f64());
    assert_eq!(active(), pair.session);
    until("absent chez Bob", || {
        bob.partners()?.is_empty().then_some(())
    });
    let nothing = json!({"ok": true, "session": null, "battles": []});
    assert_eq!(alice.coop(json!({"action": "spectate_list"})), nothing);
    refused(
        pair.trade(0, "begin", json!({})),
        "Les échanges reprennent après la chasse ×4",
    );
    refused(
        alice.post("quick-state", json!({"action": "save"})),
        "Quitte le ×4 avant de créer un état rapide.",
    );
    let again = json!({"engine": "melonds", "rom": pair.roms[0], "coopSession": pair.session,
                       "coopReplace": true});
    refused(
        alice.post("launch", again),
        "Termine la chasse ×4 avant de lancer une autre partie coop",
    );
    assert_eq!(alice.stage.links().len(), 4);

    let links = alice.stage.links();
    let mut steps = [RIGHT, RIGHT, UP, RIGHT, LEFT, UP, RIGHT, DOWN, RIGHT, LEFT]
        .iter()
        .cycle();
    let limit = Instant::now() + Duration::from_secs(150);
    while !lead(&links[1]).1 {
        assert!(Instant::now() < limit, "aucun combat");
        links[1].keys().hold(*steps.next().unwrap());
        std::thread::sleep(Duration::from_millis(300));
        links[1].keys().release();
        std::thread::sleep(Duration::from_millis(250));
    }
    assert_eq!(status(), "linked");
    let species = bob.on_disk()[0].0 as u16;
    let pid = starters[1].as_str().unwrap()[1..].parse().unwrap();
    until("couple perdu", || {
        bob.carries(&pair.roms[1], pid, species, 0);
        (status() == "lost").then_some(())
    });
    until("K.O. dans les parties hors combat", || {
        let all: Vec<_> = links.iter().map(lead).collect();
        let fallen = [0, 2, 3].iter().all(|at| all[*at].0 == 0);
        fallen.then_some(())
    });
    let (health, in_battle) = lead(&links[1]);
    assert!(health > 0 && in_battle);
    assert!(alice.told("[Soul Link] 1 Pokémon d'un groupe perdu mis K.O."));
    println!("K.O. vérifié sur les quatre parties");
    assert_eq!(seats.map(Seat::battery), before);

    assert_eq!(alice.hunt("quit", json!({}))["ok"], true);
    assert_eq!(alice.stage.links().len(), 1);
    assert_eq!(alice.hunt_status()["online"], false);
    met();
    assert_eq!((active(), alice.prepared()), (pair.session.clone(), 1));
    assert_eq!(seats.map(Seat::battery), before);
    println!("retour en coop vérifié");

    alice.hunts();
    let chosen = alice.stage.links()[2].clone();
    let saving = "X 60 62,136 90 A 150 A 150 A 400 A 300 B 60 B 60 B 60";
    for _ in 0..2 {
        act([alice, alice], saving);
    }
    assert_eq!(seats.map(Seat::battery), before);
    assert_eq!(alice.hunt("keep", json!({"i": 2}))["ok"], true);
    assert!(alice.game_link().is(&chosen));
    let whole = alice.on_disk().len();
    met();
    until("sauvegarde faite en chasse", || {
        (alice.battery() != before[0]).then_some(())
    });
    println!("sauvée en chasse puis gardée");
    assert_eq!((whole, alice.on_disk().len()), (2, 2));
    save_in_game(seats);
    let teams = seats.map(Seat::on_disk);
    pair.offers();
    let done = [pair.accept(0), pair.accept(1)];
    let first = teams.each_ref().map(|team| team[0].0);
    until("échange après la chasse", || {
        (seats.map(|seat| seat.in_game()[0].0) == [first[1], first[0]]).then_some(())
    });
    println!("échange après la chasse {}", done[1]["trade"]["phase"]);
    save_in_game(seats);
    let swapped = seats.map(Seat::on_disk);
    assert_eq!(
        swapped.each_ref().map(|team| team[0].0),
        [first[1], first[0]]
    );

    until("échange terminé", || {
        let reply = alice.hunt("start", json!({}));
        (reply["ok"] == true).then_some(())
    });
    let leaving = Instant::now();
    alice.post("stop", json!({}));
    println!("arrêt en chasse {:.1} s", leaving.elapsed().as_secs_f64());
    assert_eq!((alice.prepared(), active()), (0, Value::Null));
    assert_eq!(seats.map(Seat::on_disk), swapped);

    let body = json!({"engine": "melonds", "rom": pair.roms[0], "coopSession": pair.session});
    assert_eq!(alice.post("launch", body)["ok"], true);
    boot([alice, alice]);
    until("partenaire revenu", || {
        (alice.partners()?.len() == 1).then_some(())
    });
    alice.hunts();
    let closed = alice.coop(json!({"action": "close", "session": pair.session}));
    assert_eq!(closed["ok"], true, "{closed}");
    until("coop finie pendant la chasse", || {
        (alice.hunt_status()["online"] == false).then_some(())
    });
    assert_eq!(alice.hunt_status()["active"], true);
    assert_eq!(alice.hunt("quit", json!({}))["ok"], true);
    assert_eq!(alice.partners(), Some(vec![]));
    assert_eq!(active(), Value::Null);
    alice.hunt("start", json!({}));
    assert_eq!(alice.stage.links().len(), 4);
    assert_eq!(alice.hunt_status()["online"], false);
    pair.stop();
    assert_eq!(seats.map(Seat::on_disk), swapped);
}

#[test]
#[ignore = "vrai jeu : PKLAB_B2"]
fn a_hunt_ends_the_coop_game_of_the_other_ds_games() {
    let (_folder, alice, bob) = friends();
    let rom = alice.folder.path().join("roms").join("Platine.nds");
    std::fs::hard_link(source().join("pt.nds"), &rom).unwrap();
    let rom = py::text(&rom);
    let known = alice.coop(json!({"action": "validate", "rom": rom}));
    let made = alice.coop(
        json!({"action": "create", "game": known["game"], "rom": rom,
                                 "peer": bob.me}),
    );
    let session = made["session"]["id"].clone();
    assert!(session.is_string(), "{known} {made}");
    let body = json!({"engine": "melonds", "rom": rom, "coopSession": session});
    let reply = alice.post("launch", body);
    assert_eq!(reply["ok"], true, "{reply}");
    let active = || alice.coop(json!({"action": "list"}))["active"].clone();
    assert_eq!(active(), session);
    let reply = alice.hunt("start", json!({}));
    assert_eq!(reply["ok"], true, "{reply}");
    assert_eq!(alice.stage.links().len(), 4);
    assert_eq!(
        (active(), &alice.hunt_status()["online"]),
        (Value::Null, &json!(false))
    );
    assert_eq!(alice.hunt("quit", json!({}))["ok"], true);
    assert_eq!(alice.stage.links().len(), 1);
    assert_eq!(active(), Value::Null);
    alice.post("stop", json!({}));
}
