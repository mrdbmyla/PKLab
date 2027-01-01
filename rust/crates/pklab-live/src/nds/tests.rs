use super::ram::View;
use super::reader::Reader;
use super::{decode, Battle, Cheat, Failure, Game, Location, BASE, SIZE, TITLE};
use crate::engine::{modern_ability, serialize_mon, Chart, TypeOverrides};
use crate::live::{Host, Odds, Place, Settings, State, Throw};
use crate::maps::SharedBundle;
use crate::mon::{Mon, Spread};
use crate::order::{keys, Refusal, Wish};
use crate::tracker::{SoulAsk, Tracker};
use pklab_save::pk::{pk45_pack, Unpacked};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

fn stored(pid: u32, species: u16, most: u16, change: impl FnOnce(&mut Unpacked)) -> Vec<u8> {
    let mut head = pid.to_le_bytes().to_vec();
    head.extend([0; 4]);
    let mut pk = Unpacked {
        head,
        parts: std::array::from_fn(|_| vec![0; 32]),
        tail: vec![0; 100],
    };
    pk.parts[0][..2].copy_from_slice(&species.to_le_bytes());
    pk.tail[4] = 50;
    pk.tail[6..8].copy_from_slice(&most.to_le_bytes());
    pk.tail[8..10].copy_from_slice(&most.to_le_bytes());
    change(&mut pk);
    pk45_pack(&pk).unwrap()
}

fn put(ram: &mut [u8], at: u32, data: &[u8]) {
    let at = (at - BASE) as usize;
    ram[at..at + data.len()].copy_from_slice(data);
}

fn put32(ram: &mut [u8], at: u32, value: u32) {
    put(ram, at, &value.to_le_bytes());
}

fn ability(pid: u32, gen: u8, hidden: bool) -> Option<&'static str> {
    let raw = stored(pid, 16, 100, |pk| pk.parts[1][0x1A] = hidden.into());
    decode(&raw, gen, 8).unwrap().ability
}

#[test]
fn the_ability_comes_from_the_right_bit() {
    let known = [(1, 4, false), (2, 4, false), (2, 5, true)];
    let [second, first, hidden] = known.map(|(pid, gen, on)| modern_ability(16, pid, gen, on));
    assert!(first != second && second != hidden && hidden != first);
    assert_eq!(ability(0x0001_0000, 5, false), second);
    assert_eq!(ability(0x0000_0001, 5, false), first);
    assert_eq!(ability(0x0000_0002, 5, true), hidden);
    assert_eq!(ability(0x0000_0001, 4, false), second);
    assert_eq!(ability(0x0001_0000, 4, false), first);
}

#[test]
fn effort_values_are_read_from_the_first_block() {
    let evs = [252, 1, 2, 3, 4, 5];
    let raw = stored(0x1234_5678, 25, 100, |pk| {
        pk.parts[0][0x10..0x16].copy_from_slice(&evs);
    });
    let wanted = Spread {
        hp: 252,
        atk: 1,
        def: 2,
        spe: 3,
        spa: 4,
        spd: 5,
    };
    assert_eq!(decode(&raw, 4, 8).unwrap().evs, Some(wanted));
}

fn shown_status(value: u32, gen: u8) -> Value {
    let raw = stored(0x1234_5678, 25, 100, |pk| {
        pk.tail[..4].copy_from_slice(&value.to_le_bytes());
    });
    let mon = decode(&raw, gen, 8).unwrap();
    json!(serialize_mon(
        "1",
        &mon,
        Chart::Modern,
        &TypeOverrides::new(),
        None
    ))["status"]
        .clone()
}

#[test]
fn the_status_reaches_the_screen() {
    for (value, name) in [
        (0, None),
        (1, Some("slp")),
        (3, Some("slp")),
        (0x08, Some("psn")),
        (0x10, Some("brn")),
        (0x20, Some("frz")),
        (0x40, Some("par")),
        (0x80, Some("tox")),
        (0x380, Some("tox")),
    ] {
        assert_eq!(shown_status(value, 4), json!(name), "{value}");
    }
    for (value, name) in [
        (0, None),
        (1, Some("par")),
        (2, Some("slp")),
        (3, Some("frz")),
        (4, Some("brn")),
        (5, Some("psn")),
    ] {
        assert_eq!(shown_status(value, 5), json!(name), "{value}");
    }
}

