mod common;

use common::repair::{check, patched};
use common::{compare, digest, in_parallel, report, root};
use serde_json::Value;
use std::collections::BTreeMap;

type Outcome = (usize, Vec<String>);

fn real_saves(name: &str, each: impl Fn(&str, &Value, &[u8]) -> Outcome + Sync) {
    let found = root().ancestors().find_map(|folder| {
        let base = folder.join("_3dstest");
        std::fs::read_to_string(base.join("rust_proto/save").join(name))
            .ok()
            .map(|text| (base, text))
    });
    let Some((base, text)) = found else {
        println!("corpus absent, test ignor\u{e9}");
        return;
    };
    let cases: Value = serde_json::from_str(&text).unwrap();
    let done = in_parallel(cases.as_array().unwrap(), |_, case| {
        let raw =
            std::fs::read(base.join(case["path"].as_str().unwrap().replace('\\', "/"))).ok()?;
        (digest(&raw) == case["sha"]).then(|| {
            let name = format!("{} {}", case["sha"], case["path"]);
            (case["gen"].to_string(), each(&name, case, &raw))
        })
    });
    let mut seen = BTreeMap::new();
    let (mut problems, mut count) = (Vec::new(), 0);
    for (gen, (same, wrong)) in done.into_iter().flatten() {
        *seen.entry(gen).or_insert(0) += 1;
        count += same;
        problems.extend(wrong);
    }
    println!("sauvegardes par g\u{e9}n\u{e9}ration : {seen:?}");
    report(&problems, count);
}

#[test]
fn real_saves_are_edited_like_python() {
    real_saves("corpus_editor.json", |name, case, raw| {
        let mut problems = Vec::new();
        let runs = case["runs"].as_array().unwrap();
        (compare(name, raw, runs, &mut problems), problems)
    });
}

#[test]
fn real_saves_are_repaired_like_python() {
    real_saves("corpus_repair.json", |name, case, raw| {
        let mut problems = Vec::new();
        let cases = case["cases"].as_array().unwrap();
        for case in cases {
            check(name, case, &patched(raw, case), &mut problems);
        }
        (cases.len() - problems.len(), problems)
    });
}

#[cfg(windows)]
#[test]
fn state_slots_are_where_python_puts_them() {
    use pklab_save::melonds_states::slot;
    use std::path::Path;

    let folder = root()
        .ancestors()
        .map(|folder| folder.join("_3dstest/rust_proto/save"))
        .find(|folder| folder.join("corpus_states.json").is_file());
    let Some(folder) = folder else {
        println!("corpus absent, test ignor\u{e9}");
        return;
    };
    let text = std::fs::read_to_string(folder.join("corpus_states.json")).unwrap();
    let cases: Value = serde_json::from_str(&text).unwrap();
    for case in cases.as_array().unwrap() {
        let rom = Path::new(case[0].as_str().unwrap());
        let found = slot(&folder.join("states"), rom, true).unwrap().unwrap();
        assert_eq!(found, Path::new(case[1].as_str().unwrap()), "{case}");
    }
}
