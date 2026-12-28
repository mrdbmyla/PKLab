mod native_rom;

use native_rom::{build, build_of, code, rom_of, BSS, CODE, COUNT, DATA, HOLE, RODATA, TITLE};
use pklab_emu::ctr::native::{open, open_avatar, Build, Refusal, ORAS_RUBY};
use pklab_emu::ctr::{Nintendo3Ds, Options};
use pklab_emu::{Emulator, Error};
use sha2::{Digest, Sha256};
use std::fs::{create_dir_all, read, remove_dir_all, remove_file, write};
use std::path::{Path, PathBuf};
use tempfile::TempDir;

fn rom(folder: &Path) -> PathBuf {
    rom_of(folder, &code())
}

fn options(data: &Path) -> Options {
    Options {
        gpu: false,
        ..Options::new(data)
    }
}

fn word(core: &mut Nintendo3Ds, address: u32) -> u32 {
    let mut out = [0; 4];
    core.read(address, &mut out);
    u32::from_le_bytes(out)
}

fn refusal(rom: &Path, data: &Path, build: &Build) -> Option<Refusal> {
    open(rom, options(data), build).err()
}

#[test]
fn y_avatar_uses_y_walk_and_run_actions() {
    let image = include_bytes!("../src/ctr/avatar/y.bin");
    let actions = [0x8EC, 0x8F8]
        .map(|offset| u32::from_le_bytes(image[offset..offset + 4].try_into().unwrap()) & 0xFF);
    assert_eq!(actions, [27, 26]);
}

#[test]
#[ignore = "reads the staged 3DS ROM copies without running frames"]
fn staged_ctr_profiles() {
    for (name, id, hook) in [
        ("RO", 0x0004_0000_0011_C400, 0x0010_8A48),
        ("AS", 0x0004_0000_0011_C500, 0x0010_8A48),
        ("Y", 0x0004_0000_0005_5E00, 0x0010_8A88),
        ("X", 0x0004_0000_0005_5D00, 0x0010_8A88),
        ("S", 0x0004_0000_0016_4800, 0x003A_3958),
        ("M", 0x0004_0000_0017_5E00, 0x003A_3958),
        ("US", 0x0004_0000_001B_5000, 0x003B_2AE0),
        ("UM", 0x0004_0000_001B_5100, 0x003B_2AE0),
    ] {
        let path = Path::new(r"C:\pkmn\_3dstest\exe2m\ctr23\roms").join(format!("{name}.3ds"));
        let folder = TempDir::new().unwrap();
        open_avatar(&path, options(&folder.path().join("console")))
            .unwrap_or_else(|error| panic!("{name}: {error:?}"));
        let title = zakuro_fs::Title::load(path).unwrap();
        let header = &title.exheader;
        let segments = [header.text, header.rodata, header.data]
            .map(|segment| [segment.address, segment.num_pages, segment.size]);
        let code = title.code().unwrap();
        let digest: [u8; 32] = Sha256::digest(&code).into();
        let offset = (hook - 0x0010_0000) as usize;
        let words = [
            u32::from_le_bytes(code[offset..offset + 4].try_into().unwrap()),
            u32::from_le_bytes(code[offset + 4..offset + 8].try_into().unwrap()),
        ];
        println!(
            "{name} title={:016X} segments={segments:X?} bss={:X} code_size={:X} sha256={digest:02X?} hook={words:08X?}",
            title.program_id(),
            header.bss_size,
            code.len()
        );
        if name == "UM" {
            let target = (0x003B_2A80 - 0x0010_0000) as usize;
            let words = [0, 4].map(|offset| {
                u32::from_le_bytes(
                    code[target + offset..target + offset + 4]
                        .try_into()
                        .unwrap(),
                )
            });
            println!("UM branch target=003B2A80 words={words:08X?}");
        }
        assert_eq!(title.program_id(), id, "{name}");
    }
}

fn mods(data: &Path) -> PathBuf {
    data.join("mods").join(format!("{TITLE:016X}"))
}

#[test]
fn the_expected_build_opens_as_it_is_in_the_rom() {
    let folder = TempDir::new().unwrap();
    let data = folder.path().join("console");
    let mut core = open(&rom(folder.path()), options(&data), &build()).unwrap();
    assert_eq!(word(&mut core, CODE), COUNT[0]);
    assert_eq!(word(&mut core, HOLE), 0);
    assert_eq!(word(&mut core, RODATA), 0xA5A5_A5A5);
    assert_eq!(word(&mut core, DATA), 0x5A5A_5A5A);
    assert_eq!(word(&mut core, BSS), 0);
    assert!(!data.join("mods").exists());
}

