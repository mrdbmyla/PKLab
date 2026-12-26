use pklab_live::ctr::{Game, Memory, Reader, Snapshot, Span};
use pklab_live::engine::{Chart, TypeOverrides};
use pklab_live::json::dumps;
use pklab_live::live::{CtrAct, Host, Odds, Place, Settings, State, Throw};
use pklab_live::maps::SharedBundle;
use pklab_live::mon::{Mon, Sex};
use pklab_live::nds::Cheat;
use pklab_live::tracker::Tracker;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::Read;
use std::sync::{Arc, Mutex};

const LOCAL: (u8, u8) = (7, 13);

#[derive(Default)]
struct Echo(Vec<String>);

fn sex(mon: &Mon) -> Option<&'static str> {
    mon.sex.map(|sex| match sex {
        Sex::Male => "M",
        Sex::Female => "F",
    })
}

impl Host for Echo {
    fn gen2_map(&mut self, _: &str, _: Place, _: u8) -> Result<Option<SharedBundle>, String> {
        unreachable!()
    }

    fn gen3_map(&mut self, _: &str, _: Place) -> Result<Option<SharedBundle>, String> {
        unreachable!()
    }

    fn ctr_map(
        &mut self,
        game: &'static Game,
        zone: u16,
        shift: Option<u8>,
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
        let shift = shift.map_or("None".into(), |shift| shift.to_string());
        let out = json!({
            "name": format!("{}:{zone}:{shift}", game.key), "displayName": shown,
            "width": (zone % 2 == 1).then_some(25.5), "height": 15.0, "soulArea": zone,
            "cave": zone.is_multiple_of(4),
        });
        Ok(Some(Arc::new(Mutex::new(out.as_object().unwrap().clone()))))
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
        let hour = pklab_live::ctr::maps::game_hour(throw.game, LOCAL.1, throw.shift);
        let odds = json!({"balls": balls, "args": [
            throw.gen, throw.game, foe.species, foe.level, foe.hp, foe.hp_max, throw.status,
            throw.owned, throw.turns, foe.form, sex(foe),
            throw.lead.map(|lead| json!([lead.species, lead.level, sex(lead)])),
            bundle.and_then(|bundle| bundle.get("cave").cloned()), [hour, LOCAL.0],
        ]});
        Ok(odds.as_object().cloned())
    }

    fn log(&mut self, message: &str) {
        self.0.push(message.into());
    }
}

