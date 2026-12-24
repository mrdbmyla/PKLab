use flate2::read::GzDecoder;
use pklab_coop::gb::{project, Device, Facing, Frames, Overlay, Spot, Tables};
use pklab_coop::links::{advance_links, code, color_links, map_links, offsets, Links, Neighbours};
use pklab_coop::partner::{Partner, Screen, Sprite};
use pklab_coop::place::Look;
use pklab_live::console::Console;
use proptest::prelude::*;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const COLOR_SIZE: usize = 0x1E800;
const ADVANCE_SIZE: usize = 0x60800;
const PAGE: usize = 64;

fn sha(raw: &[u8]) -> String {
    let digest = Sha256::digest(raw);
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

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

fn unpack(value: &Value) -> Vec<u8> {
    let raw = unbase64(value.as_str().unwrap());
    let mut out = vec![];
    GzDecoder::new(&raw[..]).read_to_end(&mut out).unwrap();
    out
}

fn golden() -> Value {
    let included = || include_str!("golden/coop_gb.json").to_owned();
    let chosen = std::env::var_os("PKLAB_COOP_GOLDEN");
    let text = chosen.map_or_else(included, |path| std::fs::read_to_string(path).unwrap());
    serde_json::from_str(&text).unwrap()
}

struct Memory {
    color: bool,
    flat: Vec<u8>,
    rom: Vec<u8>,
}

impl Memory {
    fn new(generation: u8, rom: Vec<u8>) -> Self {
        let color = generation == 2;
        let size = if color { COLOR_SIZE } else { ADVANCE_SIZE };
        Self {
            color,
            flat: vec![0; size],
            rom,
        }
    }

    fn byte(&self, at: u32) -> u8 {
        let at = at as usize;
        let found = if self.color {
            match at {
                0xC000..0xE000 => self.flat.get(at - 0xC000),
                0xFF00..0xFF80 => self.flat.get(0x2000 + at - 0xFF00),
                _ => None,
            }
        } else {
            match at >> 24 {
                2 => self.flat.get(at & 0x3FFFF),
                3 => self.flat.get(0x40000 + (at & 0x7FFF)),
                8..14 => self.rom.get(at & 0x1FF_FFFF),
                _ => None,
            }
        };
        found.copied().unwrap_or_default()
    }

    fn apply(&mut self, stream: &mut &[u8]) {
        let mut take = |size: usize| {
            let (head, tail) = stream.split_at(size);
            *stream = tail;
            head
        };
        let word = |raw: &[u8]| u32::from_le_bytes(raw.try_into().unwrap()) as usize;
        for _ in 0..word(take(4)) {
            let at = word(take(4));
            self.flat[at..at + PAGE].copy_from_slice(take(PAGE));
        }
    }

    fn screen(&self) -> Vec<u32> {
        if !self.color {
            return vec![0; 240 * 160];
        }
        let pixels = self.flat[0x8000..0x8000 + 160 * 144 * 4].chunks(4);
        pixels
            .map(|pixel| u32::from_le_bytes(pixel.try_into().unwrap()))
            .collect()
    }
}

impl Console for Memory {
    fn frame_count(&self) -> u32 {
        0
    }

    fn read(&mut self, address: u32, out: &mut [u8]) {
        for (at, byte) in (0..).zip(out) {
            *byte = self.byte(address.wrapping_add(at));
        }
    }

    fn write(&mut self, _: u32, _: &[u8]) {}

    fn read_rom(&mut self, offset: usize, out: &mut [u8]) {
        for (at, byte) in (offset..).zip(out) {
            *byte = self.rom.get(at).copied().unwrap_or_default();
        }
    }

    fn write_rom(&mut self, _: usize, _: &[u8]) {}
}

impl Device for Memory {
    fn video_ram(&self) -> &[u8] {
        if self.color {
            &self.flat[0x4000..0x8000]
        } else {
            &self.flat[0x48800..]
        }
    }

    fn objects(&self) -> &[u8] {
        if self.color {
            &self.flat[0x2100..0x21A0]
        } else {
            &self.flat[0x48400..0x48800]
        }
    }

    fn register(&mut self, offset: u16) -> u16 {
        let base = if self.color { 0x2000 } else { 0x48000 };
        let at = base + usize::from(offset);
        if self.color {
            return self.flat[at].into();
        }
        u16::from_le_bytes([self.flat[at], self.flat[at + 1]])
    }

    fn object_color(&self, index: usize) -> u16 {
        let at = 0x2200 + 2 * index;
        u16::from_le_bytes([self.flat[at], self.flat[at + 1]])
    }
}

fn partner(value: &Value) -> Partner {
    let pair = value["at"].as_array();
    let number = |key: &str| value[key].as_u64().unwrap();
    Partner {
        peer: value["peer"].as_str().unwrap().into(),
        nickname: value["nickname"].as_str().unwrap().into(),
        here: value["here"].as_bool().unwrap(),
        at: pair.map(|at| [0, 1].map(|i| at[i].as_i64().unwrap() as i32).into()),
        battle: value["battle"].as_bool().unwrap(),
        color: value["color"].as_str().map(Into::into),
        look: number("look") as u16,
        face: number("face") as u8,
        gait: number("gait") as u8,
        invited: value["invited"].as_u64().map(|frame| frame as u8),
    }
}

fn label(partner: &Partner) -> Sprite {
    if partner.battle {
        return Sprite::new(0, 0);
    }
    let letters = match partner.nickname.chars().count() {
        0 => 1,
        count => count,
    };
    let color = partner.color.as_ref().map_or(0, String::len);
    let (width, height, tint) = match partner.invited.filter(|_| !partner.battle) {
        Some(frame) => (25, 21, 200 + frame),
        None => (letters * 6 + 3, 11, color as u8 * 9),
    };
    let mut out = Sprite::new(width, height);
    out.pixels.fill([tint, 255 - tint, width as u8, 255]);
    out.set(0, 0, [0; 4]);
    out
}

#[derive(Default)]
struct Cost {
    total: Duration,
    worst: Duration,
}

fn replay(name: &str, generation: u8, rom: Vec<u8>, scene: &str, memory: &[u8], expected: &str) {
    let start = Instant::now();
    let mut overlay = Overlay::new(generation, &rom);
    let created = start.elapsed();
    let mut console = Memory::new(generation, rom);
    let mut stream = memory;
    let mut cost = Cost::default();
    let (mut wrong, mut drawn_images, mut frames) = (0, 0, 0);
    for (number, (step, wanted)) in scene.lines().zip(expected.lines()).enumerate() {
        let step: Value = serde_json::from_str(step).unwrap();
        let wanted: Value = serde_json::from_str(wanted).unwrap();
        console.apply(&mut stream);
        let list = step["partners"].as_array().unwrap();
        let partners: Vec<Partner> = list.iter().map(partner).collect();
        let map = step["map"].as_array();
        let map = map.map(|map| [0, 1].map(|i| map[i].as_u64().unwrap() as u8).into());
        let mut pixels = console.screen();
        let (width, height) = if generation == 2 {
            (160, 144)
        } else {
            (240, 160)
        };
        let mut screen = Screen {
            width,
            height,
            pixels: &mut pixels,
        };
        let visible = step["visible"].as_bool().unwrap();
        let start = Instant::now();
        let draw = &mut |partner: &Partner| label(partner);
        overlay.frame(&mut console, &mut screen, &partners, map, visible, draw);
        let spent = start.elapsed();
        cost.total += spent;
        cost.worst = cost.worst.max(spent);
        let drawn: Vec<Value> = overlay
            .drawn()
            .map(|(peer, drawn)| {
                let (left, top) = drawn.label.unwrap();
                json!([peer, drawn.x, drawn.y, left, top])
            })
            .collect();
        let raw: Vec<u8> = pixels
            .iter()
            .flat_map(|pixel| pixel.to_le_bytes())
            .collect();
        let flag = |key: &str| step[key].as_bool().unwrap();
        let keys = step["keys"].as_u64().unwrap() as u32;
        let press = overlay.keys(&mut console, keys, flag("collide"), flag("locked"));
        let found = json!({
            "look": overlay.look().map(|it| [it.look, it.face.into(), it.gait.into()]), "drawn": drawn, "screen": sha(&raw)[..16],
            "blocked": press.blocked, "talk": press.talk,
        });
        frames += 1;
        drawn_images += drawn.len();
        if found != wanted {
            wrong += 1;
            if wrong <= 3 {
                println!(
                    "{name} image {}\n  Lua  {wanted}\n  Rust {found}",
                    number + 1
                );
            }
        }
    }
    println!(
        "{name}: {frames} images, {drawn_images} dessins, {wrong} écarts, création {created:.1?}, moyenne {:.1?}, pire {:.1?}",
        cost.total / frames,
        cost.worst
    );
    assert_eq!(wrong, 0, "{name}");
}

#[test]
fn invented_games_match_the_lua_bridges() {
    for scene in golden()["scenes"].as_array().unwrap() {
        let text = |key: &str| String::from_utf8(unpack(&scene[key])).unwrap();
        let generation = scene["gen"].as_u64().unwrap() as u8;
        replay(
            scene["name"].as_str().unwrap(),
            generation,
            unpack(&scene["rom"]),
            &text("scene"),
            &unpack(&scene["memory"]),
            &text("expected"),
        );
    }
}

#[test]
fn map_codes_match_python() {
    let cases = [
        ("CRYSTAL", (24, 3), 525316361, (163, 513004)),
        ("CRYSTAL", (0, 16), 676482811, (213, 660627)),
        ("CRYSTAL", (255, 255), 3229120751, (553, 3153438)),
        ("GEN2:GOLD", (24, 3), 663062033, (235, 647521)),
        ("GEN2:GOLD", (0, 16), 278428131, (533, 271902)),
        ("GEN2:GOLD", (255, 255), 972751237, (39, 949952)),
        ("EMERALD", (24, 3), 688717582, (384, 672575)),
        ("EMERALD", (0, 16), 504430844, (46, 492608)),
        ("EMERALD", (255, 255), 1142430973, (375, 1115655)),
        ("AGB-BPRF", (24, 3), 1281471401, (403, 1251436)),
        ("AGB-BPRF", (0, 16), 2071743579, (581, 2023187)),
        ("AGB-BPRF", (255, 255), 4158671505, (107, 4061202)),
    ];
    for (game, map, wanted, key) in cases {
        assert_eq!(code(game, map), wanted);
        let near = Neighbours::from([(map, (-3, 7))]);
        assert_eq!(offsets(game, &near).get(&key), Some(&(-3, 7)));
        let spot = Spot { x: 4, y: 5, map };
        let pose = spot.place(game, Look::default()).pose().unwrap();
        assert_eq!((pose.zone, pose.height), key);
    }
}

fn root() -> PathBuf {
    std::env::var_os("PKLAB_ROOT").map_or_else(|| "C:/pkmn".into(), PathBuf::from)
}

#[test]
fn recorded_games_match_the_lua_bridges() {
    let folder = root().join("_3dstest/rust_proto/coop/gb/scenes");
    let Ok(scenes) = std::fs::read_dir(&folder) else {
        println!("sauté : aucune partie enregistrée");
        return;
    };
    for scene in scenes.flatten() {
        let read = |name: &str| std::fs::read(scene.path().join(name));
        let Ok(expected) = read("lua.jsonl") else {
            println!("sauté : {:?}", scene.file_name());
            continue;
        };
        let head: Value = serde_json::from_slice(&read("tete.json").unwrap()).unwrap();
        replay(
            &scene.file_name().to_string_lossy(),
            head["gen"].as_u64().unwrap() as u8,
            std::fs::read(head["rom"].as_str().unwrap()).unwrap(),
            &String::from_utf8(read("scene.jsonl").unwrap()).unwrap(),
            &read("mem.bin").unwrap(),
            &String::from_utf8(expected).unwrap(),
        );
    }
}

fn sheet(frames: &[Frames]) -> (usize, usize, Vec<u8>) {
    let mut poses: Vec<&Sprite> = vec![];
    for frames in frames {
        let [down, up, left] = [Facing::Down, Facing::Up, Facing::Left].map(|f| frames.images(f));
        poses.extend([&down[0], &up[0], &left[0], &down[1], &down[2]]);
        poses.extend([&up[1], &up[2], &left[1], &left[2]]);
    }
    let height = poses[0].height;
    let mut out = vec![];
    for y in 0..height {
        for pose in &poses {
            for x in 0..pose.width {
                out.extend(pose.get(x, y));
            }
        }
    }
    (poses.len() * poses[0].width, height, out)
}

fn listed(links: Option<Links>) -> String {
    let links = links.map(|links| {
        let entry = |((group, map), out): (&(u8, u8), &_)| {
            let out: &std::collections::BTreeMap<(u8, u8), (i32, i32)> = out;
            let near = out.iter().map(|((g, m), (x, y))| json!([g, m, x, y]));
            json!([group, map, near.collect::<Vec<_>>()])
        };
        links.iter().map(entry).collect::<Vec<_>>()
    });
    sha(json!(links).to_string().as_bytes())
}

fn compare_rom(case: &Value, path: &Path) -> Option<usize> {
    let rom = std::fs::read(path).ok()?;
    let name = case["rom"].as_str()?;
    if case["sha"] != sha(&rom) {
        println!("sauté : {name} a changé");
        return None;
    }
    let generation = case["gen"].as_u64()? as u8;
    let start = Instant::now();
    let tables = Tables::new(generation, &rom);
    let created = start.elapsed();
    let start = Instant::now();
    let links = if generation == 2 {
        color_links(&rom)
    } else {
        advance_links(&rom)
    };
    let linked = start.elapsed();
    assert_eq!(json!(tables.at), case["table"], "{name}");
    assert_eq!(listed(links), case["links"].as_str()?, "{name}");
    let sheets = case["sheets"].as_array().cloned().unwrap_or_default();
    for (look, wanted) in sheets.iter().enumerate() {
        let frames = |running| tables.frames(look as u16, running, |_| 0);
        let found = frames(false).map(|walk| {
            let both = [walk.clone(), frames(true).unwrap()];
            let same = both[0] == both[1];
            let wide = wanted[1].as_u64() == Some(18 * walk.width as u64);
            assert!(wide || same, "{name} {look}");
            let (width, height, raw) = sheet(if wide { &both } else { &both[..1] });
            json!([walk.width, width, height, sha(&raw)])
        });
        assert_eq!(json!(found), *wanted, "{name} look {look}");
    }
    if let Some(player) = case["player"].as_array() {
        let (width, height, raw) = sheet(&[tables.frames(1, false, |_| 0)?]);
        assert_eq!(json!([width, height, sha(&raw)]), json!(player), "{name}");
    }
    println!(
        "{name}: tables {created:.1?}, liens {linked:.1?}, {} looks",
        sheets.len()
    );
    Some(sheets.len())
}

#[test]
fn rom_tables_match_python() {
    let mut seen = 0;
    for case in golden()["roms"].as_array().unwrap() {
        let path = root().join(case["rom"].as_str().unwrap());
        match compare_rom(case, &path) {
            Some(_) => seen += 1,
            None => println!("sauté : {}", path.display()),
        }
    }
    println!("{seen} ROMs comparées");
}

#[test]
fn projection_matches_python() {
    let golden = golden();
    let cases = golden["blocked"].as_array().unwrap();
    for case in cases {
        let pair = |x: &Value, y: &Value| Some((x.as_i64()? as i32, y.as_i64()? as i32));
        let [generation, x, y, wanted] = [0, 1, 2, 3].map(|index| &case["project"][index]);
        let place = Spot {
            x: 0,
            y: 0,
            map: (0, 0),
        };
        let found = project(
            generation.as_u64().unwrap() as u8,
            place,
            pair(x, y).unwrap(),
        );
        assert_eq!(json!(found), *wanted);
    }
    println!("{} cas", cases.len());
}

#[test]
fn tables_can_be_built_on_another_thread() {
    let built = std::thread::spawn(|| Overlay::new(3, &[0; 4096]))
        .join()
        .unwrap();
    assert_eq!(built.look(), None);
    fn sendable<T: Send>() {}
    sendable::<Overlay>();
    sendable::<Tables>();
}

fn scene_rom(index: usize) -> (u8, Vec<u8>) {
    let golden = golden();
    let scene = &golden["scenes"][index % 5];
    (scene["gen"].as_u64().unwrap() as u8, unpack(&scene["rom"]))
}

fn any_partner() -> impl Strategy<Value = Partner> {
    let place = prop_oneof![
        any::<(i32, i32)>(),
        (0..40, 0..40),
        Just((i32::MAX, i32::MIN))
    ];
    let state = (
        any::<bool>(),
        any::<bool>(),
        any::<u16>(),
        any::<u8>(),
        any::<u8>(),
    );
    let name = prop_oneof![Just(String::new()), ".{0,40}", Just("W".repeat(5000))];
    let invited = proptest::option::of(any::<u8>());
    (name, proptest::option::of(place), state, invited, 0..3_u8).prop_map(
        |(nickname, at, (here, battle, look, face, gait), invited, peer)| Partner {
            peer: peer.to_string(),
            nickname,
            here,
            at,
            battle,
            color: None,
            look: look % 300,
            face,
            gait,
            invited,
        },
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]

    #[test]
    fn hostile_games_never_crash(
        index in 0..5_usize,
        cut in proptest::option::of(0..0x10000_usize),
        fill in prop_oneof![Just(None), Just(Some(0xFF_u8)), any::<u8>().prop_map(Some)],
        noise in proptest::collection::vec(any::<u8>(), 64),
        steps in proptest::collection::vec(proptest::collection::vec(any_partner(), 0..4), 1..12),
        size in prop_oneof![Just((240, 160)), Just((160, 144)), Just((0, 0)), Just((7, 500))],
        keys in any::<u32>(),
    ) {
        let (generation, mut rom) = scene_rom(index);
        rom.truncate(cut.unwrap_or(rom.len()));
        let mut overlay = Overlay::new(generation, &rom);
        map_links(generation, &rom);
        let mut console = Memory::new(generation, rom);
        for (at, byte) in console.flat.iter_mut().enumerate() {
            *byte = fill.unwrap_or(noise[at % 61]);
        }
        let mut pixels = vec![0; size.0 * size.1];
        for partners in &steps {
            for _ in 0..5 {
                let map = overlay.place().map(|place| place.map).or(Some((255, 255)));
                let mut screen = Screen { width: size.0, height: size.1, pixels: &mut pixels };
                let draw = &mut |_: &Partner| Sprite::new(900, 3);
                overlay.frame(&mut console, &mut screen, partners, map, true, draw);
                overlay.keys(&mut console, keys, true, false);
                overlay.peer_at(80, 60);
            }
        }
    }

    #[test]
    fn random_roms_never_crash(mut rom in proptest::collection::vec(any::<u8>(), 0..4000), generation in 0..5_u8) {
        for (at, byte) in rom.iter_mut().enumerate() {
            if at % 4 == 3 && *byte < 200 {
                *byte = 8;
            } else if at % 4 == 2 {
                *byte = 0;
            }
        }
        map_links(generation, &rom);
        let tables = Tables::new(generation, &rom);
        for look in [0, 1, 200, 256, 257, u16::MAX] {
            tables.frames(look, true, |_| 0xFFFF);
        }
    }
}
