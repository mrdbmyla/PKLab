use pklab_emu::{nds::NintendoDs, Emulator};
use pklab_live::nds::{pc, Game, Reader, BASE, SIZE};
use std::{env, fs, path::Path, sync::Arc};

fn run(ds: &mut NintendoDs, frames: usize, keys: u32) {
    let mut audio = Vec::new();
    for i in 0..frames {
        if i + 3 < frames {
            ds.skip_picture();
        }
        ds.run_frame(keys);
        ds.take_audio(&mut audio);
        audio.clear();
        assert!(!ds.is_stopped());
    }
}

fn press(ds: &mut NintendoDs, keys: &str) {
    for k in keys.chars() {
        let key = match k {
            'A' => 1,
            'B' => 2,
            'R' => 16,
            'L' => 32,
            'U' => 64,
            'D' => 128,
            'X' => 1024,
            _ => panic!(),
        };
        run(ds, 4, key);
        run(ds, 25, 0);
    }
}

fn start(rom: &Arc<Vec<u8>>, save: &[u8]) -> NintendoDs {
    let mut ds = NintendoDs::new(Arc::clone(rom)).unwrap();
    ds.load_save_data(save).unwrap();
    run(&mut ds, 1000, 0);
    press(&mut ds, "AA");
    run(&mut ds, 130, 0);
    press(&mut ds, "A");
    run(&mut ds, 210, 0);
    press(&mut ds, "A");
    run(&mut ds, 600, 0);
    if &rom[12..15] == b"ADA" {
        press(&mut ds, "A");
        run(&mut ds, 180, 0);
        press(&mut ds, "A");
        run(&mut ds, 500, 0);
    }
    ds
}

fn ram(ds: &mut NintendoDs) -> Vec<u8> {
    let mut ram = vec![0; SIZE];
    ds.read(BASE, &mut ram);
    ram
}

fn inventory(ds: &mut NintendoDs, zone: u16) -> (Vec<Vec<u8>>, Vec<u8>) {
    let bytes = ram(ds);
    let game = Game::detect(&bytes).unwrap();
    let reader = Reader::locate(&bytes, game, 8).unwrap();
    let i = (reader.anchor() - BASE) as usize;
    let party = u32::from_le_bytes(bytes[i..i + 4].try_into().unwrap()) + game.party;
    let place = reader.location(&bytes, party).unwrap();
    assert_eq!(place.zone, zone);
    let p = (party - BASE) as usize;
    let count = bytes[p - 4] as usize;
    let team = (0..count)
        .map(|i| bytes[p + 236 * i..p + 236 * i + 136].to_vec())
        .collect();
    let (offset, stride, n) = game.boxes();
    let b = p + offset as usize;
    let boxes: Vec<u8> = bytes[b..b + (stride * n) as usize]
        .chunks_exact(stride as usize)
        .flat_map(|x| x[..4080].iter().copied())
        .collect();
    println!(
        "{zone} ({},{}): {count} Pokémon, {} emplacements",
        place.x,
        place.y,
        boxes.len() / 136
    );
    (team, boxes)
}

fn capture(ds: &NintendoDs, dir: &Path, name: &str) {
    let file = fs::File::create_new(dir.join(format!("{name}.png"))).unwrap();
    let mut encoder = png::Encoder::new(file, 256, 384);
    encoder.set_color(png::ColorType::Rgb);
    let pixels: Vec<_> = ds
        .frame()
        .pixels
        .iter()
        .flat_map(|x| x.to_le_bytes().into_iter().take(3))
        .collect();
    encoder
        .write_header()
        .unwrap()
        .write_image_data(&pixels)
        .unwrap();
}

fn with_second_member(save: &[u8], donor: &[u8], family: pklab_save::family::Family) -> Vec<u8> {
    use pklab_save::{
        family::Family,
        gen4::{Block, Gen4},
    };
    let (mut game, _) = Gen4::new(save, family).unwrap();
    let (pt, _) = Gen4::new(donor, Family::Pt).unwrap();
    let p = game.party_count_at();
    let src = pt.party_count_at() + 240;
    assert_eq!(game.raw[p], 1);
    assert_eq!(pt.raw[pt.party_count_at()], 2);
    game.raw[p] = 2;
    game.raw[p + 240..p + 476].copy_from_slice(&pt.raw[src..src + 236]);
    game.fix(Block::General).unwrap();
    game.raw
}

