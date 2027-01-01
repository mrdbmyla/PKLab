use flate2::read::GzDecoder;
use pklab_live::engine::{Chart, TypeOverrides};
use pklab_live::live::{Host, Odds, Place, Settings, State, Throw};
use pklab_live::maps::SharedBundle;
use pklab_live::mon::Spread;
use pklab_live::tracker::Tracker;
use pklab_live::{gen2, gen3};
use serde_json::{json, Map, Value};
use std::io::Read;
use std::sync::{Arc, Mutex};

#[derive(Default)]
struct Echo(Vec<String>);

fn map(place: Place) -> Result<Option<SharedBundle>, String> {
    let number = place.map;
    if number.is_multiple_of(11) {
        return Err("carte".into());
    }
    if number.is_multiple_of(7) {
        return Ok(None);
    }
    let shown = if number.is_multiple_of(5) {
        String::new()
    } else {
        format!("Zone {}-{}", place.group % 3, number % 6)
    };
    let mut out = json!({
        "name": format!("{}:{number}", place.group), "displayName": shown,
        "width": (number % 2 == 1).then_some(40), "height": 30, "soulArea": number,
    });
    if number.is_multiple_of(3) {
        out["originX"] = 5.into();
    }
    if number.is_multiple_of(4) {
        out["underwater"] = true.into();
    }
    let Value::Object(out) = out else {
        unreachable!()
    };
    Ok(Some(Arc::new(Mutex::new(out))))
}

impl Host for Echo {
    fn gen2_map(&mut self, _: &str, place: Place, _: u8) -> Result<Option<SharedBundle>, String> {
        map(place)
    }

    fn gen3_map(&mut self, _: &str, place: Place) -> Result<Option<SharedBundle>, String> {
        map(place)
    }

    fn odds(&mut self, throw: &Throw) -> Result<Odds, String> {
        let foe = throw.foe;
        if foe.species.is_multiple_of(17) {
            return Err("ValueError('x')".into());
        }
        if foe.species.is_multiple_of(13) {
            return Ok(None);
        }
        let balls = throw.balls.into_iter().flatten();
        let balls: Vec<_> = balls.filter(|(_, count)| count % 2 == 1).collect();
        let level = foe.level.filter(|level| *level > 0).unwrap_or(1);
        let gen3 = throw.gen == 3;
        let args = json!([
            foe.species,
            level,
            foe.hp,
            foe.hp_max.unwrap_or(0),
            throw.status,
            throw.owned.filter(|_| gen3),
            throw.turns,
            foe.form,
            throw.lead.map(|lead| json!([lead.species, lead.level])),
            throw.fishing,
            throw.contest,
            throw.underwater.as_ref().filter(|_| gen3),
            throw.safari
        ]);
        let Value::Object(out) = json!({"balls": balls, "args": args}) else {
            unreachable!()
        };
        Ok(Some(out))
    }

    fn log(&mut self, message: &str) {
        self.0.push(message.into());
    }
}

fn number<T: TryFrom<i64>>(value: &Value) -> T {
    let value = value.as_i64().unwrap();
    T::try_from(value).ok().unwrap()
}

fn numbers<T: TryFrom<i64> + Copy + Default, const N: usize>(value: &Value) -> [T; N] {
    let mut out = [T::default(); N];
    let list = value.as_array().unwrap();
    assert_eq!(list.len(), N);
    for (cell, value) in out.iter_mut().zip(list) {
        *cell = number(value);
    }
    out
}

fn list<'a>(raw: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> {
    raw[key].as_array().unwrap().iter()
}

fn bytes<const N: usize>(value: &Value) -> [u8; N] {
    let text = value.as_str().unwrap();
    std::array::from_fn(|i| u8::from_str_radix(&text[2 * i..2 * i + 2], 16).unwrap())
}

fn balls<T: TryFrom<i64> + Copy + Default>(raw: &Value) -> Option<Vec<(T, T)>> {
    let list = raw.get("balls")?.as_array().unwrap().iter();
    let pairs = list.map(|pair| {
        let [ball, count] = numbers(pair);
        (ball, count)
    });
    Some(pairs.collect())
}

fn mon2(raw: &Value) -> gen2::RawMon {
    let dv = |key: &str| number::<u8>(&raw["dv"][key]);
    gen2::RawMon {
        species: number(&raw["species"]),
        level: number(&raw["level"]),
        hp: number(&raw["hpCur"]),
        hp_max: number(&raw["hpMax"]),
        trainer: raw["otid"].as_i64().and_then(|id| id.try_into().ok()),
        original_trainer: None,
        egg: false,
        item: number(&raw["item"]),
        status: number(&raw["status"]),
        attack_defence: dv("atk") << 4 | dv("def"),
        speed_special: dv("spe") << 4 | dv("spc"),
        moves: numbers(&raw["moves"]),
        pp: numbers(&raw["pp"]),
        stages: raw.get("stages").map(numbers),
        active: raw.get("active").is_some(),
    }
}

