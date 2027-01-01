use super::decode::crypt;
use super::maps::Maps;
use super::reader::{PARTY_MON, SLOT};
use super::{decode, Game, Memory, Reader, Snapshot, Span, Spot};
use crate::engine::{serialize_mon, Chart, TypeOverrides};
use crate::live::{visible_foes, Host, Odds, Place, Settings, State, Throw};
use crate::maps::SharedBundle;
use crate::mon::{Mon, Spread};
use crate::order::{keys, Refusal, Wish};
use crate::tracker::{BattleKind, SoulAsk, Tracker};
use pklab_rom::ctr::image::Image;
use pklab_save::pk::{pk6_encrypt, PK6_BOX};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{Arc, Mutex};

const AREA: usize = 0x80000;
const SIZE: u32 = 0x400;
const LAYOUTS: [(&str, u32); 4] = [
    ("POKEMON Y", 0x081F_B284),
    ("POKEMON OR", 0x081F_B58C),
    ("POKEMON US", 0x3000_0404),
    ("POKEMON S", 0x3000_0404),
];
const ME: (u16, u16) = (321, 654);
const FOE: (u16, u16) = (7, 7);
const LIST: u32 = 0x8C;
const TALK: u32 = 0x0814_0000;
const TALK_AT: u32 = TALK + 0x1_24E4;
const QUESTION: &[u16] = &[
    16, 2, 0xBD06, 0, 16, 2, 0x010E, 0, 32, 16, 2, 0x0100, 1, 10, 16, 2, 0x0102, 2, 46, 16, 1,
    0xBE00, 10, 63,
];
const FRENCH_QUESTION: &[u16] = &[
    16, 2, 0x019E, 0, 32, 16, 3, 0x1101, 0, 0x0200, 110, 116, 10, 16, 2, 0x0102, 2, 46, 16, 1,
    0xBE00, 10, 63,
];
const EXPERIENCE: &[u16] = &[16, 2, 0x0102, 0, 32, 16, 2, 0x0200, 1, 33];
const GIFT: &[u16] = &[
    16, 2, 0x0102, 0, 32, 16, 2, 0x0109, 1, 32, 16, 2, 0x0102, 2, 33,
];

#[derive(Default)]
struct Ram(Vec<(u32, Vec<u8>)>);

impl Ram {
    fn find(&mut self, at: u32, size: usize) -> Option<&mut [u8]> {
        self.0.iter_mut().find_map(|(start, data)| {
            let from = at.checked_sub(*start)? as usize;
            data.get_mut(from..from + size)
        })
    }

    fn put(&mut self, at: u32, data: &[u8]) {
        self.find(at, data.len()).unwrap().copy_from_slice(data);
    }

    fn put32(&mut self, at: u32, words: &[u32]) {
        let raw: Vec<u8> = words.iter().flat_map(|word| word.to_le_bytes()).collect();
        self.put(at, &raw);
    }
}

impl Memory for Ram {
    fn read(&mut self, spans: &[Span]) -> Vec<Option<Vec<u8>>> {
        let read = |(at, size): &Span| self.find(*at, *size).map(|data| data.to_vec());
        spans.iter().map(read).collect()
    }

    fn write(&mut self, at: u32, raw: &[u8]) -> bool {
        self.put(at, raw);
        true
    }
}

#[derive(Clone, Copy)]
struct Sample {
    species: u16,
    pid: u32,
    trainer: (u16, u16),
    level: u8,
    hp: u16,
    most: u16,
    status: u32,
    evs: [u8; 6],
    name: &'static str,
    egg: bool,
    item: u16,
    fighting: u16,
}

const MON: Sample = Sample {
    species: 25,
    pid: 1,
    trainer: ME,
    level: 50,
    hp: 100,
    most: 100,
    status: 0,
    evs: [0; 6],
    name: "Pikachu",
    egg: false,
    item: 0,
    fighting: 0,
};

fn stored(mon: Sample, stats_at: usize) -> Vec<u8> {
    let key = 0x1000 + mon.pid;
    let mut pk = vec![0; 232];
    pk[..4].copy_from_slice(&key.to_le_bytes());
    pk[8..10].copy_from_slice(&mon.species.to_le_bytes());
    pk[0x0A..0x0C].copy_from_slice(&mon.item.to_le_bytes());
    pk[0x0C..0x0E].copy_from_slice(&mon.trainer.0.to_le_bytes());
    pk[0x0E..0x10].copy_from_slice(&mon.trainer.1.to_le_bytes());
    pk[0x18..0x1C].copy_from_slice(&mon.pid.to_le_bytes());
    pk[0x1E..0x24].copy_from_slice(&mon.evs);
    pk[0x77] = u8::from(mon.egg) << 6;
    for (at, unit) in (0x40..).step_by(2).zip(mon.name.encode_utf16()) {
        pk[at..at + 2].copy_from_slice(&unit.to_le_bytes());
    }
    let mut stats = [0; 28];
    stats[..4].copy_from_slice(&mon.status.to_le_bytes());
    stats[4] = mon.level;
    stats[8..10].copy_from_slice(&mon.hp.to_le_bytes());
    stats[10..12].copy_from_slice(&mon.most.to_le_bytes());
    let mut raw = pk6_encrypt(&pk).unwrap();
    raw.resize(stats_at, 0);
    raw.extend(crypt(&stats, key));
    raw
}

struct Battle {
    game: &'static Game,
    table: u32,
    setup: u32,
    ram: Ram,
    reader: Reader,
    mons: BTreeMap<char, u32>,
}

impl Battle {
    fn new((key, table): (&str, u32)) -> Self {
        let game = Game::of(key).unwrap();
        let low = game.battle.0;
        let mut battle = Self {
            game,
            table,
            setup: low + 0x7F000,
            ram: Ram(vec![
                (low, vec![0; AREA]),
                (game.party - LIST, vec![0; LIST as usize + 6 * SLOT]),
                (game.me, vec![0; 4]),
                (game.zone, vec![0; 2]),
                (TALK, vec![0; 0x4_0000]),
            ]),
            reader: Reader::default(),
            mons: BTreeMap::new(),
        };
        let setup = battle.setup;
        if game.gen == 7 {
            battle.ram.put32(table - 4, &[setup - 0x100]);
            battle.ram.put32(setup - 0x100 + 0xC, &[setup]);
        } else {
            battle.ram.put32(table - 0x7C, &[setup]);
        }
        battle.me(ME);
        battle.party(&[MON, Sample { pid: 2, ..MON }]);
        assert!(battle.reader.watch(Some(game.title), 5.0).is_some());
        battle
    }

