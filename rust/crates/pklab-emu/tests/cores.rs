use flate2::{write::ZlibEncoder, Compression};
use pklab_emu::{gb::GameBoy, gba::GameBoyAdvance, Emulator, Error};
use rgba_core::core::Core;
use std::io::Write;

const FLASH: u32 = 0x0E00_0000;

fn gba_rom(code: &[u8; 4], size: usize) -> Vec<u8> {
    let mut rom = vec![0; size];
    rom[..4].copy_from_slice(&0xEA00_002Eu32.to_le_bytes());
    rom[0xAC..0xB0].copy_from_slice(code);
    rom[0xB2] = 0x96;
    rom[0xC0..0xC4].copy_from_slice(&0xEAFF_FFFEu32.to_le_bytes());
    rom
}

fn emerald() -> GameBoyAdvance {
    GameBoyAdvance::new(gba_rom(b"BPEF", 0x20_0000)).unwrap()
}

fn gbc_rom() -> Vec<u8> {
    let mut rom = vec![0; 0x20_0000];
    rom[0x100..0x104].copy_from_slice(&[0x00, 0xC3, 0x50, 0x01]);
    rom[0x134..0x13B].copy_from_slice(b"PM_TEST");
    rom[0x143] = 0xC0;
    rom[0x147] = 0x10;
    rom[0x148] = 0x06;
    rom[0x149] = 0x03;
    rom[0x150..0x152].copy_from_slice(&[0x18, 0xFE]);
    rom
}

fn flash_command(core: &mut GameBoyAdvance, command: u8) {
    let mut cycles = 0;
    for (offset, value) in [(0x5555, 0xAA), (0x2AAA, 0x55), (0x5555, command)] {
        core.0.store8(FLASH + offset, i32::from(value), &mut cycles);
    }
}

fn flash_read(core: &mut GameBoyAdvance, offset: u32) -> u32 {
    let mut cycles = 0;
    core.0.load8(FLASH + offset, &mut cycles) & 0xFF
}

#[test]
fn flash_write_finishes() {
    let mut core = emerald();
    core.run_frame(0);
    flash_command(&mut core, 0x80);
    let mut cycles = 0;
    for (offset, value) in [(0x5555, 0xAA), (0x2AAA, 0x55), (0x3000, 0x30)] {
        core.0.store8(FLASH + offset, value, &mut cycles);
    }
    assert_ne!(flash_read(&mut core, 0x3000), 0xFF);
    core.run_frame(0);
    assert_eq!(flash_read(&mut core, 0x3000), 0xFF);
    flash_command(&mut core, 0xA0);
    core.0.store8(FLASH + 0x3000, 0x42, &mut cycles);
    core.run_frame(0);
    assert_eq!(flash_read(&mut core, 0x3000), 0x42);
    assert_eq!(core.save_data().unwrap()[0x3000], 0x42);
}

#[test]
fn state_keeps_the_flash_bank() {
    let mut core = emerald();
    let mut cycles = 0;
    flash_command(&mut core, 0xB0);
    core.0.store8(FLASH, 1, &mut cycles);
    flash_command(&mut core, 0xA0);
    core.0.store8(FLASH + 5, 0x17, &mut cycles);
    core.run_frame(0);
    let state = core.save_state().unwrap();
    core.load_state(&state).unwrap();
    flash_command(&mut core, 0xA0);
    core.0.store8(FLASH + 6, 0x18, &mut cycles);
    let save = core.save_data().unwrap();
    assert_eq!(save[0x10005..0x10007], [0x17, 0x18]);
    assert_eq!(save[5..7], [0xFF, 0xFF]);
}

#[test]
fn gba_save_keeps_its_clock() {
    let mut core = emerald();
    let mut save: Vec<u8> = (0..0x20000u32).map(|i| (i * 7) as u8).collect();
    save.extend([0x26, 0x11, 0x21, 0x06, 0x01, 0x43, 0x57, 0x40]);
    save.extend(0x6B2C_65F5u64.to_le_bytes());
    core.load_save_data(&save).unwrap();
    assert!(core.save_data().unwrap() == save);
}

