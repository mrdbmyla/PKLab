use std::collections::{BTreeMap, HashMap};
use std::fs::{File, FileTimes};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, UNIX_EPOCH};

use aws_lc_rs::digest;
use pklab_net::client::lock;
use pklab_net::trade::{Broker, Console, LiveStory, Trades};
use pklab_net::trade_any::{decode, identity, selected, AnyTrades, Edit, LiveSave};
use pklab_net::trade_files::{valid_mon, TradeFiles};
use pklab_save::gen5::{block_sum, data_blocks, table_block, Block, PARTY_BLOCK};
use pklab_save::pk::{pk45_pack, Unpacked};
use pklab_save::{gen2, Body, Family, Save, Where};
use pklab_wire::error::{Error, Result};
use pklab_wire::text::hex;
use pklab_wire::value::{loads, Dict, Value};
use tempfile::TempDir;

const TRADE: &str = "0123456789abcdef0123456789abcdef";
const BEFORE: u64 = 1_000_000_000;
const AFTER: u64 = 2_000_000_000;
const PARTY: Where = Where::Party(0);
const BOX: Where = Where::Box(0, 0);

fn sha(data: &[u8]) -> String {
    hex(digest::digest(&digest::SHA256, data).as_ref())
}

fn blank() -> Save {
    Save::open(&[0; 0x8000], Some("CRYSTAL")).unwrap()
}

fn bytes(save: &Save) -> Vec<u8> {
    save.clone().to_bytes(&[]).unwrap()
}

fn place(save: &mut Save, slot: Where, tid: u8, species: u8) {
    let mut raw = [0; 73];
    (raw[0], raw[1], raw[2]) = (1, species, 0xFF);
    (raw[3], raw[3 + 7], raw[3 + 31]) = (species, tid, 10);
    save.import_mon(slot, &raw, None).unwrap();
}

fn tick(save: &mut Save) {
    let Body::Gen2(body) = &mut save.body else {
        panic!("gen");
    };
    let at = body.at(gen2::layout(Family::C).time) + 3;
    body.raw[at] = 42;
}

fn bag(save: &mut Save, item: i64, count: i64) {
    let wanted = BTreeMap::from([("items".to_string(), vec![(item, count)])]);
    save.set_bag(&wanted).unwrap();
}

fn pokemon() -> Dict {
    Dict::new().with("kind", "pokemon").with("slot", "p:0")
}

fn money(count: i64) -> Dict {
    Dict::new().with("kind", "money").with("count", count)
}

fn item(item: i64, count: i64) -> Dict {
    let offer = Dict::new().with("kind", "item").with("item", item);
    offer.with("count", count)
}

fn edits(list: &[(i64, &str, &str)]) -> Value {
    let list = list.iter();
    let edits = list.map(|(at, old, new)| vec![(*at).into(), (*old).into(), Value::from(*new)]);
    edits.collect::<Vec<_>>().into()
}

fn refused<T>(result: Result<T>) -> String {
    match result {
        Err(Error::Refused(reason)) => reason.into_owned(),
        Err(error) => panic!("{error}"),
        Ok(_) => panic!("accepted"),
    }
}

#[derive(Default)]
struct Ram {
    snapshot: Mutex<Option<Vec<u8>>>,
    cells: Mutex<HashMap<u64, Vec<u8>>>,
    changes: Vec<Edit>,
    updated: Mutex<Vec<u8>>,
    applied: Mutex<Vec<Vec<Edit>>>,
    journal: Option<PathBuf>,
}

struct Live(Arc<Ram>);

impl LiveSave for Live {
    fn snapshot(&self) -> Result<Vec<u8>> {
        Ok(lock(&self.0.snapshot)
            .clone()
            .expect("must not recalculate"))
    }

    fn changes(&self, _: &[u8], after: &[u8]) -> Result<Vec<Edit>> {
        *lock(&self.0.updated) = after.to_vec();
        Ok(self.0.changes.clone())
    }

    fn read(&self, address: u64, _: usize) -> Result<Vec<u8>> {
        Ok(lock(&self.0.cells)[&address].clone())
    }

