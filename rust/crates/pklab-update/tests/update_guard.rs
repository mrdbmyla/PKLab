mod commun;

use commun::{digest, put, serve, zip, Fake};
use pklab_update::exe::Progress;
use pklab_update::guard::{Launch, Runner};
use pklab_update::updater::{Asset, Source};
use pklab_update::{Install, Updater};
use serde_json::json;
use std::io;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;
use tempfile::TempDir;

struct Scene {
    folder: TempDir,
    exe: PathBuf,
    old: PathBuf,
    install: Install,
}

fn scene() -> Scene {
    let folder = tempfile::tempdir().unwrap();
    let exe = folder.path().join("PKLab.exe");
    let old = folder.path().join("PKLab.exe.old");
    std::fs::write(&exe, b"MZ new").unwrap();
    std::fs::write(&old, b"MZ old").unwrap();
    let mut install = Install::new(folder.path(), &old, "1.0.7");
    install.frozen = true;
    Scene {
        folder,
        exe,
        old,
        install,
    }
}

type Tick<'a> = Box<dyn FnMut(f64) + 'a>;

struct Script<'a> {
    codes: Vec<Option<i32>>,
    launched: Vec<PathBuf>,
    killed: bool,
    clock: f64,
    tick: Tick<'a>,
    fails: bool,
}

impl<'a> Script<'a> {
    fn new(codes: &[Option<i32>]) -> Self {
        Self {
            codes: codes.to_vec(),
            launched: Vec::new(),
            killed: false,
            clock: 1000.0,
            tick: Box::new(|_| {}),
            fails: false,
        }
    }
}

impl Runner for Script<'_> {
    fn launch(&mut self, launch: &Launch) -> io::Result<()> {
        assert!(launch.args.is_empty());
        if self.fails && self.launched.is_empty() {
            self.launched.push(launch.program.clone());
            return Err(io::ErrorKind::NotFound.into());
        }
        self.launched.push(launch.program.clone());
        Ok(())
    }

    fn poll(&mut self) -> Option<i32> {
        if self.codes.len() > 1 {
            self.codes.remove(0)
        } else {
            self.codes[0]
        }
    }

    fn kill(&mut self) {
        self.killed = true;
    }

    fn sleep(&mut self, time: Duration) {
        self.clock += time.as_secs_f64();
        (self.tick)(self.clock);
    }

    fn clock(&mut self) -> f64 {
        self.clock
    }

    fn wait_pid(&mut self, pid: u32) {
        assert_eq!(pid, 4242);
    }
}

