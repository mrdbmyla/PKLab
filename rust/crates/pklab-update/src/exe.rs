use crate::disk::{denied, suffixed};
use crate::fetch;
use crate::install::{Install, MAX_EXE_SIZE};
use crate::light::{hex, refuse, BINARY, STEP, UNWRITABLE};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::io::{self, Read};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

pub const EXE_NAME: &str = "PKLab.exe";
pub const APPIMAGE_NAME: &str = "PKLab-x86_64.AppImage";
const CHUNK: usize = 1024 * 1024;

#[derive(Default)]
pub struct Progress {
    done: AtomicU64,
    total: AtomicU64,
}

impl Progress {
    pub(crate) fn set(&self, done: u64, total: u64) {
        self.done.store(done, Ordering::Relaxed);
        self.total.store(total, Ordering::Relaxed);
    }

    pub fn value(&self) -> Value {
        json!({"done": self.done.load(Ordering::Relaxed), "total": self.total.load(Ordering::Relaxed)})
    }
}

pub(crate) enum Stop {
    Denied,
    Heavy,
    Lost,
}

pub(crate) fn page(error: &str) -> Value {
    json!({"ok": false, "needPage": true, "error": error})
}

fn file_error(error: io::Error) -> Stop {
    if denied(&error) {
        Stop::Denied
    } else {
        Stop::Lost
    }
}

fn fill(from: &mut impl Read, chunk: &mut [u8]) -> io::Result<usize> {
    let mut size = 0;
    while size < chunk.len() {
        match from.read(&mut chunk[size..])? {
            0 => break,
            read => size += read,
        }
    }
    Ok(size)
}

#[cfg(unix)]
fn executable(path: &Path) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))
}

#[cfg(not(unix))]
fn executable(_path: &Path) -> io::Result<()> {
    Ok(())
}

pub(crate) struct Received {
    pub(crate) digest: String,
    pub(crate) first: Vec<u8>,
    pub(crate) size: u64,
}

impl Install {
    pub(crate) fn receive(
        &self,
        url: &str,
        new: &Path,
        progress: &Progress,
    ) -> Result<Received, Stop> {
        let mut reply = fetch::get(url, BINARY, STEP).map_err(|_| Stop::Lost)?;
        let mut file = self.disk.create(new).map_err(file_error)?;
        progress.set(0, reply.announced);
        let mut hash = Sha256::new();
        let mut first = Vec::new();
        let mut size = 0;
        let mut chunk = vec![0; CHUNK];
        loop {
            let read = fill(&mut reply, &mut chunk).map_err(|_| Stop::Lost)?;
            let data = &chunk[..read];
            if data.is_empty() {
                break;
            }
            if first.is_empty() {
                first = data[..read.min(4)].to_vec();
            }
            size += read as u64;
            progress.set(size, reply.announced);
            if size > MAX_EXE_SIZE {
                return Err(Stop::Heavy);
            }
            hash.update(data);
            self.disk.append(&mut file, new, data).map_err(file_error)?;
        }
        self.disk.sync(&file, new).map_err(file_error)?;
        let digest = hex(&hash.finalize());
        Ok(Received {
            digest,
            first,
            size,
        })
    }

    pub fn apply_exe_update(&self, url: &str, digest: &str, progress: &Progress) -> Value {
        if !(self.updatable || self.appimage) {
            return page("Mise à jour automatique impossible avec cette installation");
        }
        let Some(wanted) = digest.strip_prefix("sha256:") else {
            return page("Empreinte du nouvel exe absente");
        };
        let Some(_claim) = self.claim() else {
            return refuse("Mise à jour déjà en cours");
        };
        let magic: &[u8] = if self.appimage { b"\x7fELF" } else { b"MZ" };
        let new = suffixed(&self.exe, ".new");
        progress.set(0, 0);
        let got = match self.receive(url, &new, progress) {
            Ok(got) => got,
            Err(stop) => {
                let _ = self.disk.remove(&new);
                return match stop {
                    Stop::Denied => page(UNWRITABLE),
                    Stop::Heavy => refuse("Fichier de mise à jour trop gros"),
                    Stop::Lost => refuse("Téléchargement impossible"),
                };
            }
        };
        if got.digest != wanted.to_lowercase()
            || !got.first.starts_with(magic)
            || got.size < self.min_exe_size
        {
            let _ = self.disk.remove(&new);
            return refuse("Fichier de mise à jour corrompu (empreinte différente)");
        }
        if self.appimage && executable(&new).is_err() {
            let _ = self.disk.remove(&new);
            return page(UNWRITABLE);
        }
        if self.swap(&new).is_err() {
            let _ = self.disk.remove(&new);
            return page("Remplacement de PKLab.exe impossible");
        }
        json!({"ok": true, "exe": true})
    }

    fn swap(&self, new: &Path) -> io::Result<()> {
        let old = suffixed(&self.exe, ".old");
        let _ = self.disk.remove(&old);
        if self.disk.link(&self.exe, &old).is_ok() {
            if self.disk.rename(new, &self.exe).is_ok() {
                return Ok(());
            }
            let _ = self.disk.remove(&old);
        }
        self.disk.rename(&self.exe, &old)?;
        self.disk.rename(new, &self.exe).or_else(|error| {
            self.disk.rename(&old, &self.exe)?;
            Err(error)
        })
    }

    pub fn cleanup_old_exe(&self, sleep: &mut dyn FnMut(Duration)) {
        if self.bundle.is_some() {
            return self.cleanup_bundle();
        }
        if !(self.frozen || self.appimage) || self.guard_active() {
            return;
        }
        let old = suffixed(&self.exe, ".old");
        for _ in 0..20 {
            if !old.exists() {
                break;
            }
            let _ = self.disk.remove(&old);
            sleep(Duration::from_millis(250));
        }
        for suffix in [".new", ".bad"] {
            let _ = self.disk.remove(&suffixed(&self.exe, suffix));
        }
    }
}