#[test]
fn white_reads_the_place_beside_the_party() {
    const PARTY: u32 = 0x0223_4954;
    let reader = Reader::new(Game::of("POKEMON W").unwrap(), 8);
    for (zone, wanted) in [
        (
            317,
            Some(Location {
                zone: 317,
                x: 788,
                y: 722,
            }),
        ),
        (0, None),
    ] {
        let mut ram = vec![0; SIZE];
        for (by, value) in [(0x1AF58, zone), (0x1AF5E, 788_u16), (0x1AF66, 722)] {
            put(&mut ram, PARTY + by, &value.to_le_bytes());
        }
        assert_eq!(reader.location(&ram, PARTY), wanted);
    }
}

fn wanted(pid: u32) -> Mon {
    Mon {
        species: 25,
        hp: 10,
        hp_max: Some(10),
        pid: Some(pid),
        trainer: Some((0, 0)),
        ..Mon::default()
    }
}

#[test]
fn an_absent_pokemon_is_searched_three_times_only() {
    let ram = vec![0; SIZE];
    let mut reader = Reader::new(Game::of("POKEMON PL").unwrap(), 8);
    let mut scans = vec![];
    for turn in 0..5 {
        let now = 10.0 + 2.0 * f64::from(turn);
        reader.follow_live4(View::new(&ram), &mut [wanted(0x1234_5678)], &mut [], now);
        scans.push(reader.scanned);
    }
    assert_eq!(reader.missed.get(&0x1234_5678), Some(&3));
    assert_eq!(scans, [10.0, 12.0, 14.0, 14.0, 14.0]);
}

const ROOT4: u32 = BASE + 0x27_0000;
const DUEL: u32 = BASE + 0x30_0000;
const SECOND: u32 = BASE + 0x31_0000;
const FIGHTERS: u32 = BASE + 0x32_0000;

fn put_team(ram: &mut [u8], at: u32, pids: &[u32]) {
    put32(ram, at - 4, pids.len() as u32);
    for (at, pid) in (at..).step_by(236).zip(pids) {
        put(ram, at, &stored(*pid, 25, 40, |_| {}));
    }
}

fn put_fighter(ram: &mut [u8], slot: u32, pid: u32) {
    let at = FIGHTERS + slot * 0xC0;
    put(ram, at, &25_u16.to_le_bytes());
    put(ram, at + 0x0C, &33_u16.to_le_bytes());
    put(ram, at + 0x19, &[6; 7]);
    for (by, value) in [(0x4C, 40), (0x50, 40), (0x68, pid)] {
        put32(ram, at + by, value);
    }
}

fn duel4(kind: u32, foes: &[u32], second: &[u32]) -> (Vec<u8>, Reader) {
    let game = Game::of("POKEMON PL").unwrap();
    let super::Battle::Pointed {
        foes: pointer,
        inside,
        flag,
    } = game.battle
    else {
        panic!("4G");
    };
    let mut ram = vec![0; SIZE];
    put32(&mut ram, game.root, ROOT4);
    put_team(&mut ram, ROOT4 + game.party, &[1, 2, 3]);
    put32(&mut ram, ROOT4 + pointer, DUEL);
    put32(&mut ram, ROOT4 + flag, 1);
    let words = [kind, 0, DUEL + inside - 8, 0, SECOND];
    for (at, word) in (DUEL..).step_by(4).zip(words) {
        put32(&mut ram, at, word);
    }
    put_team(&mut ram, DUEL + inside, foes);
    put_team(&mut ram, SECOND + 8, second);
    (ram, Reader::new(game, 8))
}

fn duel_foes() -> u32 {
    let Battle::Pointed { inside, .. } = Game::of("POKEMON PL").unwrap().battle else {
        panic!("4G");
    };
    DUEL + inside
}

fn duel_flag() -> u32 {
    let Battle::Pointed { flag, .. } = Game::of("POKEMON PL").unwrap().battle else {
        panic!("4G");
    };
    ROOT4 + flag
}

fn seen4(reader: &mut Reader, ram: &[u8], now: f64) -> [Vec<(u32, bool)>; 2] {
    let shown = reader
        .snapshot(ram, &mut || unreachable!(), now)
        .expect("combat");
    [shown.foes, shown.party].map(|mons| {
        let rows = mons.iter().map(|mon| (mon.pid.unwrap(), mon.active));
        rows.collect()
    })
}

