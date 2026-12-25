#![allow(dead_code)]

pub mod repair;

use pklab_data::pyjson::dumps;
use pklab_data::pyrand::PyRandom;
use pklab_save::bag::wanted_from_json;
use pklab_save::check::check_mon;
use pklab_save::data::{
    base_table, item_pockets_default, trade_evolution_rules_default, ItemPockets, RawName,
    SpeciesNames, SpeciesTable, TradeRules,
};
use pklab_save::family::dex_max;
use pklab_save::place::{NewMon, Today};
use pklab_save::{Body, Changes, Error, Family, Kind, Result, Save, Where};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};

pub const TODAY: Today = Today {
    year: 2026,
    month: 12,
    day: 24,
};

pub struct RomTables {
    pub table: SpeciesTable,
    pub pockets: ItemPockets,
    pub names: Option<SpeciesNames>,
    pub rules: TradeRules,
}

thread_local! {
    static ROM: RefCell<Option<Rc<RomTables>>> = const { RefCell::new(None) };
}

pub fn with_rom<T>(tables: RomTables, play: impl FnOnce() -> T) -> T {
    ROM.set(Some(Rc::new(tables)));
    let out = play();
    ROM.set(None);
    out
}

pub fn rom_tables() -> Rc<RomTables> {
    ROM.with_borrow(|rom| rom.clone()).unwrap()
}

fn table_for(gen: u8, flag: &Value) -> Option<SpeciesTable> {
    if flag == "rom" {
        return Some(rom_tables().table.clone());
    }
    on(flag).then(|| odd_table(gen))
}

fn names_for(gen: u8, flag: &Value) -> Option<SpeciesNames> {
    if flag == "rom" {
        return rom_tables().names.clone();
    }
    on(flag).then(|| odd_names(gen)).flatten()
}

fn rules_for(gen: u8, family: Family) -> TradeRules {
    let rom = ROM.with_borrow(|rom| rom.as_ref().map(|rom| rom.rules.clone()));
    rom.unwrap_or_else(|| trade_evolution_rules_default(gen, family))
}

pub fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

