use super::native_rom::{build, code, rom_of, BSS, DATA, RODATA, TITLE};
use super::{check, open, Build, Refusal};
use crate::ctr::{Nintendo3Ds, Options};
use crate::Emulator;
use std::fs::{create_dir_all, write};
use tempfile::TempDir;

fn console(folder: &TempDir) -> Nintendo3Ds {
    let options = Options {
        gpu: false,
        ..Options::new(folder.path().join("console"))
    };
    open(&rom_of(folder.path(), &code()), options, &build()).unwrap()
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