#[test]
fn a_menu_or_the_pc_is_not_a_battle() {
    let (ram, mut reader) = duel4(1, &[10], &[]);
    let seen = |reader: &mut Reader, ram: &[u8]| {
        let snapshot = reader.snapshot(ram, &mut || unreachable!(), 10.0);
        let snapshot = snapshot.unwrap();
        (snapshot.in_battle, snapshot.foes.len())
    };
    assert_eq!(seen(&mut reader, &ram), (true, 1));
    let (mut ram, mut reader) = duel4(1, &[], &[]);
    assert_eq!(seen(&mut reader, &ram), (true, 0));

    put(&mut ram, TITLE, b"POKEMON PL");
    let folder = tempfile::tempdir().unwrap();
    let mut state = State::new(Tracker::new(folder.path()));
    let (mut now, mut logs) = (1000.0, Route::default());
    played(&mut state, &ram, &mut now, 4, &mut logs);
    let shown: Value = serde_json::from_slice(state.output().unwrap()).unwrap();
    assert_eq!(shown["battleType"], Value::Null);
    assert_eq!(shown["playerMons"].as_array().unwrap().len(), 3);
    let battles = state.tracker.battles_of("jeu.nds").unwrap();
    assert_eq!(battles.unwrap_or_default(), Vec::<Value>::new());
    let told = |logs: &Route| logs.0.iter().filter(|log| log.contains("combat")).count();
    assert_eq!(told(&logs), 0);
    assert!(state.in_battle(now) && !state.shows_battle(now));

    put_team(&mut ram, duel_foes(), &[10]);
    played(&mut state, &ram, &mut now, 4, &mut logs);
    assert_eq!(told(&logs), 1);
    let battles = state.tracker.battles_of("jeu.nds").unwrap();
    assert_eq!(battles.unwrap_or_default().len(), 1);
    assert!(state.shows_battle(now));

    put32(&mut ram, duel_flag(), 0);
    played(&mut state, &ram, &mut now, 1, &mut logs);
    assert!(!state.in_battle(now));
}

#[test]
fn a_second_trainer_brings_a_second_team() {
    for (kind, both) in [(0x13, true), (0x4B, true), (0x4A, true), (0x03, false)] {
        let (mut ram, mut reader) = duel4(kind, &[10, 11], &[20, 21]);
        let foe = if both { 20 } else { 11 };
        for (slot, pid) in (0..).zip([1, 10, 2, foe]) {
            put_fighter(&mut ram, slot, pid);
        }
        let [foes, party] = seen4(&mut reader, &ram, 10.0);
        let wanted = if both {
            vec![(10, true), (11, false), (20, true), (21, false)]
        } else {
            vec![(10, true), (11, true)]
        };
        assert_eq!(foes, wanted, "{kind:#x}");
        assert_eq!(party, [(1, true), (2, true), (3, false)]);
    }
}

#[test]
fn a_late_switch_is_still_seen() {
    let (mut ram, mut reader) = duel4(1, &[10, 11], &[]);
    put_fighter(&mut ram, 0, 1);
    put_fighter(&mut ram, 1, 10);
    for turn in 0..6 {
        seen4(&mut reader, &ram, 10.0 + 2.0 * f64::from(turn));
    }
    put_fighter(&mut ram, 0, 3);
    put_fighter(&mut ram, 1, 11);
    let [foes, party] = seen4(&mut reader, &ram, 30.0);
    assert_eq!(foes, [(10, false), (11, true)]);
    assert_eq!(party, [(1, false), (2, false), (3, true)]);
}

#[test]
fn exhausted_slots_are_not_searched_again() {
    const FOES: u32 = BASE + 100;
    const PARTY: u32 = BASE + 500;
    let ram = vec![0; SIZE];
    let mut reader = Reader::new(Game::of("POKEMON B2").unwrap(), 8);
    reader.missed.extend([(FOES, 3), (PARTY, 4)]);
    let follow = |reader: &mut Reader| {
        let (foes, party) = (&mut [wanted(1)], &mut [wanted(2)]);
        reader.follow_live5(View::new(&ram), (FOES, foes), (PARTY, party), 10.0);
    };
    follow(&mut reader);
    assert_eq!(reader.scanned, 0.0);
    reader.missed.insert(PARTY, 2);
    follow(&mut reader);
    assert_eq!(reader.scanned, 10.0);
    assert_eq!((reader.missed[&FOES], reader.missed[&PARTY]), (3, 3));
}

fn active(groups: &[&[u32]], style: u8) -> Vec<usize> {
    active_after(groups, style, 0)
}

