use pklab_live::console::Console;
use pklab_live::request::{PC_BUSY, PC_CHALLENGE, PC_MISSING, PC_NO_TEAM};
use pklab_live::{gen2, gen3};

struct Fake {
    lanes: Vec<(u32, Vec<u8>)>,
    rom: Vec<u8>,
}

impl Fake {
    fn new(size: usize, title_at: usize, title: &[u8]) -> Self {
        let lanes = [
            (0xC000, 0x2000),
            (0x0200_0000, 0x40000),
            (0x0300_0000, 0x8000),
        ];
        let mut fake = Self {
            lanes: lanes.map(|(at, size)| (at, vec![0; size])).to_vec(),
            rom: vec![0; size],
        };
        fake.burn(title_at, title);
        fake
    }

    fn cell(&mut self, address: u32) -> Option<&mut u8> {
        self.lanes.iter_mut().find_map(|(at, lane)| {
            let by = address.checked_sub(*at)?;
            lane.get_mut(by as usize)
        })
    }

    fn put(&mut self, at: u32, data: &[u8]) {
        for (at, byte) in (at..).zip(data) {
            *self.cell(at).unwrap() = *byte;
        }
    }

    fn put32(&mut self, at: u32, value: u32) {
        self.put(at, &value.to_le_bytes());
    }

    fn take(&mut self, at: u32, size: usize) -> Vec<u8> {
        let mut out = vec![0; size];
        self.read(at, &mut out);
        out
    }

    fn burn(&mut self, at: usize, data: &[u8]) {
        self.rom[at..at + data.len()].copy_from_slice(data);
    }

    fn burn32(&mut self, at: usize, value: u32) {
        self.burn(at, &value.to_le_bytes());
    }

    fn call(&mut self, at: usize, to: usize) {
        let far = (to as i32 - at as i32 - 4) >> 1;
        let high = 0xF000 | (far >> 11 & 0x7FF) as u16;
        let low = 0xF800 | (far & 0x7FF) as u16;
        self.burn(at, &high.to_le_bytes());
        self.burn(at + 2, &low.to_le_bytes());
    }
}

impl Console for Fake {
    fn frame_count(&self) -> u32 {
        0
    }

    fn read(&mut self, address: u32, out: &mut [u8]) {
        for (at, byte) in (address..).zip(out) {
            *byte = self.cell(at).map_or(0, |cell| *cell);
        }
    }

    fn write(&mut self, address: u32, data: &[u8]) {
        for (at, byte) in (address..).zip(data) {
            if let Some(cell) = self.cell(at) {
                *cell = *byte;
            }
        }
    }

    fn read_rom(&mut self, offset: usize, out: &mut [u8]) {
        for (at, byte) in (offset..).zip(out) {
            *byte = self.rom.get(at).copied().unwrap_or_default();
        }
    }

    fn write_rom(&mut self, _: usize, _: &[u8]) {
        panic!("the ROM must never change");
    }
}

struct Old {
    title: &'static [u8],
    party: u32,
    map_status: u32,
    battle: u32,
    link: u32,
    end: u8,
}

const CRYSTAL: Old = Old {
    title: b"PM_CRYSTAL",
    party: 0xDCD7,
    map_status: 0xD432,
    battle: 0xD22D,
    link: 0xC2DC,
    end: 0x91,
};
const GOLD: Old = Old {
    title: b"POKEMON_GLD",
    party: 0xDA22,
    map_status: 0xD159,
    battle: 0xD116,
    link: 0xD042,
    end: 0x90,
};
const SILVER: Old = Old {
    title: b"POKEMON_SLV",
    ..GOLD
};
const FLAGS: u32 = 0xD572;
const FEET: u32 = 0xD682;
const SCRIPT: usize = 0xBC1A9;
const QUEUED: [u8; 4] = [1, 0x2F, 0xA9, 0x41];

