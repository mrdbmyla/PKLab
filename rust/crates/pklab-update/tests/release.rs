mod commun;

use commun::{digest, put, snapshot, zip};
use pklab_update::archive::Archive;
use pklab_update::payload::{pack, packed_version, LOADER};
use pklab_update::release::{check_notes, check_online, check_zip, make_update, Checker};
use pklab_update::{Disk, Install};
use serde_json::json;
use std::io::{self, Cursor};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use tempfile::TempDir;

fn release() -> TempDir {
    let folder = tempfile::tempdir().unwrap();
    let zeros = [0; 64];
    put(
        folder.path(),
        "PKLab.exe",
        &[b"MZ".as_slice(), &zeros].concat(),
    );
    let image = [b"\x7fELF".as_slice(), &zeros].concat();
    put(folder.path(), "PKLab-x86_64.AppImage", &image);
    folder
}

fn check(folder: &Path, version: &str, notes: &str) -> Vec<String> {
    let checker = Checker {
        min_exe_size: 8,
        exe_version: &|_| Some(version.to_string()),
        appimage_version: &|_| Some("1.0.8".to_string()),
    };
    checker.folder(folder, "1.0.8", Some(notes)).0
}

const NOTES: &str = "- Fixed things";

#[test]
fn complete_release_passes() {
    let none: Vec<String> = Vec::new();
    assert_eq!(check(release().path(), "1.0.8", NOTES), none);
}

#[test]
fn missing_appimage_is_refused() {
    let folder = release();
    std::fs::remove_file(folder.path().join("PKLab-x86_64.AppImage")).unwrap();
    let errors = check(folder.path(), "1.0.8", NOTES);
    assert!(errors.iter().any(|e| e.contains("AppImage absent")));
}

#[test]
fn wrong_internal_version_is_refused() {
    let errors = check(release().path(), "1.0.7", NOTES);
    assert!(errors.iter().any(|e| e.contains("version interne 1.0.7")));
}

#[test]
fn bad_zip_and_french_notes_are_refused() {
    let folder = release();
    let mut data = zip(&[("pklab.html", b"x")], "1.0.8");
    let hash = pklab_update::light::sha256(b"x");
    let packed = Archive::open(Cursor::new(&data)).unwrap();
    assert!(packed.has("pklab.html"));
    let mut writer = pklab_update::archive::Writer::new(Vec::new(), false);
    writer.add("pklab.html", b"x").unwrap();
    let manifest = json!({"version": "1.0.8", "files": {"pklab.html": "00"}}).to_string();
    writer.add("manifest.json", manifest.as_bytes()).unwrap();
    assert!(!manifest.contains(&hash));
    data = writer.finish().unwrap();
    put(folder.path(), "PKLab-maj.zip", &data);
    let errors = check(folder.path(), "1.0.8", "- Corrigé un bug");
    assert!(errors
        .iter()
        .any(|e| e.contains("empreinte fausse pklab.html")));
    assert!(errors.iter().any(|e| e.contains("français")));
}

#[test]
fn notes_must_be_english_and_mandatory() {
    assert!(check_notes("- Pokémon and Pokédex fixes").is_empty());
    assert_eq!(check_notes("Fixed").len(), 1);
    assert_eq!(check_notes("- Works avec that").len(), 1);
    assert_eq!(check_notes("- Fixed\npklab:optional").len(), 1);
}

#[test]
fn online_release_must_match_local_files() {
    let folder = release();
    let good = digest(&std::fs::read(folder.path().join("PKLab.exe")).unwrap());
    let release = json!({"tag_name": "v1.0.8", "body": NOTES, "assets": [
        {"name": "PKLab.exe", "digest": good},
        {"name": "PKLab-x86_64.AppImage", "digest": format!("sha256:{}", "0".repeat(64))}]});
    assert_eq!(
        check_online(folder.path(), "1.0.8", &release),
        ["release en ligne : PKLab-x86_64.AppImage différent du fichier local"]
    );
}