fn active_after(groups: &[&[u32]], style: u8, gained: u16) -> Vec<usize> {
    const PARTY: u32 = 0x0220_0000;
    let mut ram = vec![0; SIZE];
    for (group, slots) in (0..).zip(groups) {
        let table = PARTY + 0x38F80 + group * 0x1C;
        for (i, n) in (0..).zip(*slots) {
            let (fighter, mon) = (PARTY + 0x90000 + n * 0x10, PARTY + 0xA0000 + n * 0x100);
            put32(&mut ram, table + 4 * i, fighter);
            put32(&mut ram, fighter, mon);
            let most = 50 + *n as u16 + gained;
            put(&mut ram, mon, &stored(100 + n, 25, most, |_| {}));
        }
        put32(&mut ram, table + 0x18, slots.len() as u32);
    }
    put(&mut ram, PARTY + 0x76978, &[style]);
    let reader = Reader::new(Game::of("POKEMON B2").unwrap(), 8);
    let mon = |n: u32| decode(&stored(100 + n, 25, 50 + n as u16, |_| {}), 5, 8).unwrap();
    let mut party: Vec<Mon> = (0..4).map(mon).collect();
    reader.mark_mine(View::new(&ram), PARTY, &mut party);
    (0..4).filter(|i| party[*i].active).collect()
}

#[test]
fn the_game_says_who_is_fighting() {
    assert_eq!(active(&[&[2, 1, 0, 3], &[9]], 0), [2]);
    assert_eq!(active(&[&[1, 3, 0, 2], &[9, 10]], 1), [1, 3]);
    assert_eq!(active(&[&[1, 0], &[9], &[20, 21], &[10]], 1), [1]);
    assert_eq!(active(&[], 0), [0; 0]);
    assert_eq!(active_after(&[&[2, 1, 0, 3], &[9]], 0, 5), [2]);
}

#[test]
fn a_stale_party_blocks_every_write() {
    let game = Game::of("POKEMON PL").unwrap();
    let party = 0x0227_0000 + game.party;
    let mut ram = vec![0; SIZE];
    put32(&mut ram, game.root, 0x0227_0000);
    put32(&mut ram, party - 4, 1);
    put(&mut ram, party, &stored(7, 25, 40, |_| {}));
    let money = party.wrapping_add_signed(game.money);
    put32(&mut ram, money, 3000);
    let reader = Reader::locate(&ram, game, 8).unwrap();

    let mut valid = ram.clone();
    assert_eq!(reader.cheat(&mut valid, party, Cheat::Money), Ok(()));
    assert_eq!(View::new(&valid).u32(money), Ok(999_999));
    let mut empty = ram.clone();
    put(&mut empty, party - 4, &[0; 0xF0]);
    put(&mut empty, party.wrapping_add_signed(game.place.0), &[9, 0]);
    put32(&mut empty, money, 3000);
    assert_eq!(reader.cheat(&mut empty, party, Cheat::Money), Ok(()));
    assert_eq!(View::new(&empty).u32(money), Ok(999_999));

    put32(&mut ram, party - 4, 9);
    let before = ram.clone();
    for cheat in [
        Cheat::Money,
        Cheat::Repel,
        Cheat::MasterBall,
        Cheat::RareCandy,
    ] {
        assert_eq!(reader.cheat(&mut ram, party, cheat), Err(Failure::NoPlayer));
    }
    assert_eq!(reader.heal_party(&mut ram, party), Err(Failure::NoPlayer));
    assert!(ram == before);
}

#[test]
fn a_damaged_box_says_nothing_about_captures() {
    let game = Game::of("POKEMON PL").unwrap();
    let party = 0x0227_0000 + game.party;
    let mut ram = vec![0; SIZE];
    put32(&mut ram, game.root, 0x0227_0000);
    put32(&mut ram, party - 4, 1);
    put(&mut ram, party, &stored(7, 25, 40, |_| {}));
    put32(&mut ram, party.wrapping_add_signed(game.money), 3000);
    let reader = Reader::locate(&ram, game, 8).unwrap();
    let place = party + 0xCE90 + 2 * 0xFF0 + 29 * 136;
    let boxed = stored(9, 13, 20, |_| {});
    put(&mut ram, place, &boxed[..136]);
    let targets = [(9, 13), (10, 14)].into();
    let found = |ram: &[u8]| reader.boxed_matches(ram, party, &targets);
    assert_eq!(found(&ram), Some([9].into()));
    assert_eq!(reader.boxed_matches(&ram, party + 4, &targets), None);
    put(&mut ram, place + 6, &[boxed[6] ^ 1]);
    assert_eq!(found(&ram), None);
}

