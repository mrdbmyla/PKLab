use pklab_emu::ctr::{native::open_avatar, Nintendo3Ds, Options};
use pklab_emu::{key, Emulator};
use pklab_live::ctr::{pc, Game, Memory, Reader, Span};
use pklab_live::request::PC_BUSY;
use pklab_save::{ctr::Ctr, pk::pk6_decrypt, save::Where};
use std::{env, fs, io::BufWriter, path::Path};

const MON: usize = 232;
const FRIENDSHIP: [usize; 2] = [0xA2, 0xCA];

struct Live<'a>(&'a mut Nintendo3Ds);

impl Memory for Live<'_> {
    fn read(&mut self, spans: &[Span]) -> Vec<Option<Vec<u8>>> {
        let mut read = |(at, size): &Span| {
            self.0.is_mapped(*at, *size).then(|| {
                let mut raw = vec![0; *size];
                Emulator::read(self.0, *at, &mut raw);
                raw
            })
        };
        spans.iter().map(&mut read).collect()
    }

    fn write(&mut self, _: u32, _: &[u8]) -> bool {
        false
    }
}

struct Stubborn(Nintendo3Ds);

impl Emulator for Stubborn {
    fn run_frame(&mut self, keys: u32) {
        self.0.run_frame(keys);
    }
    fn frame(&self) -> pklab_emu::Frame<'_> {
        self.0.frame()
    }
    fn audio_rate(&self) -> u32 {
        self.0.audio_rate()
    }
    fn take_audio(&mut self, out: &mut Vec<i16>) {
        self.0.take_audio(out);
    }
    fn read(&mut self, address: u32, out: &mut [u8]) {
        Emulator::read(&mut self.0, address, out);
    }
    fn write(&mut self, address: u32, data: &[u8]) {
        if data.len() != 4 {
            Emulator::write(&mut self.0, address, data);
        }
    }
    fn save_data(&mut self) -> Option<Vec<u8>> {
        self.0.save_data()
    }
    fn load_save_data(&mut self, data: &[u8]) -> Result<(), pklab_emu::Error> {
        self.0.load_save_data(data)
    }
    fn save_state(&mut self) -> Result<Vec<u8>, pklab_emu::Error> {
        self.0.save_state()
    }
    fn load_state(&mut self, data: &[u8]) -> Result<(), pklab_emu::Error> {
        self.0.load_state(data)
    }
}

fn start(rom: &Path, dir: &Path, save: &[u8], format: [u8; 16]) -> Nintendo3Ds {
    let _ = fs::remove_dir_all(dir);
    let options = Options {
        gpu: false,
        ..Options::new(dir)
    };
    let mut core = if env::var_os("PKLAB_AVATAR").is_some() {
        open_avatar(rom, options).ok().unwrap()
    } else {
        Nintendo3Ds::open(rom, options).unwrap()
    };
    core.set_save_format(format).unwrap();
    core.load_save_data(save).unwrap();
    core.set_pictures(false);
    for frame in 0..2_400 {
        let keys = match frame {
            600..608 => key::START,
            1_200..1_208 | 1_800..1_808 => key::A,
            _ => 0,
        };
        core.run_frame(keys);
    }
    leave(&mut core);
    wait(&mut core, 120);
    leave(&mut core);
    core
}

fn ready(core: &mut Nintendo3Ds) -> bool {
    let title = core.title_id();
    pc::can_open(&mut Live(core), title)
}

fn wait(core: &mut Nintendo3Ds, frames: u32) {
    for _ in 0..frames {
        core.run_frame(0);
    }
}

fn leave(core: &mut Nintendo3Ds) {
    for _ in 0..40 {
        if ready(core) {
            return;
        }
        steps(core, "B60");
    }
    panic!("toujours pas sur le terrain");
}

fn steps(core: &mut Nintendo3Ds, script: &str) {
    for step in script.split_whitespace() {
        let (name, rest) = step.split_at(1);
        let rest = rest.parse().unwrap_or(36);
        let keys = match name {
            "A" => key::A,
            "B" => key::B,
            "X" => key::X,
            "Y" => key::Y,
            "L" => key::LEFT,
            "R" => key::RIGHT,
            "D" => key::DOWN,
            _ => 0,
        };
        for _ in 0..6 {
            core.run_frame(keys);
        }
        wait(core, rest);
    }
}

