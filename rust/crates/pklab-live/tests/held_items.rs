use pklab_live::console::Console;
use pklab_live::engine::{Chart, TypeOverrides};
use pklab_live::live::{Host, Odds, Place, Settings, State, Throw};
use pklab_live::maps::SharedBundle;
use pklab_live::tracker::Tracker;
use pklab_live::{gen2, gen3};
use serde_json::{json, Value};
use std::collections::BTreeMap;

#[derive(Default)]
struct Fake {
    cells: BTreeMap<u32, u8>,
    title: (usize, &'static [u8]),
}

impl Console for Fake {
    fn frame_count(&self) -> u32 {
        0
    }

    fn read(&mut self, address: u32, out: &mut [u8]) {
        for (at, byte) in (address..).zip(out) {
            *byte = self.cells.get(&at).copied().unwrap_or_default();
        }
    }

    fn write(&mut self, address: u32, data: &[u8]) {
        self.cells.extend((address..).zip(data.iter().copied()));
    }

    fn read_rom(&mut self, offset: usize, out: &mut [u8]) {
        let (start, title) = self.title;
        for (at, byte) in (offset..).zip(out) {
            let found = at.checked_sub(start).and_then(|at| title.get(at));
            *byte = found.copied().unwrap_or_default();
        }
    }

    fn write_rom(&mut self, _: usize, _: &[u8]) {}
}

struct Nowhere;

impl Host for Nowhere {
    fn gen2_map(&mut self, _: &str, _: Place, _: u8) -> Result<Option<SharedBundle>, String> {
        Ok(None)
    }

    fn gen3_map(&mut self, _: &str, _: Place) -> Result<Option<SharedBundle>, String> {
        Ok(None)
    }

    fn odds(&mut self, _: &Throw) -> Result<Odds, String> {
        Ok(None)
    }

