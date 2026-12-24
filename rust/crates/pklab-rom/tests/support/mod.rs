#![allow(dead_code)]

use pklab_rom::i18n::Lang;
use pklab_rom::nds::text::Charmap;
use pklab_rom::Resources;
use sha2::{Digest, Sha256};
use std::path::PathBuf;

pub fn root() -> PathBuf {
    let place = std::fs::canonicalize(env!("CARGO_MANIFEST_DIR")).expect("dossier");
    let place = place.ancestors().nth(3).expect("racine").to_path_buf();
    PathBuf::from(place.to_string_lossy().trim_start_matches(r"\\?\"))
}

pub fn rom_path(name: &str) -> PathBuf {
    let base = root().join("_3dstest");
    match name {
        "or" | "ag" | "cr" => base.join(format!("statuts/gb/{name}.gbc")),
        "ru" | "sa" | "em" | "rf" | "vf" => base.join(format!("statuts/gb/{name}.gba")),
        "Y" | "RO" | "S" | "US" => base.join(format!("exe2m/ctr23/roms/{name}.3ds")),
        _ => base.join(format!("exe2m/ds_walk/{name}.nds")),
    }
}

pub fn sha(data: &[u8]) -> String {
    hex(&Sha256::digest(data))
}

pub fn hex(data: &[u8]) -> String {
    data.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn resources(lang: &str) -> Resources {
    let data = root().join("data");
    let charmap = std::fs::read_to_string(root().join("map_cache/pokeplatinum/charmap.txt"));
    Resources {
        lang: Lang::load(&data, lang).expect("dictionnaire"),
        charmap: Charmap::parse(&charmap.unwrap_or_default()),
        data,
    }
}
