mod commun;

use commun::{digest, put, serve, snapshot, Fake, Tree};
use pklab_update::archive::Writer;
use pklab_update::exe::{Progress, APPIMAGE_NAME, EXE_NAME};
use pklab_update::guard::{Launch, Runner, GUARD_FILE, OK_FILE};
use pklab_update::mac::{inspect, MAC_NAME};
use pklab_update::release::{check_online, Checker};
use pklab_update::{Disk, Install, Source, Updater};
use serde_json::{json, Value};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

const FILE: u32 = 0o100644;
const PROGRAM: u32 = 0o100755;
const FOLDER: u32 = 0o040755;
const LINK: u32 = 0o120777;
const ARM64: u32 = 0x0100_000c;
const X86_64: u32 = 0x0100_0007;

fn thin(cpu: u32) -> Vec<u8> {
    [0xfeed_facf_u32.to_le_bytes(), cpu.to_le_bytes(), *b"code"].concat()
}

fn fat(slices: &[(u32, Vec<u8>)]) -> Vec<u8> {
    let mut words = vec![0xcafe_babe, slices.len() as u32];
    let mut at = 8 + 20 * slices.len();
    for (cpu, slice) in slices {
        words.extend([*cpu, 0, at as u32, slice.len() as u32, 0]);
        at += slice.len();
    }
    let mut data: Vec<u8> = words.into_iter().flat_map(u32::to_be_bytes).collect();
    data.extend(slices.iter().flat_map(|(_, slice)| slice));
    data
}

fn macho() -> Vec<u8> {
    fat(&[(X86_64, thin(X86_64)), (ARM64, thin(ARM64))])
}

fn plist(version: &str) -> Vec<u8> {
    format!(
        "<plist><dict>\n<key>CFBundleIdentifier</key>\n<string>io.github.mrdbmyla.pklab</string>\n\
         <key>CFBundleShortVersionString</key>\n<string>{version}</string>\n</dict></plist>"
    )
    .into_bytes()
}

fn archive(entries: &[(&str, &[u8], u32)]) -> Vec<u8> {
    let mut writer = Writer::new(Vec::new(), true);
    for (name, data, mode) in entries {
        writer.add_mode(name, data, *mode).unwrap();
    }
    writer.finish().unwrap()
}

fn package_with(version: &str, extra: &[(&str, &[u8], u32)]) -> Vec<u8> {
    let info = plist(version);
    let macho = macho();
    let mut entries: Vec<(&str, &[u8], u32)> = vec![
        ("PKLab.app/", b"", FOLDER),
        ("PKLab.app/Contents/Info.plist", &info, FILE),
        ("PKLab.app/Contents/MacOS/PKLab", &macho, PROGRAM),
        ("PKLab.app/Contents/Resources/pklab.html", b"new", FILE),
    ];
    entries.extend_from_slice(extra);
    archive(&entries)
}

fn package(version: &str) -> Vec<u8> {
    package_with(version, &[])
}

struct Mac {
    folder: tempfile::TempDir,
    base: PathBuf,
    apps: PathBuf,
    bundle: PathBuf,
    install: Install,
}

fn mac() -> Mac {
    let folder = tempfile::tempdir().unwrap();
    let base = folder.path().join("data");
    let apps = folder.path().join("Applications");
    let bundle = apps.join("PKLab.app");
    std::fs::create_dir_all(&base).unwrap();
    put(&bundle, "Contents/Info.plist", &plist("1.0.7"));
    put(&bundle, "Contents/MacOS/PKLab", b"old program");
    put(&bundle, "Contents/Resources/pklab.html", b"old");
    let install = sealed(&base, &bundle);
    Mac {
        folder,
        base,
        apps,
        bundle,
        install,
    }
}

fn sealed(base: &Path, bundle: &Path) -> Install {
    let mut install = Install::mac(base, &bundle.join("Contents/MacOS/PKLab"), "1.0.7");
    install.min_exe_size = 1;
    install.seal = |_| true;
    install
}

fn apply(install: &Install, data: Vec<u8>) -> Value {
    let wanted = digest(&data);
    let server = serve(data);
    install.apply_mac_update(&server.url, &wanted, "1.0.8", &Progress::default())
}

