use super::{
    brief, digest, failure, golden, number, odd_pockets, odd_table, rom_tables, unhex, unsparse,
};
use pklab_save::convert::analyse;
use pklab_save::data::{base_table, item_pockets_default, ItemPockets, SpeciesTable};
use pklab_save::diagnose::diagnose_bytes;
use pklab_save::repair::repair_bytes;
use pklab_save::{Context, Family};
use serde_json::{json, Value};
use std::collections::BTreeMap;

pub const FAMILIES: [Family; 14] = [
    Family::C,
    Family::Gs,
    Family::Frlg,
    Family::Rs,
    Family::E,
    Family::Dp,
    Family::Pt,
    Family::Hgss,
    Family::Bw,
    Family::B2w2,
    Family::Xy,
    Family::Oras,
    Family::Sm,
    Family::Usum,
];

pub fn family(name: &str) -> Family {
    *FAMILIES
        .iter()
        .chain(&[Family::Rse])
        .find(|family| family.as_str() == name)
        .unwrap()
}

pub struct Raws {
    pub list: Vec<Vec<u8>>,
    pub fixtures: BTreeMap<String, usize>,
    pub cases: Vec<Value>,
}

pub fn patched(base: &[u8], spec: &Value) -> Vec<u8> {
    let mut raw = base[..number(&spec["len"]) as usize].to_vec();
    for change in spec["patch"].as_array().unwrap() {
        raw[number(&change[0]) as usize] = unhex(change[1].as_str().unwrap())[0];
    }
    if spec["tail"].is_object() {
        raw.extend(unsparse(&spec["tail"]));
    }
    raw
}

pub fn load() -> Raws {
    let samples: BTreeMap<String, Vec<u8>> = golden("editor.json")
        .as_array()
        .unwrap()
        .iter()
        .map(|case| {
            let name = case["name"].as_str().unwrap().to_string();
            (name, unsparse(&case["raw"]))
        })
        .collect();
    let all = golden("repair.json");
    let mut list: Vec<Vec<u8>> = Vec::new();
    for spec in all["raws"].as_array().unwrap() {
        list.push(if let Some(name) = spec["sample"].as_str() {
            samples[name].clone()
        } else if spec["base"].is_number() {
            let mut raw = unhex(spec["head"].as_str().unwrap());
            raw.extend(patched(&list[number(&spec["base"]) as usize], spec));
            raw
        } else {
            unsparse(spec)
        });
    }
    let fixtures = all["fixtures"]
        .as_object()
        .unwrap()
        .iter()
        .map(|(name, at)| (name.clone(), number(at) as usize))
        .collect();
    Raws {
        list,
        fixtures,
        cases: all["cases"].as_array().unwrap().clone(),
    }
}

impl Raws {
    pub fn fixture(&self, name: &str) -> &[u8] {
        &self.list[self.fixtures[name]]
    }
}

fn table(spec: &Value) -> Option<SpeciesTable> {
    if spec == "rom" {
        return Some(rom_tables().table.clone());
    }
    if let Some(rows) = spec.as_object() {
        let row = |(species, row): (&String, &Value)| {
            let row = std::array::from_fn(|at| number(&row[at]) as u8);
            (species.parse().unwrap(), row)
        };
        return Some(rows.iter().map(row).collect());
    }
    spec.as_i64().map(|gen| {
        if gen > 0 {
            base_table(gen as u8).clone()
        } else {
            odd_table(-gen as u8)
        }
    })
}

fn pockets(spec: &Value) -> Option<ItemPockets> {
    if spec == "rom" {
        return Some(rom_tables().pockets.clone());
    }
    if let Some(rows) = spec.as_object() {
        let row = |(item, code): (&String, &Value)| (item.parse().unwrap(), number(code) as u8);
        return Some(rows.iter().map(row).collect());
    }
    spec.as_str().map(|name| {
        if name == "odd" {
            odd_pockets()
        } else {
            item_pockets_default(family(name))
        }
    })
}

pub fn play(case: &Value, raw: &[u8]) -> Value {
    let (table, pockets) = (table(&case["table"]), pockets(&case["pockets"]));
    let context = Context {
        key: case["key"].as_str(),
        table: table.as_ref(),
        pockets: pockets.as_ref(),
    };
    match case["op"].as_str().unwrap() {
        "diagnose" => json!({"ok": brief(diagnose_bytes(raw, &context).to_json())}),
        "repair" => {
            let ids: Vec<&str> = case["ids"]
                .as_array()
                .unwrap()
                .iter()
                .map(|id| id.as_str().unwrap())
                .collect();
            match repair_bytes(raw, &ids, &context) {
                Ok((out, rep)) => json!({"ok": [digest(&out), brief(rep.to_json())]}),
                Err(error) => failure(&error),
            }
        }
        "analyse" => {
            let found = analyse(raw, &context);
            let mut told = found.to_json();
            told["out"] = json!(found.out.map(|out| json!([digest(&out), out.len()])));
            json!({"ok": brief(told)})
        }
        other => panic!("{other}"),
    }
}

pub fn check(name: &str, case: &Value, raw: &[u8], problems: &mut Vec<String>) {
    let got = play(case, raw);
    if got != case["out"] {
        let mut shown = case.clone();
        for field in ["patch", "tail", "out", "table"] {
            shown.as_object_mut().unwrap().remove(field);
        }
        problems.push(format!(
            "{name} {shown}\n  rust   {got}\n  python {}",
            case["out"]
        ));
    }
}
