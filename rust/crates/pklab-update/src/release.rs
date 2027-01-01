use crate::archive::{Archive, Writer};
use crate::exe::{APPIMAGE_NAME, EXE_NAME};
use crate::fetch;
use crate::install::{text, version, Install, MAX_EXE_SIZE};
use crate::light::{allowed_path, hex, sha256, ALLOWED_DIRS, ALLOWED_FILES, ZIP_NAME};
use crate::mac::{inspect, MAC_NAME};
use crate::payload::packed_version;
use crate::updater::Source;
use regex::{Regex, RegexBuilder};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::{self, BufReader, Read};
use std::path::Path;
use std::time::Duration;

fn kept(name: &str) -> bool {
    !name.contains(".bak") && !name.contains("avant")
}

fn gather(root: &Path, folder: &str, out: &mut Vec<String>) -> io::Result<()> {
    let mut files = Vec::new();
    let mut folders = Vec::new();
    for entry in std::fs::read_dir(root.join(folder))? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if !kept(&name) {
            continue;
        }
        if entry.file_type()?.is_dir() {
            folders.push(name);
        } else if !name.ends_with(".tsv") {
            files.push(name);
        }
    }
    files.sort_unstable();
    folders.sort_unstable();
    out.extend(files.iter().map(|name| format!("{folder}/{name}")));
    folders
        .iter()
        .try_for_each(|name| gather(root, &format!("{folder}/{name}"), out))
}

pub fn resource_files(root: &Path) -> io::Result<Vec<String>> {
    let mut out: Vec<String> = ALLOWED_FILES
        .iter()
        .filter(|name| root.join(name).is_file())
        .map(|name| name.to_string())
        .collect();
    for folder in ALLOWED_DIRS {
        if root.join(folder).is_dir() {
            gather(root, folder, &mut out)?;
        }
    }
    Ok(out)
}

pub fn make_update(root: &Path, app: &str, wanted: &str) -> Result<Vec<u8>, String> {
    let wanted = wanted.trim_start_matches(['v', 'V']);
    if version(wanted) <= version(app) {
        return Err(format!(
            "La version {wanted} doit être plus grande que celle de l'exe ({app})."
        ));
    }
    let files = resource_files(root).map_err(|error| error.to_string())?;
    let bad: Vec<&String> = files.iter().filter(|rel| !allowed_path(rel)).collect();
    if !bad.is_empty() {
        return Err(format!("Chemins refusés : {:?}", &bad[..bad.len().min(5)]));
    }
    let build = || -> io::Result<Vec<u8>> {
        let mut writer = Writer::new(Vec::new(), true);
        let mut hashes = Map::new();
        for rel in &files {
            let data = std::fs::read(root.join(rel))?;
            hashes.insert(rel.clone(), sha256(&data).into());
            writer.add(rel, &data)?;
        }
        let manifest = json!({"version": wanted, "min_exe": app, "files": hashes});
        writer.add("manifest.json", &serde_json::to_vec_pretty(&manifest)?)?;
        writer.finish()
    };
    build().map_err(|error| error.to_string())
}

pub fn file_sha256(path: &Path) -> io::Result<String> {
    let mut file = File::open(path)?;
    let mut hash = Sha256::new();
    let mut chunk = vec![0; 1 << 20];
    loop {
        match file.read(&mut chunk)? {
            0 => return Ok(hex(&hash.finalize())),
            size => hash.update(&chunk[..size]),
        }
    }
}

pub fn check_zip(path: &Path, wanted: &str) -> Vec<String> {
    let open = || -> io::Result<_> {
        let mut zip = Archive::open(BufReader::new(File::open(path)?))?;
        let manifest: Map<String, Value> = serde_json::from_slice(&zip.read("manifest.json")?)?;
        Ok((zip, manifest))
    };
    let Ok((mut zip, manifest)) = open() else {
        return vec![format!("{ZIP_NAME} : illisible")];
    };
    let mut errors = Vec::new();
    let found = manifest.get("version").map(text).unwrap_or_default();
    if version(&found) != version(wanted) {
        errors.push(format!("{ZIP_NAME} : version {found} au lieu de {wanted}"));
    }
    let files = manifest.get("files").and_then(Value::as_object);
    if files.is_none_or(Map::is_empty) {
        errors.push(format!("{ZIP_NAME} : manifeste vide"));
    }
    for (rel, hash) in files.into_iter().flatten() {
        if !allowed_path(rel) || !zip.has(rel) {
            errors.push(format!("{ZIP_NAME} : fichier refusé {rel}"));
        } else if !zip
            .read(rel)
            .is_ok_and(|data| sha256(&data) == text(hash).to_lowercase())
        {
            errors.push(format!("{ZIP_NAME} : empreinte fausse {rel}"));
        }
    }
    errors
}

fn loose(pattern: &str) -> Option<Regex> {
    RegexBuilder::new(pattern)
        .case_insensitive(true)
        .build()
        .ok()
}

