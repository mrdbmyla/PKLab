mod support;

use pklab_rom::ctr::{image, lz11};
use pklab_rom::gen5::{quant::quantize, starters::read_sprite};
use pklab_rom::report::available_path;
use pklab_rom::rom_index::RomIndex;
use pklab_rom::system::{drives, free_space, require_room};
use serde_json::{json, Value};
use std::io::{Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use support::{root, sha};

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("pklab-rom-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("dossier");
        Self(path)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn shiny_copy_keeps_the_existing_ctr_hooks() {
    use pklab_rom::ctr::{code::ips, Azahar};
    use pklab_rom::shiny_patch::make_shiny_rom;
    use std::fs;

    let dir = Folder::new("shiny-ctr");
    let src = dir.0.join("cap.cxi");
    let out = dir.0.join("shiny.cxi");
    let azahar = Azahar {
        folder: &dir.0,
        used: &[],
    };
    let mut cart = vec![0; 0x1000];
    cart[0x100..0x104].copy_from_slice(b"NCCH");
    cart[0x18f] = 4;
    cart[0x1a0] = 2;
    cart[0x1b0] = 4;
    cart[0x400..0x405].copy_from_slice(b".code");
    cart[0x40c] = 128;
    cart[0x603] = 0x0a;
    cart[0x618..0x624].copy_from_slice(&unhex("2300d4e50050a0e3000050e3"));
    cart[0x624..0x630].copy_from_slice(&unhex("2300d4e5015085e2050050e1"));
    cart[0x630..0x64c].copy_from_slice(&unhex(
        "7030ffe6200823e07120ffe6210820e0020020e0100050e30100a033",
    ));
    cart[0x800..0x804].copy_from_slice(b"IVFC");
    cart[0x86c] = 0x28;
    cart[0x870] = 0x18;
    cart[0x890..0x898].fill(0xff);
    fs::write(&src, cart).unwrap();
    let folder = dir.0.join("cap.cxi.exefsdir");
    fs::create_dir(&folder).unwrap();
    let hooks = ips(None, &[(80, vec![1, 2, 3, 4]), (100, vec![12, 25])]).unwrap();
    fs::write(folder.join("code.ips"), &hooks).unwrap();

    make_shiny_rom(&src, &out, "512", &azahar).unwrap();
    let roll = 0xe3a0_0008_u32.to_le_bytes().to_vec();
    let expected = ips(Some(&hooks), &[(24, roll.clone()), (36, roll)]).unwrap();
    assert_eq!(
        fs::read(dir.0.join("shiny.cxi.exefsdir/code.ips")).unwrap(),
        expected
    );
    assert_eq!(fs::read(folder.join("code.ips")).unwrap(), hooks);
    let another = dir.0.join("another.cxi");
    assert!(make_shiny_rom(&out, &another, "256", &azahar).is_err());
    assert!(make_shiny_rom(&out, &another, "4096", &azahar).is_err());
    fs::write(folder.join("code.ips"), b"PATCH").unwrap();
    assert!(make_shiny_rom(&src, &another, "512", &azahar).is_err());
    assert!(!another.exists());
}

fn golden(name: &str) -> Value {
    let path = root().join("rust/crates/pklab-rom/tests/golden").join(name);
    serde_json::from_slice(&std::fs::read(path).expect("golden")).expect("json")
}

fn unhex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).expect("hex"))
        .collect()
}