    fn full(layout: (&str, u32)) -> Self {
        let mut battle = Self::new(layout);
        let mons = [(282, 1), (9, 2), (436, 11), (92, 12), (343, 13)];
        for (name, (species, pid)) in "abxyz".chars().zip(mons) {
            let trainer = if pid < 10 { ME } else { FOE };
            let mon = Sample {
                species,
                pid,
                trainer,
                ..MON
            };
            battle.add(name, mon);
        }
        battle
    }

    fn me(&mut self, (tid, sid): (u16, u16)) {
        let word = u32::from(tid) | u32::from(sid) << 16;
        self.ram.put32(self.game.me, &[word]);
    }

    fn party(&mut self, mons: &[Sample]) {
        self.ram.put(self.game.party, &[0; 6 * SLOT]);
        for (at, mon) in (self.game.party..).step_by(SLOT).zip(mons) {
            let raw = stored(*mon, super::decode::STATS);
            assert_eq!(raw.len(), PARTY_MON);
            self.ram.put(at, &raw);
        }
    }

    fn order(&mut self, places: [u32; 6], count: u32) {
        let at = self.game.party;
        let mut list = places.map(|i| at + SLOT as u32 * i - 0x40).to_vec();
        list.push(0x0400 | count);
        self.ram.put32(at - LIST, &list);
    }

    fn slots(&mut self, pids: [u32; 6]) {
        self.ram.put(self.game.party, &[0; 6 * SLOT]);
        for (at, pid) in (self.game.party..).step_by(SLOT).zip(pids) {
            if pid != 0 {
                let mon = Sample { pid, hp: 5, ..MON };
                self.ram.put(at, &stored(mon, super::decode::STATS));
            }
        }
    }

    fn pids(&mut self) -> Vec<u32> {
        let party = self.read(10.0).party;
        party.iter().filter_map(|mon| mon.pid).collect()
    }

    fn add(&mut self, name: char, mon: Sample) {
        let (i, low) = (self.mons.len() as u32, self.game.battle.0);
        let place = low + 0x10000 + i * SIZE;
        let holder = low + 0x40000 + i * 0x10;
        let pk = low + 0x50000 + i * SIZE;
        self.ram.put(pk, &stored(mon, super::decode::STATS));
        self.ram.put32(holder, &[0, pk]);
        let body = u32::from(mon.species) | u32::from(mon.most) << 16;
        let state = u32::from(mon.hp) | u32::from(mon.fighting) << 16;
        self.ram.put32(place, &[holder, 0, 0, body, state]);
        self.mons.insert(name, place);
    }

    fn hp(&mut self, name: char, hp: u16) {
        self.ram.put(self.mons[&name] + 0x10, &hp.to_le_bytes());
    }

    fn groups(&mut self, groups: &[&str], style: u8) {
        let mut words = vec![];
        for i in 0..4 {
            let names = groups.get(i).copied().unwrap_or_default();
            let mut row: Vec<u32> = names.chars().map(|name| self.mons[&name]).collect();
            row.resize(6, 0);
            row.push(names.len() as u32);
            words.extend(row);
        }
        self.ram.put32(self.table, &words);
        self.ram.put(self.setup, &[2, style, 0, 0]);
    }

    fn text(&mut self, at: u32, most: u16, units: &[u16]) {
        let (low, high) = (u32::from(most), units.len() as u32);
        self.ram.put32(at, &[0, at + 0x40, low | high << 16, 1]);
        let raw: Vec<u8> = units.iter().flat_map(|unit| unit.to_le_bytes()).collect();
        self.ram.put(at + 0x40, &raw);
    }

    fn say(&mut self, message: &[u16], names: [&str; 3]) {
        let (words, list, text) = (TALK + 0x2_0000, TALK + 0x2_0100, TALK + 0x2_1000);
        self.ram.put32(TALK_AT, &[self.table - 4, words, text, 0]);
        self.ram.put32(words, &[TALK + 0x2_0200, 8, list]);
        for (i, at) in (0..8).zip((TALK + 0x2_0200..).step_by(0x100)) {
            let name = names.get(i as usize).copied().unwrap_or_default();
            let name: Vec<u16> = name.encode_utf16().collect();
            self.text(at, 0x40, &name);
            self.ram.put32(list + 12 * i, &[at, 0, 0]);
        }
        self.text(text, 0x640, message);
    }

    fn read(&mut self, now: f64) -> Snapshot {
        self.reader.snapshot(&mut self.ram, now).unwrap()
    }

    fn shown(&mut self, now: f64) -> Vec<(u16, u16)> {
        let foes = self.read(now).foes.into_iter().enumerate();
        let foes: Vec<(String, Mon)> = foes.map(|(i, foe)| ((i + 1).to_string(), foe)).collect();
        let shown = visible_foes(&foes, Some(BattleKind::Trainer)).into_iter();
        shown.map(|i| (foes[i].1.species, foes[i].1.hp)).collect()
    }
}

#[test]
fn an_egg_of_the_party_is_known_as_one() {
    for layout in LAYOUTS {
        let mut battle = Battle::new(layout);
        let egg = Sample {
            pid: 2,
            egg: true,
            ..MON
        };
        battle.party(&[MON, egg]);
        let party = battle.read(10.0).party;
        let eggs: Vec<bool> = party.iter().map(|mon| mon.egg).collect();
        assert_eq!(eggs, [false, true]);
        assert_eq!(party[0].genes, party[1].genes);
    }
}

#[test]
fn the_item_follows_the_battle_then_the_team() {
    for layout in LAYOUTS {
        let names = |mons: &[Mon]| -> Vec<Value> {
            let names = mons.iter().map(|mon| crate::held::held_item(layout.0, mon));
            names
                .map(|item| item.map_or(Value::Null, |item| item["name"].clone()))
                .collect()
        };
        let none = Value::Null;
        for (fighting, name) in [
            (155, json!("Baie Oran")),
            (0, none.clone()),
            (9999, json!("Restes")),
        ] {
            let mut battle = Battle::new(layout);
            let mine = Sample { item: 234, ..MON };
            let team = [
                mine,
                Sample { pid: 2, ..mine },
                Sample {
                    pid: 3,
                    egg: true,
                    ..mine
                },
                Sample {
                    pid: 4,
                    item: 9999,
                    ..MON
                },
            ];
            battle.party(&team);
            let held = [json!("Restes"), json!("Restes"), none.clone(), none.clone()];
            assert_eq!(names(&battle.read(10.0).party), held, "{}", layout.0);
            let foe = Sample {
                species: 92,
                pid: 11,
                trainer: FOE,
                fighting,
                ..mine
            };
            battle.add('a', Sample { fighting, ..mine });
            battle.add('x', foe);
            battle.groups(&["a", "x"], 0);
            let seen = battle.read(11.0);
            assert_eq!(
                names(&seen.foes),
                std::slice::from_ref(&name),
                "{} {fighting}",
                layout.0
            );
            let held = [name, json!("Restes"), none.clone(), none.clone()];
            assert_eq!(names(&seen.party), held, "{} {fighting}", layout.0);
        }
    }
}