fn old_game(game: &Old) -> Fake {
    let mut fake = Fake::new(0x20_0000, 0x134, game.title);
    let status = game.map_status;
    let queue = status + 42;
    let word = |at: u32| (at as u16).to_le_bytes();
    let ([q, r], [b, _], [a, _]) = (word(queue), word(queue + 1), word(queue + 2));
    let ([m, n], [s, t], [u, v]) = (word(status), word(status + 6), word(status + 5));
    let ([l, k], [f, g]) = (word(game.link), word(FLAGS));
    let [w, x] = word(FEET);
    let codes: [(usize, &[u8]); 10] = [
        (
            0x3ECF,
            &[
                0xFA, w, x, 0xFE, 4, 0x28, 18, 0xFE, 8, 0x28, 14, 0xFA, f, g, 0xCB, 0x57, 0x20,
            ],
        ),
        (
            0x97C50,
            &[
                0x21, q, r, 0x7E, 0xA7, 0xC0, 0x36, 1, 0x23, 0x70, 0x23, 0x73, 0x23, 0x72, 0x37,
                0xC9,
            ],
        ),
        (
            0x97C31,
            &[
                0xFA, q, r, 0xA7, 0xC8, 0x21, a, r, 0x2A, 0x66, 0x6F, 0xFA, b, r, 0xCD, 0, 0x26,
                0x37,
            ],
        ),
        (
            0x966B0,
            &[
                0xAF, 0xEA, m, n, 0xFA, m, n, 0x21, 0xC3, 0x66, 0xEF, 0xFA, m, n, 0xFE, 3, 0x20,
            ],
        ),
        (
            0x9681F,
            &[
                0xAF, 0xFA, s, t, 0xA7, 0xC0, 0xCD, 1, 1, 0xCD, 1, 1, 0x38, 27, 0xCD, 1, 1, 0x38,
                22, 0xCD, 1, 1, 0x38,
            ],
        ),
        (0x96C56, &[0xF5, 0x3E, 1, 0xEA, u, v, 0xF1, 0xC9]),
        (
            0x9693A,
            &[
                0xFA, l, k, 0xA7, 0x20, 0x24, 0x21, f, g, 0xCB, 0x56, 0x28, 10, 0x3E, 4, 0x21, 1,
                1, 0xCF,
            ],
        ),
        (
            0x1559A,
            &[
                0xCD, 1, 1, 0xD8, 0xCD, 1, 1, 0x21, 1, 1, 0xCD, 1, 1, 0x21, 1, 1, 0xCD, 1, 1, 0x21,
                1, 1, 0xCD, 1, 1, 0xAF, 0xE0, 0xD4, 0xCD, 1, 1, 0xEA, 1, 1, 0xCD, 1, 1, 0x38,
            ],
        ),
        (
            0xC01B,
            &[
                0x21, 0x29, 0x40, 0x19, 0x19, 0x19, 0x46, 0x23, 0x2A, 0x66, 0x6F, 0x78, 0xCF,
            ],
        ),
        (0xC029 + 28 * 3, &[5, 0x9A, 0x55]),
    ];
    for (at, code) in codes {
        fake.burn(at, code);
    }
    fake.burn(SCRIPT, &[0x47, 0x0F, 28, 0, 0x49, game.end]);
    fake.put(game.party, &[1, 25, 0xFF]);
    let mut mon = [0; 48];
    (mon[0], mon[0x1F], mon[0x23], mon[0x25]) = (25, 5, 20, 20);
    fake.put(game.party + 8, &mon);
    fake.put(status, &[2]);
    fake
}

#[test]
fn the_old_games_queue_their_own_pc_script() {
    for game in [CRYSTAL, GOLD, SILVER] {
        let mut fake = old_game(&game);
        let mut reader = gen2::Reader::default();
        let field = reader.snapshot(&mut fake).0.unwrap();
        assert_eq!(field.pc, Some(true));
        let before = fake.lanes.clone();
        assert_eq!(reader.request(&mut fake, "pc"), Ok(String::new()));
        let queue = game.map_status + 42;
        assert_eq!(fake.take(queue, 4), QUEUED);
        fake.put(queue, &[0; 4]);
        assert_eq!(fake.lanes, before);
    }
}

