use flate2::read::GzDecoder;
use pklab_live::console::Console;
use pklab_live::{gen2, gen3};
use serde_json::Value;
use std::io::Read;

const ROM_SIZE: usize = 0x80400;
const LANES: [(u32, usize); 3] = [
    (0xC000, 0x2000),
    (0x0200_0000, 0x40000),
    (0x0300_0000, 0x8000),
];

struct Fake {
    lanes: Vec<(u32, Vec<u8>)>,
    rom: Vec<u8>,
    frames: u32,
    counters: Vec<u32>,
}

impl Fake {
    fn new(gen: u64) -> Self {
        let lanes = if gen == 2 { &LANES[..1] } else { &LANES[1..] };
        Self {
            lanes: lanes
                .iter()
                .map(|(at, size)| (*at, vec![0; *size]))
                .collect(),
            rom: vec![0; ROM_SIZE],
            frames: 0,
            counters: vec![],
        }
    }

    fn cell(&mut self, address: u32) -> Option<&mut u8> {
        self.lanes.iter_mut().find_map(|(at, bytes)| {
            let offset = address.checked_sub(*at)?;
            bytes.get_mut(offset as usize)
        })
    }
}

impl Console for Fake {
    fn frame_count(&self) -> u32 {
        self.frames
    }

    fn read(&mut self, address: u32, out: &mut [u8]) {
        for (at, byte) in (0..).zip(out) {
            *byte = self.cell(address.wrapping_add(at)).map_or(0, |cell| *cell);
        }
    }

    fn write(&mut self, address: u32, data: &[u8]) {
        for (at, byte) in (0..).zip(data) {
            if let Some(cell) = self.cell(address.wrapping_add(at)) {
                *cell = *byte;
            }
        }
    }

    fn read_rom(&mut self, offset: usize, out: &mut [u8]) {
        for (at, byte) in (offset..).zip(out) {
            *byte = self.rom.get(at).copied().unwrap_or_default();
        }
    }

    fn write_rom(&mut self, offset: usize, data: &[u8]) {
        self.rom[offset..offset + data.len()].copy_from_slice(data);
    }
}

enum Reader {
    Gen2(gen2::Reader),
    Gen3(gen3::Reader),
}

fn unhex(text: &Value) -> Vec<u8> {
    let text = text.as_str().unwrap();
    let pairs = (0..text.len()).step_by(2);
    pairs
        .map(|at| u8::from_str_radix(&text[at..at + 2], 16).unwrap())
        .collect()
}

fn fingerprint(data: &[u8]) -> String {
    let words = data.chunks(8).map(|part| {
        let mut word = [0; 8];
        word[..part.len()].copy_from_slice(part);
        u64::from_le_bytes(word)
    });
    let mix = |value: u64, word: u64| (value ^ word).wrapping_mul(0x0100_0000_01B3);
    format!("{:016x}", words.fold(0xCBF2_9CE4_8422_2325, mix))
}

fn replay(case: &Value) -> Vec<String> {
    let gen = case["gen"].as_u64().unwrap();
    let mut console = Fake::new(gen);
    let mut reader = if gen == 2 {
        Reader::Gen2(gen2::Reader::default())
    } else {
        Reader::Gen3(gen3::Reader::default())
    };
    let mut now = case["start"].as_f64().unwrap();
    let mut asked: Option<String> = None;
    let mut opened = false;
    let mut out = vec![];
    for step in case["steps"].as_array().unwrap() {
        let number = |i: usize| step[i].as_u64().unwrap();
        match step[0].as_str().unwrap() {
            "rom" => console.write_rom(number(1) as usize, &unhex(&step[2])),
            "romfile" => {
                let rom = std::fs::read(step[1].as_str().unwrap()).unwrap();
                console.rom.copy_from_slice(&rom[..ROM_SIZE]);
            }
            "title" => {
                let at = if gen == 2 { 0x134 } else { 0xAC };
                console.write_rom(at, step[1].as_str().unwrap().as_bytes());
            }
            "set" => console.write(number(1) as u32, &unhex(&step[2])),
            "file" => {
                let raw = std::fs::read(step[1].as_str().unwrap()).unwrap();
                let mut raw = raw.as_slice();
                for (_, lane) in &mut console.lanes {
                    let (part, rest) = raw.split_at(lane.len());
                    lane.copy_from_slice(part);
                    raw = rest;
                }
            }
            "counter" => console.counters.push(number(1) as u32),
            "ask" => asked = Some(step[1].as_str().unwrap().into()),
            "frames" => {
                if let (Reader::Gen3(reader), false) = (&mut reader, opened) {
                    reader.snapshot(&mut console, now);
                }
                opened = true;
                for _ in 0..number(1) {
                    now += step[2].as_f64().unwrap();
                    console.frames += 1;
                    for at in console.counters.clone() {
                        let next = console.load32(at).wrapping_add(1);
                        console.write(at, &next.to_le_bytes());
                    }
                    let shown = match &mut reader {
                        Reader::Gen2(reader) => {
                            reader.frame(&mut console, now).map(|s| s.to_json())
                        }
                        Reader::Gen3(reader) => {
                            reader.frame(&mut console, now).map(|s| s.to_json())
                        }
                    };
                    let Some(shown) = shown else { continue };
                    out.push(shown.to_string());
                    let Some(text) = asked.take() else { continue };
                    let answer = match &mut reader {
                        Reader::Gen2(reader) => reader.request(&mut console, &text),
                        Reader::Gen3(reader) => reader.request(&mut console, &text, now),
                    };
                    out.push(match answer {
                        Ok(detail) => format!("ok:{detail}"),
                        Err(detail) => format!("error:{detail}"),
                    });
                }
            }
            "memory" => {
                let mut all: Vec<u8> = vec![];
                for (_, lane) in &console.lanes {
                    all.extend(lane);
                }
                all.extend(&console.rom);
                out.push(fingerprint(&all));
            }
            other => panic!("{other}"),
        }
    }
    out
}

#[test]
fn the_same_memory_gives_the_text_of_the_lua_bridges() {
    let raw = match std::env::var("PKLAB_LIVE_BRIDGES") {
        Ok(path) => std::fs::read(path).unwrap(),
        Err(_) => include_bytes!("data/live_bridges.json.gz").to_vec(),
    };
    let mut text = String::new();
    GzDecoder::new(&raw[..]).read_to_string(&mut text).unwrap();
    let cases: Vec<Value> = serde_json::from_str(&text).unwrap();
    let (mut total, mut wrong) = (0, vec![]);
    for (number, case) in cases.iter().enumerate() {
        let found = replay(case);
        let wanted = case["wanted"].as_array().unwrap();
        total += wanted.len();
        if wanted.len() != found.len() {
            wrong.push(format!("cas {number}: {} / {}", wanted.len(), found.len()));
            continue;
        }
        for (i, (wanted, found)) in wanted.iter().zip(&found).enumerate() {
            if wanted != found {
                let name = &case["name"];
                wrong.push(format!(
                    "cas {number} {name} sortie {i}\n  Lua  {wanted}\n  Rust {found}"
                ));
                break;
            }
        }
    }
    println!(
        "{} cas, {total} sorties comparees, {} cas differents",
        cases.len(),
        wrong.len()
    );
    let shown = wrong.iter().take(4).cloned().collect::<Vec<_>>().join("\n");
    assert!(wrong.is_empty(), "{shown}");
}
