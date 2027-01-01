use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::fmt::Write;
use std::path::{Path, PathBuf};

fn load(path: &Path) -> Map<String, Value> {
    println!("cargo:rerun-if-changed={}", path.display());
    let text = std::fs::read_to_string(path)
        .unwrap_or_else(|error| panic!("{} : {error}", path.display()));
    match serde_json::from_str(&text) {
        Ok(Value::Object(map)) => map,
        _ => panic!("{} : JSON inattendu", path.display()),
    }
}

fn number(value: &Value) -> u64 {
    value.as_u64().expect("nombre attendu")
}

fn key(text: &str) -> u16 {
    text.parse().expect("cle numerique attendue")
}

fn byte_rows(map: &Value) -> String {
    let rows: BTreeMap<u16, u64> = map
        .as_object()
        .expect("objet attendu")
        .iter()
        .map(|(id, value)| (key(id), number(value)))
        .collect();
    rows.iter()
        .map(|(id, value)| format!("({id}, {value}u8),"))
        .collect()
}

fn base_stats(out: &mut String, data: &Path) {
    out.push_str("pub static BASE_STATS: &[(u8, &[(u32, [u8; 12])])] = &[\n");
    for (gen, table) in load(&data.join("base_stats.json")) {
        let rows: BTreeMap<u16, Vec<u64>> = table
            .as_object()
            .expect("objet attendu")
            .iter()
            .map(|(id, row)| {
                let row = row.as_array().expect("liste attendue");
                (key(id), row.iter().map(number).collect())
            })
            .collect();
        writeln!(out, "({gen}, &[").unwrap();
        for (id, row) in rows {
            writeln!(out, "({id}, {row:?}),").unwrap();
        }
        out.push_str("]),\n");
    }
    out.push_str("];\n");
}

fn charset(out: &mut String, data: &Path) {
    let mut codes = BTreeMap::new();
    let mut glyphs = BTreeMap::new();
    for (code, glyph) in load(&data.join("gen4_save_charset.json")) {
        let mut chars = glyph.as_str().expect("texte attendu").chars();
        let glyph = chars.next().expect("caractere attendu");
        assert!(chars.next().is_none(), "un seul caractere attendu");
        let code = key(&code);
        assert_ne!(code, 0xFFFF);
        codes.insert(code, glyph);
        glyphs.insert(glyph, code);
    }
    writeln!(
        out,
        "pub static GEN4_CHARS: &[(u16, char)] = &{:?};",
        codes.into_iter().collect::<Vec<_>>()
    )
    .unwrap();
    writeln!(
        out,
        "pub static GEN4_CODES: &[(char, u16)] = &{:?};",
        glyphs.into_iter().collect::<Vec<_>>()
    )
    .unwrap();
}

fn trades(entry: &Value, items: &BTreeMap<String, u16>) -> Vec<(u64, u16)> {
    let mut rules = Vec::new();
    let steps = entry.get("ev").and_then(Value::as_array);
    for step in steps.into_iter().flatten() {
        let target = number(&step[0]);
        for method in step[1].as_str().expect("texte attendu").split(" ou ") {
            if method == "Échange" || method.starts_with("Échange contre ") {
                rules.push((target, 0));
            } else if let Some(name) = method.strip_prefix("Échange en tenant ") {
                if let Some(item) = items.get(name).filter(|item| **item != 0) {
                    rules.push((target, *item));
                }
            }
        }
    }
    rules
}

fn sheets(out: &mut String, data: &Path) {
    let mut names = String::from("pub static NAMES: &[(u8, &[(u32, &str)])] = &[\n");
    let mut held = String::from("pub static ITEM_NAMES: &[(u8, &[(u16, &str)])] = &[\n");
    let mut rules = String::from("pub static TRADES: &[(u8, &[(u32, &[(u32, u16)])])] = &[\n");
    for group in [4, 6, 9, 14, 15, 16, 17, 18] {
        let sheet = load(&data.join("fiche").join(format!("vg_{group}.json")));
        let items: BTreeMap<u16, &str> = sheet["items"]
            .as_object()
            .expect("objet attendu")
            .iter()
            .map(|(id, name)| (key(id), name.as_str().expect("texte attendu")))
            .collect();
        let rows: Vec<_> = items.iter().collect();
        writeln!(held, "({group}, &{rows:?}),").unwrap();
        let items: BTreeMap<String, u16> = sheet["items"]
            .as_object()
            .expect("objet attendu")
            .iter()
            .map(|(id, name)| (name.as_str().expect("texte attendu").into(), key(id)))
            .collect();
        let species: BTreeMap<u16, &Value> = sheet["species"]
            .as_object()
            .expect("objet attendu")
            .iter()
            .map(|(id, entry)| (key(id), entry))
            .collect();
        writeln!(names, "({group}, &[").unwrap();
        writeln!(rules, "({group}, &[").unwrap();
        for (id, entry) in species {
            let name = entry["name"].as_str().expect("texte attendu");
            writeln!(names, "({id}, {name:?}),").unwrap();
            let found = trades(entry, &items);
            if !found.is_empty() {
                writeln!(rules, "({id}, &{found:?}),").unwrap();
            }
        }
        names.push_str("]),\n");
        rules.push_str("]),\n");
    }
    out.push_str(&names);
    out.push_str("];\n");
    out.push_str(&held);
    out.push_str("];\n");
    out.push_str(&rules);
    out.push_str("];\n");
}

fn main() {
    let root = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let data = root.join("../../../data");
    let mut out = String::new();
    base_stats(&mut out, &data);
    out.push_str("pub static MOVE_PP: &[(u8, &[(u16, u8)])] = &[\n");
    for (gen, moves) in load(&data.join("move_pp.json")) {
        writeln!(out, "({gen}, &[{}]),", byte_rows(&moves)).unwrap();
    }
    out.push_str("];\npub static ITEM_POCKETS: &[(&str, &[(u16, u8)])] = &[\n");
    for (family, items) in load(&data.join("item_pockets.json")) {
        writeln!(out, "({family:?}, &[{}]),", byte_rows(&items)).unwrap();
    }
    out.push_str("];\n");
    charset(&mut out, &data);
    sheets(&mut out, &data);
    let target = PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR")).join("game_data.rs");
    std::fs::write(target, out).expect("ecriture des tables");
}