#[test]
fn the_old_games_refuse_when_busy_and_write_nothing() {
    let status = CRYSTAL.map_status;
    for (at, value, why) in [
        (CRYSTAL.battle, 1, PC_BUSY),
        (CRYSTAL.link, 1, PC_BUSY),
        (status, 1, PC_BUSY),
        (status + 1, 1, PC_BUSY),
        (status + 5, 1, PC_BUSY),
        (status + 6, 0xFF, PC_BUSY),
        (status + 42, 1, PC_BUSY),
        (FLAGS, 4, PC_CHALLENGE),
        (FEET, 1, PC_BUSY),
        (FEET, 2, PC_BUSY),
        (FEET, 4, PC_BUSY),
        (FEET, 8, PC_BUSY),
        (CRYSTAL.party, 0, PC_NO_TEAM),
    ] {
        let mut fake = old_game(&CRYSTAL);
        fake.put(at, &[value]);
        let before = fake.lanes.clone();
        let mut reader = gen2::Reader::default();
        let answer = reader.request(&mut fake, "pc");
        assert_eq!(answer, Err(why.into()), "{at:x}");
        assert_eq!(fake.lanes, before, "{at:x}");
        let shown = reader.snapshot(&mut fake).0.unwrap().pc;
        assert_eq!(shown, Some(at == status + 1), "{at:x}");
    }
}

#[test]
fn a_queued_pc_never_opens_late_in_the_old_games() {
    let queue = CRYSTAL.map_status + 42;
    for (at, value, frames) in [
        (CRYSTAL.battle, 1, 1),
        (CRYSTAL.map_status, 1, 1),
        (0xDFFF, 0, 40),
    ] {
        let mut fake = old_game(&CRYSTAL);
        let mut reader = gen2::Reader::default();
        reader.request(&mut fake, "pc").unwrap();
        fake.put(at, &[value]);
        for _ in 0..frames {
            reader.frame(&mut fake, 0.0);
        }
        assert_eq!(fake.take(queue, 1), [0], "{at:x}");
    }
    let mut fake = old_game(&CRYSTAL);
    let mut reader = gen2::Reader::default();
    reader.request(&mut fake, "pc").unwrap();
    fake.put(queue, &[1, 4, 5, 6]);
    for _ in 0..40 {
        reader.frame(&mut fake, 0.0);
    }
    assert_eq!(fake.take(queue, 4), [1, 4, 5, 6]);
}

#[test]
fn an_unknown_or_doubtful_old_rom_has_no_pc() {
    for (at, code) in [
        (0x97C50, &[0; 1][..]),
        (0x3ECF, &[0]),
        (0x3EDB, &[0x73]),
        (0x97C32, &[0x10]),
        (0x1559A, &[0]),
        (SCRIPT, &[0]),
        (SCRIPT + 0x40, &[0x47, 0x0F, 28, 0, 0x49, 0x91]),
        (0xC029 + 40 * 3, &[5, 0x9A, 0x55]),
    ] {
        let mut fake = old_game(&CRYSTAL);
        fake.burn(at, code);
        let before = fake.lanes.clone();
        let mut reader = gen2::Reader::default();
        assert_eq!(reader.snapshot(&mut fake).0.unwrap().pc, None, "{at:x}");
        let answer = reader.request(&mut fake, "pc");
        assert_eq!(answer, Err(PC_MISSING.into()), "{at:x}");
        assert_eq!(fake.lanes, before, "{at:x}");
    }
}

struct New {
    title: &'static [u8],
    party: u32,
    count: u32,
    kanto: bool,
}

