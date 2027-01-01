use crate::archive::Archive;
use crate::disk::{inside, suffixed};
use crate::exe::{page, Progress, Stop};
use crate::guard::{now, Launch, Runner, GUARD_FILE, GUARD_WAIT, OK_FILE};
use crate::install::{version, Install};
use crate::light::{refuse, MAX_UNPACKED, UNWRITABLE};
use pklab_data::pyjson::dumps;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::fs::File;
use std::io::{self, BufReader};
use std::path::{Path, PathBuf};
use std::time::Duration;

pub const MAC_NAME: &str = "PKLab-macos.zip";
pub const BUNDLE_ID: &str = "io.github.mrdbmyla.pklab";
const ROOT: &str = "PKLab.app";
const PROGRAM: &str = "PKLab.app/Contents/MacOS/PKLab";
const INFO: &str = "PKLab.app/Contents/Info.plist";
const PAGE: &str = "PKLab.app/Contents/Resources/pklab.html";
const LIBRARY: &str = "PKLab.app/Contents/Frameworks/libMoltenVK.dylib";
const FAT: u32 = 0xcafe_babe;
const MACHO: u32 = 0xfeed_facf;
const ARM64: u32 = 0x0100_000c;
const X86_64: u32 = 0x0100_0007;
const DOWNLOAD: &str = "_maj_mac.zip";
const MAX_ENTRIES: usize = 20_000;
const KIND: u32 = 0o170000;
const REGULAR: u32 = 0o100000;
const DIRECTORY: u32 = 0o040000;
const CORRUPT: &str = "Fichier de mise à jour corrompu (empreinte différente)";
const UNREADABLE: &str = "Fichier de mise à jour illisible";
const MOVE_FIRST: &str = "Déplace PKLab dans Applications pour pouvoir le mettre à jour";
const BY_HAND: &str = "Mise à jour automatique impossible avec cette installation";

type Zip = Archive<BufReader<File>>;

pub(crate) fn bundle_of(exe: &Path) -> Option<PathBuf> {
    let macos = exe.parent()?;
    let contents = macos.parent()?;
    let bundle = contents.parent()?;
    if macos.file_name()? != "MacOS" || contents.file_name()? != "Contents" {
        return None;
    }
    let name = bundle.file_name()?.to_str()?;
    let name = name.strip_suffix(".old").unwrap_or(name);
    name.ends_with(".app").then(|| bundle.with_file_name(name))
}

pub(crate) fn sealed(bundle: &Path) -> bool {
    !cfg!(target_os = "macos")
        || std::process::Command::new("/usr/bin/codesign")
            .args(["--verify", "--deep", "--strict"])
            .arg(bundle)
            .status()
            .is_ok_and(|status| status.success())
}

fn safe(name: &str) -> bool {
    let name = name.strip_suffix('/').unwrap_or(name);
    let mut parts = name.split('/');
    parts.next() == Some(ROOT)
        && parts.all(|part| {
            !matches!(part, "" | "." | "..")
                && !part.contains(['\\', ':', char::REPLACEMENT_CHARACTER])
                && !part.chars().any(char::is_control)
        })
}

fn tag<'a>(plist: &'a str, key: &str) -> Option<&'a str> {
    let rest = plist.split_once(&format!("<key>{key}</key>"))?.1;
    let rest = rest.trim_start().strip_prefix("<string>")?;
    Some(rest.split_once("</string>")?.0)
}

fn cpus(data: &[u8]) -> Option<Vec<u32>> {
    let word = |at: usize| Some(u32::from_be_bytes(data.get(at..at + 4)?.try_into().ok()?));
    if word(0)? != FAT {
        return None;
    }
    (0..word(4)?.min(8) as usize)
        .map(|index| {
            let entry = 8 + 20 * index;
            let (cpu, start, size) = (word(entry)?, word(entry + 8)?, word(entry + 12)?);
            let slice = data.get(start as usize..)?.get(..size as usize)?;
            let head = [MACHO.to_le_bytes(), cpu.to_le_bytes()].concat();
            slice.starts_with(&head).then_some(cpu)
        })
        .collect()
}

fn universal(data: &[u8]) -> bool {
    cpus(data).is_some_and(|mut found| {
        found.sort_unstable();
        found == [X86_64, ARM64]
    })
}

