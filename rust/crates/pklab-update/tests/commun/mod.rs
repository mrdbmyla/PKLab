#![allow(dead_code)]

use pklab_update::archive::Writer;
use pklab_update::light::sha256;
use pklab_update::{Host, Install};
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub type Tree = BTreeMap<String, Vec<u8>>;

pub fn digest(data: &[u8]) -> String {
    format!("sha256:{}", sha256(data))
}

pub fn zip(files: &[(&str, &[u8])], version: &str) -> Vec<u8> {
    let mut writer = Writer::new(Vec::new(), true);
    let mut hashes = Map::new();
    for (name, data) in files {
        hashes.insert(name.to_string(), sha256(data).into());
        writer.add(name, data).unwrap();
    }
    let manifest = json!({"version": version, "min_exe": "0.0.1", "files": hashes});
    writer
        .add("manifest.json", manifest.to_string().as_bytes())
        .unwrap();
    writer.finish().unwrap()
}

pub struct Server {
    pub url: String,
    pub asked: Arc<AtomicUsize>,
}

pub fn serve(body: Vec<u8>) -> Server {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    assert_ne!(port, 8731);
    let asked = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&asked);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            count.fetch_add(1, Ordering::SeqCst);
            let mut lines = BufReader::new(stream.try_clone().unwrap()).lines();
            while lines.next().is_some_and(|line| !line.unwrap().is_empty()) {}
            let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", body.len());
            let _ = stream.write_all(head.as_bytes());
            for part in body.chunks(1024) {
                if stream.write_all(part).is_err() {
                    break;
                }
            }
        }
    });
    Server {
        url: format!("http://127.0.0.1:{port}/"),
        asked,
    }
}

pub fn put(base: &Path, rel: &str, data: &[u8]) {
    let path = base.join(rel);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, data).unwrap();
}

pub fn snapshot(base: &Path) -> Tree {
    fn walk(root: &Path, folder: &Path, out: &mut Tree) {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            let rel = path.strip_prefix(root).unwrap().to_string_lossy();
            let rel = rel.replace('\\', "/");
            if path.is_dir() {
                if rel.starts_with("_maj") {
                    out.insert(format!("{rel}/"), Vec::new());
                }
                walk(root, &path, out);
            } else {
                out.insert(rel, std::fs::read(&path).unwrap());
            }
        }
    }
    let mut out = Tree::new();
    walk(base, base, &mut out);
    if !cfg!(windows) {
        out.remove("_maj_verrou");
    }
    out
}

pub fn install(base: &Path) -> Install {
    let mut install = Install::new(base, &base.join("PKLab.exe"), "1.0.7");
    install.updatable = true;
    install.min_exe_size = 1;
    install
}

pub fn read_json(path: &Path) -> Value {
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

#[derive(Default)]
pub struct Fake {
    pub busy: AtomicBool,
    pub events: Mutex<Vec<String>>,
    pub free_after: AtomicUsize,
    pub held: AtomicBool,
}

impl Fake {
    pub fn note(&self, event: &str) {
        self.events.lock().unwrap().push(event.to_string());
    }

    pub fn events(&self) -> Vec<String> {
        self.events.lock().unwrap().clone()
    }
}

impl Host for Fake {
    fn busy(&self) -> bool {
        self.busy.load(Ordering::SeqCst)
    }

    fn log(&self, text: &str) {
        self.note(text);
    }

    fn reload_page(&self) {
        self.note("page");
    }

    fn leave(&self) {
        self.note(&format!("leave busy={}", self.busy()));
    }

    fn sleep(&self, time: Duration) {
        self.note(&format!("sleep {}", time.as_secs()));
        if self.free_after.fetch_sub(1, Ordering::SeqCst) == 1 {
            self.busy.store(false, Ordering::SeqCst);
        }
        while self.held.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}
