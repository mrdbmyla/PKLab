mod common;

use common::repair::{check, family, patched};
use common::{
    brief, compare, digest, failure, in_parallel, number, report, root, with_rom, RomTables,
};
use pklab_save::data::{base_table, item_pockets_default, RawName, SpeciesNames, TradeRules};
use pklab_save::{rom, Family, Result};
use serde_json::{json, Map, Value};
use std::path::Path;

struct Facts(Map<String, Value>);

impl Facts {
    fn keep<T>(&mut self, name: &str, made: Result<T>, shape: impl Fn(&T) -> Value) -> Option<T> {
        let told = match &made {
            Ok(value) => json!({"ok": brief(shape(value))}),
            Err(error) => failure(error),
        };
        self.0.insert(name.to_string(), told);
        made.ok()
    }
}

fn shown(names: &SpeciesNames) -> Value {
    let row = |(species, name): (&u32, &RawName)| match name {
        RawName::Bytes(name) => json!([species, name]),
        RawName::Codes(name) => json!([species, name]),
    };
    names.iter().map(row).collect()
}

fn read(path: &Path, gen: u8, family: Family) -> (Value, RomTables) {
    let mut facts = Facts(Map::new());
    let table = facts.keep("species_table", rom::species_table(path), |t| {
        json!(t.iter().collect::<Vec<_>>())
    });
    let pockets = facts.keep("item_pockets", rom::item_pockets(path), |t| {
        json!(t.iter().collect::<Vec<_>>())
    });
    let names = facts.keep("species_names_raw", rom::species_names_raw(path), |names| {
        names.as_ref().map_or(Value::Null, shown)
    });
    let rules = rom::trade_evolution_rules(Some(path), gen, family);
    let rules: Option<TradeRules> = facts.keep("trade_evolution_rules", rules, |t| {
        json!(t.iter().collect::<Vec<_>>())
    });
    if gen > 5 {
        facts.keep("rom_family", rom::rom_family(path), |f| json!(f.as_str()));
        facts.keep("personal_rom", rom::personal_rom(path), |t| {
            json!(t.iter().collect::<Vec<_>>())
        });
    }
    if gen == 2 {
        let raw = std::fs::read(path).unwrap();
        facts.keep("base_stats_rom", rom::base_stats_rom(&raw), |t| {
            json!(t.iter().collect::<Vec<_>>())
        });
        facts.keep("item_pockets_rom", rom::item_pockets_rom(&raw), |t| {
            json!(t.iter().collect::<Vec<_>>())
        });
        facts.keep("species_names_rom", rom::species_names_rom(&raw), shown);
        facts.keep("moves_offset", rom::moves_offset(&raw), |at| json!(at));
        facts.keep("rom_game_key", Ok(rom::rom_game_key(&raw)), |key| {
            json!(key)
        });
    }
    let tables = RomTables {
        table: table.unwrap_or_else(|| base_table(gen).clone()),
        pockets: pockets.unwrap_or_else(|| item_pockets_default(family)),
        names: names.flatten(),
        rules: rules.unwrap_or_default(),
    };
    (Value::Object(facts.0), tables)
}

#[test]
fn real_roms_feed_the_editor_like_python() {
    let base = root().ancestors().find_map(|folder| {
        let base = folder.join("_3dstest");
        base.join("rust_proto/save/corpus_roms.json")
            .is_file()
            .then_some(base)
    });
    let Some(base) = base else {
        println!("corpus absent, test ignor\u{e9}");
        return;
    };
    let text = std::fs::read_to_string(base.join("rust_proto/save/corpus_roms.json")).unwrap();
    let cases: Value = serde_json::from_str(&text).unwrap();
    let done = in_parallel(cases.as_array().unwrap(), |_, case| {
        let short = case["rom"].as_str().unwrap();
        let path = base.join(short.replace('\\', "/"));
        if !path.is_file() {
            if short.starts_with("rust_proto") {
                println!("{short} : effac\u{e9}e, saut\u{e9}e (gen_save_rom.py la recr\u{e9}e)");
                return (0, vec![]);
            }
            return (0, vec![format!("{short} absente")]);
        }
        let (facts, tables) = read(
            &path,
            number(&case["gen"]) as u8,
            family(case["family"].as_str().unwrap()),
        );
        let mut problems = Vec::new();
        for (name, wanted) in case["facts"].as_object().unwrap() {
            if facts[name] != *wanted {
                problems.push(format!(
                    "{short} {name}\n  rust   {}\n  python {wanted}",
                    facts[name]
                ));
            }
        }
        let mut count = case["facts"].as_object().unwrap().len() - problems.len();
        with_rom(tables, || {
            for save in case["saves"].as_array().unwrap() {
                let raw =
                    std::fs::read(base.join(save["path"].as_str().unwrap().replace('\\', "/")))
                        .unwrap();
                assert_eq!(digest(&raw), save["sha"], "{}", save["path"]);
                let name = format!("{short} {}", save["path"]);
                count += compare(&name, &raw, save["runs"].as_array().unwrap(), &mut problems);
                let cases = save["cases"].as_array().unwrap();
                let before = problems.len();
                for case in cases {
                    check(&name, case, &patched(&raw, case), &mut problems);
                }
                count += cases.len() + before - problems.len();
            }
        });
        println!(
            "{short} : {count} identiques, {} \u{e9}carts",
            problems.len()
        );
        (count, problems)
    });
    let count = done.iter().map(|(count, _)| count).sum();
    let problems: Vec<String> = done.into_iter().flat_map(|(_, wrong)| wrong).collect();
    report(&problems, count);
}

#[test]
fn unreadable_roms_are_refused() {
    let folder = tempfile::tempdir().unwrap();
    for name in ["x.gbc", "x.gba", "x.nds", "x.3ds"] {
        let path = folder.path().join(name);
        for size in [None, Some(0), Some(16), Some(0x4000)] {
            if let Some(size) = size {
                std::fs::write(&path, vec![0; size]).unwrap();
            }
            assert!(rom::species_table(&path).is_err(), "{name}");
            assert!(rom::item_pockets(&path).is_err(), "{name}");
            assert_eq!(rom::species_names_raw(&path).is_ok(), name == "x.3ds");
            for (gen, family) in [
                (2, Family::C),
                (3, Family::E),
                (4, Family::Pt),
                (5, Family::Bw),
                (6, Family::Xy),
            ] {
                assert!(rom::trade_evolution_rules(Some(&path), gen, family).is_err());
                assert!(!rom::trade_evolution_rules(None, gen, family)
                    .unwrap()
                    .is_empty());
            }
        }
    }
    assert_eq!(rom::rom_game_key(&[0; 0x200]), None);
}
