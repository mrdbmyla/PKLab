use pklab_emu::ctr::native::{open, Build, Refusal};
use pklab_emu::ctr::{Nintendo3Ds, Options};
use pklab_emu::{Emulator, Error};
use std::fs::{create_dir_all, read, write};
use std::path::{Path, PathBuf};
use tempfile::TempDir;
use zakuro_fs::testing::ncch;

const TITLE: u64 = 0x0004_0000_0FF3_DE02;
const CODE: u32 = 0x0010_0000;
const HOLE: u32 = CODE + 32;
const COUNT: [u32; 8] = [
    0xE59F_2014,
    0xE592_1000,
    0xE281_1001,
    0xE582_1000,
    0xEAFF_FFFB,
    0xE1A0_0000,
    0xE1A0_0000,
    0x0FFF_FF00,
];
const BUILD: Build = Build {
    title: TITLE,
    text: [CODE, 1, 32],
    words: &[(CODE, 0xE59F_2014), (CODE + 28, 0x0FFF_FF00)],
};

fn rom_of(folder: &Path, code: &[u32], size: u32) -> PathBuf {
    let code: Vec<u8> = code.iter().flat_map(|word| word.to_le_bytes()).collect();
    let mut image = ncch(TITLE, Some(&code), &[]);
    image[0x218..0x21C].copy_from_slice(&size.to_le_bytes());
    let path = folder.join("game.3ds");
    write(&path, image).unwrap();
    path
}

fn rom(folder: &Path) -> PathBuf {
    rom_of(folder, &COUNT, 32)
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

fn mods(data: &Path) -> PathBuf {
    data.join("mods").join(format!("{TITLE:016X}"))
}

#[test]
fn the_expected_build_opens_as_it_is_in_the_rom() {
    let folder = TempDir::new().unwrap();
    let data = folder.path().join("console");
    let mut core = open(&rom(folder.path()), options(&data), &BUILD).unwrap();
    assert_eq!(word(&mut core, CODE), COUNT[0]);
    assert_eq!(word(&mut core, HOLE), 0);
    assert!(!data.join("mods").exists());
}

#[test]
fn another_title_layout_or_code_is_refused() {
    let folder = TempDir::new().unwrap();
    let data = folder.path().join("console");
    let rom = rom(folder.path());
    let other = Build {
        title: TITLE + 1,
        ..BUILD
    };
    assert_eq!(refusal(&rom, &data, &other), Some(Refusal::Title));
    for text in [[CODE + 4, 1, 32], [CODE, 2, 32], [CODE, 1, 28]] {
        let moved = Build { text, ..BUILD };
        assert_eq!(refusal(&rom, &data, &moved), Some(Refusal::Layout));
    }
    let changed = Build {
        words: &[(CODE, 0xE59F_2014), (CODE + 4, 0)],
        ..BUILD
    };
    assert_eq!(
        refusal(&rom, &data, &changed),
        Some(Refusal::Image(CODE + 4))
    );
    let beyond = Build {
        words: &[(0x0900_0000, 0)],
        ..BUILD
    };
    let found = refusal(&rom, &data, &beyond);
    assert_eq!(found, Some(Refusal::Image(0x0900_0000)));
    let missing = folder.path().join("none.3ds");
    assert_eq!(refusal(&missing, &data, &BUILD), Some(Refusal::Unreadable));
}

#[test]
fn a_hole_that_is_not_empty_is_refused() {
    let folder = TempDir::new().unwrap();
    let mut code = COUNT.to_vec();
    code.extend([0, 0x0100_0000]);
    let rom = rom_of(folder.path(), &code, 32);
    let found = refusal(&rom, &folder.path().join("console"), &BUILD);
    assert_eq!(found, Some(Refusal::Image(HOLE)));
}

#[test]
fn any_other_code_mod_is_refused_and_left_alone() {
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
        let found = refusal(&rom, &data, &BUILD);
        assert_eq!(found, Some(Refusal::Mod(place.clone())));
        assert_eq!(read(&place).unwrap(), b"PATCHEOF");
        std::fs::remove_file(&place).unwrap();
    }
    create_dir_all(mods(&data).join("textures")).unwrap();
    write(mods(&data).join("textures/one.png"), b"png").unwrap();
    assert_eq!(refusal(&rom, &data, &BUILD), None);
}

#[test]
fn dropping_the_console_before_any_frame_undoes_every_write() {
    let folder = TempDir::new().unwrap();
    let data = folder.path().join("console");
    let rom = rom(folder.path());
    let original = read(&rom).unwrap();
    let mut core = open(&rom, options(&data), &BUILD).unwrap();
    let busy = refusal(&rom, &data, &BUILD);
    assert_eq!(busy, Some(Refusal::Open(Error::SaveInUse)));
    core.write(CODE, &0xEAFF_FFFE_u32.to_le_bytes());
    core.write(HOLE, b"PKLM");
    assert_eq!(word(&mut core, CODE), 0xEAFF_FFFE);
    assert_eq!(word(&mut core, HOLE), u32::from_le_bytes(*b"PKLM"));
    drop(core);
    let mut core = open(&rom, options(&data), &BUILD).unwrap();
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
        ..BUILD
    };
    assert_eq!(refusal(&rom, &data, &changed), Some(Refusal::Image(CODE)));
    let mut core = Nintendo3Ds::open(&rom, options(&data)).unwrap();
    assert_eq!(word(&mut core, CODE), COUNT[0]);
}
