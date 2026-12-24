mod common;

use common::repair::{check, load};
use common::{brief, in_parallel, number, report};
use pklab_save::copies::list_copies;
use pklab_save::Context;
use serde_json::{json, Value};

fn listed(case: &Value, raws: &[Vec<u8>]) -> Value {
    let folder = tempfile::tempdir().unwrap();
    for (name, at) in case["files"].as_object().unwrap() {
        std::fs::write(folder.path().join(name), &raws[number(at) as usize]).unwrap();
    }
    let context = Context {
        key: case["key"].as_str(),
        ..Context::default()
    };
    let path = folder.path().join(case["save"].as_str().unwrap());
    let mut out = list_copies(&path, &context).unwrap().to_json();
    let rows = out["copies"].as_array_mut().unwrap();
    for row in rows.iter_mut() {
        let fields = row.as_object_mut().unwrap();
        fields.shift_remove("date");
        fields.sort_keys();
    }
    rows.sort_by_key(|row| row["name"].as_str().unwrap().to_string());
    brief(out)
}

#[test]
fn diagnosis_repair_conversion_and_copies_match_python() {
    let raws = load();
    let play = |at: usize, case: &Value| {
        let mut problems = Vec::new();
        if case["op"] == "copies" {
            let got = listed(case, &raws.list);
            if got != case["out"] {
                problems.push(format!("#{at}\n  rust   {got}\n  python {}", case["out"]));
            }
        } else {
            let raw = &raws.list[number(&case["raw"]) as usize];
            check(&format!("#{at}"), case, raw, &mut problems);
        }
        problems
    };
    let problems = in_parallel(&raws.cases, play).concat();
    report(&problems, raws.cases.len() - problems.len());
    assert!(json!(raws.cases.len()).as_u64() > Some(1000));
}
