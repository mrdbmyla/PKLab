mod support;

use pklab_rom::capture::{
    chance3, chance_modern, odds_with, percent, species, Fighter, Gender, Species, Throw,
};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeSet, HashMap};
use std::path::Path;
use support::{hex, root, sha};

fn golden() -> Value {
    let path = root().join("rust/crates/pklab-rom/tests/golden/capture.json");
    serde_json::from_slice(&std::fs::read(path).expect("golden")).expect("json")
}

fn bits(value: &Value) -> Value {
    match value {
        Value::Number(n) if n.is_f64() => {
            format!("f{:016x}", n.as_f64().expect("nombre").to_bits()).into()
        }
        Value::Array(list) => list.iter().map(bits).collect(),
        Value::Object(map) => {
            let shown: Map<_, _> = map.iter().map(|(k, v)| (k.clone(), bits(v))).collect();
            shown.into()
        }
        other => other.clone(),
    }
}

fn number<T: TryFrom<u64>>(value: &Value) -> Option<T> {
    value.as_u64().and_then(|n| T::try_from(n).ok())
}

fn need<T: TryFrom<u64>>(value: &Value) -> T {
    number(value).expect("nombre")
}

fn fighter(value: &Value) -> Fighter {
    Fighter {
        species: need(&value["species"]),
        level: number(&value["level"]),
        form: need(&value["form"]),
        pid: number(&value["pid"]),
        attack_speed: value["dvs"].as_array().map(|d| (need(&d[0]), need(&d[1]))),
        gender: value["gender"].as_str().map(|sex| match sex {
            "M" => Gender::Male,
            _ => Gender::Female,
        }),
    }
}

fn played(case: &Value) -> Value {
    let known: HashMap<u16, Species> = case["known"]
        .as_array()
        .expect("espèces")
        .iter()
        .map(|row| {
            let byte = |k: usize| need(&row[k]);
            let species = Species {
                rate: byte(1),
                types: [byte(2), byte(3)],
                speed: byte(4),
                gender: byte(5),
            };
            (need(&row[0]), species)
        })
        .collect();
    let foe = fighter(&case["foe"]);
    let owned = case["owned"].as_array().map(|owned| {
        let count: u16 = need(&owned[0]);
        let mut all: BTreeSet<u16> = (1000..1000 + count).collect();
        if owned[1] == true {
            all.insert(foe.species);
        }
        all
    });
    let balls: Option<Vec<(u16, u16)>> = case["balls"].as_array().map(|balls| {
        let row = |ball: &Value| (need(&ball[0]), need(&ball[1]));
        balls.iter().map(row).collect()
    });
    let throw = Throw {
        gen: need(&case["gen"]),
        game: case["game"].as_str().expect("jeu"),
        rom: None,
        foe,
        hp: need(&case["hp"]),
        hp_max: need(&case["hpMax"]),
        lead: case["lead"].is_object().then(|| fighter(&case["lead"])),
        status: need(&case["status"]),
        balls: balls.as_deref(),
        owned: owned.as_ref(),
        turns: number(&case["turns"]),
        fishing: case["fishing"].as_bool(),
        contest: case["contest"] == true,
        safari: case["safari"] == true,
        underwater: case["underwater"].as_bool(),
        encounters: case["encounters"].as_object(),
        cave: case["cave"].as_bool(),
        hour: need(&case["hour"]),
        month: need(&case["month"]),
    };
    match odds_with(&throw, |number| Ok(known.get(&number).copied())) {
        Ok(odds) => bits(&json!(odds)),
        Err(_) => "error".into(),
    }
}

