use chrono::{NaiveDate, NaiveDateTime, TimeDelta};
use pklab_emu::nds::{NintendoDs, SAVE_SIZE, TOP_SCREEN};
use pklab_emu::{key, Emulator, Error};
use std::sync::{Arc, Mutex};

const CODE: usize = 0x8000;
const ARM7: usize = 0x9000;
const DATA: u32 = 0x0200_0800;
const OUT: u32 = 0x0210_0000;
const OUT7: u32 = 0x0220_0000;

fn put(rom: &mut [u8], offset: usize, value: u32) {
    rom[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

#[derive(Default)]
struct Program(Vec<u32>);

impl Program {
    fn set(&mut self, register: u32, value: u32) {
        self.0
            .extend([0xE59F_0000 | register << 12, 0xEA00_0000, value]);
    }

    fn call(&mut self, number: u32, arguments: [u32; 4]) {
        for (register, value) in (0..).zip(arguments) {
            self.set(register, value);
        }
        self.0.push(0xEF00_0000 | number << 16);
    }

    fn store(&mut self, register: u32, address: u32) {
        self.set(4, address);
        self.0.push(0xE584_0000 | register << 12);
    }
}

fn rom(code: &[u8; 4], arm9: &Program, arm7: &Program, data: &[u8]) -> Vec<u8> {
    let mut rom = vec![0; 0x2_0000];
    rom[..7].copy_from_slice(b"PM_TEST");
    rom[12..16].copy_from_slice(code);
    for (field, start, target) in [(0x20, CODE, 0x0200_0000), (0x30, ARM7, 0x0238_0000)] {
        put(&mut rom, field, start as u32);
        put(&mut rom, field + 4, target);
        put(&mut rom, field + 8, target);
        put(&mut rom, field + 12, 0x1000);
    }
    for (program, start) in [(arm9, CODE), (arm7, ARM7)] {
        for (i, value) in program.0.iter().chain(&[0xEAFF_FFFE]).enumerate() {
            put(&mut rom, start + i * 4, *value);
        }
        assert!(program.0.len() * 4 < 0x800);
    }
    rom[CODE + 0x800..CODE + 0x800 + data.len()].copy_from_slice(data);
    rom
}

fn noon() -> NaiveDateTime {
    NaiveDate::from_ymd_opt(2026, 12, 24)
        .unwrap()
        .and_hms_opt(12, 0, 0)
        .unwrap()
}

fn start(rom: Vec<u8>) -> NintendoDs {
    NintendoDs::with_clock(Arc::new(rom), Box::new(noon)).unwrap()
}

fn idle() -> Vec<u8> {
    rom(b"ADAF", &Program::default(), &Program::default(), &[])
}

fn read(core: &mut NintendoDs, address: u32, size: usize) -> Vec<u8> {
    let mut out = vec![0; size];
    core.read(address, &mut out);
    out
}

struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn bytes(&mut self, size: usize) -> Vec<u8> {
        (0..size).map(|_| (self.next() >> 32) as u8).collect()
    }
}

#[test]
fn bios_calls_of_both_processors() {
    let mut data = vec![0; 0x100];
    data[..8].copy_from_slice(&[1, 2, 3, 4, 5, 6, 7, 8]);
    data[0x10..0x1C].copy_from_slice(&[0x10, 10, 0, 0, 0x20, b'a', b'b', 0x40, 1, b'c', 0, 0]);
    data[0x20..0x2A].copy_from_slice(&[0x30, 7, 0, 0, 0x81, b'x', 0x02, b'1', b'2', b'3']);
    data[0x30..0x38].copy_from_slice(&[0x81, 4, 0, 0, 5, 1, 1, 0xFF]);
    data[0x40..0x4A].copy_from_slice(&[0x82, 6, 0, 0, 0xFF, 0, 1, 0, 0, 0x80]);
    data[0x50..0x52].copy_from_slice(&[0b1110_0100, 0x1B]);
    data[0x58..0x60].copy_from_slice(&[2, 0, 2, 8, 0x10, 0, 0, 0]);
    data[0x60..0x68].copy_from_slice(&[2, 0, 2, 8, 0x10, 0, 0, 0x80]);
    let mut arm9 = Program::default();
    arm9.call(0x0B, [DATA, OUT, 4, 0]);
    arm9.call(0x0B, [DATA, OUT + 0x10, 1 << 24 | 1 << 26 | 3, 0]);
    arm9.call(0x0C, [DATA, OUT + 0x20, 1 << 24 | 8, 0]);
    arm9.call(0x16, [DATA + 0x30, OUT + 0xA0, 0, 0]);
    arm9.call(0x18, [DATA + 0x40, OUT + 0xB0, 0, 0]);
    let mut arm7 = Program::default();
    for (program, out) in [(&mut arm9, OUT), (&mut arm7, OUT7)] {
        program.call(0x09, [0x8000_0000, u32::MAX, 0, 0]);
        for (register, offset) in [(0, 0x40), (1, 0x44), (3, 0x48)] {
            program.store(register, out + offset);
        }
        program.call(0x11, [DATA + 0x10, out + 0x50, 0, 0]);
        program.call(0x14, [DATA + 0x20, out + 0x60, 0, 0]);
        program.call(0x10, [DATA + 0x50, out + 0x70, DATA + 0x58, 0]);
        program.call(0x10, [DATA + 0x50, out + 0x80, DATA + 0x60, 0]);
    }
    let mut core = start(rom(b"ADAF", &arm9, &arm7, &data));
    for _ in 0..3 {
        core.run_frame(0);
    }
    assert!(!core.is_stopped());
    let mut at = |address, size| read(&mut core, address, size);
    assert_eq!(at(OUT, 10), [1, 2, 3, 4, 5, 6, 7, 8, 0, 0]);
    assert_eq!(at(OUT + 0x10, 13), [1, 2, 3, 4, 1, 2, 3, 4, 1, 2, 3, 4, 0]);
    assert_eq!(at(OUT + 0x20, 32), [1, 2, 3, 4].repeat(8));
    assert_eq!(at(OUT + 0xA0, 5), [5, 6, 7, 6, 0]);
    assert_eq!(at(OUT + 0xB0, 7), [0xFF, 0, 0, 1, 0, 0x81, 0]);
    for out in [OUT, OUT7] {
        assert_eq!(at(out + 0x40, 4), 0x8000_0000u32.to_le_bytes());
        assert_eq!(at(out + 0x44, 4), [0; 4]);
        assert_eq!(at(out + 0x48, 4), 0x8000_0000u32.to_le_bytes());
        assert_eq!(at(out + 0x50, 11), *b"ababababac\0");
        assert_eq!(at(out + 0x60, 8), *b"xxxx123\0");
        assert_eq!(at(out + 0x70, 8), [0, 17, 18, 19, 19, 18, 17, 0]);
        assert_eq!(at(out + 0x80, 8), [16, 17, 18, 19, 19, 18, 17, 16]);
    }
}

fn shifted(kind: u32, value: u32, amount: u32, carry: bool) -> (u32, bool) {
    let amount = amount & 0xFF;
    let (wide, signed) = (u64::from(value), i64::from(value as i32));
    let by = amount.min(63);
    match (kind, amount) {
        (_, 0) => (value, carry),
        (0, _) => ((wide << by) as u32, wide << by >> 32 & 1 != 0),
        (1, _) => ((wide >> by) as u32, wide >> (by - 1) & 1 != 0),
        (2, _) => ((signed >> by) as u32, signed >> (by - 1) & 1 != 0),
        _ => {
            let result = value.rotate_right(amount);
            (result, result >> 31 != 0)
        }
    }
}

#[test]
fn only_the_low_byte_of_a_register_shifts() {
    const VALUE: u32 = 0x8765_4321;
    const FLAGS: u32 = 0xE000_0000;
    let amounts = [
        1,
        0,
        31,
        32,
        33,
        0x100,
        0x101,
        0x120,
        0x1FF,
        0x8000_0004,
        0xFFFF_FF08,
    ];
    let mut expected = vec![];
    let mut carry = false;
    for amount in amounts {
        expected.extend((0..4).map(|kind| shifted(kind, VALUE, amount, false).0));
        for kind in 0..4 {
            let (result, out) = shifted(kind, VALUE, amount, carry);
            carry = out;
            let zero = u32::from(result == 0) << 30;
            let flags = result & 0x8000_0000 | zero | u32::from(carry) << 29;
            expected.extend([result, flags]);
        }
    }
    let program = |out: u32| {
        let mut program = Program::default();
        program.set(1, VALUE);
        program.set(4, out);
        for amount in amounts {
            program.set(2, amount);
            for kind in 0..4 {
                program.0.extend([0xE1A0_0211 | kind << 5, 0xE484_0004]);
            }
            for kind in 0..4 {
                program.0.extend([
                    0xE1B0_0211 | kind << 5,
                    0xE10F_3000,
                    0xE484_0004,
                    0xE484_3004,
                ]);
            }
        }
        program
    };
    let mut core = start(rom(b"ADAF", &program(OUT), &program(OUT7), &[]));
    core.run_frame(0);
    core.run_frame(0);
    for out in [OUT, OUT7] {
        let words = read(&mut core, out, expected.len() * 4);
        for (i, (word, expected)) in words.chunks(4).zip(&expected).enumerate() {
            let word = u32::from_le_bytes(word.try_into().unwrap());
            let is_flags = i % 12 >= 4 && i % 12 % 2 == 1;
            let word = if is_flags { word & FLAGS } else { word };
            let amount = amounts[i / 12];
            assert_eq!(word, *expected, "{out:#x}, {amount:#x}, word {}", i % 12);
        }
    }
}

#[test]
fn a_halted_processor_is_at_rest() {
    let mut working = start(idle());
    let mut halted = Program::default();
    halted.0.push(0xEE07_0F90);
    let mut waiting = start(rom(b"ADAF", &halted, &Program::default(), &[]));
    for core in [&mut working, &mut waiting] {
        core.run_frame(0);
        core.run_frame(0);
    }
    assert!(!working.is_resting());
    assert!(waiting.is_resting());
}

#[test]
fn a_busy_processor_is_followed_until_it_rests() {
    let mut busy = Program::default();
    busy.set(0, 400_000);
    busy.0.extend([0xE250_0001, 0x1AFF_FFFD, 0xEE07_0F90]);
    let mut core = start(rom(b"ADAF", &busy, &Program::default(), &[]));
    core.run_frame(0);
    assert!(!core.is_resting());
    let waits = (0..600).position(|_| core.rest());
    assert!(waits.is_some_and(|waits| waits > 0), "{waits:?}");
    assert!(core.is_resting() && core.rest());
    core.run_frame(0);
    assert!(core.is_resting() && !core.is_stopped());
    let mut core = start(idle());
    assert!(!(0..3).any(|_| core.rest()) && !core.is_stopped());
}

#[test]
fn screens_audio_and_memory() {
    let mut core = start(idle());
    let mut audio = vec![];
    for _ in 0..60 {
        core.set_touch(Some((255, 255)));
        core.set_microphone(&[1000; 735]);
        core.run_frame(key::A | key::X | key::Y | 0xFFFF_0000);
        core.take_audio(&mut audio);
    }
    assert!(!core.is_stopped());
    let expected = core.audio_rate() as usize * 2;
    assert!(
        audio.len().abs_diff(expected) < expected / 50,
        "{}",
        audio.len()
    );
    let frame = core.frame();
    assert_eq!((frame.width, frame.height), (256, 384));
    assert_eq!(frame.pixels.len(), TOP_SCREEN * 2);
    core.write(0x0230_0000, &[1, 2, 3]);
    assert_eq!(read(&mut core, 0x0230_0000, 3), [1, 2, 3]);
    assert_eq!(read(&mut core, 0x0270_0000, 3), [1, 2, 3]);
    core.write(0x02FF_FFFF, &[9, 9]);
    assert_eq!(read(&mut core, 0x02FF_FFFF, 2), [9, 0]);
    core.write(u32::MAX, &[7; 4]);
    assert_eq!(read(&mut core, u32::MAX, 4), [0; 4]);
}

#[test]
fn block_reads_match_byte_reads_at_every_edge() {
    let mut core = start(idle());
    let mut random = Random(7);
    for address in [0x0200_0000, 0x023F_FF80] {
        let data = random.bytes(0x80);
        core.write(address, &data);
    }
    for start in [
        0x0200_0001,
        0x023F_FFC3,
        0x02FF_FFC1,
        0x01FF_FFC5,
        0xFFFF_FFF0,
        0x0300_0000,
    ] {
        let block = read(&mut core, start, 0x7F);
        let bytes: Vec<u8> = (0..0x7F)
            .flat_map(|i| read(&mut core, start.wrapping_add(i), 1))
            .collect();
        assert_eq!(block, bytes, "{start:#x}");
    }
    assert!(read(&mut core, 0x023F_FFC3, 0x7F).iter().any(|b| *b != 0));
    let whole = read(&mut core, 0x0200_0000, 0x80_0000);
    assert!(whole[..0x40_0000] == whole[0x40_0000..]);
    assert!(read(&mut core, 0x0200_0000, 0).is_empty());
}

#[test]
fn save_is_kept_byte_for_byte_and_bad_sizes_are_refused() {
    let mut core = start(idle());
    assert!(core.save_data().unwrap() == [0xFF; SAVE_SIZE]);
    let save = Random(5).bytes(SAVE_SIZE);
    core.load_save_data(&save).unwrap();
    for size in [
        0,
        1,
        512,
        SAVE_SIZE / 2,
        SAVE_SIZE - 1,
        SAVE_SIZE + 1,
        SAVE_SIZE * 2,
    ] {
        assert_eq!(
            core.load_save_data(&vec![0; size]),
            Err(Error::BadSaveSize {
                expected: SAVE_SIZE,
                got: size
            })
        );
    }
    core.run_frame(0);
    assert!(core.save_data().unwrap() == save);
}

#[test]
fn infrared_follows_the_game_code() {
    let none = Program::default();
    for (code, infrared) in [
        (b"ADAF", false),
        (b"CPUF", false),
        (b"IPGF", true),
        (b"IRAF", true),
        (b"IREF", true),
    ] {
        assert_eq!(start(rom(code, &none, &none, &[])).has_infrared(), infrared);
    }
}

#[test]
fn state_replays_identically() {
    let mut counter = Program::default();
    counter.set(5, OUT);
    counter.0.extend([0xE286_6001, 0xE585_6000, 0xEAFF_FFFC]);
    let mut core = start(rom(b"ADAF", &counter, &Program::default(), &[]));
    core.run_frame(0);
    let state = core.save_state().unwrap();
    let mut results = vec![];
    for _ in 0..2 {
        for _ in 0..5 {
            core.run_frame(key::B);
        }
        results.push(core.save_state().unwrap());
        core.load_state(&state).unwrap();
    }
    assert!(results[0] == results[1] && results[0] != state);
}

#[test]
fn hostile_states_are_refused_and_change_nothing() {
    let mut core = start(idle());
    core.run_frame(0);
    let state = core.save_state().unwrap();
    let mut random = Random(11);
    for size in [0, 7, 8, 19, 20, 21, 4096, state.len() - 1] {
        assert!(core.load_state(&state[..size]).is_err());
        assert!(core.load_state(&random.bytes(size)).is_err());
    }
    for _ in 0..10 {
        let mut bad = state.clone();
        bad[random.next() as usize % state.len()] ^= 0x10;
        assert!(core.load_state(&bad).is_err());
    }
    let mut unreadable = state[..5000].to_vec();
    let mut crc = flate2::Crc::new();
    crc.update(&unreadable[20..]);
    unreadable[16..20].copy_from_slice(&crc.sum().to_le_bytes());
    assert_eq!(
        core.load_state(&unreadable),
        Err(Error::BadState("unreadable state"))
    );
    assert!(core.save_state().unwrap() == state);
    let none = Program::default();
    let mut other = start(rom(b"CPUF", &none, &none, &[]));
    assert_eq!(
        other.load_state(&state),
        Err(Error::BadState("state of another game"))
    );
}

#[test]
fn hostile_roms_never_panic() {
    let refused = |rom: Vec<u8>| NintendoDs::new(Arc::new(rom)).is_err();
    let mut random = Random(77);
    for size in [0, 1, 0x16F, 0x170, 0x3FFF, 0x4000, 0x2_0000] {
        assert!(refused(vec![0; size]));
        assert!(refused(vec![0xFF; size]));
        assert!(refused(random.bytes(size)));
    }
    let good = idle();
    assert!(refused(good[..0x9800].to_vec()));
    for field in [0x20, 0x24, 0x28, 0x2C, 0x30, 0x34, 0x38, 0x3C, 0x80] {
        let mut bad = good.clone();
        put(&mut bad, field, 0xFFFF_FFF0);
        assert!(refused(bad), "{field:#x}");
    }
    for _ in 0..40 {
        let mut noise = good.clone();
        let code = random.bytes(0x2000);
        noise[CODE..CODE + 0x2000].copy_from_slice(&code);
        let Ok(mut core) = NintendoDs::new(Arc::new(noise)) else {
            continue;
        };
        for _ in 0..5 {
            core.run_frame(random.next() as u32);
        }
        assert_eq!(core.save_data().unwrap().len(), SAVE_SIZE);
        assert_eq!(core.frame().pixels.len(), TOP_SCREEN * 2);
    }
}

#[test]
fn unaligned_rom_size_reads_zero_past_its_end() {
    let mut odd = idle();
    odd.truncate(0x1_2345);
    let mut core = start(odd);
    core.run_frame(0);
    assert!(!core.is_stopped());
}

fn half_words(program: &mut Program, address: u32, values: &[u8]) {
    program.set(4, address);
    for value in values {
        program
            .0
            .extend([0xE3A0_0000 | u32::from(*value), 0xE1C4_00B0]);
    }
}

fn sleeper(wake: u32, prepare: impl FnOnce(&mut Program)) -> Vec<u8> {
    let mut counter = Program::default();
    counter.set(5, OUT);
    counter.0.extend([0xE286_6001, 0xE585_6000, 0xEAFF_FFFC]);
    let mut arm7 = Program::default();
    prepare(&mut arm7);
    arm7.set(0, wake);
    arm7.store(0, 0x0400_0210);
    arm7.call(0x07, [0; 4]);
    arm7.set(4, 0x0400_0214);
    arm7.0.push(0xE594_1000);
    arm7.store(1, OUT7);
    rom(b"ADAF", &counter, &arm7, &[])
}

fn count(core: &mut NintendoDs) -> u32 {
    u32::from_le_bytes(read(core, OUT, 4).try_into().unwrap())
}

fn asleep(core: &mut NintendoDs, keys: u32) -> bool {
    core.run_frame(keys);
    let before = count(core);
    for _ in 0..5 {
        core.run_frame(keys);
    }
    let frozen = core.is_sleeping();
    assert!(!core.is_stopped());
    assert_eq!(count(core) == before, frozen);
    assert_eq!(read(core, OUT7, 4) == [0; 4], frozen);
    frozen
}

fn woken_by(core: &mut NintendoDs) -> u32 {
    u32::from_le_bytes(read(core, OUT7, 4).try_into().unwrap())
}

#[test]
fn sleep_ends_when_the_lid_opens() {
    let mut core = start(sleeper(1 << 22, |_| {}));
    core.set_lid_closed(true);
    assert!(asleep(&mut core, 0));
    assert!(asleep(&mut core, key::A | key::START));
    let state = core.save_state().unwrap();
    core.set_lid_closed(false);
    assert!(!asleep(&mut core, 0));
    assert_eq!(woken_by(&mut core), 1 << 22);
    core.load_state(&state).unwrap();
    assert!(core.is_sleeping());
    assert!(!asleep(&mut core, 0));
    let mut other = start(sleeper(1 << 22, |_| {}));
    other.set_lid_closed(true);
    other.load_state(&state).unwrap();
    assert!(asleep(&mut other, 0));
}

#[test]
fn sleep_ends_on_the_chosen_key() {
    let mut core = start(sleeper(1 << 12, |arm7| {
        arm7.set(0, 0x4008 << 16);
        arm7.store(0, 0x0400_0130);
    }));
    assert!(asleep(&mut core, 0));
    assert!(asleep(&mut core, key::A | key::X));
    core.set_lid_closed(true);
    assert!(asleep(&mut core, 0));
    core.set_lid_closed(false);
    assert!(asleep(&mut core, 0));
    assert!(!asleep(&mut core, key::START));
    assert_eq!(woken_by(&mut core), 1 << 12 | 1 << 22);
}

#[test]
fn sleep_ends_at_the_alarm() {
    for (mode, register, alarm, minutes) in [
        (0x04, 0x16, [0, 0, 0x81], 1),
        (0x40, 0x56, [0x85, 0xD2, 0x81], 24 * 60 + 1),
    ] {
        let now = Arc::new(Mutex::new(noon()));
        let clock = Arc::clone(&now);
        let rom = sleeper(1 << 7, |arm7| {
            let mut lines = vec![];
            for bytes in [
                &[0x06, 0x02][..],
                &[0x46, mode],
                &[register, alarm[0], alarm[1], alarm[2]],
            ] {
                lines.extend([0x72, 0x76]);
                for bit in bytes
                    .iter()
                    .flat_map(|byte| (0..8).map(move |i| byte >> i & 1))
                {
                    lines.extend([0x74 | bit, 0x76 | bit]);
                }
                lines.push(0x72);
            }
            half_words(arm7, 0x0400_0138, &lines);
            arm7.set(0, 0x8144);
            arm7.set(4, 0x0400_0134);
            arm7.0.push(0xE1C4_00B0);
        });
        let read_clock = move || *clock.lock().unwrap();
        let mut core = NintendoDs::with_clock(Arc::new(rom), Box::new(read_clock)).unwrap();
        assert!(asleep(&mut core, 0));
        *now.lock().unwrap() += TimeDelta::minutes(minutes) - TimeDelta::seconds(1);
        assert!(asleep(&mut core, key::A));
        *now.lock().unwrap() += TimeDelta::seconds(1);
        assert!(!asleep(&mut core, 0));
        assert_eq!(woken_by(&mut core), 1 << 7);
    }
}

#[test]
fn a_prepared_copy_shares_the_states_of_its_original() {
    let none = Program::default();
    let original = idle();
    let mut copy = original.clone();
    copy[0x15E] ^= 1;
    let mut solo = start(original.clone());
    let mut coop = start(copy);
    solo.run_frame(0);
    let state = solo.save_state().unwrap();
    assert!(coop.load_state(&state).is_err());
    coop.stand_for(&original[..8]);
    assert!(coop.load_state(&state).is_err());
    coop.stand_for(&original);
    coop.load_state(&state).unwrap();
    coop.run_frame(0);
    solo.load_state(&coop.save_state().unwrap()).unwrap();
    let mut other = start(rom(b"CPUF", &none, &none, &[]));
    assert!(other.load_state(&coop.save_state().unwrap()).is_err());
}

fn painting(capture: u32) -> Vec<u8> {
    let mut arm9 = Program::default();
    for (address, value) in [
        (0x0400_0304, 0x820F),
        (0x0400_0240, 0x80),
        (0x0400_0000, 0x0001_0000),
        (0x0400_1000, 0x0001_0000),
    ] {
        arm9.set(0, value);
        arm9.store(0, address);
    }
    arm9.set(5, 0);
    arm9.set(6, 0x0500_0000);
    arm9.set(7, capture);
    arm9.set(8, 0x0400_0064);
    arm9.0
        .extend([0xE285_5001, 0xE1C6_50B0, 0xE588_7000, 0xEAFF_FFFB]);
    rom(b"ADAF", &arm9, &Program::default(), &[])
}

#[test]
fn a_skipped_ds_picture_changes_nothing_else() {
    let mut ends = vec![];
    for capture in [0, 0x8030_0000] {
        let (mut whole, mut skipping) = (start(painting(capture)), start(painting(capture)));
        let (mut heard, mut kept) = (vec![], vec![]);
        for number in 0..40 {
            let hidden = number % 4 != 0 && number < 32;
            if hidden {
                skipping.skip_picture();
            }
            let before = skipping.frame().pixels.to_vec();
            whole.run_frame(0);
            skipping.run_frame(0);
            whole.take_audio(&mut heard);
            skipping.take_audio(&mut kept);
            if !hidden {
                assert!(skipping.frame().pixels == whole.frame().pixels, "{number}");
            } else if capture == 0 {
                assert!(skipping.frame().pixels == before, "{number}");
            }
            assert!(whole.save_state() == skipping.save_state(), "{number}");
        }
        assert_eq!(heard, kept);
        let picture = whole.frame().pixels.to_vec();
        assert!(picture.iter().any(|pixel| *pixel != picture[0]));
        ends.push(whole.save_state().unwrap());
    }
    assert!(ends[0] != ends[1]);
}
