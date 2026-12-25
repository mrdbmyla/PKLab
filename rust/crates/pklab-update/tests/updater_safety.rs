mod commun;

use commun::{digest, install, put, read_json, serve, snapshot, zip, Fake, Tree};
use pklab_update::exe::Progress;
use pklab_update::{Disk, Install, Source, Updater};
use serde_json::{json, Value};
use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use tempfile::TempDir;

const RECORD: &str =
    r#"{"version": "1.0.0", "files": ["pklab.html", "data/a.json", "data/gone.json"]}"#;

fn old() -> (TempDir, Install) {
    let folder = tempfile::tempdir().unwrap();
    let base = folder.path();
    put(base, "pklab.html", b"old html");
    put(base, "data/a.json", b"old data");
    put(base, "data/gone.json", b"old removed");
    put(base, "maj_installee.json", RECORD.as_bytes());
    let install = install(base);
    (folder, install)
}

fn update(install: &Install, files: &[(&str, &[u8])]) -> Value {
    let data = zip(files, "9.9.9");
    let wanted = digest(&data);
    install.apply_light_update(&serve(data).url, &wanted, "9.9.9")
}

fn text(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap()
}

#[test]
fn missing_or_invalid_digest_stops_before_download() {
    let (folder, install) = old();
    let before = snapshot(folder.path());
    let server = serve(Vec::new());
    let broken = format!("sha256:{}", "x".repeat(64));
    for digest in ["", "sha1:abc", "sha256:", &broken] {
        let result = install.apply_light_update(&server.url, digest, "9.9.9");
        assert_eq!(server.asked.load(Ordering::SeqCst), 0);
        assert_eq!(result["ok"], false);
        let error = result["error"].as_str().unwrap().to_lowercase();
        assert!(error.contains("empreinte"));
        assert_eq!(snapshot(folder.path()), before);
    }
}

#[test]
fn wrong_digest_prevents_install() {
    let (folder, install) = old();
    let before = snapshot(folder.path());
    let server = serve(zip(&[("pklab.html", b"new")], "9.9.9"));
    let wrong = format!("sha256:{}", "0".repeat(64));
    let result = install.apply_light_update(&server.url, &wrong, "9.9.9");
    assert_eq!(result["ok"], false);
    assert_eq!(snapshot(folder.path()), before);
}

#[test]
fn failed_second_replacement_restores_every_original_file() {
    let (folder, mut install) = old();
    let before = snapshot(folder.path());
    let base = folder.path().to_path_buf();
    let moved = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&moved);
    install.disk = Disk::watched(Arc::new(move |name, path| {
        let backed = base.join("_maj_bak").join("data").join("a.json").is_file();
        if name == "rename" && backed && !path.starts_with(base.join("_maj_bak")) {
            let here = count.fetch_add(1, Ordering::SeqCst) + 1;
            if here == 2 {
                return Err(io::ErrorKind::StorageFull.into());
            }
        }
        Ok(())
    }));
    let result = update(
        &install,
        &[
            ("pklab.html", b"new html"),
            ("data/a.json", b"new data"),
            ("data/new.json", b"new"),
        ],
    );
    assert_eq!(result["ok"], false);
    assert!(moved.load(Ordering::SeqCst) >= 2);
    assert_eq!(snapshot(folder.path()), before);
}

#[test]
fn successful_update_replaces_files_and_removes_obsolete_ones() {
    let (folder, install) = old();
    let base = folder.path();
    let files: [(&str, &[u8]); 2] = [("pklab.html", b"new html"), ("data/a.json", b"new data")];
    assert_eq!(update(&install, &files)["ok"], true);
    assert_eq!(text(&base.join("pklab.html")), "new html");
    assert_eq!(text(&base.join("data/a.json")), "new data");
    assert!(!base.join("data/gone.json").exists());
    let record = read_json(&base.join("maj_installee.json"));
    assert_eq!(record["files"], json!(["data/a.json", "pklab.html"]));
    let mut names: Vec<_> = std::fs::read_dir(base)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    let lock = (!cfg!(windows)).then_some("_maj_verrou");
    let kept = ["data", "maj_installee.json", "pklab.html"];
    let wanted: Vec<_> = lock.into_iter().chain(kept).collect();
    assert_eq!(names, wanted);
}

