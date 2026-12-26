use chrono::{NaiveDate, NaiveDateTime};
use pklab_emu::{gb::GameBoy, gba::GameBoyAdvance, nds::NintendoDs, Emulator};
use std::path::Path;
use std::sync::Arc;

fn noon() -> NaiveDateTime {
    let day = NaiveDate::from_ymd_opt(2026, 12, 24).unwrap();
    day.and_hms_opt(12, 0, 0).unwrap()
}

fn open(rom: &Path) -> Box<dyn Emulator> {
    let data = || std::fs::read(rom).unwrap();
    match rom.extension().unwrap().to_str().unwrap() {
        "gb" | "gbc" => Box::new(GameBoy::new(data()).unwrap()),
        "gba" => Box::new(GameBoyAdvance::new(data()).unwrap()),
        _ => Box::new(NintendoDs::with_clock(Arc::new(data()), Box::new(noon)).unwrap()),
    }
}

#[test]
#[ignore = "lit PKLAB_SKIP, des lignes rom|etat|images de copies de jeux"]
fn real_games_do_not_notice_a_skipped_picture() {
    let list = std::env::var("PKLAB_SKIP").unwrap();
    for line in list.split(';') {
        let [rom, state, count] = line.split('|').collect::<Vec<_>>()[..] else {
            panic!("{line}");
        };
        let (rom, state) = (Path::new(rom), std::fs::read(state).unwrap());
        let [mut whole, mut skipping] = [(); 2].map(|()| {
            let mut core = open(rom);
            core.load_state(&state).unwrap();
            core
        });
        let (mut heard, mut kept) = (vec![], vec![]);
        let (mut drawn, mut other) = (0, vec![]);
        for number in 0..count.parse::<u32>().unwrap() {
            let keys = [16, 32, 1, 128][(number / 40 % 4) as usize] * u32::from(number % 40 < 25);
            if number % 5 != 0 {
                skipping.skip_picture();
            }
            whole.run_frame(keys);
            skipping.run_frame(keys);
            whole.take_audio(&mut heard);
            skipping.take_audio(&mut kept);
            if number % 5 == 0 {
                drawn += 1;
                if whole.frame().pixels != skipping.frame().pixels {
                    other.push(number);
                }
            }
        }
        assert!(whole.save_state() == skipping.save_state());
        assert!(heard == kept && whole.save_data() == skipping.save_data());
        assert!(other.is_empty(), "{drawn} {other:?}");
    }
}
