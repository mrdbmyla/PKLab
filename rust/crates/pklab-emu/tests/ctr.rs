use chrono::{Local, NaiveDate, NaiveDateTime};
use pklab_emu::ctr::{graphics, native, Nintendo3Ds, Options};
use pklab_emu::{key, Emulator, Error};
#[cfg(windows)]
use std::fs::OpenOptions;
use std::fs::{create_dir_all, read, read_dir, write};
use std::path::{Path, PathBuf};
use std::time::Instant;
use tempfile::TempDir;
use zakuro_core::{loader, Config};
use zakuro_fs::testing::ncch;

const TITLE: u64 = 0x0004_0000_0FF3_DE01;
const CODE: u32 = 0x0010_0000;
const COUNTER: u32 = 0x0FFF_FF00;
const COPIED_ORAS_ROOT: &str = r"C:\pkmn\_3dstest\exe2m\ctr23";
const ORAS_TITLE: u64 = 0x0004_0000_0011_C400;
const ORAS_CODE_BASE: usize = 0x0010_0000;
const COUNT: [u32; 8] = [
    0xE59F_2014,
    0xE592_1000,
    0xE281_1001,
    0xE582_1000,
    0xEAFF_FFFB,
    0xE1A0_0000,
    0xE1A0_0000,
    COUNTER,
];

fn rom(folder: &TempDir, title: u64) -> PathBuf {
    let code: Vec<u8> = COUNT.iter().flat_map(|word| word.to_le_bytes()).collect();
    let path = folder.path().join(format!("{title:X}.3ds"));
    write(&path, ncch(title, Some(&code), &[])).unwrap();
    path
}

fn noon() -> NaiveDateTime {
    let day = NaiveDate::from_ymd_opt(2026, 12, 24).unwrap();
    day.and_hms_opt(12, 0, 0).unwrap()
}

fn options(data: &Path) -> Options {
    Options {
        gpu: false,
        clock: Some(noon()),
        ..Options::new(data)
    }
}

fn start(folder: &TempDir) -> Nintendo3Ds {
    Nintendo3Ds::open(&rom(folder, TITLE), options(folder.path())).unwrap()
}

fn word(core: &mut Nintendo3Ds, address: u32) -> u32 {
    let mut out = [0; 4];
    core.read(address, &mut out);
    u32::from_le_bytes(out)
}

fn save_path(folder: &TempDir) -> PathBuf {
    let saves = folder.path().join("user").join("savedata");
    saves.join(format!("{TITLE:016X}")).join("main")
}

#[test]
fn runs_and_fills_both_screens() {
    let folder = TempDir::new().unwrap();
    let mut core = start(&folder);
    core.set_touch(Some((400, 400)));
    core.set_circle_pad(i16::MIN, i16::MAX);
    core.run_frame(key::A | key::X | key::Y | 0xFFFF_0000);
    let first = word(&mut core, COUNTER);
    core.run_frame(0);
    assert!(first > 1000 && word(&mut core, COUNTER) > first);
    assert!(!core.is_stopped() && core.has_jit() && !core.draws_on_gpu());
    let frame = core.frame();
    assert_eq!((frame.width, frame.height), (400, 480));
    assert_eq!(frame.pixels.len(), 400 * 480);
    assert_eq!(core.audio_rate(), 32_728);
}

#[test]
fn compiled_and_interpreted_runs_agree() {
    let folder = TempDir::new().unwrap();
    let rom = rom(&folder, TITLE);
    let run = |jit| {
        let mut core = Nintendo3Ds::open(
            &rom,
            Options {
                jit,
                ..options(folder.path())
            },
        )
        .unwrap();
        (0..5).for_each(|_| core.run_frame(0));
        (core.cycles(), core.registers(), word(&mut core, COUNTER))
    };
    assert_eq!(run(true), run(false));
}

