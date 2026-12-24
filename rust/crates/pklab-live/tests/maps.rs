use flate2::read::GzDecoder;
use pklab_live::engine::species_name;
use pklab_live::gen2::maps::RomMaps;
use pklab_live::gen3::maps::{Fetch, Log, Maps};
use pklab_live::gen3::Game;
use serde_json::{json, Value};
use sha1::{Digest, Sha1};
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

const PRET: &str = "https://raw.githubusercontent.com/pret/";

fn unbase64(text: &str) -> Vec<u8> {
    let digit = |c: u8| match c {
        b'A'..=b'Z' => c - b'A',
        b'a'..=b'z' => c - b'a' + 26,
        b'0'..=b'9' => c - b'0' + 52,
        b'+' => 62,
        _ => 63,
    };
    let mut out = vec![];
    for group in text.as_bytes().chunks(4) {
        let used = group.iter().filter(|c| **c != b'=').count();
        let word = group
            .iter()
            .fold(0_u32, |word, c| word << 6 | u32::from(digit(*c) & 63));
        out.extend(&word.to_be_bytes()[1..used]);
    }
    out
}

fn same_text(a: &Value, b: &Value) -> bool {
    let texts = [a, b].map(Value::to_string);
    texts[0] == texts[1]
}

fn sha(raw: &[u8]) -> String {
    let digest = Sha1::digest(raw);
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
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
    let cut = if text.starts_with("Erreur rendu minimap") {
        "): "
    } else if text.starts_with("Rencontres de la ROM") {
        " : "
    } else {
        return text.into();
    };
    text.split(cut).next().unwrap().into()
}

fn listing(folder: &Path, base: &Path, out: &mut Vec<String>) {
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            listing(&path, base, out);
        } else {
            let name = path.strip_prefix(base).unwrap().to_string_lossy();
            out.push(name.replace('\\', "/"));
        }
    }
    out.sort();
}

