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
struct Desk {
    ram: Option<Arc<Ram>>,
    cart: Option<Arc<Cart>>,
}

#[derive(Default)]
struct Cart {
    memory: Mutex<Vec<u8>>,
    battle: bool,
    blind: bool,
    lives: Mutex<Option<usize>>,
    shift: Mutex<usize>,
    session: Mutex<Option<String>>,
}

struct Played(Arc<Cart>);

impl Cart {
    fn shown(&self) -> Vec<u8> {
        let mut raw = lock(&self.memory).clone();
        let (start, end, at) = gen2::layout(Family::C).main;
        let sum = gen2::sum(&raw, start, end).to_le_bytes();
        raw[at..at + 2].copy_from_slice(&sum);
        raw
    }

    fn regions() -> impl Iterator<Item = std::ops::Range<usize>> {
        let blocks = gen2::layout(Family::C).blocks.iter();
        blocks.map(|(start, end, offset)| *offset..offset + (end - start))
    }
}

impl LiveSave for Played {
    fn snapshot(&self) -> Result<Vec<u8>> {
        Ok(self.0.shown())
    }

    fn changes(&self, before: &[u8], after: &[u8]) -> Result<Vec<Edit>> {
        let shift = *lock(&self.0.shift);
        if before.iter().zip(after).all(|(a, b)| a != b) {
            let regions = Cart::regions().map(|part| {
                let at = (part.start + shift) as u64;
                (at, before[part.clone()].to_vec(), after[part].to_vec())
            });
            return Ok(regions.collect());
        }
        let spots = Cart::regions().flatten();
        let spots = spots.filter(|at| before[*at] != after[*at] && !self.0.blind);
        Ok(spots
            .map(|at| ((at + shift) as u64, vec![before[at]], vec![after[at]]))
            .collect())
    }

    fn read(&self, address: u64, length: usize) -> Result<Vec<u8>> {
        let memory = lock(&self.0.memory);
        let at = (address as usize).checked_sub(*lock(&self.0.shift));
        let found = at.and_then(|at| memory.get(at..at + length));
        Ok(found.map_or(vec![0xA5; length], <[u8]>::to_vec))
    }

    fn apply(&self, changes: &[Edit]) -> Result<()> {
        for (address, before, after) in changes {
            let mut lives = lock(&self.0.lives);
            if *lives == Some(0) {
                return Err(Error::Crash("killed"));
            }
            *lives = lives.map(|left| left - 1);
            let at = *address as usize - *lock(&self.0.shift);
            let mut memory = lock(&self.0.memory);
            assert_eq!(memory[at..at + before.len()], before[..]);
            memory[at..at + after.len()].copy_from_slice(after);
        }
        Ok(())
    }

    fn session(&self) -> Option<String> {
        lock(&self.0.session).clone()
    }
}

impl Console for Desk {
    fn busy(&self, _: &Path) -> bool {
        self.ram.is_some() || self.cart.is_some()
    }

