use pklab_emu::{gb::GameBoy, gba::GameBoyAdvance, Emulator};
use std::fs;
use std::path::Path;

const A: u32 = 1;
const B: u32 = 2;
const START: u32 = 8;
const UP: u32 = 64;

fn save_from_the_menu(core: &mut dyn Emulator) {
    let mut keys = vec![(60, 0), (6, START), (60, 0)];
    keys.extend([(6, UP), (24, 0)].repeat(3));
    keys.extend([(6, A), (114, 0)].repeat(14));
    keys.extend([(6, B), (30, 0)].repeat(3));
    keys.push((300, 0));
    for (frames, key) in keys {
        for _ in 0..frames {
            core.run_frame(key);
        }
    }
}

fn open(folder: &Path, name: &str) -> Box<dyn Emulator> {
    let rom = |end: &str| fs::read(folder.join(name).with_extension(end));
    match rom("gbc") {
        Ok(rom) => Box::new(GameBoy::new(rom).unwrap()),
        Err(_) => Box::new(GameBoyAdvance::new(rom("gba").unwrap()).unwrap()),
    }
}

#[test]
#[ignore = "lit PKLAB_ROMS, un dossier de copies de ROMs, de sauvegardes et d'états mGBA"]
fn boxes_come_back_with_the_state() {
    let folder = std::env::var("PKLAB_ROMS").unwrap();
    let folder = Path::new(&folder);
    for (name, spoiled) in [
        ("or", 0x2E00..0x3100),
        ("ag", 0x2E00..0x3100),
        ("cr", 0x2E00..0x3100),
        ("em", 0x0000..0x1C000),
        ("rf", 0x0000..0x1C000),
    ] {
        let file = |end: &str| fs::read(folder.join(name).with_extension(end)).unwrap();
        let mut core = open(folder, name);
        let mut finish = |state: &[u8], save: &[u8]| {
            core.load_save_data(save).unwrap();
            core.load_state(state).unwrap();
            assert!(core.save_data().unwrap()[spoiled.clone()] == save[spoiled.clone()]);
            let own = core.save_state().unwrap();
            save_from_the_menu(&mut *core);
            (own, core.save_data().unwrap())
        };
        let mgba = file("ss1");
        let (own, expected) = finish(&mgba, &file("sav"));
        assert!(
            expected != file("sav"),
            "{name} : le jeu n'a pas sauvegardé"
        );
        let mut later = file("sav");
        later[spoiled.clone()].fill(0);
        for (kind, state) in [("PKLab", &own), ("mGBA", &mgba)] {
            let (_, done) = finish(state, &later);
            let same = done[spoiled.clone()] == expected[spoiled.clone()];
            println!("{name} {kind} : boites identiques {same}");
            assert!(same, "{name} {kind}");
        }
    }
}