    fn apply(&self, changes: &[Edit]) -> Result<()> {
        if let Some(journal) = &self.0.journal {
            let record = read_journal(journal);
            assert_eq!(record.int("live_stamp").unwrap(), BEFORE as i64);
            assert!(record.str("disk_before").unwrap().len() == 64);
            assert!(record.get("changes").truthy());
            assert!(!record.get("applied").truthy());
        }
        lock(&self.0.applied).push(changes.to_vec());
        Ok(())
    }
}

fn read_journal(path: &Path) -> Dict {
    let record = loads(&std::fs::read_to_string(path).unwrap()).unwrap();
    record.as_dict().unwrap().clone()
}

struct Bench {
    folder: TempDir,
    save: PathBuf,
    record: Dict,
    files: Arc<TradeFiles>,
    trades: AnyTrades,
}

impl Bench {
    fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let save = folder.path().join("test.sav");
        let resources = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let files = Arc::new(TradeFiles::new(&folder.path().join("trades"), &resources));
        let record = Dict::new()
            .with("trade", TRADE)
            .with("applied", true)
            .with("save", save.to_string_lossy().into_owned())
            .with("live_stamp", BEFORE as i64)
            .with("disk_before", sha(b"before trade"))
            .with("game", "CRYSTAL")
            .with("expected", Dict::new().with("gen", 2).with("money", 0));
        let bench = Self {
            trades: AnyTrades::new(files.clone()),
            folder,
            save,
            record,
            files,
        };
        bench.write(b"before trade", BEFORE);
        bench
    }

    fn write(&self, data: &[u8], when: u64) {
        std::fs::write(&self.save, data).unwrap();
        let file = File::options().write(true).open(&self.save).unwrap();
        let time = UNIX_EPOCH + Duration::from_nanos(when);
        file.set_times(FileTimes::new().set_modified(time)).unwrap();
    }

    fn game_saves(&self, save: &Save) {
        self.write(&bytes(save), AFTER);
    }

    fn saved(&mut self) -> bool {
        self.trades.saved_live(&mut self.record)
    }

    fn journal(&self) -> PathBuf {
        self.folder
            .path()
            .join("trades")
            .join(format!("{TRADE}.json"))
    }

    fn without(&mut self, keys: &[&str]) {
        let mut kept = Dict::new();
        for (key, value) in self.record.iter() {
            if !keys.contains(&key) {
                kept.set(key, value.clone());
            }
        }
        self.record = kept;
    }

    fn apply_trade(&mut self, save: &Save, selection: Option<&Dict>, incoming: &Dict) -> Save {
        let raw = bytes(save);
        self.write(&raw, BEFORE);
        let ram = Arc::new(Ram {
            snapshot: Mutex::new(Some(raw)),
            changes: vec![(1, b"a".to_vec(), b"b".to_vec())],
            ..Ram::default()
        });
        let outgoing = selection.map(|selection| selected(save, selection, false).unwrap());
        let mut record = Dict::new()
            .with("trade", TRADE)
            .with("save", self.save.to_string_lossy().into_owned())
            .with("game", "CRYSTAL")
            .with("peer", "peer")
            .with("selection", selection.cloned())
            .with("offer", outgoing.clone());
        let offers = Dict::new()
            .with("me", outgoing)
            .with("peer", incoming.clone());
        let state = Dict::new().with("offers", offers);
        self.trades
            .apply_live(&mut record, &state, "me", &Live(ram.clone()))
            .unwrap();
        self.record = read_journal(&self.journal());
        let updated = lock(&ram.updated).clone();
        Save::open(&updated, Some("CRYSTAL")).unwrap()
    }

    fn resolve(&self) -> std::result::Result<(), String> {
        let mut record = self
            .record
            .clone()
            .with("live", true)
            .with("prepared", true)
            .with("revision", 1)
            .with("session", "s")
            .with("peer", "peer");
        let offers = Dict::new().with("me", record.get("offer").clone());
        let state = Dict::new()
            .with("id", TRADE)
            .with("revision", 1)
            .with("phase", "committed")
            .with("me", "me")
            .with("offers", offers);
        let data = Dict::new()
            .with("decision", "confirm")
            .with("proof", self.trades.disk_proof(&mut record, true))
            .with("session", "s")
            .with("peer", "peer")
            .with("trade", TRADE)
            .with("revision", 1);
        match self.trades.resolve_live(Some(&mut record), &state, &data) {
            Err(Error::Refused(reason)) => Err(reason.into_owned()),
            other => {
                other.unwrap();
                Ok(())
            }
        }
    }
}