#[test]
fn compiled_code_runs_the_game_on_this_computer() {
    let folder = TempDir::new().unwrap();
    let rom = rom(&folder, TITLE);
    let run = |jit| {
        let config = Config {
            jit,
            hardware_renderer: false,
            clock: Some(0),
            data_dir: Some(folder.path().into()),
            ..Config::default()
        };
        let mut system = loader::load(&rom, config).unwrap();
        let start = Instant::now();
        (0..30).for_each(|_| {
            system.run_frame();
        });
        (system, start.elapsed())
    };
    let ((compiled, fast), (interpreted, slow)) = (run(true), run(false));
    assert!(interpreted.jit.is_none());
    let stats = &compiled.jit.as_ref().unwrap().stats;
    println!("{stats:?}, 30 frames in {fast:?}, interpreted in {slow:?}");
    assert_eq!(stats.failed, 0);
    assert!(stats.cycles > compiled.cpu.cycles / 2);
}

#[test]
fn a_computer_without_vulkan_draws_in_software_and_says_so() {
    if let Some(program) = std::env::var_os("PKLAB_ESSAI_CARTE") {
        graphics::tried_by(program.into());
    }
    let folder = TempDir::new().unwrap();
    let rom = rom(&folder, TITLE);
    let options = Options {
        gpu: true,
        ..options(folder.path())
    };
    let mut core = Nintendo3Ds::open(&rom, options).unwrap();
    let errors = core.take_errors();
    println!("{errors:?}");
    let warned = errors.iter().any(|e| e.contains("Vulkan"));
    println!("draws on the graphics card: {}", core.draws_on_gpu());
    assert_eq!(warned, !core.draws_on_gpu());
    assert!(core.draws_on_gpu() || std::env::var_os("PKLAB_EXIGE_PILOTE").is_none());
    for _ in 0..200 {
        core.run_frame(0);
    }
    assert!(!core.is_stopped() && word(&mut core, COUNTER) > 1000);
}

fn patch(folder: &Path, offset: u8, word: u32) {
    let mut ips = b"PATCH".to_vec();
    ips.extend([0, 0, offset, 0, 4]);
    ips.extend(word.to_le_bytes());
    ips.extend(b"EOF");
    create_dir_all(folder).unwrap();
    write(folder.join("code.ips"), ips).unwrap();
}

fn bps_number(mut value: usize, out: &mut Vec<u8>) {
    loop {
        let byte = (value & 0x7F) as u8;
        value >>= 7;
        if value == 0 {
            out.push(byte | 0x80);
            return;
        }
        out.push(byte);
        value -= 1;
    }
}

fn bps(source: &[u8], offset: usize, replacement: &[u8]) -> Vec<u8> {
    let mut target = source.to_vec();
    target[offset..offset + replacement.len()].copy_from_slice(replacement);
    let mut patch = b"BPS1".to_vec();
    bps_number(source.len(), &mut patch);
    bps_number(target.len(), &mut patch);
    bps_number(0, &mut patch);
    bps_number((offset - 1) << 2, &mut patch);
    bps_number(((replacement.len() - 1) << 2) | 1, &mut patch);
    patch.extend_from_slice(replacement);
    let after = source.len() - offset - replacement.len();
    bps_number((after - 1) << 2, &mut patch);
    let mut crc = flate2::Crc::new();
    crc.update(source);
    patch.extend_from_slice(&crc.sum().to_le_bytes());
    let mut crc = flate2::Crc::new();
    crc.update(&target);
    patch.extend_from_slice(&crc.sum().to_le_bytes());
    let mut crc = flate2::Crc::new();
    crc.update(&patch);
    patch.extend_from_slice(&crc.sum().to_le_bytes());
    patch
}

fn beside(rom: &Path) -> PathBuf {
    let mut name = rom.as_os_str().to_owned();
    name.push(".exefsdir");
    PathBuf::from(name)
}

fn loaded(rom: &Path, data: &Path) -> [u32; 2] {
    let mut core = Nintendo3Ds::open(rom, options(data)).unwrap();
    [word(&mut core, CODE + 20), word(&mut core, CODE + 24)]
}

