use pklab_coop::door::{door, Bridge, Machine, Ram};
use pklab_coop::live_save::{open, Live, Region, Seal};
use pklab_live::nds::{BASE, SIZE};
use pklab_net::trade_any::{Edit, LiveSave};
use pklab_save::gen3::{checksum, section_size, Gen3, SIGNATURE};
use proptest::prelude::*;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

const LONG: Duration = Duration::from_secs(20);

fn hex(data: &[u8]) -> String {
    data.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn unhex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&text[at..at + 2], 16).unwrap())
        .collect()
}

fn sha(data: &[u8]) -> String {
    hex(&Sha256::digest(data))
}

#[derive(Default)]
struct Memory {
    cells: HashMap<u32, u8>,
    layout: Option<String>,
    writes_left: Option<usize>,
    stuck: bool,
    in_battle: bool,
}

impl Memory {
    fn poke(&mut self, at: u32, data: &[u8]) {
        self.cells.extend((at..).zip(data.iter().copied()));
    }

    fn peek(&self, at: u32, len: usize) -> Vec<u8> {
        (at..)
            .take(len)
            .map(|at| self.cells.get(&at).copied().unwrap_or(0))
            .collect()
    }
}

impl Machine for Memory {
    fn read(&mut self, at: u32, len: usize) -> Option<Vec<u8>> {
        Some(self.peek(at, len))
    }

    fn write(&mut self, at: u32, data: &[u8]) -> bool {
        match self.writes_left {
            Some(0) => {
                if !self.stuck {
                    self.writes_left = None;
                }
                self.poke(at, &data[..1]);
                return false;
            }
            Some(left) => self.writes_left = Some(left - 1),
            None => {}
        }
        self.poke(at, data);
        true
    }

    fn layout(&mut self) -> Option<String> {
        self.layout.clone()
    }

    fn in_battle(&mut self) -> bool {
        self.in_battle
    }
}

fn serve<T: Send>(
    memory: &mut dyn Machine,
    act: impl FnOnce(&pklab_coop::door::Door) -> T + Send,
) -> T {
    let (door, desk) = door(LONG);
    let done = AtomicBool::new(false);
    std::thread::scope(|scope| {
        let caller = scope.spawn(|| {
            let found = act(&door);
            done.store(true, Ordering::Release);
            found
        });
        while !done.load(Ordering::Acquire) && !caller.is_finished() {
            desk.serve(memory);
            std::thread::yield_now();
        }
        caller.join().unwrap()
    })
}

fn regions_of(case: &Value) -> Vec<Region> {
    let regions = case["regions"].as_array().unwrap().iter();
    regions
        .map(|region| Region {
            offset: region[0].as_u64().unwrap() as usize,
            len: region[1].as_u64().unwrap() as usize,
            at: region[2].as_u64().unwrap() as u32,
        })
        .collect()
}

fn text(value: &Value) -> &str {
    value.as_str().unwrap()
}

#[test]
fn trades_in_memory_like_python() {
    let cases: Vec<Value> = serde_json::from_str(include_str!("golden/coop_trade.json")).unwrap();
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../_3dstest");
    let (mut played, mut other_slot) = (0, 0);
    for case in &cases {
        let disk = std::fs::read(folder.join(text(&case["file"]))).unwrap_or_default();
        if sha(&disk) != text(&case["sha"]) {
            println!("sauté, sauvegarde absente : {}", case["file"]);
            continue;
        }
        played += 1;
        let game = text(&case["game"]);
        let party = case["party"].as_u64().map(|party| party as u32);
        let mut memory = Memory {
            layout: case["layout"].as_str().map(String::from),
            ..Memory::default()
        };
        if case["unsupported"] == true {
            let found = serve(&mut memory, |door| open(door, game, Some(BASE), &disk));
            assert!(found.unwrap().is_none());
            continue;
        }
        let regions = regions_of(case);
        for region in &regions {
            memory.poke(region.at, &disk[region.offset..region.offset + region.len]);
        }
        for poke in case["pokes"].as_array().unwrap() {
            memory.poke(
                poke[0].as_u64().unwrap() as u32,
                &[poke[1].as_u64().unwrap() as u8],
            );
        }
        let found = serve(&mut memory, |door| {
            let live = open(door, game, party, &disk).map_err(|error| error.to_string())?;
            let before = live.as_ref().unwrap().snapshot().unwrap();
            Ok::<_, String>((live.unwrap(), before))
        });
        let (live, before) = match found {
            Ok(found) => found,
            Err(reason) => {
                assert_eq!(case["refused"], reason);
                continue;
            }
        };
        assert_eq!(case["refused"], Value::Null);
        if case["right_slot"] == false {
            other_slot += 1;
            let slot = |raw: &[u8]| Gen3::new(&raw[..0x20000]).unwrap().0.slot;
            assert_eq!(slot(&before), slot(&disk));
            assert_ne!(sha(&before), text(&case["snapshot"]));
        } else {
            assert_eq!(sha(&before), text(&case["snapshot"]), "{game}");
        }
        let mut after = before.clone();
        for edit in case["edits"].as_array().unwrap() {
            after[edit[0].as_u64().unwrap() as usize] = edit[1].as_u64().unwrap() as u8;
        }
        let changes = live.changes(&before, &after).unwrap();
        let wanted: Vec<Edit> = case["changes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|change| {
                let at = change[0].as_u64().unwrap();
                (at, unhex(text(&change[1])), unhex(text(&change[2])))
            })
            .collect();
        assert_eq!(changes, wanted);
        if let Some(moved) = case["moved"].as_array() {
            memory.poke(
                moved[0].as_u64().unwrap() as u32,
                &[moved[1].as_u64().unwrap() as u8],
            );
        }
        memory.writes_left = case["broken_write"].as_u64().map(|left| left as usize);
        let outcome = apply(&mut memory, &disk, &regions, &changes);
        let wanted = case["outcome"].as_str().map(|_| "coop_trade_changed");
        assert_eq!(outcome.as_deref(), wanted, "{game}");
        let left: Vec<u8> = regions
            .iter()
            .flat_map(|region| memory.peek(region.at, region.len))
            .collect();
        assert_eq!(sha(&left), text(&case["memory"]), "{game}");
    }
    println!(
        "{played} cas rejoués sur {}, {other_slot} où Python lit l'autre emplacement 3G",
        cases.len()
    );
}

