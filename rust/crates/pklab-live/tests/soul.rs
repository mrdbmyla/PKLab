use pklab_live::mon::Mon;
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
    now: f64,
}

impl Play {
    fn new(folder: &Path) -> Self {
        let mut play = Self {
            tracker: Tracker::new(folder),
            party: vec![mon(1, 25), mon(2, 4)],
            boxed: BTreeSet::new(),
            now: 1000.0,
        };
        play.sees(None);
        play
    }

    fn sees(&mut self, foe: Option<&Mon>) {
        self.now += 0.5;
        let boxed = &self.boxed;
        let matches = |targets: &HashMap<u32, u16>| {
            let known = boxed.iter().copied();
            Some(known.filter(|pid| targets.contains_key(pid)).collect())
        };
        let seen = Seen {
            entries: foe.into_iter().collect(),
            visible: Some(foe.into_iter().collect()),
            party: self.party.iter().collect(),
            battle: foe.map(|_| BattleKind::Wild),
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