fn touch(core: &mut Nintendo3Ds, x: u16, y: u16) {
    core.set_touch(Some((x, y)));
    wait(core, 8);
    core.set_touch(None);
    wait(core, 120);
}

fn capture(core: &mut Nintendo3Ds, dir: &Path, name: &str) {
    core.set_pictures(true);
    wait(core, 2);
    core.set_pictures(false);
    let frame = core.frame();
    let pixels: Vec<u8> = frame.pixels.iter().flat_map(|p| p.to_le_bytes()).collect();
    let file = BufWriter::new(fs::File::create(dir.join(format!("{name}.png"))).unwrap());
    let mut out = png::Encoder::new(file, frame.width, frame.height);
    out.set_color(png::ColorType::Rgba);
    out.set_depth(png::BitDepth::Eight);
    let mut out = out.write_header().unwrap();
    out.write_image_data(&pixels).unwrap();
}

fn open(core: &mut Nintendo3Ds) {
    let title = core.title_id();
    assert!(ready(core));
    pc::open(core, title, Nintendo3Ds::is_mapped).unwrap();
    assert!(!ready(core));
    wait(core, 300);
}

fn plain(raw: &[u8]) -> Vec<u8> {
    let mut mon = pk6_decrypt(&raw[..MON]);
    if mon[8..10] == [0; 2] {
        return vec![];
    }
    for at in FRIENDSHIP {
        mon[at] = 0;
    }
    mon[6..8].fill(0);
    mon
}

type Inventory = (Vec<(u16, Option<u32>)>, Vec<Vec<u8>>);

fn inventory(core: &mut Nintendo3Ds) -> Inventory {
    let game = Game::of_title(core.title_id()).unwrap();
    let mut reader = Reader::default();
    reader.watch(Some(core.title_id()), 5.0).unwrap();
    let party = reader.snapshot(&mut Live(core), 6.0).unwrap().party;
    let (at, count) = game.boxes;
    let size = count as usize * 30 * MON;
    let raw = Live(core).read(&[(at, size)]).pop().flatten().unwrap();
    let mut party: Vec<_> = party.iter().map(|mon| (mon.species, mon.pid)).collect();
    party.sort_unstable();
    (
        party,
        raw.as_chunks::<MON>()
            .0
            .iter()
            .map(|mon| plain(mon))
            .collect(),
    )
}

fn stored(save: &[u8], gen: u8) -> (Vec<Vec<u8>>, Vec<Vec<u8>>) {
    let (save, notes) = Ctr::open(save, gen, None).unwrap();
    assert!(notes.is_empty(), "{notes:?}");
    let party = 0..save.party_count().unwrap();
    let mut party: Vec<_> = party.map(|i| plain(&save.read(Where::Party(i)))).collect();
    party.sort();
    let boxes = (0..save.boxes).flat_map(|b| (0..30).map(move |slot| (b, slot)));
    let boxes = boxes.map(|(b, slot)| plain(&save.read(Where::Box(b, slot))));
    (party, boxes.collect())
}

fn prepared(save: &[u8], gen: u8) -> Vec<u8> {
    let (mut save, _) = Ctr::open(save, gen, None).unwrap();
    let empty = save.empty_slot().unwrap();
    save.set_party_count(2).unwrap();
    for i in 2..6 {
        let mut raw = empty.clone();
        raw.resize(save.read(Where::Party(i)).len(), 0);
        save.write(Where::Party(i), &raw).unwrap();
    }
    for b in 0..save.boxes {
        save.write(Where::Box(b, 0), &empty).unwrap();
    }
    save.finish().unwrap()
}

fn same(name: &str, a: &[Vec<u8>], b: &[Vec<u8>]) {
    assert_eq!(a.len(), b.len());
    for (i, (a, b)) in a.iter().zip(b).enumerate() {
        if a.len() != b.len() {
            panic!("{name} {i}: {} octets -> {}", a.len(), b.len());
        }
        for (at, (a, b)) in a.iter().zip(b).enumerate() {
            if a != b {
                println!("{name} {i} octet {at:#x}: {a:02x} -> {b:02x}");
            }
        }
    }
    assert!(a == b, "{name}");
}

