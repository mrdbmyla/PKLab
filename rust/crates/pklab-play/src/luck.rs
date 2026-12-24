use pklab_live::console::Console;

const FAST: u32 = 0x0300_0000;
const FAST_WORDS: u32 = 0x7E00 / 4;
const MATCHED_BEFORE: u32 = 120;
const GIVE_UP: u32 = 1200;
const UNKNOWN: &str = "hasard inconnu";

const ADVANCE: &[(&[u8], u32)] = &[
    (b"BPE", 0x0300_5D80),
    (b"BPR", 0x0300_5000),
    (b"BPG", 0x0300_5000),
    (b"AXV", 0x0300_4818),
    (b"AXP", 0x0300_4818),
];

pub fn step32(value: u32) -> u32 {
    value.wrapping_mul(0x41C6_4E6D).wrapping_add(0x6073)
}

pub fn step64(value: u64) -> u64 {
    value
        .wrapping_mul(0x5D58_8B65_6C07_8965)
        .wrapping_add(0x26_9EC3)
}

fn reaches(mut from: u32, to: u32, steps: u32) -> bool {
    (0..steps).any(|_| {
        from = step32(from);
        from == to
    })
}

#[derive(Default)]
pub struct Luck {
    at: Option<u32>,
    sure: bool,
    seed: Option<u32>,
    frames: u32,
    words: Option<Vec<u32>>,
}

fn words(console: &mut dyn Console) -> Vec<u32> {
    (0..FAST_WORDS)
        .map(|i| console.load32(FAST + 4 * i))
        .collect()
}

impl Luck {
    pub fn seed_advance(&mut self, console: &mut dyn Console, seed: u32) -> Result<(), String> {
        let mut code = [0; 3];
        console.read_rom(0xAC, &mut code);
        let known = ADVANCE.iter().find(|(name, _)| *name == code);
        self.at = self.at.or(known.map(|(_, at)| *at));
        let at = self.at.ok_or(UNKNOWN)?;
        (self.seed, self.frames, self.words) = (Some(seed), 0, None);
        console.write(at, &seed.to_le_bytes());
        Ok(())
    }

    pub fn watch(&mut self, console: &mut dyn Console) {
        let Some((seed, at)) = self.seed.zip(self.at) else {
            return;
        };
        self.frames += 1;
        if self.sure {
            self.seed = None;
            return;
        }
        if self.frames < MATCHED_BEFORE {
            if reaches(seed, console.load32(at), 2000) {
                self.sure = true;
                self.seed = None;
            }
            return;
        }
        let Some(before) = self.words.take() else {
            self.words = Some(words(console));
            return;
        };
        let pairs = before.iter().zip(words(console)).zip(0..);
        let moved = pairs.filter(|((old, new), _)| *old != new && reaches(**old, *new, 40));
        let found: Vec<u32> = moved.map(|(_, i)| FAST + 4 * i).collect();
        if let [at] = found.as_slice() {
            self.at = Some(*at);
            self.sure = true;
            self.seed = None;
            console.write(*at, &seed.to_le_bytes());
        } else if self.frames > GIVE_UP {
            self.seed = None;
        }
    }
}

fn operand(rom: &[u8], operation: u8) -> Option<u16> {
    let found = rom.windows(8).find(|code| {
        matches!(code, [0xF0, 0x04, 0x47, 0xF0, at, op, 0xE0, again] if at == again && *op == operation)
    });
    found
        .and_then(|code| code.get(4))
        .map(|low| 0xFF00 | u16::from(*low))
}

pub fn seed_game_boy(console: &mut dyn Console, seed: u32) -> Result<(), String> {
    let mut rom = vec![0; 0x4000];
    console.read_rom(0, &mut rom);
    let add = operand(&rom, 0x88).ok_or(UNKNOWN)?;
    let sub = operand(&rom, 0x98).ok_or(UNKNOWN)?;
    for (at, value) in [(add, seed as u8), (sub, (seed >> 8) as u8)] {
        console.write(at.into(), &[value]);
        let mut found = [0];
        console.read(at.into(), &mut found);
        if found != [value] {
            return Err(UNKNOWN.into());
        }
    }
    Ok(())
}

const STEPS: usize = 3000;
const MOST: usize = 400_000;

fn ram_words(ram: &[u8]) -> impl Iterator<Item = u32> + Clone + '_ {
    ram.as_chunks::<4>()
        .0
        .iter()
        .map(|word| u32::from_le_bytes(*word))
}