pub(super) fn say(ram: &mut [u8], at: u32, text: &str) {
    let units: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let sizes = 0x300 | (units.len() as u32 / 2) << 16;
    put(ram, at, b"btlv_core.c\0");
    put32(ram, at + 0xC4, at + 0x100);
    put32(ram, at + 0x100, sizes);
    put32(ram, at + 0x104, 0xB6F8_D2EC);
    put(ram, at + 0x108, &units);
    put(ram, at + 0x108 + units.len() as u32, &[0xFF; 2]);
}

pub(super) fn a_map_survives_a_failed_write(
    image: &Path,
    wanted: &Value,
    render: &(dyn Fn() -> Result<(), String> + Sync),
) {
    let mut meta = image.as_os_str().to_owned();
    meta.push(".json");
    let meta = PathBuf::from(meta);
    let left = || {
        let files = std::fs::read_dir(image.parent().unwrap()).unwrap();
        let mut files: Vec<PathBuf> = files.map(|file| file.unwrap().path()).collect();
        files.sort();
        files
    };
    let read = || -> Value { serde_json::from_slice(&std::fs::read(&meta).unwrap()).unwrap() };
    std::fs::create_dir(image).unwrap();
    assert!(render().is_err());
    assert_eq!(left(), [image.to_path_buf(), meta.clone()]);
    assert_eq!(&read(), wanted);
    std::fs::remove_dir(image).unwrap();
    assert_eq!((render(), render()), (Ok(()), Ok(())));
    std::thread::scope(|scope| {
        let writers: Vec<_> = (0..4).map(|_| scope.spawn(render)).collect();
        let mut done = writers.into_iter().map(|writer| writer.join().unwrap());
        assert!(done.any(|done| done.is_ok()));
    });
    assert!(std::fs::read(image)
        .unwrap()
        .starts_with(b"\x89PNG\r\n\x1a\n"));
    assert_eq!(&read(), wanted);
    assert_eq!(left(), [image.to_path_buf(), meta]);
}

#[test]
fn only_the_lost_partner_faints_and_never_a_twin() {
    let game = Game::of("POKEMON B2").unwrap();
    let party = 0x0223_4000;
    let team = |pids: [u32; 2]| {
        let mut ram = vec![0; SIZE];
        put32(&mut ram, party - 4, 2);
        for (at, pid) in (party..).step_by(game.slot as usize).zip(pids) {
            put(
                &mut ram,
                at,
                &stored(pid, 25, 10, |_| {})[..game.slot as usize],
            );
        }
        ram
    };
    let reader = Reader::new(game, 8);
    let faint =
        |ram: &mut Vec<u8>, lost: &str| reader.faint_party(ram, party, &[lost.to_string()].into());
    let before = team([1, 2]);
    let mut ram = before.clone();
    assert_eq!(faint(&mut ram, "p1"), Ok(["p1".to_string()].into()));
    let second = (party + game.slot - BASE) as usize;
    assert!(ram[second..] == before[second..] && ram != before);
    let raw = &ram[(party - BASE) as usize..][..game.slot as usize];
    assert_eq!(decode(raw, 5, 8).unwrap().hp, 0);
    let fainted = ram.clone();
    assert_eq!(faint(&mut ram, "p1"), Ok([].into()));
    assert!(ram == fainted);
    let mut twins = team([7, 7]);
    let before = twins.clone();
    assert_eq!(faint(&mut twins, "p7"), Ok([].into()));
    assert!(twins == before);
    put32(&mut twins, party - 4, 7);
    assert_eq!(faint(&mut twins, "p7"), Ok([].into()));
}

const FREE_FIELD: u32 = BASE + 0x29_0000;
const FREE_MANAGER: u32 = BASE + 0x29_1000;

struct World {
    ram: Vec<u8>,
    reader: Reader,
    party: u32,
    busy: Vec<(u32, u32)>,
}

