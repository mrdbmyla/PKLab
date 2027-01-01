use pklab_live::console::Console;
use pklab_live::engine::{hidden_power, serialize_mon, Chart, TypeOverrides};
use pklab_live::mon::{Genes, Mon, Spread};
use pklab_live::tracker::{Seen, Tracker};
use pklab_live::{gen2, gen3};
use serde_json::{json, Value};
use std::path::PathBuf;

const IN_BATTLE: &str = "combat";

struct Fake {
    work: Vec<u8>,
    fast: Vec<u8>,
    low: Vec<u8>,
    rom: Vec<u8>,
    fast_reads: usize,
}

impl Fake {
    fn new(title_at: usize, title: &[u8]) -> Self {
        let mut rom = vec![0; 0x400];
        rom[title_at..title_at + title.len()].copy_from_slice(title);
        Self {
            work: vec![0; 0x40000],
            fast: vec![0; 0x8000],
            low: vec![0; 0x2000],
            rom,
            fast_reads: 0,
        }
    }

    fn cell(&mut self, address: u32) -> Option<&mut u8> {
        let at = (address & 0x00FF_FFFF) as usize;
        match address >> 24 {
            2 => self.work.get_mut(at),
            3 => self.fast.get_mut(at),
            0 => self.low.get_mut(at.checked_sub(0xC000)?),
            _ => None,
        }
    }

    fn set32(&mut self, address: u32, value: u32) {
        self.write(address, &value.to_le_bytes());
    }
}

impl Console for Fake {
    fn frame_count(&self) -> u32 {
        0
    }