#[test]
fn a_made_update_is_accepted_by_the_checker() {
    let root = tempfile::tempdir().unwrap();
    put(root.path(), "pklab.html", b"page");
    put(root.path(), "data/a.json", b"{}");
    put(root.path(), "data/a.tsv", b"x");
    put(root.path(), "data/a.json.bak", b"x");
    put(root.path(), "data/avant/b.json", b"x");
    put(root.path(), "autre.txt", b"x");
    assert!(make_update(root.path(), "2.0.0", "v2.0.0").is_err());
    let made = make_update(root.path(), "2.0.0", "v2.0.1").unwrap();
    let mut archive = Archive::open(Cursor::new(&made)).unwrap();
    let manifest = archive.read("manifest.json").unwrap();
    let manifest: serde_json::Value = serde_json::from_slice(&manifest).unwrap();
    assert_eq!(
        (&manifest["version"], &manifest["min_exe"]),
        (&json!("2.0.1"), &json!("2.0.0"))
    );
    assert_eq!(manifest["files"].as_object().unwrap().len(), 2);
    let path = root.path().join("maj.zip");
    std::fs::write(&path, made).unwrap();
    assert!(check_zip(&path, "2.0.1").is_empty());
}

fn noise(size: usize) -> Vec<u8> {
    let mut state = 1u64;
    (0..size)
        .map(|_| {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1);
            (state >> 56) as u8
        })
        .collect()
}

fn packed(folder: &Path, version: &str) -> Install {
    let items = [
        (LOADER.to_string(), b"dll".to_vec()),
        ("pklab_res/pklab.html".to_string(), b"page".to_vec()),
        ("pklab_res/data/a.bin".to_string(), noise(21 << 20)),
    ];
    let exe = pack(b"MZ stub", version, &items).unwrap();
    assert!(exe.starts_with(b"MZ stub"));
    let path = folder.join("PKLab.exe");
    std::fs::write(&path, exe).unwrap();
    assert_eq!(packed_version(&path).as_deref(), Some(version));
    let base = folder.join("base");
    std::fs::create_dir_all(&base).unwrap();
    Install::windows(&base, &path, version, false)
}

#[test]
fn packing_refuses_what_installed_players_would_refuse() {
    let loader = (LOADER.to_string(), b"dll".to_vec());
    let small = pack(b"MZ", "2", std::slice::from_ref(&loader)).unwrap_err();
    assert!(small.to_string().contains("20 à 400"));
    assert!(pack(b"ELF", "2", std::slice::from_ref(&loader)).is_err());
    assert!(pack(b"MZ", "2", &[]).is_err());
    for bad in ["../x", "pklab_res/../x", "autre/x", "pklab_res/NUL"] {
        let error = pack(b"MZ", "2", &[loader.clone(), (bad.into(), Vec::new())]);
        assert!(error.unwrap_err().to_string().contains(bad));
    }
}

#[test]
fn resources_are_unpacked_once_repaired_and_old_ones_removed() {
    let folder = tempfile::tempdir().unwrap();
    let install = packed(folder.path(), "2.0.0");
    let unpacked = install.unpack().unwrap();
    assert_eq!(std::fs::read(unpacked.loader()).unwrap(), b"dll");
    let page = unpacked.resources().join("pklab.html");
    assert_eq!(std::fs::read(&page).unwrap(), b"page");
    std::fs::write(&page, b"abimee").unwrap();
    std::fs::write(unpacked.loader(), b"mal").unwrap();
    std::fs::write(unpacked.folder.join("trop"), b"x").unwrap();
    let again = install.unpack().unwrap();
    assert_eq!(std::fs::read(&page).unwrap(), b"page");
    assert_eq!(std::fs::read(again.loader()).unwrap(), b"dll");
    assert!(!again.folder.join("trop").exists());
    let next = packed(folder.path(), "2.0.1").unpack().unwrap();
    assert!(next.folder.exists() && !again.folder.exists());
}

#[test]
fn an_unpacking_cut_anywhere_is_finished_by_the_next_start() {
    let folder = tempfile::tempdir().unwrap();
    let mut install = packed(folder.path(), "2.0.0");
    let base = folder.path().join("base");
    let whole = install.unpack().unwrap().folder;
    let expected = snapshot(&whole);
    for target in 1.. {
        std::fs::remove_dir_all(&base).unwrap();
        std::fs::create_dir(&base).unwrap();
        let count = Arc::new(AtomicUsize::new(0));
        let steps = Arc::clone(&count);
        install.disk = Disk::watched(Arc::new(move |_, _| {
            if steps.fetch_add(1, Ordering::SeqCst) + 1 >= target {
                return Err(io::ErrorKind::StorageFull.into());
            }
            Ok(())
        }));
        let result = install.unpack();
        install.disk = Disk::default();
        if count.load(Ordering::SeqCst) < target {
            assert!(result.is_ok() && target > 10);
            break;
        }
        assert!(result.is_err(), "{target}");
        install.unpack().unwrap();
        assert!(snapshot(&whole) == expected, "{target}");
    }
}