const EMERALD: New = New {
    title: b"BPEF",
    party: 0x0202_44EC,
    count: 0x0202_44E9,
    kanto: false,
};
const FIRE_RED: New = New {
    title: b"BPRF",
    party: 0x0202_4284,
    count: 0x0202_4029,
    kanto: true,
};
const LEAF_GREEN: New = New {
    title: b"BPGF",
    ..FIRE_RED
};
const RUBY: New = New {
    title: b"AXVF",
    party: 0x0300_4370,
    count: 0x0300_4360,
    kanto: false,
};
const SAPPHIRE: New = New {
    title: b"AXPF",
    ..RUBY
};
const MAIN: u32 = 0x0300_1000;
const LOCK: u32 = 0x0300_0F2C;
const STATUS: u32 = 0x0300_0E38;
const CONTEXT: u32 = 0x0300_0E40;
const SECOND: u32 = 0x0202_0000;
const PALETTE: u32 = 0x0202_E000;
const STORY: u32 = 0x0203_ADFA;
const AVATAR: u32 = 0x0203_7590;
const FEET_CODE: usize = 0x8_BCD0;
const FIRST: u32 = 0x0201_0000;
const KANTO_FIRST: u32 = 0x0202_6000;
const RUBY_FIRST: u32 = 0x0202_5734;
const SETUP: usize = 0x304;
const SHOW: usize = 0x400;
const COMMANDS: u32 = 0x081D_B39C;

fn new_mon() -> Vec<u8> {
    let (pid, trainer) = (24_u32, 0x1234_5678_u32);
    let mut raw = vec![0; 100];
    raw[..4].copy_from_slice(&pid.to_le_bytes());
    raw[4..8].copy_from_slice(&trainer.to_le_bytes());
    raw[0x1C..0x1E].copy_from_slice(&25_u16.to_le_bytes());
    for (i, word) in raw[0x20..0x50].chunks_mut(4).enumerate() {
        let plain = if i == 0 { 25 } else { 0 };
        word.copy_from_slice(&(plain ^ trainer ^ pid).to_le_bytes());
    }
    (raw[0x54], raw[0x56], raw[0x58]) = (12, 30, 40);
    raw
}

fn new_rom(game: &New) -> Fake {
    let mut fake = Fake::new(0x20_0000, 0xAC, game.title);
    fake.burn(0x200, &[1, 0x49, 1, 0x20, 8, 0x70, 0x70, 0x47]);
    fake.burn32(0x208, LOCK);
    fake.burn(
        SETUP,
        &[
            8, 0x4C, 9, 0x49, 9, 0x4A, 0x20, 0x1C, 0, 0, 0, 0, 0x20, 0x1C, 0x29, 0x1C, 0, 0, 0, 0,
            0, 0, 0, 0, 5, 0x49, 0, 0x20, 8, 0x70, 0x30, 0xBC, 1, 0xBC, 0, 0x47,
        ],
    );
    fake.call(SETUP + 8, 0x280);
    fake.call(SETUP + 0x10, 0x290);
    fake.call(SETUP + 0x14, 0x200);
    for (i, value) in (0..).zip([CONTEXT, COMMANDS, COMMANDS + 0x38C, STATUS]) {
        fake.burn32(SETUP + 0x24 + i * 4, value);
    }
    fake.burn(
        SHOW,
        &[
            0, 0xB5, 9, 0x48, 0x50, 0x21, 0, 0, 0, 0, 0, 6, 0, 0x0E, 7, 0x4A, 0x81, 0, 9, 0x18,
            0xC9, 0, 0x89, 0x18, 0, 0x20, 8, 0x81, 0x48, 0x81, 0, 0, 0, 0, 1, 0xBC, 0, 0x47,
        ],
    );
    fake.burn(
        FEET_CODE,
        &[2, 0x49, 9, 0x78, 1, 0x40, 8, 0x1C, 0x70, 0x47, 0, 0],
    );
    for (at, load) in [(12, 0), (24, 0x78), (36, 0x79)] {
        fake.burn32(FEET_CODE + at, AVATAR);
        if load != 0 {
            fake.burn(FEET_CODE + at - 8, &[1, 0x48, 0, load, 0x70, 0x47, 0, 0]);
        }
    }
    fake.call(SHOW + 6, 0x2A0);
    fake.call(SHOW + 0x1E, 0x200);
    if game.kanto {
        fake.burn(
            0x1234,
            &[
                0x10, 0xB5, 9, 0x4C, 0x61, 0x68, 9, 0x48, 0x81, 0x42, 0x17, 0xD1, 0xBC, 0xF0, 6,
                0xFC, 0, 6, 0, 0x0E, 1, 0x28, 3, 0xD0, 5, 0x48, 0, 0x78, 2, 0x28,
            ],
        );
        fake.burn32(0x125C, MAIN);
        fake.burn32(0x1260, 0x0800_2345);
        fake.burn32(0x1264, STORY);
    } else {
        fake.burn(0x1234, &[0, 0xB5, 5, 0x4A, 0x51, 0x68, 5, 0x48, 0x81, 0x42]);
        fake.burn32(0x124C, MAIN);
        fake.burn32(0x1250, 0x0800_2345);
    }
    fake.burn(
        0x2344,
        &[
            0x10, 0xB5, 9, 0x48, 0xC0, 0x79, 0xC0, 9, 4, 0x1C, 0, 0x2C, 2, 0xD0, 0, 0x20,
        ],
    );
    fake.burn32(0x236C, PALETTE);
    fake
}

