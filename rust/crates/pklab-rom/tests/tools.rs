mod support;

use pklab_rom::ctr::{self, code::exefs_code, disk::Disk, Azahar};
use pklab_rom::nds::text::Charmap;
use pklab_rom::rom_read::{self, RawName, SpeciesNames};
use pklab_rom::{bw2_coop_rom, rom_finder, shiny_patch, trade_rom, RomError};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Instant;
use support::{hex, resources, rom_path, root, sha};

type Made = Result<Value, RomError>;

fn azahar() -> Azahar<'static> {
    Azahar {
        folder: Path::new("Z:\\azahar"),
        used: &[],
    }
}

fn file_sha(path: &Path) -> String {
    let mut file = File::open(path).expect("fichier");
    let (mut sum, mut block) = (Sha256::new(), vec![0; 1 << 22]);
    loop {
        match file.read(&mut block).expect("lecture") {
            0 => return hex(&sum.finalize()),
            size => sum.update(&block[..size]),
        }
    }
}

fn outputs(work: &Path) -> Value {
    let (mut out, mut todo) = (BTreeMap::new(), vec![work.to_path_buf()]);
    while let Some(folder) = todo.pop() {
        for entry in std::fs::read_dir(&folder).expect("dossier") {
            let path = entry.expect("entrée").path();
            let short = path.strip_prefix(work).expect("dossier");
            let short = short.to_string_lossy().replace('\\', "/");
            if path.is_dir() {
                todo.push(path);
            } else if short.starts_with("out") {
                out.insert(short, file_sha(&path));
            }
        }
    }
    json!(out)
}

fn clean(work: &Path) {
    let _ = std::fs::remove_dir_all(work);
    std::fs::create_dir_all(work).expect("dossier");
}

fn fiche(name: &str) -> PathBuf {
    let vg = match name {
        "or" | "ag" => 3,
        "cr" => 4,
        "ru" | "sa" => 5,
        "em" => 6,
        "rf" | "vf" => 7,
        "dp" => 8,
        "pt" => 9,
        "ss" => 10,
        "bw" => 11,
        "b2" => 14,
        "Y" => 15,
        "RO" => 16,
        "S" => 17,
        _ => 18,
    };
    root().join(format!("data/fiche/vg_{vg}.json"))
}

fn names(names: Option<SpeciesNames>) -> Value {
    let shown = |name: &RawName| match name {
        RawName::Bytes(name) => json!(name),
        RawName::Codes(name) => json!(name),
    };
    let Some(names) = names else {
        return Value::Null;
    };
    let rows = names.iter().map(|(s, name)| (s.to_string(), shown(name)));
    Value::Object(rows.collect())
}

fn pikachu() -> Option<Vec<u16>> {
    Charmap::gen4().encode_last("PIKACHU")
}