#[derive(Default)]
struct Office {
    state: Dict,
    asked: Mutex<Vec<String>>,
}

impl Broker for Office {
    fn trade(&self, action: &str, _: &str, _: &str, _: Dict) -> Result<Value> {
        lock(&self.asked).push(action.into());
        Ok(self.state.clone().into())
    }

    fn session(&self, _: &str) -> Result<Dict> {
        panic!("session");
    }

    fn bw2_game(&self, _: &str, _: &Path) -> Result<String> {
        panic!("bw2_game");
    }
}

#[derive(Default)]
struct Desk(Option<Arc<Ram>>);

impl Console for Desk {
    fn busy(&self, _: &Path) -> bool {
        self.0.is_some()
    }

    fn in_battle(&self) -> bool {
        false
    }

    fn hunting(&self, _: &str) -> bool {
        false
    }

    fn allowed(&self, _: &Path) -> bool {
        false
    }

    fn save_path(&self, _: &str, _: &Path) -> Option<PathBuf> {
        None
    }

    fn edited(&self, _: &Path) {}

    fn story(&self, _: Option<&Path>, _: &str) -> Option<(PathBuf, Arc<dyn LiveStory>)> {
        None
    }

    fn live(&self, _: &str, _: &[u8]) -> Result<Option<Box<dyn LiveSave>>> {
        let ram = self.0.clone();
        Ok(ram.map(|ram| Box::new(Live(ram)) as Box<dyn LiveSave>))
    }
}

fn committed() -> Dict {
    Dict::new()
        .with("phase", "committed")
        .with("id", TRADE)
        .with("revision", 1)
        .with("me", "m")
        .with("offers", Dict::new())
        .with("done", Vec::<Value>::new())
}

fn office(bench: &Bench, ram: Option<Arc<Ram>>) -> (Arc<Office>, Trades) {
    let office = Arc::new(Office {
        state: committed(),
        ..Office::default()
    });
    let resources = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let files = TradeFiles::new(&bench.folder.path().join("trades"), &resources);
    let trades = Trades::new(office.clone(), Arc::new(Desk(ram)), files);
    (office, trades)
}

fn prepared(record: &Dict) -> Dict {
    record
        .clone()
        .with("session", "s")
        .with("peer", "p")
        .with("trade", TRADE)
        .with("prepared", true)
        .with("revision", 1)
        .with("generic", true)
        .with("live", true)
}

fn resolution(decision: &str, proof: &Value) -> Dict {
    Dict::new()
        .with("action", "trade_resolve")
        .with("session", "s")
        .with("peer", "p")
        .with("trade", TRADE)
        .with("revision", 1)
        .with("decision", decision)
        .with("proof", proof.clone())
}

#[test]
fn not_saved_until_the_game_rewrites_the_save() {
    assert!(!Bench::new().saved());
}

#[test]
fn count_clones_and_require_an_additional_gift() {
    for (sent, received) in [(Some(1), 1), (Some(1), 2), (None, 1)] {
        let mut bench = Bench::new();
        let mut save = blank();
        place(&mut save, PARTY, received, 25);
        let incoming = selected(&save, &pokemon(), false).unwrap();
        place(&mut save, PARTY, sent.unwrap_or(3), 25);
        place(&mut save, BOX, 1, 25);
        let selection = pokemon();
        let mut updated = bench.apply_trade(&save, sent.map(|_| &selection), &incoming);
        tick(&mut updated);
        bench.game_saves(&updated);
        assert!(bench.saved(), "{sent:?} {received}");
        if sent.is_none() {
            tick(&mut save);
            bench.game_saves(&save);
            assert!(!bench.saved());
        }
    }
}