fn new_game(game: &New, mut fake: Fake) -> (Fake, gen3::Reader) {
    fake.put32(0x0300_5D8C, FIRST);
    if game.kanto {
        fake.put32(0x0300_5308, KANTO_FIRST);
        fake.put(KANTO_FIRST, &[13, 0, 32, 0, 3, 19]);
    }
    fake.put32(0x0300_5D90, SECOND);
    fake.put32(MAIN, 0x0800_1235);
    fake.put32(MAIN + 4, 0x0800_2345);
    fake.put(STATUS, &[2]);
    fake.put(AVATAR, &[0x21]);
    fake.put(game.count, &[1]);
    fake.put(game.party, &new_mon());
    let mut reader = gen3::Reader::default();
    for frame in 1..=200 {
        fake.put32(MAIN + 0x24, frame);
        reader.frame(&mut fake, f64::from(frame) / 60.0);
    }
    (fake, reader)
}

#[test]
fn gen3_runs_the_storage_of_the_game_from_its_script_context() {
    for game in [EMERALD, FIRE_RED, LEAF_GREEN, RUBY, SAPPHIRE] {
        let (mut fake, mut reader) = new_game(&game, new_rom(&game));
        assert_eq!(reader.snapshot(&mut fake, 20.0).pc, Some(true));
        fake.put(CONTEXT, &[0xEE; 0x74]);
        let before = fake.lanes.clone();
        assert_eq!(reader.request(&mut fake, "pc", 20.0), Ok(String::new()));
        let context = fake.take(CONTEXT, 0x74);
        let word = |at: usize| u32::from_le_bytes(context[at..at + 4].try_into().unwrap());
        assert_eq!(context[..4], [0, 1, 0, 0]);
        assert_eq!([word(4), word(8)], [0, CONTEXT + 0x4C]);
        assert!(context[0xC..0x4C].iter().all(|byte| *byte == 0));
        let show = (0x0800_0001 + SHOW as u32).to_le_bytes();
        assert_eq!(context[0x4C..0x4E], [0x69, 0x23]);
        assert_eq!(context[0x4E..0x52], show);
        assert_eq!(context[0x52..0x55], [0x27, 0x6B, 2]);
        assert_eq!([word(0x5C), word(0x60)], [COMMANDS, COMMANDS + 0x38C]);
        assert!(context[0x64..].iter().all(|byte| *byte == 0));
        assert_eq!([fake.take(LOCK, 1), fake.take(STATUS, 1)], [[1], [0]]);
        fake.put(CONTEXT, &[0xEE; 0x74]);
        fake.put(LOCK, &[0]);
        fake.put(STATUS, &[2]);
        assert_eq!(fake.lanes, before);
    }
}

