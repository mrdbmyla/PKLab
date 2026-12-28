use super::native_rom::{build, code, rom_of, BSS, DATA, RODATA, TITLE};
use super::{check, open, Build, Refusal};
use crate::ctr::{Nintendo3Ds, Options};
use crate::{Emulator, Error};
use std::fs::{create_dir_all, write};
use tempfile::TempDir;
use zakuro_core::memory::Permission;

fn console(folder: &TempDir) -> Nintendo3Ds {
    let options = Options {
        gpu: false,
        ..Options::new(folder.path().join("console"))
    };
    open(&rom_of(folder.path(), &code()), options, &build()).unwrap()
}

#[test]
fn every_avatar_image_fits_its_page_and_carries_the_mail_box() {
    for avatar in &super::AVATARS {
        assert!(avatar.image.len() <= 4096);
        let header = avatar.image.get(256..264);
        assert_eq!(header, Some(b"PKLM\x01\x00\x03\x00".as_slice()));
        assert!(avatar.build.is_complete());
        assert!(avatar.build.words.iter().any(|&(at, _)| at == avatar.hook));
    }
}

#[test]
fn what_is_loaded_must_still_be_the_expected_build() {
    let folder = TempDir::new().unwrap();
    let mut core = console(&folder);
    assert_eq!(check(&mut core, &build()), Ok(()));
    let other = Build {
        title: TITLE + 1,
        ..build()
    };
    assert_eq!(check(&mut core, &other), Err(Refusal::Title));
    let moved = Build {
        data: [DATA, 2, 16],
        ..build()
    };
    assert_eq!(check(&mut core, &moved), Err(Refusal::Layout));
    for address in [RODATA + 8, DATA + 0x800] {
        let mut before = [0];
        core.read(address, &mut before);
        core.write(address, &[before[0] ^ 1]);
        assert_eq!(check(&mut core, &build()), Err(Refusal::Code));
        core.write(address, &before);
    }
    core.write(BSS + 0x10, &[1]);
    assert_eq!(check(&mut core, &build()), Err(Refusal::Image(BSS)));
}

#[test]
fn the_loaded_exheader_must_still_be_the_expected_one() {
    let folder = TempDir::new().unwrap();
    let mut core = console(&folder);
    for at in 0..4 {
        let header = &mut core.system.title.as_mut().unwrap().exheader;
        let changed = [
            &mut header.text.size,
            &mut header.rodata.size,
            &mut header.data.size,
            &mut header.bss_size,
        ];
        let size = changed.into_iter().nth(at).unwrap();
        let before = *size;
        *size += 4;
        assert_eq!(check(&mut core, &build()), Err(Refusal::Layout), "{at}");
        let header = &mut core.system.title.as_mut().unwrap().exheader;
        let changed = [
            &mut header.text.size,
            &mut header.rodata.size,
            &mut header.data.size,
            &mut header.bss_size,
        ];
        *changed.into_iter().nth(at).unwrap() = before;
        assert_eq!(check(&mut core, &build()), Ok(()));
    }
}

#[test]
fn a_layer_laid_over_the_game_is_refused() {
    let folder = TempDir::new().unwrap();
    let mut core = console(&folder);
    let layer = folder.path().join("layer");
    create_dir_all(layer.join("romfs")).unwrap();
    write(layer.join("romfs/DllField.cro"), b"module").unwrap();
    let title = core.system.title.as_mut().unwrap();
    assert!(title.lay_mods(&layer).unwrap().is_some());
    assert_eq!(check(&mut core, &build()), Err(Refusal::Layer));
}

fn ordinary(folder: &TempDir, code: &[u8]) -> Nintendo3Ds {
    let options = Options {
        gpu: false,
        ..Options::new(folder.path().join("console"))
    };
    Nintendo3Ds::open(&rom_of(folder.path(), code), options).unwrap()
}

#[test]
fn a_loaded_code_of_another_size_is_refused() {
    let folder = TempDir::new().unwrap();
    let mut longer = code();
    longer.extend([0; 4]);
    let mut core = ordinary(&folder, &longer);
    assert_eq!(check(&mut core, &build()), Err(Refusal::Code));
}

#[test]
fn a_mod_that_appeared_while_loading_is_refused() {
    let folder = TempDir::new().unwrap();
    let mut core = console(&folder);
    let mods = folder
        .path()
        .join("console/mods")
        .join(format!("{TITLE:016X}"));
    create_dir_all(&mods).unwrap();
    write(mods.join("code.bin"), code()).unwrap();
    let found = check(&mut core, &build());
    assert_eq!(found, Err(Refusal::Mod(mods.join("code.bin"))));
}

#[test]
fn a_segment_mapped_with_other_rights_is_refused() {
    let folder = TempDir::new().unwrap();
    let mut core = console(&folder);
    let memory = &mut core.system.memory;
    let found = *memory.mappings().find(|m| m.base == RODATA).unwrap();
    memory.unmap(found.base, found.size);
    let rights = Permission::RW;
    memory.map(found.base, found.paddr, found.size, rights, found.state);
    assert_eq!(check(&mut core, &build()), Err(Refusal::Layout));
}

#[test]
fn a_read_only_page_beyond_data_in_the_bss_is_refused() {
    let folder = TempDir::new().unwrap();
    let mut core = console(&folder);
    let page = 0x1000;
    let last = BSS + page;
    let found = *core.system.memory.mapping_at(last).unwrap();
    assert_eq!((found.base, found.size), (DATA + page, 2 * page));
    assert_eq!(found.permission, Permission::RW);
    assert!(last < DATA + build().data[2] + build().bss);
    let denied = Err(Refusal::Layout);
    for (rights, expected) in [(Permission::RW, Ok(())), (Permission::READ, denied)] {
        let memory = &mut core.system.memory;
        memory.unmap(last, page);
        memory.map(last, found.paddr + page, page, rights, found.state);
        assert_eq!(memory.mapping_at(BSS).unwrap().permission, Permission::RW);
        assert_eq!(memory.mapping_at(last).unwrap().permission, rights);
        assert_eq!(check(&mut core, &build()), expected);
    }
}

#[test]
fn another_title_than_expected_is_not_opened_nor_claimed() {
    let folder = TempDir::new().unwrap();
    let data = folder.path().join("console");
    let options = Options {
        gpu: false,
        ..Options::new(&data)
    };
    let rom = rom_of(folder.path(), &code());
    let found = Nintendo3Ds::open_as(&rom, options, Some(TITLE + 1));
    assert_eq!(found.err(), Some(Error::BadRom));
    assert!(!data.join("user").exists());
}