#[test]
fn disk_must_have_received_identity_and_no_sent_pokemon() {
    let mut bench = Bench::new();
    let mut save = blank();
    place(&mut save, PARTY, 2, 25);
    let incoming = selected(&save, &pokemon(), false).unwrap();
    place(&mut save, PARTY, 1, 25);
    let mut updated = bench.apply_trade(&save, Some(&pokemon()), &incoming);
    place(&mut save, PARTY, 3, 25);
    bench.game_saves(&save);
    assert!(!bench.saved());
    tick(&mut updated);
    bench.game_saves(&updated);
    assert!(bench.saved());
    place(&mut updated, BOX, 1, 25);
    bench.game_saves(&updated);
    assert!(!bench.saved());
}

#[test]
fn evolution_keeps_identity_but_different_trainer_does_not() {
    let mut bench = Bench::new();
    let mut save = blank();
    place(&mut save, PARTY, 9, 25);
    let incoming = selected(&save, &pokemon(), false).unwrap();
    place(&mut save, PARTY, 1, 25);
    let mut updated = bench.apply_trade(&save, None, &incoming);
    place(&mut updated, Where::Party(1), 9, 26);
    bench.game_saves(&updated);
    assert!(bench.saved());
    place(&mut updated, Where::Party(1), 8, 26);
    bench.game_saves(&updated);
    assert!(!bench.saved());
}

#[test]
fn pid_or_ec_needs_trainer_id() {
    let mut save = blank();
    place(&mut save, PARTY, 1, 25);
    let raw = save.export_mon(PARTY).unwrap().unwrap();
    for gen in 3..8 {
        let mut mon = decode(2, &raw).unwrap();
        (mon.tid, mon.sid, mon.pid, mon.ec) = (1, 2, 3, 4);
        let original = identity(gen, &mon);
        mon.species = Some(26);
        assert_eq!(original, identity(gen, &mon));
        mon.sid += 1;
        assert_ne!(original, identity(gen, &mon));
    }
}

#[test]
fn disk_must_match_both_balances() {
    let mut bench = Bench::new();
    let mut save = blank();
    bag(&mut save, 18, 2);
    let selection = item(18, 2);
    let mut updated = bench.apply_trade(&save, Some(&selection), &money(25));
    bench.game_saves(&updated);
    assert!(bench.saved());
    updated.set_money(0).unwrap();
    bench.game_saves(&updated);
    assert!(!bench.saved());
    save.set_money(25).unwrap();
    bench.game_saves(&save);
    assert!(!bench.saved());
}

#[test]
fn partial_credit_requires_an_independent_debit() {
    for item_received in [false, true] {
        let mut bench = Bench::new();
        let mut save = blank();
        save.set_money(500).unwrap();
        bag(&mut save, 18, 5);
        let (cash, goods) = (money(100), item(18, 5));
        let (outgoing, incoming) = if item_received {
            (cash, goods)
        } else {
            (goods, cash)
        };
        let mut updated = bench.apply_trade(&save, Some(&outgoing), &incoming);
        if item_received {
            bag(&mut updated, 18, 9);
        } else {
            updated.set_money(590).unwrap();
        }
        bench.game_saves(&updated);
        assert!(bench.saved(), "{item_received}");
        if item_received {
            updated.set_money(500).unwrap();
        } else {
            bag(&mut updated, 18, 5);
        }
        bench.game_saves(&updated);
        assert!(!bench.saved(), "{item_received}");
        bench.apply_trade(&save, None, &incoming);
        bench.game_saves(&updated);
        assert!(!bench.saved(), "{item_received}");
    }
}

#[test]
fn missing_proof_cannot_confirm_trade() {
    let mut bench = Bench::new();
    bench.write(&[0; 0x8000], AFTER);
    bench.without(&["expected"]);
    assert!(!bench.saved());
    bench.without(&["live_stamp"]);
    assert!(!bench.saved());
}

