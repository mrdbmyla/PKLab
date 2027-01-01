use pklab_live::mon::{identity, soul_identity, Genes, Mon, Spread};
use pklab_live::tracker::{
    BattleKind, Boxes, Seen, SoulAsk, SoulEdit, SoulError, SoulPlace, Team, Tracker,
};
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap};
use std::path::Path;

const ROM: &str = "soul.gba";
const RUN: &str = "ffffffffffffffffffffffffffffffff";

fn mon(pid: u32, species: u16) -> Mon {
    Mon {
        pid: Some(pid),
        species,
        level: Some(5),
        hp: 20,
        hp_max: Some(20),
        ..Mon::default()
    }
}

struct Play {
    tracker: Tracker,
    party: Vec<Mon>,
    boxed: BTreeSet<u32>,
    unread: bool,
    now: f64,
}

impl Play {
    fn new(folder: &Path) -> Self {
        let mut play = Self {
            tracker: Tracker::new(folder),
            party: vec![mon(1, 25), mon(2, 4)],
            boxed: BTreeSet::new(),
            unread: false,
            now: 1000.0,
        };
        play.sees(None);
        play
    }

    fn sees(&mut self, foe: Option<&Mon>) {
        self.observes(foe, None);
    }

    fn observes(&mut self, foe: Option<&Mon>, proof: Option<bool>) {
        self.now += 0.5;
        let boxed = &self.boxed;
        let matches = |targets: &HashMap<u32, u16>| {
            let known = boxed.iter().copied();
            Some(known.filter(|pid| targets.contains_key(pid)).collect())
        };
        let handheld: Vec<_> = boxed.iter().map(|pid| mon(*pid, 13)).collect();
        let seen = Seen {
            entries: foe.into_iter().collect(),
            visible: Some(foe.into_iter().collect()),
            party: self.party.iter().collect(),
            battle: foe.map(|_| BattleKind::Wild),
            handheld_capture: proof,
            handheld_boxes: proof.filter(|_| !self.unread).map(|_| handheld.as_slice()),
            soul: SoulPlace {
                zone: Some(7),
                label: Some("Bois"),
                in_field: foe.is_none(),
                boxes: Some(Boxes {
                    party: 5,
                    matches: &matches,
                }),
            },
            ..Seen::default()
        };
        self.tracker.update(Some(ROM), &seen, self.now).unwrap();
    }

    fn asks(&mut self, ask: SoulAsk) -> Result<Value, SoulError> {
        let ask = SoulAsk {
            active: true,
            ..ask
        };
        self.tracker.soul_status(ROM, RUN, ask, self.now)
    }

    fn met(&mut self) -> Value {
        self.asks(SoulAsk::default()).unwrap()["encounters"].clone()
    }
}

#[test]
fn a_full_handheld_party_requires_proof_before_crediting_pc_insertion() {
    let folder = tempfile::tempdir().unwrap();
    let mut play = Play::new(folder.path());
    play.party = (1..=6).map(|id| mon(id, 25)).collect();
    assert_eq!(play.met(), json!([]));
    let foe = mon(77, 13);
    play.observes(Some(&foe), Some(false));
    play.boxed.insert(77);
    play.observes(Some(&foe), Some(false));
    assert_eq!(play.met(), json!([]));
    play.observes(Some(&foe), Some(true));
    assert_eq!(play.met()[0]["status"], "alive");
}

#[test]
fn boxes_unread_while_the_battle_starts_still_prove_the_capture() {
    let folder = tempfile::tempdir().unwrap();
    let mut play = Play::new(folder.path());
    play.party = (1..=6).map(|id| mon(id, 25)).collect();
    assert_eq!(play.met(), json!([]));
    let foe = mon(77, 13);
    play.unread = true;
    play.observes(Some(&foe), Some(false));
    play.unread = false;
    play.observes(Some(&foe), Some(false));
    play.boxed.insert(77);
    play.observes(Some(&foe), Some(true));
    assert_eq!(play.met()[0]["status"], "alive");
}

#[test]
fn boxes_first_read_after_the_capture_prove_nothing() {
    let folder = tempfile::tempdir().unwrap();
    let mut play = Play::new(folder.path());
    play.party = (1..=6).map(|id| mon(id, 25)).collect();
    assert_eq!(play.met(), json!([]));
    let foe = mon(77, 13);
    play.unread = true;
    play.observes(Some(&foe), Some(false));
    play.unread = false;
    play.boxed.insert(76);
    play.observes(Some(&foe), Some(true));
    play.boxed.insert(77);
    play.observes(Some(&foe), Some(true));
    assert_eq!(play.met(), json!([]));
}