pub fn golden(name: &str) -> Value {
    let path = root().join("tests/golden").join(name);
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

pub fn hex(raw: &[u8]) -> String {
    raw.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub fn unhex(text: &str) -> Vec<u8> {
    (0..text.len() / 2)
        .map(|at| u8::from_str_radix(&text[2 * at..2 * at + 2], 16).unwrap())
        .collect()
}

pub fn digest(raw: &[u8]) -> String {
    hex(&Sha256::digest(raw))[..24].to_string()
}

pub fn unsparse(value: &Value) -> Vec<u8> {
    let mut raw = vec![value["fill"].as_u64().unwrap() as u8; number(&value["len"]) as usize];
    for run in value["runs"].as_array().unwrap() {
        let at = number(&run[0]) as usize;
        let bytes = unhex(run[1].as_str().unwrap()).repeat(run[2].as_u64().unwrap_or(1) as usize);
        raw[at..at + bytes.len()].copy_from_slice(&bytes);
    }
    raw
}

pub fn brief(value: Value) -> Value {
    let text = dumps(&value);
    if text.chars().count() <= 160 {
        value
    } else {
        json!({"sha": digest(text.as_bytes()), "len": text.chars().count()})
    }
}

pub fn failure(error: &Error) -> Value {
    let (kind, told) = match error.kind {
        Kind::Value => ("Value", true),
        Kind::Key => ("Key", true),
        Kind::Struct => ("Struct", false),
        Kind::Index => ("Index", false),
        Kind::Type => ("Type", false),
        Kind::System => ("System", false),
    };
    json!({"err": kind, "msg": told.then_some(&error.message)})
}

pub fn number(value: &Value) -> i64 {
    value.as_i64().unwrap()
}

fn numbers(value: &Value) -> Vec<i64> {
    value.as_array().unwrap().iter().map(number).collect()
}

fn on(value: &Value) -> bool {
    value.as_bool().unwrap()
}

pub fn raw(save: &Save) -> &[u8] {
    match &save.body {
        Body::Gen2(save) => &save.raw,
        Body::Gen3(save) => &save.raw,
        Body::Gen4(save) => &save.raw,
        Body::Gen5(save) => &save.raw,
        Body::Ctr(save) => &save.raw,
    }
}

fn odd_table(gen: u8) -> SpeciesTable {
    base_table(gen)
        .iter()
        .filter(|(species, _)| *species % 17 != 0)
        .map(|(species, row)| {
            let mut row = *row;
            row[0] = ((u32::from(row[0]) + species) % 256) as u8;
            row[6] = ((u32::from(row[6]) + species) % 6) as u8;
            row[7] = (u32::from(row[7]) * 3 % 256) as u8;
            row[8] = (species % 256) as u8;
            row[10] = (species % 77) as u8;
            (*species, row)
        })
        .collect()
}

fn odd_pockets() -> ItemPockets {
    (1..900)
        .filter(|item| item % 3 != 0)
        .map(|item| (item, (item % 5) as u8))
        .collect()
}

fn odd_names(gen: u8) -> Option<SpeciesNames> {
    if gen > 5 {
        return None;
    }
    let bytes =
        |base: u32, a: u32, b: u32| RawName::Bytes(vec![(base + a) as u8, (base + b) as u8]);
    let codes =
        |base: u32, a: u32, b: u32| RawName::Codes(vec![(base + a) as u16, (base + b) as u16]);
    let names = (1..=dex_max(gen))
        .filter(|species| species % 13 != 0)
        .map(|species| {
            let (a, b) = (species % 26, species / 26);
            let name = match gen {
                2 => bytes(0x80, a, b),
                3 => bytes(0xBB, a, b),
                4 => codes(0x12B, a, b),
                _ => codes(65, a, b),
            };
            (species, name)
        })
        .collect();
    Some(names)
}

fn summary(save: &Save) -> Value {
    json!({
        "gen": save.gen(),
        "family": save.family().as_str(),
        "items": save.item_family().as_str(),
        "problems": save.problems,
        "readOnly": save.read_only,
    })
}

fn mons(list: &[Option<pklab_save::mon::Decoded>]) -> Value {
    list.iter()
        .map(|mon| mon.as_ref().map_or(Value::Null, |mon| mon.to_json()))
        .collect()
}

fn check_all(
    save: &Save,
    table: Option<&SpeciesTable>,
    pockets: Option<&ItemPockets>,
) -> Result<Value> {
    save.party()
        .iter()
        .chain(save.pc().0.iter().flatten())
        .map(|mon| check_mon(save.gen(), mon.as_ref(), table, pockets, save.family()))
        .collect::<Result<Vec<_>>>()
        .map(|found| json!(found))
}

fn apply(save: &mut Save, op: &[Value], old: &[u8]) -> Result<Value> {
    let gen = save.gen();
    let odd = |at: usize| table_for(gen, &op[at]);
    match op[0].as_str().unwrap() {
        "summary" => return Ok(summary(save)),
        "trainer" => return save.trainer().map(|trainer| trainer.to_json()),
        "party" => return Ok(mons(&save.party())),
        "pc" => {
            let (boxes, names) = save.pc();
            let boxes: Value = boxes.iter().map(|mons| self::mons(mons)).collect();
            return Ok(json!([boxes, names]));
        }
        "bag" => {
            let bag = save.bag()?;
            return Ok(bag.iter().map(|pocket| pocket.to_json()).collect());
        }
        "dex" => return save.dex().map(|dex| dex.to_json()),
        "check" => {
            return if op[1] == "rom" {
                let rom = rom_tables();
                check_all(save, Some(&rom.table), Some(&rom.pockets))
            } else if on(&op[1]) {
                check_all(save, Some(&odd_table(gen)), Some(&odd_pockets()))
            } else {
                let pockets = item_pockets_default(save.item_family());
                check_all(save, Some(base_table(gen)), Some(&pockets))
            }
        }
        "check_plain" => return check_all(save, None, None),
        "export" => {
            let data = save.export_mon(Where::from_json(&op[1])?)?;
            return Ok(json!(data.map(|data| hex(&data))));
        }
        "badges" => match &save.body {
            Body::Gen5(save) => return save.badge_mask().map(Value::from),
            _ => panic!("badges"),
        },
        "save" => {
            let out = save.to_bytes(old)?;
            let again = Save::open(&out, op[1].as_str())?;
            return Ok(json!([digest(&out), out.len(), summary(&again)]));
        }
        "threshold" => save.shiny_threshold = number(&op[1]) as u32,
        "money" => save.set_money(number(&op[1]))?,
        "edit" => save.edit_mon(
            Where::from_json(&op[1])?,
            &Changes::from_json(&op[2])?,
            odd(3).as_ref(),
        )?,
        "set_bag" => save.set_bag(&wanted_from_json(&op[1])?)?,
        "set_dex" => save.set_dex(&numbers(&op[1]), &numbers(&op[2]), odd(3).as_ref())?,
        "remove" => save.remove_mon(Where::from_json(&op[1])?)?,
        "import" => save.import_mon(
            Where::from_json(&op[1])?,
            &unhex(op[2].as_str().unwrap()),
            odd(3).as_ref(),
        )?,
        "create" => {
            let wanted = NewMon {
                species: number(&op[2]),
                level: number(&op[3]),
                nature: number(&op[4]),
                shiny: on(&op[5]),
                moves: numbers(&op[6]),
                ivs: op[7].is_array().then(|| numbers(&op[7])),
                today: TODAY,
            };
            let mut rng = PyRandom::from_int(op[8].as_u64().unwrap());
            let names = names_for(gen, &op[9]);
            save.create_mon(
                Where::from_json(&op[1])?,
                &wanted,
                odd(9).as_ref(),
                names.as_ref(),
                &mut rng,
            )?;
        }
        "trade" => {
            let rules = rules_for(gen, save.family());
            let table = odd(5);
            let names = names_for(gen, &op[5]);
            save.trade_evolve(
                Where::from_json(&op[1])?,
                (number(&op[2]) as u32, number(&op[3]) as u32),
                &Changes::from_json(&op[4])?,
                &rules,
                table.as_ref().unwrap_or(base_table(gen)),
                names.as_ref(),
            )?;
        }
        other => panic!("{other}"),
    }
    Ok(Value::from(digest(raw(save))))
}

pub fn run(raw: &[u8], key: Option<&str>, ops: &[Value]) -> Vec<Value> {
    let mut save = match Save::open(raw, key) {
        Ok(save) => save,
        Err(error) => return vec![failure(&error)],
    };
    ops.iter()
        .map(|op| {
            let op = op.as_array().unwrap();
            let mut next = save.clone();
            match apply(&mut next, op, raw) {
                Ok(value) => {
                    if op[0] != "save" {
                        save = next;
                    }
                    json!({"ok": brief(value)})
                }
                Err(error) => failure(&error),
            }
        })
        .collect()
}

fn is_refusal(got: &Value) -> bool {
    *got == failure(&Error::value("Emplacement du Pok\u{e9}mon invalide"))
}

pub fn compare(name: &str, raw: &[u8], runs: &[Value], problems: &mut Vec<String>) -> usize {
    let mut count = 0;
    for case in runs {
        let ops = case["ops"].as_array().unwrap();
        let wanted = case["out"].as_array().unwrap();
        let got = run(raw, case["key"].as_str(), ops);
        assert_eq!(got.len(), wanted.len(), "{name} {}", case["key"]);
        for (at, (got, wanted)) in got.iter().zip(wanted).enumerate() {
            let is_refused = is_refusal(got) && wanted.get("err").is_some();
            if got != wanted && !is_refused {
                let op = ops.get(at).map(|op| op.to_string()).unwrap_or_default();
                let op: String = op.chars().take(400).collect();
                problems.push(format!(
                    "{name} {} #{at} {op}\n  rust   {got}\n  python {wanted}",
                    case["key"]
                ));
                break;
            }
            count += 1;
        }
    }
    count
}

pub fn in_parallel<T: Sync, R: Send>(items: &[T], play: impl Fn(usize, &T) -> R + Sync) -> Vec<R> {
    let workers = std::thread::available_parallelism().map_or(4, usize::from);
    let next = AtomicUsize::new(0);
    let work = || {
        let mut done = Vec::new();
        loop {
            let at = next.fetch_add(1, Ordering::Relaxed);
            let Some(item) = items.get(at) else {
                return done;
            };
            done.push((at, play(at, item)));
        }
    };
    let mut all: Vec<(usize, R)> = std::thread::scope(|scope| {
        let threads: Vec<_> = (0..workers).map(|_| scope.spawn(work)).collect();
        threads
            .into_iter()
            .flat_map(|thread| thread.join().unwrap())
            .collect()
    });
    all.sort_by_key(|(at, _)| *at);
    all.into_iter().map(|(_, result)| result).collect()
}

pub fn report(problems: &[String], count: usize) {
    println!("{count} op\u{e9}rations identiques");
    assert!(
        problems.is_empty(),
        "{} \u{e9}carts, {count} op\u{e9}rations identiques\n{}",
        problems.len(),
        problems[..problems.len().min(12)].join("\n")
    );
}
