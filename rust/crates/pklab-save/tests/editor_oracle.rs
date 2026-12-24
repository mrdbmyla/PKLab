mod common;

use common::repair::family;
use common::{brief, compare, golden, hex, number, report, unsparse};
use pklab_save::data::{
    exp_for_level, gen3_national, item_pockets_default, trade_evolution_rules_default,
};
use pklab_save::text;
use serde_json::{json, Value};

#[test]
fn every_synthetic_save_behaves_like_python() {
    let mut problems = Vec::new();
    let mut count = 0;
    for case in golden("editor.json").as_array().unwrap() {
        let raw = unsparse(&case["raw"]);
        let name = case["name"].as_str().unwrap();
        count += compare(name, &raw, case["runs"].as_array().unwrap(), &mut problems);
    }
    report(&problems, count);
}

#[test]
fn characters_levels_and_species_match_python() {
    let wanted = golden("small.json");
    for byte in 0..=255u8 {
        assert_eq!(text::gen2(&[byte]), wanted["codes2"][byte as usize]);
        assert_eq!(text::gen3(&[byte]), wanted["codes3"][byte as usize]);
    }
    for (internal, national) in wanted["national"].as_array().unwrap().iter().enumerate() {
        assert_eq!(json!(gen3_national(internal as u16)), *national);
    }
    for (growth, levels) in wanted["exp"].as_array().unwrap().iter().enumerate() {
        for (level, exp) in levels.as_array().unwrap().iter().enumerate() {
            let got = exp_for_level(growth as u8, level as u32);
            assert_eq!(json!(got), *exp, "{growth} {level}");
        }
    }
}

#[test]
fn names_and_nicknames_match_python() {
    let wanted = golden("small.json");
    for row in wanted["casefold"].as_array().unwrap() {
        assert_eq!(json!(text::casefold(row[0].as_str().unwrap())), row[1]);
    }
    for row in wanted["names"].as_array().unwrap() {
        let name = row[1].as_str().unwrap();
        let got = match number(&row[0]) {
            2 => text::encode_gen2(name),
            gen => text::encode_name(gen as u8, name),
        };
        assert_eq!(json!(hex(&got)), row[2], "{row}");
    }
    for row in wanted["nicknames"].as_array().unwrap() {
        let got = match text::encode_nickname(number(&row[0]) as u8, row[1].as_str().unwrap()) {
            Ok(name) => json!(hex(&name)),
            Err(error) => json!({"msg": error.message}),
        };
        assert_eq!(got, row[2], "{row}");
    }
}

#[test]
fn pockets_and_trade_rules_match_python() {
    let wanted = golden("small.json");
    for (name, pockets) in wanted["pockets"].as_object().unwrap() {
        let got: Vec<_> = item_pockets_default(family(name)).into_iter().collect();
        assert_eq!(brief(json!(got)), *pockets, "{name}");
    }
    for row in wanted["rules"].as_array().unwrap() {
        let family = family(row[1].as_str().unwrap());
        let rules = trade_evolution_rules_default(number(&row[0]) as u8, family);
        let got: Vec<Value> = rules.iter().map(|(from, to)| json!([from, to])).collect();
        assert_eq!(json!(got), row[2], "{row}");
    }
}