#[test]
fn images_and_archives_match_the_python_readers() {
    let shown = |i: image::Image| {
        assert_eq!(i.rgba.len(), 4 * i.width * i.height);
        json!([i.width, i.height, sha(&i.rgba)])
    };
    let files = |pack: image::Pack| {
        let rows = pack.iter().map(|(name, data)| json!([name, sha(data)]));
        rows.collect::<Value>()
    };
    let golden = golden("images.json");
    let rows = golden.as_array().expect("cas");
    assert!(rows.len() > 120);
    for (i, row) in rows.iter().enumerate() {
        let data = unhex(row["data"].as_str().expect("données"));
        let kind = row["kind"].as_str().expect("genre");
        let made = match kind {
            "bclim" => shown(image::bclim(&data).expect("bclim")),
            "bflim" => shown(image::bflim(&data).expect("bflim")),
            "darc" => files(image::darc(&data).expect("darc")),
            "sarc" => files(image::sarc(&data).expect("sarc")),
            "lz11" => {
                let packed = lz11::pack(&data);
                assert!(data.is_empty() || lz11::unpack(&packed).expect("lz11") == data);
                sha(&packed).into()
            }
            _ => {
                let panes = image::layout_panes(&data).expect("layout");
                let bits = |v: f64| format!("{:016x}", v.to_bits());
                let rows = panes.iter().map(|(name, p)| {
                    let sides = [p.x, p.y, p.width, p.height].map(bits);
                    json!([name, sides])
                });
                rows.collect()
            }
        };
        assert_eq!(made, row["ok"], "{kind} {i}");
    }
}

#[test]
fn png_keeps_the_pixels() {
    let image = image::Image {
        width: 3,
        height: 2,
        rgba: (0..24).collect(),
    };
    let data = image::png(&image).expect("png");
    let mut reader = png::Decoder::new(&data[..]).read_info().expect("png");
    let mut pixels = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut pixels).expect("png");
    assert_eq!((info.width, info.height), (3, 2));
    assert_eq!(pixels, image.rgba);
}

#[test]
fn rom_index_finds_the_same_roms() {
    let golden = golden("index.json");
    let folder = Folder::new("index");
    let place = &folder.0;
    for file in golden["files"].as_array().expect("fichiers") {
        let path = place.join(file[0].as_str().expect("nom"));
        std::fs::create_dir_all(path.parent().expect("parent")).expect("dossier");
        let mut out = std::fs::File::create(path).expect("fichier");
        out.set_len(file[1].as_u64().expect("taille"))
            .expect("taille");
        out.seek(SeekFrom::Start(file[2].as_u64().expect("place")))
            .expect("place");
        out.write_all(&unhex(file[3].as_str().expect("octets")))
            .expect("octets");
    }
    let short = |path: &str| {
        let path = Path::new(path).strip_prefix(place).expect("dossier");
        path.to_string_lossy().replace('\\', "/")
    };
    let state = |index: &RomIndex| {
        let rows = |engine| {
            let roms = index.roms(engine);
            let row = |r: &pklab_rom::rom_index::RomEntry| {
                json!([short(&r.path), r.engine, r.game, r.modified])
            };
            roms.iter().map(row).collect::<Value>()
        };
        let dirs: Vec<String> = index.dirs().iter().map(|d| short(d)).collect();
        json!({"roms": {"None": rows(None), "nds": rows(Some("nds")), "gba": rows(Some("gba"))}, "dirs": dirs})
    };
    let cache = place.join("cache.json");
    let quick = vec![place.join("q1"), place.join("q2")];
    let index = RomIndex::new(cache.clone(), quick.clone(), vec![place.join("disque")]);
    assert_eq!(state(&index), golden["quick"]);
    index.full_scan();
    assert_eq!(state(&index), golden["full"]);
    let saved: Value =
        serde_json::from_slice(&std::fs::read(&cache).expect("cache")).expect("json");
    assert_eq!(
        (&saved["exts"], &saved["ctr"]),
        (&golden["exts"], &golden["ctr"])
    );
    let mut roms: Vec<(String, &str, &str)> = saved["roms"]
        .as_array()
        .expect("roms")
        .iter()
        .map(|r| {
            let text = |key: &str| r[key].as_str().expect("texte");
            (short(text("path")), text("engine"), text("game"))
        })
        .collect();
    roms.sort();
    assert_eq!(json!(roms), golden["saved"]);
    std::fs::remove_file(place.join("q1/deux.nds")).expect("suppression");
    assert_eq!(state(&index), golden["after"]);
    let again = RomIndex::new(cache.clone(), quick, Vec::new());
    assert_eq!(state(&again), golden["after"]);
    for broken in ["", "[]", "{\"roms\":[{}]}", "\u{0}"] {
        std::fs::write(&cache, broken).expect("cache");
        assert!(RomIndex::new(cache.clone(), Vec::new(), Vec::new())
            .roms(None)
            .is_empty());
    }
}