fn run(case: &Value, code: &[u8], work: &Path) -> (Made, Option<Value>) {
    let name = case["rom"].as_str().expect("rom");
    let (path, arg) = (rom_path(name), &case["arg"]);
    let ext = path
        .extension()
        .expect("ext")
        .to_string_lossy()
        .into_owned();
    let out = work.join(format!("out.{ext}"));
    let game = rom_finder::identify_file(&path);
    let made = match case["kind"].as_str().expect("genre") {
        "identify" => Ok(json!(game)),
        "species" => rom_read::species_table(&path).map(|t| json!(t)),
        "pockets" => rom_read::item_pockets(&path, &root().join("data")).map(|t| json!(t)),
        "names" => rom_read::species_names_raw(&path, pikachu().as_deref()).map(names),
        "trades" => {
            let generation = arg.as_u64().expect("génération") as u8;
            rom_read::trade_evolution_rules(&path, generation).map(|t| json!(t))
        }
        "coop" => bw2_coop_rom::verified_bw2_rom(&path).map(|found| match found {
            None => Value::Null,
            Some(r) => json!([
                r.game,
                String::from_utf8_lossy(&r.code),
                r.field_marker,
                r.actor_template,
                r.spawn,
                r.move_,
                r.remove,
                r.field_bss,
                r.field_bss_size
            ]),
        }),
        "code" => Ok(sha(code).into()),
        "ctr_shiny" => shiny_patch::ctr_patch(code, arg.as_str().expect("chance"))
            .map(|(ips, odds)| json!([sha(&ips), odds.threshold, odds.label])),
        "shiny" => {
            clean(work);
            let src = work.join(format!("src.{ext}"));
            std::fs::copy(&path, &src).expect("copie");
            if arg[1] == true {
                std::fs::copy(fiche(name), work.join("src.pklab.json")).expect("copie");
            }
            let value = arg[0].as_str().expect("chance");
            let made = shiny_patch::make_shiny_rom(&src, &out, value, &azahar());
            return (made.map(Value::from), Some(outputs(work)));
        }
        "trade_rom" => {
            clean(work);
            let raw = std::fs::read(fiche(name)).expect("fiche");
            let Ok(Value::Object(fiche)) = serde_json::from_slice(&raw) else {
                panic!("fiche");
            };
            let game = game.expect("jeu").1;
            let made = trade_rom::make_trade_rom(&path, &out, game, fiche, &azahar());
            return (made.map(Value::from), Some(outputs(work)));
        }
        "ctr_random" => {
            clean(work);
            let raw = std::fs::read(fiche(name)).expect("fiche");
            let fiche = serde_json::from_slice(&raw).expect("fiche");
            let place = work.join("out_azahar");
            let azahar = Azahar {
                folder: &place,
                used: &[],
            };
            let start = Instant::now();
            let made =
                ctr::save::randomize(&resources("en"), &path, arg, Some(&out), fiche, &azahar);
            println!("{name} : {:?} / {} s", start.elapsed(), case["seconds"]);
            return (made.map(|m| json!(m.2.changes)), Some(outputs(work)));
        }
        other => panic!("{other}"),
    };
    (made, None)
}

#[test]
fn outils() {
    compare("outils");
}

#[test]
fn sorties_3ds_entieres() {
    compare("outils_3ds");
}

fn compare(list: &str) {
    let folder = root().join("_3dstest/rust_proto/rom");
    let Ok(text) = std::fs::read_to_string(folder.join(format!("{list}.jsonl"))) else {
        return;
    };
    let filter = std::env::var("PKLAB_CORPUS").unwrap_or_default();
    let work = folder.join(format!("{list}_rs"));
    let (mut failed, mut total, mut code) = (Vec::new(), 0, (String::new(), Vec::new()));
    for case in text.lines() {
        let case: Value = serde_json::from_str(case).expect("cas");
        let name = case["rom"].as_str().expect("rom").to_string();
        let kind = case["kind"].as_str().expect("genre");
        let heavy =
            matches!(kind, "shiny" | "trade_rom" | "ctr_random") || name == "S" || name == "US";
        let path = rom_path(&name);
        if !path.is_file() || heavy && filter.is_empty() {
            continue;
        }
        if kind == "code" && code.0 != name {
            let disk = Disk::open(&path).expect("rom");
            code = (name.clone(), exefs_code(&disk).expect("code"));
        }
        total += 1;
        let (made, files) = run(&case, &code.1, &work);
        let key = format!("{name} {kind} {}", case["arg"]);
        let key: String = key.chars().take(60).collect();
        let wanted = case["error"]
            .as_str()
            .and_then(|e| Some(e.split_once(": ")?.1));
        match (made, wanted) {
            (Ok(made), None) if made == case["ok"] => {}
            (Err(error), Some(wanted)) if error.to_string() == wanted => {}
            (made, _) => {
                let shown = match (&made, case["ok"].as_array()) {
                    (Ok(Value::Array(a)), Some(b)) if kind == "ctr_random" => {
                        let at = a.iter().zip(b).position(|(a, b)| a != b);
                        let at = at.unwrap_or(a.len().min(b.len()));
                        format!("{key} : journal {at} {:?} / {:?}", a.get(at), b.get(at))
                    }
                    _ => format!("{key} : {made:?} / {} {:?}", case["ok"], wanted),
                };
                failed.push(shown.chars().take(700).collect::<String>());
            }
        }
        if let Some(files) = files.filter(|files| *files != case["files"]) {
            failed.push(format!("{key} : {files} / {}", case["files"]));
        }
    }
    let _ = std::fs::remove_dir_all(work);
    println!("{list} : {}/{total}", total - failed.len());
    assert!(failed.is_empty(), "{}", failed.join("\n"));
}
