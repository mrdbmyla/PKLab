use crate::bytes::View;
use crate::error::{Error, Result};
use crate::file::{random_word, temporary_file, with_suffix, Pending};
use crate::tables::KEPT_BY_WINDOWS;
use pklab_data::pyjson::dumps;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::ffi::OsString;
use std::fs::{self, File, FileTimes, Metadata, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

const HEADER: usize = 0x170;
const RAM_AT: usize = 0x3F_FE00;
const RAM_END: usize = 0x40_0E00;
const RAM_READ: usize = 0x40_1000;
const CARTRIDGE: usize = 16455;
const CACHED: usize = 128;
const SAVE_SIZES: [u64; 10] = [
    512, 8192, 65536, 131_072, 262_144, 524_288, 1_048_576, 8_388_608, 16_777_216, 67_108_864,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct Signature {
    size: u64,
    modified: SystemTime,
    changed: SystemTime,
    index: u64,
}

#[cfg(unix)]
fn identity(info: &Metadata) -> (SystemTime, u64) {
    use std::os::unix::fs::MetadataExt;
    let seconds = std::time::Duration::from_secs(info.ctime().max(0) as u64);
    let nanos = std::time::Duration::from_nanos(info.ctime_nsec().max(0) as u64);
    (UNIX_EPOCH + seconds + nanos, info.ino())
}

#[cfg(not(unix))]
fn identity(info: &Metadata) -> (SystemTime, u64) {
    (info.created().unwrap_or(UNIX_EPOCH), 0)
}

impl Signature {
    fn new(info: &Metadata) -> io::Result<Self> {
        let (changed, index) = identity(info);
        Ok(Self {
            size: info.len(),
            modified: info.modified()?,
            changed,
            index,
        })
    }

    fn seconds(&self) -> u64 {
        self.modified
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs()
    }
}

type Digests = HashMap<(PathBuf, Signature), String>;

fn known() -> MutexGuard<'static, Digests> {
    static KNOWN: OnceLock<Mutex<Digests>> = OnceLock::new();
    KNOWN
        .get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
}

pub(crate) fn forget(path: &Path) {
    known().retain(|(known, _), _| known != path);
}

pub(crate) fn file_sha(path: &Path) -> Result<String> {
    let signature = Signature::new(&fs::metadata(path)?)?;
    let key = (path.to_path_buf(), signature);
    if let Some(found) = known().get(&key) {
        return Ok(found.clone());
    }
    let mut hasher = Sha256::new();
    io::copy(&mut File::open(path)?, &mut hasher)?;
    let digest = hex(&hasher.finalize());
    if Signature::new(&fs::metadata(path)?)? != signature {
        return Err(Error::system("File changed during hashing"));
    }
    let mut known = known();
    if known.len() >= CACHED {
        known.clear();
    }
    known.insert(key, digest.clone());
    Ok(digest)
}

fn hex(raw: &[u8]) -> String {
    raw.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn resolved(path: &Path) -> io::Result<PathBuf> {
    let Ok(real) = fs::canonicalize(path) else {
        return std::path::absolute(path);
    };
    let Some(text) = real.to_str().filter(|_| cfg!(windows)) else {
        return Ok(real);
    };
    Ok(match text.strip_prefix(r"\\?\UNC\") {
        Some(share) => PathBuf::from(format!(r"\\{share}")),
        None => PathBuf::from(text.strip_prefix(r"\\?\").unwrap_or(text)),
    })
}

fn lowered_by_windows(glyph: char) -> char {
    let code = u32::from(glyph);
    let mut lower = glyph.to_lowercase();
    match (glyph, lower.next(), lower.next()) {
        ('/', _, _) => '\\',
        (_, Some(only), None)
            if !KEPT_BY_WINDOWS
                .iter()
                .any(|(first, last)| (*first..=*last).contains(&code)) =>
        {
            only
        }
        _ => glyph,
    }
}

fn normal_case(path: &Path) -> String {
    let text = path.to_string_lossy();
    if cfg!(windows) {
        text.chars().map(lowered_by_windows).collect()
    } else {
        text.into_owned()
    }
}

pub fn slot(base: &Path, rom: &Path, create: bool) -> Result<Option<PathBuf>> {
    let rom = resolved(rom)?;
    let key = hex(&Sha256::digest(normal_case(&rom)));
    let library = base.join("melonds_states").join(key);
    if !create && !library.is_dir() {
        return Ok(None);
    }
    let folder = library.join(file_sha(&rom)?);
    if create {
        fs::create_dir_all(&folder)?;
    }
    let name = with_suffix(Path::new(rom.file_stem().unwrap_or_default()), ".ml1");
    Ok(Some(folder.join(name)))
}

pub(crate) fn metadata_path(state: &Path) -> PathBuf {
    state.with_extension("ml1.pklab.json")
}

fn manifest(state: &Path) -> Result<Value> {
    let rom = state
        .parent()
        .and_then(Path::file_name)
        .unwrap_or_default()
        .to_string_lossy();
    Ok(json!({"rom": rom, "state": file_sha(state)?}))
}

pub fn seal(state: &Path) -> Result<()> {
    let mut magic = Vec::new();
    File::open(state)?.take(4).read_to_end(&mut magic)?;
    if magic != b"MELN" {
        return Err(Error::value("Invalid melonDS state"));
    }
    let target = metadata_path(state);
    let text = dumps(&manifest(state)?);
    Ok(Pending::write(&target, text.as_bytes())?.replace(&target)?)
}

pub fn matches(state: Option<&Path>) -> bool {
    state.is_some_and(|state| {
        let sealed = fs::read(metadata_path(state))
            .ok()
            .and_then(|text| serde_json::from_slice::<Value>(&text).ok());
        sealed.is_some() && sealed == manifest(state).ok()
    })
}

fn read_at<const N: usize>(file: &mut File, at: u64) -> io::Result<[u8; N]> {
    let mut out = [0; N];
    file.seek(SeekFrom::Start(at))?;
    file.read_exact(&mut out)?;
    Ok(out)
}

fn cartridge(state: &Path, header: &[u8]) -> Result<Option<[u8; 8]>> {
    let mut file = File::open(state)?;
    let start: [u8; 12] = read_at(&mut file, 0)?;
    let length = u64::from(start.peek32(8));
    if !start.starts_with(b"MELN")
        || !matches!(start.peek16(4), 12 | 13)
        || length != file.metadata()?.len()
    {
        return Ok(None);
    }
    let mut memory = Vec::new();
    file.seek(SeekFrom::Start(RAM_AT as u64))?;
    file.by_ref()
        .take((RAM_READ - RAM_AT) as u64)
        .read_to_end(&mut memory)?;
    if !(0..RAM_END - RAM_AT).any(|at| memory.part(at, at + HEADER) == header) {
        return Ok(None);
    }
    let mut at = 16;
    while at + 16 <= length {
        let section: [u8; 8] = read_at(&mut file, at)?;
        let size = u64::from(section.peek32(4));
        if !(16..=length - at).contains(&size) {
            return Ok(None);
        }
        if section.starts_with(b"NDSC") {
            return if size == CARTRIDGE as u64 {
                Ok(Some(read_at(&mut file, at + size - 8)?))
            } else {
                Ok(None)
            };
        }
        at += size;
    }
    Ok(None)
}

fn rom_header(rom: &Path) -> Result<Vec<u8>> {
    let mut header = Vec::new();
    File::open(rom)?
        .take(HEADER as u64)
        .read_to_end(&mut header)?;
    if header.len() != HEADER {
        return Err(Error::value("Invalid DS ROM header"));
    }
    Ok(header)
}

pub fn legacy(rom: Option<&Path>) -> Option<PathBuf> {
    let rom = rom.filter(|rom| !rom.as_os_str().is_empty())?;
    let state = rom.with_extension("ml1");
    let header = state.is_file().then(|| rom_header(rom).ok()).flatten()?;
    cartridge(&state, &header).ok().flatten().map(|_| state)
}

struct Scratch(PathBuf);

impl Scratch {
    fn new(parent: &Path) -> io::Result<Self> {
        let path = parent.join(format!("tmp{:016x}", random_word()));
        fs::create_dir(&path).map(|()| Self(path))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn try_migrate(old: &Path, witness: &Path, rom: &Path) -> Result<bool> {
    let header = rom_header(rom)?;
    {
        let scratch = Scratch::new(witness.parent().unwrap_or(Path::new(".")))?;
        let candidate = scratch.0.join(witness.file_name().unwrap_or_default());
        let info = fs::metadata(old)?;
        io::copy(&mut File::open(old)?, &mut File::create_new(&candidate)?)?;
        set_modified(&candidate, info.modified()?)?;
        fs::set_permissions(&candidate, info.permissions())?;
        let previous = cartridge(&candidate, &header)?;
        if previous.is_none() || previous != cartridge(witness, &header)? {
            return Ok(false);
        }
        fs::rename(&candidate, witness)?;
    }
    seal(witness)?;
    Ok(true)
}

pub fn migrate(old: &Path, witness: &Path, rom: &Path) -> bool {
    try_migrate(old, witness, rom).unwrap_or(false)
}

fn set_modified(path: &Path, modified: SystemTime) -> io::Result<()> {
    let times = FileTimes::new()
        .set_accessed(modified)
        .set_modified(modified);
    OpenOptions::new().write(true).open(path)?.set_times(times)
}

fn save_signature(path: &Path) -> Result<Option<Signature>> {
    match fs::symlink_metadata(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
        Ok(info) if !info.is_file() => Err(Error::system("Fichier de sauvegarde non ordinaire")),
        Ok(info) => Ok(Some(Signature::new(&info)?)),
    }
}

fn dotted_name(path: &Path) -> String {
    format!(
        "{}.",
        path.file_name().unwrap_or_default().to_string_lossy()
    )
}

fn folder(path: &Path) -> &Path {
    path.parent()
        .filter(|folder| !folder.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
}

fn copy_into(source: &Path, output: &mut File) -> io::Result<u64> {
    let copied = io::copy(&mut File::open(source)?, output)?;
    output.sync_all()?;
    Ok(copied)
}

fn backup(path: &Path, destination: &Path, size: u64) -> Result<()> {
    let opened = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(destination);
    let mut output = match opened {
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
            temporary_file(folder(path), &dotted_name(path), ".bak")?.0
        }
        opened => opened?,
    };
    if copy_into(path, &mut output)? != size {
        return Err(Error::system("Sauvegarde de secours incomplète"));
    }
    Ok(())
}

pub type Busy<'a> = Option<&'a dyn Fn() -> std::result::Result<bool, String>>;
type Found = Vec<(PathBuf, Signature)>;

fn strays(save: &Path) -> Result<Found> {
    let mut found = Vec::new();
    for number in 0..10 {
        let mut name = OsString::from(save.file_stem().unwrap_or_default());
        name.push(format!(".ml{number}.sav"));
        let path = save.with_file_name(name);
        if let Some(signature) = save_signature(&path)? {
            found.push((path, signature));
        }
    }
    Ok(found)
}

struct Adoption<'a> {
    save: &'a Path,
    main: Option<Signature>,
    files: Found,
    stray: PathBuf,
    signature: Signature,
    busy: Busy<'a>,
}

impl Adoption<'_> {
    fn check(&self, expected: Option<Signature>) -> Result<()> {
        let running = self.busy.map_or(Ok(false), |busy| busy());
        let running = running.map_err(|error| {
            Error::system(format!("Vérification de melonDS impossible : {error}"))
        })?;
        if running {
            return Err(Error::system("melonDS est encore actif"));
        }
        if strays(self.save)? != self.files || save_signature(self.save)? != expected {
            return Err(Error::system("Sauvegarde modifiée pendant la récupération"));
        }
        Ok(())
    }

    fn fill(&self, mut output: File, temporary: &Path) -> Result<()> {
        copy_into(&self.stray, &mut output)?;
        drop(output);
        set_modified(temporary, self.signature.modified)?;
        if fs::metadata(temporary)?.len() != self.signature.size {
            return Err(Error::system("Copie de sauvegarde incomplète"));
        }
        self.check(self.main)?;
        if self.main.is_some() {
            fs::rename(temporary, self.save)?;
        } else {
            fs::hard_link(temporary, self.save)?;
        }
        Ok(())
    }

    fn adopt(&self) -> Result<PathBuf> {
        if let Some(main) = &self.main {
            let kept = with_suffix(self.save, &format!(".{}.bak", main.seconds()));
            backup(self.save, &kept, main.size)?;
        }
        let (output, temporary) =
            temporary_file(folder(self.save), &dotted_name(self.save), ".tmp")?;
        match self.fill(output, &temporary) {
            Ok(()) => Ok(temporary),
            Err(error) => {
                let _ = fs::remove_file(&temporary);
                Err(error)
            }
        }
    }

    fn archive(&self, temporary: Option<&Path>) -> Result<()> {
        if let Some(temporary) = temporary.filter(|_| self.main.is_none()) {
            fs::remove_file(temporary)?;
        }
        let current = if temporary.is_some() {
            save_signature(self.save)?
        } else {
            self.main
        };
        backup(
            &self.stray,
            &with_suffix(&self.stray, ".bak"),
            self.signature.size,
        )?;
        self.check(current)?;
        remove_stray(&self.stray)
    }
}

#[cfg(windows)]
#[allow(clippy::permissions_set_readonly_false)]
fn remove_stray(path: &Path) -> Result<()> {
    let mut rights = fs::metadata(path)?.permissions();
    let read_only = rights.readonly();
    if read_only {
        rights.set_readonly(false);
        fs::set_permissions(path, rights.clone())?;
    }
    if let Err(error) = fs::remove_file(path) {
        if read_only {
            rights.set_readonly(true);
            let _ = fs::set_permissions(path, rights);
        }
        return Err(error.into());
    }
    Ok(())
}

#[cfg(not(windows))]
fn remove_stray(path: &Path) -> Result<()> {
    Ok(fs::remove_file(path)?)
}

pub fn adopt_relocated_save(
    save: Option<&Path>,
    log: &mut dyn FnMut(&str),
    busy: Busy<'_>,
) -> Result<bool> {
    let Some(save) = save.filter(|save| !save.as_os_str().is_empty()) else {
        return Ok(false);
    };
    let files = strays(save)?;
    if files.is_empty() {
        return Ok(false);
    }
    let main = save_signature(save)?;
    let mut valid = files.iter().filter(|(_, stray)| match &main {
        Some(main) => stray.size != 0 && stray.size == main.size,
        None => SAVE_SIZES.contains(&stray.size),
    });
    let now = SystemTime::now();
    let chosen = match (valid.next(), valid.next()) {
        (Some((path, stray)), None) => Some((path.clone(), *stray)),
        _ => None,
    };
    let sure = chosen.filter(|(_, stray)| {
        stray.modified <= now
            && main.is_none_or(|main| main.modified <= now && main.modified != stray.modified)
    });
    let Some((stray, signature)) = sure else {
        log("[Sauvegarde] Taille ou dates incertaines, ou plusieurs fichiers .mlN.sav : fichiers conservés.");
        return Ok(false);
    };
    let plan = Adoption {
        save,
        main,
        files,
        stray,
        signature,
        busy,
    };
    plan.check(main)?;
    let newer = main.is_none_or(|main| signature.modified > main.modified);
    let temporary = newer.then(|| plan.adopt()).transpose()?;
    if let Err(error) = plan.archive(temporary.as_deref()) {
        let name = plan.stray.file_name().unwrap_or_default().to_string_lossy();
        log(&format!(
            "[Sauvegarde] Échec de l’archivage de {name} : {error}"
        ));
    }
    Ok(newer)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_case_matches_python_for_every_character() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/states.json");
        let golden: Value = serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();
        for (block, wanted) in golden["case"].as_array().unwrap().iter().enumerate() {
            let start = block as u32 * 0x1000;
            let text: String = (start.max(1)..start + 0x1000)
                .filter_map(char::from_u32)
                .map(lowered_by_windows)
                .collect();
            assert_eq!(hex(&Sha256::digest(text))[..16], *wanted, "{start:#x}");
        }
    }
}
