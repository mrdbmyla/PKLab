mod support;

use pklab_data::pyrand::PyRandom;
use pklab_rom::capture::{self, Fighter, Species, Throw};
use pklab_rom::ctr::disk::Disk;
use pklab_rom::ctr::family::Family;
use pklab_rom::ctr::garc::{mini_split, Garc};
use pklab_rom::ctr::{self, code, image, lz11, text, Azahar};
use pklab_rom::nds::{blz, code as nds_code, gfx, narc::Narc, text as nds_text};
use pklab_rom::{
    bw2_coop_patch, bw2_coop_rom, level_cap_ctr, level_cap_ds, level_cap_gb, nature_ctr, nature_ds,
    nature_gb, randomize_bytes, rom_finder, rom_read, shiny_patch,
};
use proptest::prelude::*;
use serde_json::json;
use std::io::Cursor;
use std::path::Path;
use support::{resources, rom_path, root};

const MARKS: [&[u8]; 16] = [
    b"NARC",
    b"BTNF",
    b"GMIF",
    b"CRAG",
    b"OTAF",
    b"BMIF",
    b"darc",
    b"SARC",
    b"CLIM",
    b"FLIM",
    b"imag",
    b"pan1",
    b"\x11\x00\x00\x00",
    b"\xFF\xFF\xFF\xFF",
    b"\x00\x00\x00\x80",
    b"NCSD",
];

fn hostile(size: usize) -> impl Strategy<Value = Vec<u8>> {
    let small = prop_oneof![Just(0_u8), Just(1), Just(4), Just(0xFF), any::<u8>()];
    let marks = proptest::collection::vec((0..size, 0..MARKS.len()), 0..6);
    (proptest::collection::vec(small, 0..size), marks).prop_map(|(mut data, marks)| {
        for (at, mark) in marks {
            if let Some(place) = data.get_mut(at..at + MARKS[mark].len()) {
                place.copy_from_slice(MARKS[mark]);
            }
        }
        data
    })
}

fn readers(data: &[u8]) {
    let _ = blz::decompress(data);
    let _ = code::blz(data);
    let _ = lz11::unpack(data);
    let _ = Garc::new(data.to_vec());
    let _ = mini_split(data);
    let _ = Narc::parse(data);
    let _ = nds_text::TextBank::parse(data);
    let _ = nds_text::Messages::parse(data);
    let _ = nds_text::names5(data);
    let _ = text::lines(data);
    let _ = text::strings(data);
    let _ = text::cleaned(data);
    let _ = image::darc(data);
    let _ = image::sarc(data);
    let _ = image::bclim(data);
    let _ = image::bflim(data);
    let _ = image::layout_panes(data);
    let _ = gfx::tiles4(data);
    let _ = gfx::first_cell(data);
    let _ = gfx::palette(data, 16);
    let _ = code::amx_code(data);
    let _ = code::ips(Some(data), &[(3, vec![1])]);
    let _ = nds_code::arm9_read(data);
    let _ = nds_code::overlay_read(data, 1);
    let _ = rom_finder::identify(data);
    let _ = bw2_coop_rom::verify(data);
}

fn patches(data: &[u8]) {
    let caps = [10; 13];
    let mut log = Vec::new();
    for key in ["POKEMON PL", "POKEMON SS", "POKEMON B", "POKEMON B2"] {
        let mut rom = data.to_vec();
        level_cap_ds::patch(&mut rom, key, &caps[..9], &mut log);
        level_cap_ds::original_overlay(data, key);
        nature_ds::patch(&mut rom, key, &mut log);
    }
    for key in ["EMERALD", "FIRERED", "CRYSTAL", "GOLD"] {
        for count in 8..=caps.len() {
            level_cap_gb::patch(&mut data.to_vec(), key, &caps[..count], &mut log);
        }
        nature_gb::patch(&mut data.to_vec(), key, &mut log);
    }
    for family in [Family::Xy, Family::Oras, Family::Sm, Family::Usum] {
        level_cap_ctr::patch(data, family, &caps[..9], &mut log);
        nature_ctr::patch(data, family, &mut log);
    }
    let _ = shiny_patch::ctr_patch(data, "512");
    let _ = shiny_patch::patch_gba(&mut data.to_vec(), "512", &mut log);
    let _ = shiny_patch::patch_gbc(&mut data.to_vec(), "512", &mut log);
    let _ = shiny_patch::patch_nds(&mut data.to_vec(), "512", &mut log);
}

fn options() -> serde_json::Value {
    json!({"wild": "zone", "trainers": "random", "starters": "random", "statics": "random", "learnsets": "random",
           "types": "random", "abilities": "random", "hardcore": true, "levelCap": true, "seed": 1, "tms": "random"})
}