pub fn check_notes(notes: &str) -> Vec<String> {
    let mut errors = Vec::new();
    if !notes.lines().any(|line| line.trim().starts_with("- ")) {
        errors.push("notes : aucune ligne « - »".to_string());
    }
    let plain = loose(r"Pok[ée](mon|dex|ball)").map(|names| names.replace_all(notes, ""));
    let plain = plain.unwrap_or_default();
    let french = loose(r"[éèàùçê]|\b(le|la|les|des|une|est|pour|avec|dans)\b");
    if french.is_none_or(|french| french.is_match(&plain)) {
        errors
            .push("notes : texte français détecté (les notes doivent être en anglais)".to_string());
    }
    if notes.contains("pklab:optional") {
        errors.push(
            "notes : contient pklab:optional (la mise à jour ne sera pas obligatoire)".to_string(),
        );
    }
    errors
}

pub struct Checker<'a> {
    pub min_exe_size: u64,
    pub exe_version: &'a dyn Fn(&Path) -> Option<String>,
    pub appimage_version: &'a dyn Fn(&Path) -> Option<String>,
}

impl Default for Checker<'_> {
    fn default() -> Self {
        Self {
            min_exe_size: Install::new(Path::new(""), Path::new(""), "").min_exe_size,
            exe_version: &|path| Some(packed_version(path).unwrap_or_default()),
            appimage_version: &|_| None,
        }
    }
}

impl Checker<'_> {
    pub fn folder(
        &self,
        folder: &Path,
        wanted: &str,
        notes: Option<&str>,
    ) -> (Vec<String>, Vec<String>) {
        let (mut errors, mut warnings) = (Vec::new(), Vec::new());
        let programs: [(&str, &[u8], _); 2] = [
            (EXE_NAME, b"MZ", self.exe_version),
            (APPIMAGE_NAME, b"\x7fELF", self.appimage_version),
        ];
        for (name, magic, read_version) in programs {
            let path = folder.join(name);
            let Ok(size) = path.metadata().map(|data| data.len()) else {
                errors.push(format!(
                    "{name} absent : les joueurs concernés réessaieraient sans fin"
                ));
                continue;
            };
            let mut head = vec![0; magic.len()];
            let read = File::open(&path).and_then(|mut file| file.read_exact(&mut head));
            if read.is_err() || head != magic {
                errors.push(format!("{name} : format invalide"));
            }
            if size < self.min_exe_size {
                errors.push(format!("{name} : trop petit ({size} octets)"));
            }
            if size > MAX_EXE_SIZE {
                errors.push(format!("{name} : trop gros ({size} octets)"));
            }
            match read_version(&path) {
                None => warnings.push(format!(
                    "{name} : version interne NON vérifiée sur cette machine"
                )),
                Some(found) if found != wanted => {
                    let found = if found.is_empty() { "?" } else { &found };
                    errors.push(format!(
                        "{name} : version interne {found} au lieu de {wanted}"
                    ));
                }
                Some(_) => {}
            }
        }
        let mac = folder.join(MAC_NAME);
        if let Ok(data) = mac.metadata() {
            if !(self.min_exe_size..=MAX_EXE_SIZE).contains(&data.len()) {
                errors.push(format!(
                    "{MAC_NAME} : taille refusée ({} octets)",
                    data.len()
                ));
            }
            if let Err(reason) = inspect(&mac, wanted) {
                errors.push(format!("{MAC_NAME} : {reason}"));
            }
        }
        let zip = folder.join(ZIP_NAME);
        if zip.is_file() {
            errors.extend(check_zip(&zip, wanted));
        }
        errors.extend(notes.map(check_notes).unwrap_or_default());
        (errors, warnings)
    }
}

pub fn check_online(folder: &Path, wanted: &str, release: &Value) -> Vec<String> {
    let field = |value: &Value, name: &str| value.get(name).map(text).unwrap_or_default();
    let mut errors = Vec::new();
    let tag = field(release, "tag_name");
    let tag = tag.trim_start_matches(['v', 'V', '.']);
    if version(tag) != version(wanted) {
        let tag = if tag.is_empty() { "?" } else { tag };
        errors.push(format!("release en ligne : {tag} au lieu de {wanted}"));
    }
    let empty = Vec::new();
    let assets = release.get("assets").and_then(Value::as_array);
    let assets = assets.unwrap_or(&empty);
    for name in [EXE_NAME, APPIMAGE_NAME, ZIP_NAME, MAC_NAME] {
        let local = folder.join(name);
        let mut named = assets.iter().rev();
        let Some(asset) = named.find(|asset| field(asset, "name") == name) else {
            if ![ZIP_NAME, MAC_NAME].contains(&name) || local.is_file() {
                errors.push(format!("release en ligne : {name} manquant"));
            }
            continue;
        };
        let digest = field(asset, "digest");
        match digest.strip_prefix("sha256:") {
            None => errors.push(format!("release en ligne : {name} sans empreinte")),
            Some(hash) => {
                if local.is_file()
                    && !file_sha256(&local).is_ok_and(|found| found == hash.to_lowercase())
                {
                    errors.push(format!(
                        "release en ligne : {name} différent du fichier local"
                    ));
                }
            }
        }
    }
    errors.extend(check_notes(&field(release, "body")));
    errors
}

pub fn online_release(source: &Source) -> Result<Value, String> {
    let url = format!("{}/repos/{}/releases/latest", source.api, source.repo);
    let step = Duration::from_secs(15);
    let reply = fetch::get(&url, "application/vnd.github+json", step);
    let reply = reply.map_err(|error| format!("{error:?}"))?;
    serde_json::from_reader(reply.take(1 << 24)).map_err(|error| error.to_string())
}
