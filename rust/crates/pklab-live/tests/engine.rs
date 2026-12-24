use flate2::read::GzDecoder;
use pklab_live::engine::{
    ability_and_nature, hidden_power, matchups, serialize_mon, species_data, Chart, Player,
    TypeOverrides,
};
use pklab_live::json::dumps;
use pklab_live::mon::{Genes, Mon, Spread};
use serde_json::{json, Value};
use sha1::{Digest, Sha1};
use std::io::Read;

fn digest(value: &Value) -> String {
    let digest = Sha1::digest(dumps(value));
    let text: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
    text[..16].into()
}

fn oracle() -> Value {
    let mut text = String::new();
    GzDecoder::new(&include_bytes!("data/live_engine.json.gz")[..])
        .read_to_string(&mut text)
        .unwrap();
    serde_json::from_str(&text).unwrap()
}

fn chart(name: &str) -> Chart {
    match name {
        "classic" => Chart::Classic,
        "modern" => Chart::Modern,
        "gen6" => Chart::Gen6,
        other => panic!("{other}"),
    }
}

fn whole(value: &Value) -> Option<u64> {
    value.as_u64()
}

fn byte(value: &Value) -> u8 {
    whole(value).unwrap().try_into().unwrap()
}

#[test]
fn species_types_and_abilities_are_those_of_python() {
    let oracle = oracle();
    let none = TypeOverrides::new();
    for (name, wanted) in oracle["species"].as_object().unwrap() {
        for (number, wanted) in (0..).zip(wanted.as_array().unwrap()) {
            let forms = (0..8).map(|form| {
                let kind = species_data(number, form, chart(name), &none);
                json!(kind.map(|kind| json!([kind.name, kind.first, kind.second])))
            });
            assert_eq!(*wanted, digest(&forms.collect()), "{name} {number}");
        }
    }
    for (name, wanted) in oracle["types"].as_object().unwrap() {
        for row in wanted.as_array().unwrap() {
            let second = (!row[1].is_null()).then(|| byte(&row[1]));
            let found = matchups(byte(&row[0]), second, chart(name));
            let found = json!([found.weak4, found.weak2, found.resist, found.immune]);
            assert_eq!(row[2], found, "{name} {row}");
        }
    }
    for (number, wanted) in (0..).zip(oracle["abilities"].as_array().unwrap()) {
        let pairs = (0..25).flat_map(|pid| [0, 1, 2].map(|slot| (pid, slot)));
        let rows = pairs.map(|(pid, slot)| json!(ability_and_nature(number, pid, slot)));
        assert_eq!(*wanted, digest(&rows.collect()), "{number}");
    }
}

fn spread(values: [u8; 6]) -> Spread {
    let [hp, atk, def, spa, spd, spe] = values;
    Spread {
        hp,
        atk,
        def,
        spa,
        spd,
        spe,
    }
}

#[test]
fn hidden_power_is_the_one_of_python() {
    let oracle = oracle();
    let pairs = (0..16).flat_map(|attack| (0..16).map(move |defence| (attack, defence)));
    for ((attack, defence), wanted) in pairs.zip(oracle["dvs"].as_array().unwrap()) {
        let rest = (0..16).flat_map(|speed| (0..16).map(move |special| (speed, special)));
        let rows = rest.map(|(speed, special)| {
            let dvs = spread([0, attack, defence, special, special, speed]);
            json!(hidden_power(Some(Genes::Dvs(dvs)), false))
        });
        assert_eq!(*wanted, digest(&rows.collect()), "{attack} {defence}");
    }
    for row in oracle["ivs"].as_array().unwrap() {
        let ivs = spread(std::array::from_fn(|i| byte(&row[0][i])));
        let found = hidden_power(Some(Genes::Ivs(ivs)), row[1] == true);
        assert_eq!(row[2], json!(found), "{row}");
    }
}

fn read_spread(raw: &Value) -> Option<Spread> {
    let raw = raw.as_object()?;
    let values = ["hp", "atk", "def", "spa", "spd", "spe"].map(|key| byte(&raw[key]));
    Some(spread(values))
}

#[test]
fn a_shown_pokemon_is_the_text_of_python() {
    let oracle = oracle();
    let cases = oracle["mons"].as_array().unwrap();
    for case in cases {
        let chart = chart(case[0].as_str().unwrap());
        let mut types = TypeOverrides::new();
        for (species, pair) in case[1].as_object().unwrap() {
            let second = (!pair[1].is_null()).then(|| byte(&pair[1]));
            types.insert(species.parse().unwrap(), (byte(&pair[0]), second));
        }
        let raw = &case[2];
        let known = |text: &'static str, key: &str| (raw[key] == text).then_some(text);
        let number = |key: &str| whole(&raw[key]);
        let mon = Mon {
            species: number("species").unwrap() as u16,
            form: byte(&raw["form"]),
            level: number("level").map(|level| level as u8),
            hp: number("hpCur").unwrap() as u16,
            hp_max: number("hpMax").map(|hp| hp as u16),
            ability: known("Pression", "ability"),
            nature: known("Hardi", "nature"),
            genes: read_spread(&raw["ivs"]).map(Genes::Ivs),
            evs: read_spread(&raw["evs"]),
            fixed_hidden_power: raw["hpFixedPower"] == true,
            pid: number("pid").map(|pid| pid as u32),
            shiny: raw["shiny"] == true,
            status: number("status").unwrap() as u32,
            ..Mon::default()
        };
        let party = case[3].as_array().unwrap().iter().zip(1..);
        let party: Vec<Player> = party
            .map(|(row, i)| {
                let (species, form) = (whole(&row[0]).unwrap() as u16, byte(&row[1]));
                Player {
                    label: i.to_string(),
                    mon: Mon {
                        species,
                        form,
                        ..Mon::default()
                    },
                    kind: species_data(species, form, chart, &types).unwrap(),
                }
            })
            .collect();
        let party = Some(party.as_slice()).filter(|party| !party.is_empty());
        let mut found = serialize_mon("Été", &mon, chart, &types, party);
        if let Some(found) = &mut found {
            found.insert("moves".into(), Value::Null);
            found.insert("pp".into(), Value::Null);
        }
        let mut wanted: Option<serde_json::Map<String, Value>> = case[4]
            .as_str()
            .map(|text| serde_json::from_str(text).unwrap());
        if let Some(wanted) = &mut wanted {
            wanted.entry("moves").or_insert(Value::Null);
            wanted.entry("pp").or_insert(Value::Null);
        }
        assert_eq!(wanted, found, "{raw}");
    }
}