fn found<T: Copy + PartialEq>(
    changed: impl Iterator<Item = (usize, T, T)>,
    step: impl Fn(T) -> T,
) -> Vec<usize> {
    let changed: Vec<(usize, T, T)> = changed.take(MOST + 1).collect();
    if changed.len() > MOST {
        return vec![];
    }
    let reached = changed.into_iter().filter(|(_, from, to)| {
        let mut value = *from;
        (0..STEPS).any(|_| {
            value = step(value);
            value == *to
        })
    });
    reached.map(|(word, ..)| word * 4).collect()
}

pub fn search(before: &[u8], after: &[u8], wide: bool) -> Vec<usize> {
    if !wide {
        let pairs = ram_words(before).zip(ram_words(after)).enumerate();
        let pairs = pairs.map(|(i, (old, new))| (i, old, new));
        return found(pairs.filter(|(_, old, new)| old != new), step32);
    }
    let doubles = |ram| {
        let high = ram_words(ram).skip(1);
        ram_words(ram)
            .zip(high)
            .map(|(low, high)| u64::from(high) << 32 | u64::from(low))
    };
    let pairs = doubles(before).zip(doubles(after)).enumerate();
    let pairs = pairs.map(|(i, (old, new))| (i, old, new));
    let random = |value: u64| value >> 40 != 0;
    let kept = pairs.filter(|(_, old, new)| old != new && random(*old) && random(*new));
    found(kept, step64)
}

pub fn follows(before: &[u8], after: &[u8], wide: bool, at: usize) -> bool {
    let size = if wide { 8 } else { 4 };
    let cut = |ram: &[u8]| {
        let raw = ram.get(at..at.checked_add(size)?)?;
        let mut out = [0; 8];
        out.iter_mut()
            .zip(raw)
            .for_each(|(byte, value)| *byte = *value);
        Some(u64::from_le_bytes(out))
    };
    let Some((mut value, wanted)) = cut(before).zip(cut(after)) else {
        return false;
    };
    value != wanted
        && (0..STEPS).any(|_| {
            value = if wide {
                step64(value)
            } else {
                step32(value as u32).into()
            };
            value == wanted
        })
}

