use pklab_live::live::{Host, Place, Throw};
use pklab_live::minimap;
use pklab_live::mon::{Genes, Mon, Sex, Spread};
use pklab_live::nds::maps4;
use pklab_play::Station;
use serde_json::{json, Map, Value};
use std::collections::BTreeSet;
use std::path::Path;
use std::sync::{Arc, Mutex};

fn number<T: TryFrom<u64>>(value: &Value) -> Option<T> {
    value.as_u64().and_then(|value| T::try_from(value).ok())
}

fn mon(value: &Value) -> Mon {
    let sex = match value["gender"].as_str() {
        Some("M") => Some(Sex::Male),
        Some("F") => Some(Sex::Female),
        _ => None,
    };
    let dvs = value.get("ivs").map(|dvs| {
        let one = |key: &str| number(&dvs[key]).unwrap();
        Genes::Dvs(Spread {
            atk: one("atk"),
            spe: one("spe"),
            ..Spread::default()
        })
    });
    Mon {
        species: number(&value["species"]).unwrap(),
        form: number(&value["form"]).unwrap_or(0),
        level: number(&value["level"]),
        hp: number(&value["hpCur"]).unwrap_or(0),
        hp_max: number(&value["hpMax"]),
        pid: number(&value["pid"]),
        genes: dvs,
        sex,
        ..Mon::default()
    }
}

fn set(value: &Value) -> Option<BTreeSet<u16>> {
    let list = value.as_array()?;
    Some(list.iter().filter_map(number).collect())
}

#[test]
#[ignore = "lit PKLAB_CATCH, écrit par rust/oracle/live_catch.py, et des ROMs locales"]
fn same_odds_and_maps_as_python() {
    let path = std::env::var("PKLAB_CATCH").unwrap();
    let data: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    let base = Path::new(data["base"].as_str().unwrap());
    let (mut odds, mut maps, mut gaps) = (0, 0, vec![]);
    for group in data["groups"].as_array().unwrap() {
        let game = group["game"].as_str().unwrap();
        let rom = Path::new(group["rom"].as_str().unwrap());
        let offline = |_: &str| Err("hors ligne".to_string());
        let mut station = Station::new(base, Arc::new(offline), Arc::new(|_: &str| {}));
        station = station.with_rom(rom);
        let drawn: maps4::Maps = station.gen4_maps();
        for case in group["catches"].as_array().unwrap() {
            let (foe, lead) = (mon(&case["foe"]), &case["lead"]);
            let lead = (!lead.is_null()).then(|| mon(lead));
            let balls: Option<Vec<(u16, u16)>> =
                serde_json::from_value(case["balls"].clone()).unwrap();
            let owned = set(&case["owned"]);
            let bundle = case["bundle"].as_object().unwrap().clone();
            let bundle = Arc::new(Mutex::new(bundle));
            let found = station.odds(&Throw {
                gen: number(&group["gen"]).unwrap(),
                game,
                foe: &foe,
                lead: lead.as_ref(),
                status: number(&case["status"]).unwrap(),
                balls: balls.as_ref(),
                owned: owned.as_ref(),
                turns: number(&case["turns"]),
                fishing: case["fish"].as_bool(),
                contest: case["contest"] == true,
                safari: case["safari"] == true,
                underwater: case["bundle"].get("underwater").cloned(),
                bundle: Some(&bundle),
                clock: serde_json::from_value(case["clock"].clone()).unwrap(),
                shift: None,
            });
            odds += 1;
            let found = json!(found.unwrap());
            if found != case["want"] {
                gaps.push(format!("{game} chances\n  {case}\n  {found}"));
            }
        }
        for case in group["maps"].as_array().unwrap() {
            let at = |key: &str| case[key].as_i64().unwrap() as i32;
            let place = Place {
                x: at("x"),
                y: at("y"),
                group: 0,
                map: 0,
            };
            let source: &Map<String, Value> = case["bundle"].as_object().unwrap();
            let owned = set(&case["owned"]);
            let hour = number(&case["hour"]).unwrap();
            let found = minimap::shown(source, place, &drawn, hour, owned.as_ref()).unwrap();
            maps += 1;
            if Value::from(found.clone()) != case["want"] {
                let found = Value::from(found);
                gaps.push(format!("{game} carte\n  {case}\n  {found}"));
            }
        }
    }
    for gap in gaps.iter().take(6) {
        println!("{}", gap.chars().take(3000).collect::<String>());
    }
    println!("{odds} chances, {maps} cartes, {} écarts", gaps.len());
    assert!(odds > 0 && maps > 0 && gaps.is_empty());
}