#[test]
fn a_pokemon_taken_from_the_pc_after_a_battle_is_not_a_capture() {
    for (foe, stored) in [(mon(77, 13), mon(88, 13)), (old_mon(13, 3), old_mon(13, 9))] {
        let folder = tempfile::tempdir().unwrap();
        let mut play = Play::new(folder.path());
        play.tracker.edit(ROM, Some(true), None, play.now).unwrap();
        assert_eq!(play.met(), json!([]));
        play.sees(Some(&foe));
        for _ in 0..10 {
            play.sees(None);
        }
        let team = play.party.clone();
        play.party.push(stored.clone());
        play.sees(None);
        let count = |play: &Play| play.tracker.get(ROM).unwrap().unwrap()["captures"].clone();
        assert_eq!(count(&play), 0);
        assert!(play
            .met()
            .as_array()
            .unwrap()
            .iter()
            .all(|met| met["status"] != "alive"));
        play.party = team;
        play.sees(None);
        play.party.push(stored);
        play.sees(None);
        assert_eq!(count(&play), 0);
        assert_eq!(play.tracker.get(ROM).unwrap().unwrap()["kos"], 0);
        play.party.push(foe);
        play.sees(None);
        assert_eq!(count(&play), 1);
        let (linked, party) = (play.met(), play.party.clone());
        assert_eq!(linked[0]["status"], "alive");
        for _ in 0..3 {
            play.party.pop();
            play.sees(None);
            assert_eq!(play.met(), linked);
            play.party = party.clone();
            play.sees(None);
            assert_eq!(play.met(), linked);
        }
        assert_eq!(count(&play), 1);
        assert_eq!(play.tracker.get(ROM).unwrap().unwrap()["kos"], 0);
    }
}

fn old_mon(species: u16, dv: u8) -> Mon {
    let mut trainer = [0x50; 11];
    trainer[0] = 0x80;
    Mon {
        species,
        level: Some(5),
        hp: 20,
        hp_max: Some(20),
        genes: Some(Genes::Dvs(Spread {
            atk: dv,
            ..Spread::default()
        })),
        trainer: Some((7, 0)),
        original_trainer: Some(trainer),
        ..Mon::default()
    }
}

#[test]
fn a_transformed_ditto_stays_the_same_encounter() {
    let folder = tempfile::tempdir().unwrap();
    let mut play = Play::new(folder.path());
    play.party = vec![old_mon(25, 1)];
    play.observes(None, Some(false));
    assert_eq!(play.met(), json!([]));
    let ditto = old_mon(132, 9);
    play.observes(Some(&ditto), Some(false));
    play.observes(Some(&old_mon(25, 1)), Some(false));
    play.party.push(ditto.clone());
    play.observes(Some(&ditto), Some(true));
    let found = play.met();
    assert_eq!(found[0]["status"], "alive");
    assert_eq!(found[0]["species"], 132);
}

#[test]
fn a_capture_sent_to_the_boxes_is_alive_and_an_escape_is_missed() {
    for is_caught in [true, false] {
        let folder = tempfile::tempdir().unwrap();
        let mut play = Play::new(folder.path());
        assert_eq!(play.met(), json!([]));
        let foe = mon(77, 13);
        for _ in 0..4 {
            play.sees(Some(&foe));
        }
        if is_caught {
            play.boxed.insert(77);
        }
        for _ in 0..40 {
            play.sees(None);
        }
        let status = if is_caught { "alive" } else { "miss" };
        let row = json!([{"area": "z7", "label": "Bois", "species": 13, "status": status}]);
        assert_eq!(play.met(), row);
    }
}

#[test]
fn a_run_written_by_python_goes_on() {
    let folder = tempfile::tempdir().unwrap();
    let path = Tracker::new(folder.path()).path(ROM).unwrap();
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let run = json!({
        "starter": {"sp": 25, "label": "Starter", "st": "retired", "id": "p1"},
        "z3": {"sp": 4, "label": "Route 3", "st": "alive", "id": "p2"},
        "z4": {"sp": 9, "label": "Route 4", "st": "buried"},
    });
    let journal = json!({"rom": ROM, "seen": ["p1", "p2"], "soul_runs": {RUN: run}});
    std::fs::write(&path, journal.to_string()).unwrap();

    let mut play = Play::new(folder.path());
    let told = play.asks(SoulAsk::default()).unwrap();
    assert_eq!(told["encounters"].as_array().unwrap().len(), 2);
    assert_eq!(told["faint"], json!(["p1"]));
    play.party[1].hp = 0;
    for _ in 0..4 {
        play.sees(None);
    }
    assert_eq!(play.met()[1]["status"], "dead");
    play.tracker.save(true, play.now);
    let kept: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(kept["soul_runs"][RUN]["z3"]["st"], "dead");
    assert_eq!(kept["soul_runs"][RUN]["z4"], run["z4"]);
}

