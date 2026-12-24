use crate::archive::Archive;
use crate::disk::{files, inside, suffixed};
use crate::fetch;
use crate::install::{read_object, text, text_or_empty, version, Install};
use pklab_data::pyjson::dumps;
use serde::Serialize;
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::io::{self, Cursor, Read};
use std::path::{Path, PathBuf};
use std::time::Duration;

pub const ZIP_NAME: &str = "PKLab-maj.zip";
pub const MAX_ZIP: u64 = 150 * 1024 * 1024;
pub const MAX_UNPACKED: u64 = 1024 * 1024 * 1024;
pub const ALLOWED_FILES: [&str; 4] = [
    "pklab.html",
    "mgba_gen3_bridge.lua",
    "mgba_gen2_bridge.lua",
    "favicon.png",
];
pub const ALLOWED_DIRS: [&str; 2] = ["data", "boxart"];
pub const MAJ_FILE: &str = "maj_installee.json";
pub const NEW_LIST: &str = "_nouveaux.json";
pub const BINARY: &str = "application/octet-stream";
pub const STEP: Duration = Duration::from_secs(60);
pub const UNWRITABLE: &str = "Écriture impossible dans le dossier de PKLab";
const TEMPORARY: &str = "_maj_tmp";
const BACKUP: &str = "_maj_bak";
const VALID: &str = "_maj_valide";

pub fn allowed_path(rel: &str) -> bool {
    if rel.contains(['\\', ':']) {
        return false;
    }
    let parts: Vec<&str> = rel.split('/').collect();
    if parts.iter().any(|part| matches!(*part, "" | "." | "..")) {
        return false;
    }
    ALLOWED_FILES.contains(&rel) || parts.len() >= 2 && ALLOWED_DIRS.contains(&parts[0])
}

fn reserved(part: &str) -> bool {
    let stem = part.split('.').next().unwrap_or("").trim_end();
    let stem = stem.to_uppercase();
    let port = |name: &str| {
        stem.strip_prefix(name).is_some_and(|rest| {
            let mut rest = rest.chars();
            matches!(rest.next(), Some('0'..='9' | '¹' | '²' | '³')) && rest.next().is_none()
        })
    };
    matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || port("COM")
        || port("LPT")
}

pub fn safe_path(rel: &str) -> bool {
    allowed_path(rel)
        && rel.split('/').all(|part| {
            !part.ends_with(['.', ' '])
                && !part.contains(['<', '>', '"', '|', '?', '*'])
                && !part.chars().any(char::is_control)
                && !reserved(part)
        })
}

pub fn sha256(data: &[u8]) -> String {
    hex(&Sha256::digest(data))
}

pub fn hex(data: &[u8]) -> String {
    data.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub fn refuse(error: &str) -> Value {
    json!({"ok": false, "error": error})
}

pub fn full_digest(digest: &str) -> bool {
    digest
        .strip_prefix("sha256:")
        .is_some_and(|hash| hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()))
}

fn download(url: &str, digest: &str) -> Result<Vec<u8>, &'static str> {
    let lost = "Téléchargement impossible";
    let reply = fetch::get(url, BINARY, STEP).map_err(|_| lost)?;
    let mut data = Vec::new();
    reply
        .take(MAX_ZIP + 1)
        .read_to_end(&mut data)
        .map_err(|_| lost)?;
    if data.len() as u64 > MAX_ZIP {
        return Err("Fichier de mise à jour trop gros");
    }
    if sha256(&data) != digest[7..].to_lowercase() {
        return Err("Fichier de mise à jour corrompu (empreinte différente)");
    }
    Ok(data)
}

type Zip = Archive<Cursor<Vec<u8>>>;

fn unpack(data: Vec<u8>) -> io::Result<(Zip, Map<String, Value>)> {
    let mut zip = Archive::open(Cursor::new(data))?;
    let manifest = serde_json::from_slice(&zip.read("manifest.json")?)?;
    Ok((zip, manifest))
}

