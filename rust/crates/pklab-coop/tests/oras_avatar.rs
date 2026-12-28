use pklab_coop::ctr::{mail, Walker};
use pklab_emu::ctr::{native, Nintendo3Ds, Options};
use pklab_emu::{key, Emulator};
use pklab_live::ctr::{Memory, Reader, Span, Spot};
use std::fs;
use std::path::{Path, PathBuf};
use tempfile::TempDir;

const ROOT: &str = r"C:\pkmn\_3dstest\exe2m\ctr23";
const SAVE: &str = "azahar/user/sdmc/Nintendo 3DS/00000000000000000000000000000000/00000000000000000000000000000000/title/00040000/0011c400/data/00000001/main";
const STATE: u32 = 0x006B_0000;

struct Port<'a>(&'a mut Nintendo3Ds);

impl Memory for Port<'_> {
    fn read(&mut self, spans: &[Span]) -> Vec<Option<Vec<u8>>> {
        spans
            .iter()
            .map(|&(at, n)| {
                if !self.0.is_mapped(at, n) {
                    return None;
                }
                let mut out = vec![0; n];
                self.0.read(at, &mut out);
                Some(out)
            })
            .collect()
    }

    fn write(&mut self, at: u32, bytes: &[u8]) -> bool {
        assert_eq!(at, 0x006A_F108);
        assert_eq!(bytes.len(), 68);
        assert!(self.0.is_mapped(at, bytes.len()));
        self.0.write(at, bytes);
        true
    }
}

struct Run {
    core: Nintendo3Ds,
    reader: Reader,
    post: mail::Postman,
    walker: Walker,
    shots: PathBuf,
    count: u32,
}

impl Run {
    fn boot(profile: &Path, shots: &Path, save: &[u8], format: [u8; 16]) -> Self {
        let rom = Path::new(ROOT).join("roms/RO.3ds");
        let options = Options {
            gpu: false,
            ..Options::new(profile)
        };
        let mut core = native::open_avatar(&rom, options).unwrap();
        core.set_save_format(format).unwrap();
        core.load_save_data(save).unwrap();
        let mut reader = Reader::default();
        reader.watch(Some(core.title_id()), 5.0).unwrap();
        let mut run = Self {
            core,
            reader,
            post: mail::Postman::default(),
            walker: Walker::default(),
            shots: shots.to_owned(),
            count: 0,
        };
        for i in 0..2401 {
            let keys = match i {
                600..608 => key::START,
                1200..1208 | 1800..1808 => key::A,
                _ => 0,
            };
            run.step(keys, None, i >= 2392);
            if i % 600 == 0 {
                run.report("boot");
            }
        }
        run
    }

    fn spot(&mut self) -> Option<Spot> {
        self.reader.spot(&mut Port(&mut self.core))
    }

    fn report(&mut self, label: &str) -> u32 {
        let mut raw = [0; 60];
        self.core.read(STATE, &mut raw);
        let words: Vec<_> = raw
            .as_chunks()
            .0
            .iter()
            .copied()
            .map(u32::from_le_bytes)
            .collect();
        let regs = self.core.registers();
        let pos = self.spot();
        println!(
            "{label} frame={} {pos:?} pc={:08X} lr={:08X} state={words:08X?} errors={:?}",
            self.count,
            regs[15],
            regs[14],
            self.core.take_errors()
        );
        words[9]
    }

    fn step(&mut self, keys: u32, friend: Option<Spot>, pictures: bool) {
        let mut far = Vec::new();
        if let Some(spot) = friend {
            if let Some(pose) = self.walker.pose(Some(spot)) {
                far.push(("test".to_owned(), pose));
            }
        }
        let rows = mail::friends(friend, &far);
        let at = mail::address("POKEMON OR").unwrap();
        assert!(self.post.deliver(&mut Port(&mut self.core), at, &rows));
        self.core.set_pictures(pictures);
        self.core.run_frame(keys);
        self.count += 1;
        if self.core.is_stopped() {
            self.report("STOP");
            panic!("regs={:08X?}", self.core.registers());
        }
    }

    fn shot(&mut self, name: &str) -> u32 {
        let frame = self.core.frame();
        let pixels: Vec<_> = frame
            .pixels
            .iter()
            .flat_map(|p| p.to_le_bytes()[..3].to_vec())
            .collect();
        let file = fs::File::create(self.shots.join(format!("{name}.png"))).unwrap();
        let mut encoder = png::Encoder::new(file, frame.width, frame.height);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        encoder
            .write_header()
            .unwrap()
            .write_image_data(&pixels)
            .unwrap();
        self.report(name)
    }

