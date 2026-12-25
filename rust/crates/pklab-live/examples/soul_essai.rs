use pklab_live::mon::Mon;
use pklab_live::tracker::{
    BattleKind, Boxes, Seen, SoulAsk, SoulEdit, SoulError, SoulPlace, Team, Tracker,
};
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap};
use std::io::{BufRead, Write};

fn mon(value: &Value) -> Mon {
    let number = |key: &str| value[key].as_u64();
    Mon {
        species: number("species").unwrap() as u16,
        level: number("level").map(|level| level as u8),
        hp: number("hpCur").unwrap() as u16,
        hp_max: number("hpMax").map(|hp| hp as u16),
        pid: number("pid").map(|pid| pid as u32),
        shiny: value["shiny"] == true,
        ..Mon::default()
    }
}

fn mons(value: &Value) -> Vec<Mon> {
    value.as_array().unwrap().iter().map(mon).collect()
}

fn texts(value: &Value) -> Vec<&str> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect()
}

fn told(answer: Result<Value, SoulError>) -> Value {
    match answer {
        Ok(found) => json!({"ok": found}),
        Err(SoulError::Refused(reason)) => json!({"refused": reason}),
        Err(SoulError::Journal(error)) => json!({"broken": error.to_string()}),
    }
}

fn main() {
    let folder = std::env::args().nth(1).unwrap();
    let mut tracker = Tracker::new(&folder);
    for line in std::io::stdin().lock().lines() {
        let step: Value = serde_json::from_str(&line.unwrap()).unwrap();
        let (now, rom) = (step["now"].as_f64().unwrap(), step["rom"].as_str().unwrap());
        let session = step["session"].as_str().unwrap_or_default();
        let answer = match step["op"].as_str().unwrap() {
            "update" => {
                let (foes, party) = (mons(&step["foes"]), mons(&step["party"]));
                let boxed: Option<BTreeSet<u32>> = step["boxed"].as_array().map(|pids| {
                    let pids = pids.iter().map(|pid| pid.as_u64().unwrap() as u32);
                    pids.collect()
                });
                let matches = |targets: &HashMap<u32, u16>| {
                    let boxed = boxed.as_ref()?.iter().copied();
                    Some(boxed.filter(|pid| targets.contains_key(pid)).collect())
                };
                let seen = Seen {
                    entries: foes.iter().collect(),
                    visible: Some(foes.iter().collect()),
                    party: party.iter().collect(),
                    battle: match step["battle"].as_str() {
                        Some("wild") => Some(BattleKind::Wild),
                        Some(_) => Some(BattleKind::Trainer),
                        None => None,
                    },
                    area: step["area"].as_str(),
                    game: Some("EMERALD"),
                    soul: SoulPlace {
                        zone: step["zone"].as_i64(),
                        label: step["label"].as_str(),
                        in_field: step["field"] == true,
                        boxes: step["source"].as_u64().map(|party| Boxes {
                            party: party as u32,
                            matches: &matches,
                        }),
                    },
                    ..Seen::default()
                };
                let done = tracker.update(Some(rom), &seen, now);
                json!({"ok": done.is_ok(), "party": tracker.soul_party()})
            }
            "rules" => {
                tracker.set_soul_rules(step["dupes"] == true);
                Value::Null
            }
            "status" => {
                let team = match &step["team"] {
                    Value::Null => None,
                    Value::String(word) if word == "auto" => Some(Team::Auto),
                    Value::Array(ids) => {
                        let ids = ids.iter().map(|id| Some(id.as_str()?.to_string()));
                        Some(Team::Chosen(ids.collect::<Option<_>>().unwrap_or_default()))
                    }
                    _ => Some(Team::Chosen(vec![])),
                };
                let ask = SoulAsk {
                    active: step["active"] == true,
                    lost: texts(&step["lost"]),
                    kept: texts(&step["kept"]),
                    buried: texts(&step["buried"]),
                    starter: step["starter"].as_str(),
                    team,
                };
                told(tracker.soul_status(rom, session, ask, now))
            }
            "edit" => {
                let edit = SoulEdit {
                    area: step["area"].as_str().unwrap(),
                    kind: step["kind"].as_str(),
                    identity: step["identity"].as_str(),
                    label: step["label"].as_str(),
                };
                let done = tracker.soul_edit(rom, session, &edit, now);
                told(done.map(|row| row.unwrap_or(Value::Null)))
            }
            "edit_route" => {
                json!(tracker
                    .edit(rom, Some(step["on"] == true), None, now)
                    .is_ok())
            }
            "reload" => {
                tracker.save(true, now);
                tracker = Tracker::new(&folder);
                Value::Null
            }
            _ => json!(tracker.get(rom).unwrap()),
        };
        println!("{answer}");
        std::io::stdout().flush().unwrap();
    }
}