#[test]
fn backup_left_by_interrupted_update_is_restored() {
    let (folder, mut install) = old();
    let base = folder.path().to_path_buf();
    put(&base, "_maj_bak/pklab.html", b"old html");
    put(&base, "pklab.html", b"half written");
    let root = base.clone();
    install.disk = Disk::watched(Arc::new(move |name, path| {
        let placing = root.join("_maj_bak/_nouveaux.json").exists();
        if name == "rename" && placing && !path.starts_with(root.join("_maj_bak")) {
            let waiting = root.join("_maj_tmp/pklab.html").exists();
            if waiting && !root.join("pklab.html").exists() && root.join("_maj_tmp").exists() {
                std::fs::remove_file(root.join("_maj_tmp/pklab.html")).unwrap();
                return Err(io::ErrorKind::StorageFull.into());
            }
        }
        Ok(())
    }));
    assert_eq!(
        update(&install, &[("pklab.html", b"new html")])["ok"],
        false
    );
    assert_eq!(text(&base.join("pklab.html")), "old html");
    assert!(!base.join("_maj_bak").exists());
}

#[test]
fn locked_backup_does_not_undo_success_on_restart_or_next_update() {
    let (folder, mut install) = old();
    let base = folder.path().to_path_buf();
    for restart in [true, false] {
        let installed: &[u8] = if restart {
            b"installed"
        } else {
            b"installed twice"
        };
        let locked = base.join("_maj_bak").join("pklab.html");
        install.disk = Disk::watched(Arc::new(move |name, path| {
            if name == "remove" && path == locked {
                return Err(io::ErrorKind::PermissionDenied.into());
            }
            Ok(())
        }));
        let result = update(
            &install,
            &[("pklab.html", installed), ("data/new.json", b"new")],
        );
        assert_eq!(result["ok"], true);
        assert!(base.join("_maj_bak").exists());
        if restart {
            install.disk = Disk::default();
            assert!(!install.recover());
        } else {
            install.disk = Disk::watched(Arc::new(|name, _| match name {
                "sync" => Err(io::ErrorKind::Other.into()),
                _ => Ok(()),
            }));
            assert_eq!(update(&install, &[("pklab.html", b"next")])["ok"], false);
        }
        assert_eq!(std::fs::read(base.join("pklab.html")).unwrap(), installed);
        assert_eq!(text(&base.join("data/new.json")), "new");
        let record = read_json(&base.join("maj_installee.json"));
        assert_eq!(record["version"], "9.9.9");
        assert!(!base.join("_maj_bak").exists());
    }
}

#[test]
fn leftovers_of_the_previous_updater_are_resolved() {
    for valid in [true, false] {
        let (folder, install) = old();
        let base = folder.path();
        put(base, "_maj_bak/pklab.html", b"backup");
        put(base, "_maj_bak_fini/x", b"x");
        if valid {
            std::fs::create_dir(base.join("_maj_valide")).unwrap();
        }
        assert_eq!(install.recover(), !valid);
        let wanted = if valid { "old html" } else { "backup" };
        assert_eq!(text(&base.join("pklab.html")), wanted);
        assert!(snapshot(base).keys().all(|name| !name.starts_with("_maj")));
    }
}

#[test]
fn recover_restores_an_interrupted_update() {
    let (folder, install) = old();
    let base = folder.path();
    put(base, "_maj_bak/pklab.html", b"old html");
    put(base, "_maj_bak/data/a.json", b"old data");
    put(base, "pklab.html", b"new html");
    std::fs::remove_file(base.join("data/a.json")).unwrap();
    std::fs::create_dir(base.join("_maj_tmp")).unwrap();
    assert!(install.recover());
    assert_eq!(text(&base.join("pklab.html")), "old html");
    assert_eq!(text(&base.join("data/a.json")), "old data");
    assert!(!base.join("_maj_bak").exists() && !base.join("_maj_tmp").exists());
}