#[test]
fn gba_save_without_clock_loads() {
    let mut core = emerald();
    core.load_save_data(&[0x11; 0x20000]).unwrap();
    assert_eq!(core.save_data().unwrap()[..0x20000], [0x11; 0x20000]);
}

#[test]
fn truncated_save_is_refused_and_changes_nothing() {
    let mut core = emerald();
    core.load_save_data(&[0x11; 0x20000]).unwrap();
    assert_eq!(
        core.load_save_data(&[0; 70_000]),
        Err(Error::BadSaveSize {
            expected: 0x20000,
            got: 70_000
        })
    );
    assert!(core.load_save_data(&[]).is_err());
    assert_eq!(core.save_data().unwrap()[..0x20000], [0x11; 0x20000]);
}

#[test]
fn odd_sized_rom_reads_zero_past_its_end() {
    let mut core = GameBoyAdvance::new(gba_rom(b"TEST", 0x30_0004)).unwrap();
    let mut cycles = 0;
    assert_eq!(core.0.load8(0x0900_0000, &mut cycles) & 0xFF, 0);
}

#[test]
fn gbc_save_keeps_its_clock() {
    let mut core = GameBoy::new(gbc_rom()).unwrap();
    let mut save = vec![0x5A; 0x8000];
    for value in [11u32, 58, 10, 38, 0, 21, 34, 11, 5, 0] {
        save.extend(value.to_le_bytes());
    }
    save.extend(0x6B00_ECF6u64.to_le_bytes());
    core.load_save_data(&save).unwrap();
    let back = core.save_data().unwrap();
    assert_eq!(back.len(), save.len());
    assert!(back[..0x8000] == save[..0x8000]);
    assert_eq!(back[0x8014..], save[0x8014..]);
}

#[test]
fn gbc_state_uses_the_mgba_model_number() {
    let mut core = GameBoy::new(gbc_rom()).unwrap();
    core.run_frame(0);
    let state = core.save_state().unwrap();
    assert_eq!(state[8], 0x80);
    core.load_state(&state).unwrap();
    core.run_frame(0);
    assert_eq!((core.frame().width, core.frame().height), (160, 144));
    let mut bad = state;
    bad[8] = 0x13;
    assert!(core.load_state(&bad).is_err());
}

fn mgba_png(state: &[u8], save: &[u8]) -> Vec<u8> {
    let packed = |data: &[u8]| {
        let mut out = ZlibEncoder::new(Vec::new(), Compression::fast());
        out.write_all(data).unwrap();
        out.finish().unwrap()
    };
    let mut kept = 2u32.to_le_bytes().to_vec();
    kept.extend((save.len() as u32).to_le_bytes());
    kept.extend(packed(save));
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    for (kind, body) in [(b"gbAs", packed(state)), (b"gbAx", kept)] {
        png.extend((body.len() as u32).to_be_bytes());
        png.extend(kind);
        png.extend(body);
        png.extend([0; 4]);
    }
    png
}

fn gbc_store(core: &mut GameBoy, value: u8) {
    core.0.store8(0x0000, 0x0A);
    core.0.store8(0x4000, 0);
    core.0.store8(0xA005, value);
}

#[test]
fn a_gbc_state_brings_its_save_back_once_the_game_writes() {
    let mut core = GameBoy::new(gbc_rom()).unwrap();
    core.load_save_data(&[0x11; 0x8000]).unwrap();
    core.run_frame(0);
    let own = core.save_state().unwrap();
    let mgba = mgba_png(&own[..0x11800], &[0x33; 0x8000 + 48]);
    for (state, old) in [(own, 0x11), (mgba, 0x33)] {
        core.load_save_data(&[0x22; 0x8000]).unwrap();
        core.load_state(&state).unwrap();
        core.run_frame(0);
        assert!(core.save_data().unwrap()[..0x8000] == [0x22; 0x8000]);
        gbc_store(&mut core, 0x77);
        core.run_frame(0);
        let save = core.save_data().unwrap();
        assert_eq!(save[4..7], [old, 0x77, old]);
        assert!(save[6..0x8000].iter().all(|byte| *byte == old));
    }
}