#[test]
fn another_title_or_layout_is_refused() {
    let folder = TempDir::new().unwrap();
    let data = folder.path().join("console");
    let rom = rom(folder.path());
    let other = Build {
        title: TITLE + 1,
        ..build()
    };
    assert_eq!(refusal(&rom, &data, &other), Some(Refusal::Title));
    for at in 0..3 {
        for field in 0..3 {
            let mut moved = build();
            let segment = [&mut moved.text, &mut moved.rodata, &mut moved.data];
            let segment = segment.into_iter().nth(at).unwrap();
            segment[field] += if field == 1 { 1 } else { 4 };
            let found = refusal(&rom, &data, &moved);
            assert_eq!(found, Some(Refusal::Layout), "{at} {field}");
        }
    }
    let bss = Build {
        bss: 0x2004,
        ..build()
    };
    assert_eq!(refusal(&rom, &data, &bss), Some(Refusal::Layout));
    let shorter = Build {
        code_size: 0x2FFC,
        ..build()
    };
    assert_eq!(refusal(&rom, &data, &shorter), Some(Refusal::Code));
    for address in [CODE + 4, 0x0900_0000] {
        let changed = Build {
            words: if address == CODE + 4 {
                &[(CODE + 4, 0)]
            } else {
                &[(0x0900_0000, 0)]
            },
            ..build()
        };
        let found = refusal(&rom, &data, &changed);
        assert_eq!(found, Some(Refusal::Image(address)));
    }
    let missing = folder.path().join("none.3ds");
    assert_eq!(
        refusal(&missing, &data, &build()),
        Some(Refusal::Unreadable)
    );
}

#[test]
fn one_changed_byte_anywhere_in_the_code_is_refused() {
    let folder = TempDir::new().unwrap();
    let data = folder.path().join("console");
    for at in [8, 0x800, 0x1008, 0x2008, 0x2FFF] {
        let mut changed = code();
        changed[at] ^= 1;
        let found = refusal(&rom_of(folder.path(), &changed), &data, &build());
        assert_eq!(found, Some(Refusal::Code), "{at:X}");
    }
}

#[test]
fn an_incomplete_profile_is_refused() {
    let folder = TempDir::new().unwrap();
    let data = folder.path().join("console");
    let rom = rom(folder.path());
    let incomplete = [
        Build {
            title: 0,
            ..build()
        },
        Build {
            words: &[],
            ..build()
        },
        Build {
            sha256: [0; 32],
            ..build()
        },
        Build {
            code_size: 0,
            ..build()
        },
        Build {
            code_size: 0x3004,
            ..build()
        },
        Build {
            text: [CODE, 0, 32],
            ..build()
        },
        Build {
            rodata: [RODATA, 1, 0],
            ..build()
        },
        Build {
            data: [DATA, 1, 0x1001],
            ..build()
        },
        Build {
            data: [DATA, u32::MAX, 16],
            ..build()
        },
        Build {
            data: [0xFFFF_F000, 2, 16],
            ..build()
        },
        Build {
            bss: u32::MAX,
            ..build()
        },
    ];
    for (at, profile) in incomplete.iter().enumerate() {
        let found = refusal(&rom, &data, profile);
        assert_eq!(found, Some(Refusal::Profile), "{at}");
    }
}

#[test]
fn a_hole_that_is_not_empty_is_refused() {
    let folder = TempDir::new().unwrap();
    let mut filled = code();
    filled[0x800] = 1;
    let rom = rom_of(folder.path(), &filled);
    let found = refusal(&rom, &folder.path().join("console"), &build_of(&filled));
    assert_eq!(found, Some(Refusal::Image(HOLE)));
}

#[test]
fn any_mod_that_can_bring_code_is_refused_and_left_alone() {
    let folder = TempDir::new().unwrap();
    let data = folder.path().join("console");
    let rom = rom(folder.path());
    let mut beside = rom.as_os_str().to_owned();
    beside.push(".exefsdir");
    let mut places = vec![PathBuf::from(beside).join("code.ips")];
    for name in ["code.bin", "code.ips", "code.bps"] {
        places.push(mods(&data).join(name));
        places.push(mods(&data).join("exefs").join(name));
    }
    places.push(mods(&data).join("exheader.bin"));
    for place in places {
        create_dir_all(place.parent().unwrap()).unwrap();
        write(&place, b"PATCHEOF").unwrap();
        let found = refusal(&rom, &data, &build());
        assert_eq!(found, Some(Refusal::Mod(place.clone())));
        assert_eq!(read(&place).unwrap(), b"PATCHEOF");
        remove_file(&place).unwrap();
    }
    for name in ["romfs", "romfs_ext"] {
        let part = mods(&data).join(name);
        create_dir_all(&part).unwrap();
        write(part.join("DllField.cro"), b"module").unwrap();
        let found = refusal(&rom, &data, &build());
        assert_eq!(found, Some(Refusal::Mod(part.clone())));
        assert_eq!(read(part.join("DllField.cro")).unwrap(), b"module");
        remove_dir_all(part).unwrap();
    }
    create_dir_all(mods(&data).join("textures")).unwrap();
    write(mods(&data).join("textures/one.png"), b"png").unwrap();
    assert_eq!(refusal(&rom, &data, &build()), None);
}