fn program(bundle: &Path) -> Vec<u8> {
    std::fs::read(bundle.join("Contents/MacOS/PKLab")).unwrap()
}

fn apps_tree(mac: &Mac) -> Tree {
    snapshot(&mac.apps)
}

fn names(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort_unstable();
    names
}

#[test]
fn a_good_package_replaces_the_bundle_and_keeps_the_original() {
    let mac = mac();
    let result = apply(&mac.install, package("1.0.8"));
    assert_eq!(result, json!({"ok": true, "exe": true}));
    assert_eq!(program(&mac.bundle), macho());
    assert_eq!(program(&mac.apps.join("PKLab.app.old")), b"old program");
    assert_eq!(names(&mac.apps), ["PKLab.app", "PKLab.app.old"]);
    assert!(!mac.base.join("_maj_mac.zip").exists());
}

#[test]
fn a_bundle_with_its_vulkan_library_is_installed_whole() {
    let mac = mac();
    let folder = "PKLab.app/Contents/Frameworks/";
    let library = "PKLab.app/Contents/Frameworks/libMoltenVK.dylib";
    let macho = macho();
    let extra: &[(&str, &[u8], u32)] = &[(folder, b"", FOLDER), (library, &macho, PROGRAM)];
    let result = apply(&mac.install, package_with("1.0.8", extra));
    assert_eq!(result, json!({"ok": true, "exe": true}));
    let library = mac.bundle.join("Contents/Frameworks/libMoltenVK.dylib");
    assert_eq!(std::fs::read(library).unwrap(), macho);
}

#[test]
fn a_renamed_bundle_keeps_its_name() {
    let mac = mac();
    let other = mac.apps.join("PKLab 2.app");
    std::fs::rename(&mac.bundle, &other).unwrap();
    let result = apply(&sealed(&mac.base, &other), package("1.0.8"));
    assert_eq!(result["ok"], true, "{result}");
    assert_eq!(program(&other), macho());
    assert_eq!(names(&mac.apps), ["PKLab 2.app", "PKLab 2.app.old"]);
}

#[test]
fn hostile_or_foreign_packages_leave_everything_untouched() {
    let info = plist("1.0.8");
    let bad: Vec<(&str, Vec<u8>)> = vec![
        ("exe", b"MZ windows program".to_vec()),
        ("appimage", b"\x7fELF linux program".to_vec()),
        (
            "parent",
            package_with("1.0.8", &[("PKLab.app/../../out", b"x", FILE)]),
        ),
        (
            "outside",
            package_with("1.0.8", &[("Other.app/file", b"x", FILE)]),
        ),
        (
            "absolute",
            package_with("1.0.8", &[("/tmp/out", b"x", FILE)]),
        ),
        (
            "backslash",
            package_with("1.0.8", &[("PKLab.app/a\\..\\b", b"x", FILE)]),
        ),
        (
            "drive",
            package_with("1.0.8", &[("PKLab.app/C:", b"x", FILE)]),
        ),
        (
            "symlink",
            package_with("1.0.8", &[("PKLab.app/Contents/l", b"/etc", LINK)]),
        ),
        (
            "device",
            package_with("1.0.8", &[("PKLab.app/Contents/d", b"", 0o020644)]),
        ),
        (
            "case",
            package_with("1.0.8", &[("PKLab.app/Contents/info.plist", b"x", FILE)]),
        ),
        ("version", package("1.0.9")),
        (
            "no program",
            archive(&[
                ("PKLab.app/Contents/Info.plist", &info, FILE),
                ("PKLab.app/Contents/Resources/pklab.html", b"new", FILE),
            ]),
        ),
        (
            "wrong program",
            archive(&[
                ("PKLab.app/Contents/Info.plist", &info, FILE),
                ("PKLab.app/Contents/MacOS/PKLab", b"\x7fELF", PROGRAM),
                ("PKLab.app/Contents/Resources/pklab.html", b"new", FILE),
            ]),
        ),
        (
            "not executable",
            archive(&[
                ("PKLab.app/Contents/Info.plist", &info, FILE),
                ("PKLab.app/Contents/MacOS/PKLab", &macho(), FILE),
                ("PKLab.app/Contents/Resources/pklab.html", b"new", FILE),
            ]),
        ),
    ];
    for (name, data) in bad {
        let mac = mac();
        let before = apps_tree(&mac);
        let result = apply(&mac.install, data);
        assert_eq!(result["ok"], false, "{name}");
        assert_eq!(apps_tree(&mac), before, "{name}");
        assert_eq!(names(&mac.apps), ["PKLab.app"], "{name}");
        assert_eq!(names(mac.folder.path()), ["Applications", "data"], "{name}");
        assert!(!mac.base.join("_maj_mac.zip").exists(), "{name}");
    }
}