fn main() {
    let args: Vec<String> = env::args().collect();
    let (rom, dir) = (Path::new(&args[1]), Path::new(&args[3]));
    fs::create_dir_all(dir).unwrap();
    let format = fs::read(Path::new(&args[2]).with_extension("format")).unwrap();
    let format: [u8; 16] = format.try_into().unwrap();
    let raw = fs::read(&args[2]).unwrap();
    let gen = if raw.len() == 0x65600 || raw.len() == 0x76000 {
        6
    } else {
        7
    };
    let save = prepared(&raw, gen);
    let before = stored(&save, gen);
    let mut core = start(rom, &dir.join("partie"), &save, format);
    let title = core.title_id();
    let key = Game::of_title(title).unwrap().key;
    capture(&mut core, dir, "01-terrain");
    let first = inventory(&mut core);
    assert_eq!(first.0.len(), 2);
    let mut stubborn = Stubborn(core);
    let refused = pc::open(&mut stubborn, title, |core, at, size| {
        core.0.is_mapped(at, size)
    });
    println!("{key}: ouverture empechee: {refused:?}");
    assert!(refused.is_err());
    core = stubborn.0;
    assert!(ready(&mut core) && inventory(&mut core) == first);

    open(&mut core);
    if gen == 6 {
        steps(&mut core, "A120 A120 A150 A60 A90 A90");
        capture(&mut core, dir, "02-depot");
        steps(&mut core, "A60 A60");
    } else {
        steps(&mut core, "R R R R R R A60 A60 L L L L L L A60");
        capture(&mut core, dir, "02-depot");
        steps(&mut core, "R R R R R R A60 A60");
    }
    capture(&mut core, dir, "03-dernier");
    leave(&mut core);
    let second = inventory(&mut core);
    assert_eq!(second.0.len(), 1);
    let moved: Vec<_> = (0..first.1.len())
        .filter(|i| first.1[*i] != second.1[*i])
        .collect();
    assert_eq!(moved.len(), 1, "{moved:?}");
    assert!(first.1[moved[0]].is_empty() && moved[0] % 30 == 0);
    println!("{key}: depot dans la case {}, dernier refuse", moved[0]);

    core.set_circle_pad(0, -32_000);
    wait(&mut core, 50);
    core.set_circle_pad(0, 0);
    wait(&mut core, 40);
    leave(&mut core);
    capture(&mut core, dir, "04-marche");

    open(&mut core);
    if gen == 6 {
        steps(&mut core, "A120 A120 D20 A150 A60 A90");
    } else {
        steps(&mut core, "A60 A60 R R R R R R R A60");
    }
    capture(&mut core, dir, "05-retrait");
    leave(&mut core);
    let third = inventory(&mut core);
    assert_eq!(third.0, first.0);
    same("boites", &first.1, &third.1);
    println!("{key}: retrait, equipe et boites identiques");

    wait(&mut core, 60);
    steps(&mut core, "X90");
    assert!(!ready(&mut core));
    let busy = pc::open(&mut core, title, Nintendo3Ds::is_mapped);
    assert_eq!(busy, Err(PC_BUSY));
    capture(&mut core, dir, "06-menu");
    match key {
        "POKEMON US" | "POKEMON UM" => steps(&mut core, "Y120"),
        "POKEMON S" | "POKEMON M" => touch(&mut core, 240, 115),
        _ => touch(&mut core, 80, 185),
    }
    capture(&mut core, dir, "07-sauver");
    steps(&mut core, "A300 A300");
    leave(&mut core);
    let saved = core.save_data().unwrap();
    assert!(saved != save, "pas de sauvegarde");
    drop(core);
    let after = stored(&saved, gen);
    same("boites sauvees", &before.1, &after.1);
    same("equipe sauvee", &before.0, &after.0);

    let mut core = start(rom, &dir.join("reprise"), &saved, format);
    let last = inventory(&mut core);
    assert_eq!(last.0, first.0);
    same("boites relues", &first.1, &last.1);
    open(&mut core);
    capture(&mut core, dir, "08-reprise");
    leave(&mut core);
    capture(&mut core, dir, "09-fin");
    println!("{key}: cycle complet, {} cases comparees", first.1.len());
}