fn whole(name: &str, rom: Vec<u8>) {
    let res = resources("fr");
    if name.ends_with(".3ds") {
        let azahar = Azahar {
            folder: Path::new("Z:\\azahar"),
            used: &[],
        };
        if let Ok(disk) = Disk::new(Cursor::new(rom)) {
            let _ = code::exefs_code(&disk);
            let _ = ctr::plan(&res, Path::new(name), disk, &options(), None, &azahar);
        }
    } else {
        let _ = randomize_bytes(&res, Path::new(name), rom, &options(), None);
    }
}

const HEADS: [(&str, usize, &[u8]); 9] = [
    ("x.gbc", 0x134, b"PM_CRYSTAL"),
    ("x.gbc", 0x134, b"POKEMON_GLDAAUE"),
    ("x.gba", 0xA0, b"POKEMON EMER"),
    ("x.gba", 0xA0, b"POKEMON FIRE"),
    ("x.nds", 0, b"POKEMON PL"),
    ("x.nds", 0, b"POKEMON SS"),
    ("x.nds", 0, b"POKEMON B2"),
    ("x.3ds", 0x100, b"NCSD\0\0\x20\0\0\x5E\x05\0\0\0\x04\0"),
    ("x.3ds", 0x100, b"NCSD\0\0\x20\0\0\x48\x16\0\0\0\x04\0"),
];

proptest! {
    #![proptest_config(ProptestConfig { cases: 400, failure_persistence: None, ..ProptestConfig::default() })]

    #[test]
    fn readers_never_panic(data in hostile(700)) {
        readers(&data);
    }

    #[test]
    fn odds_never_panic(
        (gen, species, level, form) in (0_u8..9, any::<u16>(), any::<Option<u8>>(), any::<u8>()),
        (hp, hp_max, status, turns) in (any::<u16>(), any::<u16>(), any::<u32>(), any::<Option<u32>>()),
        balls in prop::collection::vec((any::<u16>(), any::<u16>()), 0..6),
        (rate, types, speed, sex) in (any::<u8>(), any::<[u8; 2]>(), any::<u8>(), any::<u8>()),
        (contest, safari, hour, month) in (any::<bool>(), any::<bool>(), any::<u8>(), any::<u8>()),
        (pid, dvs) in (any::<Option<u32>>(), any::<Option<(u8, u8)>>()),
    ) {
        let mut balls = balls;
        balls.extend((1..=20).chain([492, 493, 494, 495, 496, 497, 498, 499, 500, 851]).map(|id| (id, 1)));
        let foe = Fighter { species: species % 1000, level, form, pid, attack_speed: dvs, gender: None };
        let throw = Throw {
            gen,
            game: "",
            rom: None,
            foe,
            hp,
            hp_max,
            lead: Some(foe),
            status,
            balls: Some(&balls),
            owned: None,
            turns,
            fishing: None,
            contest,
            safari,
            underwater: None,
            encounters: None,
            cave: None,
            hour,
            month,
        };
        let known = Species { rate, types, speed, gender: sex };
        let _ = capture::odds_with(&throw, |_| Ok(Some(known)));
        let _ = capture::odds(&throw);
    }

    #[test]
    fn coop_code_never_panics(data in hostile(3000), size in 0_usize..0x7800, module in 0_usize..0x8000) {
        let mut code = data;
        code.resize(size, 0);
        let _ = bw2_coop_patch::static_arm9(&code, module);
        let _ = bw2_coop_patch::static_arm9(&code, usize::MAX);
        let _ = bw2_coop_patch::static_state(&code);
    }

    #[test]
    fn patches_never_panic(data in hostile(3000)) {
        patches(&data);
    }

    #[test]
    fn whole_roms_never_panic(data in hostile(0x3000), head in 0..HEADS.len(), size in 0_usize..0x40000) {
        let (name, at, title) = HEADS[head];
        let mut rom = data;
        rom.resize(size, 0);
        if let Some(place) = rom.get_mut(at..at + title.len()) {
            place.copy_from_slice(title);
        }
        whole(name, rom);
    }

    #[test]
    fn packers_are_undone_by_their_readers(data in hostile(3000), repeat in 1_usize..4) {
        let data = data.repeat(repeat);
        if !data.is_empty() {
            prop_assert_eq!(lz11::unpack(&lz11::pack(&data)).expect("lz11"), data.clone());
        }
        if let Some(packed) = blz::compress(&data, 0).expect("blz") {
            prop_assert!(packed.len() < data.len());
            prop_assert_eq!(blz::decompress(&packed).expect("blz"), data);
        }
    }
}

fn unhex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).expect("hex"))
        .collect()
}

