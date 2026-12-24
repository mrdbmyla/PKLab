use pklab_live::gen3::maps::{Log, Maps};
use pklab_live::gen3::Game;
use pklab_live::maps::{fill, Drawn, SharedBundle, Worker};
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const PATIENCE: Duration = Duration::from_secs(5);

fn files(folder: &Path) -> Vec<PathBuf> {
    let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
    let nested = entries.map(|entry| entry.path()).map(|path| {
        if path.is_dir() {
            files(&path)
        } else {
            vec![path]
        }
    });
    nested.flatten().collect()
}

fn tiles() -> Vec<u8> {
    let mut out = vec![];
    let mut encoder = png::Encoder::new(&mut out, 8, 8);
    encoder.set_color(png::ColorType::Indexed);
    encoder.set_depth(png::BitDepth::Four);
    encoder.set_palette(vec![0; 48]);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&[0x11; 32]).unwrap();
    writer.finish().unwrap();
    out
}

fn remote(url: &str) -> Result<Vec<u8>, String> {
    let text = |value: Value| Ok(value.to_string().into_bytes());
    let (_, path) = url.split_once("/master/").unwrap();
    match path {
        "data/maps/map_groups.json" => text(json!({"group_order": ["g"], "g": ["Route1", "M"]})),
        "data/maps/M/map.json" => text(json!({"id": "M", "layout": "L"})),
        "data/layouts/layouts.json" => text(json!({"layouts": [{"id": "L", "width": 1,
            "height": 1, "primary_tileset": "gTileset_P", "secondary_tileset": "gTileset_P",
            "blockdata_filepath": "b.bin"}]})),
        "src/data/wild_encounters.json" => text(json!({"wild_encounter_groups": []})),
        "b.bin" => Ok(vec![0, 0]),
        "data/tilesets/primary/p/metatiles.bin" => Ok(vec![0; 16]),
        "data/tilesets/primary/p/tiles.png" => Ok(tiles()),
        _ if path.ends_with(".pal") => Ok(b"JASC-PAL\n0100\n2\n0 0 0\n9 8 7\n".to_vec()),
        _ => Err(format!("404 {path}")),
    }
}

fn quiet() -> Log {
    Arc::new(|_| {})
}

#[test]
fn an_interrupted_download_leaves_no_partial_cache_file() {
    let folder = tempfile::tempdir().unwrap();
    let cache = folder.path().join("map_cache");
    let target = cache.join("pokeemerald").join("map_groups.json");
    let payload = json!({"group_order": ["a", "b", "c"]})
        .to_string()
        .into_bytes();
    let (blocked, sent) = (target.clone(), payload.clone());
    let failing = Box::new(move |_: &str| {
        std::fs::create_dir_all(&blocked).unwrap();
        Ok(sent.clone())
    });
    assert!(Maps::new(folder.path(), failing)
        .cached("u", &target)
        .is_err());
    assert_eq!(files(&cache), Vec::<PathBuf>::new());
    std::fs::remove_dir(&target).unwrap();
    let sent = payload.clone();
    let maps = Maps::new(folder.path(), Box::new(move |_| Ok(sent.clone())));
    assert_eq!(maps.cached("u", &target).unwrap(), payload);
    assert_eq!(std::fs::read(&target).unwrap(), payload);
    assert_eq!(files(&cache).len(), 1);
}

#[test]
fn nothing_is_read_or_written_outside_the_cache() {
    let folder = tempfile::tempdir().unwrap();
    std::fs::write(folder.path().join("secret"), b"x").unwrap();
    let maps = Maps::new(folder.path(), Box::new(|_| Ok(vec![1])));
    let cache = folder.path().join("map_cache");
    for outside in [
        cache.join("..").join("secret"),
        cache.join("pokeemerald").join("..").join("..").join("new"),
        folder.path().join("map_cache2").join("new"),
    ] {
        assert!(maps.cached("u", &outside).is_err(), "{outside:?}");
    }
    assert_eq!(files(folder.path()).len(), 1);
}

#[test]
fn an_interrupted_metadata_write_does_not_poison_the_rendered_map() {
    let folder = tempfile::tempdir().unwrap();
    let images = folder.path().join("map_cache/pokeemerald/images");
    let blocked = images.join("M.json");
    let target = blocked.clone();
    let fetch = Box::new(move |url: &str| {
        if url.ends_with("b.bin") {
            std::fs::create_dir_all(&target).unwrap();
        }
        remote(url)
    });
    let maps = Maps::new(folder.path(), fetch);
    assert!(maps.image(Game::Emerald, "M", &quiet()).is_err());
    std::fs::remove_dir(&blocked).unwrap();
    let drawn = maps.image(Game::Emerald, "M", &quiet()).unwrap();
    assert_eq!((drawn.width, drawn.height), (1, 1));
    assert!(folder.path().join(&drawn.image[1..]).exists());
    let left = files(&images);
    assert!(left
        .iter()
        .all(|path| path.extension().is_some_and(|kind| kind != "tmp")));
    assert_eq!(left.len(), 2);
}

