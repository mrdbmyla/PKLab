mod support;

use pklab_rom::bw2_coop_patch::{
    patch_copy, patched_state, prepare, static_arm9, static_state, upgraded_state,
};
use pklab_rom::RomError;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use support::{root, sha};

const TITLE: usize = 0x3F_FE00;
const ORIGINAL: [u8; 4] = [0x0E, 0xF0, 0x6F, 0xF8];
const PARTNER: [u8; 4] = [0xFD, 0xF7, 0x5D, 0xFE];

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("pklab-coop-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("dossier");
        Self(path)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn golden() -> Value {
    let path = root().join("rust/crates/pklab-rom/tests/golden/coop_patch.json");
    serde_json::from_slice(&fs::read(path).expect("golden")).expect("json")
}

fn unhex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).expect("hex"))
        .collect()
}

fn number(value: &Value) -> usize {
    value.as_u64().expect("nombre") as usize
}

fn put(data: &mut [u8], at: usize, new: &[u8]) {
    let end = data.len().min(at + new.len());
    if at < end {
        data[at..end].copy_from_slice(&new[..end - at]);
    }
}

fn put32(data: &mut [u8], at: usize, value: usize) {
    put(data, at, &(value as u32).to_le_bytes());
}

fn edit(data: &mut Vec<u8>, edits: &Value) {
    for change in edits.as_array().expect("retouches") {
        let at = change[0].as_i64().expect("place");
        let at = if at < 0 { at + data.len() as i64 } else { at } as usize;
        let new = unhex(change[1].as_str().expect("octets"));
        data.resize(data.len().max(at + new.len()), 0);
        put(data, at, &new);
    }
}

fn filler(size: usize, seed: u64) -> Vec<u8> {
    let (mut out, mut word) = (Vec::new(), seed);
    while out.len() < size {
        word = (word * 1_103_515_245 + 12_345) & 0x7FFF_FFFF;
        let run = 1 + (word >> 24) as usize % 9;
        out.resize(out.len() + run, (word >> 16) as u8);
    }
    out.truncate(size);
    out
}

fn code_of(size: usize, seed: u64) -> Vec<u8> {
    let mut code = if seed == 0 {
        vec![0; size]
    } else {
        filler(size, seed)
    };
    let table = 0x0200_4000 + size - 64;
    let head = [table, table + 64, table - 0x1480, table - 0x1480, 0, 0, 0];
    for (k, value) in head.into_iter().chain([0xDEC0_0621]).enumerate() {
        put32(&mut code, 0xFB0 + 4 * k, value);
    }
    let load = [
        0x01FF_8000,
        0x13A0,
        0x01FF_8000,
        0,
        0x02FE_0000,
        0xA0,
        0x02FE_0000,
        0x20,
        0x0240_0000,
        0x20,
        0x0240_0000,
        0,
        0x0689_8000,
        0x20,
        0x0689_8000,
        0,
    ];
    for (k, value) in load.into_iter().enumerate() {
        put32(&mut code, size - 64 + 4 * k, value);
    }
    put(&mut code, 0x1342, &ORIGINAL);
    code
}

fn image_of(size: usize, seed: u64) -> Vec<u8> {
    let mut image = vec![0; 0x4000];
    image.extend(code_of(size, seed));
    image.resize(0x7_7800, 0xFF);
    let head = [0x4000, 0x0200_4800, 0x0200_4000, size];
    for (k, value) in head.into_iter().enumerate() {
        put32(&mut image, 0x20 + 4 * k, value);
    }
    put32(&mut image, 0x50, 0x7_7800);
    image
}

fn error_text(error: &RomError) -> Value {
    match error {
        RomError::Refused(text) => json!(text),
        _ => Value::Null,
    }
}

#[test]
fn boot_code_is_patched_like_python() {
    let golden = golden();
    let cases = golden["arm9"].as_array().expect("cas");
    for case in cases {
        let mut code = code_of(number(&case[0]), case[1].as_u64().expect("graine"));
        edit(&mut code, &case[3]);
        assert_eq!(json!(sha(&code)), case[4], "{case}");
        match static_arm9(&code, number(&case[2])) {
            Ok(made) => assert_eq!(json!(sha(&made)), case[5]["ok"], "{case}"),
            Err(error) => assert_eq!(error_text(&error), case[5]["error"], "{case}"),
        }
    }
}

