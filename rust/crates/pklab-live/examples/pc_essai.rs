use pklab_emu::{gb::GameBoy, gba::GameBoyAdvance, key, Emulator};
use pklab_live::{console::Console, gen2, gen3};
use std::collections::BTreeMap;

trait Machine: Emulator + Console {}
impl<T: Emulator + Console> Machine for T {}

enum Eye {
    Two(gen2::Reader),
    Three(gen3::Reader),
}

struct Play {
    core: Box<dyn Machine>,
    eye: Eye,
    now: f64,
    out: String,
    seen: serde_json::Value,
    marks: BTreeMap<String, Vec<u8>>,
}

impl Play {
    fn new(rom: Vec<u8>, advance: bool, save: &[u8], out: String) -> Self {
        let mut core: Box<dyn Machine> = if advance {
            Box::new(GameBoyAdvance::new(rom).unwrap())
        } else {
            Box::new(GameBoy::new(rom).unwrap())
        };
        core.load_save_data(save).unwrap();
        let eye = if advance {
            Eye::Three(Default::default())
        } else {
            Eye::Two(Default::default())
        };
        Self {
            core,
            eye,
            now: 0.0,
            out,
            seen: serde_json::Value::Null,
            marks: BTreeMap::new(),
        }
    }

    fn hold(&mut self, keys: u32, frames: u32) {
        for _ in 0..frames {
            self.core.run_frame(keys);
            self.core.take_audio(&mut vec![]);
            self.now += 1.0 / 59.7;
            let core: &mut dyn Machine = &mut *self.core;
            let seen = match &mut self.eye {
                Eye::Two(reader) => reader.frame(core, self.now).map(|shown| shown.to_json()),
                Eye::Three(reader) => reader.frame(core, self.now).map(|shown| shown.to_json()),
            };
            self.seen = seen.unwrap_or(std::mem::take(&mut self.seen));
        }
    }

    fn ask(&mut self, text: &str) -> Result<String, String> {
        let core: &mut dyn Machine = &mut *self.core;
        match &mut self.eye {
            Eye::Two(reader) => reader.request(core, text),
            Eye::Three(reader) => reader.request(core, text, self.now),
        }
    }

    fn shot(&self, name: &str) {
        let frame = self.core.frame();
        let mut out = format!("P6 {} {} 255\n", frame.width, frame.height).into_bytes();
        for pixel in frame.pixels {
            out.extend([(pixel >> 16) as u8, (pixel >> 8) as u8, *pixel as u8]);
        }
        std::fs::write(format!("{}_{name}.ppm", self.out), out).unwrap();
    }

    fn step(&mut self, word: &str) {
        let (name, value) = word.split_once(':').unwrap_or((word, ""));
        let count = || value.parse().unwrap_or(30);
        let keys = match name {
            "a" => key::A,
            "b" => key::B,
            "start" => key::START,
            "select" => key::SELECT,
            "up" => key::UP,
            "down" => key::DOWN,
            "left" => key::LEFT,
            "right" => key::RIGHT,
            "wait" => return self.hold(0, count()),
            "hold_up" => return self.hold(key::UP, count()),
            "hold_down" => return self.hold(key::DOWN, count()),
            "hold_left" => return self.hold(key::LEFT, count()),
            "hold_right" => return self.hold(key::RIGHT, count()),
            "shot" => return self.shot(value),
            "ask" => return println!("ask {value} -> {:?}", self.ask(value)),
            "ready" => {
                let mut tries = 0;
                while tries < 600 {
                    tries += 1;
                    if self.ask("pc").is_ok() {
                        break;
                    }
                    self.hold(0, 1);
                }
                return println!("pc en {tries} images");
            }
            "scan" => {
                let mut free = 0;
                for _ in 0..count() {
                    self.hold(0, 1);
                    let kept = self.core.save_state().unwrap();
                    free += u32::from(self.ask("pc").is_ok());
                    self.core.load_state(&kept).unwrap();
                }
                return println!("libre {free}/{}", count());
            }
            "peek" => {
                let (at, size) = value.split_once(',').unwrap();
                let mut out = vec![0; size.parse().unwrap()];
                Console::read(
                    &mut *self.core,
                    u32::from_str_radix(at, 16).unwrap(),
                    &mut out,
                );
                return println!("{at} {out:02x?}");
            }
            "poke" => {
                let (at, data) = value.split_once(',').unwrap();
                let data: Vec<u8> = (0..data.len())
                    .step_by(2)
                    .map(|i| u8::from_str_radix(&data[i..i + 2], 16).unwrap())
                    .collect();
                return Console::write(
                    &mut *self.core,
                    u32::from_str_radix(at, 16).unwrap(),
                    &data,
                );
            }
            "clone" => return self.twin(),
            "open" => {
                for tries in 0..90 {
                    match self.ask("pc") {
                        Ok(_) => return println!("ouvert apres {tries} images"),
                        Err(why) if tries == 89 => println!("refus: {why}"),
                        Err(_) => self.hold(0, 1),
                    }
                }
                return;
            }
            "pokep" => {
                let parts: Vec<&str> = value.split(',').collect();
                let number = |i: usize| u32::from_str_radix(parts[i], 16).unwrap();
                let base = Console::load32(&mut *self.core, number(0));
                let data: Vec<u8> = (0..parts[2].len())
                    .step_by(2)
                    .map(|i| u8::from_str_radix(&parts[2][i..i + 2], 16).unwrap())
                    .collect();
                return Console::write(&mut *self.core, base + number(1), &data);
            }
            "fuzz" => return self.fuzz(count()),
            "copy" => {
                let parts: Vec<&str> = value.split(',').collect();
                let number = |i: usize| u32::from_str_radix(parts[i], 16).unwrap();
                let mut data = vec![0; number(2) as usize];
                Console::read_work_ram(&mut *self.core, number(0), &mut data);
                return Console::write_work_ram(&mut *self.core, number(1), &data);
            }
            "seen" => return println!("{} pos={} equipe={}", value, self.seen["pos"], self.team()),
            "savefile" => {
                let save = self.core.save_data().unwrap();
                return std::fs::write(format!("{}_{value}.sav", self.out), save).unwrap();
            }
            "state" => {
                let kept = self.core.save_state().unwrap();
                self.marks.insert(value.into(), kept);
                return;
            }
            "load" => return self.core.load_state(&self.marks[value]).unwrap(),
            _ => panic!("{word}"),
        };
        self.hold(keys, 5);
        self.hold(0, count());
    }