#[test]
fn recover_removes_files_placed_by_the_previous_updater() {
    let (folder, _) = old();
    let outer = tempfile::tempdir().unwrap();
    let base = outer.path().join("base");
    std::fs::rename(folder.path(), &base).unwrap();
    let install = install(&base);
    let before = snapshot(&base);
    put(outer.path(), "escape.txt", b"outside");
    let listed = json!({"version": "9.9.9", "files": [
        "data/a.json", "data/new.json", "pklab.html", "../escape.txt", "C:/abs.txt"]});
    put(&base, "_maj_tmp/maj.json", listed.to_string().as_bytes());
    std::fs::create_dir_all(base.join("_maj_bak/data")).unwrap();
    for rel in [
        "pklab.html",
        "data/a.json",
        "data/gone.json",
        "maj_installee.json",
    ] {
        std::fs::rename(base.join(rel), base.join("_maj_bak").join(rel)).unwrap();
    }
    put(&base, "pklab.html", b"new html");
    put(&base, "data/new.json", b"new");
    put(&base, "_maj_tmp/data/a.json", b"new data");
    assert!(install.recover());
    assert_eq!(snapshot(&base), before);
    assert_eq!(text(&outer.path().join("escape.txt")), "outside");
}

#[test]
fn recover_keeps_originals_not_yet_backed_up_by_the_previous_updater() {
    let (folder, install) = old();
    let base = folder.path();
    let before = snapshot(base);
    let listed = json!({"version": "9.9.9", "files": ["data/a.json", "pklab.html"]});
    put(base, "_maj_tmp/maj.json", listed.to_string().as_bytes());
    put(base, "_maj_tmp/data/a.json", b"new data");
    put(base, "_maj_tmp/pklab.html", b"new html");
    std::fs::create_dir_all(base.join("_maj_bak/data")).unwrap();
    let gone = "data/gone.json";
    std::fs::rename(base.join(gone), base.join("_maj_bak").join(gone)).unwrap();
    assert!(install.recover());
    assert_eq!(snapshot(base), before);
}

#[test]
fn restored_originals_survive_an_empty_backup_left_with_the_temporary_folder() {
    let (folder, install) = old();
    let base = folder.path();
    let before = snapshot(base);
    let listed = json!({"files": ["data/a.json", "pklab.html"]});
    put(base, "_maj_tmp/maj.json", listed.to_string().as_bytes());
    std::fs::create_dir(base.join("_maj_bak")).unwrap();
    install.recover();
    assert_eq!(snapshot(base), before);
    assert!(!base.join("_maj_tmp").exists());
}

#[test]
fn recover_without_backup_changes_nothing() {
    let (folder, install) = old();
    let before = snapshot(folder.path());
    assert!(!install.recover());
    assert_eq!(snapshot(folder.path()), before);
}

#[test]
fn opening_the_updater_recovers_before_anything_is_served() {
    let (folder, mut install) = old();
    let base = folder.path();
    install.app_version = "0.5".into();
    let before = snapshot(base);
    std::fs::create_dir(base.join("_maj_bak")).unwrap();
    for rel in ["maj_installee.json", "pklab.html"] {
        std::fs::rename(base.join(rel), base.join("_maj_bak").join(rel)).unwrap();
    }
    put(base, "_maj_bak/_nouveaux.json", b"[]");
    let updater = Updater::open(install, Source::default(), Arc::new(Fake::default()));
    assert_eq!(snapshot(base), before);
    assert_eq!(updater.version(), "1.0.0");
}

#[test]
fn starting_during_the_update_of_another_instance_changes_nothing() {
    let (folder, install) = old();
    let base = folder.path();
    let kept = base.join("_maj_bak/maj_installee.json");
    std::fs::create_dir(base.join("_maj_bak")).unwrap();
    std::fs::rename(base.join("maj_installee.json"), kept).unwrap();
    let other = commun::install(base);
    let claim = other.claim().unwrap();
    assert_eq!(install.settle(), "1.0.7");
    drop(claim);
    assert!(base.join("_maj_bak/maj_installee.json").exists());
    assert_eq!(text(&base.join("pklab.html")), "old html");
}

#[test]
fn release_zip_without_digest_is_ignored() {
    for (zip_digest, exe, light) in [(None, false, false), (Some("sha1:abc"), true, true)] {
        let folder = tempfile::tempdir().unwrap();
        let site = "https://github.com/o/r/releases/download/v2.0.0/";
        let asset = |name: &str, digest: Option<&str>| {
            let mut asset = json!({"name": name, "browser_download_url": format!("{site}{name}")});
            if let Some(digest) = digest {
                asset["digest"] = digest.into();
            }
            asset
        };
        let mut assets = vec![asset("PKLab-maj.zip", zip_digest)];
        if exe {
            let digest = format!("sha256:{}", "a".repeat(64));
            assets.push(asset("PKLab.exe", Some(&digest)));
        }
        let body = json!({"tag_name": "v2.0.0", "assets": assets}).to_string();
        let source = Source {
            api: serve(body.into_bytes()).url,
            repo: "o/r".into(),
            ..Source::default()
        };
        let host = Arc::new(Fake::default());
        let updater = Updater::open(install(folder.path()), source, host);
        let result = updater.check();
        assert_eq!(updater.release().zip, None);
        assert_eq!(result["light"], light);
    }
}