fn apply(
    memory: &mut dyn Machine,
    disk: &[u8],
    regions: &[Region],
    changes: &[Edit],
) -> Option<String> {
    serve(memory, |door| {
        let live = Live::new(door.clone(), disk, regions.to_vec(), Seal::None);
        live.apply(changes).err().map(|error| error.to_string())
    })
}

const FOUR: Region = Region {
    offset: 0,
    len: 4,
    at: 0,
};

fn edits() -> Vec<Edit> {
    vec![
        (0, b"ab".to_vec(), b"AB".to_vec()),
        (2, b"cd".to_vec(), b"CD".to_vec()),
    ]
}

fn small() -> Memory {
    let mut memory = Memory::default();
    memory.poke(0, b"abcd");
    memory
}

#[test]
fn a_failure_after_any_write_restores_every_region() {
    for failing in 0..2 {
        let mut memory = small();
        memory.writes_left = Some(failing);
        let outcome = apply(&mut memory, b"abcd", &[FOUR], &edits());
        assert_eq!(outcome.as_deref(), Some("coop_trade_changed"));
        assert_eq!(memory.peek(0, 4), b"abcd");
    }
    let mut memory = small();
    assert_eq!(apply(&mut memory, b"abcd", &[FOUR], &edits()), None);
    assert_eq!(memory.peek(0, 4), b"ABCD");
}

#[test]
fn a_rollback_that_fails_is_said() {
    let mut memory = small();
    (memory.writes_left, memory.stuck) = (Some(1), true);
    let outcome = apply(&mut memory, b"abcd", &[FOUR], &edits());
    assert_eq!(outcome.as_deref(), Some("coop_trade_rollback_failed"));
}

#[test]
fn a_second_refused_swap_restores_the_first_through_the_bridge() {
    let mut cells = b"abcd".to_vec();
    let mut failed = false;
    let mut call = |request: &str| -> Option<String> {
        let parts: Vec<&str> = request.split(':').collect();
        let at = usize::from_str_radix(parts[1], 16).unwrap();
        if parts[0] == "peek" {
            let len = usize::from_str_radix(parts[2], 16).unwrap();
            return Some(hex(&cells[at..at + len]));
        }
        if at == 2 && !failed {
            failed = true;
            return None;
        }
        let (old, new) = (unhex(parts[2]), unhex(parts[3]));
        assert_eq!(cells[at..at + old.len()], old);
        cells[at..at + new.len()].copy_from_slice(&new);
        Some(String::new())
    };
    let outcome = apply(&mut Bridge(&mut call), b"abcd", &[FOUR], &edits());
    assert_eq!(outcome.as_deref(), Some("coop_trade_changed"));
    assert_eq!(cells, b"abcd");
    assert!(failed);
}

#[test]
fn bad_changes_write_nothing() {
    let edit = |at: u64, old: &[u8], new: &[u8]| (at, old.to_vec(), new.to_vec());
    let bad: [&[Edit]; 7] = [
        &[edit(0, b"ab", b"A")],
        &[edit(0, b"", b"")],
        &[edit(3, b"d\0", b"DE")],
        &[edit(9, b"a", b"b")],
        &[edit(u64::MAX, b"a", b"b")],
        &[edit(0, b"xb", b"AB")],
        &[edit(0, b"abc", b"ABC"), edit(2, b"cd", b"CD")],
    ];
    for changes in bad {
        let mut memory = small();
        let outcome = apply(&mut memory, b"abcd", &[FOUR], changes);
        assert_eq!(outcome.as_deref(), Some("coop_trade_changed"));
        assert_eq!(memory.peek(0, 4), b"abcd");
    }
    let mut memory = small();
    memory.in_battle = true;
    let outcome = apply(&mut memory, b"abcd", &[FOUR], &edits());
    assert_eq!(outcome.as_deref(), Some("coop_trade_live_field"));
    assert_eq!(memory.peek(0, 4), b"abcd");
}

