mod support;

use pklab_rom::ctr::disk::Disk;
use pklab_rom::ctr::{self, code, Azahar};
use pklab_rom::{randomize_bytes, Output, Res, Resources};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use support::{hex, resources, rom_path, root, sha};

const PAGE: u64 = 0x1000;

fn pages(disk: &Disk) -> String {
    let mut touched = BTreeSet::new();
    for (at, data) in disk.edits() {
        if !data.is_empty() {
            touched.extend(at / PAGE..=(at + data.len() as u64 - 1) / PAGE);
        }
    }
    let mut sum = Sha256::new();
    for page in touched {
        let new = disk.read(page * PAGE, PAGE).expect("page");
        if new != disk.original(page * PAGE, PAGE).expect("page") {
            sum.update(page.to_le_bytes());
            sum.update(new);
        }
    }
    hex(&sum.finalize())
}

struct Made {
    out: Output,
    rom: String,
    ips: Option<String>,
}

fn make(
    res: &Resources,
    src: &Path,
    rom: &[u8],
    options: &Value,
    fiche: Option<Value>,
) -> Res<Made> {
    if src.extension().is_some_and(|e| e == "3ds") {
        let azahar = Azahar {
            folder: Path::new("Z:\\azahar"),
            used: &[],
        };
        let plan = ctr::plan(res, src, Disk::open(src)?, options, fiche, &azahar)?;
        let ips = code::ips(None, &plan.ips)?;
        return Ok(Made {
            rom: pages(&plan.cart.disk),
            ips: (!plan.ips.is_empty()).then(|| sha(&ips)),
            out: plan.out,
        });
    }
    let out = randomize_bytes(res, src, rom.to_vec(), options, fiche)?;
    Ok(Made {
        rom: sha(&out.rom),
        ips: None,
        out,
    })
}

fn differences(case: &Value, rom: &[u8]) -> Vec<String> {
    let text = |key: &str| case[key].as_str().unwrap_or_default();
    let mut options = case["options"].clone();
    options["seed"] = case["seed"].clone();
    let fiche = case["vg"].as_u64().map(|vg| {
        let path = root().join(format!("data/fiche/vg_{vg}.json"));
        serde_json::from_slice(&std::fs::read(path).expect("fiche")).expect("fiche")
    });
    let res = resources(text("lang"));
    let src = rom_path(text("rom"));
    match (
        make(&res, &src, rom, &options, fiche),
        case["error"].as_str(),
    ) {
        (Err(_), Some(_)) => Vec::new(),
        (Err(error), None) => vec![format!("erreur Rust : {error}")],
        (Ok(_), Some(error)) => vec![format!("erreur Python : {error}")],
        (Ok(made), None) => {
            let out = made.out;
            if let Ok(path) = std::env::var("PKLAB_DUMP") {
                std::fs::write(format!("{path}.rom"), &out.rom).expect("copie");
                std::fs::write(format!("{path}.txt"), &out.report).expect("copie");
            }
            let mut bad = Vec::new();
            let fiche = out.fiche.map(|f| Value::Object(f).to_string());
            let mut check = |key: &str, sum: Option<String>| {
                if sum.as_deref() != case["sha256"][key].as_str() {
                    bad.push(key.to_string());
                }
            };
            check("rom", Some(made.rom));
            check("ips", made.ips);
            check("json", fiche.map(|f| sha(f.as_bytes())));
            check("txt", Some(sha(out.report.as_bytes())));
            let wanted = case["summary"]["changes"].as_array();
            let wanted: Vec<&str> = wanted
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .collect();
            if wanted != out.summary.changes {
                let at = wanted
                    .iter()
                    .zip(&out.summary.changes)
                    .position(|(a, b)| a != b);
                let at = at.unwrap_or(wanted.len().min(out.summary.changes.len()));
                bad.push(format!(
                    "journal {at} : {:?} / {:?}",
                    wanted.get(at),
                    out.summary.changes.get(at)
                ));
            }
            bad
        }
    }
}

fn follow(case: &mut Value, changed: &Value) {
    let text = |key: &str| case[key].as_str().unwrap_or_default();
    let key = format!("{} {} {}", text("case"), case["seed"], text("lang"));
    let Some(entry) = changed.get(&key) else {
        return;
    };
    for sum in ["rom", "txt"] {
        if entry[sum].is_string() {
            case["sha256"][sum] = entry[sum].clone();
        }
    }
    let Some(journal) = case["summary"]["changes"].as_array_mut() else {
        return;
    };
    for edit in entry["journal"].as_array().into_iter().flatten().rev() {
        let at = edit[0].as_u64().expect("position") as usize;
        let gone = edit[1].as_u64().expect("retrait") as usize;
        let added = edit[2].as_array().expect("ajout").clone();
        journal.splice(at..at + gone, added);
    }
}

fn run(name: &str) {
    let path = root().join(format!("_3dstest/rust_proto/rom/corpus_{name}.jsonl"));
    let place = rom_path(name);
    let whole = place.extension().is_some_and(|e| e != "3ds");
    let rom = if whole {
        std::fs::read(&place).ok()
    } else {
        place.is_file().then(Vec::new)
    };
    let (Ok(text), Some(rom)) = (std::fs::read_to_string(path), rom) else {
        return;
    };
    let wanted = std::env::var("PKLAB_CORPUS").unwrap_or_default();
    let mut cases: Vec<Value> = text
        .lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect();
    cases.sort_by_key(|c| c["case"].to_string());
    let changed: Value =
        serde_json::from_str(include_str!("corpus_rust.json")).expect("surcharges");
    for case in &mut cases {
        follow(case, &changed["cas"][name]);
    }
    let chosen: Vec<&Value> = cases
        .iter()
        .filter(|c| match wanted.as_str() {
            "" => matches!(c["case"].as_str(), Some("tout3" | "hardcore") if c["seed"] != 1),
            "tout" => true,
            other => c["case"] == other,
        })
        .collect();
    let next = AtomicUsize::new(0);
    let failed = Mutex::new(BTreeMap::new());
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                while let Some(case) = chosen.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let bad = differences(case, &rom);
                    if !bad.is_empty() {
                        let key = format!("{} {} {}", case["case"], case["seed"], case["lang"]);
                        failed.lock().expect("verrou").insert(key, bad);
                    }
                }
            });
        }
    });
    let failed = failed.into_inner().expect("verrou");
    println!(
        "{name} : {}/{} identiques",
        chosen.len() - failed.len(),
        chosen.len()
    );
    let shown: Vec<String> = failed.iter().map(|(k, v)| format!("{k} : {v:?}")).collect();
    assert!(failed.is_empty(), "{}", shown.join("\n"));
}

macro_rules! corpus {
    ($($name:ident)*) => { $(#[test] #[allow(non_snake_case)] fn $name() { run(stringify!($name).trim_start_matches("rom_")); })* };
}

corpus!(rom_dp rom_pt rom_ss rom_or rom_ag rom_cr rom_bw rom_b2 rom_em rom_rf rom_ru rom_sa rom_vf rom_Y rom_RO rom_S rom_US);
