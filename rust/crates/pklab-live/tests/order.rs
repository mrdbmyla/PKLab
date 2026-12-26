use pklab_live::console::Console;
use pklab_live::mon::{soul_identity, Mon};
use pklab_live::order::{keys, Wish};
use pklab_live::{gen2, gen3};
use std::collections::BTreeSet;

const MAIL: usize = 0x2F;
const MAIL_AT: usize = 0x600;

struct Fake {
    lanes: Vec<(u32, Vec<u8>)>,
    rom: Vec<u8>,
    save: Vec<u8>,
    stuck: Option<u32>,
    frames: u32,
}

impl Fake {
    fn new(title_at: usize, title: &[u8]) -> Self {
        let mut rom = vec![0; 0x400];
        rom[title_at..title_at + title.len()].copy_from_slice(title);
        let lanes = [
            (0xC000, 0x2000),
            (0x0200_0000, 0x40000),
            (0x0300_0000, 0x8000),
        ];
        Self {
            lanes: lanes.map(|(at, size)| (at, vec![0; size])).to_vec(),
            rom,
            save: vec![0; 0x2000],
            stuck: None,
            frames: 0,
        }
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

    fn all(&self) -> (Vec<(u32, Vec<u8>)>, Vec<u8>) {
        (self.lanes.clone(), self.save.clone())
    }
}

impl Console for Fake {
    fn frame_count(&self) -> u32 {
        self.frames
    }

    fn read(&mut self, address: u32, out: &mut [u8]) {
        for (at, byte) in (address..).zip(out) {
            *byte = self.cell(at).map_or(0, |cell| *cell);
        }
    }

    fn write(&mut self, address: u32, data: &[u8]) {
        for (at, byte) in (address..).zip(data) {
            if self.stuck != Some(at) {
                if let Some(cell) = self.cell(at) {
                    *cell = *byte;
                }
            }
        }
    }

    fn read_rom(&mut self, offset: usize, out: &mut [u8]) {
        for (at, byte) in (offset..).zip(out) {
            *byte = self.rom.get(at).copied().unwrap_or_default();
        }
    }

    fn write_rom(&mut self, _: usize, _: &[u8]) {}

    fn read_save(&mut self, offset: usize, out: &mut [u8]) -> bool {
        let found = self.save.get(offset..offset + out.len());
        found.is_some_and(|found| {
            out.copy_from_slice(found);
            true
        })
    }