fn world(key: &str) -> World {
    let game = Game::of(key).unwrap();
    let mut ram = vec![0; SIZE];
    let (party, busy);
    if game.gen == 4 {
        put32(&mut ram, game.root, ROOT4);
        party = ROOT4 + game.party;
        let (place, running) = match key {
            "POKEMON D" | "POKEMON P" => (0x1C, 0x64),
            "POKEMON PL" => (0x1C, 0x68),
            _ => (0x20, 0x6C),
        };
        let zone = party.wrapping_add_signed(game.place.0);
        put32(&mut ram, FREE_FIELD, FREE_MANAGER);
        put32(&mut ram, FREE_FIELD + place, zone);
        put32(&mut ram, FREE_FIELD + running, 1);
        put32(&mut ram, FREE_MANAGER, FREE_MANAGER + 0x100);
        busy = vec![
            (FREE_FIELD + 0x10, FREE_MANAGER),
            (FREE_FIELD + running, 0),
            (FREE_MANAGER + 4, FREE_MANAGER),
        ];
    } else {
        party = game.root;
        let (field, system) = (FREE_FIELD, FREE_MANAGER);
        put32(&mut ram, field + 4, system);
        put32(&mut ram, field + 8, system + 0x200);
        for (by, word) in [(0x14, field), (0x1C, system + 0x200), (0x20, field)] {
            put32(&mut ram, system + by, word);
        }
        busy = vec![(system + 0x18, system + 0x300)];
    }
    put32(&mut ram, party - 4, 4);
    for (i, at) in (party..).step_by(game.slot as usize).take(4).enumerate() {
        let mut raw = stored(100 + i as u32, 25, 40, |_| {});
        raw.resize(game.slot as usize, 0);
        put(&mut ram, at, &raw);
    }
    let reader = Reader::new(game, 8);
    World {
        ram,
        reader,
        party,
        busy,
    }
}

impl World {
    fn wish(&self, places: [usize; 4]) -> Wish {
        let mons = self.reader.read_party(View::new(&self.ram), self.party);
        let seen = keys(&mons.unwrap().unwrap());
        let wanted = places.map(|i| seen[i].clone()).to_vec();
        Wish::new(seen, wanted).unwrap()
    }

    fn pids(&self) -> Vec<u32> {
        let mons = self.reader.read_party(View::new(&self.ram), self.party);
        let mons = mons.unwrap().unwrap();
        mons.iter().filter_map(|mon| mon.pid).collect()
    }
}

const DS_KEYS: [&str; 9] = [
    "POKEMON D",
    "POKEMON P",
    "POKEMON PL",
    "POKEMON HG",
    "POKEMON SS",
    "POKEMON B",
    "POKEMON W",
    "POKEMON B2",
    "POKEMON W2",
];

#[test]
fn a_free_player_can_change_the_order() {
    for key in DS_KEYS {
        let mut world = world(key);
        let before = world.ram.clone();
        let wish = world.wish([3, 0, 2, 1]);
        let done = world.reader.reorder(&mut world.ram, world.party, &wish);
        assert_eq!(done, Ok(()), "{key}");
        assert_eq!(world.pids(), [103, 100, 102, 101], "{key}");
        let slot = world.reader.game.slot as usize;
        let start = (world.party - BASE) as usize;
        for (to, from) in [3, 0, 2, 1].into_iter().enumerate() {
            let at = |place: usize| start + place * slot..start + (place + 1) * slot;
            assert_eq!(world.ram[at(to)], before[at(from)]);
        }
        assert_eq!(world.ram[..start], before[..start]);
        assert_eq!(world.ram[start + 4 * slot..], before[start + 4 * slot..]);
        let again = world.reader.reorder(&mut world.ram, world.party, &wish);
        assert_eq!(again, Err(Refusal::Changed));
    }
}

#[test]
fn a_lost_partner_faints_in_every_game_once_the_player_is_free() {
    for key in DS_KEYS {
        let lost = ["p101".to_string()].into();
        let mut free = world(key);
        let done = free.reader.faint_party(&mut free.ram, free.party, &lost);
        assert_eq!(done, Ok(["p101".to_string()].into()), "{key}");
        let mons = free.reader.read_party(View::new(&free.ram), free.party);
        let hp: Vec<_> = mons.unwrap().unwrap().iter().map(|mon| mon.hp).collect();
        assert_eq!(hp, [40, 0, 40, 40], "{key}");
        if free.reader.game.is_sequel() {
            continue;
        }
        let (at, word) = free.busy[0];
        let mut busy = world(key);
        put32(&mut busy.ram, at, word);
        let before = busy.ram.clone();
        let done = busy.reader.faint_party(&mut busy.ram, busy.party, &lost);
        assert_eq!(done, Ok([].into()), "{key}");
        assert!(busy.ram == before, "{key}");
    }
}

#[test]
fn the_last_pokemon_standing_is_never_knocked_out() {
    for key in DS_KEYS {
        let mut world = world(key);
        let before = world.ram.clone();
        let all: std::collections::BTreeSet<_> = (100..104).map(|pid| format!("p{pid}")).collect();
        let done = world.reader.faint_party(&mut world.ram, world.party, &all);
        assert_eq!(done, Ok([].into()), "{key}");
        assert!(world.ram == before, "{key}");
        let slot = world.reader.game.slot;
        let mut egg = stored(103, 25, 40, |pk| pk.parts[1][19] |= 0x40);
        egg.resize(slot as usize, 0);
        put(&mut world.ram, world.party + 3 * slot, &egg);
        let before = world.ram.clone();
        let three = (100..103).map(|pid| format!("p{pid}")).collect();
        let done = world
            .reader
            .faint_party(&mut world.ram, world.party, &three);
        assert_eq!(done, Ok([].into()), "{key}");
        assert!(world.ram == before, "{key}");
    }
}

