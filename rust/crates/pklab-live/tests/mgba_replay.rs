use pklab_emu::{gb::GameBoy, gba::GameBoyAdvance, Emulator};
use pklab_live::budget::Budget;
use pklab_live::console::Console;
use pklab_live::{gen2, gen3};
use rgba_core::core::Core;
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::UNIX_EPOCH;

const LAST: usize = 1800;
const AFTER: usize = 120;
const START_CLOCK: f64 = 1000.0;
const ROM_DUMPED: usize = 0x80000;

const WARM_UP: usize = 30;

trait Machine: Console + Emulator {
    fn restart(&mut self);
    fn follow_clock(&mut self);
}

impl Machine for GameBoy {
    fn restart(&mut self) {
        self.0.reset();
    }

    fn follow_clock(&mut self) {
        self.0.rtc_time_fn = || CARTRIDGE_CLOCK.load(Ordering::Relaxed);
    }
}

impl Machine for GameBoyAdvance {
    fn restart(&mut self) {
        self.0.reset();
    }

    fn follow_clock(&mut self) {
        self.0.rtc_time_fn = || CARTRIDGE_CLOCK.load(Ordering::Relaxed);
    }
}

static CARTRIDGE_CLOCK: AtomicI64 = AtomicI64::new(0);

struct RealTime {
    first: f64,
    last: f64,
}

impl RealTime {
    fn of(folder: &Path) -> Self {
        let written = |name: &str| {
            let time = folder.join(name).metadata().unwrap().modified().unwrap();
            time.duration_since(UNIX_EPOCH).unwrap().as_secs_f64()
        };
        Self {
            first: written("debut.bin"),
            last: written("dernier.bin"),
        }
    }

    fn set(&self, frame: usize) {
        let part = (frame as f64 / LAST as f64).min(1.0);
        let now = self.first + part * (self.last - self.first);
        CARTRIDGE_CLOCK.store(now as i64, Ordering::Relaxed);
    }
}

enum Reader {
    Gen2(gen2::Reader),
    Gen3(gen3::Reader),
}

impl Reader {
    fn frame(&mut self, console: &mut dyn Console, now: f64) -> Option<Value> {
        match self {
            Reader::Gen2(reader) => reader.frame(console, now).map(|found| found.to_json()),
            Reader::Gen3(reader) => reader.frame(console, now).map(|found| found.to_json()),
        }
    }

    fn snapshot(&mut self, console: &mut dyn Console, now: f64) -> Value {
        match self {
            Reader::Gen2(reader) => reader.snapshot(console).to_json(),
            Reader::Gen3(reader) => reader.snapshot(console, now).to_json(),
        }
    }

    fn request(&mut self, console: &mut dyn Console, text: &str, now: f64) -> String {
        let answer = match self {
            Reader::Gen2(reader) => reader.request(console, text),
            Reader::Gen3(reader) => reader.request(console, text, now),
        };
        match answer {
            Ok(detail) => format!("true|true|{detail}"),
            Err(detail) => format!("true|false|{detail}"),
        }
    }
}

#[derive(Default)]
struct Tally {
    lines: usize,
    fields: usize,
    same_text: usize,
    differences: BTreeMap<String, (usize, String)>,
    frame_gaps: BTreeMap<i64, usize>,
    bytes: Vec<(String, usize, usize)>,
    exact: bool,
    cold_gba: bool,
    hidden_places: usize,
    broken: Vec<String>,
}

fn flatten(value: &Value, path: &str, out: &mut BTreeMap<String, Value>) {
    match value {
        Value::Object(map) if !map.is_empty() => {
            for (key, value) in map {
                flatten(value, &format!("{path}.{key}"), out);
            }
        }
        Value::Array(list) if !list.is_empty() => {
            for (i, value) in list.iter().enumerate() {
                flatten(value, &format!("{path}[{i}]"), out);
            }
        }
        _ => {
            out.insert(path.into(), value.clone());
        }
    }
}