#[test]
fn unexpected_install_record_does_not_break_update() {
    let (folder, install) = old();
    put(folder.path(), "maj_installee.json", b"[]");
    assert_eq!(update(&install, &[("pklab.html", b"new html")])["ok"], true);
    assert_eq!(text(&folder.path().join("pklab.html")), "new html");
}

#[test]
fn concurrent_update_is_refused() {
    let (folder, install) = old();
    let other = commun::install(folder.path());
    for holder in [&install, &other] {
        let claim = holder.claim().unwrap();
        let result = update(&install, &[("pklab.html", b"new html")]);
        assert_eq!(result["ok"], false);
        let exe = install.apply_exe_update(&serve(b"MZ".to_vec()).url, &digest(b"MZ"), &no());
        assert_eq!(exe["error"], "Mise à jour déjà en cours");
        drop(claim);
        assert_eq!(text(&folder.path().join("pklab.html")), "old html");
    }
}

fn no() -> Progress {
    Progress::default()
}

const NEW: [(&str, &[u8]); 3] = [
    ("pklab.html", b"new html"),
    ("data/a.json", b"new data"),
    ("data/new.json", b"new"),
];

fn state(base: &Path, old: &Tree) -> &'static str {
    let mut now = snapshot(base);
    if now == *old {
        return "old";
    }
    let record = now.remove("maj_installee.json").unwrap_or_default();
    let record: Value = serde_json::from_slice(&record).unwrap_or_default();
    let new: Tree = NEW
        .iter()
        .map(|(name, data)| (name.to_string(), data.to_vec()))
        .collect();
    if record["version"] == "9.9.9" && now == new {
        "new"
    } else {
        "mixed"
    }
}