pub fn confirm(likely: &mut Vec<usize>, before: &[u8], after: &[u8], wide: bool) -> Option<usize> {
    let sure = |at: &&usize| follows(before, after, wide, **at);
    let sure: Vec<usize> = likely.iter().filter(sure).copied().collect();
    if let [only] = sure.as_slice() {
        return Some(*only);
    }
    let found = search(before, after, wide);
    if !found.is_empty() {
        *likely = found;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Bench {
        ram: Vec<u8>,
        rom: Vec<u8>,
        high: Vec<u8>,
    }

    impl Bench {
        fn new() -> Self {
            Self {
                ram: vec![0; 0x8000],
                rom: vec![0; 0x4000],
                high: vec![0; 0x100],
            }
        }

        fn cell(&mut self, at: u32) -> Option<&mut u8> {
            if at >= FAST {
                self.ram.get_mut((at - FAST) as usize)
            } else {
                self.high.get_mut(at.checked_sub(0xFF00)? as usize)
            }
        }

        fn put(&mut self, at: u32, value: u32) {
            self.write(at, &value.to_le_bytes());
        }
    }

    impl Console for Bench {
        fn frame_count(&self) -> u32 {
            0
        }

        fn read(&mut self, address: u32, out: &mut [u8]) {
            for (at, byte) in (address..).zip(out) {
                *byte = self.cell(at).map_or(0, |cell| *cell);
            }
        }

        fn write(&mut self, address: u32, data: &[u8]) {
            for (at, byte) in (address..).zip(data) {
                if let Some(cell) = self.cell(at) {
                    *cell = *byte;
                }
            }
        }

        fn read_rom(&mut self, offset: usize, out: &mut [u8]) {
            out.copy_from_slice(&self.rom[offset..offset + out.len()]);
        }

        fn write_rom(&mut self, _: usize, _: &[u8]) {}
    }

    #[test]
    fn a_known_game_is_seeded_at_its_address() {
        let mut bench = Bench::new();
        bench.rom[0xAC..0xAF].copy_from_slice(b"BPE");
        let mut luck = Luck::default();
        luck.seed_advance(&mut bench, 0x1234_5678).unwrap();
        assert_eq!(bench.load32(0x0300_5D80), 0x1234_5678);
        bench.put(0x0300_5D80, step32(step32(0x1234_5678)));
        luck.watch(&mut bench);
        assert!(luck.sure && luck.seed.is_none());
    }

    #[test]
    fn a_moved_generator_is_found_and_seeded() {
        let mut bench = Bench::new();
        bench.rom[0xAC..0xAF].copy_from_slice(b"AXV");
        let mut luck = Luck::default();
        luck.seed_advance(&mut bench, 0xCAFE_F00D).unwrap();
        let (real, mut value) = (0x0300_1230, 99);
        for frame in 0..200 {
            value = step32(value);
            bench.put(real, value);
            bench.put(0x0300_4818, 7);
            bench.put(0x0300_0400, frame);
            luck.watch(&mut bench);
            if luck.sure {
                break;
            }
        }
        assert_eq!(luck.at, Some(real));
        assert_eq!(bench.load32(real), 0xCAFE_F00D);
    }

    #[test]
    fn an_unknown_game_is_refused() {
        let mut bench = Bench::new();
        let refused = Err(UNKNOWN.to_string());
        assert_eq!(Luck::default().seed_advance(&mut bench, 1), refused);
        assert_eq!(seed_game_boy(&mut bench, 1), refused);
    }

    #[test]
    fn a_game_boy_receives_both_halves() {
        let mut bench = Bench::new();
        bench.rom[0x300..0x308].copy_from_slice(&[0xF0, 0x04, 0x47, 0xF0, 0xE1, 0x88, 0xE0, 0xE1]);
        bench.rom[0x30C..0x314].copy_from_slice(&[0xF0, 0x04, 0x47, 0xF0, 0xE2, 0x98, 0xE0, 0xE2]);
        seed_game_boy(&mut bench, 0xABCD).unwrap();
        assert_eq!((bench.high[0xE1], bench.high[0xE2]), (0xCD, 0xAB));
    }

    #[test]
    fn a_chance_match_is_never_taken_for_the_ds_generator() {
        let still = vec![0; 0x4000];
        let put = |ram: &[u8], at: usize, value: u32| {
            let mut ram = ram.to_vec();
            ram[at..at + 4].copy_from_slice(&value.to_le_bytes());
            ram
        };
        let (chance, real) = (0x100, 0x2000);
        let first = put(&put(&still, chance, 5), real, 9);
        let second = put(&first, chance, step32(5));
        let mut likely = vec![];
        assert_eq!(confirm(&mut likely, &first, &second, false), None);
        assert_eq!(likely, [chance]);
        let third = put(&put(&second, chance, 77), real, step32(9));
        assert_eq!(confirm(&mut likely, &second, &third, false), None);
        assert_eq!(confirm(&mut likely, &third, &third, false), None);
        let fourth = put(&third, real, step32(step32(9)));
        assert_eq!(confirm(&mut likely, &third, &fourth, false), Some(real));
    }

    #[test]
    fn both_ds_generators_are_found_between_two_copies() {
        let mut before: Vec<u8> = (0..0x10000_u32)
            .flat_map(|i| (i % 7).to_le_bytes())
            .collect();
        before[0x1238..0x1240].copy_from_slice(&0x9ABC_DEF0_1234_5678_u64.to_le_bytes());
        before[0x2000..0x2004].copy_from_slice(&0x5555_1234_u32.to_le_bytes());
        let mut after = before.clone();
        after[0x40] ^= 1;
        let wide = (0..137).fold(0x9ABC_DEF0_1234_5678, |value, _| step64(value));
        let small = (0..2999).fold(0x5555_1234, |value, _| step32(value));
        after[0x1238..0x1240].copy_from_slice(&wide.to_le_bytes());
        after[0x2000..0x2004].copy_from_slice(&small.to_le_bytes());
        assert_eq!(search(&before, &after, true), [0x1238]);
        assert_eq!(search(&before, &after, false), [0x2000]);
        assert!(follows(&before, &after, true, 0x1238));
        assert!(follows(&before, &after, false, 0x2000));
        assert!(!follows(&before, &after, true, 0x1240));
        assert!(!follows(&before, &before, true, 0x1238));
        assert!(!follows(&before, &after, true, usize::MAX));
    }
}