#[test]
fn a_package_without_both_architectures_is_refused() {
    let (arm, intel) = ((ARM64, thin(ARM64)), (X86_64, thin(X86_64)));
    let whole = macho();
    let bad = [
        thin(ARM64),
        thin(X86_64),
        fat(std::slice::from_ref(&arm)),
        fat(&[arm.clone(), arm.clone()]),
        fat(&[(X86_64, thin(ARM64)), arm.clone()]),
        fat(&[intel.clone(), arm.clone(), arm.clone()]),
        whole[..whole.len() - 1].to_vec(),
        whole[..10].to_vec(),
    ];
    let info = plist("1.0.8");
    for (index, data) in bad.iter().enumerate() {
        let program = archive(&[
            ("PKLab.app/Contents/Info.plist", &info, FILE),
            ("PKLab.app/Contents/MacOS/PKLab", data, PROGRAM),
            ("PKLab.app/Contents/Resources/pklab.html", b"new", FILE),
        ]);
        let library = "PKLab.app/Contents/Frameworks/libMoltenVK.dylib";
        let library = package_with("1.0.8", &[(library, data, PROGRAM)]);
        for package in [program, library] {
            let mac = mac();
            let before = apps_tree(&mac);
            assert_eq!(apply(&mac.install, package)["ok"], false, "{index}");
            assert_eq!(apps_tree(&mac), before, "{index}");
        }
    }
    let swapped = fat(&[arm, intel]);
    let package = archive(&[
        ("PKLab.app/Contents/Info.plist", &info, FILE),
        ("PKLab.app/Contents/MacOS/PKLab", &swapped, PROGRAM),
        ("PKLab.app/Contents/Resources/pklab.html", b"new", FILE),
    ]);
    assert_eq!(apply(&mac().install, package)["ok"], true);
}

#[test]
fn a_wrong_digest_or_a_broken_seal_is_refused() {
    let mut mac = mac();
    let before = apps_tree(&mac);
    let server = serve(package("1.0.8"));
    let other = digest(b"other");
    let result = mac
        .install
        .apply_mac_update(&server.url, &other, "1.0.8", &Progress::default());
    assert_eq!(result["ok"], false);
    mac.install.seal = |_| false;
    assert_eq!(apply(&mac.install, package("1.0.8"))["ok"], false);
    assert_eq!(apps_tree(&mac), before);
    assert_eq!(names(&mac.apps), ["PKLab.app"]);
}

#[test]
fn every_failing_step_restores_the_original() {
    for step in ["create", "write", "sync", "mkdir", "rename"] {
        for at in 0..16 {
            let mut mac = mac();
            let before = apps_tree(&mac);
            let seen = Arc::new(AtomicUsize::new(0));
            let count = Arc::clone(&seen);
            mac.install.disk = Disk::watched(Arc::new(move |name, _| {
                if name == step && count.fetch_add(1, Ordering::SeqCst) == at {
                    return Err(io::Error::other("cut"));
                }
                Ok(())
            }));
            let result = apply(&mac.install, package("1.0.8"));
            if seen.load(Ordering::SeqCst) <= at {
                assert_eq!(result["ok"], true, "{step} {at}");
                break;
            }
            assert_eq!(result["ok"], false, "{step} {at}");
            assert_eq!(apps_tree(&mac), before, "{step} {at}");
            assert_eq!(names(&mac.apps), ["PKLab.app"], "{step} {at}");
        }
    }
}