#[test]
fn an_enabled_cheat_is_refused_and_left_alone() {
    let folder = TempDir::new().unwrap();
    let data = folder.path().join("console");
    let rom = rom(folder.path());
    let file = zakuro_core::cheats::path(&data, TITLE);
    create_dir_all(file.parent().unwrap()).unwrap();
    let off = "[Poke]\n00100000 00000000\n";
    write(&file, off).unwrap();
    assert_eq!(refusal(&rom, &data, &build()), None);
    let on = "[Poke]\n*citra_enabled\n00100000 00000000\n";
    write(&file, on).unwrap();
    assert_eq!(refusal(&rom, &data, &build()), Some(Refusal::Cheats));
    assert_eq!(read(&file).unwrap(), on.as_bytes());
}

#[test]
fn dropping_the_console_before_any_frame_restores_the_ram() {
    let folder = TempDir::new().unwrap();
    let data = folder.path().join("console");
    let rom = rom(folder.path());
    let original = read(&rom).unwrap();
    let mut core = open(&rom, options(&data), &build()).unwrap();
    let busy = refusal(&rom, &data, &build());
    assert_eq!(busy, Some(Refusal::Open(Error::SaveInUse)));
    core.write(CODE, &0xEAFF_FFFE_u32.to_le_bytes());
    core.write(HOLE, b"PKLM");
    assert_eq!(word(&mut core, CODE), 0xEAFF_FFFE);
    assert_eq!(word(&mut core, HOLE), u32::from_le_bytes(*b"PKLM"));
    drop(core);
    let mut core = open(&rom, options(&data), &build()).unwrap();
    assert_eq!(
        (word(&mut core, CODE), word(&mut core, HOLE)),
        (COUNT[0], 0)
    );
    assert_eq!(read(&rom).unwrap(), original);
}

#[test]
fn a_refusal_leaves_the_ordinary_console_usable() {
    let folder = TempDir::new().unwrap();
    let data = folder.path().join("console");
    let rom = rom(folder.path());
    let changed = Build {
        words: &[(CODE, 0)],
        ..build()
    };
    assert_eq!(refusal(&rom, &data, &changed), Some(Refusal::Image(CODE)));
    let mut core = Nintendo3Ds::open(&rom, options(&data)).unwrap();
    assert_eq!(word(&mut core, CODE), COUNT[0]);
}

#[test]
#[ignore = "reads, without running it, the copied ROM C:\\pkmn\\_3dstest\\exe2m\\ctr23\\roms\\RO.3ds"]
fn the_oras_profile_matches_the_copied_rom() {
    let rom = r"C:\pkmn\_3dstest\exe2m\ctr23\roms\RO.3ds";
    let title = zakuro_fs::Title::load(rom).unwrap();
    let header = &title.exheader;
    let segments = [header.text, header.rodata, header.data]
        .map(|segment| [segment.address, segment.num_pages, segment.size]);
    let code = title.code().unwrap();
    let digest: [u8; 32] = Sha256::digest(&code).into();
    println!(
        "title={:016X} segments={segments:X?} bss={:X} code_size={:X} sha256={digest:02X?}",
        title.program_id(),
        header.bss_size,
        code.len()
    );
    assert_eq!(title.program_id(), ORAS_RUBY.title);
    assert_eq!(segments, [ORAS_RUBY.text, ORAS_RUBY.rodata, ORAS_RUBY.data]);
    assert_eq!(header.bss_size, ORAS_RUBY.bss);
    assert_eq!(code.len() as u64, u64::from(ORAS_RUBY.code_size));
    assert_eq!(digest, ORAS_RUBY.sha256);
    let [address, pages, size] = ORAS_RUBY.data.map(|value| value as usize);
    let slack = (pages * 0x1000 - size).min(ORAS_RUBY.bss as usize);
    let start = address - ORAS_RUBY.text[0] as usize + size;
    assert!(code[start..start + slack].iter().all(|&byte| byte == 0));
}

#[test]
fn a_bss_that_starts_dirty_inside_the_last_data_page_is_refused() {
    let folder = TempDir::new().unwrap();
    let mut filled = code();
    filled[0x2800] = 1;
    let rom = rom_of(folder.path(), &filled);
    let found = refusal(&rom, &folder.path().join("console"), &build_of(&filled));
    assert_eq!(found, Some(Refusal::Image(DATA + 16)));
}

#[test]
fn a_code_of_another_size_is_refused_before_it_is_unpacked() {
    let folder = TempDir::new().unwrap();
    let mut packed = code();
    let footer = [0x00FF_FFFF_u32, 0x100].map(u32::to_le_bytes).concat();
    let end = packed.len();
    packed[end - 8..].copy_from_slice(&footer);
    let rom = rom_of(folder.path(), &packed);
    let mut image = read(&rom).unwrap();
    image[0x20D] |= 1;
    write(&rom, image).unwrap();
    let found = refusal(&rom, &folder.path().join("console"), &build());
    assert_eq!(found, Some(Refusal::Code));
}

#[test]
fn another_code_is_refused_before_the_console_is_claimed() {
    let folder = TempDir::new().unwrap();
    let data = folder.path().join("console");
    let _held = open(&rom(folder.path()), options(&data), &build()).unwrap();
    let other = TempDir::new().unwrap();
    let mut changed = code();
    changed[0x1008] ^= 1;
    let found = refusal(&rom_of(other.path(), &changed), &data, &build());
    assert_eq!(found, Some(Refusal::Code));
}