#[test]
fn cut_or_changed_valid_files_never_panic() {
    let path = root().join("rust/crates/pklab-rom/tests/golden/images.json");
    let rows: serde_json::Value =
        serde_json::from_slice(&std::fs::read(path).expect("golden")).expect("json");
    let mut rng = PyRandom::from_int(3);
    for row in rows.as_array().expect("cas") {
        let data = unhex(row["data"].as_str().expect("données"));
        for _ in 0..12 {
            let mut bad = data.clone();
            bad.truncate(rng.index(data.len().max(1)));
            readers(&bad);
            bad.clone_from(&data);
            for _ in 0..3 {
                if !bad.is_empty() {
                    let at = rng.index(bad.len());
                    bad[at] = rng.getrandbits(8) as u8;
                }
            }
            readers(&bad);
        }
    }
}

#[test]
fn missing_empty_and_foreign_files_are_refused() {
    let folder = std::env::temp_dir().join(format!("pklab-rom-vide-{}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("dossier");
    let res = resources("fr");
    for (i, (name, at, title)) in HEADS.iter().enumerate() {
        let path = folder.join(format!("{i}{name}"));
        for size in [None, Some(0), Some(5), Some(0x1000)] {
            if let Some(size) = size {
                let mut data = vec![0; size];
                if let Some(place) = data.get_mut(*at..at + title.len()) {
                    place.copy_from_slice(title);
                }
                std::fs::write(&path, data).expect("fichier");
            }
            assert!(rom_read::species_table(&path).is_err());
            let _ = rom_read::item_pockets(&path, &res.data);
            let _ = rom_read::species_names_raw(
                &path,
                nds_text::Charmap::gen4().encode_last("PIKACHU").as_deref(),
            );
            for generation in 2..=7 {
                let _ = rom_read::trade_evolution_rules(&path, generation);
            }
            let _ = bw2_coop_rom::verified_bw2_rom(&path);
        }
    }
    std::fs::remove_dir_all(folder).expect("dossier");
}

#[test]
fn damaged_real_roms_never_panic() {
    let rounds = std::env::var("PKLAB_FUZZ")
        .ok()
        .and_then(|n| n.parse().ok());
    let Some(rounds) = rounds else {
        return;
    };
    std::thread::scope(|scope| {
        for name in [
            "or", "ag", "cr", "ru", "sa", "em", "rf", "vf", "dp", "pt", "ss", "bw", "b2",
        ] {
            let path = rom_path(name);
            let Ok(rom) = std::fs::read(&path) else {
                continue;
            };
            scope.spawn(move || {
                let mut rng = PyRandom::from_text(name);
                let file = path
                    .file_name()
                    .expect("nom")
                    .to_string_lossy()
                    .into_owned();
                for round in 0..rounds {
                    let mut bad = rom.clone();
                    if round % 8 == 7 {
                        bad.truncate(rng.index(rom.len()));
                    } else {
                        for _ in 0..4_usize << (2 * (round % 8)) {
                            let at = rng.index(rom.len());
                            bad[at] = rng.getrandbits(8) as u8;
                        }
                    }
                    whole(&file, bad);
                }
                println!("{name} : {rounds}");
            });
        }
    });
}

#[test]
fn damaged_real_cartridges_never_panic() {
    let rounds = std::env::var("PKLAB_FUZZ").ok();
    let Some(rounds) = rounds.and_then(|n| n.parse::<usize>().ok()) else {
        return;
    };
    std::thread::scope(|scope| {
        for name in ["Y", "RO", "S", "US"] {
            let path = rom_path(name);
            if !path.is_file() {
                continue;
            }
            scope.spawn(move || {
                let mut rng = PyRandom::from_text(name);
                let cart = ctr::Cart::open(Disk::open(&path).expect("rom")).expect("rom");
                let names = (0..400).map(|i| format!("a/{}/{}/{}", i / 100, i / 10 % 10, i % 10));
                let found = names.filter_map(|n| cart.fs.entry(&n).ok());
                let mut places: Vec<(u64, u64)> = found.map(|e| (e.at, e.size)).collect();
                places.retain(|p| p.1 > 0 && p.1 < 6 << 20);
                assert!(places.len() > 50);
                let (res, folder) = (resources("fr"), Path::new("Z:\\azahar"));
                for round in 0..rounds {
                    let mut disk = Disk::open(&path).expect("rom");
                    for (at, size) in &places {
                        for _ in 0..1 + round % 5 {
                            let reach = if round % 2 == 0 {
                                *size
                            } else {
                                200.min(*size)
                            };
                            let spot = at + rng.below(reach);
                            disk.write(spot, vec![rng.getrandbits(8) as u8]);
                        }
                    }
                    let azahar = Azahar { folder, used: &[] };
                    let _ = ctr::plan(&res, &path, disk, &options(), None, &azahar);
                }
                println!("{name} : {rounds}");
            });
        }
    });
}