impl Install {
    pub fn apply_light_update(&self, url: &str, digest: &str, expected: &str) -> Value {
        if !self.updatable {
            return json!({"ok": false, "needExe": true,
                "error": "Mise à jour légère impossible avec cette installation"});
        }
        if !full_digest(digest) {
            return refuse("Empreinte de la mise à jour absente ou invalide");
        }
        let data = match download(url, digest) {
            Ok(data) => data,
            Err(message) => return refuse(message),
        };
        let Ok((mut zip, manifest)) = unpack(data) else {
            return refuse("Fichier de mise à jour illisible");
        };
        let wanted = text_or_empty(manifest.get("version"));
        let min_exe = text_or_empty(manifest.get("min_exe"));
        let empty = Map::new();
        let listed = match manifest.get("files") {
            Some(Value::Object(files)) => files,
            _ => &empty,
        };
        if version(&wanted) != version(expected) || listed.is_empty() {
            return refuse("Fichier de mise à jour incohérent");
        }
        if version(&min_exe) > version(&self.app_version) {
            return json!({"ok": false, "needExe": true,
                "error": "Cette mise à jour demande le nouveau PKLab.exe"});
        }
        let mut names = HashSet::new();
        let mut total = 0;
        for (rel, hash) in listed {
            let size = zip.size(rel).unwrap_or(0);
            total += size;
            if !safe_path(rel) || !zip.has(rel) || !names.insert(rel.to_lowercase()) {
                return refuse(&format!("Fichier de mise à jour refusé : {rel}"));
            }
            if total > MAX_UNPACKED {
                return refuse("Fichier de mise à jour trop gros");
            }
            let same = |data: Vec<u8>| sha256(&data) == text(hash).to_lowercase();
            if !zip.read(rel).is_ok_and(same) {
                return refuse(&format!("Fichier de mise à jour corrompu : {rel}"));
            }
        }
        let Some(_claim) = self.claim() else {
            return refuse("Mise à jour déjà en cours");
        };
        let files: Vec<&str> = listed.keys().map(String::as_str).collect();
        self.install(&mut zip, &files, &wanted, &min_exe)
    }

    fn install(&self, zip: &mut Zip, files: &[&str], wanted: &str, min_exe: &str) -> Value {
        let (tmp, bak) = (self.file(TEMPORARY), self.file(BACKUP));
        if self.resolve_backup(&bak).is_err() {
            return refuse(UNWRITABLE);
        }
        let _ = self.disk.remove_tree(&tmp);
        let done = self.put(zip, files, wanted, min_exe, &tmp, &bak);
        if done.is_err() {
            let _ = self.resolve_backup(&bak);
        }
        let _ = self.disk.remove_tree(&tmp);
        if done.is_err() {
            return refuse(UNWRITABLE);
        }
        let _ = self.drop_backup(&bak);
        json!({"ok": true, "version": wanted})
    }

    fn put(
        &self,
        zip: &mut Zip,
        files: &[&str],
        wanted: &str,
        min_exe: &str,
        tmp: &Path,
        bak: &Path,
    ) -> io::Result<()> {
        for rel in files {
            let target = inside(tmp, rel);
            if let Some(folder) = target.parent() {
                self.disk.folder(folder)?;
            }
            self.disk.write(&target, &zip.read(rel)?)?;
        }
        let mut sorted = files.to_vec();
        sorted.sort_unstable();
        let record = json!({"version": wanted, "min_exe": min_exe, "files": sorted});
        self.disk
            .write(&tmp.join("maj.json"), &indented(&record)?)?;
        let old = read_object(&self.file(MAJ_FILE)).unwrap_or_default();
        let listed = match old.get("files") {
            Some(Value::Array(items)) => items.as_slice(),
            _ => &[],
        };
        let doomed = listed
            .iter()
            .filter_map(Value::as_str)
            .filter(|rel| !files.contains(rel) && safe_path(rel));
        let created: Vec<&str> = sorted
            .iter()
            .copied()
            .filter(|rel| !self.file(rel).is_file())
            .collect();
        self.disk.folder(bak)?;
        let created = dumps(&json!(created));
        self.disk.write(&bak.join(NEW_LIST), created.as_bytes())?;
        for rel in [MAJ_FILE].into_iter().chain(doomed).chain(files.to_vec()) {
            let source = self.file(rel);
            if source.is_file() {
                self.disk.place(&source, &inside(bak, rel))?;
            }
        }
        for rel in files {
            self.disk.place(&inside(tmp, rel), &self.file(rel))?;
        }
        self.disk.place(&tmp.join("maj.json"), &self.file(MAJ_FILE))
    }

    fn placed_by_legacy(&self, bak: &Path) -> Vec<String> {
        let tmp = self.file(TEMPORARY);
        let record = read_object(&tmp.join("maj.json")).unwrap_or_default();
        let Some(Value::Array(listed)) = record.get("files") else {
            return Vec::new();
        };
        let absent = |root: &Path, rel: &str| inside(root, rel).symlink_metadata().is_err();
        listed
            .iter()
            .filter_map(Value::as_str)
            .filter(|rel| allowed_path(rel) && absent(bak, rel) && absent(&tmp, rel))
            .map(str::to_string)
            .collect()
    }