    fn twin(&mut self) {
        let layout = self.ask("livelayout").unwrap();
        let core = &mut *self.core;
        let (spans, count) = if let Eye::Two(_) = self.eye {
            let at = if layout == "CRYSTAL" { 0xDCD7 } else { 0xDA22 };
            let listed = vec![
                (at + 1, 1),
                (at + 8, 48),
                (at + 0x128, 11),
                (at + 0x16A, 11),
            ];
            Console::write_work_ram(core, at + 3, &[0xFF]);
            (listed, at)
        } else {
            let found: Vec<u32> = layout
                .split(',')
                .map(|at| u32::from_str_radix(at, 16).unwrap())
                .collect();
            (vec![(found[2], 100)], found[3])
        };
        for (at, size) in spans {
            let mut data = vec![0; size as usize];
            Console::read_work_ram(core, at, &mut data);
            if size == 100 {
                data[8..14].copy_from_slice(&[0xBC, 0xBD, 0xBE, 0xBF, 0xC0, 0xFF]);
            }
            if at == count + 0x16A {
                data[..6].copy_from_slice(&[0x81, 0x82, 0x83, 0x84, 0x85, 0x50]);
            }
            Console::write_work_ram(core, at + size, &data);
        }
        Console::write_work_ram(core, count, &[2]);
    }

    fn open_now(&mut self) -> bool {
        let kept = self.core.save_state().unwrap();
        let mut free = false;
        for _ in 0..12 {
            free |= self.ask("pc").is_ok();
            if free {
                break;
            }
            self.hold(0, 1);
        }
        self.core.load_state(&kept).unwrap();
        free
    }

    fn place(&self) -> String {
        self.seen["pos"].to_string()
    }

    fn fuzz(&mut self, rounds: u32) {
        let (mut dice, mut opened, mut refused, mut stuck, mut moved, mut inside) =
            (0x2545_F491_u32, 0, 0, 0, 0, 0);
        let start = self.core.save_state().unwrap();
        for round in 0..rounds {
            self.core.load_state(&start).unwrap();
            self.hold(0, round % 7);
            let mut roll = |most: u32| {
                dice ^= dice << 13;
                dice ^= dice >> 17;
                dice ^= dice << 5;
                dice % most
            };
            let ways = [
                key::LEFT,
                key::RIGHT,
                key::UP,
                key::DOWN,
                key::START,
                key::A,
                key::B | key::LEFT,
                0,
            ];
            for _ in 0..roll(4) {
                self.hold(ways[roll(8) as usize], 1 + roll(40));
            }
            let way = ways[roll(8) as usize];
            self.hold(way, 1 + roll(40));
            if self.ask("pc").is_err() {
                refused += 1;
                continue;
            }
            opened += 1;
            let before = self.place();
            self.hold(way, 3);
            self.hold(0, 70);
            inside += u32::from(!self.open_now());
            for _ in 0..8 {
                if self.open_now() {
                    break;
                }
                self.hold(key::B, 4);
                self.hold(0, 60);
            }
            if !self.open_now() {
                stuck += 1;
                self.shot(&format!("bloque{round}"));
                continue;
            }
            for way in [key::LEFT, key::RIGHT, key::UP, key::DOWN] {
                self.hold(way, 30);
                self.hold(0, 30);
                if self.place() != before {
                    moved += 1;
                    break;
                }
            }
        }
        println!("fuzz {rounds}: ouverts {opened} dont menu present {inside}, refus {refused}, bloques {stuck}, remarche {moved}");
    }

    fn team(&self) -> String {
        let mons = self.seen["player"].as_array().cloned().unwrap_or_default();
        let mons = mons
            .iter()
            .map(|mon| format!("{}@{}", mon["species"], mon["level"]));
        mons.collect::<Vec<_>>().join(",")
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let (rom, save, out) = (
        args.next().unwrap(),
        args.next().unwrap(),
        args.next().unwrap(),
    );
    let advance = rom.ends_with(".gba");
    let mut play = Play::new(
        std::fs::read(rom).unwrap(),
        advance,
        &std::fs::read(save).unwrap(),
        out,
    );
    for word in args.flat_map(|arg| arg.split_whitespace().map(String::from).collect::<Vec<_>>()) {
        play.step(&word);
    }
}