#[test]
fn gen3_refuses_when_busy_and_writes_nothing() {
    for (game, at, value, why) in [
        (&EMERALD, LOCK, 1, PC_BUSY),
        (&EMERALD, STATUS, 0, PC_BUSY),
        (&EMERALD, STATUS, 1, PC_BUSY),
        (&EMERALD, MAIN + 0x1C, 1, PC_BUSY),
        (&EMERALD, MAIN + 4, 0x55, PC_BUSY),
        (&EMERALD, MAIN, 0x55, PC_BUSY),
        (&EMERALD, MAIN + 0x439, 2, PC_BUSY),
        (&EMERALD, PALETTE + 7, 0x80, PC_BUSY),
        (&EMERALD, SECOND + 0xCA8, 1, PC_CHALLENGE),
        (&EMERALD, EMERALD.count, 0, PC_NO_TEAM),
        (&FIRE_RED, STORY, 2, PC_BUSY),
        (&FIRE_RED, STORY, 3, PC_BUSY),
        (&RUBY, LOCK, 1, PC_BUSY),
        (&EMERALD, AVATAR, 0x22, PC_BUSY),
        (&EMERALD, AVATAR, 0x24, PC_BUSY),
        (&RUBY, AVATAR, 0x28, PC_BUSY),
        (&RUBY, AVATAR, 0x30, PC_BUSY),
        (&EMERALD, AVATAR, 0x61, PC_BUSY),
        (&EMERALD, AVATAR, 0, PC_BUSY),
        (&EMERALD, FIRST + 0x1381, 0x10, PC_CHALLENGE),
        (&RUBY, RUBY_FIRST + 0x1325, 0x10, PC_CHALLENGE),
        (&EMERALD, FIRST + 4, 25, PC_CHALLENGE),
        (&EMERALD, FIRST + 4, 26, PC_CHALLENGE),
        (&RUBY, RUBY_FIRST + 4, 26, PC_CHALLENGE),
        (&FIRE_RED, KANTO_FIRST + 4, 0, PC_CHALLENGE),
        (&FIRE_RED, KANTO_FIRST + 0xFE0, 1, PC_CHALLENGE),
        (&LEAF_GREEN, KANTO_FIRST + 0xFE0, 1, PC_CHALLENGE),
        (&EMERALD, 0x0300_5D8F, 0, PC_BUSY),
        (&EMERALD, FIRST + 4, 34, PC_MISSING),
        (&EMERALD, FIRST + 5, 200, PC_MISSING),
        (&RUBY, RUBY_FIRST + 5, 200, PC_MISSING),
        (&FIRE_RED, KANTO_FIRST + 5, 66, PC_MISSING),
        (&LEAF_GREEN, KANTO_FIRST + 4, 43, PC_MISSING),
    ] {
        let (mut fake, mut reader) = new_game(game, new_rom(game));
        fake.put(at, &[value]);
        let before = fake.lanes.clone();
        let answer = reader.request(&mut fake, "pc", 20.0);
        assert_eq!(answer, Err(why.into()), "{at:x}");
        assert_eq!(fake.lanes, before, "{at:x}");
        let shown = reader.snapshot(&mut fake, 20.0).pc;
        assert_eq!(shown, Some(at == MAIN + 0x1C), "{at:x}");
    }
}

#[test]
fn an_unknown_or_doubtful_gen3_rom_has_no_pc() {
    let copies = |from: usize, size: usize| {
        let fake = new_rom(&EMERALD);
        fake.rom[from..from + size].to_vec()
    };
    for (at, code) in [
        (SETUP, vec![0; 4]),
        (FEET_CODE, vec![0; 4]),
        (FEET_CODE + 24, vec![0; 4]),
        (SHOW, vec![0; 4]),
        (SHOW + 0x1E, vec![0; 4]),
        (SETUP + 0x24, vec![0; 4]),
        (0x8000, copies(SHOW, 0x26)),
        (0x9000, copies(SETUP, 0x24)),
    ] {
        let mut fake = new_rom(&EMERALD);
        fake.burn(at, &code);
        let (mut fake, mut reader) = new_game(&EMERALD, fake);
        let before = fake.lanes.clone();
        assert_eq!(reader.snapshot(&mut fake, 20.0).pc, None, "{at:x}");
        let answer = reader.request(&mut fake, "pc", 20.0);
        assert_eq!(answer, Err(PC_MISSING.into()), "{at:x}");
        assert_eq!(fake.lanes, before, "{at:x}");
    }
}
