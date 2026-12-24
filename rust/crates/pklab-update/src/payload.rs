use crate::archive::{Archive, Writer};
use crate::disk::{files, inside};
use crate::install::{Install, MAX_EXE_SIZE, MIN_EXE_SIZE};
use crate::light::sha256;
use serde_json::{json, Map, Value};
use std::collections::HashSet;
use std::fs::File;
use std::io::{self, BufReader, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

pub const LOADER: &str = "WebView2Loader.dll";
pub const RESOURCES: &str = "pklab_res";
pub const FOLDER: &str = "moteur";
const MANIFEST: &str = "manifest.json";
const READY: &str = "pret";
const WORKERS: usize = 8;

fn broken(reason: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, reason.to_string())
}

pub fn pack(stub: &[u8], version: &str, items: &[(String, Vec<u8>)]) -> io::Result<Vec<u8>> {
    if !stub.starts_with(b"MZ") {
        return Err(broken("l'exe de base n'est pas un programme Windows"));
    }
    if !items.iter().any(|(name, _)| name == LOADER) {
        return Err(broken("WebView2Loader.dll manque"));
    }
    if let Some((name, _)) = items.iter().find(|(name, _)| !portable(name)) {
        return Err(broken(&format!("chemin refusé : {name}")));
    }
    let hashes: Map<String, Value> = items
        .iter()
        .map(|(name, data)| (name.clone(), sha256(data).into()))
        .collect();
    let manifest = json!({"version": version, "files": hashes}).to_string();
    for packed in [true, false] {
        let mut out = stub.to_vec();
        let mut writer = Writer::new(Vec::new(), packed);
        for (name, data) in items {
            writer.add(name, data)?;
        }
        writer.add(MANIFEST, manifest.as_bytes())?;
        out.write_all(&writer.finish()?)?;
        if (MIN_EXE_SIZE..=MAX_EXE_SIZE).contains(&(out.len() as u64)) {
            return Ok(out);
        }
    }
    Err(broken(
        "taille refusée par les PKLab installés (20 à 400 Mio)",
    ))
}

fn portable(name: &str) -> bool {
    match name.split_once('/') {
        None => name == LOADER,
        Some((RESOURCES, rest)) => {
            !rest.is_empty() && crate::light::safe_path(&format!("data/{rest}"))
        }
        Some(_) => false,
    }
}

type Zip = Archive<BufReader<File>>;

struct Content {
    version: String,
    mark: String,
    files: Map<String, Value>,
}

fn content(zip: &mut Zip) -> io::Result<Content> {
    let raw = zip.read(MANIFEST)?;
    let mut manifest: Map<String, Value> = serde_json::from_slice(&raw)?;
    let version = manifest.get("version").and_then(Value::as_str);
    let version = version.ok_or_else(|| broken("version"))?.to_string();
    let numbered = |c: char| c.is_ascii_digit() || c == '.';
    match manifest.remove("files") {
        Some(Value::Object(files))
            if files.keys().all(|name| portable(name))
                && files.contains_key(LOADER)
                && version.chars().all(numbered) =>
        {
            Ok(Content {
                version,
                mark: sha256(&raw)[..12].to_string(),
                files,
            })
        }
        _ => Err(broken("manifeste")),
    }
}

fn open(exe: &Path) -> io::Result<Zip> {
    Archive::open(BufReader::new(File::open(exe)?))
}

pub fn packed_version(exe: &Path) -> Option<String> {
    Some(content(&mut open(exe).ok()?).ok()?.version)
}

pub struct Unpacked {
    pub folder: PathBuf,
}

impl Unpacked {
    pub fn resources(&self) -> PathBuf {
        self.folder.join(RESOURCES)
    }

    pub fn loader(&self) -> PathBuf {
        self.folder.join(LOADER)
    }

    #[cfg(windows)]
    pub fn load(&self) -> io::Result<()> {
        let path = std::path::absolute(self.loader())?;
        let path = path.to_string_lossy();
        let library = winsafe::HINSTANCE::LoadLibrary(&path).map_err(io::Error::other)?;
        std::mem::forget(library);
        Ok(())
    }
}

impl Install {
    pub fn unpack(&self) -> io::Result<Unpacked> {
        let mut zip = open(&self.exe)?;
        let content = content(&mut zip)?;
        let name = format!("{}-{}", content.version, content.mark);
        let folder = self.base.join(FOLDER).join(name);
        let ready = folder.join(READY);
        let trusted = ready.is_file();
        let sound = |name: &str, hash: &Value| {
            let path = inside(&folder, name);
            let size = path.metadata().ok().map(|data| data.len());
            size.is_some()
                && size == zip.size(name)
                && (trusted && name != LOADER
                    || std::fs::read(&path).is_ok_and(|data| *hash == sha256(&data)))
        };
        let missing: Vec<(&String, &Value)> = content
            .files
            .iter()
            .filter(|(name, hash)| !sound(name, hash))
            .collect();
        if !missing.is_empty() {
            self.disk.forget(&ready)?;
            self.extract(&folder, &missing)?;
        }
        if !missing.is_empty() || !trusted {
            self.disk.replace_with(&ready, b"1")?;
        }
        if !self.guard_active() {
            self.forget_others(&folder, &content.files);
        }
        Ok(Unpacked { folder })
    }

    fn extract(&self, folder: &Path, missing: &[(&String, &Value)]) -> io::Result<()> {
        let folders: HashSet<PathBuf> = missing
            .iter()
            .filter_map(|(name, _)| inside(folder, name).parent().map(Path::to_path_buf))
            .collect();
        for path in &folders {
            self.disk.folder(path)?;
        }
        let next = AtomicUsize::new(0);
        let failure = Mutex::new(None);
        let work = || -> io::Result<()> {
            let mut zip = open(&self.exe)?;
            while let Some((name, hash)) = missing.get(next.fetch_add(1, Ordering::Relaxed)) {
                let data = zip.read(name)?;
                if **hash != sha256(&data) {
                    return Err(broken(name));
                }
                self.disk.replace_with(&inside(folder, name), &data)?;
            }
            Ok(())
        };
        std::thread::scope(|scope| {
            for _ in 0..WORKERS.min(missing.len()) {
                scope.spawn(|| {
                    if let Err(error) = work() {
                        next.store(missing.len(), Ordering::Relaxed);
                        if let Ok(mut failure) = failure.lock() {
                            failure.get_or_insert(error);
                        }
                    }
                });
            }
        });
        match failure.into_inner() {
            Ok(None) => Ok(()),
            Ok(Some(error)) => Err(error),
            Err(_) => Err(broken("extraction")),
        }
    }

    fn forget_others(&self, folder: &Path, known: &Map<String, Value>) {
        let others = std::fs::read_dir(self.base.join(FOLDER));
        for entry in others.into_iter().flatten().flatten() {
            if entry.path() != folder && entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                let _ = self.disk.remove_tree(&entry.path());
            }
        }
        let expected: HashSet<PathBuf> = known
            .keys()
            .map(|name| inside(folder, name))
            .chain([folder.join(READY)])
            .collect();
        for path in files(folder) {
            if !expected.contains(&path) {
                let _ = self.disk.remove(&path);
            }
        }
    }
}
