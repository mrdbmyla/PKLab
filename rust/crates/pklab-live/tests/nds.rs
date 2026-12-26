use pklab_live::engine::{Chart, TypeOverrides};
use pklab_live::live::{Host, Odds, Place, Settings, State, Throw};
use pklab_live::maps::SharedBundle;
use pklab_live::mon::Mon;
use pklab_live::nds::{Cheat, Game, Snapshot, Texts, Watch, SIZE};
use pklab_live::tracker::{Tracker, Trainer};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::Read;
use std::sync::{Arc, Mutex};

const LOCAL: (u8, u8) = (7, 13);

#[derive(Default)]
struct Echo {
    logs: Vec<String>,
    texts: Arc<Texts>,
}

impl Host for Echo {
    fn gen2_map(&mut self, _: &str, _: Place, _: u8) -> Result<Option<SharedBundle>, String> {
        unreachable!()
    }

    fn gen3_map(&mut self, _: &str, _: Place) -> Result<Option<SharedBundle>, String> {
        unreachable!()
    }

    fn nds_map(
        &mut self,
        game: &'static Game,
        zone: u16,
        month: Option<u8>,
    ) -> Result<Option<SharedBundle>, String> {
        if zone.is_multiple_of(11) {
            return Err("carte".into());
        }
        if zone.is_multiple_of(7) {
            return Ok(None);
        }
        let shown = if zone.is_multiple_of(5) {
            String::new()
        } else {
            format!("Zone {}", zone % 6)
        };
        let month = month.map_or("None".into(), |month| month.to_string());
        let mut out = json!({
            "name": format!("{}:{zone}:{month}", game.key), "displayName": shown,
            "width": (zone % 2 == 1).then_some(400), "height": 900, "soulArea": zone,
            "cave": zone.is_multiple_of(4),
        });
        if zone.is_multiple_of(3) {
            out["originX"] = 32.into();
            out["originY"] = 64.into();
        }
        Ok(Some(Arc::new(Mutex::new(out.as_object().unwrap().clone()))))
    }

    fn battle_texts(&mut self, _: &'static Game) -> Arc<Texts> {
        Arc::clone(&self.texts)
    }

    fn trainer(
        &mut self,
        game: &'static Game,
        candidates: &[(u32, u32)],
        species: &[u16],
    ) -> Result<Option<Trainer>, String> {
        if species.iter().any(|species| species.is_multiple_of(19)) {
            return Err("ValueError('dresseur')".into());
        }
        if candidates.len().is_multiple_of(2) {
            return Ok(None);
        }
        let (id, class) = candidates[0];
        let sum: u32 = species.iter().map(|species| u32::from(*species)).sum();
        Ok(Some(Trainer {
            name: format!("{} {id} {}", game.key, candidates.len()),
            class: format!("{class} {sum}"),
        }))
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
        let bundle = throw.bundle.map(|bundle| bundle.lock().unwrap());
        let (month, hour) = throw.clock.unwrap_or(LOCAL);
        let month = if throw.gen == 5 { month } else { LOCAL.0 };
        let odds = json!({"balls": balls, "args": [
            throw.gen, throw.game, foe.species, foe.level.filter(|level| *level > 0).unwrap_or(1), foe.hp,
            foe.hp_max.unwrap_or(0), throw.status, throw.owned, throw.turns, foe.form,
            throw.lead.map(|lead| json!([lead.species, lead.level])),
            bundle.and_then(|bundle| bundle.get("cave").cloned()), [hour, month],
        ]});
        Ok(odds.as_object().cloned())
    }

    fn log(&mut self, message: &str) {
        self.logs.push(message.into());
    }
}

fn shown(mon: &Mon) -> Value {
    let flag = |on: bool| on.then_some(true);
    json!({
        "species": mon.species, "hpCur": mon.hp, "hpMax": mon.hp_max, "level": mon.level,
        "moves": mon.moves, "pp": mon.pp, "ability": mon.ability,
        "nature": mon.nature, "ivs": mon.genes.map(|genes| genes.to_json()),
        "evs": mon.evs.map(|evs| evs.to_json()), "pid": mon.pid, "ot": mon.trainer,
        "shiny": mon.shiny, "status": mon.status,
        "abilityId": mon.ability_id, "ppMaxMoves": mon.pp_max, "stages": mon.stages,
        "active": flag(mon.active), "announced": mon.announced,
    })
}

fn fields(value: &Value) -> usize {
    match value {
        Value::Array(list) => list.iter().map(fields).sum(),
        Value::Object(map) => map.values().map(fields).sum(),
        _ => 1,
    }
}