fn spot_event(game: &Game) -> Vec<u8> {
    let kind = if game.gen == 6 { 4 } else { 3 };
    [kind, 0x20, 0, 0, 0, 0, 0, 0, 0, game.event, 0, 0, 0x5544]
        .into_iter()
        .flat_map(u32::to_le_bytes)
        .collect()
}

#[test]
fn gen6_spot_reads_zone_and_coordinates_together() {
    for (key, zone, position) in [
        ("POKEMON Y", 0x08C6_7180, 0x08C6_7190),
        ("POKEMON OR", 0x08C6_A7B2, 0x08C6_A7C0),
    ] {
        let game = Game::of(key).unwrap();
        let mut ram = Ram(vec![
            (game.event - 0x20, spot_event(game)),
            (zone, 0x1234_u16.to_le_bytes().to_vec()),
            (game.me + 5, vec![1]),
            (
                position,
                [
                    12.5_f32.to_le_bytes(),
                    (-3.0_f32).to_le_bytes(),
                    44.0_f32.to_le_bytes(),
                ]
                .concat(),
            ),
        ]);
        let mut reader = Reader::default();
        assert!(reader.watch(Some(game.title), 5.0).is_some());
        assert_eq!(
            reader.spot(&mut ram),
            Some(Spot {
                zone: 0x1234,
                point: [12.5, -3.0, 44.0],
                is_girl: true,
            })
        );
    }
}

#[test]
fn gen6_spot_refuses_unreadable_or_invalid_coordinates() {
    let game = Game::of("POKEMON Y").unwrap();
    let mut reader = Reader::default();
    assert!(reader.watch(Some(game.title), 5.0).is_some());
    let mut ram = Ram(vec![
        (game.event - 0x20, spot_event(game)),
        (game.zone, 0x1234_u16.to_le_bytes().to_vec()),
    ]);
    assert_eq!(reader.spot(&mut ram), None);

    for bad in [f32::NAN, f32::INFINITY, 70_000.0, -70_000.0] {
        for axis in 0..3 {
            let mut point = [1.0_f32, 2.0, 3.0];
            point[axis] = bad;
            let mut ram = Ram(vec![
                (game.event - 0x20, spot_event(game)),
                (game.zone, 0x1234_u16.to_le_bytes().to_vec()),
                (
                    0x08C6_7190,
                    [
                        point[0].to_le_bytes(),
                        point[1].to_le_bytes(),
                        point[2].to_le_bytes(),
                    ]
                    .concat(),
                ),
            ]);
            assert_eq!(reader.spot(&mut ram), None);
        }
    }

    let mut ram = Ram(vec![
        (game.event - 0x20, spot_event(game)),
        (game.zone, 0x1234_u16.to_le_bytes().to_vec()),
        (
            0x08C6_7190,
            [
                69_999.0_f32.to_le_bytes(),
                2.0_f32.to_le_bytes(),
                3.0_f32.to_le_bytes(),
            ]
            .concat(),
        ),
    ]);
    assert_eq!(
        reader.spot(&mut ram),
        Some(Spot {
            zone: 0x1234,
            point: [69_999.0, 2.0, 3.0],
            is_girl: false,
        })
    );

    for zone in [0_u16, u16::MAX] {
        let mut ram = Ram(vec![
            (game.event - 0x20, spot_event(game)),
            (game.zone, zone.to_le_bytes().to_vec()),
            (
                0x08C6_7190,
                [
                    1.0_f32.to_le_bytes(),
                    2.0_f32.to_le_bytes(),
                    3.0_f32.to_le_bytes(),
                ]
                .concat(),
            ),
        ]);
        assert_eq!(reader.spot(&mut ram), None);
    }

    for offset in [0x20, 0x2C] {
        let mut event = spot_event(game);
        event[offset..offset + 4].copy_from_slice(&1_u32.to_le_bytes());
        let mut ram = Ram(vec![
            (game.event - 0x20, event),
            (game.zone, 0x1234_u16.to_le_bytes().to_vec()),
            (
                0x08C6_7190,
                [
                    1.0_f32.to_le_bytes(),
                    2.0_f32.to_le_bytes(),
                    3.0_f32.to_le_bytes(),
                ]
                .concat(),
            ),
        ]);
        assert_eq!(reader.spot(&mut ram), None);
    }
}

const POSITION: u32 = 0x08C6_7190;

fn coordinates(point: [f32; 3]) -> Vec<u8> {
    point.into_iter().flat_map(f32::to_le_bytes).collect()
}

fn walker(game: &Game) -> Ram {
    Ram(vec![
        (game.party, vec![0; 6 * SLOT]),
        (game.event - 0x20, spot_event(game)),
        (game.zone, 6_u16.to_le_bytes().to_vec()),
        (POSITION, coordinates([1.0, 2.0, 3.0])),
    ])
}

fn tick(state: &mut State, ram: &mut Ram, title: u64, now: f64) {
    let types = TypeOverrides::new();
    let settings = Settings {
        rom: Some("jeu.3ds"),
        rom_card: None,
        chart: Chart::Gen6,
        shiny_threshold: 16,
        types: &types,
        season: None,
        ratio: None,
    };
    state.ctr(ram, Some(title), &settings, &mut Here, now);
}