    fn log(&mut self, message: &str) {
        panic!("{message}");
    }
}

fn shown(read: impl FnOnce(&mut State, &Settings)) -> [Vec<Value>; 2] {
    let folder = tempfile::tempdir().unwrap();
    let mut state = State::new(Tracker::new(folder.path()));
    let types = TypeOverrides::new();
    let settings = Settings {
        rom: None,
        rom_card: None,
        chart: Chart::Classic,
        shiny_threshold: 8,
        types: &types,
        season: None,
        ratio: None,
    };
    read(&mut state, &settings);
    let page: Value = serde_json::from_slice(state.output().unwrap()).unwrap();
    ["playerMons", "mons"].map(|side| {
        let rows = page[side].as_array().unwrap().iter();
        rows.map(|row| {
            row.get("item")
                .map_or(Value::Null, |item| item["name"].clone())
        })
        .collect()
    })
}

struct Layout {
    title: &'static [u8],
    party: u32,
    foes: u32,
    slot: u32,
    foe: u32,
    mode: u32,
    fighter: u32,
}

const CRYSTAL: Layout = Layout {
    title: b"PM_CRYSTAL",
    party: 0xDCD7,
    foes: 0xD280,
    slot: 0xC663,
    foe: 0xD206,
    mode: 0xD22D,
    fighter: 0xC62C,
};
const GOLD: Layout = Layout {
    title: b"POKEMON_GLD",
    party: 0xDA22,
    foes: 0xDD55,
    slot: 0xCB41,
    foe: 0xD0EF,
    mode: 0xD116,
    fighter: 0xCB0C,
};
const TWO: [&Layout; 2] = [&CRYSTAL, &GOLD];
const EGG: u8 = 0xFD;

fn team2(console: &mut Fake, at: u32, mons: &[(u8, u8, bool)]) {
    console.write(at, &[mons.len() as u8]);
    for (slot, (species, item, is_egg)) in (0..).zip(mons) {
        let mon = at + 8 + slot * 48;
        console.write(at + 1 + slot, &[if *is_egg { EGG } else { *species }, 0xFF]);
        console.write(mon, &[*species, *item, 33]);
        console.write(mon + 21, &[0x12, 0x34]);
        console.write(mon + 31, &[20, 0, 0, 0, 30, 0, 40]);
    }
}

fn fighter2(console: &mut Fake, at: u32, species: u8, item: u8) {
    let raw = [
        species, item, 33, 0, 0, 0, 0x12, 0x34, 9, 0, 0, 0, 70, 20, 0, 0, 0, 30, 0, 40,
    ];
    console.write(at, &raw);
}

fn seen2(console: &mut Fake) -> [Vec<Value>; 2] {
    let snapshot = gen2::Reader::default().snapshot(console);
    shown(|state, settings| state.gen2(&snapshot, settings, &mut Nowhere, 1.0))
}

fn gen2_team(layout: &Layout) -> Fake {
    let mut console = Fake {
        title: (0x134, layout.title),
        ..Fake::default()
    };
    let team = [
        (25, 146, false),
        (4, 0, false),
        (7, 6, false),
        (1, 146, true),
    ];
    team2(&mut console, layout.party, &team);
    console
}

#[test]
fn gen2_shows_the_items_of_the_team() {
    for layout in TWO {
        let [mine, foes] = seen2(&mut gen2_team(layout));
        assert_eq!(
            mine,
            [json!("Restes"), Value::Null, Value::Null, Value::Null]
        );
        assert!(foes.is_empty());
    }
}

#[test]
fn gen2_follows_the_item_during_the_battle() {
    for layout in TWO {
        for (held, name) in [(146, json!("Restes")), (0, Value::Null), (6, Value::Null)] {
            let mut console = gen2_team(layout);
            console.write(layout.mode, &[2]);
            team2(&mut console, layout.foes, &[(16, 3, false), (19, 3, false)]);
            console.write(layout.slot, &[1]);
            fighter2(&mut console, layout.foe, 19, held);
            fighter2(&mut console, layout.fighter, 25, held);
            let [mine, foes] = seen2(&mut console);
            assert_eq!(mine[0], name, "{held}");
            assert_eq!(foes, [name], "{held}");
        }
    }
}

#[test]
fn gen3_keeps_the_item_of_a_fainted_pokemon() {
    let mut console = gen3_team();
    mon3(&mut console, FOES, 2400, 200, false);
    fighter3(&mut console, 0, 24, 0);
    console.write(FIGHTERS + 0x28, &[0, 0]);
    let [mine, _] = seen3(&mut console);
    assert_eq!(mine[0], "Restes");
}

const PARTY: u32 = 0x0202_44EC;
const FOES: u32 = 0x0202_4744;
const FIGHTERS: u32 = 0x0202_4084;

fn mon3(console: &mut Fake, at: u32, pid: u32, item: u16, is_egg: bool) {
    assert_eq!(pid % 24, 0);
    let mut words = [0_u16; 24];
    (words[0], words[1], words[6]) = (25, item, 33);
    words[21] = u16::from(is_egg) << 14;
    let sum = words
        .iter()
        .fold(0_u16, |sum, word| sum.wrapping_add(*word));
    console.write(at, &pid.to_le_bytes());
    console.write(at + 4, &pid.to_le_bytes());
    console.write(at + 0x1C, &sum.to_le_bytes());
    for (at, word) in (at + 0x20..).step_by(2).zip(words) {
        console.write(at, &word.to_le_bytes());
    }
    console.write(at + 0x54, &[20, 0, 30, 0, 40, 0]);
}

fn fighter3(console: &mut Fake, slot: u32, pid: u32, item: u16) {
    let at = FIGHTERS + slot * 0x58;
    console.write(at, &[25, 0]);
    console.write(at + 0x18, &[6; 8]);
    console.write(at + 0x28, &[20, 0, 0, 0, 40, 0]);
    console.write(at + 0x2E, &item.to_le_bytes());
    console.write(at + 0x48, &pid.to_le_bytes());
}

fn seen3(console: &mut Fake) -> [Vec<Value>; 2] {
    let snapshot = gen3::Reader::default().snapshot(console, 1.0);
    shown(|state, settings| state.gen3(&snapshot, settings, &mut Nowhere, 1.0))
}

fn gen3_team() -> Fake {
    let mut console = Fake {
        title: (0xAC, b"BPEF"),
        ..Fake::default()
    };
    for (slot, item, is_egg) in [
        (0, 200, false),
        (1, 0, false),
        (2, 271, false),
        (3, 9999, false),
        (4, 200, true),
    ] {
        mon3(
            &mut console,
            PARTY + slot * 100,
            24 * (slot + 1),
            item,
            is_egg,
        );
    }
    console
}

#[test]
fn gen3_shows_the_items_of_the_team() {
    let [mine, foes] = seen3(&mut gen3_team());
    let none = Value::Null;
    assert_eq!(
        mine,
        [
            json!("Restes"),
            none.clone(),
            none.clone(),
            none.clone(),
            none
        ]
    );
    assert!(foes.is_empty());
}

#[test]
fn gen3_follows_the_item_during_the_battle() {
    for (held, name) in [
        (Some(139), json!("Baie Oran")),
        (Some(0), Value::Null),
        (Some(9999), json!("Restes")),
        (None, json!("Restes")),
    ] {
        let mut console = gen3_team();
        mon3(&mut console, FOES, 2400, 200, false);
        if let Some(held) = held {
            fighter3(&mut console, 0, 24, held);
            fighter3(&mut console, 1, 2400, held);
        }
        let [mine, foes] = seen3(&mut console);
        assert_eq!(mine[0], name, "{held:?}");
        assert_eq!(foes, [name], "{held:?}");
    }
}