#[test]
fn the_patch_beside_a_rom_reaches_that_rom_only() {
    let (made, plain, data) = (
        TempDir::new().unwrap(),
        TempDir::new().unwrap(),
        TempDir::new().unwrap(),
    );
    let (patched, original) = (rom(&made, TITLE), rom(&plain, TITLE));
    patch(&beside(&patched), 20, 0x1111_1111);
    assert_eq!(loaded(&patched, data.path())[0], 0x1111_1111);
    assert_eq!(loaded(&original, data.path())[0], COUNT[5]);
    assert!(!data.path().join("mods").exists());
}

#[test]
fn a_mod_of_the_console_stays_on_top_of_the_patch_of_the_rom() {
    let (made, data) = (TempDir::new().unwrap(), TempDir::new().unwrap());
    let rom = rom(&made, TITLE);
    patch(&beside(&rom), 20, 0x1111_1111);
    let manual = data.path().join("mods").join(format!("{TITLE:016X}"));
    patch(&manual, 24, 0x2222_2222);
    assert_eq!(loaded(&rom, data.path()), [0x1111_1111, 0x2222_2222]);
    patch(&manual, 20, 0x3333_3333);
    let kept = read(manual.join("code.ips")).unwrap();
    assert_eq!(loaded(&rom, data.path())[0], 0x3333_3333);
    assert_eq!(read(manual.join("code.ips")).unwrap(), kept);
}

#[test]
fn a_bps_code_mod_is_loaded_from_the_console_data_dir() {
    let (made, plain, data) = (
        TempDir::new().unwrap(),
        TempDir::new().unwrap(),
        TempDir::new().unwrap(),
    );
    let rom = rom(&made, TITLE);
    let source: Vec<u8> = COUNT.iter().flat_map(|word| word.to_le_bytes()).collect();
    let replacement = 0x1111_1111u32.to_le_bytes();
    let mod_dir = data.path().join("mods").join(format!("{TITLE:016X}"));
    create_dir_all(&mod_dir).unwrap();
    write(mod_dir.join("code.bps"), bps(&source, 20, &replacement)).unwrap();

    let mut patched = Nintendo3Ds::open(&rom, options(data.path())).unwrap();
    assert_eq!(word(&mut patched, CODE + 20), 0x1111_1111);

    let mut unpatched = Nintendo3Ds::open(&rom, options(plain.path())).unwrap();
    assert_eq!(word(&mut unpatched, CODE + 20), COUNT[5]);
}