#[test]
fn every_ball_has_the_same_chance_as_in_python() {
    let golden = golden();
    let cases = golden["cases"].as_array().expect("cas");
    assert!(cases.len() >= 1500);
    let full = std::env::var_os("PKLAB_CAPTURE_FULL");
    let full: Option<Value> = full
        .map(|path| serde_json::from_slice(&std::fs::read(path).expect("complet")).expect("json"));
    let mut wrong = 0;
    for (i, case) in cases.iter().enumerate() {
        let found = played(case);
        if sha(found.to_string().as_bytes()) != case["sha"] {
            wrong += 1;
            if let Some(full) = full.as_ref().filter(|_| wrong < 6) {
                println!("cas {i} : {case}\n  voulu {}\n  trouvé {found}", full[i]);
            }
        }
    }
    assert_eq!(wrong, 0, "cas différents sur {}", cases.len());
}

struct Python(Vec<u32>, usize);

impl Python {
    fn seeded(seed: u32) -> Self {
        let mut s = vec![19_650_218_u32; 1];
        for i in 1..624_u32 {
            let last = s[i as usize - 1];
            s.push(
                (last ^ last >> 30)
                    .wrapping_mul(1_812_433_253)
                    .wrapping_add(i),
            );
        }
        let mix =
            |s: &[u32], i: usize, by: u32| s[i] ^ (s[i - 1] ^ s[i - 1] >> 30).wrapping_mul(by);
        let mut i = 1;
        for _ in 0..624 {
            s[i] = mix(&s, i, 1_664_525).wrapping_add(seed);
            i += 1;
            if i == 624 {
                (s[0], i) = (s[623], 1);
            }
        }
        for _ in 0..623 {
            s[i] = mix(&s, i, 1_566_083_941).wrapping_sub(i as u32);
            i += 1;
            if i == 624 {
                (s[0], i) = (s[623], 1);
            }
        }
        s[0] = 0x8000_0000;
        Self(s, 624)
    }

    fn word(&mut self) -> u32 {
        if self.1 == 624 {
            for k in 0..624 {
                let y = self.0[k] & 0x8000_0000 | self.0[(k + 1) % 624] & 0x7FFF_FFFF;
                let odd = if y & 1 == 1 { 0x9908_B0DF } else { 0 };
                self.0[k] = self.0[(k + 397) % 624] ^ y >> 1 ^ odd;
            }
            self.1 = 0;
        }
        let mut y = self.0[self.1];
        self.1 += 1;
        y ^= y >> 11;
        y ^= y << 7 & 0x9D2C_5680;
        y ^= y << 15 & 0xEFC6_0000;
        y ^ y >> 18
    }

    fn random(&mut self) -> f64 {
        let (a, b) = (self.word() >> 5, self.word() >> 6);
        (f64::from(a) * 67_108_864.0 + f64::from(b)) / 9_007_199_254_740_992.0
    }
}

fn total(values: impl Iterator<Item = f64>) -> String {
    let mut sum = Sha256::new();
    values.for_each(|value| sum.update(value.to_le_bytes()));
    hex(&sum.finalize())
}

#[test]
fn formulas_give_the_same_bits_on_the_whole_range() {
    let golden = &golden()["sweep"];
    let mut third = Vec::new();
    for rate in 0..256 {
        for tenths in [10, 15, 20, 30, 35, 40] {
            for hp in [0, 1, 77, 150, 300] {
                third.extend(
                    [0, 1, 8].map(|status| percent(chance3(rate, tenths, hp, 300, status))),
                );
            }
        }
    }
    assert_eq!(total(third.into_iter()), golden["third"]);
    for caught in [
        None,
        Some(0),
        Some(31),
        Some(151),
        Some(301),
        Some(451),
        Some(601),
    ] {
        let name = caught.map_or("None".into(), |caught: usize| caught.to_string());
        let step = if matches!(caught, None | Some(601)) {
            1
        } else {
            7
        };
        let fifth = (0..255 * 4096 + 2).step_by(step);
        let fifth = fifth.map(|x| percent(chance_modern(5, f64::from(x) / 4096.0, caught)));
        assert_eq!(total(fifth), golden[format!("fifth {name}")], "{name}");
        let mut rng = Python::seeded(7);
        let sixth = (0..300_000).map(|_| percent(chance_modern(6, rng.random() * 256.0, caught)));
        assert_eq!(total(sixth), golden[format!("sixth {name}")], "{name}");
    }
    let parts = [(257, 256), (1001, 1000), (65537, 65536)];
    let parts = parts
        .into_iter()
        .flat_map(|(count, by)| (0..count).map(move |n| (n, by)));
    let shown = parts.map(|(n, by)| percent(f64::from(n) / f64::from(by)));
    assert_eq!(total(shown), golden["percent"]);
}