fn listing(zip: &mut Zip, wanted: &str) -> Result<Vec<String>, &'static str> {
    let names: Vec<String> = zip.names().map(str::to_string).collect();
    if names.len() > MAX_ENTRIES {
        return Err("trop de fichiers");
    }
    let mut seen = HashSet::new();
    let mut total = 0;
    for name in &names {
        let kind = zip.mode(name).unwrap_or(0) & KIND;
        let folder = name.ends_with('/');
        let expected = if folder { DIRECTORY } else { REGULAR };
        if !safe(name)
            || !(kind == 0 || kind == expected)
            || !seen.insert(name.trim_end_matches('/').to_lowercase())
        {
            return Err("chemin ou type de fichier refusé");
        }
        total += zip.size(name).unwrap_or(0);
    }
    if total > MAX_UNPACKED {
        return Err("trop gros");
    }
    let info = zip.read(INFO).map_err(|_| "Info.plist absent")?;
    let info = String::from_utf8(info).map_err(|_| "Info.plist illisible")?;
    if tag(&info, "CFBundleIdentifier") != Some(BUNDLE_ID) {
        return Err("identifiant d'application différent");
    }
    let found = tag(&info, "CFBundleShortVersionString").unwrap_or_default();
    if version(found) != version(wanted) {
        return Err("version différente");
    }
    let program = zip.read(PROGRAM).map_err(|_| "programme absent")?;
    if !universal(&program) || zip.mode(PROGRAM).unwrap_or(0) & 0o111 == 0 {
        return Err("programme macOS universel attendu (arm64 et x86_64)");
    }
    if zip.has(LIBRARY) && !zip.read(LIBRARY).is_ok_and(|library| universal(&library)) {
        return Err("bibliothèque macOS universelle attendue (arm64 et x86_64)");
    }
    if !zip.has(PAGE) {
        return Err("ressources absentes");
    }
    Ok(names)
}

fn open(path: &Path) -> Result<Zip, &'static str> {
    let file = File::open(path).map_err(|_| "illisible")?;
    Archive::open(BufReader::new(file)).map_err(|_| "illisible")
}

pub fn inspect(path: &Path, wanted: &str) -> Result<(), &'static str> {
    let mut zip = open(path)?;
    for name in listing(&mut zip, wanted)? {
        zip.read(&name).map_err(|_| "contenu abîmé")?;
    }
    Ok(())
}

#[cfg(unix)]
fn set_mode(path: &Path, mode: u32) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let mode = if mode & 0o111 == 0 { 0o644 } else { 0o755 };
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))
}

#[cfg(not(unix))]
fn set_mode(_path: &Path, _mode: u32) -> io::Result<()> {
    Ok(())
}