    fn read(&mut self, address: u32, out: &mut [u8]) {
        self.fast_reads += usize::from(address >> 24 == 3);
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

    fn write_rom(&mut self, _: usize, _: &[u8]) {}
}

fn emerald() -> Fake {
    Fake::new(0xAC, b"BPEF")
}

fn crystal() -> Fake {
    Fake::new(0x134, b"PM_CRYSTAL")
}

#[test]
fn failed_bag_scan_is_not_repeated_every_snapshot() {
    const WHOLE_SCAN: usize = 0x2000;
    let mut console = Fake::new(0xAC, b"BPRF");
    console.set32(0x0300_5308, 0x0202_6000);
    console.write(0x0202_6000, &[5, 0, 5, 0]);
    console.write(0x0202_6000 + 0x310, &[13, 0, 0, 0]);
    let mut reader = gen3::Reader::default();
    let mut scans = |now: f64| {
        console.fast_reads = 0;
        assert!(reader.snapshot(&mut console, now).bag.is_none());
        console.fast_reads >= WHOLE_SCAN
    };
    assert!(scans(100.0));
    assert!(!scans(100.25));
    assert!(!scans(102.9));
    assert!(scans(103.0));
}

#[test]
fn gen3_peek_and_swap_are_bounded() {
    let (mut console, mut reader) = (emerald(), gen3::Reader::default());
    let mut ask = |text: &str| reader.request(&mut console, text, 0.0);
    assert_eq!(ask("peek:203fff8:8"), Ok("00".repeat(8)));
    assert_eq!(ask("peek:3007ff8:8"), Ok("00".repeat(8)));
    assert!(ask("peek:2000000:1000").is_ok());
    for outside in [
        "peek:203fff8:9",
        "peek:3007ff8:9",
        "peek:2000000:1001",
        "peek:8000000:4",
        "peek:1ffffff:4",
        "peek:ffffffff:4",
        "peek:2000000:0",
        "swap:203ffff:0000:1234",
        "swap:8000000:00:12",
        "swap:2000000:000:123",
    ] {
        assert!(ask(outside).is_err(), "{outside}");
    }
    assert!(ask("swap:2000000:00:12").is_ok());
    assert!(ask("swap:2000000:00:12").is_err());
    assert_eq!(console.work[0], 0x12);
}

#[test]
fn gen3_heal_and_trade_refuse_unknown_battle_state() {
    let (mut console, mut reader) = (emerald(), gen3::Reader::default());
    let refusal = |answer: Result<String, String>| answer.unwrap_err();
    let layout = refusal(reader.request(&mut console, "livelayout", 0.0));
    assert!(layout.contains(IN_BATTLE), "{layout}");
    let heal = refusal(reader.request(&mut console, "heal", 0.0));
    assert!(!heal.contains(IN_BATTLE), "{heal}");
    assert!(reader
        .request(&mut console, "swap:2000000:00:12", 0.0)
        .is_ok());

    const MAIN: u32 = 0x0300_1000;
    console.set32(MAIN + 4, 0x0800_2345);
    console.write(MAIN + 0x439, &[2]);
    for frame in 1..=600 {
        console.set32(MAIN + 0x24, frame);
        reader.frame(&mut console, f64::from(frame) / 60.0);
    }
    for text in ["heal", "swap:2000000:12:34", "livelayout"] {
        let answer = refusal(reader.request(&mut console, text, 11.0));
        assert!(answer.contains(IN_BATTLE), "{text}: {answer}");
    }

    let (mut console, mut reader) = (crystal(), gen2::Reader::default());
    assert!(reader.request(&mut console, "swap:c100:00:12").is_ok());
    console.write(0xD22D, &[1]);
    let answer = refusal(reader.request(&mut console, "swap:c100:12:34"));
    assert!(answer.contains(IN_BATTLE), "{answer}");
}

#[test]
fn snapshots_are_scheduled_by_frames_and_capped_per_second() {
    let (mut old, mut new) = (gen2::Reader::default(), gen3::Reader::default());
    let (mut crystal, mut emerald) = (crystal(), emerald());
    let mut shown = |now: f64| {
        [
            old.frame(&mut crystal, now).is_some(),
            new.frame(&mut emerald, now).is_some(),
        ]
    };
    for frame in 1..=120 {
        let due = frame % 15 == 0;
        assert_eq!(shown(f64::from(frame) / 60.0), [due; 2], "{frame}");
    }
    let mut count = [0; 2];
    for frame in 0..3000 {
        for (count, shown) in count
            .iter_mut()
            .zip(shown(10.0 + f64::from(frame) / 3000.0))
        {
            *count += u32::from(shown);
        }
    }
    assert_eq!(count, [8; 2]);
}

fn ivs(hp: u8, atk: u8, def: u8, spa: u8, spd: u8, spe: u8) -> Option<Genes> {
    Some(Genes::Ivs(Spread {
        hp,
        atk,
        def,
        spa,
        spd,
        spe,
    }))
}

fn dvs(atk: u8, def: u8, spe: u8, spc: u8) -> Option<Genes> {
    Some(Genes::Dvs(Spread {
        hp: 0,
        atk,
        def,
        spa: spc,
        spd: spc,
        spe,
    }))
}

#[test]
fn hidden_power_examples() {
    let modern = |genes| hidden_power(genes, false);
    let best = ivs(31, 31, 31, 31, 31, 31);
    assert_eq!(modern(best), Some(("Tenebres", 70)));
    assert_eq!(modern(ivs(0, 0, 0, 0, 0, 0)), Some(("Combat", 30)));
    assert_eq!(modern(ivs(1, 0, 0, 1, 0, 1)).unwrap().0, "Insecte");
    assert_eq!(modern(ivs(0, 2, 0, 0, 0, 0)).unwrap().1, 31);
    assert_eq!(hidden_power(best, true), Some(("Tenebres", 60)));
    assert_eq!(modern(dvs(15, 15, 15, 15)), Some(("Tenebres", 70)));
    assert_eq!(modern(dvs(0, 0, 0, 0)), Some(("Combat", 31)));
    assert_eq!(modern(dvs(2, 1, 0, 0)).unwrap().0, "Eau");
    for atk in [2, 3, 6, 7, 10, 11, 14, 15] {
        let kind = modern(dvs(atk, 10, 10, 10)).unwrap().0;
        assert!(["Plante", "Dragon"].contains(&kind), "{atk} {kind}");
    }
    assert_eq!(modern(dvs(8, 0, 0, 3)).unwrap().1, (5 + 3) / 2 + 31);
    assert_eq!(modern(None), None);
    assert_eq!(modern(ivs(32, 0, 0, 0, 0, 0)), None);
    assert_eq!(modern(dvs(16, 0, 0, 0)), None);
}

fn shown(mon: &Mon) -> Value {
    let types = TypeOverrides::new();
    json!(serialize_mon("Pokémon", mon, Chart::Modern, &types, None))
}

#[test]
fn evs_and_hidden_power_are_serialized() {
    let pikachu = |genes, evs| Mon {
        species: 25,
        level: Some(5),
        hp: 10,
        hp_max: Some(10),
        genes,
        evs,
        ..Mon::default()
    };
    let best = ivs(31, 31, 31, 31, 31, 31);
    let evs = Spread {
        hp: 252,
        spd: 4,
        spe: 252,
        ..Spread::default()
    };
    let out = shown(&pikachu(best, Some(evs)));
    assert_eq!(out["evs"]["hp"], 252);
    assert_eq!(out["hiddenPower"], json!({"type": "Tenebres", "power": 70}));
    let fixed = Mon {
        fixed_hidden_power: true,
        ..pikachu(best, None)
    };
    assert_eq!(shown(&fixed)["hiddenPower"]["power"], 60);
    let old = shown(&pikachu(dvs(15, 15, 15, 15), None));
    assert_eq!(old["hiddenPower"], json!({"type": "Tenebres", "power": 70}));
    assert_eq!(old["evs"], Value::Null);
    let empty = shown(&pikachu(None, None));
    assert_eq!(
        (&empty["evs"], &empty["hiddenPower"]),
        (&Value::Null, &Value::Null)
    );
}

const FLAGS: [(u32, Option<&str>); 9] = [
    (0, None),
    (1, Some("slp")),
    (3, Some("slp")),
    (0x08, Some("psn")),
    (0x10, Some("brn")),
    (0x20, Some("frz")),
    (0x40, Some("par")),
    (0x80, Some("tox")),
    (0x380, Some("tox")),
];

fn raw3(status: u32, evs: Spread) -> gen3::Shown {
    let ones = Spread {
        hp: 1,
        atk: 1,
        def: 1,
        spa: 1,
        spd: 1,
        spe: 1,
    };
    gen3::Shown {
        mon: gen3::RawMon {
            species: 25,
            internal: 25,
            level: 50,
            hp: 10,
            hp_max: 100,
            pid: 1,
            trainer: 2,
            ability_slot: 0,
            ivs: ones,
            evs,
            moves: [0; 4],
            pp: [0; 4],
            status,
            egg: false,
            item: 0,
        },
        stages: None,
        announced: false,
    }
}

#[test]
fn status_reaches_the_screen() {
    for (value, name) in FLAGS {
        if value < 0x80 {
            let raw = gen2::RawMon {
                species: 25,
                level: 50,
                hp: 10,
                hp_max: 100,
                trainer: None,
                original_trainer: None,
                egg: false,
                item: 0,
                status: value as u8,
                attack_defence: 0x11,
                speed_special: 0x11,
                moves: [0; 4],
                pp: [0; 4],
                stages: None,
                active: false,
            };
            assert_eq!(shown(&gen2::finalize(&raw))["status"], json!(name));
        }
        let mon = gen3::finalize(&raw3(value, Spread::default()), 8);
        assert_eq!(shown(&mon)["status"], json!(name), "{value}");
    }
}

#[test]
fn gen3_passes_evs_through() {
    let evs = Spread {
        hp: 1,
        atk: 2,
        def: 3,
        spa: 4,
        spd: 5,
        spe: 6,
    };
    assert_eq!(gen3::finalize(&raw3(0, evs), 8).evs, Some(evs));
}

struct Journal {
    _folder: tempfile::TempDir,
    tracker: Tracker,
    path: PathBuf,
}

const ROM: &str = "test.nds";
const OTHER: &str = "other.nds";

impl Journal {
    fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let tracker = Tracker::new(folder.path());
        let path = tracker.path(ROM).unwrap();
        std::fs::create_dir(path.parent().unwrap()).unwrap();
        Self {
            _folder: folder,
            tracker,
            path,
        }
    }