#[test]
fn rom_tables_are_the_same() {
    let golden = golden();
    let roms = golden["roms"].as_array().expect("ROMs");
    assert!(roms.len() >= 17);
    for row in roms {
        let short = row["rom"].as_str().expect("nom");
        let bench = root().join("_3dstest");
        let path = bench.join(short);
        if !path.exists() && (short.starts_with("rust_proto") || !bench.exists()) {
            println!("{short} : effacée, sautée (gen_rom_capture.py roms la recrée)");
            continue;
        }
        assert!(path.exists(), "{short} absente");
        let (gen, game) = (need(&row["gen"]), row["game"].as_str().expect("jeu"));
        let mut rows = Vec::new();
        for n in 0..1000_u16 {
            let known = species(gen, Some(&path), game, n).expect("table");
            if let Some(s) = known {
                rows.push(json!([
                    n, s.rate, s.types[0], s.types[1], s.speed, s.gender
                ]));
            }
        }
        assert_eq!(
            rows.len() as u64,
            row["count"].as_u64().unwrap_or(0),
            "{short}"
        );
        if !rows.is_empty() {
            let text = Value::from(rows).to_string();
            assert_eq!(sha(text.as_bytes()), row["sha"], "{short}");
        }
        println!("{short} : identique");
    }
}

#[test]
fn unusable_roms_have_no_odds_and_the_first_reading_is_kept() {
    let folder = std::env::temp_dir().join(format!("pklab-capture-{}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("dossier");
    let cut = |name: &str, size: usize| {
        let path = folder.join(name);
        std::fs::write(&path, vec![0; size]).expect("fichier");
        path
    };
    for (gen, name, game) in [
        (2, "a.gbc", ""),
        (3, "a.gba", ""),
        (4, "a.nds", "POKEMON D"),
        (5, "b.nds", "POKEMON B2"),
        (5, "c.nds", "INCONNU"),
        (6, "a.3ds", "POKEMON X"),
        (7, "b.3ds", "POKEMON US"),
        (7, "c.3ds", ""),
    ] {
        let missing = folder.join(format!("absent-{name}"));
        assert_eq!(
            species(gen, Some(&missing), game, 1).expect("absente"),
            None
        );
        for size in [0, 11, 0x4000] {
            let path = cut(&format!("{size}-{name}"), size);
            assert_eq!(species(gen, Some(&path), game, 1).expect("vide"), None);
        }
        assert_eq!(species(gen, None, game, 1).expect("sans ROM"), None);
        assert_eq!(
            species(gen, Some(Path::new("")), game, 1).expect("vide"),
            None
        );
    }
    let path = folder.join("cache.gbc");
    let table = |rate: u8| {
        let mut rom = vec![0; 0x4000];
        for n in 1..=251_usize {
            rom[0x100 + 32 * (n - 1)] = n as u8;
            rom[0x100 + 32 * (n - 1) + 9] = rate;
        }
        rom
    };
    let rate = || {
        species(2, Some(&path), "", 5)
            .expect("table")
            .map(|s| s.rate)
    };
    std::fs::write(&path, table(45)).expect("fichier");
    assert_eq!(rate(), Some(45));
    std::fs::write(&path, table(90)).expect("fichier");
    assert_eq!(rate(), Some(45));
    std::fs::remove_dir_all(&folder).expect("nettoyage");
}