#[test]
fn a_gba_state_brings_its_save_back_once_the_game_writes() {
    let mut core = emerald();
    core.load_save_data(&[0x11; 0x20000]).unwrap();
    core.run_frame(0);
    let own = core.save_state().unwrap();
    let mgba = mgba_png(&own[..0x61000], &[0x33; 0x20000]);
    for (state, old) in [(own, 0x11), (mgba, 0x33)] {
        core.load_save_data(&[0x22; 0x20000]).unwrap();
        core.load_state(&state).unwrap();
        core.run_frame(0);
        assert!(core.save_data().unwrap()[..0x20000] == [0x22; 0x20000]);
        flash_command(&mut core, 0xA0);
        core.0.store8(FLASH + 5, 0x01, &mut 0);
        core.run_frame(0);
        let save = core.save_data().unwrap();
        assert_eq!(save[4..7], [old, 0x01, old]);
        assert!(save[6..0x20000].iter().all(|byte| *byte == old));
    }
}

#[test]
fn a_state_kept_by_an_older_version_leaves_the_save_alone() {
    let mut core = emerald();
    let state = core.save_state().unwrap();
    core.load_save_data(&[0x22; 0x20000]).unwrap();
    core.load_state(&state[..0x61000]).unwrap();
    assert!(core.save_data().unwrap()[..0x20000] == [0x22; 0x20000]);
}

#[test]
fn a_state_with_a_cut_save_changes_nothing() {
    let mut core = GameBoy::new(gbc_rom()).unwrap();
    core.load_save_data(&[0x22; 0x8000]).unwrap();
    let state = core.save_state().unwrap();
    core.write(0xC000, &[0x42]);
    let short = mgba_png(&state[..0x11800], &[0x33; 100]);
    let mut lost = state[..0x11800].to_vec();
    for value in [2u32, 0x8000, u32::MAX, u32::MAX] {
        lost.extend(value.to_le_bytes());
    }
    for bad in [&short, &lost, &state[..state.len() - 1].to_vec()] {
        assert!(core.load_state(bad).is_err());
        let mut out = [0];
        core.read(0xC000, &mut out);
        assert_eq!(out, [0x42]);
    }
    assert!(core.save_data().unwrap()[..0x8000] == [0x22; 0x8000]);
}

#[test]
fn dma_counters_read_zero() {
    let mut core = emerald();
    core.0.store16(0x0400_00DC, 0x200, &mut 0);
    assert_eq!(core.0.load16(0x0400_00DC, &mut 0) & 0xFFFF, 0);
}

#[test]
fn storing_registers_costs_as_much_as_loading_them() {
    let mut core = emerald();
    let (mut stored, mut loaded) = (0, 0);
    core.0.store_multiple(0x0300_0100, 0x1F, 0, &mut stored);
    core.0.load_multiple(0x0300_0100, 0x1E, 0, &mut loaded);
    assert_eq!((stored, loaded), (5, 5));
}

#[test]
fn hostile_states_are_refused() {
    let mut core = emerald();
    for data in [
        &b""[..],
        b"\x89PNG\r\n\x1a\n",
        b"\x89PNG\r\n\x1a\n\xff\xff\xff\xffgbAs\0\0\0\0",
    ] {
        assert!(core.load_state(data).is_err());
    }
}

#[test]
fn memory_access_and_audio() {
    let mut core = emerald();
    core.write(0x0200_0010, &[1, 2, 3]);
    let mut out = [0; 3];
    core.read(0x0200_0010, &mut out);
    assert_eq!(out, [1, 2, 3]);
    let mut audio = vec![];
    core.0.audio_buffer().clear();
    for _ in 0..60 {
        core.run_frame(0);
        core.take_audio(&mut audio);
    }
    let expected = core.audio_rate() as usize * 2;
    assert!(
        audio.len().abs_diff(expected) < expected / 50,
        "{} {expected}",
        audio.len()
    );
}