fn main() {
    let mut args = env::args_os().skip(1);
    let rom = Arc::new(fs::read(args.next().unwrap()).unwrap());
    let mut save = fs::read(args.next().unwrap()).unwrap();
    let out = args.next().unwrap();
    let dir = Path::new(&out);
    fs::create_dir(dir).unwrap();
    let diamond = &rom[12..15] == b"ADA";
    let johto = &rom[12..15] == b"IPG";
    let (route, inside) = if johto { (33, 61) } else { (343, 419) };
    if diamond || johto {
        save = with_second_member(
            &save,
            &fs::read(args.next().unwrap()).unwrap(),
            if johto {
                pklab_save::family::Family::Hgss
            } else {
                pklab_save::family::Family::Dp
            },
        );
    }
    let mut ds = start(&rom, &save);
    if diamond {
        run(&mut ds, 52, 32);
        run(&mut ds, 25, 0);
        run(&mut ds, 285, 64);
        run(&mut ds, 50, 0);
    }
    let initial = inventory(&mut ds, route);
    assert_eq!(initial.0.len(), 2);
    capture(&ds, dir, "route");
    assert!(pc::can_open(&ram(&mut ds), &rom));
    for _ in 0..4 {
        if ds.is_resting() {
            break;
        }
        run(&mut ds, 1, 0);
    }
    assert!(ds.is_resting());
    let before = ram(&mut ds);
    let mut different = rom.as_ref().clone();
    if !diamond && !johto {
        let mut localized = before.clone();
        for &language in b"EFIDJSK" {
            different[15] = language;
            localized[0x3ffe0f] = language;
            assert!(pc::can_open(&localized, &different));
        }
        different[15] = rom[15];
        assert!(!pc::can_open(&localized, &different));
    }
    let (archive, member) = if johto {
        ("a/0/1/2", 3)
    } else if diamond {
        ("fielddata/script/scr_seq_release.narc", 205)
    } else {
        ("fielddata/script/scr_seq.narc", 211)
    };
    let (a, _) = pklab_rom::nds::narc::spans(&different, archive).unwrap()[member];
    different[a] ^= 1;
    assert!(pc::can_open(&before, &different));
    assert!(pc::open(&mut ds, &different, NintendoDs::is_resting).is_err());
    assert!(ram(&mut ds) == before);
    drop(different);
    pc::open(&mut ds, &rom, NintendoDs::is_resting).unwrap();
    run(&mut ds, 210, 0);
    capture(&ds, dir, "pc-route");
    assert!(!pc::can_open(&ram(&mut ds), &rom));
    press(&mut ds, "UUA");
    if johto {
        run(&mut ds, 60, 0);
        press(&mut ds, "RAA");
        run(&mut ds, 50, 0);
        press(&mut ds, "R");
        run(&mut ds, 50, 0);
        press(&mut ds, "A");
        run(&mut ds, 60, 0);
        capture(&ds, dir, "depot");
        press(&mut ds, "LL");
        run(&mut ds, 50, 0);
        press(&mut ds, "A");
        run(&mut ds, 50, 0);
        press(&mut ds, "RRD");
        run(&mut ds, 60, 0);
        press(&mut ds, "A");
        run(&mut ds, 50, 0);
        capture(&ds, dir, "dernier");
        press(&mut ds, "BBBBBBB");
        run(&mut ds, 240, 0);
    } else {
        run(&mut ds, 40, 0);
        press(&mut ds, "RADDDA");
        run(&mut ds, 60, 0);
        press(&mut ds, "A");
        run(&mut ds, 120, 0);
        press(&mut ds, "LAA");
        run(&mut ds, 30, 0);
        capture(&ds, dir, "dernier");
        press(&mut ds, "BB");
        run(&mut ds, 60, 0);
        capture(&ds, dir, "depot");
        press(&mut ds, "BB");
        run(&mut ds, 210, 0);
    }
    let deposited = inventory(&mut ds, route);
    assert_eq!(deposited.0, initial.0[..1]);
    assert_eq!(deposited.1[..136], initial.0[1]);
    assert_eq!(deposited.1[136..], initial.1[136..]);
    if johto {
        run(&mut ds, 10, 16);
        assert!(!pc::can_open(&ram(&mut ds), &rom));
        run(&mut ds, 398, 16);
        run(&mut ds, 45, 0);
        run(&mut ds, 110, 64);
        run(&mut ds, 200, 0);
    } else {
        run(&mut ds, 10, 128);
        assert!(!pc::can_open(&ram(&mut ds), &rom));
        run(&mut ds, 290, 128);
        run(&mut ds, 30, 0);
        run(&mut ds, 47, 16);
        run(&mut ds, 30, 0);
        run(&mut ds, 55, 64);
        run(&mut ds, 170, 0);
    }
    capture(&ds, dir, if johto { "laboratoire" } else { "boutique" });
    assert!(inventory(&mut ds, inside) == deposited);
    pc::open(&mut ds, &rom, NintendoDs::is_resting).unwrap();
    run(&mut ds, 200, 0);
    capture(
        &ds,
        dir,
        if johto {
            "pc-laboratoire"
        } else {
            "pc-boutique"
        },
    );
    if johto {
        press(&mut ds, "AA");
        run(&mut ds, 60, 0);
        press(&mut ds, "L");
        run(&mut ds, 60, 0);
        press(&mut ds, "A");
        run(&mut ds, 50, 0);
        capture(&ds, dir, "retrait");
        press(&mut ds, "BBBBBB");
    } else {
        press(&mut ds, "ADDDA");
        run(&mut ds, 120, 0);
        press(&mut ds, "BB");
    }
    run(&mut ds, 240, 0);
    run(&mut ds, 24, 64);
    run(&mut ds, 50, 0);
    assert!(inventory(&mut ds, inside) == initial);
    press(&mut ds, "X");
    assert!(pc::open(&mut ds, &rom, NintendoDs::is_resting).is_err());
    press(&mut ds, if johto { "RA" } else { "DDDDA" });
    run(&mut ds, 200, 0);
    press(&mut ds, "A");
    run(&mut ds, 200, 0);
    press(&mut ds, "A");
    run(&mut ds, 1600, 0);
    capture(&ds, dir, "sauvegarde");
    let saved = ds.save_data().unwrap();
    assert_ne!(saved.as_slice(), save.as_slice(), "sauvegarde identique");
    drop(ds);
    let mut restarted = start(&rom, &saved);
    capture(&restarted, dir, "reprise");
    assert!(inventory(&mut restarted, inside) == initial);
}