fn first_gap(path: &str, wanted: &Value, found: &Value) -> Option<String> {
    let gap = || format!("{path} : voulu {wanted}, trouvé {found}");
    match (wanted, found) {
        (Value::Object(a), Value::Object(b)) => {
            if a.len() != b.len() || !a.keys().all(|key| b.contains_key(key)) {
                let keys = |map: &serde_json::Map<String, Value>| {
                    map.keys().cloned().collect::<Vec<_>>().join(",")
                };
                return Some(format!("{path} : clés {} contre {}", keys(a), keys(b)));
            }
            a.iter()
                .find_map(|(key, value)| first_gap(&format!("{path}.{key}"), value, &b[key]))
        }
        (Value::Array(a), Value::Array(b)) if a.len() == b.len() => {
            let mut pairs = a.iter().zip(b).enumerate();
            pairs.find_map(|(i, (a, b))| first_gap(&format!("{path}[{i}]"), a, b))
        }
        _ => (wanted != found).then(gap),
    }
}

fn hidden_errors(logs: &Value) -> Value {
    let kept = |text: &Value| {
        let text = text.as_str().unwrap();
        let named = ["[Capture]", "[Dresseur]", "Erreur rendu"];
        let named = named.into_iter().find(|start| text.starts_with(start));
        Value::from(named.unwrap_or(text))
    };
    logs.as_array().unwrap().iter().map(kept).collect()
}

struct Replay {
    state: State,
    watch: Watch,
    host: Echo,
    ram: Vec<u8>,
    types: TypeOverrides,
}

impl Replay {
    fn seen(&mut self, snapshot: &Snapshot, now: f64) -> Value {
        let (reader, party) = self.watch.player().unwrap();
        assert_eq!(party, snapshot.party_at);
        let mons = |mons: &[Mon]| mons.iter().map(shown).collect::<Value>();
        let place = reader.location(&self.ram, party);
        json!([
            party,
            mons(&snapshot.party),
            mons(&snapshot.foes),
            snapshot.in_battle,
            reader.is_wild(&self.ram, &snapshot.foes, party),
            place.map(|at| json!({"zone": at.zone, "x": at.x, "y": at.y})),
            reader.player_gender(&self.ram, party),
            reader.balls(&self.ram, party),
            reader.owned(&self.ram, party),
            reader.trainer_candidates(&self.ram),
            reader.clock(&self.ram, now),
        ])
    }

    fn act(&mut self, name: &str, on: bool) -> Value {
        let Some((reader, party)) = self.state.watch.player() else {
            return Value::Null;
        };
        let told = |done: Result<(), pklab_live::nds::Failure>| match done {
            Ok(()) => json!([true, null]),
            Err(failure) => json!([false, failure.to_string()]),
        };
        let cheat = match name {
            "exp" => {
                let done = reader.exp_all(&mut self.ram, on, Some(party));
                return done.map_or("illisible".into(), Value::from);
            }
            "heal" => return told(reader.heal_party(&mut self.ram, party)),
            "master_ball" => Cheat::MasterBall,
            "rare_candy" => Cheat::RareCandy,
            "money" => Cheat::Money,
            "repel" => Cheat::Repel,
            other => panic!("{other}"),
        };
        told(reader.cheat(&mut self.ram, party, cheat))
    }
}

struct Images(HashMap<String, Vec<u8>>);

impl Images {
    fn get(&mut self, path: &str) -> Vec<u8> {
        let read = || std::fs::read(path).unwrap();
        self.0.entry(path.into()).or_insert_with(read).clone()
    }
}

fn unhex(text: &str) -> Vec<u8> {
    let digit = |i: usize| u8::from_str_radix(&text[2 * i..2 * i + 2], 16).unwrap();
    (0..text.len() / 2).map(digit).collect()
}