#[test]
fn bad_roms_are_refused() {
    assert!(GameBoyAdvance::new(vec![]).is_err());
    assert!(GameBoyAdvance::new(vec![0; 0x1000]).is_err());
    assert!(GameBoy::new(vec![0; 16]).is_err());
}

fn dice(seed: &mut u32) -> u32 {
    *seed = seed.wrapping_mul(0x41C6_4E6D).wrapping_add(0x6073);
    *seed >> 8
}

fn skipping_changes_nothing<T: Emulator>(mut start: impl FnMut() -> T, scribble: fn(&mut T, u32)) {
    let (mut whole, mut skipping) = (start(), start());
    let (mut heard, mut kept) = (vec![], vec![]);
    let mut seed = 7;
    let mut pictures = std::collections::HashSet::new();
    for number in 0..240 {
        for _ in 0..12 {
            let roll = dice(&mut seed);
            scribble(&mut whole, roll);
            scribble(&mut skipping, roll);
        }
        let hidden = number % 4 != 0 && number < 200;
        if hidden {
            skipping.skip_picture();
        }
        let before = skipping.frame().pixels.to_vec();
        whole.run_frame(number % 7);
        skipping.run_frame(number % 7);
        whole.take_audio(&mut heard);
        skipping.take_audio(&mut kept);
        if hidden {
            assert!(skipping.frame().pixels == before, "{number}");
        } else {
            assert!(skipping.frame().pixels == whole.frame().pixels, "{number}");
            pictures.insert(before);
        }
        assert!(whole.save_state() == skipping.save_state(), "{number}");
    }
    assert!(heard == kept && whole.save_data() == skipping.save_data());
    assert!(pictures.len() > 20, "{}", pictures.len());
}

#[test]
fn a_skipped_gba_picture_changes_nothing_else() {
    skipping_changes_nothing(emerald, |core, roll| {
        let value = (roll >> 8) as i32;
        let (address, value) = match roll % 8 {
            0 => (0x0400_0000, value & 0x1F40 | (roll >> 4 & 3) as i32),
            1 => (0x0400_0028 + (roll >> 3 & 6), value),
            2 => (0x0400_0040 + (roll >> 3 & 6), value),
            3 => (0x0500_0000 + (roll >> 3 & 0x3FE), value),
            4 => (0x0700_0000 + (roll >> 3 & 0x3FE), value),
            _ => (0x0600_0000 + (roll >> 3 & 0xFFFE), value),
        };
        core.0.store16(address, value, &mut 0);
    });
}

#[test]
fn a_skipped_gb_picture_changes_nothing_else() {
    let start = || {
        let mut core = GameBoy::new(gbc_rom()).unwrap();
        core.0.rtc_time_fn = || 1_700_000_000;
        core.0.reset();
        core
    };
    skipping_changes_nothing(start, |core, roll| {
        let value = (roll >> 12) as u8;
        let (address, value) = match roll % 8 {
            0 => (0xFF40, value | 0x80),
            1 => (0xFF42 + (roll >> 3 & 1) as u16, value),
            2 => (0xFF4A + (roll >> 3 & 1) as u16, value),
            3 => (0xFF68 + (roll >> 3 & 3) as u16, value),
            4 => (0xFE00 + (roll >> 3 & 0x9F) as u16, value),
            _ => (0x8000 + (roll >> 3 & 0x1FFF) as u16, value),
        };
        core.0.store8(address, value);
    });
}

#[test]
fn a_super_game_boy_never_skips_a_picture() {
    let mut core = GameBoy::new(gbc_rom()).unwrap();
    core.0.model = rgba_gb::GbModel::Sgb;
    core.skip_picture();
    assert_eq!(core.0.video.frameskip_counter, 0);
}