impl Tally {
    fn compare(&mut self, tag: &str, wanted: &str, found: &Value) {
        let mut wanted_value: Value = serde_json::from_str(wanted).unwrap();
        let found = found.clone();
        let frames = [&wanted_value, &found].map(|value| value["frame"].as_i64());
        if let [Some(wanted), Some(found)] = frames {
            *self.frame_gaps.entry(found - wanted).or_default() += 1;
            wanted_value["frame"] = found.into();
        }
        let mut found = found;
        if self.cold_gba {
            for value in [&mut wanted_value, &mut found] {
                self.hidden_places += usize::from(value["pos"].is_object());
                value["pos"] = Value::Null;
            }
        }
        self.lines += 1;
        let texts = [&wanted_value, &found].map(Value::to_string);
        let same = texts[0] == texts[1];
        self.same_text += usize::from(same);
        if !same && (self.exact || matches!(tag, "0" | "image0" | "apres")) {
            self.broken.push(tag.into());
        }
        let (mut a, mut b) = (BTreeMap::new(), BTreeMap::new());
        flatten(&wanted_value, "", &mut a);
        flatten(&found, "", &mut b);
        self.fields += a.len();
        let keys: std::collections::BTreeSet<_> = a.keys().chain(b.keys()).collect();
        for key in keys {
            if a.get(key) != b.get(key) {
                let example = format!("{tag}: mGBA {:?} / Rust {:?}", a.get(key), b.get(key));
                let entry = self.differences.entry(key.clone());
                entry.or_insert((0, example)).0 += 1;
            }
        }
    }

    fn text(&mut self, tag: &str, wanted: &str, found: &str) {
        self.lines += 1;
        self.fields += 1;
        self.same_text += usize::from(wanted == found);
        if wanted != found {
            let example = format!("mGBA {wanted} / Rust {found}");
            self.differences.insert(tag.into(), (1, example));
            self.broken.push(tag.into());
        }
    }

    fn memory(&mut self, folder: &Path, name: &str, console: &mut dyn Machine, gen2: bool) {
        let wanted = std::fs::read(folder.join(name)).unwrap();
        let mut found = ram(console, gen2);
        let mut rom = vec![0; ROM_DUMPED];
        console.read_rom(0, &mut rom);
        found.extend(rom);
        assert_eq!(wanted.len(), found.len(), "{name}");
        let gaps = wanted.iter().zip(&found).filter(|(a, b)| a != b).count();
        self.bytes.push((name.into(), gaps, found.len()));
        if gaps != 0 && matches!(name, "debut.bin" | "triches.bin") {
            self.broken.push(name.into());
        }
    }
}

fn ram(console: &mut dyn Machine, gen2: bool) -> Vec<u8> {
    let ranges: &[(u32, usize)] = if gen2 {
        &[(0xC000, 0x2000)]
    } else {
        &[(0x0200_0000, 0x40000), (0x0300_0000, 0x8000)]
    };
    let mut found = vec![];
    for (at, len) in ranges {
        let mut part = vec![0; *len];
        Console::read(console, *at, &mut part);
        found.extend(part);
    }
    found
}

fn keep_memory(name: &str, frame: usize, console: &mut dyn Machine, gen2: bool) {
    let Ok(target) = std::env::var("PKLAB_LIVE_DUMP") else {
        return;
    };
    if frame.is_multiple_of(15) || matches!(frame % 130, 1 | 11) {
        let folder = PathBuf::from(target).join(name);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join(format!("{frame}.bin")), ram(console, gen2)).unwrap();
    }
}