#[test]
#[ignore = "requires copied ORAS ROM C:\\pkmn\\_3dstest\\exe2m\\ctr23\\roms\\RO.3ds"]
fn copied_oras_rom_reports_native_build_guard_and_loads_bps_in_console_slot() {
    let root = Path::new(COPIED_ORAS_ROOT);
    let rom = root.join("roms/RO.3ds");
    let title = zakuro_fs::Title::load(&rom).unwrap();
    assert_eq!(title.program_id(), ORAS_TITLE);
    let source = title.code().unwrap();
    let read_word = |address: usize| {
        u32::from_le_bytes(
            source[address - ORAS_CODE_BASE..address - ORAS_CODE_BASE + 4]
                .try_into()
                .unwrap(),
        )
    };
    let observed = [
        read_word(0x0014_E348),
        read_word(0x0014_E34C),
        read_word(0x0014_E350),
        read_word(0x0014_E354),
        read_word(0x0010_8A48),
        read_word(0x0010_8A4C),
    ];
    let expected = [
        0xE59F_0004,
        0xE590_0000,
        0xE12F_FF1E,
        0x0062_F7C4,
        0xE92D_4070,
        0xE1A0_4000,
    ];
    let text_end = title.exheader.text.size as usize;
    let text_mapped_end = title.exheader.text.num_pages as usize * 0x1000;
    let text_padding_is_zero = source[text_end..text_mapped_end]
        .iter()
        .all(|byte| *byte == 0);
    println!(
        "ORAS-MMO build guard: {}; observed={observed:08X?}; expected={expected:08X?}; code_len={:X}; text={:08X}/{:X} pages={:X} slack={:X} zero={text_padding_is_zero}; rodata={:08X}/{:X} pages={:X}; data={:08X}/{:X} pages={:X}; bss={:X}",
        observed == expected,
        source.len(),
        title.exheader.text.address,
        title.exheader.text.size,
        title.exheader.text.num_pages,
        title.exheader.text.num_pages * 0x1000 - title.exheader.text.size,
        title.exheader.rodata.address,
        title.exheader.rodata.size,
        title.exheader.rodata.num_pages,
        title.exheader.data.address,
        title.exheader.data.size,
        title.exheader.data.num_pages,
        title.exheader.bss_size,
    );
    assert_eq!(observed, expected, "unknown build");
    assert!(text_padding_is_zero);
    let text = &title.exheader.text;
    assert_eq!(
        (text.address, text.size, text.num_pages),
        (0x0010_0000, 0x0047_9604, 0x47A)
    );
    assert_eq!(title.exheader.rodata.address, 0x0057_A000);

    let sandbox = TempDir::new_in(root).unwrap();
    let console1 = sandbox.path().join("consoles/1");
    let console2 = sandbox.path().join("consoles/2");
    let guarded = options(&sandbox.path().join("consoles/guard"));
    assert_eq!(native::open(&rom, guarded, &native::ORAS_RUBY).err(), None);
    let mod_dir = console1.join("mods").join(format!("{ORAS_TITLE:016X}"));
    create_dir_all(&mod_dir).unwrap();
    let offset = 0x0014_E348 - ORAS_CODE_BASE;
    let replacement = (observed[0] ^ 1).to_le_bytes();
    write(mod_dir.join("code.bps"), bps(&source, offset, &replacement)).unwrap();

    let mut patched = Nintendo3Ds::open(&rom, options(&console1)).unwrap();
    assert_eq!(word(&mut patched, 0x0014_E348), observed[0] ^ 1);
    let mut unpatched = Nintendo3Ds::open(&rom, options(&console2)).unwrap();
    assert_eq!(word(&mut unpatched, 0x0014_E348), observed[0]);
    drop((patched, unpatched));

    let mail = 0x0057_9700_u32;
    let header = *b"PKLM\x01\x00\x03\x00";
    let offset = mail as usize - ORAS_CODE_BASE;
    write(mod_dir.join("code.bps"), bps(&source, offset, &header)).unwrap();
    let mut core = Nintendo3Ds::open(&rom, options(&console1)).unwrap();
    let mut found = [0; 8];
    assert!(core.is_mapped(mail, 76));
    core.read(mail, &mut found);
    assert_eq!(found, header);
    let body: Vec<u8> = (1..=68).collect();
    core.write(mail + 8, &body);
    let mut back = vec![0; 68];
    core.read(mail + 8, &mut back);
    assert_eq!(back, body);
    drop(core);

    std::fs::remove_file(mod_dir.join("code.bps")).unwrap();
    let mut core = Nintendo3Ds::open(&rom, options(&console1)).unwrap();
    let mut clean = [7; 76];
    core.read(mail, &mut clean);
    assert_eq!(clean, [0; 76]);
}

#[test]
fn memory_access_stays_inside_the_title() {
    let folder = TempDir::new().unwrap();
    let mut core = start(&folder);
    assert!(core.is_mapped(CODE, 4) && !core.is_mapped(CODE, 1 << 30));
    assert!(!core.is_mapped(0, 4) && !core.is_mapped(u32::MAX, 4) && !core.is_mapped(CODE, 0));
    core.run_frame(0);
    let mut out = [7; 64];
    for address in [0, 0x0800_0000, 0x3000_0000, 0xFFFF_FFE0] {
        core.write(address, &[1; 64]);
        core.read(address, &mut out);
        assert_eq!(out, [0; 64]);
    }
    core.write(CODE - 4, &[9; 6]);
    core.read(CODE - 4, &mut out[..8]);
    assert_eq!(out[..8], [0, 0, 0, 0, 9, 9, 0x9F, 0xE5]);
}