fn shown(mon: &Mon) -> Value {
    json!({
        "species": mon.species, "form": mon.form, "hpCur": mon.hp, "hpMax": mon.hp_max,
        "level": mon.level, "moves": mon.moves, "pp": mon.pp, "ability": mon.ability,
        "nature": mon.nature, "ivs": mon.genes.map(|genes| genes.to_json()),
        "evs": mon.evs.map(|evs| evs.to_json()), "hpFixedPower": mon.fixed_hidden_power,
        "pid": mon.pid, "ot": mon.trainer, "shiny": mon.shiny, "status": mon.status,
        "gender": sex(mon), "stages": mon.stages, "active": mon.active.then_some(true),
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
        let named = ["[Capture]", "Erreur rendu"];
        let named = named.into_iter().find(|start| text.starts_with(start));
        Value::from(named.unwrap_or(text))
    };
    logs.as_array().unwrap().iter().map(kept).collect()
}

fn with_common_order(value: &mut Value) {
    match value {
        Value::Array(list) => list.iter_mut().for_each(with_common_order),
        Value::Object(map) => {
            if let Some(Value::Object(ivs)) = map.get_mut("ivs") {
                let names = ["hp", "atk", "def", "spa", "spd", "spe"];
                *ivs = names
                    .map(|name| (name.into(), ivs[name].clone()))
                    .into_iter()
                    .collect();
            }
            map.values_mut().for_each(with_common_order);
        }
        _ => {}
    }
}

type Segments = Vec<(u32, Vec<u8>)>;

#[derive(Default)]
struct Ram {
    segments: Segments,
    denied: Vec<(u32, u32)>,
    locked: Vec<(u32, u32)>,
    mute: Vec<(u32, u32)>,
    title: Option<u64>,
    batches: usize,
    bytes: usize,
}

fn covered(at: u32, size: usize, spans: &[(u32, u32)]) -> bool {
    let end = at + size as u32;
    spans.iter().any(|(from, to)| *from < end && at < *to)
}

impl Ram {
    fn find(&mut self, at: u32, size: usize) -> Option<&mut [u8]> {
        self.segments.iter_mut().find_map(|(start, data)| {
            let from = at.checked_sub(*start)? as usize;
            data.get_mut(from..from + size)
        })
    }

    fn crc(&self) -> u32 {
        let mut sum = flate2::Crc::new();
        for (_, data) in &self.segments {
            sum.update(data);
        }
        sum.sum()
    }
}

impl Memory for Ram {
    fn read(&mut self, spans: &[Span]) -> Vec<Option<Vec<u8>>> {
        self.batches += 1;
        let read = |(at, size): &Span| {
            self.bytes += size;
            if covered(*at, *size, &self.denied) {
                return None;
            }
            self.find(*at, *size).map(|data| data.to_vec())
        };
        spans.iter().map(read).collect()
    }

    fn write(&mut self, at: u32, raw: &[u8]) -> bool {
        if covered(at, raw.len(), &self.locked) {
            return false;
        }
        let mute = covered(at, raw.len(), &self.mute);
        let Some(data) = self.find(at, raw.len()) else {
            return false;
        };
        if !mute {
            data.copy_from_slice(raw);
        }
        true
    }
}

#[derive(Default)]
struct Images(HashMap<String, (u64, Segments)>);

impl Images {
    fn get(&mut self, path: &str) -> Segments {
        let read = || {
            let raw = std::fs::read(path).unwrap();
            let word = |at: usize| u32::from_le_bytes(raw[at..at + 4].try_into().unwrap());
            assert_eq!(&raw[..4], b"PKCT");
            let count = word(12) as usize;
            let mut at = 16 + 8 * count;
            let segments = (0..count).map(|i| {
                let size = word(20 + 8 * i) as usize;
                at += size;
                (word(16 + 8 * i), raw[at - size..at].to_vec())
            });
            (u64::from(word(4)), segments.collect())
        };
        let found = self.0.entry(path.into()).or_insert_with(read);
        found.1.clone()
    }
}

struct Replay {
    state: State,
    watch: Reader,
    ram: Ram,
    types: TypeOverrides,
}

impl Replay {
    fn seen(&mut self, snapshot: &Snapshot) -> Value {
        let mons = |mons: &[Mon]| mons.iter().map(shown).collect::<Value>();
        let held = self.watch.held(&mut self.ram);
        json!([
            mons(&snapshot.party),
            mons(&snapshot.foes),
            snapshot.wild,
            snapshot.zone,
            held.balls,
            held.owned,
            held.shift,
        ])
    }

    fn act(&mut self, name: &str, now: f64) -> Value {
        let act = match name {
            "exp?" => return json!(self.state.ctr.exp_all(&mut self.ram)),
            "keep" => {
                if self.state.ctr.game().is_none() {
                    return Value::Null;
                }
                return self.state.ctr.keep_exp_all(&mut self.ram).into();
            }
            "heal" => CtrAct::Heal,
            "exp_share" => CtrAct::ToggleExpAll,
            "master_ball" => CtrAct::Give(Cheat::MasterBall),
            "rare_candy" => CtrAct::Give(Cheat::RareCandy),
            "money" => CtrAct::Give(Cheat::Money),
            "repel" => CtrAct::Give(Cheat::Repel),
            other => panic!("{other}"),
        };
        match self.state.ctr_act(&mut self.ram, act, now) {
            Ok(_) => json!([true, null]),
            Err(failure) => json!([false, failure.to_string()]),
        }
    }
}

fn unhex(text: &str) -> Vec<u8> {
    let digit = |i: usize| u8::from_str_radix(&text[2 * i..2 * i + 2], 16).unwrap();
    (0..text.len() / 2).map(digit).collect()
}

fn spans(value: &Value) -> Vec<(u32, u32)> {
    let number = |value: &Value| value.as_u64().unwrap() as u32;
    let spans = value.as_array().unwrap().iter();
    spans
        .map(|span| (number(&span[0]), number(&span[1])))
        .collect()
}

fn check(name: &str, case: &Value, images: &mut Images, count: &mut [usize; 5]) {
    let folder = tempfile::tempdir().unwrap();
    let types = case["types"].as_object().unwrap().iter();
    let types = types.map(|(id, pair)| {
        let second = pair[1].as_u64().map(|kind| kind as u8);
        let first = pair[0].as_u64().unwrap() as u8;
        (id.parse().unwrap(), (first, second))
    });
    let empty = spans(&case["segments"]).into_iter();
    let mut replay = Replay {
        state: State::new(Tracker::new(folder.path())),
        watch: Reader::default(),
        ram: Ram {
            segments: match case["image"].as_str() {
                Some(path) => images.get(path),
                None => empty
                    .map(|(at, size)| (at, vec![0; size as usize]))
                    .collect(),
            },
            ..Ram::default()
        },
        types: types.collect(),
    };
    let rom = "C:\\jeux\\un.3ds";
    let mut host = Echo::default();
    let mut wanted = case["wanted"].as_array().unwrap().iter();
    let mut now = 0.0;
    for (i, step) in case["steps"].as_array().unwrap().iter().enumerate() {
        let place = format!("{name}, étape {i}");
        match step[0].as_str().unwrap() {
            "w" => {
                for write in step[1].as_array().unwrap() {
                    let data = unhex(write[1].as_str().unwrap());
                    let at = write[0].as_u64().unwrap() as u32;
                    let found = replay.ram.find(at, data.len()).unwrap();
                    found.copy_from_slice(&data);
                }
            }
            "image" => replay.ram.segments = images.get(step[1].as_str().unwrap()),
            "title" => replay.ram.title = step[1].as_u64(),
            "denied" => replay.ram.denied = spans(&step[1]),
            "locked" => replay.ram.locked = spans(&step[1]),
            "mute" => replay.ram.mute = spans(&step[1]),
            "forget" => {
                replay.state.forget();
                replay.watch = Reader::default();
            }
            "act" => {
                let found = replay.act(step[1].as_str().unwrap(), now);
                let found = json!([found, replay.ram.crc()]);
                assert_eq!(&found, wanted.next().unwrap(), "{place} : {step}");
                count[2] += 1;
            }
            _ => {
                now = step[1].as_f64().unwrap();
                let settings = Settings {
                    rom: Some(rom),
                    rom_card: None,
                    chart: Chart::Classic,
                    shiny_threshold: 8,
                    types: &replay.types,
                    season: None,
                    ratio: None,
                };
                let before = replay.state.output().map(<[u8]>::to_vec);
                host.0.clear();
                let title = replay.ram.title;
                (replay.ram.batches, replay.ram.bytes) = (0, 0);
                replay
                    .state
                    .ctr(&mut replay.ram, title, &settings, &mut host, now);
                count[3] = count[3].max(replay.ram.batches);
                count[4] = count[4].max(replay.ram.bytes);
                let logs = json!(host.0);
                let output = replay.state.output().map(<[u8]>::to_vec);
                let output = output.filter(|output| before.as_ref() != Some(output));
                let output =
                    output.map(|output| without_keys(std::str::from_utf8(&output).unwrap()));
                let at = replay.state.place();
                let at = at.map(|at| json!([at.x, at.y, at.group, at.map]));
                let watched = replay.watch.watch(title, now).is_some();
                let snapshot = watched.then(|| replay.watch.snapshot(&mut replay.ram, now));
                let seen = snapshot.flatten().map(|snapshot| replay.seen(&snapshot));
                let game = replay.state.ctr.game().map(|game| game.key);
                let row = wanted.next().unwrap();
                let read = |text: &Value| -> Value {
                    text.as_str()
                        .map_or(Value::Null, |text| serde_json::from_str(text).unwrap())
                };
                let decoded = json!(output);
                let mut text = read(&row[0]);
                with_common_order(&mut text);
                let text = row[0].as_str().map(|_| dumps(&text));
                let text = json!(text.map(|text| String::from_utf8(text).unwrap()));
                let gaps = [
                    first_gap("brut", &row[3], &json!(seen)),
                    first_gap("json", &read(&row[0]), &read(&decoded)),
                    first_gap("texte", &text, &decoded),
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
    let mut last = wanted.next().unwrap().clone();
    with_common_order(&mut last);
    let found = json!([
        replay.state.tracker.battles_of(rom).unwrap(),
        replay.state.tracker.get(rom).unwrap()
    ]);
    assert_eq!(first_gap("suivi", &last, &found), None, "{name}");
    assert_eq!(
        serde_json::to_string(&last).unwrap(),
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

fn replay(name: &str, raw: &[u8]) -> [usize; 5] {
    let cases = read(raw);
    let mut images = Images::default();
    let mut count = [0; 5];
    for (i, case) in cases["cases"].as_array().unwrap().iter().enumerate() {
        check(&format!("{name}, cas {i}"), case, &mut images, &mut count);
    }
    let [reads, fields, acts, batches, bytes] = count;
    println!("{name} : {reads} lectures, {fields} champs, {acts} actes, au plus {batches} lots et {bytes} octets");
    count
}

fn without_keys(text: &str) -> String {
    let key = regex::Regex::new(r#", ?"key": ?"[0-9a-f]{16}""#).unwrap();
    key.replace_all(text, "").into_owned()
}

#[test]
fn a_played_game_is_read_like_python() {
    let count = replay("live_ctr", include_bytes!("data/live_ctr.json.gz"));
    assert!(count.iter().all(|count| *count > 10), "{count:?}");
}

#[test]
fn a_campaign_is_read_like_python() {
    let Ok(paths) = std::env::var("PKLAB_LIVE_CTR") else {
        return;
    };
    for path in paths.split(';') {
        replay(path, &std::fs::read(path).unwrap());
    }
}