    fn write_save(&mut self, offset: usize, data: &[u8]) -> bool {
        let cells = self.save.get_mut(offset..offset + data.len());
        cells.is_some_and(|cells| {
            cells.copy_from_slice(data);
            true
        })
    }
}

fn wish(party: &[Mon], places: &[usize]) -> Wish {
    let seen = keys(party);
    let wanted = places.iter().map(|i| seen[*i].clone()).collect();
    Wish::new(seen, wanted).unwrap()
}

struct Old {
    title: &'static [u8],
    party: u32,
    field: u32,
    battle: u32,
    link: u32,
}

const CRYSTAL: Old = Old {
    title: b"PM_CRYSTAL",
    party: 0xDCD7,
    field: 0xD432,
    battle: 0xD22D,
    link: 0xC2DC,
};
const GOLD: Old = Old {
    title: b"POKEMON_GLD",
    party: 0xDA22,
    field: 0xD159,
    battle: 0xD116,
    link: 0xD042,
};
const SPECIES: [u8; 4] = [25, 155, 0xFD, 81];

fn old_game(game: &Old) -> Fake {
    let mut fake = Fake::new(0x134, game.title);
    fake.put(game.party, &[4]);
    fake.put(game.party + 1, &SPECIES);
    fake.put(game.party + 5, &[0xFF]);
    for (slot, species) in (0..).zip(SPECIES) {
        let species = if species == 0xFD { 175 } else { species };
        let mut mon: Vec<u8> = (0..48).map(|by| by ^ (slot as u8 * 16)).collect();
        mon[0] = species;
        mon[0x1F] = 10 + slot as u8;
        let hp = if species == 175 { 0 } else { 20 };
        mon[0x22..0x26].copy_from_slice(&[0, hp, 0, 30]);
        fake.put(game.party + 8 + slot * 48, &mon);
        let mut trainer = [0x50; 11];
        trainer[0] = 0x80 + slot as u8;
        fake.put(game.party + 8 + 288 + slot * 11, &trainer);
        fake.put(game.party + 8 + 354 + slot * 11, &[0x90 + slot as u8; 11]);
    }
    for (slot, mail) in fake.save[MAIL_AT..].chunks_mut(MAIL).take(6).enumerate() {
        mail.fill(slot as u8 + 1);
    }
    fake.put(game.field, &[2]);
    fake
}

fn old_party(fake: &mut Fake) -> Vec<Mon> {
    let field = gen2::Reader::default().snapshot(fake).0.unwrap();
    field.player.iter().map(gen2::finalize).collect()
}

#[test]
fn gen2_reads_the_live_box_and_ignores_its_numbered_mirror() {
    let mut fake = old_game(&CRYSTAL);
    fake.save.resize(0x8000, 0);
    let base = CRYSTAL.party;
    for (slot, species) in [(4, 16), (5, 19)] {
        let mut raw = [0; 48];
        raw[0] = species;
        raw[31] = 5;
        raw[35] = 20;
        raw[37] = 20;
        fake.put(base + 8 + slot * 48, &raw);
        fake.put(base + 1 + slot, &[species]);
    }
    fake.put(base, &[6]);
    fake.put(base + 7, &[0xFF]);
    let mut wild = [0; 20];
    wild[0] = 13;
    wild[13] = 5;
    wild[17] = 20;
    wild[19] = 20;
    fake.put(0xD206, &wild);
    fake.put(CRYSTAL.battle, &[1]);
    for bank in [0x4000, 0x6000] {
        for i in 0..7 {
            fake.save[bank + i * 0x450 + 1] = 0xFF;
        }
    }
    fake.save[0x4000] = 0xFF;
    const ACTIVE: usize = 0x2D10;
    fake.save[ACTIVE..ACTIVE + 3].copy_from_slice(&[1, 13, 0xFF]);
    fake.save[ACTIVE + 22] = 13;
    fake.save[ACTIVE + 22 + 31] = 5;
    fake.save[ACTIVE + 22 + 20 * 32..ACTIVE + 24 + 20 * 32].copy_from_slice(&[0x80, 0x50]);
    let field = gen2::Reader::default().snapshot(&mut fake).0.unwrap();
    assert_eq!(field.capture_boxes.unwrap()[0].species, 13);
}

fn ask_old(fake: &mut Fake, wish: &Wish) -> Result<String, String> {
    gen2::Reader::default().request(fake, &format!("order:{wish}"))
}

#[test]
fn an_egg_does_not_hide_the_old_team() {
    for game in [CRYSTAL, GOLD] {
        let party = old_party(&mut old_game(&game));
        let shown: Vec<_> = party.iter().map(|mon| (mon.species, mon.hp)).collect();
        assert_eq!(shown, [(25, 20), (155, 20), (175, 30), (81, 20)]);
    }
}

#[test]
fn soul_link_uses_original_trainer_and_dvs_across_evolution() {
    use pklab_live::tracker::{Seen, SoulAsk, Tracker};

    let folder = tempfile::tempdir().unwrap();
    let mut tracker = Tracker::new(folder.path());
    let mut fake = old_game(&CRYSTAL);
    let party_at = CRYSTAL.party;
    let rom = "crystal.gbc";
    let tick = |tracker: &mut Tracker, fake: &mut Fake, now| {
        let party = old_party(fake);
        tracker
            .update(
                Some(rom),
                &Seen {
                    party: party.iter().collect(),
                    ..Seen::default()
                },
                now,
            )
            .unwrap();
    };
    let ask = |starter| SoulAsk {
        active: true,
        starter,
        ..SoulAsk::default()
    };
    fake.put(party_at + 8 + 6, &[0x12, 0x34]);
    fake.put(party_at + 8 + 48 + 6, &[0x12, 0x34]);
    fake.put(party_at + 8 + 21, &[0xab, 0xcd]);
    fake.put(party_at + 8 + 48 + 21, &[0xab, 0xcd]);
    tick(&mut tracker, &mut fake, 1.0);
    let before = tracker.soul_status(rom, "run", ask(None), 1.0).unwrap();
    let candidates = before["starters"].as_array().unwrap();
    assert_eq!(candidates.len(), 3);
    let starter = candidates[0]["id"].as_str().unwrap();
    assert_ne!(starter, candidates[1]["id"]);
    tracker
        .soul_status(rom, "run", ask(Some(starter)), 1.0)
        .unwrap();
    fake.put(party_at + 1, &[26]);
    fake.put(party_at + 8, &[26]);
    tick(&mut tracker, &mut fake, 2.0);
    let evolved = tracker.soul_status(rom, "run", ask(None), 2.0).unwrap();
    assert_eq!(evolved["starter"], 26);
    fake.put(party_at + 296 + 11, &[0x80]);
    tick(&mut tracker, &mut fake, 3.0);
    let ambiguous = tracker.soul_status(rom, "run", ask(None), 3.0).unwrap();
    assert_eq!(ambiguous["party"].as_array().unwrap().len(), 1);
}

#[test]
fn the_old_games_move_everything_together() {
    for game in [CRYSTAL, GOLD] {
        let mut fake = old_game(&game);
        let (before, after) = (old_party(&mut fake), [2, 0, 3, 1]);
        let read = |fake: &mut Fake, at: u32, size: usize| {
            let mut out = vec![0; size];
            fake.read(at, &mut out);
            out
        };
        let rows = [(1, 1), (8, 48), (296, 11), (362, 11)];
        let old = rows.map(|(by, size)| read(&mut fake, game.party + by, size * 6));
        let rest = fake.lanes[0].1.clone();
        let mail = fake.save.clone();
        assert_eq!(
            ask_old(&mut fake, &wish(&before, &after)),
            Ok(String::new())
        );
        for ((by, size), old) in rows.into_iter().zip(old) {
            let new = read(&mut fake, game.party + by, size * 6);
            for (to, from) in after.into_iter().enumerate() {
                let wanted = &old[from * size..(from + 1) * size];
                assert_eq!(&new[to * size..(to + 1) * size], wanted);
            }
            assert_eq!(new[4 * size..], old[4 * size..]);
        }
        let outside = (game.party - 0xC000) as usize;
        assert_eq!(fake.lanes[0].1[..=outside], rest[..=outside]);
        assert_eq!(fake.lanes[0].1[outside + 428..], rest[outside + 428..]);
        for (to, from) in [2, 0, 3, 1, 4, 5].into_iter().enumerate() {
            let at = |place: usize| MAIL_AT + place * MAIL;
            assert_eq!(fake.save[at(to)..at(to + 1)], mail[at(from)..at(from + 1)]);
        }
        let shown: Vec<u16> = old_party(&mut fake).iter().map(|mon| mon.species).collect();
        assert_eq!(shown, [175, 25, 81, 155]);
    }
}

#[test]
fn the_old_games_refuse_when_busy_and_write_nothing() {
    for game in [CRYSTAL, GOLD] {
        for (at, value, reason) in [
            (game.battle, 1, "combat"),
            (game.battle, 2, "combat"),
            (game.battle, 7, "occupé"),
            (game.field, 1, "occupé"),
            (game.field + 6, 0xFF, "occupé"),
            (game.link, 1, "occupé"),
            (game.party, 0, "non localisée"),
        ] {
            let mut fake = old_game(&game);
            let wish = wish(&old_party(&mut fake), &[1, 0, 2, 3]);
            fake.put(at, &[value]);
            let before = fake.all();
            let error = ask_old(&mut fake, &wish).unwrap_err();
            assert!(error.contains(reason), "{at:x} {error}");
            assert_eq!(fake.all(), before);
        }
        let mut fake = old_game(&game);
        let wish = wish(&old_party(&mut fake), &[1, 0, 2, 3]);
        fake.put(game.party + 8 + 48 + 21, &[0x77]);
        let before = fake.all();
        let error = ask_old(&mut fake, &wish).unwrap_err();
        assert!(error.contains("vient de changer"), "{error}");
        assert_eq!(fake.all(), before);
    }
}

#[test]
fn a_failed_write_restores_the_old_team() {
    for by in [2, 8 + 48, 296, 362 + 12] {
        let mut fake = old_game(&CRYSTAL);
        let wish = wish(&old_party(&mut fake), &[1, 0, 2, 3]);
        let before = fake.all();
        fake.stuck = Some(CRYSTAL.party + by);
        let error = ask_old(&mut fake, &wish).unwrap_err();
        assert!(error.contains("impossible"), "{error}");
        assert_eq!(fake.all(), before);
    }
    let mut fake = old_game(&CRYSTAL);
    let wish = wish(&old_party(&mut fake), &[1, 0, 2, 3]);
    fake.save.truncate(0x100);
    let before = fake.all();
    assert!(ask_old(&mut fake, &wish).is_err());
    assert_eq!(fake.all(), before);
}

#[test]
fn gen2_faints_and_reapplies_after_heal_without_fainting_the_last_one() {
    for game in [CRYSTAL, GOLD] {
        let mut fake = old_game(&game);
        let at = game.party + 8;
        let party = old_party(&mut fake);
        let all: BTreeSet<_> = party.iter().filter_map(soul_identity).collect();
        let id = soul_identity(&party[0]).unwrap();
        let only = BTreeSet::from([id]);
        let mut reader = gen2::Reader::default();
        let before = fake.all();
        assert!(reader.faint_party(&mut fake, &all).unwrap().is_empty());
        assert_eq!(fake.all(), before);
        fake.put(game.field + 5, &[1]);
        assert!(reader.faint_party(&mut fake, &only).is_err());
        fake.put(game.field + 5, &[0]);
        assert_eq!(reader.faint_party(&mut fake, &only).unwrap(), only);
        let fainted = old_party(&mut fake);
        assert_eq!((fainted[0].hp, fainted[0].status), (0, 0));
        assert_eq!(fainted[1..], party[1..]);
        reader.request(&mut fake, "heal:").unwrap();
        assert!(old_party(&mut fake)[0].hp > 0);
        assert_eq!(reader.faint_party(&mut fake, &only).unwrap(), only);
        assert_eq!(old_party(&mut fake)[0].hp, 0);
        reader.request(&mut fake, "heal:").unwrap();
        let two = BTreeSet::from([
            soul_identity(&party[0]).unwrap(),
            soul_identity(&party[1]).unwrap(),
        ]);
        let before = fake.all();
        fake.stuck = Some(at + 48 + 0x23);
        assert!(reader.faint_party(&mut fake, &two).is_err());
        assert_eq!(fake.all(), before);
    }
}

const MAIN: u32 = 0x0300_1000;
const LOCK: u32 = 0x0300_0F2C;
const SECOND: u32 = 0x0202_0000;

struct New {
    title: &'static [u8],
    party: u32,
    count: u32,
}

const EMERALD: New = New {
    title: b"BPEF",
    party: 0x0202_44EC,
    count: 0x0202_44E9,
};
const FIRE_RED: New = New {
    title: b"BPRF",
    party: 0x0202_4284,
    count: 0x0202_4029,
};
const RUBY_FR: New = New {
    title: b"AXVF",
    party: 0x0300_4370,
    count: 0x0300_4360,
};
const RUBY: New = New {
    title: b"AXVE",
    party: 0x0300_4360,
    count: 0x0300_4350,
};

fn new_mon(pid: u32) -> Vec<u8> {
    let trainer = 0x1234_5678_u32;
    let mut raw = vec![0; 100];
    raw[..4].copy_from_slice(&pid.to_le_bytes());
    raw[4..8].copy_from_slice(&trainer.to_le_bytes());
    raw[0x1C..0x1E].copy_from_slice(&25_u16.to_le_bytes());
    for (i, word) in raw[0x20..0x50].chunks_mut(4).enumerate() {
        let plain = if i == 0 { 25 } else { 0 };
        word.copy_from_slice(&(plain ^ trainer ^ pid).to_le_bytes());
    }
    raw[0x54] = 12;
    raw[0x56] = 30;
    raw[0x58] = 40;
    raw
}

fn new_game(game: &New) -> (Fake, gen3::Reader) {
    let mut fake = Fake::new(0xAC, game.title);
    let codes: [&[u8]; 3] = [
        &[1, 0x49, 1, 0x20, 8, 0x70, 0x70, 0x47],
        &[1, 0x49, 0, 0x20, 8, 0x70, 0x70, 0x47],
        &[1, 0x48, 0, 0x78, 0x70, 0x47, 0, 0],
    ];
    for (at, code) in (0x200..).step_by(12).zip(codes) {
        fake.rom[at..at + 8].copy_from_slice(code);
        fake.rom[at + 8..at + 12].copy_from_slice(&LOCK.to_le_bytes());
    }
    fake.put32(0x0300_5D8C, 0x0201_0000);
    fake.put32(0x0300_5D90, SECOND);
    fake.put32(MAIN, 0x0800_1235);
    fake.put32(MAIN + 4, 0x0800_2345);
    fake.put(game.count, &[3]);
    for (at, pid) in (game.party..).step_by(100).zip([24, 48, 72]) {
        fake.put(at, &new_mon(pid));
    }
    let mut reader = gen3::Reader::default();
    for frame in 1..=200 {
        fake.put32(MAIN + 0x24, frame);
        reader.frame(&mut fake, f64::from(frame) / 60.0);
    }
    (fake, reader)
}

fn new_party(fake: &mut Fake, reader: &mut gen3::Reader) -> Vec<Mon> {
    let shown = reader.snapshot(fake, 20.0).player;
    shown.iter().map(|mon| gen3::finalize(mon, 8)).collect()
}

#[test]
fn gen3_checks_the_relocated_pc_and_rejects_bad_pk3_data() {
    let (mut fake, mut reader) = new_game(&EMERALD);
    for (i, pid) in [96, 120, 144].into_iter().enumerate() {
        fake.put(EMERALD.party + 300 + 100 * i as u32, &new_mon(pid));
    }
    fake.put(EMERALD.count, &[6]);
    fake.put(MAIN + 0x439, &[2]);
    fake.put32(0x0202_2FEC, 4);
    fake.put(0x0202_4744, &new_mon(168));
    let pc = 0x0201_3E08;
    fake.put32(0x0300_5D94, pc);
    fake.put(pc + 0x8344, &[0xFF; 14 * 9]);
    fake.put(pc + 4, &new_mon(168)[..80]);
    let snapshot = reader.snapshot(&mut fake, 20.0);
    assert_eq!(snapshot.capture_boxes.unwrap()[0].pid, Some(168));
    fake.put(pc + 4 + 0x1C, &[0xFF]);
    assert!(reader.snapshot(&mut fake, 20.0).capture_boxes.is_none());
    fake.put32(0x0300_5D94, 0x0204_0000);
    assert!(reader.snapshot(&mut fake, 20.0).capture_boxes.is_none());
}

#[test]
fn gen3_keeps_a_capture_seen_between_two_snapshots() {
    let (mut fake, mut reader) = new_game(&EMERALD);
    let outcome = 0x0202_433A;
    let mut run = |fake: &mut Fake, frames: std::ops::Range<u32>| {
        let mut last = None;
        for frame in frames {
            fake.put32(MAIN + 0x24, frame);
            last = reader.frame(fake, f64::from(frame) / 60.0).or(last);
        }
        last
    };
    fake.put(0x0202_4744, &new_mon(168));
    for (stale, caught, seen) in [(0, 7, true), (7, 4, false), (7, 7, true)] {
        fake.put32(0x0202_2FEC, 4);
        fake.put(outcome, &[stale]);
        fake.put(MAIN + 0x439, &[2]);
        let start = run(&mut fake, 201..211).unwrap();
        assert!(!start.capture_success);
        fake.put(outcome, &[0]);
        run(&mut fake, 211..212);
        fake.put(outcome, &[caught]);
        run(&mut fake, 212..214);
        fake.put(MAIN + 0x439, &[0]);
        let after = run(&mut fake, 214..231).unwrap();
        assert_eq!(after.capture_success, seen);
        assert!(after.enemy.is_empty());
    }
}

#[test]
fn gen2_keeps_a_capture_seen_between_two_snapshots() {
    for (game, foe, caught) in [(CRYSTAL, 0xD206, 0xC64E), (GOLD, 0xD0EF, 0xD14F)] {
        let mut fake = old_game(&game);
        let mut reader = gen2::Reader::default();
        let mut run = |fake: &mut Fake, frames: u32| {
            let shown = (0..frames).filter_map(|_| reader.frame(fake, 1.0)).last();
            shown.and_then(|shown| shown.0)
        };
        let mut wild = [0; 20];
        for (at, value) in [(0, 13), (13, 5), (17, 20), (19, 20)] {
            wild[at] = value;
        }
        fake.put(foe, &wild);
        fake.put(game.battle, &[1]);
        run(&mut fake, 5);
        fake.put(caught, &[13]);
        run(&mut fake, 2);
        fake.put(game.battle, &[0]);
        assert!(run(&mut fake, 8).unwrap().capture_success);
        fake.put(caught, &[0]);
        fake.put(game.battle, &[1]);
        assert!(!run(&mut fake, 15).unwrap().capture_success);
    }
}

#[test]
fn gen2_marks_battles_where_nothing_can_be_caught() {
    for (game, kind) in [(CRYSTAL, 0xD230), (GOLD, 0xD119)] {
        let mut fake = old_game(&game);
        fake.put(game.battle, &[1]);
        for (value, uncatchable) in [(0, false), (3, true), (4, false), (6, true)] {
            fake.put(kind, &[value]);
            let field = gen2::Reader::default().snapshot(&mut fake).0.unwrap();
            assert_eq!(field.uncatchable(), uncatchable, "{value}");
        }
    }
}

#[test]
fn gen3_marks_battles_where_nothing_can_be_caught() {
    let (mut fake, mut reader) = new_game(&EMERALD);
    fake.put(MAIN + 0x439, &[2]);
    fake.put(0x0202_4744, &new_mon(168));
    for (flags, uncatchable) in [
        (0, false),
        (4, false),
        (0x84, false),
        (1 << 9, true),
        (1 << 4 | 4, true),
        (1 << 15 | 4, true),
        (1 << 16 | 4, true),
    ] {
        fake.put32(0x0202_2FEC, flags);
        fake.put(0x0202_433A, &[7]);
        let shown = reader.snapshot(&mut fake, 20.0);
        assert_eq!(shown.uncatchable, uncatchable, "{flags:x}");
        assert!(!(shown.uncatchable && shown.capture_success));
    }
}

#[test]
fn gen3_faints_only_the_live_party_in_a_free_overworld() {
    for game in [EMERALD, FIRE_RED, RUBY, RUBY_FR] {
        let (mut fake, mut reader) = new_game(&game);
        fake.rom.resize(0x2380, 0);
        fake.rom[0x2344..0x2354].copy_from_slice(&[
            0x10, 0xB5, 0x09, 0x48, 0xC0, 0x79, 0xC0, 0x09, 0x04, 0x1C, 0x00, 0x2C, 0x02, 0xD0,
            0x00, 0x20,
        ]);
        let palette = 0x0202_E000u32;
        fake.rom[0x236C..0x2370].copy_from_slice(&palette.to_le_bytes());
        let id = BTreeSet::from(["p24".into()]);
        let all = BTreeSet::from(["p24".into(), "p48".into(), "p72".into()]);
        let before = fake.all();
        assert!(reader
            .faint_party(&mut fake, &all, 20.0)
            .unwrap()
            .is_empty());
        assert_eq!(fake.all(), before);
        for at in [LOCK, palette + 7] {
            fake.put(at, &[0x80]);
            let before = fake.all();
            assert!(reader.faint_party(&mut fake, &id, 20.0).is_err());
            assert_eq!(fake.all(), before);
            fake.put(at, &[0]);
        }
        assert_eq!(reader.faint_party(&mut fake, &id, 20.0).unwrap(), id);
        let mut raw = [0; 100];
        fake.read(game.party, &mut raw);
        let mut expected = new_mon(24);
        expected[0x56] = 0;
        assert_eq!(raw.as_slice(), expected);
        fake.put(game.party + 0x56, &[30]);
        assert_eq!(reader.faint_party(&mut fake, &id, 20.0).unwrap(), id);
        fake.put(game.party, &new_mon(48));
        let before = fake.all();
        assert!(reader
            .faint_party(&mut fake, &BTreeSet::from(["p48".into()]), 20.0)
            .is_err());
        assert_eq!(fake.all(), before);
    }
}

fn pids(party: &[Mon]) -> Vec<u32> {
    party.iter().filter_map(|mon| mon.pid).collect()
}

#[test]
fn the_advance_games_move_whole_pokemon() {
    for game in [EMERALD, FIRE_RED, RUBY, RUBY_FR] {
        let (mut fake, mut reader) = new_game(&game);
        let party = new_party(&mut fake, &mut reader);
        assert_eq!(pids(&party), [24, 48, 72]);
        let wish = wish(&party, &[2, 0, 1]);
        let done = reader.request(&mut fake, &format!("order:{wish}"), 21.0);
        assert_eq!(done, Ok(String::new()));
        for (at, pid) in (game.party..).step_by(100).zip([72, 24, 48]) {
            let mut raw = vec![0; 100];
            fake.read(at, &mut raw);
            assert_eq!(raw, new_mon(pid));
        }
        assert_eq!(pids(&new_party(&mut fake, &mut reader)), [72, 24, 48]);
        let again = reader.request(&mut fake, &format!("order:{wish}"), 22.0);
        assert!(again.unwrap_err().contains("vient de changer"));
    }
}

#[test]
fn the_advance_games_refuse_when_busy_and_write_nothing() {
    for (at, value, reason) in [
        (MAIN + 0x439, 2, "combat"),
        (LOCK, 1, "occupé"),
        (SECOND + 0xCA8, 1, "Zone de Combat"),
        (EMERALD.count, 2, "non reconnu"),
        (EMERALD.party + 100 + 0x30, 9, "non reconnu"),
    ] {
        let (mut fake, mut reader) = new_game(&EMERALD);
        let wish = wish(&new_party(&mut fake, &mut reader), &[1, 0, 2]);
        fake.put(at, &[value]);
        let before = fake.all();
        let done = reader.request(&mut fake, &format!("order:{wish}"), 21.0);
        let error = done.unwrap_err();
        assert!(error.contains(reason), "{at:x} {error}");
        assert_eq!(fake.all(), before);
    }
    let (mut fake, mut reader) = new_game(&EMERALD);
    let wish = wish(&new_party(&mut fake, &mut reader), &[1, 0, 2]);
    let text = format!("order:{wish}");
    fake.put32(MAIN, 0);
    let busy = reader.request(&mut fake, &text, 21.0).unwrap_err();
    assert!(busy.contains("occupé"), "{busy}");
    fake.put32(MAIN, 0x0800_1235);
    let unknown = gen3::Reader::default().request(&mut fake, &text, 21.0);
    assert!(unknown.unwrap_err().contains("non reconnu"));
    fake.stuck = Some(EMERALD.party + 100);
    let before = fake.all();
    let failed = reader.request(&mut fake, &text, 21.0).unwrap_err();
    assert!(failed.contains("impossible"), "{failed}");
    assert_eq!(fake.all(), before);
}

#[test]
fn a_stale_copy_is_never_taken_for_the_team() {
    let (mut fake, _) = new_game(&FIRE_RED);
    fake.put32(0x0300_5308, 0x0202_6000);
    for (at, pid) in (0x0202_6038..).step_by(100).zip([24, 48, 72]) {
        fake.put(at, &new_mon(pid));
    }
    for (at, pid) in (0x0200_1000..).step_by(100).zip([48, 24, 72]) {
        fake.put(at, &new_mon(pid));
    }
    let shown = new_party(&mut fake, &mut gen3::Reader::default());
    assert_eq!(pids(&shown), [24, 48, 72]);
}

#[test]
fn hostile_orders_are_not_requests() {
    let mut fake = old_game(&CRYSTAL);
    let seen = keys(&old_party(&mut fake));
    let before = fake.all();
    for text in [
        "order:".to_string(),
        format!("order:{}", seen.join(",")),
        format!("order:{}:{},{}", seen.join(","), seen[0], seen[0]),
        format!("order:{}:0,1,2,3", seen.join(",")),
    ] {
        assert!(gen2::Reader::default().request(&mut fake, &text).is_err());
    }
    assert_eq!(fake.all(), before);
}