    fn hold(&mut self, keys: u32, n: u32, friend: Option<Spot>) {
        for i in 0..n {
            self.step(keys, friend, i + 8 >= n);
        }
    }
}

fn copied_save() -> (PathBuf, Vec<u8>, [u8; 16]) {
    let saved = Path::new(ROOT).join(SAVE);
    let bytes = fs::read(&saved).unwrap();
    let format = fs::read(saved.parent().unwrap().with_extension("metadata"));
    (saved, bytes, format.unwrap().try_into().unwrap())
}

#[test]
#[ignore = "copied Omega Ruby only, isolated profile"]
fn a_guest_neither_talks_nor_blocks_the_way() {
    let (_, bytes, format) = copied_save();
    let sandbox = TempDir::new_in(ROOT).unwrap();
    let mut run = Run::boot(sandbox.path(), sandbox.path(), &bytes, format);
    run.hold(key::DOWN, 40, None);
    run.hold(0, 40, None);
    let here = run.spot().unwrap();
    let mut guest = here;
    guest.point[0] += 20.0;
    run.walker.pose(Some(guest));
    guest.point[0] -= 2.0;
    run.hold(0, 90, Some(guest));
    run.hold(key::RIGHT, 4, Some(guest));
    run.hold(0, 20, Some(guest));
    run.hold(key::A, 6, Some(guest));
    run.hold(0, 60, Some(guest));
    assert_ne!(run.report("talk"), 0);
    assert_eq!(run.spot(), Some(here));
    run.hold(key::RIGHT, 50, Some(guest));
    let passed = run.spot().unwrap();
    assert!(passed.point[0] > guest.point[0] + 9.0, "{passed:?}");
}

#[test]
#[ignore = "copied Omega Ruby only, isolated profile"]
fn walking_guest() {
    let root = Path::new(ROOT);
    let (saved, bytes, format) = copied_save();
    let sandbox = TempDir::new_in(root).unwrap();
    let shots = tempfile::Builder::new()
        .prefix("avatar-")
        .tempdir_in(root)
        .unwrap()
        .keep();
    println!("shots={}", shots.display());
    let mut run = Run::boot(sandbox.path(), &shots, &bytes, format);
    run.shot("00-start");
    let local = run.spot().unwrap();
    assert_eq!(local.zone, 14);
    let peer = |x| Spot {
        zone: 14,
        point: [x, 20., 513.],
        is_girl: false,
    };
    run.walker.pose(Some(peer(602.)));
    run.hold(0, 100, Some(peer(603.)));
    let created = run.shot("01-arrived");
    for i in 1..=54 {
        run.step(0, Some(peer(603. + i as f32)), true);
        if matches!(i, 12 | 27 | 42 | 54) {
            run.shot(&format!("02-walk-{i}"));
        }
    }
    run.hold(0, 60, None);
    let removed = run.shot("03-gone");
    assert_ne!(created, 0);
    assert_eq!(removed, 0);
    let guest = Some(peer(621.));
    run.hold(0, 80, guest);
    run.shot("04-before-door");
    run.hold(key::UP, 60, guest);
    run.hold(0, 240, guest);
    assert_eq!(run.shot("05-zone266"), 0);
    assert_eq!(run.spot().unwrap().zone, 266);
    run.hold(key::DOWN, 60, guest);
    run.hold(0, 240, guest);
    assert_ne!(run.shot("06-back"), 0);
    let returned = run.spot().unwrap();
    assert_eq!(returned.zone, 14);
    run.hold(key::X, 6, guest);
    run.hold(0, 80, guest);
    run.shot("07-menu");
    run.core.set_touch(Some((75, 180)));
    run.hold(0, 8, guest);
    run.core.set_touch(None);
    run.hold(0, 290, guest);
    assert_eq!(run.shot("08-save"), 0);
    run.hold(key::A, 6, guest);
    run.hold(0, 900, guest);
    run.shot("09-saved");
    let new_save = run.core.save_data().unwrap();
    assert!(new_save != bytes, "no change to the disposable save");
    drop(run);
    let mut reload = Run::boot(&sandbox.path().join("reload"), &shots, &new_save, format);
    assert_eq!(reload.shot("10-reload"), 0);
    assert_eq!(reload.spot(), Some(returned));
    assert!(fs::read(saved).unwrap() == bytes);
}
