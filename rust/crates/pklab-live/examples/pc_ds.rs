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
    if &rom[12..15] == b"ADA" || &rom[12..15] == b"APA" {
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

fn without_friendship(raw: &[u8]) -> Vec<u8> {
    use pklab_save::pk::{pk45_pack, pk45_unpack};
    if raw[..8] == [0; 8] {
        return raw.to_vec();
    }
    let mut mon = pk45_unpack(raw).unwrap();
    assert_eq!(pk45_pack(&mon).unwrap(), raw, "somme de contrôle");
    mon.parts[0][12] = 0;
    pk45_pack(&mon).unwrap()
}

fn inventory(ds: &mut NintendoDs, zone: u16) -> (Vec<Vec<u8>>, Vec<u8>) {
    let bytes = ram(ds);
    let game = Game::detect(&bytes).unwrap();
    let reader = Reader::locate(&bytes, game, 8).unwrap();
    let i = (reader.anchor() - BASE) as usize;
    let party = if game.gen == 5 {
        reader.anchor()
    } else {
        u32::from_le_bytes(bytes[i..i + 4].try_into().unwrap()) + game.party
    };
    let place = reader.location(&bytes, party).unwrap();
    assert_eq!(place.zone, zone);
    let p = (party - BASE) as usize;
    let count = bytes[p - 4] as usize;
    let team = (0..count)
        .map(|i| without_friendship(&bytes[p + game.slot as usize * i..][..136]))
        .collect();
    let (offset, stride, n) = game.boxes();
    let b = p.checked_add_signed(offset as isize).unwrap();
    let boxes: Vec<u8> = bytes[b..b + (stride * n) as usize]
        .chunks_exact(stride as usize)
        .flat_map(|x| x[..4080].chunks(136).flat_map(without_friendship))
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

fn prepared(
    save: &[u8],
    donor: Option<Vec<u8>>,
    family: pklab_save::family::Family,
    girl: bool,
) -> Vec<u8> {
    use pklab_save::{
        family::Family,
        gen4::{trainer_at, Block, Gen4},
        pk::{pk45_pack, pk45_unpack},
        save::Where,
    };
    let (mut game, _) = Gen4::new(save, family).unwrap();
    let p = game.party_count_at();
    if let Some(donor) = donor {
        let (pt, _) = Gen4::new(&donor, Family::Pt).unwrap();
        let src = pt.party_count_at() + 240;
        assert!(game.raw[p] >= 1);
        game.raw[p + 240..p + 4 + 6 * 236].fill(0);
        assert_eq!(pt.raw[pt.party_count_at()], 2);
        game.raw[p] = 2;
        game.raw[p + 240..p + 476].copy_from_slice(&pt.raw[src..src + 236]);
    }
    let base = game.block_at(Block::General);
    let keys = match family {
        Family::Dp => 0x8b8,
        Family::Pt => 0x8c4,
        _ => 0x8d8,
    } + base;
    let free = (0..50).find(|i| game.raw[keys + i * 4..][..2] == [0, 0]);
    let at = keys + free.unwrap() * 4;
    game.raw[at..at + 4].copy_from_slice(&[0xc2, 1, 1, 0]);
    if girl {
        let at = base + trainer_at(family) + 0x18;
        assert_eq!(game.raw[at], 0);
        game.raw[at] = 1;
    }
    game.fix(Block::General).unwrap();
    let model = game.read(Where::Party(0));
    let spots = [(1, 0), (1, 29), (2, 7), (11, 15), (16, 3), (17, 29)];
    for (i, (b, slot)) in spots.into_iter().enumerate() {
        let mut mon = pk45_unpack(&model).unwrap();
        mon.parts[0][22] = i as u8 + 1;
        let one = pk45_pack(&mon).unwrap();
        game.write(Where::Box(b, slot), &one[..136]).unwrap();
    }
    game.raw
}

fn steps(ds: &mut NintendoDs, script: &str) {
    for step in script.split(' ') {
        if let Some((n, keys)) = step.split_once(':') {
            run(ds, n.parse().unwrap(), keys.parse().unwrap());
        } else if let Ok(n) = step.parse() {
            run(ds, n, 0);
        } else {
            press(ds, step);
        }
    }
}

fn ready(ds: &mut NintendoDs, rom: &[u8]) -> bool {
    pc::can_open(&ram(ds), rom)
}

struct Tour {
    family: pklab_save::family::Family,
    system: u32,
    script: (&'static str, usize),
    route: u16,
    inside: u16,
    empty_slot: bool,
    deposit: &'static str,
    last: &'static str,
    leave: &'static str,
    approach: &'static str,
    door: u32,
    withdraw: &'static str,
    done: &'static str,
    bike: [&'static str; 2],
    grass: [&'static str; 3],
    talk: &'static str,
}

const WHITE: Tour = Tour {
    family: pklab_save::family::Family::Bw,
    system: 0x21461e8,
    script: ("a/0/5/7", 868),
    route: 317,
    inside: 390,
    empty_slot: false,
    deposit: "UUUA 60 RAA 40 LL 50 A 50 R 40",
    last: "LAA 50 LDA 40",
    leave: "B 50 BB 80 BB 200",
    approach: "290:128 40 48:32 40 127:128 30 48:32 40",
    door: 64,
    withdraw: "RRRRR 40 A 50 A 50 UUA 60 RA 50",
    done: "BBBBB 220 24:64 60",
    bike: [
        "340:128 40 X 60 DDA 210 L 60 DD 20 A 60 A 300",
        "X 60 DDA 210 A 60 A 300",
    ],
    grass: ["48:64", "60:16", "60:32"],
    talk: "48:128 20 48:16 20 24:64 20 A 20",
};

const BLACK2: Tour = Tour {
    family: pklab_save::family::Family::B2w2,
    system: 0x2141114,
    script: ("a/0/5/6", 1244),
    route: 437,
    inside: 438,
    empty_slot: true,
    approach: "70:32 30 65:128 45 45:16 30",
    door: 128,
    done: "BBBBB 220 24:128 60",
    bike: [
        "X 60 DDA 210 LL 60 DDD 20 A 60 A 300",
        "X 60 DDA 210 A 60 A 300",
    ],
    grass: ["70:16", "60:16", "60:32"],
    talk: "30:32 20 20:64 20 A 20",
    ..WHITE
};

const WHITE2: Tour = Tour {
    system: 0x2141134,
    ..BLACK2
};

fn marked_copies(save: &[u8], tour: &Tour) -> Vec<u8> {
    use pklab_save::{
        gen5::{bag_block, Gen5},
        pk::{pk45_pack, pk45_unpack},
        save::Where,
    };
    let (mut game, _) = Gen5::new(save, tour.family).unwrap();
    let model = game.read(Where::Party(0));
    let marked = |mark: u8| {
        let mut mon = pk45_unpack(&model).unwrap();
        mon.parts[0][22] = mark;
        pk45_pack(&mon).unwrap()
    };
    if tour.empty_slot {
        assert_eq!(game.raw[0x18e04], 1);
        game.raw[0x18e04] = 2;
    }
    game.write(Where::Party(1), &marked(1)).unwrap();
    let spots = [(1, 0), (1, 29), (2, 7), (11, 15), (22, 3), (23, 29)];
    for (i, (b, slot)) in spots.into_iter().enumerate() {
        let one = marked(i as u8 + 2);
        game.write(Where::Box(b, slot), &one[..136]).unwrap();
    }
    let bag = bag_block(tour.family);
    let keys = bag.0 + 0x4d8;
    let free = (0..83).find(|i| game.raw[keys + i * 4..][..2] == [0, 0]);
    let at = keys + free.unwrap() * 4;
    game.raw[at..at + 4].copy_from_slice(&[0xc2, 1, 1, 0]);
    game.fix(bag).unwrap();
    game.finish().unwrap()
}

fn unova(rom: &Arc<Vec<u8>>, save: &[u8], dir: &Path, tour: &Tour) {
    let save = &marked_copies(save, tour)[..];
    fs::write(dir.join("depart.sav"), save).unwrap();
    let mut ds = start(rom, save);
    let initial = inventory(&mut ds, tour.route);
    assert_eq!(initial.0.len(), 2);
    capture(&ds, dir, "01-route");
    assert!(ready(&mut ds, rom));
    steps(&mut ds, "X 60");
    capture(&ds, dir, "02-menu");
    assert!(!ready(&mut ds, rom));
    assert!(pc::open(&mut ds, rom, NintendoDs::is_resting).is_err());
    steps(&mut ds, "B 90");
    assert!(ready(&mut ds, rom));
    while !ds.is_resting() {
        run(&mut ds, 1, 0);
    }
    let before = ram(&mut ds);
    let mut different = rom.as_ref().clone();
    let (archive, member) = tour.script;
    let (bank, _) = pklab_rom::nds::narc::spans(rom, archive).unwrap()[member];
    different[bank + 0x300] ^= 1;
    assert!(pc::can_open(&before, &different));
    assert!(pc::open(&mut ds, &different, NintendoDs::is_resting).is_err());
    assert!(ram(&mut ds) == before);
    println!("echec force : memoire identique");
    drop(different);
    pc::open(&mut ds, rom, NintendoDs::is_resting).unwrap();
    for _ in 0..40 {
        assert!(!ready(&mut ds, rom));
        run(&mut ds, 5, 0);
    }
    capture(&ds, dir, "03-pc-route");
    steps(&mut ds, tour.deposit);
    steps(&mut ds, tour.last);
    capture(&ds, dir, "04-dernier");
    steps(&mut ds, tour.leave);
    capture(&ds, dir, "05-retour");
    let deposited = inventory(&mut ds, tour.route);
    assert_eq!(deposited.0.len(), 1);
    let filled = |boxes: &[u8]| {
        let used = boxes.chunks(136).filter(|one| one[..8] != [0; 8]);
        used.count()
    };
    println!("boites occupees : {}", filled(&initial.1));
    assert_eq!(filled(&initial.1), 6);
    assert_ne!(initial.0[0], initial.0[1]);
    let moved = initial.0.iter().find(|one| **one != deposited.0[0]);
    let moved = moved.unwrap();
    let stored: Vec<_> = (0..720)
        .filter(|i| deposited.1[i * 136..][..136] != initial.1[i * 136..][..136])
        .collect();
    assert_eq!(stored.len(), 1);
    assert_eq!(&deposited.1[stored[0] * 136..][..136], &moved[..]);
    run(&mut ds, 10, 128);
    assert!(!ready(&mut ds, rom));
    steps(&mut ds, tour.approach);
    capture(&ds, dir, "06-porte");
    let mut closed = 0;
    for i in 0..60 {
        run(&mut ds, 4, if i < 12 { tour.door } else { 0 });
        closed += usize::from(!ready(&mut ds, rom));
    }
    println!("passage de la porte : {closed}/60 mesures refusent");
    assert!(closed > 12);
    capture(&ds, dir, "07-maison");
    assert!(inventory(&mut ds, tour.inside) == deposited);
    pc::open(&mut ds, rom, NintendoDs::is_resting).unwrap();
    steps(&mut ds, "200");
    capture(&ds, dir, "08-pc-maison");
    steps(&mut ds, tour.withdraw);
    capture(&ds, dir, "09-retrait");
    steps(&mut ds, tour.done);
    capture(&ds, dir, "10-marche");
    let restored = inventory(&mut ds, tour.inside);
    assert_eq!(restored.0.len(), 2);
    assert!(restored.1 == initial.1);
    assert!(initial.0.iter().all(|one| restored.0.contains(one)));
    steps(&mut ds, "X 60 DDDA 250 A 120");
    assert!(!ready(&mut ds, rom));
    steps(&mut ds, "700");
    capture(&ds, dir, "11-sauvegarde");
    steps(&mut ds, "BB 200");
    assert!(ready(&mut ds, rom));
    let saved = ds.save_data().unwrap();
    assert_ne!(saved.as_slice(), save);
    fs::write(dir.join("fin.sav"), &saved).unwrap();
    drop(ds);
    let mut ds = start(rom, &saved);
    capture(&ds, dir, "12-reprise");
    assert!(inventory(&mut ds, tour.inside) == restored);
    assert!(ready(&mut ds, rom));
    println!("cycle complet");
    drop(ds);
    unova_refusals(rom, save, dir, tour);
}

fn unova_refusals(rom: &Arc<Vec<u8>>, save: &[u8], dir: &Path, tour: &Tour) {
    let mut ds = start(rom, save);
    steps(&mut ds, tour.bike[0]);
    capture(&ds, dir, "13-velo");
    assert!(!ready(&mut ds, rom));
    assert!(pc::open(&mut ds, rom, NintendoDs::is_resting).is_err());
    steps(&mut ds, "20:16 60");
    assert!(!ready(&mut ds, rom));
    steps(&mut ds, tour.bike[1]);
    capture(&ds, dir, "14-descente");
    assert!(ready(&mut ds, rom));
    steps(&mut ds, "X 60 DDA 210");
    assert!(!ready(&mut ds, rom));
    drop(ds);
    let mut ds = start(rom, save);
    steps(&mut ds, tour.talk);
    capture(&ds, dir, "15-dialogue");
    for _ in 0..30 {
        assert!(!ready(&mut ds, rom));
        run(&mut ds, 2, 0);
    }
    drop(ds);
    let mut ds = start(rom, save);
    steps(&mut ds, tour.grass[0]);
    let mut streak = 0;
    for i in 0..1200 {
        let (_, keys) = tour.grass[1 + i / 15 % 2].split_once(':').unwrap();
        run(&mut ds, 4, keys.parse().unwrap());
        let bytes = ram(&mut ds);
        let word = |at: u32| {
            let at = (at - BASE) as usize;
            u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap())
        };
        let fighting = word(word(tour.system) + 32) == 0;
        if fighting {
            assert!(!pc::can_open(&bytes, rom));
            streak += 1;
        }
        if streak == 150 {
            break;
        }
    }
    assert_eq!(streak, 150);
    capture(&ds, dir, "16-combat");
    assert!(pc::open(&mut ds, rom, NintendoDs::is_resting).is_err());
    println!("refus verifies : velo, sac, dialogue, combat");
}

fn main() {
    let mut args = env::args_os().skip(1);
    let rom = Arc::new(fs::read(args.next().unwrap()).unwrap());
    let mut save = fs::read(args.next().unwrap()).unwrap();
    let out = args.next().unwrap();
    let dir = Path::new(&out);
    fs::create_dir(dir).unwrap();
    let tour = match &rom[12..15] {
        b"IRA" => Some(&WHITE),
        b"IRE" => Some(&BLACK2),
        b"IRD" => Some(&WHITE2),
        _ => None,
    };
    if let Some(tour) = tour {
        unova(&rom, &save, dir, tour);
        return;
    }
    let diamond = matches!(&rom[12..15], b"ADA" | b"APA");
    let johto = matches!(&rom[12..15], b"IPG" | b"IPK");
    let (route, inside) = if johto { (33, 61) } else { (343, 419) };
    use pklab_save::family::Family;
    let family = match (diamond, johto) {
        (true, _) => Family::Dp,
        (_, true) => Family::Hgss,
        _ => Family::Pt,
    };
    let donor = (family != Family::Pt).then(|| fs::read(args.next().unwrap()).unwrap());
    save = prepared(&save, donor, family, args.next().is_some());
    fs::write(dir.join("depart.sav"), &save).unwrap();
    let mut ds = start(&rom, &save);
    if diamond {
        run(&mut ds, 52, 32);
        run(&mut ds, 25, 0);
        run(&mut ds, 285, 64);
        run(&mut ds, 50, 0);
    }
    let initial = inventory(&mut ds, route);
    assert_eq!(initial.0.len(), 2);
    let used = initial.1.chunks(136).filter(|one| one[..8] != [0; 8]);
    assert_eq!(used.count(), 6);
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
