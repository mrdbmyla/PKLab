use super::decode::crypt;
use super::maps::Maps;
use super::reader::{PARTY_MON, SLOT};
use super::{decode, Game, Memory, Reader, Snapshot, Span};
use crate::engine::{serialize_mon, Chart, TypeOverrides};
use crate::live::visible_foes;
use crate::mon::{Mon, Spread};
use crate::tracker::BattleKind;
use pklab_rom::ctr::image::Image;
use pklab_save::pk::pk6_encrypt;
use serde_json::{json, Value};
use std::collections::BTreeMap;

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
};

fn stored(mon: Sample, stats_at: usize) -> Vec<u8> {
    let key = 0x1000 + mon.pid;
    let mut pk = vec![0; 232];
    pk[..4].copy_from_slice(&key.to_le_bytes());
    pk[8..10].copy_from_slice(&mon.species.to_le_bytes());
    pk[0x0C..0x0E].copy_from_slice(&mon.trainer.0.to_le_bytes());
    pk[0x0E..0x10].copy_from_slice(&mon.trainer.1.to_le_bytes());
    pk[0x18..0x1C].copy_from_slice(&mon.pid.to_le_bytes());
    pk[0x1E..0x24].copy_from_slice(&mon.evs);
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
                (game.party, vec![0; 6 * SLOT]),
                (game.me, vec![0; 4]),
                (game.zone, vec![0; 2]),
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

    fn add(&mut self, name: char, mon: Sample) {
        let (i, low) = (self.mons.len() as u32, self.game.battle.0);
        let place = low + 0x10000 + i * SIZE;
        let holder = low + 0x40000 + i * 0x10;
        let pk = low + 0x50000 + i * SIZE;
        self.ram.put(pk, &stored(mon, super::decode::STATS));
        self.ram.put32(holder, &[0, pk]);
        let body = u32::from(mon.species) | u32::from(mon.most) << 16;
        self.ram
            .put32(place, &[holder, 0, 0, body, u32::from(mon.hp)]);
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