fn held(worker: &Worker) -> Sender<()> {
    let (open, gate) = channel::<()>();
    let (started, wait) = channel();
    worker.later(Box::new(move || {
        started.send(()).unwrap();
        let _ = gate.recv_timeout(PATIENCE);
    }));
    wait.recv_timeout(PATIENCE).unwrap();
    open
}

fn finished(bundle: &SharedBundle) -> Map<String, Value> {
    for _ in 0..1000 {
        let bundle = bundle.lock().unwrap().clone();
        if !bundle.contains_key("pending") {
            return bundle;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("toujours en attente");
}

fn bundle(value: Value) -> Map<String, Value> {
    value.as_object().unwrap().clone()
}

fn drawn() -> Result<Option<Drawn>, String> {
    Ok(Some(Drawn {
        image: "/a.png".into(),
        width: 4,
        height: 5,
        origin: None,
    }))
}

fn unexpected(error: String) {
    panic!("{error}");
}

#[test]
fn a_slow_drawing_is_left_to_the_worker_with_the_zone_already_named() {
    let worker = Worker::default();
    let gate = held(&worker);
    let empty = bundle(json!({"name": "Z", "image": null}));
    let found = fill(empty, || false, drawn, unexpected, Some(&worker));
    let shown = Value::Object(found.lock().unwrap().clone());
    assert_eq!(shown, json!({"name": "Z", "image": null, "pending": true}));
    gate.send(()).unwrap();
    let wanted = json!({"name": "Z", "image": "/a.png", "width": 4, "height": 5});
    assert_eq!(Value::Object(finished(&found)), wanted);
}

#[test]
fn a_cached_drawing_is_used_at_once() {
    let worker = Worker::default();
    let gate = held(&worker);
    let found = fill(Map::new(), || true, drawn, unexpected, Some(&worker));
    let wanted = json!({"image": "/a.png", "width": 4, "height": 5});
    assert_eq!(Value::Object(found.lock().unwrap().clone()), wanted);
    gate.send(()).unwrap();
}

#[test]
fn a_failed_drawing_stops_waiting_and_is_reported() {
    let worker = Worker::default();
    let errors = Arc::new(Mutex::new(vec![]));
    let kept = Arc::clone(&errors);
    let failed = move |error| kept.lock().unwrap().push(error);
    let empty = bundle(json!({"image": null}));
    let found = fill(empty, || false, || Err("x".into()), failed, Some(&worker));
    assert_eq!(Value::Object(finished(&found)), json!({"image": null}));
    assert_eq!(*errors.lock().unwrap(), ["x"]);
}

#[test]
fn only_the_last_zone_waits_behind_a_running_drawing() {
    let worker = Worker::default();
    let gate = held(&worker);
    let (seen, order) = channel();
    for name in ["b", "c"] {
        let seen = seen.clone();
        worker.later(Box::new(move || seen.send(name).unwrap()));
    }
    assert!(order.try_recv().is_err());
    gate.send(()).unwrap();
    assert_eq!(order.recv_timeout(PATIENCE), Ok("c"));
    worker.later(Box::new(move || seen.send("d").unwrap()));
    assert_eq!(order.recv_timeout(PATIENCE), Ok("d"));
    assert!(order.recv_timeout(PATIENCE).is_err());
}

#[test]
fn a_gen3_zone_is_known_before_its_map_is_drawn() {
    let folder = tempfile::tempdir().unwrap();
    let maps = Maps::new(folder.path(), Box::new(remote));
    let worker = Worker::default();
    let gate = held(&worker);
    let found = maps
        .bundle(Game::Emerald, (0, 1), &[], &quiet(), Some(&worker))
        .unwrap()
        .unwrap();
    let shown = found.lock().unwrap().clone();
    assert_eq!(
        (&shown["displayName"], &shown["image"], &shown["pending"]),
        (&json!("M"), &Value::Null, &json!(true))
    );
    gate.send(()).unwrap();
    let shown = finished(&found);
    assert_eq!(shown["image"], "/map_cache/pokeemerald/images/M.png");
    assert_eq!((&shown["width"], &shown["height"]), (&json!(1), &json!(1)));
}