fn snapshot2(raw: &Value) -> gen2::Snapshot {
    let game = match raw["game"].as_str().unwrap() {
        "GEN2:CRYSTAL" => gen2::Game::Crystal,
        "GEN2:GOLD" => gen2::Game::Gold,
        "GEN2:SILVER" => gen2::Game::Silver,
        _ => return gen2::Snapshot(None),
    };
    let yes = |key: &str| raw.get(key) == Some(&Value::Bool(true));
    let battle_type = if yes("fish") {
        4
    } else {
        6 * u8::from(yes("contest"))
    };
    let battle = raw["battle"].as_str().map(|kind| match kind {
        "wild" => gen2::Battle::Wild,
        "trainer" => gen2::Battle::Trainer,
        other => panic!("{other}"),
    });
    gen2::Snapshot(Some(gen2::Field {
        game,
        frame: number(&raw["frame"]),
        position: raw.get("pos").map(|at| gen2::Position {
            x: number(&at["x"]),
            y: number(&at["y"]),
            group: number(&at["mapGroup"]),
            map: number(&at["mapNum"]),
        }),
        look: raw.get("look").map(numbers),
        time_of_day: number(&raw["tod"]),
        battle,
        battle_type,
        capture_success: false,
        capture_boxes: None,
        player: list(raw, "player").map(mon2).collect(),
        exp_all: yes("expAll"),
        pc: None,
        enemy: list(raw, "enemy").map(mon2).collect(),
        balls: balls(raw),
        owned: bytes(&raw["owned"]),
        alone: false,
    }))
}

fn spread(raw: &Value) -> Spread {
    let read = |key: &str| number(&raw[key]);
    Spread {
        hp: read("hp"),
        atk: read("atk"),
        def: read("def"),
        spa: read("spa"),
        spd: read("spd"),
        spe: read("spe"),
    }
}

fn mon3(raw: &Value) -> gen3::Shown {
    gen3::Shown {
        mon: gen3::RawMon {
            species: number(&raw["species"]),
            internal: 0,
            level: number(&raw["level"]),
            hp: number(&raw["hpCur"]),
            hp_max: number(&raw["hpMax"]),
            pid: number(&raw["pid"]),
            trainer: number(&raw["otid"]),
            ability_slot: number(&raw["abilitySlot"]),
            ivs: spread(&raw["ivs"]),
            evs: spread(&raw["evs"]),
            moves: numbers(&raw["moves"]),
            pp: numbers(&raw["pp"]),
            status: number(&raw["status"]),
            egg: false,
            item: 0,
        },
        stages: raw.get("stages").map(numbers),
        announced: raw.get("announced").is_some(),
    }
}

fn snapshot3(raw: &Value) -> gen3::Snapshot {
    gen3::Snapshot {
        code: raw["game"].as_str().unwrap().into(),
        frame: number(&raw["frame"]),
        position: raw.get("pos").map(|at| gen3::Position {
            x: number(&at["x"]),
            y: number(&at["y"]),
            group: number(&at["mapGroup"]),
            map: number(&at["mapNum"]),
        }),
        fight: raw.get("trainer").map(|trainer| gen3::Fight {
            trainer: trainer.as_bool().unwrap(),
            safari: raw["safari"].as_bool().unwrap(),
        }),
        uncatchable: false,
        capture_success: false,
        capture_boxes: None,
        player: list(raw, "player").map(mon3).collect(),
        exp_all: raw["expAll"].as_bool().unwrap(),
        pc: None,
        enemy: list(raw, "enemy").map(mon3).collect(),
        bag: balls(raw).map(|balls| gen3::Bag {
            balls,
            owned: bytes(&raw["owned"]),
        }),
    }
}