fn assert_rolled_back(scene: &Scene, script: &Script) {
    assert_eq!(std::fs::read(&scene.exe).unwrap(), b"MZ old");
    assert_eq!(scene.install.rejected_version(), "1.0.8");
    assert_eq!(script.launched, [scene.exe.clone(), scene.exe.clone()]);
    assert!(!scene.install.guard_active());
    let mut names: Vec<_> = std::fs::read_dir(scene.folder.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    assert_eq!(names, ["PKLab.exe", "maj_rejet.json"]);
}

#[test]
fn new_version_crash_restores_the_old_one() {
    let scene = scene();
    let mut script = Script::new(&[None, None, Some(1)]);
    scene.install.run_guard(4242, "1.0.8", &mut script);
    assert_rolled_back(&scene, &script);
}

#[test]
fn new_version_that_never_confirms_is_killed_and_rolled_back() {
    let scene = scene();
    let mut script = Script::new(&[None]);
    scene.install.run_guard(4242, "1.0.8", &mut script);
    assert!(script.killed);
    assert!(script.clock >= 1180.0);
    assert_rolled_back(&scene, &script);
}

#[test]
fn a_new_exe_removed_by_an_antivirus_is_replaced_by_the_old_one() {
    let scene = scene();
    std::fs::remove_file(&scene.exe).unwrap();
    let mut script = Script::new(&[None]);
    script.fails = true;
    scene.install.run_guard(4242, "1.0.8", &mut script);
    assert_rolled_back(&scene, &script);
}

#[test]
fn confirmed_start_keeps_the_new_version() {
    let scene = scene();
    let mut script = Script::new(&[None]);
    let install = scene.install.clone();
    script.tick = Box::new(move |clock| {
        if clock > 1005.0 {
            install.confirm_started();
        }
    });
    scene.install.run_guard(4242, "1.0.8", &mut script);
    assert_eq!(std::fs::read(&scene.exe).unwrap(), b"MZ new");
    assert_eq!(scene.install.rejected_version(), "");
    assert_eq!(script.launched, std::slice::from_ref(&scene.exe));
    assert!(!script.killed);
    assert!(!scene.install.guard_active());
}

#[test]
fn player_closing_the_window_is_not_a_failure() {
    let scene = scene();
    let mut script = Script::new(&[None, Some(0)]);
    scene.install.run_guard(4242, "1.0.8", &mut script);
    assert_eq!(std::fs::read(&scene.exe).unwrap(), b"MZ new");
    assert_eq!(scene.install.rejected_version(), "");
}

#[test]
fn old_file_is_kept_while_the_guard_runs() {
    let mut scene = scene();
    let now = pklab_update::guard::now();
    let record = json!({"t": now, "version": "1.0.8"}).to_string();
    put(scene.folder.path(), "maj_garde.json", record.as_bytes());
    scene.install.exe = scene.exe.clone();
    scene.install.cleanup_old_exe(&mut |_| {});
    assert!(scene.old.exists());
    std::fs::remove_file(scene.folder.path().join("maj_garde.json")).unwrap();
    scene.install.cleanup_old_exe(&mut |_| {});
    assert!(!scene.old.exists());
}

#[test]
fn guard_refuses_to_run_from_a_normal_file() {
    let mut scene = scene();
    scene.install.exe = scene.exe.clone();
    let mut script = Script::new(&[Some(1)]);
    scene.install.run_guard(4242, "1.0.8", &mut script);
    assert!(script.launched.is_empty());
    assert_eq!(std::fs::read(&scene.exe).unwrap(), b"MZ new");
}

#[test]
fn download_progress_is_reported() {
    let mut scene = scene();
    scene.install.exe = scene.exe.clone();
    scene.install.updatable = true;
    scene.install.min_exe_size = 1;
    let body = [b"MZ".as_slice(), &[0; 5 << 20]].concat();
    let url = serve(body.clone()).url;
    let progress = Progress::default();
    let (result, seen) = std::thread::scope(|scope| {
        let work = scope.spawn(|| {
            scene
                .install
                .apply_exe_update(&url, &digest(&body), &progress)
        });
        let mut seen = Vec::new();
        while !work.is_finished() {
            seen.push(progress.value());
            std::thread::yield_now();
        }
        (work.join().unwrap(), seen)
    });
    assert_eq!(result["ok"], true, "{result}");
    let size = body.len() as u64;
    let done = |value: &serde_json::Value| value["done"].as_u64().unwrap();
    assert!(seen.iter().any(|now| now["total"] == size));
    assert!(seen.iter().any(|now| (1..size).contains(&done(now))));
    assert_eq!(progress.value(), json!({"done": size, "total": size}));
}

struct Release {
    folder: TempDir,
    host: Arc<Fake>,
    updater: Arc<Updater>,
}

fn release(zip: Option<&[u8]>, exe: Option<&[u8]>, appimage: Option<&[u8]>) -> Release {
    let folder = tempfile::tempdir().unwrap();
    let base = folder.path().join("base");
    std::fs::create_dir(&base).unwrap();
    let mut install = Install::new(&base, &folder.path().join("PKLab.exe"), "1.0.6");
    std::fs::write(&install.exe, b"MZ old").unwrap();
    install.updatable = appimage.is_none();
    install.appimage = appimage.is_some();
    install.min_exe_size = 1;
    let mut assets = Vec::new();
    let mut site = String::new();
    let named = [
        ("PKLab-maj.zip", zip),
        ("PKLab.exe", exe),
        ("PKLab-x86_64.AppImage", appimage),
    ];
    for (name, data) in named {
        if let Some(data) = data {
            let url = serve(data.to_vec()).url;
            site.clone_from(&url);
            assets.push(json!({"name": name, "digest": digest(data),
                "browser_download_url": format!("{url}/r/releases/download/x")}));
        }
    }
    assert_eq!(assets.len(), 1);
    let body = json!({"tag_name": "v1.0.8", "assets": assets}).to_string();
    let source = Source {
        api: serve(body.into_bytes()).url,
        site,
        repo: "r".into(),
    };
    let host = Arc::new(Fake::default());
    let updater = Updater::open(install, source, host.clone());
    assert_eq!(updater.check()["newer"], true);
    Release {
        folder,
        host,
        updater,
    }
}

#[test]
fn light_update_reloads_the_page_without_restarting() {
    let release = release(Some(&zip(&[("pklab.html", b"new")], "1.0.8")), None, None);
    let result = release.updater.apply();
    assert!(result["ok"] == true && result["reload"] == true, "{result}");
    assert_eq!(result.get("restart"), None);
    assert_eq!(release.host.events(), ["Mise à jour installée : 1.0.8"]);
    assert_eq!(release.updater.version(), "1.0.8");
}

#[test]
fn exe_update_waits_for_the_game_to_close() {
    let release = release(None, Some(b"MZ new"), None);
    release.host.busy.store(true, Ordering::SeqCst);
    let result = release.updater.install_release();
    assert!(result["restart"] == true && result["deferred"] == true);
    assert_eq!(release.updater.installed(), "1.0.8");
}

#[test]
fn a_second_install_before_the_restart_keeps_the_good_copy() {
    let release = release(None, Some(b"MZ new"), None);
    release.host.busy.store(true, Ordering::SeqCst);
    let first = release.updater.install_release();
    for again in [release.updater.install_release(), release.updater.apply()] {
        assert_eq!(again, first);
    }
    let read = |name: &str| std::fs::read(release.folder.path().join(name)).unwrap();
    assert_eq!(read("PKLab.exe"), b"MZ new");
    assert_eq!(read("PKLab.exe.old"), b"MZ old");
}

#[test]
fn appimage_install_downloads_the_appimage_asset() {
    let release = release(None, None, Some(b"\x7fELF new"));
    let got: Option<Asset> = release.updater.release().appimage;
    assert!(got.is_some());
    let result = release.updater.install_release();
    assert!(result["ok"] == true && result["restart"] == true);
    let image = std::fs::read(release.folder.path().join("PKLab.exe")).unwrap();
    assert_eq!(image, b"\x7fELF new");
}

fn light() -> Release {
    let release = release(Some(&zip(&[("pklab.html", b"new")], "1.0.8")), None, None);
    assert_eq!(release.updater.install_release()["ok"], true);
    release
}

fn page(release: &Release) -> bool {
    release.folder.path().join("base/pklab.html").exists()
}

fn wait_for(release: &Release, event: &str) {
    for _ in 0..500 {
        if release.host.events().iter().any(|seen| seen == event) {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("{event} : {:?}", release.host.events());
}

#[test]
fn light_update_whose_page_never_starts_is_undone() {
    let release = light();
    release.updater.reloading();
    wait_for(&release, "page");
    assert!(release.host.events().contains(&"sleep 90".to_string()));
    assert!(!page(&release));
    assert_eq!(release.updater.install.rejected_version(), "1.0.8");
    assert_eq!(release.updater.version(), "1.0.6");
    assert_eq!(release.updater.check()["canUpdate"], false);
}

#[test]
fn light_update_confirmed_by_the_new_page_is_kept() {
    let release = light();
    assert_eq!(release.updater.page_started()["confirmed"], false);
    release.host.held.store(true, Ordering::SeqCst);
    release.updater.reloading();
    assert_eq!(release.updater.page_started()["confirmed"], true);
    release.host.held.store(false, Ordering::SeqCst);
    release.updater.light_guard("1.0.8");
    assert!(page(&release));
    assert_eq!(release.updater.install.rejected_version(), "");
    assert_eq!(release.updater.version(), "1.0.8");
}

#[test]
fn light_guard_waits_for_the_page_reload() {
    let release = light();
    release.updater.light_guard("1.0.8");
    assert!(page(&release));
}

#[test]
fn restart_starts_only_once_no_game_is_running() {
    let release = release(None, Some(b"MZ new"), None);
    let program = std::env::current_exe().unwrap();
    std::fs::copy(program, release.folder.path().join("PKLab.exe.old")).unwrap();
    release.host.busy.store(true, Ordering::SeqCst);
    release.host.free_after.store(3, Ordering::SeqCst);
    release.updater.restart_after_update();
    let expected = ["sleep 1", "sleep 2", "sleep 2", "leave busy=false"];
    assert_eq!(release.host.events(), expected);
}

#[test]
fn a_guard_that_cannot_start_keeps_the_running_version() {
    let release = release(None, Some(b"MZ new"), None);
    release.updater.restart_after_update();
    assert_eq!(release.host.events(), ["sleep 1"]);
}
