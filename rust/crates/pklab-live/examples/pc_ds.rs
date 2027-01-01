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
    let boxes = bytes[b..b + (stride * n) as usize].to_vec();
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

fn main() {
    let mut args = env::args_os().skip(1);
    let rom = Arc::new(fs::read(args.next().unwrap()).unwrap());
    let save = fs::read(args.next().unwrap()).unwrap();
    let out = args.next().unwrap();
    let dir = Path::new(&out);
    fs::create_dir(dir).unwrap();
    let mut ds = start(&rom, &save);
    let initial = inventory(&mut ds, 343);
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
    let (a, _) =
        pklab_rom::nds::narc::spans(&different, "fielddata/script/scr_seq.narc").unwrap()[211];
    different[a] ^= 1;
    assert!(pc::can_open(&before, &different));
    assert!(pc::open(&mut ds, &different, NintendoDs::is_resting).is_err());
    assert!(ram(&mut ds) == before);
    drop(different);
    pc::open(&mut ds, &rom, NintendoDs::is_resting).unwrap();
    run(&mut ds, 200, 0);
    capture(&ds, dir, "pc-route");
    assert!(!pc::can_open(&ram(&mut ds), &rom));
    press(&mut ds, "UUA");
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
    let deposited = inventory(&mut ds, 343);
    assert_eq!(deposited.0, initial.0[..1]);
    assert_eq!(deposited.1[..136], initial.0[1]);
    assert_eq!(deposited.1[136..], initial.1[136..]);
    run(&mut ds, 10, 128);
    assert!(!pc::can_open(&ram(&mut ds), &rom));
    run(&mut ds, 290, 128);
    run(&mut ds, 30, 0);
    run(&mut ds, 47, 16);
    run(&mut ds, 30, 0);
    run(&mut ds, 55, 64);
    run(&mut ds, 170, 0);
    capture(&ds, dir, "boutique");
    assert!(inventory(&mut ds, 419) == deposited);
    pc::open(&mut ds, &rom, NintendoDs::is_resting).unwrap();
    run(&mut ds, 200, 0);
    capture(&ds, dir, "pc-boutique");
    press(&mut ds, "ADDDA");
    run(&mut ds, 120, 0);
    press(&mut ds, "BB");
    run(&mut ds, 240, 0);
    run(&mut ds, 24, 64);
    run(&mut ds, 50, 0);
    assert!(inventory(&mut ds, 419) == initial);
    press(&mut ds, "X");
    assert!(pc::open(&mut ds, &rom, NintendoDs::is_resting).is_err());
    press(&mut ds, "DDDDA");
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
    assert!(inventory(&mut restarted, 419) == initial);
}