    fn captures(&self) -> Value {
        self.tracker.get(ROM).unwrap().unwrap()["captures"].clone()
    }

    fn open(&mut self, rom: &str) -> Result<(), pklab_live::tracker::Error> {
        self.tracker.update(Some(rom), &Seen::default(), 1000.0)
    }

    fn is_live(&self, rom: &str) -> bool {
        self.tracker.get(rom).unwrap().unwrap()["live"] == true
    }

    fn locked<T>(&mut self, act: impl FnOnce(&mut Self) -> T) -> T {
        let aside = self.path.with_extension("aside");
        std::fs::rename(&self.path, &aside).unwrap();
        std::fs::create_dir(&self.path).unwrap();
        let out = act(self);
        std::fs::remove_dir(&self.path).unwrap();
        std::fs::rename(&aside, &self.path).unwrap();
        out
    }
}

#[test]
fn truncated_journal_survives_next_save() {
    let mut journal = Journal::new();
    let broken = br#"{"captures":120,"nuzlocke":true,"routes":{"#;
    std::fs::write(&journal.path, broken).unwrap();
    assert_eq!(journal.captures(), 0);
    let saved = journal.tracker.edit(ROM, Some(false), None, 0.0);
    assert!(saved.unwrap());
    let kept = journal.path.with_extension("corrompu");
    assert_eq!(std::fs::read(kept).unwrap(), broken);
    assert_eq!(journal.captures(), 0);
    assert!(journal.path.is_file());
}