#[test]
fn explicit_resolution_is_bound_to_trade_revision_and_disk() {
    let bench = Bench::new();
    let (office, trades) = office(&bench, None);
    let mut record = prepared(&bench.record);
    bench.files.write(&record).unwrap();
    let mut save = blank();
    save.set_money(10).unwrap();
    bench.game_saves(&save);
    let pending = trades.resume_live(&mut record, committed()).unwrap();
    assert!(pending.get("savePending").is_true());
    let data = resolution("confirm", pending.get("resolution"));
    for (key, bad) in [
        ("trade", Value::from("u")),
        ("revision", 2.into()),
        ("decision", "".into()),
        ("proof", "wrong".into()),
    ] {
        assert_eq!(
            refused(trades.menu(&data.clone().with(key, bad))),
            "coop_trade_changed"
        );
    }
    save.set_money(11).unwrap();
    bench.game_saves(&save);
    assert_eq!(refused(trades.menu(&data)), "coop_trade_changed");
    assert!(bench.journal().exists());
    record.set("offer", money(10));
    bench.files.write(&record).unwrap();
    let pending = trades.resume_live(&mut record, committed()).unwrap();
    let proof = pending.get("resolution");
    assert!(proof.truthy());
    assert_eq!(
        refused(trades.menu(&resolution("waive", proof))),
        "coop_trade_changed"
    );
    assert!(bench.journal().exists());
    trades.menu(&resolution("confirm", proof)).unwrap();
    assert!(!bench.journal().exists());
    let asked = lock(&office.asked);
    assert_eq!(asked.iter().filter(|action| *action == "done").count(), 1);
}

#[test]
fn old_journal_without_proof_gets_the_explicit_resolution_after_a_new_save() {
    for missing in [
        &["expected"][..],
        &["expected", "live_stamp", "disk_before"],
    ] {
        let mut bench = Bench::new();
        let (_, trades) = office(&bench, None);
        bench.without(missing);
        let mut record = prepared(&bench.record).with("changes", edits(&[(1, "61", "62")]));
        bench.files.write(&record).unwrap();
        let mut save = blank();
        save.set_money(10).unwrap();
        bench.write(&bytes(&save), BEFORE);
        let pending = trades.resume_live(&mut record, committed()).unwrap();
        assert!(pending.get("savePending").is_true());
        assert!(pending.get("resolution").is_null());
        save.set_money(11).unwrap();
        bench.game_saves(&save);
        let pending = trades.resume_live(&mut record, committed()).unwrap();
        assert!(pending.get("savePending").is_true());
        assert!(pending.get("resolution").truthy());
        assert!(bench.journal().exists());
        trades
            .menu(&resolution("waive", pending.get("resolution")))
            .unwrap();
        assert!(!bench.journal().exists());
    }
}

#[test]
fn manual_confirmation_needs_the_traded_pokemon_on_disk() {
    let mut bench = Bench::new();
    let mut save = blank();
    place(&mut save, PARTY, 1, 25);
    place(&mut save, Where::Party(1), 1, 16);
    let mut other = blank();
    place(&mut other, PARTY, 7, 133);
    let incoming = selected(&other, &pokemon(), false).unwrap();
    let mut before = save.clone();
    bench.apply_trade(&save, Some(&pokemon()), &incoming);
    tick(&mut before);
    bench.game_saves(&before);
    assert!(!bench.saved());
    assert_eq!(bench.resolve(), Err("coop_trade_not_saved".into()));
}

#[test]
fn manual_confirmation_accepts_a_saved_trade_with_drifted_balance() {
    let mut bench = Bench::new();
    let mut save = blank();
    save.set_money(100).unwrap();
    place(&mut save, PARTY, 1, 25);
    place(&mut save, Where::Party(1), 1, 16);
    let mut updated = bench.apply_trade(&save, Some(&pokemon()), &money(25));
    updated.set_money(95).unwrap();
    bench.game_saves(&updated);
    assert!(!bench.saved());
    assert_eq!(bench.resolve(), Ok(()));
    bench.without(&["expected"]);
    assert_eq!(bench.resolve(), Ok(()));
}

#[test]
fn rewrite_with_the_old_content_is_not_saved() {
    let mut bench = Bench::new();
    bench.write(b"before trade", AFTER);
    assert!(!bench.saved());
}