fn check(name: &str, case: &Value, banks: &Value, images: &mut Images, count: &mut [usize; 3]) {
    let folder = tempfile::tempdir().unwrap();
    let texts = case["texts"].as_str().map(|kind| {
        let banks = banks[kind].as_array().unwrap().iter();
        let banks: Vec<Vec<u8>> = banks.map(|bank| unhex(bank.as_str().unwrap())).collect();
        Texts::read(&banks)
    });
    let types = case["types"].as_object().unwrap().iter();
    let types = types.map(|(id, pair)| {
        let second = pair[1].as_u64().map(|kind| kind as u8);
        let first = pair[0].as_u64().unwrap() as u8;
        (id.parse().unwrap(), (first, second))
    });
    let mut replay = Replay {
        state: State::new(Tracker::new(folder.path())),
        watch: Watch::default(),
        host: Echo {
            logs: vec![],
            texts: Arc::new(texts.unwrap_or_default()),
        },
        ram: case["image"]
            .as_str()
            .map_or(vec![0; SIZE], |path| images.get(path)),
        types: types.collect(),
    };
    let modern = case["modern"] == true;
    let threshold = case["shiny"].as_u64().unwrap() as u32;
    let rom = "C:\\jeux\\un.nds";
    let mut wanted = case["wanted"].as_array().unwrap().iter();
    for (i, step) in case["steps"].as_array().unwrap().iter().enumerate() {
        let place = format!("{name}, étape {i}");
        match step[0].as_str().unwrap() {
            "w" => {
                for write in step[1].as_array().unwrap() {
                    let at = write[0].as_u64().unwrap() as usize;
                    let data = unhex(write[1].as_str().unwrap());
                    replay.ram[at..at + data.len()].copy_from_slice(&data);
                }
            }
            "image" => replay.ram = images.get(step[1].as_str().unwrap()),
            "forget" => {
                replay.state.forget();
                replay.watch = Watch::default();
            }
            "act" => {
                let found = replay.act(step[1].as_str().unwrap(), step[2] == true);
                let mut sum = flate2::Crc::new();
                sum.update(&replay.ram);
                let found = json!([found, sum.sum()]);
                assert_eq!(&found, wanted.next().unwrap(), "{place} : {step}");
                count[2] += 1;
            }
            _ => {
                let now = step[1].as_f64().unwrap();
                let settings = Settings {
                    rom: Some(rom),
                    rom_card: None,
                    chart: if modern {
                        Chart::Modern
                    } else {
                        Chart::Classic
                    },
                    shiny_threshold: threshold,
                    types: &replay.types,
                    season: case["season"].as_u64().map(|season| season as u8),
                    ratio: None,
                };
                let before = replay.state.output().map(<[u8]>::to_vec);
                replay.host.logs.clear();
                replay
                    .state
                    .nds(&replay.ram, &settings, &mut replay.host, now);
                let logs = json!(replay.host.logs);
                let output = replay.state.output().map(<[u8]>::to_vec);
                let output = output.filter(|output| before.as_ref() != Some(output));
                let output =
                    output.map(|output| without_keys(std::str::from_utf8(&output).unwrap()));
                let at = replay.state.place();
                let at = at.map(|at| json!([at.x, at.y, at.group, at.map]));
                let mut quiet = Echo {
                    logs: vec![],
                    texts: Arc::clone(&replay.host.texts),
                };
                let snapshot = replay.watch.tick(&replay.ram, threshold, &mut quiet, now);
                let seen = snapshot.map(|snapshot| replay.seen(&snapshot, now));
                let game = replay.state.watch.game().map(|game| game.key);
                let row = wanted.next().unwrap();
                let read = |text: &Value| -> Value {
                    text.as_str()
                        .map_or(Value::Null, |text| serde_json::from_str(text).unwrap())
                };
                let decoded = json!(output);
                let gaps = [
                    first_gap("brut", &row[3], &json!(seen)),
                    first_gap("json", &read(&row[0]), &read(&decoded)),
                    first_gap("texte", &row[0], &decoded),
                    first_gap("journal", &hidden_errors(&row[1]), &hidden_errors(&logs)),
                    first_gap("place", &row[2], &json!(at)),
                    first_gap("jeu", &row[4], &json!(game)),
                ];
                if let Some(gap) = gaps.into_iter().flatten().next() {
                    panic!("{place}, {} à {now} : {gap}", case["key"]);
                }
                count[0] += 1;
                count[1] += fields(&row[3]) + fields(&read(&row[0])) + 2;
            }
        }
    }
    let last = wanted.next().unwrap();
    let found = json!([
        replay.state.tracker.battles_of(rom).unwrap(),
        replay.state.tracker.get(rom).unwrap()
    ]);
    assert_eq!(first_gap("suivi", last, &found), None, "{name}");
    assert_eq!(
        serde_json::to_string(last).unwrap(),
        serde_json::to_string(&found).unwrap(),
        "{name}"
    );
    assert!(wanted.next().is_none());
}

fn read(raw: &[u8]) -> Value {
    let mut text = String::new();
    let mut raw = flate2::read::GzDecoder::new(raw);
    raw.read_to_string(&mut text).unwrap();
    serde_json::from_str(&text).unwrap()
}

fn replay(name: &str, raw: &[u8]) -> [usize; 3] {
    let cases = read(raw);
    let mut images = Images(HashMap::new());
    let mut count = [0; 3];
    for (i, case) in cases["cases"].as_array().unwrap().iter().enumerate() {
        let name = format!("{name}, cas {i}");
        check(&name, case, &cases["banks"], &mut images, &mut count);
    }
    println!(
        "{name} : {} lectures, {} champs, {} écritures",
        count[0], count[1], count[2]
    );
    count
}

fn without_keys(text: &str) -> String {
    let key = regex::Regex::new(r#", ?"key": ?"[0-9a-f]{16}""#).unwrap();
    key.replace_all(text, "").into_owned()
}

#[test]
fn a_played_game_is_read_like_python() {
    let count = replay("live_nds", include_bytes!("data/live_nds.json.gz"));
    assert!(count.iter().all(|count| *count > 10), "{count:?}");
}

#[test]
fn a_campaign_is_read_like_python() {
    let Ok(paths) = std::env::var("PKLAB_LIVE_NDS") else {
        return;
    };
    for path in paths.split(';') {
        replay(path, &std::fs::read(path).unwrap());
    }
}