#[test]
fn new_rom_under_an_old_name_starts_a_blank_journal() {
    let mut journal = Journal::new();
    for captures in [7, 120] {
        journal.open(OTHER).unwrap();
        let old = format!(r#"{{"captures":{captures},"routes":{{"Route 101":{{"sp":261}}}}}}"#);
        std::fs::write(&journal.path, old).unwrap();
        journal.open(ROM).unwrap();
        journal.tracker.renew(ROM).unwrap();
        journal.open(ROM).unwrap();
        assert_eq!(journal.captures(), 0);
        let fresh = journal.tracker.get(ROM).unwrap().unwrap();
        assert_eq!(fresh["routes"], serde_json::json!({}));
    }
    for (kept, captures) in [("ancien", "7"), ("1.ancien", "120")] {
        let kept = std::fs::read_to_string(journal.path.with_extension(kept)).unwrap();
        assert!(kept.contains(captures));
    }
}

#[test]
fn every_corrupt_journal_gets_its_own_backup() {
    let journal = Journal::new();
    let mut contents = [&b"{trunc"[..], b"[]", b"null", b"{again"];
    for content in contents {
        std::fs::write(&journal.path, content).unwrap();
        assert_eq!(journal.captures(), 0);
    }
    let files = std::fs::read_dir(journal.path.parent().unwrap()).unwrap();
    let files = files.map(|entry| entry.unwrap().path());
    let kept = files.filter(|path| path.extension().is_some_and(|kind| kind == "corrompu"));
    let mut backups: Vec<_> = kept.map(|path| std::fs::read(path).unwrap()).collect();
    backups.sort();
    contents.sort();
    assert_eq!(backups, contents);
    assert!(!journal.path.exists());
}

#[test]
fn locked_journal_is_reported_once_and_never_replaced() {
    let mut journal = Journal::new();
    std::fs::write(&journal.path, br#"{"captures":120}"#).unwrap();
    journal.open(OTHER).unwrap();
    journal.locked(|journal| {
        assert!(journal.open(ROM).is_err());
        for _ in 0..3 {
            journal.open(ROM).unwrap();
        }
    });
    assert!(journal.is_live(OTHER));
    journal.open(ROM).unwrap();
    assert!(journal.is_live(ROM));
    assert_eq!(journal.captures(), 120);
    journal.open(OTHER).unwrap();
    journal.locked(|journal| assert!(journal.open(ROM).is_err()));
    assert_eq!(journal.captures(), 120);
}

#[test]
fn failed_write_preserves_previous_journal() {
    let mut journal = Journal::new();
    std::fs::write(&journal.path, br#"{"captures":120}"#).unwrap();
    let mut temporary = journal.path.clone().into_os_string();
    temporary.push(".tmp");
    std::fs::create_dir(&temporary).unwrap();
    let saved = journal.tracker.edit(ROM, Some(true), None, 0.0).unwrap();
    assert!(!saved);
    assert_eq!(
        std::fs::read(&journal.path).unwrap(),
        br#"{"captures":120}"#
    );
}