fn run_injected(fresh: bool, crash: bool, target: usize) -> (usize, Value, [&'static str; 2]) {
    let (folder, mut install) = if fresh {
        let folder = tempfile::tempdir().unwrap();
        std::fs::create_dir(folder.path().join("data")).unwrap();
        let install = install(folder.path());
        (folder, install)
    } else {
        old()
    };
    let base = folder.path();
    let before = snapshot(base);
    let count = Arc::new(AtomicUsize::new(0));
    let (steps, dead) = (Arc::clone(&count), AtomicBool::new(false));
    install.disk = Disk::watched(Arc::new(move |_, _| {
        if dead.load(Ordering::SeqCst) {
            return Err(io::ErrorKind::Other.into());
        }
        if steps.fetch_add(1, Ordering::SeqCst) + 1 == target {
            dead.store(crash, Ordering::SeqCst);
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        Ok(())
    }));
    let result = update(&install, &NEW);
    install.disk = Disk::default();
    let states = [0, 1].map(|_| {
        install.recover();
        state(base, &before)
    });
    (count.load(Ordering::SeqCst), result, states)
}

#[test]
fn every_failure_or_crash_point_ends_old_or_new_without_residue() {
    for fresh in [false, true] {
        for crash in [false, true] {
            for target in 1.. {
                let (total, result, [first, second]) = run_injected(fresh, crash, target);
                if target > total {
                    assert_eq!(result, json!({"ok": true, "version": "9.9.9"}));
                    assert_eq!(first, "new");
                    assert!(target > 20);
                    break;
                }
                assert!(["old", "new"].contains(&first), "{fresh} {crash} {target}");
                assert_eq!(second, first);
                if result["ok"] == true {
                    assert_eq!(first, "new");
                } else if !crash {
                    assert_eq!(first, "old");
                }
            }
        }
    }
}

fn exe_update(old: &[u8], body: &[u8], appimage: bool) -> (TempDir, Value, Vec<String>) {
    let folder = tempfile::tempdir().unwrap();
    let mut install = install(folder.path());
    install.appimage = appimage;
    install.updatable = !appimage;
    std::fs::write(&install.exe, old).unwrap();
    let events = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&events);
    install.disk = Disk::watched(Arc::new(move |name, path| {
        let file = path.file_name().unwrap().to_string_lossy();
        seen.lock().unwrap().push(format!("{name} {file}"));
        Ok(())
    }));
    let url = serve(body.to_vec()).url;
    let result = install.apply_exe_update(&url, &digest(body), &no());
    let events = events.lock().unwrap().clone();
    (folder, result, events)
}

#[test]
fn new_exe_is_synced_to_disk_before_it_replaces_the_old_one() {
    let body = [b"MZ".as_slice(), &[0; 4096]].concat();
    let (folder, result, events) = exe_update(b"MZ old", &body, false);
    assert_eq!(result["ok"], true, "{result}");
    let exe = folder.path().join("PKLab.exe");
    assert_eq!(std::fs::read(&exe).unwrap(), body);
    assert_eq!(text(&folder.path().join("PKLab.exe.old")), "MZ old");
    let at = |event: &str| events.iter().position(|seen| seen == event).unwrap();
    assert!(at("sync PKLab.exe.new") < at("rename PKLab.exe"));
}

#[test]
fn a_disk_without_links_falls_back_to_two_renames() {
    let folder = tempfile::tempdir().unwrap();
    let mut install = install(folder.path());
    std::fs::write(&install.exe, b"MZ old").unwrap();
    install.disk = Disk::watched(Arc::new(|name, _| match name {
        "link" => Err(io::ErrorKind::Unsupported.into()),
        _ => Ok(()),
    }));
    let result =
        install.apply_exe_update(&serve(b"MZ new".to_vec()).url, &digest(b"MZ new"), &no());
    assert_eq!(result, json!({"ok": true, "exe": true}));
    assert_eq!(text(&install.exe), "MZ new");
    assert_eq!(text(&folder.path().join("PKLab.exe.old")), "MZ old");
}

#[test]
fn appimage_replaces_itself_and_stays_executable() {
    let body = [b"\x7fELF".as_slice(), &[0; 4096]].concat();
    let (folder, result, _) = exe_update(b"\x7fELF old", &body, true);
    let image = folder.path().join("PKLab.exe");
    assert_eq!(result["ok"], true, "{result}");
    assert_eq!(std::fs::read(&image).unwrap(), body);
    assert!(!folder.path().join("PKLab.exe.new").exists());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_ne!(image.metadata().unwrap().permissions().mode() & 0o111, 0);
    }
}

#[test]
fn appimage_refuses_a_windows_exe() {
    let body = [b"MZ".as_slice(), &[0; 4096]].concat();
    let (folder, result, _) = exe_update(b"\x7fELF old", &body, true);
    assert_eq!(result["ok"], false);
    let image = std::fs::read(folder.path().join("PKLab.exe")).unwrap();
    assert_eq!(image, b"\x7fELF old");
}

#[test]
fn appimage_restart_relaunches_the_appimage_with_a_clean_environment() {
    let image = Path::new("/x/P.AppImage");
    let install = Install::appimage(Path::new("/b"), image, "1");
    let launch = install.restart_command();
    assert_eq!(launch.program, image);
    let pid = std::process::id().to_string();
    assert_eq!(launch.args, ["--wait-pid", &pid]);
    let env = [
        ("APPIMAGE", "/x/P.AppImage"),
        ("APPDIR", "/tmp/.mount_x"),
        ("PKLAB_RES_DIR", "/tmp/.mount_x/usr/share/pklab"),
        ("_PYI_X", "1"),
        ("HOME", "/h"),
    ];
    let env = install.launch_env(env.map(|(name, value)| (name.into(), value.into())));
    assert_eq!(env, [("HOME".into(), "/h".into())]);
    let windows = Install::windows(Path::new("b"), Path::new("e/PKLab.exe"), "1", false);
    let env = windows.launch_env([("APPDIR".into(), "x".into())]);
    let names: Vec<_> = env.iter().map(|(name, _)| name.to_str().unwrap()).collect();
    assert_eq!(names, ["APPDIR", "PYINSTALLER_RESET_ENVIRONMENT"]);
}

#[test]
fn every_real_resource_has_a_safe_path() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let names = pklab_update::release::resource_files(&root).unwrap();
    assert!(names.contains(&"pklab.html".to_string()));
    for name in names {
        assert!(pklab_update::light::safe_path(&name), "{name}");
    }
}