    fn in_battle(&self) -> bool {
        self.cart.as_ref().is_some_and(|cart| cart.battle)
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
        if let Some(cart) = self.cart.clone() {
            return Ok(Some(Box::new(Played(cart))));
        }
        let ram = self.ram.clone();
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
    seated(bench, Desk { ram, cart: None }, committed())
}

fn seated(bench: &Bench, desk: Desk, state: Dict) -> (Arc<Office>, Trades) {
    let office = Arc::new(Office {
        state,
        ..Office::default()
    });
    let resources = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let files = TradeFiles::new(&bench.folder.path().join("trades"), &resources);
    let trades = Trades::new(office.clone(), Arc::new(desk), files);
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

struct Blocked {
    bench: Bench,
    cart: Arc<Cart>,
    state: Dict,
    stale: Save,
    now: Save,
}

impl Blocked {
    fn new(give: Option<Dict>, get: Dict, stale: &Save, now: &Save) -> Self {
        let bench = Bench::new();
        let given = give
            .as_ref()
            .map(|give| selected(stale, give, true).unwrap());
        let mut expected = Dict::new().with("gen", 2);
        let mut after = stale.clone();
        let trades = &bench.trades;
        trades
            .exchange(&mut after, give.as_ref(), Some(&get), None, true)
            .unwrap();
        for (side, offer) in [("sent", given.as_ref()), ("received", Some(&get))] {
            let Some(offer) = offer else { continue };
            match offer.str("kind").unwrap() {
                "money" => expected.set("money", i64::from(after.trainer().unwrap().money)),
                "item" => {
                    let items = Dict::new().with(
                        offer.get("item").as_int().unwrap().to_string().as_str(),
                        potions(&after),
                    );
                    expected.set("items", items);
                }
                _ => {
                    expected.set(side, offer.clone());
                    expected.set("counts", vec![0, i64::from(get.has("raw"))]);
                }
            }
            if side == "received" && given.is_some() && !offer.has("raw") {
                expected.set("credit", offer.clone());
            }
        }
        let mut offers = Dict::new().with("p", get);
        if let Some(given) = &given {
            offers.set("m", given.clone());
        }
        let record = prepared(&bench.record)
            .with("selection", give)
            .with("offer", given)
            .with("expected", expected)
            .with("changes", Vec::<Value>::new());
        bench.files.write(&record).unwrap();
        bench.write(&bytes(now), BEFORE);
        let cart = Cart {
            memory: Mutex::new(bytes(now)),
            ..Cart::default()
        };
        Self {
            bench,
            cart: Arc::new(cart),
            state: committed().with("offers", offers),
            stale: stale.clone(),
            now: now.clone(),
        }
    }

    fn pokemon() -> Self {
        let mut other = blank();
        place(&mut other, PARTY, 7, 133);
        let get = selected(&other, &pokemon(), false).unwrap();
        let mut save = blank();
        place(&mut save, PARTY, 1, 25);
        Self::new(Some(pokemon()), get, &save, &save)
    }

    fn record(&self) -> Dict {
        read_journal(&self.bench.journal())
    }

    fn change(&mut self, change: impl Fn(&mut Save)) {
        change(&mut self.now);
        *lock(&self.cart.memory) = bytes(&self.now);
    }

    fn resume(&self) -> (Result<Dict>, usize) {
        let desk = Desk {
            ram: None,
            cart: Some(self.cart.clone()),
        };
        let (office, trades) = seated(&self.bench, desk, self.state.clone());
        let found = trades.resume_live(&mut self.record(), self.state.clone());
        let done = lock(&office.asked)
            .iter()
            .filter(|action| *action == "done")
            .count();
        (found, done)
    }

    fn played(&self) -> Save {
        pklab_net::trade_any::open_save(&self.cart.shown(), "CRYSTAL").unwrap()
    }

    fn untouched(&self, label: &str) {
        let (memory, journal) = (lock(&self.cart.memory).clone(), self.record());
        let (_, done) = self.resume();
        assert_eq!(done, 0, "{label}");
        assert!(*lock(&self.cart.memory) == memory, "{label}");
        assert!(self.record().same(&journal), "{label}");
    }
}

trait Same {
    fn same(&self, other: &Dict) -> bool;
}

impl Same for Dict {
    fn same(&self, other: &Dict) -> bool {
        Value::from(self.clone()).same(&Value::from(other.clone()))
    }
}

fn potions(save: &Save) -> i64 {
    let bag = save.bag().unwrap();
    let rows = bag.iter().flat_map(|pocket| &pocket.items);
    rows.filter(|(id, _)| *id == 18)
        .map(|(_, count)| i64::from(*count))
        .sum()
}

fn party(save: &Save) -> Vec<u32> {
    let slots = (0..6).filter_map(|at| save.export_mon(Where::Party(at)).ok().flatten());
    slots.map(|raw| u32::from(raw[3])).collect()
}

#[test]
fn blocked_trade_is_finished_exactly_once() {
    let case = Blocked::pokemon();
    let (found, done) = case.resume();
    assert!(found.unwrap().get("savePending").is_true());
    assert_eq!((party(&case.played()), done), (vec![133], 0));
    let memory = lock(&case.cart.memory).clone();
    assert_eq!(case.resume().1, 0);
    assert!(*lock(&case.cart.memory) == memory);
    case.bench.write(&case.cart.shown(), AFTER);
    assert_eq!(case.resume().1, 1);
    assert!(!case.bench.journal().exists());
    assert!(*lock(&case.cart.memory) == memory);
}

#[test]
fn blocked_trade_writes_nothing_when_the_game_does_not_fit() {
    let mut case = Blocked::pokemon();
    case.change(|save| place(save, PARTY, 3, 16));
    case.untouched("moved");
    let mut case = Blocked::pokemon();
    case.change(|save| place(save, PARTY, 2, 25));
    case.untouched("same species, other pokemon");
    let mut case = Blocked::pokemon();
    case.change(|save| place(save, PARTY, 7, 133));
    case.untouched("already received");
    let mut case = Blocked::pokemon();
    case.cart = Arc::new(Cart {
        memory: Mutex::new(bytes(&case.now)),
        battle: true,
        ..Cart::default()
    });
    case.untouched("battle");
    let mut case = Blocked::pokemon();
    case.state.set("done", vec!["m"]);
    case.untouched("already done");
    for missing in ["changes", "expected"] {
        let case = Blocked::pokemon();
        let mut record = Dict::new();
        for (key, value) in case.record().iter().filter(|(key, _)| *key != missing) {
            record.set(key, value.clone());
        }
        case.bench.files.write(&record).unwrap();
        case.untouched(missing);
    }
}

#[test]
fn blocked_trade_never_gives_the_received_pokemon_twice() {
    let mut other = blank();
    place(&mut other, PARTY, 7, 133);
    let get = selected(&other, &pokemon(), false).unwrap();
    let mut stale = blank();
    stale.set_money(1000).unwrap();
    place(&mut stale, PARTY, 1, 25);
    let mut now = stale.clone();
    now.set_money(3000).unwrap();
    place(&mut now, Where::Party(1), 7, 133);
    Blocked::new(Some(money(100)), get, &stale, &now).untouched("recovered by hand");
}

#[test]
fn blocked_trade_is_not_fooled_by_a_lookalike_balance() {
    let mut stale = blank();
    stale.set_money(1000).unwrap();
    bag(&mut stale, 18, 5);
    let mut found = stale.clone();
    bag(&mut found, 18, 7);
    let mut used = stale.clone();
    bag(&mut used, 18, 4);
    used.set_money(1200).unwrap();
    let cases = [
        (None, item(18, 2), found, (1000, 9)),
        (Some(item(18, 1)), money(500), used, (1700, 3)),
    ];
    for (give, get, now, wanted) in cases {
        let case = Blocked::new(give, get, &stale, &now);
        let mut later = now.clone();
        tick(&mut later);
        case.bench.write(&bytes(&later), AFTER);
        let (_, done) = case.resume();
        let played = case.played();
        let balance = (played.trainer().unwrap().money, potions(&played));
        assert_eq!((balance, done), (wanted, 0));
        assert_eq!(potions(&case.stale), 5);
        assert_eq!(case.resume().1, 0);
        assert!(bytes(&case.played()) == bytes(&played));
    }
}

#[test]
fn blocked_trade_survives_a_death_before_every_write() {
    let mut deaths = 0;
    loop {
        let case = Blocked::pokemon();
        *lock(&case.cart.lives) = Some(deaths);
        let (_, done) = case.resume();
        assert_eq!(done, 0);
        if case.record().get("applied").is_true() {
            assert_eq!(party(&case.played()), [133]);
            break;
        }
        assert!(case.record().get("changes").truthy());
        *lock(&case.cart.lives) = None;
        for _ in 0..2 {
            assert_eq!(case.resume().1, 0);
            assert_eq!(party(&case.played()), [133], "{deaths}");
        }
        case.bench.write(&case.cart.shown(), AFTER);
        assert_eq!(case.resume().1, 1);
        deaths += 1;
    }
    assert!(deaths > 5);
}

#[test]
fn relaunched_game_survives_a_death_before_every_write() {
    let mut deaths = 0;
    loop {
        let case = Blocked::pokemon();
        case.resume().0.unwrap();
        *lock(&case.cart.memory) = bytes(&case.now);
        *lock(&case.cart.lives) = Some(deaths);
        let died = case.resume().0.is_err();
        *lock(&case.cart.lives) = None;
        for _ in 0..2 {
            assert_eq!(case.resume().1, 0);
            assert_eq!(party(&case.played()), [133], "{deaths}");
        }
        case.bench.write(&case.cart.shown(), AFTER);
        assert_eq!(case.resume().1, 1);
        if !died {
            break;
        }
        deaths += 1;
    }
    assert!(deaths > 5);
}

#[test]
fn a_memory_that_hides_the_trade_is_refused_before_the_agreement() {
    let case = Blocked::pokemon();
    let live = Played(Arc::new(Cart {
        memory: Mutex::new(bytes(&case.now)),
        blind: true,
        ..Cart::default()
    }));
    let mut record = case.record().with("prepared", false).with("applied", false);
    let trades = &case.bench.trades;
    let found = trades.prepare(&mut record, &case.state, "m", Some(&live));
    assert_eq!(refused(found), "coop_trade_live_field");
    assert!(!record.get("prepared").truthy());
    let found = trades.apply_live(&mut record, &case.state, "m", &live);
    assert_eq!(refused(found), "coop_trade_live_field");
    assert!(!record.get("applied").truthy());
}

#[test]
fn relaunched_game_with_a_moved_save_block_gets_its_trade_again() {
    let case = Blocked::pokemon();
    case.resume().0.unwrap();
    assert_eq!(party(&case.played()), [133]);
    for shift in [64, 128] {
        *lock(&case.cart.memory) = bytes(&case.now);
        *lock(&case.cart.shift) = shift;
        for _ in 0..2 {
            assert_eq!(case.resume().1, 0);
            assert_eq!(party(&case.played()), [133], "{shift}");
        }
    }
    case.bench.write(&case.cart.shown(), AFTER);
    assert_eq!(case.resume().1, 1);
}

#[test]
fn moved_save_block_never_gives_the_trade_twice() {
    let case = Blocked::pokemon();
    case.resume().0.unwrap();
    let played = lock(&case.cart.memory).clone();
    for shift in [64, 128] {
        *lock(&case.cart.shift) = shift;
        assert_eq!(case.resume().1, 0);
        assert!(*lock(&case.cart.memory) == played);
    }
}

#[test]
fn moved_save_block_survives_a_death_before_every_write() {
    let mut deaths = 0;
    loop {
        let case = Blocked::pokemon();
        case.resume().0.unwrap();
        *lock(&case.cart.memory) = bytes(&case.now);
        *lock(&case.cart.shift) = 64;
        *lock(&case.cart.lives) = Some(deaths);
        let died = case.resume().0.is_err();
        *lock(&case.cart.lives) = None;
        *lock(&case.cart.memory) = bytes(&case.now);
        *lock(&case.cart.shift) = 128;
        for _ in 0..2 {
            assert_eq!(case.resume().1, 0);
            assert_eq!(party(&case.played()), [133], "{deaths}");
        }
        if !died {
            break;
        }
        deaths += 1;
    }
    assert!(deaths > 5);
}

fn at_time(save: &Save, seconds: u8) -> Save {
    let mut save = save.clone();
    let Body::Gen2(body) = &mut save.body else {
        panic!("gen");
    };
    let at = body.at(gen2::layout(Family::C).time) + 3;
    body.raw[at] = seconds;
    save
}

fn eevee(tid: u8) -> Dict {
    let mut other = blank();
    place(&mut other, PARTY, tid, 133);
    selected(&other, &pokemon(), false).unwrap()
}

fn owner(cash: i64, stock: i64, mons: &[(u8, u8)]) -> Save {
    let mut save = blank();
    save.set_money(cash).unwrap();
    if stock > 0 {
        bag(&mut save, 18, stock);
    }
    for (slot, (tid, species)) in mons.iter().enumerate() {
        place(&mut save, Where::Party(slot as u32), *tid, *species);
    }
    save
}

fn balance(case: &Blocked) -> (i64, i64, Vec<u32>) {
    let save = case.played();
    let cash = i64::from(save.trainer().unwrap().money);
    (cash, potions(&save), party(&save))
}

impl Blocked {
    fn traded(give: Option<Dict>, get: Dict, now: &Save) -> Self {
        let case = Self::new(give, get, now, &at_time(now, 40));
        let (found, done) = case.resume();
        assert!(found.unwrap().get("liveError").is_null());
        assert_eq!(done, 0);
        assert!(case.record().get("changes").truthy());
        case
    }

    fn load(&self, save: &Save, shift: usize) {
        *lock(&self.cart.memory) = bytes(save);
        *lock(&self.cart.shift) = shift;
    }

    fn problem(&self) -> String {
        let (found, done) = self.resume();
        let found = found.unwrap();
        assert!(found.get("savePending").is_true());
        assert_eq!(done, 0);
        found.get("liveError").as_str().unwrap_or("").to_string()
    }

    fn saved_by_the_game(&self) -> usize {
        let memory = self.cart.shown();
        let when = std::fs::metadata(&self.bench.save)
            .unwrap()
            .modified()
            .unwrap();
        let when = when.duration_since(UNIX_EPOCH).unwrap().as_nanos() as u64;
        self.bench.write(&memory, when + AFTER);
        self.resume().1
    }
}

#[test]
fn every_kind_of_trade_comes_back_from_an_older_save_exactly_once() {
    let now = owner(1000, 5, &[(1, 25), (2, 16)]);
    let older = at_time(&owner(700, 3, &[(1, 25), (2, 16)]), 10);
    let cases = [
        (Some(pokemon()), eevee(7), (700, 3, vec![133, 16])),
        (None, eevee(7), (700, 3, vec![25, 16, 133])),
        (Some(money(100)), eevee(7), (600, 3, vec![25, 16, 133])),
        (Some(item(18, 2)), eevee(7), (700, 1, vec![25, 16, 133])),
        (Some(pokemon()), money(500), (1200, 3, vec![16])),
        (Some(pokemon()), item(18, 2), (700, 5, vec![16])),
        (None, item(18, 2), (700, 5, vec![25, 16])),
        (Some(item(18, 1)), money(500), (1200, 2, vec![25, 16])),
        (Some(money(100)), item(18, 2), (600, 5, vec![25, 16])),
    ];
    for (number, (give, get, wanted)) in cases.into_iter().enumerate() {
        for shift in [0, 64] {
            let mut deaths = 0;
            loop {
                let mut case = Blocked::traded(give.clone(), get.clone(), &now);
                case.state.set("done", vec!["p"]);
                case.load(&older, shift);
                *lock(&case.cart.lives) = Some(deaths);
                let died = case.resume().0.is_err();
                *lock(&case.cart.lives) = None;
                if deaths % 2 == 1 {
                    case.load(&older, shift + 32);
                }
                for _ in 0..3 {
                    assert_eq!(case.problem(), "", "{number} {shift} {deaths}");
                    assert_eq!(balance(&case), wanted, "{number} {shift} {deaths}");
                }
                assert_eq!(case.saved_by_the_game(), 1, "{number} {shift} {deaths}");
                assert!(!case.bench.journal().exists());
                if !died {
                    break;
                }
                deaths += 1;
            }
            assert!(deaths > 0);
        }
    }
}

#[test]
fn a_trade_that_was_played_on_is_never_written_again() {
    let now = owner(1000, 5, &[(1, 25), (2, 16)]);
    let gifts = [None, Some(money(100)), Some(item(18, 2))];
    for give in gifts {
        let case = Blocked::traded(give, eevee(7), &now);
        let mut later = at_time(&case.played(), 50);
        later.set_money(1000).unwrap();
        bag(&mut later, 18, 5);
        later.remove_mon(Where::Party(2)).unwrap();
        for shift in [0, 64] {
            case.load(&later, shift);
            let memory = lock(&case.cart.memory).clone();
            assert_eq!(case.problem(), "", "received pokemon left in a box");
            assert!(*lock(&case.cart.memory) == memory);
        }
    }
    for (give, get, spent) in [
        (None, item(18, 2), owner(1000, 5, &[(1, 25), (2, 16)])),
        (
            Some(item(18, 1)),
            money(500),
            owner(1000, 5, &[(1, 25), (2, 16)]),
        ),
    ] {
        let case = Blocked::traded(give, get, &now);
        case.load(&at_time(&spent, 50), 64);
        let memory = lock(&case.cart.memory).clone();
        assert_eq!(case.problem(), "", "spent");
        assert!(*lock(&case.cart.memory) == memory);
    }
}

#[test]
fn a_clone_is_not_replaced_after_it_was_played() {
    let now = owner(0, 0, &[(7, 133), (2, 16)]);
    let mut other = blank();
    place(&mut other, PARTY, 7, 133);
    let mut raw = other.export_mon(PARTY).unwrap().unwrap();
    raw[3 + 1] = 9;
    other.import_mon(PARTY, &raw, None).unwrap();
    let get = selected(&other, &pokemon(), false).unwrap();
    let case = Blocked::traded(Some(pokemon()), get, &now);
    let mut later = at_time(&case.played(), 50);
    raw[3 + 1] = 11;
    later.import_mon(PARTY, &raw, None).unwrap();
    case.load(&later, 64);
    let memory = lock(&case.cart.memory).clone();
    assert_eq!(case.problem(), "");
    assert!(*lock(&case.cart.memory) == memory);
}

#[test]
fn a_moved_offer_stays_visible_and_is_retried_when_it_is_back() {
    let now = owner(0, 0, &[(1, 25), (2, 16)]);
    let case = Blocked::traded(Some(pokemon()), eevee(7), &now);
    case.load(&at_time(&owner(0, 0, &[(2, 16), (1, 25)]), 10), 64);
    let memory = lock(&case.cart.memory).clone();
    for _ in 0..2 {
        assert_eq!(case.problem(), "coop_trade_changed");
        assert!(*lock(&case.cart.memory) == memory);
    }
    case.load(&at_time(&now, 59), 64);
    assert_eq!(case.problem(), "");
    assert_eq!(party(&case.played()), [133, 16]);
    assert_eq!(case.saved_by_the_game(), 1);
}

#[test]
fn a_gift_waits_for_a_place_and_is_retried_later() {
    let full = [(1, 25), (2, 16), (3, 16), (4, 16), (5, 16), (6, 16)];
    let now = owner(0, 0, &full[..5]);
    let case = Blocked::traded(None, eevee(7), &now);
    case.load(&at_time(&owner(0, 0, &full), 10), 64);
    assert_eq!(case.problem(), "coop_trade_no_space");
    case.bench.write(&case.cart.shown(), 3 * AFTER);
    assert_eq!(case.problem(), "coop_trade_no_space");
    case.load(&at_time(&owner(0, 0, &full[..4]), 59), 64);
    assert_eq!(case.problem(), "");
    assert_eq!(party(&case.played()), [25, 16, 16, 16, 133]);
    assert_eq!(case.saved_by_the_game(), 1);
}

#[test]
fn an_older_save_that_looks_like_the_trade_is_not_a_proof() {
    let now = owner(1000, 5, &[(1, 25)]);
    let case = Blocked::traded(None, item(18, 2), &now);
    let older = at_time(&owner(1000, 7, &[(1, 25)]), 10);
    case.bench.write(&bytes(&older), AFTER);
    let mut record = case.record();
    assert!(!case.bench.trades.saved_live(&mut record));
    case.load(&older, 64);
    assert_eq!(case.problem(), "");
    assert_eq!(potions(&case.played()), 9);
    assert_eq!(case.problem(), "");
    assert_eq!(potions(&case.played()), 9);
    assert_eq!(case.saved_by_the_game(), 1);
}

#[test]
fn bytes_that_look_written_in_an_older_game_are_not_trusted() {
    let now = owner(1000, 5, &[(1, 25)]);
    let older = at_time(&owner(1100, 7, &[(1, 25)]), 10);
    for (give, wanted) in [(None, (1100, 9)), (Some(money(100)), (1000, 9))] {
        for killed in [false, true] {
            let case = Blocked::new(give.clone(), item(18, 2), &now, &at_time(&now, 40));
            if killed {
                *lock(&case.cart.lives) = Some(0);
                assert!(case.resume().0.is_err());
                *lock(&case.cart.lives) = None;
            } else {
                assert_eq!(case.problem(), "");
            }
            case.load(&older, 64);
            for _ in 0..2 {
                assert_eq!(case.problem(), "");
                let (cash, stock, _) = balance(&case);
                assert_eq!((cash, stock), wanted, "{killed}");
            }
            assert_eq!(case.saved_by_the_game(), 1);
        }
    }
}

#[test]
fn another_game_session_proves_the_trade_is_gone() {
    let now = owner(1000, 5, &[(1, 25)]);
    for (session, wanted) in [("b", 7), ("a", 5)] {
        let case = Blocked::new(None, item(18, 2), &now, &at_time(&now, 40));
        *lock(&case.cart.session) = Some("a".into());
        assert_eq!(case.problem(), "");
        *lock(&case.cart.session) = Some(session.into());
        case.load(&at_time(&now, 45), 64);
        for _ in 0..2 {
            assert_eq!(case.problem(), "");
            assert_eq!(potions(&case.played()), wanted);
        }
    }
}

#[test]
fn a_loaded_game_in_battle_keeps_the_trade_visible() {
    let now = owner(0, 0, &[(1, 25)]);
    let mut case = Blocked::traded(Some(pokemon()), eevee(7), &now);
    case.cart = Arc::new(Cart {
        memory: Mutex::new(bytes(&at_time(&now, 10))),
        battle: true,
        ..Cart::default()
    });
    assert_eq!(case.problem(), "coop_trade_live_field");
    assert_eq!(party(&case.played()), [25]);
}

#[test]
fn a_pokemon_recovered_by_hand_is_not_given_again() {
    let now = owner(1000, 0, &[(1, 25)]);
    let case = Blocked::traded(Some(money(100)), eevee(7), &now);
    case.load(&at_time(&owner(1000, 0, &[(1, 25), (7, 133)]), 10), 64);
    let memory = lock(&case.cart.memory).clone();
    case.problem();
    assert!(*lock(&case.cart.memory) == memory);
}