fn replay(folder: &Path, roms: &Path, game: &str, kind: &str) -> Tally {
    let gen2 = matches!(game, "or" | "ag" | "cr");
    let extension = if gen2 { "gbc" } else { "gba" };
    let rom = std::fs::read(roms.join(format!("{game}.{extension}"))).unwrap();
    let save = std::fs::read(roms.join(format!("{game}.sav"))).unwrap();
    let text = std::fs::read_to_string(folder.join("sortie.txt")).unwrap();
    let lines: Vec<(&str, &str)> = text.lines().filter_map(|l| l.split_once('\t')).collect();
    let keys: Vec<u32> = std::fs::read_to_string(folder.join("touches.txt"))
        .unwrap()
        .split_whitespace()
        .map(|key| key.parse().unwrap())
        .collect();
    let state = std::fs::read(folder.join("etat.ss1")).ok();
    let mut console: Box<dyn Machine> = if gen2 {
        Box::new(GameBoy::new(rom).unwrap())
    } else {
        Box::new(GameBoyAdvance::new(rom).unwrap())
    };
    let console = console.as_mut();
    let real_time = RealTime::of(folder);
    real_time.set(0);
    console.follow_clock();
    console.load_save_data(&save).unwrap();
    assert_eq!(state.is_none(), kind == "froid");
    let load = |console: &mut dyn Machine| match &state {
        Some(state) => console.load_state(state).unwrap(),
        None => console.restart(),
    };
    for _ in 0..WARM_UP {
        console.run_frame(0);
    }
    let mut reader = if gen2 {
        let mut reader = gen2::Reader::default();
        reader.budget = Budget::new(u32::MAX);
        Reader::Gen2(reader)
    } else {
        let mut reader = gen3::Reader::default();
        reader.budget = Budget::new(u32::MAX);
        Reader::Gen3(reader)
    };
    let clock = |frame: usize| START_CLOCK + frame as f64 / 60.0;
    let wanted = |tag: &str| lines.iter().find(|(known, _)| *known == tag).unwrap().1;
    let mut tally = Tally {
        exact: gen2,
        cold_gba: !gen2 && kind == "froid",
        ..Tally::default()
    };
    load(console);
    tally.compare("0", wanted("0"), &reader.snapshot(&mut *console, clock(0)));
    tally.memory(folder, "debut.bin", console, gen2);
    for frame in 1..=LAST {
        real_time.set(frame);
        console.run_frame(keys[frame - 1]);
        keep_memory(&format!("{game}_{kind}"), frame, console, gen2);
        if let Some(found) = reader.frame(&mut *console, clock(frame - 1)) {
            let tag = frame.to_string();
            tally.compare(&tag, wanted(&tag), &found);
        }
    }
    tally.memory(folder, "dernier.bin", console, gen2);
    load(console);
    let now = clock(LAST);
    let found = reader.snapshot(&mut *console, now);
    tally.compare("image0", wanted("image0"), &found);
    for (tag, wanted) in lines.iter().filter(|(tag, _)| tag.starts_with("triche ")) {
        let found = reader.request(&mut *console, &tag["triche ".len()..], now);
        tally.text(tag, &wanted.replace("|nil", "|"), &found);
    }
    let found = reader.snapshot(&mut *console, now);
    tally.compare("apres", wanted("apres"), &found);
    tally.memory(folder, "triches.bin", console, gen2);
    for frame in LAST + 1..=LAST + AFTER {
        console.run_frame(0);
        if let Some(found) = reader.frame(&mut *console, clock(frame - 1)) {
            let tag = format!("suite{frame}");
            tally.compare(&tag, wanted(&tag), &found);
        }
    }
    tally.memory(folder, "suite.bin", console, gen2);
    tally
}

#[test]
#[ignore = "needs PKLAB_LIVE_MGBA (captures) and PKLAB_LIVE_ROMS"]
fn the_bridges_in_mgba_and_this_reader_say_the_same() {
    let folder = |name| PathBuf::from(std::env::var(name).unwrap());
    let (captures, roms) = (folder("PKLAB_LIVE_MGBA"), folder("PKLAB_LIVE_ROMS"));
    let only = std::env::var("PKLAB_LIVE_ONLY").unwrap_or_default();
    let mut names: Vec<String> = std::fs::read_dir(&captures)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .filter(|name| name.contains(&only))
        .collect();
    names.sort();
    let mut failed = vec![];
    for name in names {
        let (game, kind) = name.split_once('_').unwrap();
        let tally = replay(&captures.join(&name), &roms, game, kind);
        println!(
            "{name}: {}/{} lignes identiques au texte, {} champs, {} champs differents, ecart de frame {:?}",
            tally.same_text,
            tally.lines,
            tally.fields,
            tally.differences.values().map(|(count, _)| count).sum::<usize>(),
            tally.frame_gaps
        );
        println!("   memoire {:?}", tally.bytes);
        for (field, (count, example)) in tally.differences.iter().take(14) {
            println!("   {field} x{count} {:.300}", example);
        }
        println!("   positions neutralisees {}", tally.hidden_places);
        if !tally.broken.is_empty() {
            failed.push(format!("{name}: {:?}", tally.broken));
        }
    }
    assert!(failed.is_empty(), "{failed:?}");
}