#[test]
fn translocated_or_read_only_installs_only_offer_the_page() {
    let mac = mac();
    let moved = mac.folder.path().join("AppTranslocation/1/d/PKLab.app");
    put(&moved, "Contents/MacOS/PKLab", b"old program");
    let translocated = sealed(&mac.base, &moved);
    assert!(translocated.mac_blocked().is_some());
    let result = apply(&translocated, package("1.0.8"));
    assert_eq!(result["needPage"], true);
    assert_eq!(program(&moved), b"old program");

    let mut read_only = sealed(&mac.base, &mac.bundle);
    read_only.disk = Disk::watched(Arc::new(|name, _| match name {
        "mkdir" => Err(io::ErrorKind::PermissionDenied.into()),
        _ => Ok(()),
    }));
    assert!(read_only.mac_blocked().is_some());
    assert_eq!(apply(&read_only, package("1.0.8"))["needPage"], true);
    assert_eq!(program(&mac.bundle), b"old program");
    assert!(mac.install.mac_blocked().is_none());
    assert_eq!(names(&mac.apps), ["PKLab.app"]);
}

#[test]
fn a_program_outside_a_bundle_is_never_updated() {
    let folder = tempfile::tempdir().unwrap();
    put(folder.path(), "PKLab", b"bare");
    let install = Install::mac(folder.path(), &folder.path().join("PKLab"), "1.0.7");
    assert!(install.bundle.is_none());
    assert_eq!(apply(&install, package("1.0.8"))["needPage"], true);
}

#[test]
fn the_lock_keeps_a_second_instance_out() {
    let mac = mac();
    let claim = mac.install.claim().unwrap();
    let other = sealed(&mac.base, &mac.bundle);
    assert_eq!(apply(&other, package("1.0.8"))["ok"], false);
    drop(claim);
    assert_eq!(program(&mac.bundle), b"old program");
}

#[test]
fn a_mac_takes_only_its_own_asset_and_others_never_take_it() {
    let mac = mac();
    let site = "http://127.0.0.1:1/site";
    let source = |api: String| Source {
        api,
        site: site.into(),
        repo: "o/r".into(),
    };
    let listing = |names: &[&str]| {
        let assets: Vec<Value> = names
            .iter()
            .map(|name| {
                json!({"name": name, "digest": digest(b"x"),
                    "browser_download_url": format!("{site}/o/r/releases/download/v/{name}")})
            })
            .collect();
        json!({"tag_name": "v1.0.8", "html_url": format!("{site}/o/r/releases/tag/v"),
            "body": "- a", "assets": assets})
        .to_string()
        .into_bytes()
    };
    let check = |install: Install, names: &[&str]| {
        let server = serve(listing(names));
        let host = Arc::new(Fake::default());
        let updater = Updater::open(
            install,
            source(server.url.trim_end_matches('/').into()),
            host,
        );
        let answer = updater.check();
        (answer, updater.release())
    };

    let (answer, release) = check(mac.install.clone(), &[EXE_NAME, APPIMAGE_NAME, MAC_NAME]);
    assert_eq!(answer["canUpdate"], true);
    assert_eq!(answer["light"], true);
    assert!(release.mac.is_some());
    assert_eq!(answer.get("blocked"), Some(&Value::Null));
    let moved = mac.folder.path().join("AppTranslocation/1/d/PKLab.app");
    let (answer, _) = check(sealed(&mac.base, &moved), &[MAC_NAME]);
    assert_eq!(
        answer["blocked"],
        "Déplace PKLab dans Applications pour pouvoir le mettre à jour"
    );
    assert_eq!(answer["canUpdate"], false);

    let (answer, _) = check(mac.install.clone(), &[EXE_NAME, APPIMAGE_NAME]);
    assert_eq!(answer["canUpdate"], false);
    assert_eq!(answer["light"], false);

    let windows = commun::install(&mac.base);
    let (answer, release) = check(windows, &[MAC_NAME]);
    assert!(answer.get("blocked").is_none());
    assert_eq!(answer["light"], false);
    assert!(release.exe.is_none() && release.appimage.is_none());

    let linux = Install::appimage(&mac.base, &mac.base.join("x.AppImage"), "1.0.7");
    let (answer, _) = check(linux, &[MAC_NAME]);
    assert!(answer.get("blocked").is_none());
    assert_eq!(answer["light"], false);
}