#[cfg(target_os = "macos")]
fn wait_gone(pid: u32) {
    for _ in 0..150 {
        let alive = std::process::Command::new("/bin/kill")
            .args(["-0", &pid.to_string()])
            .output()
            .is_ok_and(|done| done.status.success());
        if !alive {
            break;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

#[cfg(not(target_os = "macos"))]
fn wait_gone(_pid: u32) {}

fn started(program: PathBuf, args: Vec<String>) -> Launch {
    let env = std::env::vars_os()
        .filter(|(name, _)| name != "PKLAB_BASE_DIR" && name != "PKLAB_RES_DIR")
        .collect();
    Launch { program, args, env }
}

fn program_of(bundle: &Path) -> PathBuf {
    bundle.join("Contents").join("MacOS").join("PKLab")
}

impl Install {
    pub fn mac(base: &Path, exe: &Path, app_version: &str) -> Self {
        let mut install = Self::new(base, exe, app_version);
        install.bundle = bundle_of(exe);
        install
    }

    pub fn mac_blocked(&self) -> Option<&'static str> {
        let Some(bundle) = &self.bundle else {
            return Some(BY_HAND);
        };
        let path = bundle.to_string_lossy().replace('\\', "/");
        if path.contains("/AppTranslocation/") {
            return Some(MOVE_FIRST);
        }
        let probe = suffixed(bundle, ".essai");
        let _ = std::fs::remove_dir(&probe);
        if self.disk.folder(&probe).is_err() {
            return Some(UNWRITABLE);
        }
        let _ = self.disk.remove_folder(&probe);
        None
    }

    fn clear(&self, path: &Path) -> io::Result<()> {
        match std::fs::symlink_metadata(path) {
            Ok(data) if data.is_dir() => self.disk.remove_tree(path),
            Ok(_) => self.disk.remove(path),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error),
        }
    }

    fn extract_bundle(&self, zip: &mut Zip, names: &[String], staging: &Path) -> io::Result<()> {
        self.disk.folder(staging)?;
        for name in names {
            let target = inside(staging, name);
            if name.ends_with('/') {
                self.disk.folder(&target)?;
                continue;
            }
            if let Some(folder) = target.parent() {
                self.disk.folder(folder)?;
            }
            self.disk.write(&target, &zip.read(name)?)?;
            set_mode(&target, zip.mode(name).unwrap_or(0))?;
        }
        Ok(())
    }

    fn swap_bundle(&self, fresh: &Path, bundle: &Path) -> io::Result<()> {
        let old = suffixed(bundle, ".old");
        self.clear(&old)?;
        self.disk.rename(bundle, &old)?;
        self.disk.rename(fresh, bundle).or_else(|error| {
            self.disk.rename(&old, bundle)?;
            Err(error)
        })
    }

    fn replace_bundle(
        &self,
        file: &Path,
        staging: &Path,
        bundle: &Path,
        wanted: &str,
    ) -> Result<(), Value> {
        let mut zip = open(file).map_err(|_| refuse(UNREADABLE))?;
        let names = listing(&mut zip, wanted)
            .map_err(|reason| refuse(&format!("Fichier de mise à jour refusé : {reason}")))?;
        self.clear(staging).map_err(|_| page(UNWRITABLE))?;
        self.extract_bundle(&mut zip, &names, staging)
            .map_err(|_| page(UNWRITABLE))?;
        let fresh = staging.join(ROOT);
        if !(self.seal)(&fresh) {
            return Err(refuse(CORRUPT));
        }
        self.swap_bundle(&fresh, bundle)
            .map_err(|_| page(UNWRITABLE))
    }

    pub fn apply_mac_update(
        &self,
        url: &str,
        digest: &str,
        wanted_version: &str,
        progress: &Progress,
    ) -> Value {
        if let Some(reason) = self.mac_blocked() {
            return page(reason);
        }
        let Some(bundle) = &self.bundle else {
            return page(BY_HAND);
        };
        let Some(wanted) = digest.strip_prefix("sha256:") else {
            return page("Empreinte du nouvel exe absente");
        };
        let Some(_claim) = self.claim() else {
            return refuse("Mise à jour déjà en cours");
        };
        if self.guard_active() {
            return refuse("Mise à jour déjà en cours");
        }
        let file = self.file(DOWNLOAD);
        let staging = suffixed(bundle, ".new");
        progress.set(0, 0);
        let result = match self.receive(url, &file, progress) {
            Err(Stop::Denied) => Err(page(UNWRITABLE)),
            Err(Stop::Heavy) => Err(refuse("Fichier de mise à jour trop gros")),
            Err(Stop::Lost) => Err(refuse("Téléchargement impossible")),
            Ok(got)
                if got.digest != wanted.to_lowercase()
                    || !got.first.starts_with(b"PK\x03\x04")
                    || got.size < self.min_exe_size =>
            {
                Err(refuse(CORRUPT))
            }
            Ok(_) => self.replace_bundle(&file, &staging, bundle, wanted_version),
        };
        let _ = self.clear(&staging);
        let _ = self.clear(&file);
        match result {
            Ok(()) => json!({"ok": true, "exe": true}),
            Err(answer) => answer,
        }
    }

    pub(crate) fn cleanup_bundle(&self) {
        let Some(bundle) = &self.bundle else {
            return;
        };
        let old = suffixed(bundle, ".old");
        if self.exe.starts_with(&old) || !program_of(bundle).is_file() || self.guard_active() {
            return;
        }
        let Some(_claim) = self.claim() else {
            return;
        };
        for suffix in [".old", ".new", ".bad"] {
            let _ = self.clear(&suffixed(bundle, suffix));
        }
        let _ = self.clear(&self.file(DOWNLOAD));
    }

    pub fn mac_guard_command(&self, version: &str) -> Launch {
        let bundle = self.bundle.clone().unwrap_or_default();
        let args = vec![
            "--update-guard".to_string(),
            std::process::id().to_string(),
            version.to_string(),
        ];
        started(program_of(&suffixed(&bundle, ".old")), args)
    }

    fn put_bundle_back(&self, old: &Path, bundle: &Path) -> io::Result<()> {
        let bad = suffixed(bundle, ".bad");
        if bundle.exists() {
            self.clear(&bad)?;
            self.disk.rename(bundle, &bad)?;
        }
        self.disk.rename(old, bundle).or_else(|error| {
            self.disk.rename(&bad, bundle)?;
            Err(error)
        })
    }

    pub fn run_bundle_guard(&self, parent: u32, version: &str, runner: &mut dyn Runner) {
        let Some(bundle) = &self.bundle else {
            return;
        };
        let old = suffixed(bundle, ".old");
        if !self.exe.starts_with(&old) {
            return;
        }
        runner.wait_pid(parent);
        wait_gone(parent);
        let record = dumps(&json!({"t": now(), "version": version}));
        let guarded = self
            .disk
            .replace_with(&self.file(GUARD_FILE), record.as_bytes())
            .is_ok();
        let clear = |name: &str| {
            let _ = self.disk.remove(&self.file(name));
        };
        clear(OK_FILE);
        let start = started(program_of(bundle), Vec::new());
        let launched = runner.launch(&start).is_ok();
        let end = runner.clock() + GUARD_WAIT;
        let mut good = launched && !guarded;
        while launched && guarded && runner.clock() < end {
            if self.file(OK_FILE).exists() {
                good = true;
                break;
            }
            if let Some(code) = runner.poll() {
                good = code == 0;
                break;
            }
            runner.sleep(Duration::from_secs(1));
        }
        if !good {
            if launched {
                runner.kill();
            }
            let mut tries = 0;
            while self.put_bundle_back(&old, bundle).is_err() {
                tries += 1;
                if tries == 20 {
                    clear(GUARD_FILE);
                    return;
                }
                runner.sleep(Duration::from_millis(500));
            }
            self.reject_version(version);
            let _ = self.clear(&suffixed(bundle, ".bad"));
        }
        clear(GUARD_FILE);
        clear(OK_FILE);
        if !good {
            let _ = runner.launch(&start);
        }
    }
}