fn handheld_encounter(battle_ongoing: bool, uncatchable: bool) -> Value {
    let folder = tempfile::tempdir().unwrap();
    let mut state = State::new(Tracker::new(folder.path()));
    let mut host = Echo::default();
    let settings = Settings {
        rom: Some("runs/new-map.gba"),
        rom_card: None,
        chart: Chart::Modern,
        shiny_threshold: 8,
        types: &TypeOverrides::new(),
        season: None,
        ratio: None,
    };
    let mon = |pid| gen3::Shown {
        mon: gen3::RawMon {
            species: 25,
            internal: 25,
            level: 8,
            hp: 20,
            hp_max: 20,
            pid,
            trainer: 1,
            ability_slot: 0,
            ivs: Spread::default(),
            evs: Spread::default(),
            moves: [0; 4],
            pp: [0; 4],
            status: 0,
            egg: false,
            item: 0,
        },
        stages: None,
        announced: false,
    };
    let mut snapshot = gen3::Snapshot {
        code: "BPEE".into(),
        frame: 1,
        position: Some(gen3::Position {
            x: 5,
            y: 5,
            group: 1,
            map: 1,
        }),
        fight: None,
        uncatchable,
        capture_success: false,
        capture_boxes: None,
        player: vec![mon(1)],
        exp_all: false,
        pc: None,
        enemy: vec![],
        bag: None,
    };
    state.gen3(&snapshot, &settings, &mut host, 1.0);
    state.gen3(&snapshot, &settings, &mut host, 2.0);
    let ask = || pklab_live::tracker::SoulAsk {
        active: true,
        ..Default::default()
    };
    let rom = settings.rom.unwrap();
    state.tracker.soul_status(rom, "run", ask(), 2.0).unwrap();
    snapshot.position.as_mut().unwrap().map = 3;
    snapshot.enemy.push(mon(2));
    state.gen3(&snapshot, &settings, &mut host, 3.0);
    if !battle_ongoing {
        snapshot.enemy.clear();
    }
    snapshot.capture_success = battle_ongoing;
    snapshot.player.push(mon(2));
    state.gen3(&snapshot, &settings, &mut host, 4.0);
    state.tracker.soul_status(rom, "run", ask(), 4.0).unwrap()
}

#[test]
fn wild_battle_uses_the_new_map_on_the_first_frame() {
    let found = handheld_encounter(true, false);
    assert_eq!(found["encounters"][0]["area"], "z4");
}

#[test]
fn a_matching_party_arrival_after_an_escape_is_not_a_soul_capture() {
    let found = handheld_encounter(false, false);
    assert_eq!(found["encounters"], json!([]));
}

#[test]
fn a_battle_without_a_possible_capture_leaves_the_zone_free() {
    let found = handheld_encounter(true, true);
    assert_eq!(found["encounters"], json!([]));
}

fn replay(case: &Value, folder: &std::path::Path) -> Vec<(Value, u64)> {
    let mut state = State::new(Tracker::new(folder));
    let mut host = Echo::default();
    let types: TypeOverrides = case["types"].as_object().unwrap().iter().fold(
        TypeOverrides::new(),
        |mut out, (species, pair)| {
            let second = (!pair[1].is_null()).then(|| number(&pair[1]));
            out.insert(species.parse().unwrap(), (number(&pair[0]), second));
            out
        },
    );
    let mut rom: Option<&str> = None;
    let mut card: Option<String> = None;
    let mut now = 0.0;
    let mut out = vec![];
    for step in case["steps"].as_array().unwrap() {
        let word = |i: usize| step[i].as_str();
        let at = now;
        match word(0).unwrap() {
            "rom" => {
                rom = word(1);
                let name = |path: &str| path.rsplit('\\').next().unwrap().to_string();
                card = word(2).map(name);
            }
            "forget" => state.forget(),
            "edit" => {
                let route = word(3).zip(word(4));
                let done = state
                    .tracker
                    .edit(word(1).unwrap(), step[2].as_bool(), route, at);
                out.push((done.unwrap().into(), 0));
            }
            "clear" => {
                let done = state.tracker.clear_battles(word(1).unwrap(), at);
                out.push((done.unwrap().into(), 0));
            }
            "journal" => {
                let rom = word(1).unwrap();
                let disk = std::fs::read(state.tracker.path(rom).unwrap());
                let disk: Value =
                    disk.map_or(Value::Null, |raw| serde_json::from_slice(&raw).unwrap());
                let kept = state.tracker.get(rom).unwrap();
                let battles = state.tracker.battles_of(rom).unwrap();
                out.push((json!([kept, battles, disk]), 0));
            }
            "raw" => {
                now = step[1].as_f64().unwrap();
                let raw: Value = serde_json::from_str(word(2).unwrap()).unwrap();
                let settings = Settings {
                    rom,
                    rom_card: card.as_deref(),
                    chart: if case["modern"] == true {
                        Chart::Modern
                    } else {
                        Chart::Classic
                    },
                    shiny_threshold: number(&case["shiny"]),
                    types: &types,
                    season: None,
                    ratio: None,
                };
                let before = tick(&state);
                if case["gen"] == 2 {
                    let snapshot = snapshot2(&raw);
                    assert_eq!(snapshot.to_json(), raw);
                    state.gen2(&snapshot, &settings, &mut host, now);
                } else {
                    let snapshot = snapshot3(&raw);
                    assert_eq!(snapshot.to_json(), raw);
                    state.gen3(&snapshot, &settings, &mut host, now);
                }
                let text = state
                    .output()
                    .map(|text| std::str::from_utf8(text).map(without_keys));
                let text = text.filter(|_| tick(&state) != before);
                let place = state
                    .place()
                    .map(|at| json!([at.x, at.y, at.group, at.map]));
                let logs = std::mem::take(&mut host.0);
                out.push((json!([text.map(Result::unwrap), logs, place]), 1));
            }
            other => panic!("{other}"),
        }
    }
    out
}