#[test]
fn the_state_exposes_only_the_position_of_the_last_reading() {
    let game = Game::of("POKEMON Y").unwrap();
    let folder = tempfile::tempdir().unwrap();
    let mut state = State::new(Tracker::new(folder.path()));
    let mut ram = walker(game);
    let here = Some(Spot {
        zone: 6,
        point: [1.0, 2.0, 3.0],
        is_girl: false,
    });
    assert_eq!(state.spot(10.0), None);
    tick(&mut state, &mut ram, game.title, 10.0);
    assert_eq!(state.spot(10.0), here);

    ram.put(POSITION, &coordinates([f32::NAN, 2.0, 3.0]));
    tick(&mut state, &mut ram, game.title, 10.5);
    assert_eq!(state.spot(10.5), None);

    ram.put(POSITION, &coordinates([1.0, 2.0, 3.0]));
    tick(&mut state, &mut ram, game.title, 11.0);
    assert_eq!(state.spot(11.0), here);

    let party = ram.0.remove(0);
    tick(&mut state, &mut ram, game.title, 11.5);
    assert_eq!(state.spot(11.5), None);

    ram.0.push(party);
    tick(&mut state, &mut ram, game.title, 13.0);
    assert_eq!(state.spot(13.0), here);
    ram.0.retain(|(at, _)| *at != game.party);
    tick(&mut state, &mut ram, game.title, 13.1);
    tick(&mut state, &mut ram, game.title, 13.2);
    assert_eq!(state.spot(13.2), None);
}

#[test]
fn the_state_drops_the_position_when_it_stops_following_the_game() {
    let game = Game::of("POKEMON Y").unwrap();
    let folder = tempfile::tempdir().unwrap();
    let mut state = State::new(Tracker::new(folder.path()));
    let mut ram = walker(game);
    tick(&mut state, &mut ram, game.title, 10.0);
    assert!(state.spot(10.0).is_some());
    state.forget();
    assert_eq!(state.spot(10.0), None);

    tick(&mut state, &mut ram, game.title, 12.0);
    assert!(state.spot(12.0).is_some());
    state.forget();
    tick(&mut state, &mut ram, 0, 14.0);
    assert_eq!(state.spot(14.0), None);
}

#[test]
fn a_position_that_is_no_longer_refreshed_expires() {
    let game = Game::of("POKEMON Y").unwrap();
    let folder = tempfile::tempdir().unwrap();
    let mut state = State::new(Tracker::new(folder.path()));
    let mut ram = walker(game);
    tick(&mut state, &mut ram, game.title, 10.0);
    assert!(state.spot(10.9).is_some());
    assert_eq!(state.spot(11.1), None);
}

#[test]
fn unsupported_spot_addresses_are_not_guessed() {
    for key in ["POKEMON X", "POKEMON AS", "POKEMON UM", "POKEMON M"] {
        let game = Game::of(key).unwrap();
        assert_eq!(game.position(), None, "{key}");
        let mut reader = Reader::default();
        assert!(reader.watch(Some(game.title), 5.0).is_some());
        let mut ram = Ram(vec![(game.zone, 1_u16.to_le_bytes().to_vec())]);
        assert_eq!(reader.spot(&mut ram), None, "{key}");
    }
}

fn active(mons: &[Mon]) -> Vec<bool> {
    mons.iter().map(|mon| mon.active).collect()
}

#[test]
fn the_first_foe_is_shown_and_follows_the_order() {
    for layout in LAYOUTS {
        let mut battle = Battle::full(layout);
        battle.groups(&["ab", "xyz"], 0);
        assert_eq!(battle.shown(10.0), [(436, 100)]);
        battle.hp('x', 0);
        assert_eq!(battle.shown(10.1), []);
        battle.groups(&["ab", "yxz"], 0);
        assert_eq!(battle.shown(10.2), [(92, 100)]);
    }
}

fn trainer_battle(layout: (&str, u32)) -> Battle {
    let mut battle = Battle::new(layout);
    let mons = [
        ('a', 282, 1, ME, "Machamp"),
        ('x', 701, 11, FOE, "Hawlucha"),
        ('y', 68, 12, FOE, "Machamp"),
        ('z', 343, 13, FOE, "Baltoy"),
    ];
    for (name, species, pid, trainer, nickname) in mons {
        let mon = Sample {
            species,
            pid,
            trainer,
            name: nickname,
            ..MON
        };
        battle.add(name, mon);
    }
    battle.groups(&["a", "xzy"], 0);
    battle
}

#[test]
fn the_foe_the_trainer_is_about_to_send_is_shown_until_it_arrives() {
    for layout in LAYOUTS {
        for question in [QUESTION, FRENCH_QUESTION] {
            let mut battle = trainer_battle(layout);
            battle.say(question, ["Black Belt", "Tracy", "Machamp"]);
            assert_eq!(battle.shown(10.0), [(701, 100)]);
            battle.hp('x', 0);
            battle.say(EXPERIENCE, ["Machamp", "138", "Machamp"]);
            assert_eq!(battle.shown(10.1), []);
            battle.say(question, ["Black Belt", "Tracy", "Machamp"]);
            assert_eq!(battle.shown(10.2), [(68, 100)]);
            battle.say(EXPERIENCE, ["Machamp", "138", "Baltoy"]);
            assert_eq!(battle.shown(10.3), [(68, 100)]);
            battle.groups(&["a", "yzx"], 0);
            let read = battle.read(10.4);
            assert_eq!(read.foes[0].announced, None);
            assert_eq!(battle.shown(10.4), [(68, 100)]);
            battle.hp('y', 0);
            assert_eq!(battle.shown(10.5), []);
            battle.say(question, ["Black Belt", "Tracy", "Baltoy"]);
            assert_eq!(battle.shown(10.6), [(343, 100)]);
        }
    }
}

#[test]
fn only_the_words_of_a_trainer_announce_a_foe() {
    for layout in LAYOUTS {
        let mut battle = trainer_battle(layout);
        battle.hp('x', 0);
        assert_eq!(battle.shown(10.0), []);
        battle.say(GIFT, ["Machamp", "Potion", "Machamp"]);
        assert_eq!(battle.shown(11.0), []);
        battle.say(QUESTION, ["Black Belt", "Tracy", "Hawlucha"]);
        assert_eq!(battle.shown(11.1), []);
        battle.say(QUESTION, ["Black Belt", "Tracy", "Machamp"]);
        battle.ram.put32(TALK_AT, &[0]);
        assert_eq!(battle.shown(11.2), []);
        battle.ram.put32(TALK_AT, &[battle.table - 4]);
        assert_eq!(battle.shown(12.0), [(68, 100)]);
    }
}

#[test]
fn two_waiting_foes_of_the_same_name_are_not_guessed() {
    for layout in LAYOUTS {
        let mut battle = trainer_battle(layout);
        let twin = Sample {
            species: 68,
            pid: 14,
            trainer: FOE,
            hp: 40,
            name: "Machamp",
            ..MON
        };
        battle.add('w', twin);
        battle.groups(&["a", "xyw"], 0);
        battle.hp('x', 0);
        battle.say(QUESTION, ["Black Belt", "Tracy", "Machamp"]);
        assert_eq!(battle.shown(10.0), []);
        battle.hp('y', 0);
        assert_eq!(battle.shown(10.1), [(68, 40)]);
    }
}