#[test]
fn existing_default_output_gets_the_first_free_suffix() {
    let folder = Folder::new("sortie");
    let path = folder.0.join("Game (Random 42).nds");
    assert_eq!(available_path(&path), path);
    std::fs::write(&path, b"old").expect("fichier");
    std::fs::write(folder.0.join("Game (Random 42) (2).nds"), b"older").expect("fichier");
    assert_eq!(
        available_path(&path),
        folder.0.join("Game (Random 42) (3).nds")
    );
    assert_eq!(std::fs::read(&path).expect("fichier"), b"old");
}

fn reduced(pixels: &[[u8; 3]], most: usize) -> Value {
    let (palette, index) = quantize(pixels, most);
    let used = usize::from(index.iter().copied().max().unwrap_or(0)) + 1;
    json!({"palette": palette[..used].concat(), "index": sha(&index)})
}

#[test]
fn colors_are_reduced_like_pillow() {
    let golden = golden("quantize.json");
    let same = |made: Value, row: &Value, name: &str| {
        assert_eq!(made["palette"], row["palette"], "{name}");
        assert_eq!(made["index"], row["index"], "{name}");
    };
    for (i, row) in golden["cases"].as_array().expect("cas").iter().enumerate() {
        let raw = unhex(row["pixels"].as_str().expect("pixels"));
        let pixels = raw.as_chunks::<3>().0;
        let most = row["most"].as_u64().expect("nombre") as usize;
        same(reduced(pixels, most), row, &i.to_string());
    }
    let folder = root().join("data/sprites");
    let sprites = golden["sprites"].as_array().expect("images");
    if !folder.is_dir() {
        eprintln!("data/sprites absent : {} images ignorées", sprites.len());
    }
    for row in sprites.iter().filter(|_| folder.is_dir()) {
        let name = row["name"].as_str().expect("nom");
        let sprite = read_sprite(&folder.join(name)).expect("image");
        let pixels: Vec<[u8; 3]> = sprite.iter().map(|p| [p[0], p[1], p[2]]).collect();
        same(reduced(&pixels, 15), row, name);
    }
    assert_eq!(quantize(&[], 15).1, Vec::<u8>::new());
}

#[test]
fn a_full_disk_is_refused_before_the_copy() {
    let size = 4 << 30;
    let need = size + (64 << 20);
    assert!(require_room(need, size).is_ok());
    let error = require_room(need - 1, size).expect_err("disque plein");
    assert_eq!(
        error.to_string(),
        "Pas assez d'espace disque (4 Go nécessaires)"
    );
    let folder = Folder::new("place");
    assert!(free_space(&folder.0).expect("place") > 0);
    assert!(free_space(&folder.0.join("absent")).is_err());
}

#[test]
fn drives_are_existing_folders() {
    let found = drives();
    assert!(!found.is_empty());
    let here = root();
    let home = std::env::home_dir().expect("dossier personnel");
    assert!(found
        .iter()
        .any(|d| here.starts_with(d) || home.starts_with(d)));
}

#[test]
fn a_read_only_rom_gives_a_writable_copy() {
    let folder = Folder::new("copie");
    let (src, to) = (folder.0.join("a.3ds"), folder.0.join("b.3ds"));
    std::fs::write(&src, b"rom").expect("fichier");
    let rights = std::fs::metadata(&src).expect("droits").permissions();
    let mut locked = rights.clone();
    locked.set_readonly(true);
    std::fs::set_permissions(&src, locked).expect("droits");
    pklab_rom::ctr::save::copy(&src, &to).expect("copie");
    std::fs::set_permissions(&src, rights).expect("droits");
    std::fs::OpenOptions::new()
        .write(true)
        .open(&to)
        .expect("copie modifiable");
    assert_eq!(std::fs::read(&to).expect("copie"), b"rom");
}
