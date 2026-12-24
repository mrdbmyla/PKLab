use pklab_update::exe::Progress;
use pklab_update::guard::wait_pid;
use pklab_update::{payload, Disk, Host, Install, Mode, Source, System, Updater};
use serde_json::{json, Value};
use std::io::{self, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

const LIFE: Duration = Duration::from_secs(400);

struct Essai {
    journal: PathBuf,
    version: String,
}

impl Essai {
    fn note(&self, event: &str, detail: &str) {
        let line = json!({"version": self.version, "event": event, "detail": detail,
            "langage": "rust", "pid": std::process::id()});
        let file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.journal);
        if let Ok(mut file) = file {
            let _ = writeln!(file, "{line}");
        }
    }
}

impl Host for Essai {
    fn busy(&self) -> bool {
        false
    }

    fn log(&self, text: &str) {
        self.note("journal", text);
    }

    fn reload_page(&self) {
        self.note("page", "");
    }

    fn leave(&self) {
        self.note("sortie", "");
        std::process::exit(0);
    }
}

fn local(name: &str) -> String {
    let value = std::env::var(name).unwrap_or_default();
    assert!(value.starts_with("http://127.0.0.1:"), "{name}={value}");
    value
}

fn program(exe: &Path, version: &str) -> i32 {
    let root = PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap());
    let base = root.join("PKLab");
    std::fs::create_dir_all(&base).unwrap();
    let install = Install::windows(&base, exe, version, false);
    let essai = Arc::new(Essai {
        journal: root.join("journal.txt"),
        version: version.to_string(),
    });
    let args: Vec<String> = std::env::args().collect();
    match Mode::read(&args) {
        Mode::Guard { parent, version } => {
            essai.note("garde", &version);
            install.run_guard(parent, &version, &mut System::default());
            essai.note("garde finie", &version);
            return 0;
        }
        Mode::Refused => return 0,
        Mode::Start { wait } => wait.into_iter().for_each(wait_pid),
    }
    let source = Source {
        api: local("ESSAI_API"),
        site: local("ESSAI_SITE"),
        ..Source::default()
    };
    let port = std::env::var("ESSAI_PORT").unwrap().parse().unwrap();
    let Ok(_alone) = TcpListener::bind(("127.0.0.1", port)) else {
        essai.note("déjà ouvert", "");
        return 0;
    };
    let begin = Instant::now();
    let unpacked = match install.unpack() {
        Ok(unpacked) => unpacked,
        Err(error) => {
            essai.note("ressources", &error.to_string());
            return 1;
        }
    };
    #[cfg(windows)]
    unpacked.load().unwrap();
    essai.note(
        "ressources prêtes",
        &begin.elapsed().as_millis().to_string(),
    );
    let updater = Updater::open(install, source, essai.clone());
    let read = |name: &str| {
        std::fs::read_to_string(base.join(name))
            .or_else(|_| std::fs::read_to_string(unpacked.resources().join(name)))
            .unwrap_or_default()
    };
    let behaviour = read("data/comportement.txt");
    essai.note("démarre", &updater.version());
    if behaviour.contains("plante") {
        return 3;
    }
    if !behaviour.contains("muet") {
        essai.note("confirme", &updater.page_started().to_string());
    }
    if std::env::var_os("ESSAI_AUTO").is_some() {
        let check = updater.check();
        essai.note("vérifie", &check.to_string());
        if check["newer"] == true && check["canUpdate"] == true {
            essai.note("installe", &updater.apply().to_string());
        }
    }
    let begin = Instant::now();
    while begin.elapsed() < LIFE && !root.join("arret").exists() {
        std::thread::sleep(Duration::from_millis(100));
    }
    0
}

fn watched(order: &Value, count: Arc<AtomicUsize>) -> Disk {
    let target = order["at"].as_u64().unwrap_or(0) as usize;
    let mode = order["mode"].as_str().unwrap_or("").to_string();
    let dead = AtomicBool::new(false);
    Disk::watched(Arc::new(move |name, path| {
        let here = count.fetch_add(1, Ordering::SeqCst) + 1;
        if here == target && mode == "tue" {
            println!("ICI {name} {}", path.display());
            io::stdout().flush()?;
            std::thread::sleep(LIFE);
        }
        let full = mode == "plein" && matches!(name, "create" | "write" | "sync" | "mkdir");
        if here >= target && target > 0 && full {
            dead.store(true, Ordering::SeqCst);
        }
        if full && dead.load(Ordering::SeqCst) {
            return Err(io::ErrorKind::StorageFull.into());
        }
        if here == target && mode == "refus" {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        Ok(())
    }))
}

fn order(order: &Value) -> Value {
    let get = |name: &str| order[name].as_str().unwrap_or("");
    let count = Arc::new(AtomicUsize::new(0));
    let (base, exe) = (Path::new(get("base")), Path::new(get("exe")));
    let mut install = Install::windows(base, exe, get("version"), false);
    install.disk = watched(order, Arc::clone(&count));
    install.updatable = order["updatable"] != false;
    install.appimage = order["appimage"] == true;
    if let Some(size) = order["min"].as_u64() {
        install.min_exe_size = size;
    }
    let essai = Arc::new(Essai {
        journal: base.join("journal.txt"),
        version: String::new(),
    });
    let progress = Progress::default();
    let result = match get("op") {
        "legere" => install.apply_light_update(get("url"), get("digest"), get("expected")),
        "exe" => {
            let result = install.apply_exe_update(get("url"), get("digest"), &progress);
            json!({"result": result, "progress": progress.value()})
        }
        "retablir" => install.recover().into(),
        "reprise" => install.settle().into(),
        "version" => install.light_version().into(),
        "nettoie" => {
            install.cleanup_old_exe(&mut |_| {});
            Value::Null
        }
        "extrait" => install
            .unpack()
            .map_or_else(|e| e.to_string(), |_| "ok".into())
            .into(),
        "verifie" => {
            let source = Source {
                api: get("api").into(),
                site: get("site").into(),
                ..Source::default()
            };
            let updater = Updater::open(install, source, essai);
            let check = updater.check();
            let release = updater.release();
            let part = |asset: Option<pklab_update::updater::Asset>| {
                asset.map(|asset| json!([asset.url, asset.digest, asset.version]))
            };
            json!({"result": check, "page": release.page, "zip": part(release.zip),
                "exe": part(release.exe), "appimage": part(release.appimage)})
        }
        other => panic!("{other}"),
    };
    json!({"result": result, "count": count.load(Ordering::SeqCst)})
}

fn main() {
    let exe = std::env::current_exe().unwrap();
    let own = if exe.extension().is_some_and(|end| end == "old") {
        PathBuf::from(exe.to_string_lossy().trim_end_matches(".old"))
    } else {
        exe.clone()
    };
    if own.file_name().is_some_and(|name| name == "PKLab.exe") {
        let version = payload::packed_version(&exe).unwrap_or_default();
        std::process::exit(program(&exe, &version));
    }
    for line in io::stdin().lines() {
        let line = line.unwrap();
        println!("{}", order(&serde_json::from_str(&line).unwrap()));
        io::stdout().flush().unwrap();
    }
}
