use pklab_live::gen3::maps::Log;
use pklab_live::maps::Worker;
use pklab_live::nds::{maps4, maps5, water::Water};
use serde_json::{json, Map, Value};
use sha1::{Digest, Sha1};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

const HOURS: [u8; 5] = [3, 8, 12, 18, 23];

fn sha(raw: &[u8]) -> String {
    let digest = Sha1::digest(raw);
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn root() -> PathBuf {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let known = std::env::var("PKLAB_ROOT").map(PathBuf::from);
    known.unwrap_or_else(|_| here.ancestors().nth(3).unwrap().into())
}

fn copy(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap().flatten() {
        let target = to.join(entry.file_name());
        if entry.file_name() == "images" {
            continue;
        }
        if entry.path().is_dir() {
            copy(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}

fn picture(path: &Path) -> Value {
    let file = std::io::BufReader::new(std::fs::File::open(path).unwrap());
    let mut reader = png::Decoder::new(file).read_info().unwrap();
    let mut raw = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut raw).unwrap();
    assert_eq!(info.color_type, png::ColorType::Rgb);
    json!([info.width, info.height, sha(&raw)])
}

fn log_shape(text: &str) -> String {
    let cut = text.contains("plan indisponible");
    let start = text.split(" : ").next().filter(|_| cut);
    start.unwrap_or(text).into()
}

fn water(rom: &Path) -> Value {
    let water = Water::read(&std::fs::read(rom).unwrap()).unwrap();
    let mut out = String::new();
    for zone in 0..620_u16 {
        for i in 0..300_u32 {
            let x = (37 * i + 13 * u32::from(zone)) % 1100;
            let y = (91 * i + 7 * u32::from(zone)) % 1100;
            let wet = water.is_water(zone, x as u16, y as u16);
            out.push(if wet { '1' } else { '0' });
        }
    }
    let wet = out.matches('1').count();
    json!([sha(out.as_bytes()), wet])
}

fn first_gap(path: &str, wanted: &Value, found: &Value) -> Option<String> {
    let short = |value: &Value| value.to_string().chars().take(500).collect::<String>();
    match (wanted, found) {
        (Value::Object(a), Value::Object(b)) if a.keys().eq(b.keys()) => a
            .iter()
            .find_map(|(key, value)| first_gap(&format!("{path}.{key}"), value, &b[key])),
        (Value::Array(a), Value::Array(b)) if a.len() == b.len() => {
            let mut pairs = a.iter().zip(b).enumerate();
            pairs.find_map(|(i, (a, b))| first_gap(&format!("{path}[{i}]"), a, b))
        }
        _ => (wanted != found).then(|| {
            let (wanted, found) = (short(wanted), short(found));
            format!("{path}\n  Python {wanted}\n  Rust   {found}")
        }),
    }
}

fn told(wanted: &Value, found: &Value) -> Option<String> {
    let text = pklab_live::json::dumps(found);
    let Value::String(hash) = wanted else {
        let same = pklab_live::json::dumps(wanted) == text;
        let gap = first_gap("", wanted, found);
        return gap.or_else(|| (!same).then(|| "ordre des clés".into()));
    };
    let found = &sha(&text)[..12];
    (found != hash).then(|| format!("empreinte {hash} contre {found}"))
}

fn patterns(debug: &str) -> [Vec<String>; 2] {
    let (sent, choices) = debug.split_once("choices").unwrap();
    [sent, choices].map(|kind| {
        let texts = kind.split("Regex(\"(?i)^(?:").skip(1);
        let texts = texts.map(|text| text.split(")\\\\z\")").next().unwrap());
        texts.map(|text| text.replace('\\', "")).collect()
    })
}

fn fighters(maps: &maps5::Maps, game: &'static maps5::MapGame) -> Value {
    let all = |number: u32| (0..256).map(move |kind| (number % 840, kind));
    let one = (0..840).map(|number| (all(number).collect::<Vec<_>>(), vec![]));
    let many = (1..650_u16).map(|species| {
        let first = 7 * u32::from(species);
        ((first..first + 40).flat_map(all).collect(), vec![species])
    });
    let found = one.chain(many).map(|(candidates, species)| {
        let found = maps.trainer(game, &candidates, &species);
        json!(found.map(|found| [found.name, found.class]))
    });
    found.collect()
}

struct Bench {
    folder: tempfile::TempDir,
    logs: Arc<Mutex<Vec<String>>>,
    log: Log,
}

impl Bench {
    fn new() -> Self {
        let logs = Arc::new(Mutex::new(vec![]));
        let kept = Arc::clone(&logs);
        Self {
            folder: tempfile::tempdir().unwrap(),
            logs,
            log: Arc::new(move |text| kept.lock().unwrap().push(log_shape(text))),
        }
    }

    fn row(
        &self,
        bundle: Result<Option<pklab_live::maps::SharedBundle>, String>,
        wild: impl Fn(&Map<String, Value>) -> Value,
    ) -> Value {
        let (mut shown, mut hours) = (Value::Null, Value::Null);
        let bundle = match bundle {
            Err(_) => "erreur".into(),
            Ok(None) => Value::Null,
            Ok(Some(bundle)) => {
                let bundle = bundle.lock().unwrap().clone();
                if let Some(image) = bundle["image"].as_str() {
                    shown = picture(&self.folder.path().join(&image[1..]));
                }
                hours = wild(&bundle);
                Value::Object(bundle)
            }
        };
        let logs = std::mem::take(&mut *self.logs.lock().unwrap());
        json!([bundle, shown, hours, logs])
    }
}

fn check(case: &Value) -> (usize, usize, Vec<String>) {
    let root = root();
    let rom = root.join(case["rom"].as_str().unwrap());
    let cache = root.join("map_cache");
    if !rom.exists() || !cache.join("pokeplatinum").exists() {
        return (0, 0, vec![]);
    }
    let bench = Bench::new();
    let key = case["key"].as_str().unwrap();
    let asks = case["asks"].as_array().unwrap().iter();
    let asks = asks.map(|ask| (ask[0].as_u64().unwrap() as usize, ask[1].as_u64().unwrap()));
    let mut wrong = vec![];
    let mut found: Vec<Value> = vec![];
    if case["gen"] == 4 {
        for repo in ["pokediamond", "pokeplatinum", "pokeheartgold"] {
            copy(
                &cache.join(repo),
                &bench.folder.path().join("map_cache").join(repo),
            );
        }
        let game = maps4::MapGame::of(key).unwrap();
        let offline = Box::new(|_: &str| Err("hors ligne".to_string()));
        let maps = maps4::Maps::new(bench.folder.path(), offline);
        maps.set_rom(game, Some(rom.clone()));
        for (zone, _) in asks.clone() {
            let bundle = maps.bundle(game, zone, &[], &bench.log, None);
            found.push(bench.row(bundle, |bundle| {
                let wild = |hour| match maps.encounters(game, &bundle["gen4Raw"], hour) {
                    Ok(rows) => json!(rows),
                    Err(_) => "erreur".into(),
                };
                HOURS.map(wild).to_vec().into()
            }));
        }
    } else {
        let game = maps5::MapGame::of(key).unwrap();
        let maps = maps5::Maps::new(bench.folder.path());
        maps.set_rom(game, Some(rom.clone()));
        let waiting = |month| {
            let worker = Worker::default();
            let mut zones = asks
                .clone()
                .map(|(zone, _)| maps.bundle(game, zone, month, &[], &bench.log, Some(&worker)));
            zones.find_map(Result::unwrap).unwrap()
        };
        for (zone, month) in asks.clone() {
            let bundle = maps.bundle(game, zone, month as u8, &[], &bench.log, None);
            found.push(bench.row(bundle, |_| Value::Null));
        }
        if case["extra"] == true {
            let images = bench.folder.path().join("map_cache/gen5/images");
            std::fs::remove_dir_all(images).unwrap();
            let bundle = waiting(1);
            let first = bundle.lock().unwrap().clone();
            assert_eq!(
                (&first["pending"], &first["image"]),
                (&json!(true), &Value::Null)
            );
            while bundle.lock().unwrap().contains_key("pending") {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            assert!(bundle.lock().unwrap()["image"].is_string());
            assert_eq!(*waiting(1).lock().unwrap(), *bundle.lock().unwrap());
        }
        if case["extra"] == true {
            let texts = patterns(&format!("{:?}", maps.texts(game)));
            let gap = told(&case["texts"], &json!(texts));
            wrong.extend(gap.map(|gap| format!("{key} textes {gap}")));
            let gap = told(&case["trainers"], &fighters(&maps, game));
            wrong.extend(gap.map(|gap| format!("{key} dresseurs {gap}")));
        }
    }
    if case["extra"] == true {
        let gap = first_gap("eau", &case["water"], &water(&rom));
        wrong.extend(gap.map(|gap| format!("{key} {gap}")));
    }
    let images = found.iter().filter(|row| !row[1].is_null()).count();
    let wanted = case["wanted"].as_array().unwrap();
    for (((zone, _), wanted), found) in asks.zip(wanted).zip(&found) {
        let gap = told(wanted, found);
        wrong.extend(gap.map(|gap| format!("{} zone {zone} : {gap}", case["rom"])));
    }
    (found.len(), images, wrong)
}

fn replay(raw: &[u8]) -> (usize, usize) {
    let mut text = String::new();
    let mut raw = flate2::read::GzDecoder::new(raw);
    raw.read_to_string(&mut text).unwrap();
    let cases: Vec<Value> = serde_json::from_str(&text).unwrap();
    let next = Mutex::new(cases.iter());
    let found = Mutex::new((0, 0, vec![]));
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| loop {
                let Some(case) = next.lock().unwrap().next() else {
                    return;
                };
                let (zones, images, wrong) = check(case);
                let mut found = found.lock().unwrap();
                found.0 += zones;
                found.1 += images;
                found.2.extend(wrong);
            });
        }
    });
    let (zones, images, wrong) = found.into_inner().unwrap();
    println!(
        "{zones} zones, {images} images, {} differences",
        wrong.len()
    );
    let shown: Vec<_> = wrong.iter().take(12).cloned().collect();
    assert!(wrong.is_empty(), "{}", shown.join("\n"));
    (zones, images)
}

#[test]
fn the_maps_of_the_real_games_are_those_of_python() {
    replay(include_bytes!("data/live_nds_maps.json.gz"));
}

#[test]
fn a_campaign_draws_the_maps_of_python() {
    let Ok(path) = std::env::var("PKLAB_LIVE_NDS_MAPS") else {
        return;
    };
    let (zones, images) = replay(&std::fs::read(path).unwrap());
    assert!(zones > 0 && images > 0);
}
