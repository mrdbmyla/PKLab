use pklab_live::ctr::maps::{game_hour, is_night, MapGame, Maps};
use pklab_live::json::dumps;
use serde_json::{json, Map, Value};
use sha1::{Digest, Sha1};
use std::fs;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

fn digest(raw: &[u8]) -> String {
    let sum = Sha1::digest(raw);
    sum.iter()
        .take(6)
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn root() -> PathBuf {
    std::env::var("PKLAB_ROOT").map_or_else(
        |_| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.."),
        PathBuf::from,
    )
}

fn decoded(path: &Path) -> Value {
    let decoder = png::Decoder::new(fs::File::open(path).unwrap());
    let mut reader = decoder.read_info().unwrap();
    let mut pixels = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut pixels).unwrap();
    assert_eq!(info.color_type, png::ColorType::Rgba);
    json!([info.width, info.height, digest(&pixels)])
}

fn patch(path: &Path, spots: &[(u64, u8)]) -> Vec<(u64, u8)> {
    let mut file = fs::File::options()
        .read(true)
        .write(true)
        .open(path)
        .unwrap();
    let mut old = vec![];
    for (at, value) in spots {
        let mut byte = [0];
        file.seek(SeekFrom::Start(*at)).unwrap();
        file.read_exact(&mut byte).unwrap();
        old.push((*at, byte[0]));
        file.seek(SeekFrom::Start(*at)).unwrap();
        file.write_all(&[*value]).unwrap();
    }
    old.reverse();
    old
}

fn check(case: &Value, count: &mut [usize; 3], gaps: &mut Vec<String>) {
    let key = case["key"].as_str().unwrap();
    let path = root().join(case["path"].as_str().unwrap());
    if !path.exists() {
        return;
    }
    let wounds = case["wounds"].as_array().unwrap().iter();
    let wounds: Vec<(u64, u8)> = wounds
        .map(|spot| (spot[0].as_u64().unwrap(), spot[1].as_u64().unwrap() as u8))
        .collect();
    let old = patch_if(&path, &wounds);
    let folder = tempfile::tempdir().unwrap();
    let maps = Maps::new(folder.path());
    let game = MapGame::of(key).unwrap();
    let start = std::time::Instant::now();
    let _ = maps.bundle(game, &path, 0, false);
    let loaded = start.elapsed();
    let shown = |zone: u16, night: bool| match maps.bundle(game, &path, zone, night) {
        Err(error) => (json!("erreur"), error.into()),
        Ok(None) => (Value::Null, Value::Null),
        Ok(Some(bundle)) => {
            let bundle = Value::Object(bundle.lock().unwrap().clone());
            (digest(&dumps(&bundle)).into(), bundle)
        }
    };
    for row in case["rows"].as_array().unwrap() {
        let zone = row[0].as_u64().unwrap() as u16;
        for (i, night) in [(1, false), (2, true)] {
            let (found, bundle) = shown(zone, night);
            count[0] += 1;
            count[1] += usize::from(!bundle["encounters"].is_null());
            if found != row[i] {
                let place = format!("{key} {} zone {zone} nuit {night}", path.display());
                gaps.push(format!("{place} : {} contre {found} {bundle}", row[i]));
            }
        }
    }
    if case["count"].is_null() {
        count[0] += 1;
        if !maps.bundle(game, &path, 0, false).is_err() {
            gaps.push(format!("{key} {} aurait dû échouer", path.display()));
        }
    }
    let drawn = fs::read_dir(folder.path().join("map_cache/ctr"));
    let drawn = drawn.into_iter().flatten().map(|file| {
        let path = file.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        (name.replace("_1.png", ""), decoded(&path))
    });
    let drawn: Map<String, Value> = drawn.collect();
    count[2] += drawn.len();
    let wanted = case["pictures"].as_object().unwrap();
    if drawn != *wanted {
        gaps.push(format!(
            "{key} {} images {wanted:?} contre {drawn:?}",
            path.display()
        ));
    }
    if wounds.is_empty() {
        let every = start.elapsed() / (2 * case["rows"].as_array().unwrap().len() as u32).max(1);
        println!("{key} : chargement {loaded:?}, {every:?} par zone");
    }
    patch_if(&path, &old);
}

fn patch_if(path: &Path, spots: &[(u64, u8)]) -> Vec<(u64, u8)> {
    if spots.is_empty() {
        return vec![];
    }
    patch(path, spots)
}

fn replay(raw: &[u8]) {
    let mut text = String::new();
    let mut raw = flate2::read::GzDecoder::new(raw);
    raw.read_to_string(&mut text).unwrap();
    let cases: Value = serde_json::from_str(&text).unwrap();
    for (key, rows) in cases["hours"].as_object().unwrap() {
        for row in rows.as_array().unwrap() {
            let number = |i: usize| row[i].as_u64().map(|value| value as u8);
            let hour = game_hour(key, number(1).unwrap(), number(0));
            assert_eq!(
                json!([hour, is_night(hour)]),
                json!([row[2], row[3]]),
                "{key} {row}"
            );
        }
    }
    let (mut count, mut gaps) = ([0; 3], vec![]);
    for (i, case) in cases["cases"].as_array().unwrap().iter().enumerate() {
        let before = gaps.len();
        check(case, &mut count, &mut gaps);
        if gaps.len() > before {
            println!("cas {i} : {} écarts, {}", gaps.len() - before, gaps[before]);
        }
    }
    let [zones, encounters, pictures] = count;
    println!(
        "{zones} zones, {encounters} avec rencontres, {pictures} cartes, {} écarts",
        gaps.len()
    );
    gaps.truncate(12);
    assert!(gaps.is_empty(), "\n{}", gaps.join("\n"));
}

#[test]
fn the_maps_of_the_real_games_are_those_of_python() {
    replay(include_bytes!("data/live_ctr_maps.json.gz"));
}

#[test]
fn a_campaign_reads_the_maps_of_python() {
    let Ok(paths) = std::env::var("PKLAB_LIVE_CTR_MAPS") else {
        return;
    };
    for path in paths.split(';') {
        replay(&fs::read(path).unwrap());
    }
}