#[test]
fn an_announcement_changes_nothing_in_other_battles() {
    for layout in LAYOUTS {
        let mut battle = trainer_battle(layout);
        battle.hp('x', 0);
        battle.say(QUESTION, ["Black Belt", "Tracy", "Machamp"]);
        battle.groups(&["a", "xzy"], 1);
        assert_eq!(battle.shown(10.0), [(343, 100)]);
        battle.groups(&["a", "xy", "", "z"], 0);
        assert_eq!(battle.shown(10.1), [(343, 100)]);
        battle.groups(&["a", "xzy"], 0);
        battle.me(FOE);
        let read = battle.read(10.2);
        assert_eq!(read.wild, Some(true));
        assert!(read.foes.iter().all(|foe| foe.announced.is_none()));
    }
}

#[test]
fn a_damaged_announcement_is_ignored() {
    for layout in LAYOUTS {
        let mut battle = trainer_battle(layout);
        battle.hp('x', 0);
        battle.say(&[16, 9, 0x0102], ["Black Belt", "Tracy", "Machamp"]);
        assert_eq!(battle.shown(10.0), []);
        battle.say(QUESTION, ["Black Belt", "Tracy", "Machamp"]);
        for (at, word) in [(4, 0xFFFF_FFFC), (8, 0xFFFF_0640), (8, 0)] {
            battle.say(QUESTION, ["Black Belt", "Tracy", "Machamp"]);
            battle.ram.put32(TALK + 0x2_1000 + at, &[word]);
            assert_eq!(battle.shown(11.0), []);
        }
    }
}

#[test]
fn two_foes_of_the_same_species_are_told_apart() {
    for layout in LAYOUTS {
        let mut battle = Battle::full(layout);
        let twin = Sample {
            species: 436,
            pid: 14,
            trainer: FOE,
            hp: 40,
            ..MON
        };
        battle.add('w', twin);
        battle.groups(&["ab", "wx"], 0);
        assert_eq!(battle.shown(10.0), [(436, 40)]);
    }
}

#[test]
fn a_double_battle_shows_both_foes() {
    for layout in LAYOUTS {
        let mut battle = Battle::full(layout);
        battle.groups(&["ab", "xyz"], 1);
        assert_eq!(battle.shown(10.0), [(436, 100), (92, 100)]);
        battle.hp('y', 0);
        battle.groups(&["ab", "xzy"], 1);
        assert_eq!(battle.shown(10.1), [(436, 100), (343, 100)]);
    }
}

#[test]
fn a_horde_puts_every_foe_and_only_my_first_pokemon_on_the_field() {
    let mut battle = Battle::new(LAYOUTS[0]);
    for (name, pid) in "abvwxyz".chars().zip(1..) {
        let mon = Sample {
            species: 54,
            pid,
            trainer: FOE,
            ..MON
        };
        battle.add(name, mon);
    }
    battle.groups(&["ab", "vwxyz"], 4);
    let read = battle.read(10.0);
    assert_eq!(active(&read.foes), [true; 5]);
    assert_eq!(active(&read.party), [true, false]);
}

#[test]
fn a_wild_ally_called_for_help_is_on_the_field() {
    let mut battle = Battle::new(LAYOUTS[3]);
    let mons = [
        ('a', 282, 1, 100),
        ('x', 210, 11, 30),
        ('y', 210, 12, 0),
        ('z', 210, 13, 90),
    ];
    for (name, species, pid, hp) in mons {
        battle.add(
            name,
            Sample {
                species,
                pid,
                hp,
                ..MON
            },
        );
    }
    battle.groups(&["a", "xzy"], 0);
    let read = battle.read(10.0);
    assert_eq!(read.wild, Some(true));
    assert_eq!(active(&read.foes), [true, true, false]);
    battle.me((1, 1));
    let read = battle.read(10.0);
    assert_eq!(read.wild, Some(false));
    assert_eq!(active(&read.foes), [true, false, false]);
}

#[test]
fn two_enemy_trainers_each_show_their_own_foe() {
    for layout in LAYOUTS {
        let mut battle = Battle::full(layout);
        battle.groups(&["a", "xz", "b", "y"], 1);
        assert_eq!(battle.shown(10.0), [(436, 100), (92, 100)]);
    }
}

#[test]
fn the_next_battle_replaces_the_previous_foes() {
    for layout in LAYOUTS {
        let mut battle = Battle::full(layout);
        battle.groups(&["ab", "x"], 0);
        assert_eq!(battle.shown(10.0), [(436, 100)]);
        battle.groups(&["ab", "zy"], 0);
        assert_eq!(battle.shown(10.1), [(343, 100)]);
    }
}

#[test]
fn the_end_of_a_battle_clears_the_foes() {
    for layout in LAYOUTS {
        let mut battle = Battle::full(layout);
        battle.groups(&["ab", "x"], 0);
        assert_eq!(battle.shown(10.0), [(436, 100)]);
        battle.ram.put(battle.game.battle.0, &[0; AREA]);
        assert_eq!(battle.shown(10.1), []);
    }
}

#[test]
fn my_pokemon_on_the_field_is_marked() {
    for layout in LAYOUTS {
        let mut battle = Battle::full(layout);
        battle.groups(&["ba", "x"], 0);
        assert_eq!(active(&battle.read(10.0).party), [false, true]);
    }
}

#[test]
fn my_hp_stays_live_after_a_level_up_in_battle() {
    for layout in LAYOUTS {
        let mut battle = Battle::full(layout);
        let grown = Sample {
            species: 785,
            pid: 3,
            hp: 148,
            most: 175,
            ..MON
        };
        battle.add('u', grown);
        battle.groups(&["u", "x"], 0);
        battle.party(&[Sample {
            level: 49,
            hp: 172,
            most: 172,
            ..grown
        }]);
        let party = battle.read(10.0).party;
        let shown: Vec<_> = party.iter().map(|m| (m.hp, m.hp_max, m.level)).collect();
        assert_eq!(shown, [(148, Some(175), Some(50))]);
    }
}

#[test]
fn effort_values_are_read_at_their_own_place() {
    let evs = [10, 20, 30, 40, 50, 60];
    let mon = decode(&stored(Sample { evs, ..MON }, 232), 232).unwrap();
    let wanted = Spread {
        hp: 10,
        atk: 20,
        def: 30,
        spe: 40,
        spa: 50,
        spd: 60,
    };
    assert_eq!(mon.evs, Some(wanted));
    assert!(mon.fixed_hidden_power);
}