#[test]
fn the_release_checks_cover_the_mac_package_when_present() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join(MAC_NAME);
    let checker = Checker {
        min_exe_size: 1,
        ..Checker::default()
    };
    let about_mac = |errors: Vec<String>| -> Vec<String> {
        errors
            .into_iter()
            .filter(|error| error.contains(MAC_NAME))
            .collect()
    };
    assert!(about_mac(checker.folder(folder.path(), "1.0.8", None).0).is_empty());
    std::fs::write(&path, package("1.0.8")).unwrap();
    assert!(inspect(&path, "1.0.8").is_ok());
    assert!(about_mac(checker.folder(folder.path(), "1.0.8", None).0).is_empty());
    let online = check_online(folder.path(), "1.0.8", &json!({"tag_name": "v1.0.8"}));
    assert_eq!(about_mac(online).len(), 1);
    std::fs::write(&path, package("1.0.7")).unwrap();
    assert_eq!(
        about_mac(checker.folder(folder.path(), "1.0.8", None).0).len(),
        1
    );
}

struct Script {
    launched: Vec<Launch>,
    code: Option<i32>,
    confirm: Option<PathBuf>,
    killed: bool,
    time: f64,
}

impl Script {
    fn new(code: Option<i32>, confirm: Option<PathBuf>) -> Self {
        Self {
            launched: Vec::new(),
            code,
            confirm,
            killed: false,
            time: 0.0,
        }
    }
}

impl Runner for Script {
    fn launch(&mut self, launch: &Launch) -> io::Result<()> {
        self.launched.push(Launch {
            program: launch.program.clone(),
            args: launch.args.clone(),
            env: Vec::new(),
        });
        Ok(())
    }

    fn poll(&mut self) -> Option<i32> {
        self.code
    }

    fn kill(&mut self) {
        self.killed = true;
    }

    fn sleep(&mut self, time: Duration) {
        self.time += time.as_secs_f64();
        if let Some(path) = &self.confirm {
            std::fs::write(path, "1").unwrap();
        }
    }

    fn clock(&mut self) -> f64 {
        self.time
    }

    fn wait_pid(&mut self, _pid: u32) {}
}

fn guarded(script: &mut Script, mac: &Mac) {
    assert_eq!(apply(&mac.install, package("1.0.8"))["ok"], true);
    let command = mac.install.mac_guard_command("1.0.8");
    let old = mac.apps.join("PKLab.app.old");
    assert_eq!(command.program, old.join("Contents/MacOS/PKLab"));
    assert_eq!(command.args[0], "--update-guard");
    let guard = sealed(&mac.base, &old);
    assert_eq!(guard.bundle.as_ref(), Some(&mac.bundle));
    guard.run_bundle_guard(1, "1.0.8", script);
}

#[test]
fn a_new_version_that_starts_is_kept_then_cleaned() {
    let mac = mac();
    let mut script = Script::new(None, Some(mac.base.join(OK_FILE)));
    guarded(&mut script, &mac);
    assert_eq!(program(&mac.bundle), macho());
    assert_eq!(script.launched.len(), 1);
    assert!(!mac.base.join(GUARD_FILE).exists());
    mac.install.cleanup_old_exe(&mut |_| {});
    assert_eq!(names(&mac.apps), ["PKLab.app"]);
}

#[test]
fn a_new_version_that_does_not_start_is_rolled_back() {
    for code in [Some(1), None] {
        let mac = mac();
        let mut script = Script::new(code, None);
        guarded(&mut script, &mac);
        assert_eq!(program(&mac.bundle), b"old program");
        assert_eq!(names(&mac.apps), ["PKLab.app"]);
        assert!(script.killed);
        assert_eq!(script.launched.len(), 2);
        assert_eq!(mac.install.rejected_version(), "1.0.8");
        assert!(!mac.base.join(GUARD_FILE).exists());
    }
}
