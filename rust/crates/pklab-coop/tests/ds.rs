use pklab_coop::ds::depth::{Field, Ground, Spot, Steady};
use pklab_coop::ds::frame::{Frame, Zones};
use pklab_coop::ds::local::Local;
use pklab_coop::ds::motion::{Camera, FineTracker, Walker};
use pklab_coop::ds::sheet::{composite, with_shadow};
use pklab_coop::ds::tables::View;
use pklab_coop::ds::tint::Tint;
use pklab_coop::ds::touch::{blocked, facing_partner};
use pklab_coop::ds::{draw, Depth, Facing, Overlay, Sheet};
use pklab_coop::partner::{Partner, Screen, Sprite};
use proptest::prelude::*;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

const GAMES: [&str; 5] = ["dp", "pt", "ss", "bw", "b2"];

fn root() -> PathBuf {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let known = here
        .ancestors()
        .find(|path| path.join("app/coop_ds_walk.py").is_file());
    std::env::var("PKLAB_ROOT").map_or_else(|_| known.unwrap_or(here).into(), PathBuf::from)
}

fn golden() -> &'static Value {
    static GOLDEN: OnceLock<Value> = OnceLock::new();
    GOLDEN.get_or_init(|| {
        let own = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/coop_ds.json");
        let path = std::env::var("PKLAB_COOP_DS").map_or(own, PathBuf::from);
        serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
    })
}

fn rom(name: &str) -> Option<Vec<u8>> {
    let path = root().join(format!("_3dstest/exe2m/ds_walk/{name}.nds"));
    let found = std::fs::read(path).ok();
    if found.is_none() {
        println!("saute : ROM {name} absente");
    }
    found
}

fn sheet() -> Option<&'static Sheet> {
    static SHEET: OnceLock<Option<Sheet>> = OnceLock::new();
    SHEET.get_or_init(|| Sheet::read(&rom("dp")?)).as_ref()
}