#[test]
fn the_party_follows_the_order_of_the_game() {
    for layout in LAYOUTS {
        let mut battle = Battle::new(layout);
        battle.slots([1, 2, 3, 4, 5, 6]);
        for first in 0..6 {
            let mut places = [0, 1, 2, 3, 4, 5];
            places.swap(0, first);
            battle.order(places, 6);
            assert_eq!(battle.pids(), places.map(|i| i + 1));
        }
    }
}

#[test]
fn an_empty_place_does_not_hide_the_rest_of_the_party() {
    for layout in LAYOUTS {
        let mut battle = Battle::new(layout);
        battle.slots([1, 0, 3, 4, 5, 0]);
        battle.order([2, 3, 4, 0, 5, 1], 4);
        assert_eq!(battle.pids(), [3, 4, 5, 1]);
        battle.slots([1, 2, 0, 0, 0, 6]);
        battle.order([1, 0, 5, 4, 3, 2], 3);
        assert_eq!(battle.pids(), [2, 1, 6]);
    }
}

#[test]
fn a_pokemon_beyond_the_count_is_not_in_the_party() {
    let mut battle = Battle::new(LAYOUTS[1]);
    battle.slots([1, 2, 1, 0, 0, 0]);
    battle.order([1, 0, 2, 3, 4, 5], 2);
    assert_eq!(battle.pids(), [2, 1]);
}

#[test]
fn a_damaged_order_falls_back_to_the_places() {
    let mut battle = Battle::new(LAYOUTS[1]);
    battle.slots([1, 2, 3, 0, 0, 0]);
    for (places, count) in [
        ([1, 1, 2, 3, 4, 5], 3),
        ([2, 1, 0, 3, 4, 9], 3),
        ([2, 1, 0, 3, 4, 5], 7),
    ] {
        battle.order(places, count);
        assert_eq!(battle.pids(), [1, 2, 3]);
    }
}

#[test]
fn healing_reaches_the_pokemon_after_an_empty_place() {
    let mut battle = Battle::new(LAYOUTS[1]);
    battle.slots([1, 0, 3, 0, 0, 6]);
    battle.order([2, 5, 0, 1, 3, 4], 3);
    battle.reader.heal_party(&mut battle.ram).unwrap();
    let party = battle.read(10.0).party;
    let shown: Vec<_> = party.iter().map(|mon| (mon.pid, mon.hp)).collect();
    assert_eq!(shown, [(Some(3), 100), (Some(6), 100), (Some(1), 100)]);
}

#[test]
fn the_party_status_is_a_number() {
    let names = [
        Value::Null,
        json!("par"),
        json!("slp"),
        json!("frz"),
        json!("brn"),
        json!("psn"),
    ];
    for (status, name) in (0..).zip(names) {
        let mon = decode(&stored(Sample { status, ..MON }, 232), 232).unwrap();
        let shown = serialize_mon("1", &mon, Chart::Modern, &TypeOverrides::default(), None);
        assert_eq!(shown.unwrap()["status"], name, "{status}");
    }
}

#[test]
fn a_map_is_published_whole_or_not_at_all() {
    let folder = tempfile::tempdir().unwrap();
    let maps = Maps::new(folder.path());
    let image = Image {
        width: 1,
        height: 1,
        rgba: vec![0, 0, 0, 255],
    };
    let cache = folder.path().join("map_cache");
    let file = cache.join("ctr/map_1.png");
    std::fs::write(&cache, "x").unwrap();
    assert!(maps.publish("map", &image).is_err());
    assert_eq!(std::fs::read(&cache).unwrap(), b"x");
    std::fs::remove_file(&cache).unwrap();
    std::thread::scope(|scope| {
        let writers: Vec<_> = (0..4)
            .map(|_| scope.spawn(|| maps.publish("map", &image).is_ok()))
            .collect();
        let done: Vec<bool> = writers.into_iter().map(|w| w.join().unwrap()).collect();
        assert!(done.contains(&true));
    });
    assert!(maps.publish("map", &image).is_ok());
    let drawn = std::fs::read(&file).unwrap();
    assert!(drawn.starts_with(b"\x89PNG\r\n\x1a\n") && drawn.ends_with(b"IEND\xaeB`\x82"));
    let left: Vec<_> = std::fs::read_dir(cache.join("ctr")).unwrap().collect();
    assert_eq!(left.len(), 1);
}

fn free(battle: &mut Battle) {
    let (game, kind) = (battle.game, if battle.game.gen == 6 { 4 } else { 3 });
    battle.ram.0.push((game.event - 0x20, vec![0; 0x40]));
    let words = [kind, 0x20, 0, 0, 0, 0, 0, 0, 0, game.event, 0, 0, 0x5544];
    battle.ram.put32(game.event - 0x20, &words);
}

fn wish(battle: &mut Battle, places: &[usize]) -> Wish {
    let seen = keys(&battle.read(10.0).party);
    let wanted = places.iter().map(|i| seen[*i].clone()).collect();
    Wish::new(seen, wanted).unwrap()
}

#[test]
fn only_the_list_of_places_changes() {
    for layout in LAYOUTS {
        let mut battle = Battle::new(layout);
        free(&mut battle);
        battle.slots([1, 2, 3, 4, 0, 0]);
        battle.order([2, 0, 3, 1, 4, 5], 4);
        assert_eq!(battle.pids(), [3, 1, 4, 2]);
        let party = (battle.game.party, 6 * SLOT);
        let before = battle.ram.read(&[party]);
        let wish = wish(&mut battle, &[1, 3, 0, 2]);
        assert_eq!(battle.reader.reorder(&mut battle.ram, &wish), Ok(()));
        assert_eq!(battle.pids(), [1, 2, 3, 4]);
        assert_eq!(battle.ram.read(&[party]), before);
        let again = battle.reader.reorder(&mut battle.ram, &wish);
        assert_eq!(again, Err(Refusal::Changed));
        let list = battle.ram.read(&[(battle.game.party - LIST, 28)]);
        battle.order([0, 1, 2, 3, 4, 5], 4);
        assert_eq!(battle.ram.read(&[(battle.game.party - LIST, 28)]), list);
    }
}