#[test]
fn an_egg_is_known_as_one_and_never_knocked_out() {
    for key in DS_KEYS {
        let mut world = world(key);
        let slot = world.reader.game.slot;
        let mut egg = stored(103, 25, 40, |pk| pk.parts[1][19] |= 0x40);
        egg.resize(slot as usize, 0);
        put(&mut world.ram, world.party + 3 * slot, &egg);
        let mons = world.reader.read_party(View::new(&world.ram), world.party);
        let eggs: Vec<_> = mons.unwrap().unwrap().iter().map(|mon| mon.egg).collect();
        assert_eq!(eggs, [false, false, false, true], "{key}");
        let before = world.ram.clone();
        let lost = ["p103".to_string()].into();
        let done = world.reader.faint_party(&mut world.ram, world.party, &lost);
        assert_eq!(done, Ok([].into()), "{key}");
        assert!(world.ram == before, "{key}");
    }
}

#[test]
fn a_busy_or_unknown_game_is_left_alone() {
    for key in DS_KEYS {
        let clean = world(key);
        let wish = clean.wish([1, 0, 2, 3]);
        let first = clean.busy[0].0;
        let cases = clean
            .busy
            .iter()
            .map(|(at, word)| (*at, *word, Refusal::Busy));
        let odd = [
            (first, 7, Refusal::Unknown),
            (clean.party - 4, 9, Refusal::NoPlayer),
        ];
        for (at, word, reason) in cases.chain(odd) {
            let mut world = world(key);
            put32(&mut world.ram, at, word);
            let before = world.ram.clone();
            let done = world.reader.reorder(&mut world.ram, world.party, &wish);
            assert_eq!(done, Err(reason), "{key} {at:x}");
            assert!(world.ram == before);
        }
    }
}

#[test]
fn every_ds_game_reads_the_item_of_the_team_and_the_one_in_battle() {
    for key in DS_KEYS {
        let World {
            mut ram,
            mut reader,
            party,
            ..
        } = world(key);
        let game = reader.game;
        let give = |pid, species, item: u16, is_egg| {
            let mut raw = stored(pid, species, 40, |pk| {
                pk.parts[0][2..4].copy_from_slice(&item.to_le_bytes());
                pk.parts[1][19] |= u8::from(is_egg) << 6;
            });
            raw.resize(game.slot as usize, 0);
            raw
        };
        put(&mut ram, party, &give(100, 25, 234, false));
        put(&mut ram, party + game.slot, &give(101, 25, 234, true));
        put(&mut ram, party + 2 * game.slot, &give(102, 25, 9999, false));
        let foes = match game.battle {
            Battle::Pointed {
                foes, inside, flag, ..
            } => {
                put32(&mut ram, ROOT4 + foes, DUEL);
                put32(&mut ram, ROOT4 + flag, 1);
                DUEL + inside
            }
            Battle::Fixed { foes, flag, .. } => {
                if let Some(flag) = flag {
                    put32(&mut ram, flag, 1);
                }
                party.wrapping_add_signed(foes)
            }
        };
        put32(&mut ram, foes - 4, 1);
        put(&mut ram, foes, &give(77, 25, 234, false));
        let mut names = |ram: &[u8], now| {
            let seen = reader.snapshot(ram, &mut Arc::default, now).unwrap();
            [seen.party, seen.foes].map(|mons| -> Vec<Value> {
                let names = mons.iter().map(|mon| crate::held::held_item(key, mon));
                names
                    .map(|item| item.map_or(Value::Null, |item| item["name"].clone()))
                    .collect()
            })
        };
        let none = Value::Null;
        let [mine, other] = names(&ram, 10.0);
        let wanted = [json!("Restes"), none.clone(), none.clone(), none.clone()];
        assert_eq!(mine, wanted, "{key}");
        assert_eq!(other, [json!("Restes")], "{key}");
        for (turn, held, name) in [
            (1.0, 155_u16, json!("Baie Oran")),
            (2.0, 0, none),
            (3.0, 9999, json!("Restes")),
        ] {
            for (slot, (owner, pid)) in (0..).zip([(party, 100), (foes, 77)]) {
                let at = FIGHTERS + slot * 0x200;
                if game.gen == 4 {
                    put_fighter(&mut ram, slot, pid);
                    put(&mut ram, FIGHTERS + slot * 0xC0 + 0x78, &held.to_le_bytes());
                } else {
                    put32(&mut ram, at, owner);
                    for (by, half) in [(0xC, 25), (0xE, 40), (0x10, 40), (0x12, held)] {
                        put(&mut ram, at + by, &half.to_le_bytes());
                    }
                }
            }
            let [mine, other] = names(&ram, 10.0 + 2.0 * turn);
            assert_eq!([&mine[0], &other[0]], [&name; 2], "{key} {held}");
        }
    }
}