fn sha(raw: impl IntoIterator<Item = u8>) -> String {
    let raw: Vec<u8> = raw.into_iter().collect();
    let digest = Sha256::digest(&raw);
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn picture(sprite: &Sprite) -> String {
    sha(sprite.pixels.iter().flatten().copied())
}

fn packed(bits: &[bool]) -> String {
    let byte = |bits: &[bool]| {
        let bits = bits.iter().enumerate();
        bits.fold(0, |byte, (i, bit)| byte | u8::from(*bit) << (7 - i))
    };
    sha(bits.chunks(8).map(byte))
}

fn list(value: &Value) -> &Vec<Value> {
    value.as_array().unwrap()
}

fn int(value: &Value) -> i32 {
    value.as_i64().unwrap() as i32
}

fn float(value: &Value) -> f64 {
    let text = value.as_str().unwrap();
    let byte = |i: usize| u8::from_str_radix(&text[2 * i..2 * i + 2], 16).unwrap();
    f64::from_le_bytes(std::array::from_fn(byte))
}

fn same(found: f64, wanted: &Value) {
    assert_eq!(found.to_bits(), float(wanted).to_bits(), "{found}");
}

fn noise(seed: u64, count: usize) -> Vec<u32> {
    let next = |state: &u64| Some((state * 1_103_515_245 + 12345) & 0x7FFF_FFFF);
    let states = std::iter::successors(next(&seed), next);
    states
        .take(count)
        .map(|state| (state >> 8) as u32)
        .collect()
}

#[test]
fn sheets_match_python() {
    for name in GAMES {
        let (Some(rom), wanted) = (rom(name), &golden()["sheets"][name]) else {
            continue;
        };
        let start = std::time::Instant::now();
        let sheet = Sheet::read(&rom).unwrap();
        println!("{name} : feuille lue en {:?}", start.elapsed());
        assert_eq!(i32::from(sheet.gen), int(&wanted["gen"]));
        let mut count = 0;
        for (steps, wanted) in sheet.walk.iter().zip(list(&wanted["walk"])) {
            for (row, wanted) in steps.iter().zip(list(wanted)) {
                for (sprite, wanted) in row.iter().zip(list(wanted)) {
                    assert_eq!(picture(sprite), wanted.as_str().unwrap(), "{name}");
                    count += 1;
                }
            }
        }
        for (row, wanted) in sheet.ride.unwrap().iter().zip(list(&wanted["ride"])) {
            for (sprite, wanted) in row.iter().zip(list(wanted)) {
                assert_eq!(picture(sprite), wanted.as_str().unwrap(), "{name} surf");
                count += 1;
            }
        }
        assert_eq!(count, 80);
    }
}

#[test]
fn zones_match_python() {
    for name in GAMES {
        let Some(rom) = rom(name) else {
            continue;
        };
        let mut zones = Zones::read(&rom).unwrap();
        let cells = list(&golden()["zones"][name]["cells"]);
        for cell in cells {
            let wanted = cell[2].as_u64().map(|zone| zone as u32);
            assert_eq!(
                zones.at(int(&cell[0]), int(&cell[1])),
                wanted,
                "{name} {cell}"
            );
        }
        println!("{name} : {} cases", cells.len());
        assert_eq!(zones.frame(9999, 0, 0), Frame::Zone(9999));
        let outside = cells
            .iter()
            .find(|cell| cell[2].as_u64().is_some_and(|zone| zone < 0xFFFF));
        if let Some(cell) = outside {
            let zone = cell[2].as_u64().unwrap() as u16;
            let found = zones.frame(zone, int(&cell[0]), int(&cell[1]));
            assert_eq!(found, Frame::Matrix, "{name}");
            assert_eq!(zones.frame(zone, -1, -1), Frame::Matrix, "{name}");
        }
    }
}

fn scattered(seed: u64) -> Sprite {
    let value = |value: u32| [0, 255, value / 3 % 256][value as usize % 3] as u8;
    let bytes: Vec<u8> = noise(seed, 4 * 32 * 32).into_iter().map(value).collect();
    Sprite {
        width: 32,
        height: 32,
        pixels: bytes.as_chunks::<4>().0.to_vec(),
    }
}

#[test]
fn composites_match_pillow() {
    for case in list(&golden()["composites"]) {
        let (run, empty) = (case[0].as_u64().unwrap(), case[1].as_u64().unwrap());
        let (under, mut over) = (scattered(run), scattered(1000 + run));
        for pixel in over.pixels.iter_mut().skip(32 * empty as usize) {
            pixel[3] = 0;
        }
        let pairs = under.pixels.iter().zip(&over.pixels);
        let mixed = pairs.flat_map(|(under, over)| composite(*under, *over));
        assert_eq!(sha(mixed), case[2].as_str().unwrap(), "melange {run}");
        assert_eq!(
            picture(&with_shadow(over)),
            case[3].as_str().unwrap(),
            "ombre {run}"
        );
    }
}

#[test]
fn walkers_match_python() {
    let mut count = 0;
    for run in list(&golden()["walkers"]) {
        let mut walker = Walker::new((int(&run[0][0]), int(&run[0][1])));
        for step in list(&run[1]) {
            let to = (int(&step[2]), int(&step[3]));
            let moving = walker.step(float(&step[0]), to, int(&step[4]) as u8, float(&step[1]));
            assert_eq!(moving, step[5].as_bool().unwrap());
            assert_eq!(walker.facing as i32, int(&step[6]));
            assert_eq!(walker.frame(moving) as i32, int(&step[7]));
            same(walker.x, &step[8]);
            same(walker.y, &step[9]);
            same(walker.travel, &step[10]);
            assert_eq!(walker.rate.is_none(), step[11].is_null());
            if let Some(rate) = walker.rate {
                same(rate, &step[11]);
            }
            count += 1;
        }
    }
    println!("{count} pas de marcheur");
}

#[test]
fn cameras_match_python() {
    let mut count = 0;
    for run in list(&golden()["cameras"]) {
        let mut camera = Camera::default();
        for step in list(run) {
            let to = (int(&step[1]), int(&step[2]));
            let (x, y) = camera.follow(float(&step[0]), to, int(&step[3]) as u16);
            same(x, &step[4]);
            same(y, &step[5]);
            count += 1;
        }
    }
    println!("{count} images de camera");
}

#[test]
fn trackers_match_python() {
    let mut count = 0;
    for run in list(&golden()["trackers"]) {
        let (mut tracker, mut ram) = (FineTracker::default(), vec![0_u8; 0x1000]);
        for step in list(run) {
            for write in list(&step[3]) {
                let (at, raw) = (int(&write[0]) as usize, write[1].as_str().unwrap());
                for i in 0..12 {
                    ram[at + i] = u8::from_str_radix(&raw[2 * i..2 * i + 2], 16).unwrap();
                }
            }
            let place = (int(&step[1]), int(&step[2]));
            let found = tracker.read(float(&step[0]), &ram, place);
            assert_eq!(found.is_none(), step[4].is_null());
            if let Some((x, y)) = found {
                same(x, &step[4][0]);
                same(y, &step[4][1]);
                count += 1;
            }
        }
    }
    println!("{count} positions fines");
    assert!(count > 100);
}

#[test]
fn places_match_python() {
    for case in list(&golden()["places"]) {
        let at = |i: usize| float(&case[i]);
        let view = View::of(int(&case[0]) as u8);
        let (x, y, size) = view.place((at(1), at(2)), (at(3), at(4)));
        same(x, &case[5]);
        same(y, &case[6]);
        same(size, &case[7]);
    }
    for case in list(&golden()["projects"]) {
        let view = View::of(int(&case[0]) as u8);
        let found = view.project((int(&case[1]), int(&case[2])), (0, 0));
        assert_eq!(found.is_none(), case[3].is_null(), "{case}");
        if let Some((x, y)) = found {
            assert!((x - float(&case[3][0])).abs() < 1e-9, "{case}");
            assert!((y - float(&case[3][1])).abs() < 1e-9, "{case}");
        }
    }
}

fn scene(seed: u64) -> Vec<u32> {
    let base = 9_000_000 + (seed % 1_000_000) as i64;
    let slope = -2000 - (seed % 3000) as i64;
    let (left, top) = (40 + seed as usize % 90, 20 + seed as usize % 60);
    let height = |(i, value): (usize, u32)| {
        let (x, y) = (i % 256, i / 256);
        if (left..left + 60).contains(&x) && (top..top + 70).contains(&y) {
            return (base + slope * (top as i64 + 70)) as u32;
        }
        (i64::from(value % 400) + base + slope * y as i64) as u32
    };
    let values = noise(seed, 256 * 192).into_iter().enumerate();
    values.map(height).collect()
}

#[test]
fn masks_match_python() {
    let Some(sheet) = sheet() else {
        return;
    };
    let (mut count, mut widest) = (0, 0.0_f64);
    for run in list(&golden()["masks"]) {
        let values = scene(run["seed"].as_u64().unwrap());
        let depth = Depth {
            colors: &values,
            values: &values,
        };
        let (slope, intercept) = (float(&run["slope"]), float(&run["intercept"]));
        let own = depth.ground().unwrap();
        widest = widest.max(((own.slope - slope) / slope).abs());
        widest = widest.max(((own.intercept - intercept) / intercept).abs());
        let ground = Ground { slope, intercept };
        let mut steady = Steady::default();
        for step in list(&run["steps"]) {
            let at = |i: usize| int(&step[i]) as usize;
            let sprite = &sheet.walk[at(0)][at(1)][at(2)];
            let spot = Spot {
                x: float(&step[3]),
                y: float(&step[4]),
                size: float(&step[5]),
                foot: (float(&step[6]), float(&step[7])),
            };
            same(depth.feet(&ground, spot.foot), &step[8]);
            let seen = |hidden: &[bool]| {
                let pixels = sprite.pixels.iter().zip(hidden);
                let gone: Vec<bool> = pixels.map(|(p, hidden)| *hidden || p[3] == 0).collect();
                packed(&gone)
            };
            let hidden = depth.hidden(&ground, sprite, &spot);
            assert_eq!(seen(&hidden), step[9].as_str().unwrap());
            assert_eq!(
                seen(&depth.hidden(&own, sprite, &spot)),
                step[9].as_str().unwrap()
            );
            let settled = steady.settle(("peer".into(), at(1), false), hidden, sprite);
            assert_eq!(seen(&settled), step[10].as_str().unwrap());
            count += 1;
        }
    }
    println!("{count} masques, ecart relatif maximal de la droite {widest:e}");
    assert!(widest < 1e-9);
}

#[test]
fn tints_match_python() {
    let Some(sheet) = sheet() else {
        return;
    };
    let (mut widest, mut measured) = (0.0_f64, 0);
    for case in list(&golden()["screens"]) {
        let bytes: Vec<u8> = noise(case[0].as_u64().unwrap(), 256 * 192 * 3)
            .into_iter()
            .map(|value| value as u8)
            .collect();
        let mut pixels: Vec<[u8; 3]> = bytes.as_chunks::<3>().0.to_vec();
        let (x, y) = (float(&case[2]), float(&case[3]));
        let look = &sheet.walk[int(&case[4]) as usize][int(&case[5]) as usize][0];
        let left = x.round_ties_even() as i32 + int(&case[6]);
        let top = y.round_ties_even() as i32 + int(&case[7]);
        for (i, color) in look.pixels.iter().enumerate() {
            let (u, v) = (left + i as i32 % 32, top + i as i32 / 32);
            if color[3] == 255 && (0..256).contains(&u) && (0..192).contains(&v) {
                pixels[(v * 256 + u) as usize] = std::array::from_fn(|c| {
                    (f64::from(color[c]) * case[1][c].as_f64().unwrap()) as u8
                });
            }
        }
        assert_eq!(
            sha(pixels.iter().flatten().copied()),
            case[8].as_str().unwrap()
        );
        let mut pixels: Vec<u32> = pixels
            .iter()
            .map(|[r, g, b]| u32::from_le_bytes([*r, *g, *b, 255]))
            .collect();
        let screen = Screen {
            width: 256,
            height: 192,
            pixels: &mut pixels,
        };
        let mut tint = Tint::new(&sheet.walk);
        tint.measure(1.0, &screen, (x, y));
        assert_eq!(tint.error.is_none(), case[9].is_null(), "{case}");
        if let Some(error) = tint.error {
            widest = widest.max((error - case[9].as_f64().unwrap()).abs());
        }
        let gain = tint.gain.map(|gain| gain.map(f64::from).to_vec());
        let wanted = case[10].as_array();
        let wanted = wanted.map(|gain| gain.iter().map(|v| v.as_f64().unwrap()).collect());
        assert_eq!(gain, wanted, "{case}");
        measured += usize::from(gain.is_some());
        let probe = (0..=255_u8).flat_map(|i| tint.apply([i, 255 - i, i ^ 85, i]));
        assert_eq!(sha(probe), case[11].as_str().unwrap());
    }
    println!("{measured} teintes retenues, ecart maximal de l'erreur {widest:e}");
    assert!(widest < 1e-2);
}

#[test]
fn drawings_match_pillow() {
    let Some(sheet) = sheet() else {
        return;
    };
    let tint = Tint::new(&sheet.walk);
    for case in list(&golden()["crops"]) {
        let at = |i: usize| int(&case[i]) as usize;
        let sprite = &sheet.walk[at(0)][at(1)][at(2)];
        let spot = Spot {
            x: float(&case[3]),
            y: float(&case[4]),
            size: float(&case[5]),
            foot: (0.0, 0.0),
        };
        let mut pixels = vec![u32::from_le_bytes([77, 77, 77, 255]); 256 * 192];
        let mut screen = Screen {
            width: 256,
            height: 192,
            pixels: &mut pixels,
        };
        let zone = draw(&mut screen, sprite, &[], &spot, &tint);
        let found = zone.map(|zone| [zone.left, zone.top, zone.width, zone.height]);
        let wanted = case[6].as_array();
        assert_eq!(
            found.map(Vec::from),
            wanted.map(|z| z.iter().map(int).collect())
        );
        if wanted.is_some() {
            let shown = pixels.iter().flat_map(|pixel| {
                let [r, g, b, _] = pixel.to_le_bytes();
                [r, g, b]
            });
            assert_eq!(sha(shown), case[7].as_str().unwrap(), "{case}");
        }
    }
}

#[test]
fn codes_match_python() {
    for case in list(&golden()["codes"]) {
        let zone = case[1].as_u64().map(|zone| Frame::Zone(zone as u16));
        let code = zone
            .unwrap_or(Frame::Matrix)
            .code(case[0].as_str().unwrap());
        assert_eq!(u64::from(code), case[2].as_u64().unwrap(), "{case}");
    }
}

#[test]
fn looks_match_python() {
    let mut seen = [0; 3];
    for run in list(&golden()["looks"]) {
        let mut local = Local::default();
        for step in list(run) {
            let spot = (int(&step[1]) as u16, int(&step[2]), int(&step[3]));
            let gender = step[4].as_u64().map(|gender| gender as u8);
            let look = local.look(float(&step[0]), spot, || gender);
            let found = [i32::from(look.look), look.face.into(), look.gait.into()];
            assert_eq!(found, [5, 6, 7].map(|i| int(&step[i])), "{step}");
            seen[usize::from(look.gait)] += 1;
        }
    }
    println!("allures {seen:?}");
    assert!(seen.iter().all(|count| *count > 0));
}

#[test]
fn touches_match_python() {
    for case in list(&golden()["touches"]) {
        let local = (int(&case[0][0]), int(&case[0][1]));
        let partner = |(i, raw): (usize, &Value)| Partner {
            peer: i.to_string(),
            here: raw[0].as_bool().unwrap(),
            battle: raw[1].as_bool().unwrap(),
            at: Some((int(&raw[2]), int(&raw[3]))),
            ..Partner::default()
        };
        let partners: Vec<Partner> = list(&case[1]).iter().enumerate().map(partner).collect();
        let face = case[2].as_array();
        let face = face.map(|face| (f64::from(int(&face[0])), f64::from(int(&face[1]))));
        let (reach, close) = (case[3].as_f64().unwrap(), case[4].as_f64().unwrap());
        let found = facing_partner(local, face, &partners, reach, close);
        assert_eq!(found, case[5].as_str(), "{case}");
        let taken = list(&case[6])
            .iter()
            .fold(0, |keys, bit| keys | 1 << int(bit));
        assert_eq!(blocked(local, &partners), taken, "{case}");
    }
}

#[test]
fn field_follows_the_picture() {
    let colors: Vec<u32> = noise(5, 256 * 192)
        .into_iter()
        .map(|c| c & 0x3FFFF)
        .collect();
    let shown = |color: &u32| {
        let [r, g, b] = [0, 6, 12].map(|bit| ((color >> bit & 63) * 4) as u8);
        u32::from_le_bytes([r, g, b, 255])
    };
    let mut pixels: Vec<u32> = colors.iter().map(shown).collect();
    let depth = Depth {
        colors: &colors,
        values: &colors,
    };
    let check = |pixels: &mut Vec<u32>| {
        depth.field(&Screen {
            width: 256,
            height: 192,
            pixels,
        })
    };
    assert_eq!(check(&mut pixels), Field::Shown(None));
    for line in pixels.chunks_mut(256).skip(144) {
        line.fill(0xFFFF_FFFF);
    }
    let Field::Shown(Some(cover)) = check(&mut pixels) else {
        panic!("boite de texte non vue");
    };
    let covered = cover.iter().positions_of(true);
    assert_eq!(covered, (18 * 32..24 * 32).collect::<Vec<usize>>());
    pixels.fill(0xFF00_0000);
    assert_eq!(check(&mut pixels), Field::Hidden);
    pixels.fill(0xFFFF_FFFF);
    assert_eq!(check(&mut pixels), Field::Hidden);
}

trait Positions {
    fn positions_of(self, wanted: bool) -> Vec<usize>;
}

impl<'a, I: Iterator<Item = &'a bool>> Positions for I {
    fn positions_of(self, wanted: bool) -> Vec<usize> {
        let found = self.enumerate().filter(|(_, bit)| **bit == wanted);
        found.map(|(i, _)| i).collect()
    }
}

fn plain(gen: u8) -> Sheet {
    let mut sprite = Sprite::new(32, 32);
    sprite.pixels.fill([200, 100, 50, 255]);
    let row: [Sprite; 3] = std::array::from_fn(|_| sprite.clone());
    let steps: [[Sprite; 3]; 4] = std::array::from_fn(|_| row.clone());
    let mut wide = Sprite::new(48, 48);
    wide.pixels.fill([20, 100, 250, 255]);
    let ride: [Sprite; 4] = std::array::from_fn(|_| wide.clone());
    Sheet {
        gen,
        walk: vec![steps; 6],
        ride: Some([ride.clone(), ride]),
        water: None,
    }
}

fn tag(_: &Partner) -> Sprite {
    let mut sprite = Sprite::new(20, 9);
    sprite.pixels.fill([255; 4]);
    sprite
}

#[test]
fn partner_is_drawn_named_and_clickable() {
    let mut overlay = Overlay::new(plain(4));
    let partner = Partner {
        peer: "ami".into(),
        nickname: "Ami".into(),
        here: true,
        at: Some((12, 10)),
        ..Partner::default()
    };
    let mut labels = 0;
    for (i, visible) in [true, true, false].into_iter().enumerate() {
        let mut pixels = vec![0xFF00_0000; 256 * 384];
        let mut screen = Screen {
            width: 256,
            height: 384,
            pixels: &mut pixels,
        };
        let partners = std::slice::from_ref(&partner);
        let place = Some((10, 10, 3));
        let mut label = |partner: &Partner| {
            labels += 1;
            tag(partner)
        };
        let now = 5.0 + i as f64;
        overlay.frame(
            now,
            &[],
            &mut screen,
            partners,
            place,
            visible,
            None,
            &mut label,
        );
        let drawn = pixels.iter().any(|pixel| *pixel != 0xFF00_0000);
        assert_eq!(drawn, visible);
        assert_eq!(overlay.heads.len(), usize::from(visible));
        assert_eq!(overlay.peer_at(160, 97), visible.then_some("ami"));
        assert_eq!(overlay.peer_at(3, 3), None);
        assert!(pixels[256 * 192..]
            .iter()
            .all(|pixel| *pixel == 0xFF00_0000));
    }
    assert_eq!(labels, 1);
}

fn hostile() -> impl Strategy<Value = Partner> {
    let place = prop::option::of((edge(), edge()));
    let flags = (any::<bool>(), any::<bool>(), prop::option::of(any::<u8>()));
    (place, flags, 0..4_u16, any::<u8>(), any::<u8>(), 0..3_u8).prop_map(
        |(at, (here, battle, invited), look, face, gait, peer)| Partner {
            peer: peer.to_string(),
            nickname: "x".into(),
            here,
            at,
            battle,
            color: None,
            look,
            face,
            gait,
            invited,
        },
    )
}

fn edge() -> impl Strategy<Value = i32> {
    prop_oneof![any::<i32>(), -40..40, Just(i32::MAX), Just(i32::MIN)]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(400))]

    #[test]
    fn hostile_frames_never_panic(
        gen in 4..6_u8,
        partners in prop::collection::vec(hostile(), 0..4),
        places in prop::collection::vec(prop::option::of((edge(), edge(), any::<u16>())), 1..5),
        times in prop::collection::vec(prop_oneof![-1e18..1e18, 0.0..2.0, Just(f64::NAN)], 5),
        ram in prop_oneof![
            Just(vec![]),
            Just(vec![0xFF; 0x1000]),
            prop::collection::vec(any::<u8>(), 0..64),
        ],
        fill in any::<u32>(),
        sizes in prop::sample::select(vec![(0, 0), (49152, 0), (100, 49152), (49152, 49152)]),
        shape in prop::sample::select(vec![(0, 0), (256, 384), (16, 16), (256, 192), (300, 200)]),
    ) {
        let mut overlay = Overlay::new(plain(gen));
        let (colors, values) = (vec![fill & 0x3FFFF; sizes.0], vec![fill >> 3; sizes.1]);
        let depth = Depth { colors: &colors, values: &values };
        for (place, now) in places.iter().zip(times) {
            let mut pixels = vec![fill; shape.0 * shape.1];
            let mut screen = Screen { width: shape.0, height: shape.1, pixels: &mut pixels };
            for depth in [None, Some(&depth)] {
                overlay.frame(now, &ram, &mut screen, &partners, *place, true, depth, &mut tag);
            }
            overlay.peer_at(i32::MAX, i32::MIN);
            if let Some((x, y, _)) = place {
                blocked((*x, *y), &partners);
                facing_partner((*x, *y), Some((0.0, 1.0)), &partners, 1.6, 1.05);
            }
        }
    }

    #[test]
    fn hostile_depths_never_panic(seed in any::<u32>(), bits in 0..25_u32, x in -1e9..1e9, y in -300.0..300.0, size in 0.01..4.0) {
        let mask = (1_u32 << bits) - 1;
        let values: Vec<u32> = noise(seed.into(), 49152).into_iter().map(|v| v & mask).collect();
        let depth = Depth { colors: &values, values: &values };
        if let Some(ground) = depth.ground() {
            let spot = Spot { x, y, size, foot: (x, y) };
            depth.hidden(&ground, &Sprite::new(32, 32), &spot);
        }
    }
}