#[test]
fn patched_code_takes_effect_at_once() {
    let folder = TempDir::new().unwrap();
    let mut core = start(&folder);
    (0..5).for_each(|_| core.run_frame(0));
    let mut step = [0; 4];
    core.read(CODE + 8, &mut step);
    assert_eq!(u32::from_le_bytes(step), 0xE281_1001);
    core.write(CODE + 8, &0xE281_1000u32.to_le_bytes());
    core.run_frame(0);
    let stopped_at = word(&mut core, COUNTER);
    core.run_frame(0);
    assert_eq!(word(&mut core, COUNTER), stopped_at);
}

#[test]
fn a_state_comes_back_and_damaged_ones_are_refused() {
    let folder = TempDir::new().unwrap();
    let mut core = start(&folder);
    core.run_frame(0);
    let state = core.save_state().unwrap();
    let counted = word(&mut core, COUNTER);
    core.run_frame(0);
    let after = (word(&mut core, COUNTER), core.cycles());
    for size in [0, 1, 8, 23, 24, 200, state.len() / 2, state.len() - 1] {
        assert!(core.load_state(&state[..size]).is_err());
    }
    for at in [0, 9, 13, 21, 30, state.len() / 2, state.len() - 1] {
        let mut damaged = state.clone();
        damaged[at] ^= 0x55;
        assert!(core.load_state(&damaged).is_err());
    }
    assert_eq!((word(&mut core, COUNTER), core.cycles()), after);
    core.load_state(&state).unwrap();
    assert_eq!(word(&mut core, COUNTER), counted);
    core.run_frame(0);
    assert_eq!((word(&mut core, COUNTER), core.cycles()), after);

    let mut other = Nintendo3Ds::open(&rom(&folder, TITLE + 1), options(folder.path())).unwrap();
    let refused = other.load_state(&state);
    assert_eq!(refused, Err(Error::BadState("state of another game")));
}

#[test]
fn a_forged_state_stops_the_console_without_a_panic() {
    let folder = TempDir::new().unwrap();
    let mut core = start(&folder);
    core.run_frame(0);
    let state = core.save_state().unwrap();
    let mut seed = 1u64;
    for _ in 0..40 {
        let mut forged = state.clone();
        for _ in 0..4 {
            seed = seed.wrapping_mul(0x5851_F42D_4C95_7F2D).wrapping_add(1);
            let at = 24 + (seed >> 33) as usize % 3000.min(state.len() - 24);
            forged[at] = (seed >> 20) as u8;
        }
        let mut crc = flate2::Crc::new();
        crc.update(&forged[24..]);
        forged[20..24].copy_from_slice(&crc.sum().to_le_bytes());
        if core.load_state(&forged).is_ok() {
            core.run_frame(0);
        } else {
            assert!(core.is_stopped());
        }
    }
    core.load_state(&state).unwrap();
    core.run_frame(0);
    assert!(!core.is_stopped());
}

#[test]
fn bad_roms_are_refused() {
    let folder = TempDir::new().unwrap();
    let good = read(rom(&folder, TITLE)).unwrap();
    let path = folder.path().join("bad.3ds");
    let open = |data: &[u8]| {
        write(&path, data).unwrap();
        Nintendo3Ds::open(&path, options(folder.path())).err()
    };
    let mut seed = 7u32;
    let noise: Vec<u8> = (0..0x4000)
        .map(|_| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 24) as u8
        })
        .collect();
    for data in [
        &[][..],
        &good[..0x100],
        &good[..0x1FF],
        &good[..0x600],
        &good[..good.len() - 1],
        &noise,
    ] {
        assert_eq!(open(data), Some(Error::BadRom));
    }
    let missing = Nintendo3Ds::open(&folder.path().join("none.3ds"), options(folder.path()));
    assert_eq!(missing.err(), Some(Error::BadRom));
    for start in (0x100..0xA00).step_by(68) {
        let mut damaged = good.clone();
        damaged[start..start + 4].copy_from_slice(&noise[start..start + 4]);
        write(&path, damaged).unwrap();
        if let Ok(mut core) = Nintendo3Ds::open(&path, options(folder.path())) {
            core.run_frame(0);
        }
    }
}