#[test]
fn not_applied_is_never_saved() {
    let mut bench = Bench::new();
    bench.write(&[0; 0x8000], AFTER);
    assert!(bench.saved());
    bench.record.set("applied", false);
    assert!(!bench.saved());
}

#[test]
fn apply_live_records_the_disk_state_before_writing_ram() {
    let bench = Bench::new();
    let ram = Arc::new(Ram {
        snapshot: Mutex::new(Some(bytes(&blank()))),
        changes: vec![(0x100, vec![0], vec![1])],
        journal: Some(bench.journal()),
        ..Ram::default()
    });
    let mut record = Dict::new()
        .with("trade", TRADE)
        .with("save", bench.record.get("save").clone())
        .with("game", "CRYSTAL")
        .with("peer", "peer");
    let offers = Dict::new().with("peer", money(25));
    let state = Dict::new().with("offers", offers);
    let trades = &bench.trades;
    trades
        .apply_live(&mut record, &state, "me", &Live(ram.clone()))
        .unwrap();
    assert_eq!(record.int("live_stamp").unwrap(), BEFORE as i64);
    assert_eq!(record.str("disk_before").unwrap(), sha(b"before trade"));
    assert_eq!(lock(&ram.applied).len(), 1);
}

fn cells(cells: &[(u64, &[u8])]) -> Mutex<HashMap<u64, Vec<u8>>> {
    let cells = cells.iter();
    Mutex::new(cells.map(|(at, value)| (*at, value.to_vec())).collect())
}

#[test]
fn apply_live_resumes_only_changes_that_are_still_before() {
    let bench = Bench::new();
    let ram = Arc::new(Ram {
        cells: cells(&[(0x10, &[1]), (0x20, &[0])]),
        ..Ram::default()
    });
    let changes = edits(&[(0x10, "00", "01"), (0x20, "00", "02")]);
    let mut record = Dict::new().with("trade", TRADE).with("changes", changes);
    let trades = &bench.trades;
    trades
        .apply_live(&mut record, &Dict::new(), "me", &Live(ram.clone()))
        .unwrap();
    assert_eq!(*lock(&ram.applied), [[(0x20, vec![0], vec![2])]]);
    assert!(record.get("applied").is_true());
}

#[test]
fn apply_live_refuses_a_zone_changed_to_neither_before_nor_after() {
    let bench = Bench::new();
    let ram = Arc::new(Ram {
        cells: cells(&[(0x10, &[1]), (0x20, &[0xFF])]),
        ..Ram::default()
    });
    let changes = edits(&[(0x10, "00", "01"), (0x20, "00", "02")]);
    let mut record = Dict::new().with("trade", TRADE).with("changes", changes);
    let found = bench
        .trades
        .apply_live(&mut record, &Dict::new(), "me", &Live(ram.clone()));
    assert_eq!(refused(found), "coop_trade_changed");
    assert!(lock(&ram.applied).is_empty());
}

#[test]
fn reset_replays_only_complete_before_image_once() {
    let bench = Bench::new();
    let ram = Arc::new(Ram {
        cells: cells(&[(1, b"a"), (2, b"d")]),
        snapshot: Mutex::new(Some(b"before".to_vec())),
        ..Ram::default()
    });
    let expected = Dict::new()
        .with("gen", 2)
        .with("money", 25)
        .with("ram_before", sha(b"before"));
    let mut record = bench
        .record
        .clone()
        .with("expected", expected)
        .with("changes", edits(&[(1, "61", "62"), (2, "63", "64")]));
    let mut again = |first: &[u8], second: &[u8], snapshot: &[u8]| {
        *lock(&ram.cells) = HashMap::from([(1, first.to_vec()), (2, second.to_vec())]);
        *lock(&ram.snapshot) = Some(snapshot.to_vec());
        let trades = &bench.trades;
        trades
            .apply_live(&mut record, &Dict::new(), "me", &Live(ram.clone()))
            .unwrap();
        lock(&ram.applied).len()
    };
    assert_eq!(again(b"a", b"d", b"before"), 0);
    assert_eq!(again(b"a", b"c", b"spent"), 0);
    assert_eq!(again(b"a", b"c", b"before"), 1);
    assert_eq!(again(b"b", b"d", b"before"), 1);
    let whole = [
        (1, b"a".to_vec(), b"b".to_vec()),
        (2, b"c".to_vec(), b"d".to_vec()),
    ];
    assert_eq!(*lock(&ram.applied), [whole]);
}