    fn restore(&self, bak: &Path) -> io::Result<()> {
        let (listed, maj) = (bak.join(NEW_LIST), bak.join(MAJ_FILE));
        let known = std::fs::read(&listed)
            .ok()
            .and_then(|data| serde_json::from_slice::<Value>(&data).ok());
        let created: Vec<String> = match known {
            Some(Value::Array(items)) => items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect(),
            Some(_) => Vec::new(),
            None if maj.is_file() => {
                let placed = self.placed_by_legacy(bak);
                let record = dumps(&json!(placed));
                self.disk.write(&listed, record.as_bytes())?;
                placed
            }
            None => Vec::new(),
        };
        for rel in created.iter().filter(|rel| allowed_path(rel)) {
            self.disk.forget(&self.file(rel))?;
        }
        for source in files(bak) {
            if source != listed && source != maj {
                let rel = source.strip_prefix(bak).map_err(io::Error::other)?;
                self.disk.place(&source, &self.base.join(rel))?;
            }
        }
        if maj.is_file() {
            self.disk.place(&maj, &self.file(MAJ_FILE))?;
        }
        self.disk.remove_tree(bak)
    }

    fn drop_backup(&self, bak: &Path) -> io::Result<()> {
        let last = [bak.join(MAJ_FILE), bak.join(NEW_LIST)];
        for path in files(bak) {
            if !last.contains(&path) {
                self.disk.remove(&path)?;
            }
        }
        for path in &last {
            self.disk.forget(path)?;
        }
        self.disk.remove_tree(bak)
    }

    fn installed(&self, bak: &Path) -> bool {
        self.file(MAJ_FILE).is_file()
            && (bak.join(NEW_LIST).is_file() || bak.join(MAJ_FILE).is_file())
    }

    fn resolve_backup(&self, bak: &Path) -> io::Result<bool> {
        let marker = self.file(VALID);
        let valid = marker.is_dir();
        if !bak.is_dir() {
            if valid {
                self.disk.remove_folder(&marker)?;
            }
            return Ok(false);
        }
        if !valid && !self.installed(bak) {
            self.restore(bak)?;
            return Ok(true);
        }
        self.drop_backup(bak)?;
        if valid {
            self.disk.remove_folder(&marker)?;
        }
        Ok(false)
    }

    pub fn recover(&self) -> bool {
        if !self.updatable {
            return false;
        }
        self.claim().is_some_and(|_claim| self.recover_claimed())
    }

    fn recover_claimed(&self) -> bool {
        let bak = self.file(BACKUP);
        let _ = self.disk.remove_tree(&suffixed(&bak, "_fini"));
        let Ok(restored) = self.resolve_backup(&bak) else {
            return false;
        };
        let _ = self.disk.remove_tree(&self.file(TEMPORARY));
        restored
    }

    pub fn drop_light_update(&self) {
        let _ = self.disk.remove(&self.file(MAJ_FILE));
        for name in ALLOWED_DIRS.into_iter().rev() {
            let _ = self.disk.remove_tree(&self.file(name));
        }
        for name in ALLOWED_FILES.into_iter().rev() {
            let _ = self.disk.remove(&self.file(name));
        }
    }

    pub fn light_version(&self) -> String {
        let own = || self.app_version.clone();
        if !self.updatable {
            return own();
        }
        let record: PathBuf = self.file(MAJ_FILE);
        if !record.is_file() {
            if self.file("pklab.html").is_file() || self.file("data").is_dir() {
                self.drop_light_update();
            }
            return own();
        }
        let info = read_object(&record).unwrap_or_default();
        let min_exe = info.get("min_exe").map(text).unwrap_or_default();
        let current = version(&self.app_version);
        match info.get("version") {
            Some(Value::String(light))
                if version(light) > current && version(&min_exe) <= current =>
            {
                light.clone()
            }
            _ => {
                self.drop_light_update();
                own()
            }
        }
    }

    pub fn settle(&self) -> String {
        if !self.updatable {
            return self.app_version.clone();
        }
        let Some(_claim) = self.claim() else {
            return self.app_version.clone();
        };
        self.recover_claimed();
        if self.file(BACKUP).is_dir() && !self.file(MAJ_FILE).is_file() {
            let _ = self.disk.folder(&self.file(VALID));
        }
        self.light_version()
    }
}

fn indented(value: &Value) -> io::Result<Vec<u8>> {
    let mut out = Vec::new();
    let format = serde_json::ser::PrettyFormatter::with_indent(b" ");
    value.serialize(&mut serde_json::Serializer::with_formatter(
        &mut out, format,
    ))?;
    if cfg!(windows) {
        let text = String::from_utf8(out).map_err(io::Error::other)?;
        return Ok(text.replace('\n', "\r\n").into_bytes());
    }
    Ok(out)
}