fn tick(state: &State) -> Option<u64> {
    let shown: Map<String, Value> = serde_json::from_slice(state.output()?).unwrap();
    shown["tick"].as_u64()
}

fn differences(path: &str, wanted: &Value, found: &Value, out: &mut Vec<String>) {
    match (wanted, found) {
        (Value::Object(a), Value::Object(b)) => {
            for key in a.keys().chain(b.keys().filter(|key| !a.contains_key(*key))) {
                let path = format!("{path}.{key}");
                match (a.get(key), b.get(key)) {
                    (Some(a), Some(b)) => differences(&path, a, b, out),
                    (a, b) => out.push(format!("{path}: Python {a:?} / Rust {b:?}")),
                }
            }
        }
        (Value::Array(a), Value::Array(b)) if a.len() == b.len() => {
            for (i, (a, b)) in a.iter().zip(b).enumerate() {
                differences(&format!("{path}[{i}]"), a, b, out);
            }
        }
        (a, b) if a != b => out.push(format!("{path}: Python {a} / Rust {b}")),
        _ => {}
    }
}

fn without_keys(text: &str) -> String {
    let added = r#", ?"key": ?"[0-9a-f]{16}"|, ?"item": ?\{[^{}]*\}"#;
    let added = regex::Regex::new(added).unwrap();
    added.replace_all(text, "").into_owned()
}

fn without_the_one_sent(text: &str) -> String {
    let (before, mine) = text.split_once("playerMons").unwrap();
    let sent = regex::Regex::new(r#", ?"active": ?true"#).unwrap();
    format!("{before}playerMons{}", sent.replace_all(mine, ""))
}

fn shown_row(row: &Value, is_text: u64) -> Value {
    match row[0].as_str() {
        Some(text) if is_text == 1 => json!([without_the_one_sent(text), row[1], row[2]]),
        _ => row.clone(),
    }
}

#[test]
fn the_shown_text_and_the_journal_are_those_of_python() {
    let raw = match std::env::var("PKLAB_LIVE_DECODE") {
        Ok(path) => std::fs::read(path).unwrap(),
        Err(_) => include_bytes!("data/live_decode.json.gz").to_vec(),
    };
    let mut text = String::new();
    GzDecoder::new(&raw[..]).read_to_string(&mut text).unwrap();
    let cases: Vec<Value> = serde_json::from_str(&text).unwrap();
    let (mut texts, mut total, mut wrong) = (0, 0, vec![]);
    for (number, case) in cases.iter().enumerate() {
        let folder = tempfile::tempdir().unwrap();
        let found = replay(case, folder.path());
        let wanted = case["wanted"].as_array().unwrap();
        assert_eq!(wanted.len(), found.len());
        for (i, (wanted, (found, is_text))) in wanted.iter().zip(&found).enumerate() {
            total += 1;
            texts += is_text * u64::from(!wanted[0].is_null());
            let (wanted, found) = (&shown_row(wanted, *is_text), &shown_row(found, *is_text));
            if wanted == found {
                continue;
            }
            let parsed = |value: &Value| match value[0].as_str() {
                Some(text) if *is_text == 1 => {
                    json!([
                        serde_json::from_str::<Value>(text).unwrap(),
                        value[1],
                        value[2]
                    ])
                }
                _ => value.clone(),
            };
            let mut rows = vec![];
            differences("", &parsed(wanted), &parsed(found), &mut rows);
            rows.truncate(6);
            wrong.push(format!(
                "cas {number} (2G/3G {}) sortie {i}\n  {}",
                case["gen"],
                rows.join("\n  ")
            ));
            break;
        }
    }
    println!(
        "{} cas, {total} sorties dont {texts} textes, {} cas differents",
        cases.len(),
        wrong.len()
    );
    let shown = wrong.iter().take(5).cloned().collect::<Vec<_>>().join("\n");
    assert!(wrong.is_empty(), "{shown}");
}