#[test]
fn live_trade_keeps_journal_until_saved() {
    let mut bench = Bench::new();
    let ram = Arc::new(Ram {
        cells: cells(&[(1, b"a")]),
        snapshot: Mutex::new(Some(b"other".to_vec())),
        ..Ram::default()
    });
    let (office, trades) = office(&bench, Some(ram.clone()));
    bench.without(&["expected", "live_stamp", "disk_before"]);
    let mut record = prepared(&bench.record).with("changes", edits(&[(1, "61", "62")]));
    bench.files.write(&record).unwrap();
    let state = Dict::new().with("phase", "committed").with("me", "m");
    let result = trades.resume_live(&mut record, state).unwrap();
    assert!(lock(&office.asked).is_empty());
    assert!(bench.journal().exists());
    assert!(result.get("savePending").is_true());
}

fn sealed_bw2(mark: u8) -> Vec<u8> {
    let mut raw = vec![0; 0x80000];
    raw[PARTY_BLOCK.0 + 0x20] = mark;
    let mut seal = |block: &Block| {
        let sum = block_sum(&raw, 0, block).to_le_bytes();
        raw[block.check..block.check + 2].copy_from_slice(&sum);
        raw[block.mirror..block.mirror + 2].copy_from_slice(&sum);
    };
    data_blocks(Family::B2w2).iter().for_each(&mut seal);
    let table = table_block(Family::B2w2);
    let sum = block_sum(&raw, 0, &table).to_le_bytes();
    raw[table.check..table.check + 2].copy_from_slice(&sum);
    raw
}

#[test]
fn trade_files_saved_rejects_the_unchanged_before_state_at_the_same_mtime() {
    let bench = Bench::new();
    let (at, len, mirror) = PARTY_BLOCK;
    let word = vec![(at + 0x20) as i64, 1, 2];
    let region = vec![at as i64, len as i64, mirror as i64];
    let record = Dict::new()
        .with("save", bench.record.get("save").clone())
        .with("words", vec![word])
        .with("regions", vec![region])
        .with("live_token", "token")
        .with("live_stamp", BEFORE as i64);
    let saved = |mark, when, token: &str| {
        bench.write(&sealed_bw2(mark), when);
        bench.files.saved(&record, token).unwrap()
    };
    assert!(!saved(1, BEFORE, "token"));
    assert!(!saved(3, BEFORE, "token"));
    assert!(!saved(1, AFTER, "token"));
    assert!(!saved(3, AFTER, "other"));
    assert!(saved(3, AFTER, "token"));
    assert!(saved(2, BEFORE, "token"));
}

fn pk5() -> Vec<u8> {
    let mut parts = [vec![0; 32], vec![0; 32], vec![0; 32], vec![0; 32]];
    parts[0][0] = 1;
    let head = [0x78, 0x56, 0x34, 0x12, 0, 0, 0, 0].to_vec();
    let tail = Vec::new();
    pk45_pack(&Unpacked { head, parts, tail }).unwrap()
}

#[test]
fn valid_box_mon_is_accepted() {
    assert_eq!(pk5().len(), 136);
    assert_eq!(valid_mon(&pk5()).unwrap().species, Some(1));
}

#[test]
fn oversized_mon_is_refused_before_touching_the_save() {
    let found = valid_mon(&[pk5(), vec![0; 96]].concat());
    assert_eq!(refused(found), "coop_trade_bad_pokemon");
}

#[test]
fn write_mon_never_changes_the_save_length() {
    let mut save = Save::gen5(&sealed_bw2(0), Family::B2w2).unwrap();
    let found = save.write_mon(BOX, &[pk5(), vec![0; 96]].concat());
    assert!(found.is_err());
    let Body::Gen5(body) = &save.body else {
        panic!("gen");
    };
    assert_eq!(body.raw.len(), 0x80000);
}