#[test]
fn an_unknown_state_or_list_is_left_alone() {
    for layout in LAYOUTS {
        for (by, word, reason) in [
            (0x20, 0x0880_3D00, Refusal::Busy),
            (0x2C, 1, Refusal::Busy),
            (0x30, 0, Refusal::Unknown),
            (0x24, 0, Refusal::Unknown),
            (0, 9, Refusal::Unknown),
        ] {
            let mut battle = Battle::new(layout);
            free(&mut battle);
            battle.slots([1, 2, 3, 4, 5, 6]);
            battle.order([0, 1, 2, 3, 4, 5], 6);
            let wish = wish(&mut battle, &[5, 1, 2, 3, 4, 0]);
            battle.ram.put32(battle.game.event - 0x20 + by, &[word]);
            let before = battle.ram.0.clone();
            let done = battle.reader.reorder(&mut battle.ram, &wish);
            assert_eq!(done, Err(reason));
            assert!(battle.ram.0 == before);
        }
        let mut battle = Battle::new(layout);
        free(&mut battle);
        battle.slots([1, 2, 3, 4, 5, 6]);
        battle.order([0, 1, 2, 3, 4, 5], 6);
        let wish = wish(&mut battle, &[5, 1, 2, 3, 4, 0]);
        battle.order([0, 1, 2, 3, 4, 4], 6);
        let done = battle.reader.reorder(&mut battle.ram, &wish);
        assert_eq!(done, Err(Refusal::Unknown));
    }
}

fn storage(battle: &mut Battle) {
    let (at, pages) = battle.game.boxes;
    let empty = pk6_encrypt(&[0; PK6_BOX]).unwrap();
    battle.ram.0.push((at, empty.repeat(30 * pages as usize)));
}

fn put_away(battle: &mut Battle, place: u32, mon: Sample) {
    let raw = stored(mon, PK6_BOX);
    let at = battle.game.boxes.0 + place * PK6_BOX as u32;
    battle.ram.put(at, &raw[..PK6_BOX]);
}

#[test]
fn a_wanted_pokemon_is_found_anywhere_in_the_boxes() {
    for layout in LAYOUTS {
        let mut battle = Battle::new(layout);
        let game = battle.game;
        let wanted = HashMap::from([(77, 25), (78, 4), (79, 25), (80, 25)]);
        assert_eq!(game.boxed_matches(&mut battle.ram, &wanted), None);
        storage(&mut battle);
        let found = game.boxed_matches(&mut battle.ram, &wanted);
        assert_eq!(found, Some(BTreeSet::new()));
        let last = 30 * game.boxes.1 - 1;
        let at = |pid| Sample { pid, ..MON };
        put_away(&mut battle, 3, at(5));
        put_away(&mut battle, 40, at(78));
        put_away(
            &mut battle,
            41,
            Sample {
                egg: true,
                ..at(79)
            },
        );
        put_away(&mut battle, last, at(77));
        put_away(&mut battle, 0, at(80));
        let found = game.boxed_matches(&mut battle.ram, &wanted);
        assert_eq!(found, Some(BTreeSet::from([77, 80])));
        let damaged = game.boxes.0 + 500 * PK6_BOX as u32 + 9;
        battle.ram.put(damaged, &[0xEE]);
        assert_eq!(game.boxed_matches(&mut battle.ram, &wanted), None);
    }
}

struct Here;

impl Host for Here {
    fn gen2_map(&mut self, _: &str, _: Place, _: u8) -> Result<Option<SharedBundle>, String> {
        unreachable!()
    }

    fn gen3_map(&mut self, _: &str, _: Place) -> Result<Option<SharedBundle>, String> {
        unreachable!()
    }

    fn ctr_map(
        &mut self,
        _: &'static Game,
        zone: u16,
        _: Option<u8>,
    ) -> Result<Option<SharedBundle>, String> {
        if zone == 0xFFFF {
            return Ok(None);
        }
        let bundle = json!({"displayName": "Route", "soulArea": zone});
        let bundle = bundle.as_object().unwrap().clone();
        Ok(Some(Arc::new(Mutex::new(bundle))))
    }

    fn odds(&mut self, _: &Throw) -> Result<Odds, String> {
        Ok(None)
    }

    fn log(&mut self, message: &str) {
        assert!(message.contains("[3DS]"), "{message}");
    }
}

struct Run {
    battle: Battle,
    state: State,
    now: f64,
    _folder: tempfile::TempDir,
}

impl Run {
    fn new(layout: (&str, u32)) -> Self {
        let folder = tempfile::tempdir().unwrap();
        let mut battle = Battle::new(layout);
        let wild = |pid| Sample {
            pid,
            species: 13,
            ..MON
        };
        battle.add('a', MON);
        battle.add('x', wild(77));
        battle.ram.put(battle.game.zone, &[6, 0]);
        storage(&mut battle);
        free(&mut battle);
        let mut state = State::new(Tracker::new(folder.path()));
        state.in_field = true;
        let mut run = Self {
            battle,
            state,
            now: 1000.0,
            _folder: folder,
        };
        run.plays(4);
        assert_eq!(run.met(), json!([]));
        run
    }

    fn plays(&mut self, times: usize) {
        for _ in 0..times {
            self.now += 0.5;
            let types = TypeOverrides::new();
            let settings = Settings {
                rom: Some("jeu.3ds"),
                rom_card: None,
                chart: Chart::Gen6,
                shiny_threshold: 16,
                types: &types,
                season: None,
                ratio: None,
            };
            let title = Some(self.battle.game.title);
            let ram = &mut self.battle.ram;
            self.state.ctr(ram, title, &settings, &mut Here, self.now);
        }
    }

    fn met(&mut self) -> Value {
        let ask = SoulAsk {
            active: true,
            ..SoulAsk::default()
        };
        let tracker = &mut self.state.tracker;
        let told = tracker.soul_status("jeu.3ds", "f", ask, self.now);
        told.unwrap()["encounters"].clone()
    }
}

fn row(status: &str) -> Value {
    json!([{"area": "z7", "label": "Route", "species": 13, "status": status}])
}

#[test]
fn a_capture_sent_to_the_boxes_takes_the_zone() {
    for layout in LAYOUTS {
        for already_there in [false, true] {
            let mut run = Run::new(layout);
            let wild = Sample {
                pid: 77,
                species: 13,
                ..MON
            };
            if already_there {
                put_away(&mut run.battle, 200, wild);
            }
            run.battle.groups(&["a", "x"], 0);
            run.plays(3);
            put_away(&mut run.battle, 31, wild);
            run.plays(1);
            run.battle.groups(&[], 0);
            run.plays(6);
            let wanted = if already_there {
                json!([])
            } else {
                row("alive")
            };
            assert_eq!(run.met(), wanted);
        }
    }
}