#[derive(Default)]
struct Route(Vec<String>);

impl Host for Route {
    fn gen2_map(&mut self, _: &str, _: Place, _: u8) -> Result<Option<SharedBundle>, String> {
        Ok(None)
    }

    fn gen3_map(&mut self, _: &str, _: Place) -> Result<Option<SharedBundle>, String> {
        Ok(None)
    }

    fn nds_map(
        &mut self,
        _: &'static Game,
        _: u16,
        _: Option<u8>,
    ) -> Result<Option<SharedBundle>, String> {
        let bundle = json!({"displayName": "Route", "soulArea": 7});
        let bundle = bundle.as_object().unwrap().clone();
        Ok(Some(Arc::new(Mutex::new(bundle))))
    }

    fn odds(&mut self, _: &Throw) -> Result<Odds, String> {
        Ok(None)
    }

    fn log(&mut self, message: &str) {
        assert!(message.contains("[NDS]"), "{message}");
        self.0.push(message.into());
    }
}

fn plays(state: &mut State, ram: &[u8], now: &mut f64, times: usize) -> Value {
    played(state, ram, now, times, &mut Route::default())
}

fn played(state: &mut State, ram: &[u8], now: &mut f64, times: usize, host: &mut Route) -> Value {
    let types = TypeOverrides::new();
    let settings = Settings {
        rom: Some("jeu.nds"),
        rom_card: None,
        chart: Chart::Modern,
        shiny_threshold: 8,
        types: &types,
        season: None,
        ratio: None,
    };
    for _ in 0..times {
        *now += 0.5;
        state.nds(ram, &settings, host, *now);
    }
    let ask = SoulAsk {
        active: true,
        ..SoulAsk::default()
    };
    let told = state.tracker.soul_status("jeu.nds", "f", ask, *now);
    told.unwrap()["encounters"].clone()
}

#[test]
fn choosing_a_nickname_never_costs_the_zone() {
    for key in ["POKEMON B", "POKEMON W"] {
        for is_caught in [true, false] {
            let World {
                mut ram,
                reader,
                party,
                busy,
            } = world(key);
            let game = reader.game;
            let Battle::Fixed {
                foes,
                wild,
                flag: Some(flag),
            } = game.battle
            else {
                panic!("{key}");
            };
            put(&mut ram, TITLE, key.as_bytes());
            let place = party.wrapping_add_signed(game.place.0);
            put(&mut ram, place, &317_u16.to_le_bytes());
            let folder = tempfile::tempdir().unwrap();
            let mut state = State::new(Tracker::new(folder.path()));
            state.in_field = true;
            let mut now = 1000.0;
            assert_eq!(plays(&mut state, &ram, &mut now, 4), json!([]), "{key}");

            let mut foe = stored(77, 13, 20, |_| {});
            foe.resize(game.slot as usize, 0);
            let foes = party.wrapping_add_signed(foes);
            put32(&mut ram, foes - 4, 1);
            put(&mut ram, foes, &foe);
            put(&mut ram, party.wrapping_add_signed(wild), &foe);
            put32(&mut ram, flag, 1);
            assert_eq!(plays(&mut state, &ram, &mut now, 6), json!([]), "{key}");

            put32(&mut ram, flag, 0);
            put32(&mut ram, foes - 4, 0);
            let (event, word) = busy[0];
            put32(&mut ram, event, word);
            assert_eq!(plays(&mut state, &ram, &mut now, 40), json!([]), "{key}");

            if is_caught {
                put(&mut ram, party + 4 * game.slot, &foe);
                put32(&mut ram, party - 4, 5);
            }
            put32(&mut ram, event, 0);
            let status = if is_caught { "alive" } else { "miss" };
            let row = json!([{"area": "z8", "label": "Route", "species": 13, "status": status}]);
            assert_eq!(plays(&mut state, &ram, &mut now, 16), row, "{key}");
        }
    }
}