#[test]
fn broken_roms_are_refused() {
    assert!(Sheet::read(&[]).is_none());
    assert!(Zones::read(&[0xFF; 64]).is_none());
    let Some(rom) = rom("dp") else {
        return;
    };
    for cut in [
        0xE,
        0x10,
        0x4C,
        0x200,
        0x4000,
        1 << 20,
        1 << 23,
        1 << 24,
        3 << 24,
    ] {
        let part = &rom[..cut];
        let found = [Sheet::read(part).is_some(), Zones::read(part).is_some()];
        println!("coupe {cut:#x} : feuille et zones lues {found:?}");
    }
    for seed in 0..40 {
        let mut torn = rom.clone();
        let table = u32::from_le_bytes(torn[0x48..0x4C].try_into().unwrap()) as usize;
        for (i, value) in noise(seed, 400).chunks(2).enumerate() {
            let at = if i % 2 == 0 {
                table + value[0] as usize % 4000
            } else {
                value[0] as usize * 4
            };
            if let Some(byte) = torn.get_mut(at) {
                *byte ^= value[1] as u8;
            }
        }
        Sheet::read(&torn);
        Zones::read(&torn);
    }
}

#[test]
fn a_sheet_can_change_thread() {
    fn sendable<T: Send>(_: &T) {}
    sendable(&plain(4));
    assert_eq!(Facing::ALL.len(), 4);
}