#[test]
fn a_zone_blanked_before_the_battle_is_kept() {
    for layout in LAYOUTS {
        let mut run = Run::new(layout);
        run.battle.ram.put(run.battle.game.zone, &[0xFF, 0xFF]);
        run.plays(3);
        run.battle.groups(&["a", "x"], 0);
        run.plays(3);
        let wild = Sample {
            pid: 77,
            species: 13,
            ..MON
        };
        put_away(&mut run.battle, 31, wild);
        run.plays(1);
        run.battle.groups(&[], 0);
        run.battle.ram.put(run.battle.game.zone, &[6, 0]);
        run.plays(6);
        assert_eq!(run.met(), row("alive"));
    }
}

#[test]
fn an_escape_misses_the_zone_once_the_player_walks_again() {
    for layout in LAYOUTS {
        let mut run = Run::new(layout);
        run.battle.groups(&["a", "x"], 0);
        run.plays(20);
        assert_eq!(run.met(), json!([]));
        run.battle.groups(&[], 0);
        let event = run.battle.game.event;
        run.battle.ram.put32(event, &[0x0880_3D00]);
        run.plays(40);
        assert_eq!(run.met(), json!([]));
        run.battle.ram.put32(event, &[0]);
        run.plays(11);
        assert_eq!(run.met(), json!([]));
        run.battle.ram.put32(event, &[0x0880_3D00]);
        run.plays(1);
        run.battle.ram.put32(event, &[0]);
        run.plays(11);
        assert_eq!(run.met(), json!([]));
        run.plays(4);
        assert_eq!(run.met(), row("miss"));
    }
}

#[test]
fn a_hunt_never_misses_the_zone() {
    for layout in LAYOUTS {
        let mut run = Run::new(layout);
        run.state.in_field = false;
        run.battle.groups(&["a", "x"], 0);
        run.plays(20);
        run.battle.groups(&[], 0);
        run.plays(40);
        assert_eq!(run.met(), json!([]));
        run.state.in_field = true;
        run.plays(20);
        assert_eq!(run.met(), row("miss"));
    }
}

fn ids(pids: &[u32]) -> BTreeSet<String> {
    pids.iter().map(|pid| format!("p{pid}")).collect()
}

fn hurt(pid: u32) -> Sample {
    Sample {
        pid,
        hp: 5,
        status: 1,
        ..MON
    }
}

fn team(layout: (&str, u32), mons: &[Sample]) -> Battle {
    let mut battle = Battle::new(layout);
    free(&mut battle);
    battle.party(mons);
    battle.order([0, 1, 2, 3, 4, 5], mons.len() as u32);
    battle
}

#[test]
fn a_lost_partner_faints_and_nothing_else_moves() {
    for layout in LAYOUTS {
        let mut battle = team(layout, &[1, 2, 3, 4].map(hurt));
        battle.order([2, 0, 3, 1, 4, 5], 4);
        let before = battle.ram.0.clone();
        let lost = ids(&[3, 1, 99]);
        let done = battle.reader.faint_party(&mut battle.ram, &lost);
        assert_eq!(done, Ok(ids(&[1, 3])));
        let party = battle.read(10.0).party;
        let seen: Vec<_> = party
            .iter()
            .map(|mon| (mon.pid, mon.hp, mon.status))
            .collect();
        let wanted = [(3, 0, 0), (1, 0, 0), (4, 5, 0x40), (2, 5, 0x40)];
        assert_eq!(
            seen,
            wanted.map(|(pid, hp, status)| (Some(pid), hp, status))
        );
        assert!(party
            .iter()
            .all(|mon| mon.hp_max == Some(100) && mon.level == Some(50)));
        for ((at, old), (_, new)) in before.iter().zip(&battle.ram.0) {
            for (i, _) in old.iter().zip(new).enumerate().filter(|(_, (a, b))| a != b) {
                let place = (at + i as u32 - battle.game.party) as usize;
                assert!(matches!(place / SLOT, 0 | 2));
                assert!(matches!(place % SLOT, 0x158..0x15C | 0x160..0x162));
            }
        }
        let after = battle.ram.0.clone();
        let again = battle.reader.faint_party(&mut battle.ram, &lost);
        assert_eq!(again, Ok(ids(&[])));
        assert!(battle.ram.0 == after);
        battle.reader.heal_party(&mut battle.ram).unwrap();
        assert!(battle.read(11.0).party.iter().all(|mon| mon.hp == 100));
        let healed = battle.reader.faint_party(&mut battle.ram, &lost);
        assert_eq!(healed, Ok(ids(&[1, 3])));
        assert_eq!(battle.read(12.0).party[0].hp, 0);
    }
}

#[test]
fn nobody_faints_when_the_moment_or_the_team_is_wrong() {
    let gone = |pid| Sample { hp: 0, ..hurt(pid) };
    let egg = |pid| Sample {
        egg: true,
        ..hurt(pid)
    };
    let full = [1, 2, 3, 4].map(hurt);
    type Change = fn(&mut Battle);
    let calm: Change = |_| {};
    let cases: [(&[Sample], &[u32], Change); 11] = [
        (&full, &[1, 2, 3, 4], calm),
        (&[hurt(1), gone(2), egg(3)], &[1], calm),
        (&[hurt(1)], &[1], calm),
        (&[hurt(1), hurt(2), hurt(1), hurt(3)], &[1], calm),
        (&[egg(1), hurt(2), hurt(3)], &[1], calm),
        (&full, &[9], calm),
        (&full, &[1], |battle| {
            battle.ram.put32(battle.game.event, &[0x0880_3D00])
        }),
        (&full, &[1], |battle| {
            battle.ram.put32(battle.game.event + 0xC, &[1])
        }),
        (&full, &[1], |battle| {
            battle.ram.put32(battle.game.event + 0x10, &[0])
        }),
        (&full, &[1], |battle| battle.order([0, 1, 2, 3, 4, 4], 4)),
        (&full, &[1], |battle| {
            battle.add('a', hurt(1));
            battle.add('x', hurt(12));
            battle.groups(&["a", "x"], 0);
        }),
    ];
    for layout in LAYOUTS {
        for (i, (mons, lost, change)) in cases.iter().enumerate() {
            let mut battle = team(layout, mons);
            change(&mut battle);
            let before = battle.ram.0.clone();
            let done = battle.reader.faint_party(&mut battle.ram, &ids(lost));
            assert_eq!(done, Ok(ids(&[])), "cas {i}");
            assert!(battle.ram.0 == before, "cas {i}");
        }
    }
}