#[test]
fn an_older_game_boy_run_still_tells_its_losses() {
    let folder = tempfile::tempdir().unwrap();
    let path = Tracker::new(folder.path()).path(ROM).unwrap();
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let (kept, lost) = (old_mon(25, 1), old_mon(16, 2));
    let run = json!({
        "z3": {"sp": 16, "label": "Route 29", "st": "alive", "id": identity(&lost)},
        "z4": {"sp": 25, "label": "Route 30", "st": "retired", "id": identity(&kept)},
    });
    let journal =
        json!({"rom": ROM, "seen": [identity(&kept), identity(&lost)], "soul_runs": {RUN: run}});
    std::fs::write(&path, journal.to_string()).unwrap();

    let mut play = Play::new(folder.path());
    play.party = vec![kept.clone(), lost.clone()];
    play.met();
    play.sees(None);
    let told = play.asks(SoulAsk::default()).unwrap();
    assert_eq!(told["faint"], json!([soul_identity(&kept)]));
    assert_eq!(told["starters"], json!([]));
    play.party[1].hp = 0;
    for _ in 0..4 {
        play.sees(None);
    }
    assert_eq!(play.met()[0]["status"], "dead");
}

#[test]
fn an_older_game_boy_name_shared_by_two_pokemon_is_kept() {
    let folder = tempfile::tempdir().unwrap();
    let path = Tracker::new(folder.path()).path(ROM).unwrap();
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut twins = vec![old_mon(16, 2), old_mon(16, 2)];
    twins[1].trainer = Some((8, 0));
    let id = identity(&twins[0]);
    let run = json!({"z3": {"sp": 16, "label": "Route 29", "st": "alive", "id": id}});
    let journal = json!({"rom": ROM, "seen": [id], "soul_runs": {RUN: run}});
    std::fs::write(&path, journal.to_string()).unwrap();

    let mut play = Play::new(folder.path());
    play.party = twins;
    play.met();
    play.sees(None);
    play.tracker.save(true, play.now);
    let kept: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(kept["soul_runs"][RUN]["z3"]["id"], json!(id));
}

#[test]
fn an_egg_waits_to_hatch_before_it_can_take_a_place() {
    let folder = tempfile::tempdir().unwrap();
    let mut play = Play::new(folder.path());
    play.party[0].egg = true;
    play.sees(None);
    let told = play.asks(SoulAsk::default()).unwrap();
    assert_eq!(told["starters"], json!([{"id": "p2", "species": 4}]));
    assert_eq!(told["party"].as_array().unwrap().len(), 1);
    assert_eq!(play.tracker.soul_party(), [(4, 0)]);
    let starter = SoulAsk {
        starter: Some("p1"),
        ..SoulAsk::default()
    };
    let refused = play.asks(starter);
    assert!(matches!(
        refused,
        Err(SoulError::Refused("coop_soul_starter"))
    ));
    let team = SoulAsk {
        team: Some(Team::Auto),
        ..SoulAsk::default()
    };
    let told = play.asks(team).unwrap();
    assert_eq!(told["encounters"].as_array().unwrap().len(), 1);
    play.party[0].egg = false;
    play.party[1].form = 1;
    play.sees(None);
    assert_eq!(play.tracker.soul_party(), [(25, 0), (4, 1)]);
    let told = play.asks(SoulAsk::default()).unwrap();
    assert_eq!(told["starters"], json!([{"id": "p1", "species": 25}]));
}

#[test]
fn a_pokemon_never_takes_two_places() {
    let folder = tempfile::tempdir().unwrap();
    let mut play = Play::new(folder.path());
    let refused = |answer: Result<Value, SoulError>, wanted| {
        assert!(matches!(answer, Err(SoulError::Refused(reason)) if reason == wanted));
    };
    let starter = |id| SoulAsk {
        starter: Some(id),
        ..SoulAsk::default()
    };
    play.asks(starter("p1")).unwrap();
    refused(play.asks(starter("p2")), "coop_soul_starter");
    for ids in [&["p1"][..], &["p2", "p2"], &["p9"], &[]] {
        let ids = ids.iter().map(|id| id.to_string()).collect();
        let ask = SoulAsk {
            team: Some(Team::Chosen(ids)),
            ..SoulAsk::default()
        };
        refused(play.asks(ask), "coop_soul_team");
    }
    let edit = SoulEdit {
        area: "z1",
        kind: Some("mon"),
        identity: Some("p1"),
        label: Some("Grotte"),
    };
    let done = play.tracker.soul_edit(ROM, RUN, &edit, play.now);
    assert!(matches!(done, Err(SoulError::Refused("coop_soul_fix"))));
    assert_eq!(play.met().as_array().unwrap().len(), 1);
}
