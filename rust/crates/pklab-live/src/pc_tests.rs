use crate::{ctr, gen2, gen3, nds};
use pklab_rom::ctr::{code, disk::Disk, Azahar};
use pklab_rom::{i18n::Lang, nds::text::Charmap, opts, randomize_bytes, shiny_patch, Resources};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

const ODDS: &str = "100";

fn every_option() -> Value {
    serde_json::from_str(include_str!("pc_options.json")).unwrap()
}

fn other_choices() -> Value {
    let mut options = every_option();
    let others = json!({
        "wild": "zone", "trainers": "random", "types": "full", "abilities": "full",
        "stats": "random", "expCurve": "slow", "learnsets": "random", "tms": "random",
        "tutorCompat": "random", "evolutions": "everyLevel", "starters": "random",
        "trades": "both", "statics": "random", "fieldItems": "random", "shops": "random",
    });
    let others = others.as_object().unwrap().clone();
    options.as_object_mut().unwrap().extend(others);
    options
}

#[test]
fn every_option_of_the_randomizer_is_tried_with_the_pc() {
    let defaults = opts::Opts::new(&json!({}), &[]).unwrap();
    let tried = every_option();
    for (key, default) in defaults.entries().filter(|(key, _)| *key != "seed") {
        let is_idle = *default == json!("off") || !pklab_rom::py::truthy(default);
        let value = &tried[key];
        assert!(
            !value.is_null() && !(is_idle && value == default),
            "option « {key} » : l'activer dans pc_options.json, puis lancer \
             the_pc_is_known_after_every_option avec les vraies ROM"
        );
    }
}

fn root() -> PathBuf {
    let place = std::fs::canonicalize(env!("CARGO_MANIFEST_DIR")).unwrap();
    let place = place.ancestors().nth(3).unwrap().to_string_lossy();
    PathBuf::from(place.trim_start_matches(r"\\?\"))
}

fn resources() -> Resources {
    let data = root().join("data");
    Resources {
        lang: Lang::load(&data, "fr").unwrap(),
        charmap: Charmap::parse(""),
        data,
    }
}

fn is_known(rom: &[u8], kind: &str) -> bool {
    match kind {
        "or" => gen2::pc_is_known(rom, gen2::Game::Gold),
        "ag" => gen2::pc_is_known(rom, gen2::Game::Silver),
        "cr" => gen2::pc_is_known(rom, gen2::Game::Crystal),
        "ru" | "sa" | "em" | "rf" | "vf" => gen3::pc_is_known(rom),
        _ => nds::pc::supports(rom) && nds::pc::code_is_known(rom),
    }
}

fn shiny(rom: &mut Vec<u8>, ext: &str) {
    let mut log = vec![];
    let done = match ext {
        "gbc" => shiny_patch::patch_gbc(rom, ODDS, &mut log),
        "gba" => shiny_patch::patch_gba(rom, ODDS, &mut log),
        _ => shiny_patch::patch_nds(rom, ODDS, &mut log),
    };
    assert!(done.unwrap(), "{log:?}");
}

#[test]
fn the_pc_is_known_after_every_option() {
    let res = resources();
    let games = [
        ("gbc", "statuts/gb", "or ag cr"),
        ("gba", "statuts/gb", "ru sa em rf vf"),
        ("nds", "exe2m/ds_walk", "dp pt ss bw b2"),
        ("nds", "rust_proto/app/modele/roms", "pe w2"),
    ];
    for (ext, folder, names) in games {
        for name in names.split_whitespace() {
            let path = root().join(format!("_3dstest/{folder}/{name}.{ext}"));
            let Ok(rom) = std::fs::read(&path) else {
                continue;
            };
            assert!(is_known(&rom, name), "{name}");
            let random = |rom: &[u8], mut options: Value| {
                options["seed"] = json!(2027);
                let made = randomize_bytes(&res, &path, rom.to_vec(), &options, None);
                made.unwrap().rom
            };
            let mut first = rom.clone();
            shiny(&mut first, ext);
            assert!(is_known(&first, name), "{name} shiny");
            for options in [every_option(), other_choices()] {
                let after = random(&first, options.clone());
                assert!(is_known(&after, name), "{name} shiny puis aléatoire");
                let mut made = random(&rom, options);
                assert!(is_known(&made, name), "{name} aléatoire");
                shiny(&mut made, ext);
                assert!(is_known(&made, name), "{name} aléatoire puis shiny");
            }
            println!("{name} : PC reconnu");
        }
    }
}

fn patched(mut code: Vec<u8>, patch: &[u8]) -> Vec<u8> {
    let mut rest = patch.strip_prefix(b"PATCH").unwrap();
    while let [a, b, c, high, low, next @ ..] = rest {
        let at = u32::from_be_bytes([0, *a, *b, *c]) as usize;
        let size = usize::from(u16::from_be_bytes([*high, *low]));
        assert!(size > 0);
        let (data, next) = next.split_at(size);
        code.resize(code.len().max(at + size), 0);
        code[at..at + size].copy_from_slice(data);
        rest = next;
    }
    assert_eq!(rest, b"EOF");
    code
}

#[test]
fn the_3ds_pc_is_known_after_every_option() {
    let res = resources();
    let azahar = Azahar {
        folder: Path::new("Z:\\azahar"),
        used: &[],
    };
    let games = [
        ("X", "POKEMON X", 15),
        ("Y", "POKEMON Y", 15),
        ("RO", "POKEMON OR", 16),
        ("AS", "POKEMON AS", 16),
        ("S", "POKEMON S", 17),
        ("M", "POKEMON M", 17),
        ("US", "POKEMON US", 18),
        ("UM", "POKEMON UM", 18),
    ];
    for (name, key, sheet) in games {
        let path = root().join(format!("_3dstest/exe2m/ctr23/roms/{name}.3ds"));
        if !path.is_file() {
            continue;
        }
        let title = ctr::Game::of(key).unwrap().title;
        let plain = code::exefs_code(&Disk::open(&path).unwrap()).unwrap();
        let known = |code: &Vec<u8>| ctr::pc::program_is_known(title, code.clone());
        assert!(known(&plain), "{name}");
        let (odds, _) = shiny_patch::ctr_patch(&plain, ODDS).unwrap();
        assert!(known(&patched(plain.clone(), &odds)), "{name} shiny");
        let fiche = std::fs::read(root().join(format!("data/fiche/vg_{sheet}.json"))).unwrap();
        for mut options in [every_option(), other_choices()] {
            options["seed"] = json!(2027);
            let fiche = serde_json::from_slice(&fiche).unwrap();
            let disk = Disk::open(&path).unwrap();
            let plan = pklab_rom::ctr::plan(&res, &path, disk, &options, Some(fiche), &azahar);
            let patch = code::ips(None, &plan.unwrap().ips).unwrap();
            let made = patched(plain.clone(), &patch);
            assert!(known(&made), "{name} aléatoire");
            assert!(known(&patched(made, &odds)), "{name} aléatoire puis shiny");
        }
        println!("{name} : PC reconnu");
    }
}