#[test]
fn copies_are_patched_or_refused_like_python() {
    let (golden, folder) = (golden(), Folder::new("copie"));
    let path = folder.0.join("copy.nds");
    for case in golden["copy"].as_array().expect("cas") {
        let mut image = image_of(number(&case[0]), case[1].as_u64().expect("graine"));
        if let Some(cut) = case[2].as_u64() {
            image.resize(cut as usize, 0);
        }
        edit(&mut image, &case[3]);
        assert_eq!(json!(sha(&image)), case[4], "{case}");
        fs::write(&path, &image).expect("copie");
        let made = patch_copy(&path);
        assert_eq!(json!(made.is_ok()), case[6], "{case} {made:?}");
        if let Err(error) = made {
            assert_eq!(error_text(&error), case[5], "{case}");
        }
        assert_eq!(json!(sha(&fs::read(&path).expect("copie"))), case[7]);
    }
}

fn state_of(case: &Value, hooks: &Value) -> Vec<u8> {
    let key = case[1].as_str().expect("jeu");
    let base = (0x40 + case[3].as_i64().expect("décalage")) as usize;
    let (total, seed) = (number(&case[4]), case[7].as_u64().expect("graine"));
    let mut data = if seed == 0 {
        vec![0; 0x2000]
    } else {
        filler(0x2000, seed)
    };
    data.resize(total, 0);
    let length = case[8].as_u64().map_or(total, |n| n as usize);
    put(&mut data, 0, b"MELN");
    put32(&mut data, 4, number(&case[2]));
    put32(&mut data, 8, length);
    let end = base + 0x5400;
    data.resize(total.max(base + 0x5400), 0);
    data[base + 0x3000..end].fill(0);
    put(&mut data, base + 0x5342, &ORIGINAL);
    let hook = case[6].as_str().expect("crochet");
    if let Some(body) = hooks[hook].as_str() {
        put(&mut data, base + 0x5342, &PARTNER);
        put(&mut data, base + 0x3000, &unhex(body));
    }
    let name = [key.as_bytes(), b"\0"].concat();
    if base + TITLE + name.len() <= data.len() {
        put(&mut data, base + TITLE, &name);
    }
    edit(&mut data, &case[5]);
    data
}

#[test]
fn quick_states_are_converted_like_python() {
    let (golden, folder) = (golden(), Folder::new("etat"));
    let (rom, state) = (folder.0.join("rom.nds"), folder.0.join("state.ml1"));
    for case in golden["state"].as_array().expect("cas") {
        let mut head = case[0].as_str().expect("jeu").as_bytes().to_vec();
        head.resize(12, 0);
        head.extend(b"IREF");
        fs::write(&rom, head).expect("rom");
        let data = state_of(case, &golden["hooks"]);
        assert_eq!(json!(sha(&data)), case[9], "{case}");
        fs::write(&state, &data).expect("état");
        assert_eq!(
            json!(patched_state(&rom, &state).expect("état")),
            case[10],
            "{case}"
        );
        let made = upgraded_state(&rom, &state).expect("état");
        assert_eq!(json!(made.map(|made| sha(&made))), case[11], "{case}");
    }
    let missing = folder.0.join("absent");
    assert!(!patched_state(&rom, &missing).expect("absent"));
    assert!(patched_state(&missing, &state).is_err());
    assert!(!static_state(&[]));
}

#[test]
fn real_roms_give_the_same_copy() {
    let list = root().join("_3dstest/rust_proto/rom/coop.jsonl");
    let Ok(list) = fs::read_to_string(list) else {
        return;
    };
    let folder = Folder::new("roms");
    for case in list.lines() {
        let case: Value = serde_json::from_str(case).expect("cas");
        let path = Path::new(case[0].as_str().expect("rom"));
        let made = prepare(path, &folder.0);
        match &made {
            Ok(made) => {
                assert_eq!(made.rom().file_name(), path.file_name());
                let raw = fs::read(made.rom()).expect("copie");
                assert_eq!(json!(sha(&raw)), case[1]["ok"], "{case}");
            }
            Err(error) => assert_eq!(error_text(error), case[1]["error"], "{case}"),
        }
        println!("{} : identique", path.display());
        drop(made);
        assert_eq!(fs::read_dir(&folder.0).expect("dossier").count(), 0);
    }
}