#[test]
fn a_job_given_up_by_its_caller_is_never_run() {
    let (door, desk) = door(Duration::from_millis(5));
    let mut memory = small();
    assert_eq!(door.run(|machine| machine.write(0, b"X")), None);
    desk.serve(&mut memory);
    assert_eq!(memory.peek(0, 4), b"abcd");
    drop(desk);
    assert_eq!(door.run(|machine| machine.write(0, b"X")), None);
}

#[test]
fn main_ram_stays_inside_its_bounds() {
    let mut cells = vec![0u8; SIZE];
    let mut ram = Ram {
        ram: &mut cells,
        in_battle: false,
    };
    assert!(ram.write(BASE + SIZE as u32 - 1, b"a"));
    for at in [0, BASE - 1, BASE + SIZE as u32 - 1, u32::MAX] {
        assert!(!ram.write(at, b"ab"));
        assert_eq!(ram.read(at, 2), None);
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]
    #[test]
    fn hostile_layouts_and_saves_never_panic(
        layout in "([0-9a-f]{1,8},){0,5}[0-9a-f]{0,8}|.{0,12}",
        game in prop::sample::select(vec!["GOLD", "EMERALD", "FIRERED", "POKEMON PL", "POKEMON SS", "POKEMON W", "POKEMON W2", "?"]),
        party in prop::option::of(any::<u32>()),
        len in prop::sample::select(vec![0usize, 0x7FFF, 0x8000, 0x8040, 0x20000, 0x20010, 0x80000]),
        fill in any::<u8>(),
        edits in prop::collection::vec((any::<u64>(), prop::collection::vec(any::<u8>(), 0..5), prop::collection::vec(any::<u8>(), 0..5)), 0..4),
    ) {
        let disk = vec![fill; len];
        let mut memory = Memory { layout: Some(layout), ..Memory::default() };
        serve(&mut memory, |door| {
            if let Ok(Some(live)) = open(door, game, party, &disk) {
                let _ = live.snapshot();
                let _ = live.apply(&edits);
                let _ = live.changes(&disk, &[]);
            }
        });
    }
}

fn two_slots(counters: [u32; 2]) -> Vec<u8> {
    let mut raw = vec![0xFF; 0x20000];
    for (slot, counter) in counters.into_iter().enumerate() {
        for id in 0..14 {
            let at = slot * 0xE000 + id * 0x1000;
            let sector = &mut raw[at..at + 0x1000];
            sector.fill(0);
            if id == 0 {
                sector[0xAC] = 1;
            }
            if id == 1 {
                sector[0x290] = slot as u8 + 1;
            }
            let sum = checksum(&sector[..section_size(id)]);
            sector[0xFF4..0xFF6].copy_from_slice(&(id as u16).to_le_bytes());
            sector[0xFF6..0xFF8].copy_from_slice(&sum.to_le_bytes());
            sector[0xFF8..0xFFC].copy_from_slice(&SIGNATURE.to_le_bytes());
            sector[0xFFC..].copy_from_slice(&counter.to_le_bytes());
        }
    }
    raw
}

#[test]
fn a_gen3_snapshot_keeps_the_slot_the_game_plays() {
    for counters in [[1, 2], [2, 1], [u32::MAX, 0], [0, u32::MAX]] {
        let disk = two_slots(counters);
        let (played, _) = Gen3::new(&disk).unwrap();
        let mut memory = Memory {
            layout: Some("2026000,2024000,2020000,2020300,38".into()),
            ..Memory::default()
        };
        memory.poke(0x0202_4000, played.section(0));
        memory.poke(0x0202_6000, played.section(1));
        memory.poke(0x0202_4012, &[42]);
        memory.poke(0x0202_6290, &[99]);
        let shot = serve(&mut memory, |door| {
            let live = open(door, "FIRERED", None, &disk).unwrap().unwrap();
            live.snapshot().unwrap()
        });
        let (found, problems) = Gen3::new(&shot).unwrap();
        assert_eq!(
            (found.slot, problems),
            (played.slot, vec![]),
            "{counters:?}"
        );
        assert_eq!((found.section(0)[0x12], found.trainer().money), (42, 99));
    }
}

#[test]
fn ruby_is_not_read_as_emerald() {
    let mut disk = two_slots([1, 2]);
    for slot in 0..2 {
        let at = slot * 0xE000;
        disk[at + 0xAC] = 0;
        disk[at + 0xFF6..at + 0xFF8].fill(0);
    }
    let mut memory = Memory {
        layout: Some("2025734,2024ea4,3004370,3004360,238".into()),
        ..Memory::default()
    };
    memory.poke(0x0202_5734, &[7; 0x700]);
    let shot = serve(&mut memory, |door| {
        let live = open(door, "RUBY", None, &disk).unwrap().unwrap();
        live.snapshot().unwrap()
    });
    assert!(!Gen3::new(&shot).unwrap().0.is_emerald());
}