#[test]
fn a_save_belongs_to_one_console() {
    let folder = TempDir::new().unwrap();
    let rom = rom(&folder, TITLE);
    let first = Nintendo3Ds::open(&rom, options(folder.path())).unwrap();
    let second = Nintendo3Ds::open(&rom, options(folder.path()));
    assert_eq!(second.err(), Some(Error::SaveInUse));
    drop(first);
    assert!(Nintendo3Ds::open(&rom, options(folder.path())).is_ok());
}

#[test]
fn an_imported_save_replaces_the_old_one_and_keeps_it() {
    let folder = TempDir::new().unwrap();
    let mut core = start(&folder);
    assert_eq!(core.save_data(), None);
    assert!(core.load_save_data(&[]).is_err());
    core.load_save_data(&[1; 4096]).unwrap();
    assert_eq!(core.save_data(), Some(vec![1; 4096]));
    let short = core.load_save_data(&[2; 100]);
    assert!(matches!(
        short,
        Err(Error::BadSaveSize {
            expected: 4096,
            got: 100
        })
    ));
    core.load_save_data(&[2; 4096]).unwrap();
    assert_eq!(read(save_path(&folder)).unwrap(), [2; 4096]);
    let kept = folder.path().join("user").join("savedata-secours");
    let kept = kept.join(format!("{TITLE:016X}"));
    let copies: Vec<PathBuf> = read_dir(kept)
        .unwrap()
        .map(|entry| entry.unwrap().path().join("main"))
        .filter(|path| path.exists())
        .collect();
    assert_eq!(copies.len(), 1);
    assert_eq!(read(&copies[0]).unwrap(), [1; 4096]);
    assert!(core.take_errors().is_empty());
}

#[cfg(windows)]
#[test]
fn a_held_save_is_an_error_the_player_sees() {
    use std::os::windows::fs::OpenOptionsExt;
    let folder = TempDir::new().unwrap();
    create_dir_all(save_path(&folder).parent().unwrap()).unwrap();
    write(save_path(&folder), [1; 512]).unwrap();
    let mut core = start(&folder);
    let mut hold = OpenOptions::new();
    let held = hold.read(true).share_mode(0).open(save_path(&folder));
    assert!(core.load_save_data(&[2; 512]).is_err());
    assert_eq!(core.save_data(), None);
    assert!(!core.take_errors().is_empty() && core.take_errors().is_empty());
    drop(held);
    assert_eq!(core.save_data(), Some(vec![1; 512]));
}

#[test]
fn the_clock_is_local_time() {
    let folder = TempDir::new().unwrap();
    let start = NaiveDate::from_ymd_opt(1900, 1, 1).unwrap();
    let since =
        |time: NaiveDateTime| (time - start.and_hms_opt(0, 0, 0).unwrap()).num_milliseconds();
    assert_eq!(start_clock(&folder, Some(noon())) as i64, since(noon()));
    let read = start_clock(&folder, None) as i64;
    assert!((since(Local::now().naive_local()) - read).abs() < 5_000);
}

fn start_clock(folder: &TempDir, clock: Option<NaiveDateTime>) -> u64 {
    let rom = rom(folder, TITLE);
    let options = Options {
        clock,
        ..options(folder.path())
    };
    Nintendo3Ds::open(&rom, options).unwrap().clock()
}

#[test]
fn four_consoles_run_side_by_side() {
    let results: Vec<(u64, u32)> = std::thread::scope(|scope| {
        let runs: Vec<_> = (0..4)
            .map(|_| {
                scope.spawn(|| {
                    let folder = TempDir::new().unwrap();
                    let mut core = start(&folder);
                    (0..10).for_each(|_| core.run_frame(0));
                    (core.cycles(), word(&mut core, COUNTER))
                })
            })
            .collect();
        runs.into_iter().map(|run| run.join().unwrap()).collect()
    });
    assert!(results.iter().all(|result| *result == results[0]));
}