fn copy(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap().flatten() {
        let target = to.join(entry.file_name());
        if entry.path().is_dir() {
            copy(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}

fn game(key: &str) -> Game {
    let games = [
        Game::Emerald,
        Game::FireRed,
        Game::LeafGreen,
        Game::Ruby,
        Game::Sapphire,
    ];
    games.into_iter().find(|game| game.key() == key).unwrap()
}

fn check3(case: &Value, wrong: &mut Vec<String>) -> (usize, usize) {
    let folder = tempfile::tempdir().unwrap();
    let cache = folder.path().join("map_cache");
    if let Some(source) = case["cache"].as_str() {
        copy(Path::new(source), &cache);
    }
    let remote: HashMap<String, Vec<u8>> = case["remote"]
        .as_object()
        .into_iter()
        .flatten()
        .map(|(path, raw)| (path.clone(), unbase64(raw.as_str().unwrap())))
        .collect();
    let fetch: Fetch = Box::new(move |url| {
        let path = url.strip_prefix(PRET).unwrap();
        remote.get(path).cloned().ok_or_else(|| path.to_string())
    });
    let maps = Maps::new(folder.path(), fetch);
    let mut rom = case["rompath"].as_str().map(PathBuf::from);
    let games = folder.path().join("jeux");
    if let Some(raw) = case["rom"].as_str() {
        std::fs::create_dir_all(&games).unwrap();
        std::fs::write(games.join("Jeu.GBA"), unbase64(raw)).unwrap();
        rom = Some(games.join("Jeu.GBA"));
    }
    let mut folders = vec![];
    if case["scan"] == true {
        rom = None;
        folders = vec![folder.path().join("absent"), games];
    }
    maps.set_rom(rom);
    let logs = Arc::new(Mutex::new(vec![]));
    let kept = Arc::clone(&logs);
    let log: Log = Arc::new(move |text| kept.lock().unwrap().push(log_shape(text)));
    let (mut total, mut images) = (0, 0);
    let asks = case["asks"].as_array().unwrap();
    for (ask, wanted) in asks.iter().zip(case["wanted"].as_array().unwrap()) {
        let place = [&ask[0], &ask[1]].map(|n| n.as_u64().unwrap() as u8);
        logs.lock().unwrap().clear();
        let found = maps.bundle(
            game(case["game"].as_str().unwrap()),
            place.into(),
            &folders,
            &log,
            None,
        );
        let mut shown = Value::Null;
        let bundle = match found {
            Ok(Some(bundle)) => {
                let bundle = bundle.lock().unwrap().clone();
                if let Some(image) = bundle["image"].as_str() {
                    shown = picture(&folder.path().join(&image[1..]));
                    images += 1;
                }
                Value::Object(bundle)
            }
            Ok(None) => Value::Null,
            Err(_) => "erreur".into(),
        };
        let found = json!([bundle, shown, *logs.lock().unwrap()]);
        total += 1;
        if !same_text(&found, wanted) {
            wrong.push(format!(
                "{} {ask}\n  Python {wanted}\n  Rust   {found}",
                case["game"]
            ));
        }
    }
    if let Some(wanted) = case["files"].as_array() {
        let mut found = vec![];
        listing(&cache, &cache, &mut found);
        let wanted: Vec<&str> = wanted.iter().map(|name| name.as_str().unwrap()).collect();
        let lost: Vec<_> = wanted
            .iter()
            .filter(|n| !found.iter().any(|f| f == *n))
            .collect();
        let extra: Vec<_> = found
            .iter()
            .filter(|n| !wanted.contains(&n.as_str()))
            .collect();
        if !lost.is_empty() || !extra.is_empty() {
            let game = &case["game"];
            wrong.push(format!(
                "cache {game}\n  absents {lost:?}\n  en trop {extra:?}"
            ));
        }
    }
    (total, images)
}

fn check2(case: &Value, wrong: &mut Vec<String>) -> usize {
    let mut rom = match case["rompath"].as_str() {
        Some(path) => std::fs::read(path).unwrap(),
        None => unbase64(case["rom"].as_str().unwrap()),
    };
    for flip in case["flips"].as_array().into_iter().flatten() {
        rom[flip[0].as_u64().unwrap() as usize] = flip[1].as_u64().unwrap() as u8;
    }
    let maps = RomMaps::new(&rom);
    let names = |number: u16| {
        let name = species_name(number);
        name.map_or_else(|| format!("#{number}"), String::from)
    };
    let zones = maps.zone_names().into_iter();
    let zones: Value = zones
        .map(|((group, map), name)| (format!("{group}:{map}"), name.into()))
        .collect::<serde_json::Map<_, _>>()
        .into();
    if zones != case["zones"] {
        wrong.push(format!(
            "zones 2G\n  Python {}\n  Rust   {zones}",
            case["zones"]
        ));
    }
    let asks = case["asks"].as_array().unwrap();
    for (ask, wanted) in asks.iter().zip(case["wanted"].as_array().unwrap()) {
        let [group, map, time] = [0, 1, 2].map(|i| ask[i].as_u64().unwrap() as u8);
        let bundle = maps.bundle(group, map, time, &names);
        let found = match wanted {
            Value::String(_) => sha(&pklab_live::json::dumps(&bundle)).into(),
            _ => bundle.clone(),
        };
        if !same_text(&found, wanted) {
            wrong.push(format!("2G {ask}\n  Python {wanted}\n  Rust   {bundle}"));
        }
    }
    asks.len()
}

#[test]
fn the_maps_are_those_of_python() {
    let raw = match std::env::var("PKLAB_LIVE_MAPS") {
        Ok(path) => std::fs::read(path).unwrap(),
        Err(_) => include_bytes!("data/live_maps.json.gz").to_vec(),
    };
    let mut text = String::new();
    GzDecoder::new(&raw[..]).read_to_string(&mut text).unwrap();
    let cases: Vec<Value> = serde_json::from_str(&text).unwrap();
    let (mut old, mut new, mut images, mut wrong) = (0, 0, 0, vec![]);
    for case in &cases {
        if case["gen"] == 2 {
            old += check2(case, &mut wrong);
        } else {
            let (total, drawn) = check3(case, &mut wrong);
            new += total;
            images += drawn;
        }
    }
    println!(
        "{} cas, {old} zones 2G, {new} zones 3G, {images} images, {} differences",
        cases.len(),
        wrong.len()
    );
    let shown: Vec<String> = wrong
        .iter()
        .take(6)
        .map(|row| row.chars().take(1500).collect())
        .collect();
    assert!(wrong.is_empty(), "{}", shown.join("\n"));
}
