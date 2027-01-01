use crate::disk::{inside, Disk};
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, TryLockError};

pub const MIN_EXE_SIZE: u64 = 20 * 1024 * 1024;
pub const MAX_EXE_SIZE: u64 = 400 * 1024 * 1024;
const LOCK_FILE: &str = "_maj_verrou";

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Number(usize, String);

pub type Version = Vec<Number>;

pub fn version(text: &str) -> Version {
    text.split(|c: char| !c.is_ascii_digit())
        .filter(|digits| !digits.is_empty())
        .take(3)
        .map(|digits| {
            let digits = digits.trim_start_matches('0');
            Number(digits.len(), digits.to_string())
        })
        .collect()
}

pub fn text(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::Bool(flag) => if *flag { "True" } else { "False" }.to_string(),
        Value::String(text) => text.clone(),
        other => pklab_data::pyjson::dumps(other),
    }
}

pub fn text_or_empty(value: Option<&Value>) -> String {
    let empty = |value: &&Value| match value {
        Value::Bool(flag) => *flag,
        Value::Number(number) => number.as_f64() != Some(0.0),
        Value::Array(items) => !items.is_empty(),
        Value::Object(map) => !map.is_empty(),
        _ => true,
    };
    value.filter(empty).map(text).unwrap_or_default()
}

pub fn read_object(path: &Path) -> Option<Map<String, Value>> {
    match serde_json::from_slice(&std::fs::read(path).ok()?) {
        Ok(Value::Object(map)) => Some(map),
        _ => None,
    }
}

#[derive(Clone)]
pub struct Install {
    pub base: PathBuf,
    pub exe: PathBuf,
    pub app_version: String,
    pub frozen: bool,
    pub updatable: bool,
    pub appimage: bool,
    pub bundle: Option<PathBuf>,
    pub seal: fn(&Path) -> bool,
    pub min_exe_size: u64,
    pub disk: Disk,
    lock: Arc<Mutex<()>>,
}

pub struct Claim<'a> {
    _inside: MutexGuard<'a, ()>,
    _outside: Option<std::fs::File>,
    #[cfg(unix)]
    base: &'a Path,
}

#[cfg(windows)]
fn outside(base: &Path) -> Result<Option<std::fs::File>, ()> {
    use std::os::windows::fs::OpenOptionsExt;
    const WRITE_AND_DELETE: u32 = 0x4001_0000;
    const DELETE_ON_CLOSE: u32 = 0x0400_0000;
    const SHARING_VIOLATION: i32 = 32;
    let opened = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .access_mode(WRITE_AND_DELETE)
        .share_mode(0)
        .custom_flags(DELETE_ON_CLOSE)
        .open(base.join(LOCK_FILE));
    match opened {
        Err(error) if error.raw_os_error() == Some(SHARING_VIOLATION) => Err(()),
        other => Ok(other.ok()),
    }
}

#[cfg(unix)]
fn current_lock(file: &std::fs::File, path: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    let (Ok(held), Ok(named)) = (file.metadata(), path.symlink_metadata()) else {
        return false;
    };
    named.is_file() && held.dev() == named.dev() && held.ino() == named.ino()
}

#[cfg(unix)]
fn outside(base: &Path) -> Result<Option<std::fs::File>, ()> {
    let path = base.join(LOCK_FILE);
    let file = match std::fs::File::create_new(&path) {
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            if !path.symlink_metadata().is_ok_and(|info| info.is_file()) {
                return Err(());
            }
            std::fs::File::options().read(true).write(true).open(&path)
        }
        other => other,
    };
    let Ok(file) = file else {
        return Ok(None);
    };
    if matches!(file.try_lock(), Err(std::fs::TryLockError::WouldBlock)) {
        return Err(());
    }
    current_lock(&file, &path).then_some(Some(file)).ok_or(())
}

#[cfg(unix)]
impl Drop for Claim<'_> {
    fn drop(&mut self) {
        let path = self.base.join(LOCK_FILE);
        if self
            ._outside
            .as_ref()
            .is_some_and(|file| current_lock(file, &path))
        {
            let _ = std::fs::remove_file(path);
        }
    }
}

fn same(left: &Path, right: &Path) -> bool {
    let key = |path: &Path| {
        let path = path.to_string_lossy();
        if cfg!(windows) {
            path.replace('/', "\\").to_lowercase()
        } else {
            path.into_owned()
        }
    };
    key(left) == key(right)
}

impl Install {
    pub fn new(base: &Path, exe: &Path, app_version: &str) -> Self {
        Self {
            base: base.to_path_buf(),
            exe: exe.to_path_buf(),
            app_version: app_version.to_string(),
            frozen: false,
            updatable: false,
            appimage: false,
            bundle: None,
            seal: crate::mac::sealed,
            min_exe_size: MIN_EXE_SIZE,
            disk: Disk::default(),
            lock: Arc::default(),
        }
    }

    pub fn windows(base: &Path, exe: &Path, app_version: &str, test: bool) -> Self {
        let beside = exe.parent().is_some_and(|folder| same(folder, base));
        Self {
            frozen: true,
            updatable: !test && !beside,
            ..Self::new(base, exe, app_version)
        }
    }

    pub fn appimage(base: &Path, image: &Path, app_version: &str) -> Self {
        Self {
            appimage: true,
            ..Self::new(base, image, app_version)
        }
    }

    pub fn claim(&self) -> Option<Claim<'_>> {
        let inside = match self.lock.try_lock() {
            Ok(guard) => guard,
            Err(TryLockError::Poisoned(poisoned)) => poisoned.into_inner(),
            Err(TryLockError::WouldBlock) => return None,
        };
        let outside = outside(&self.base).ok()?;
        Some(Claim {
            _inside: inside,
            _outside: outside,
            #[cfg(unix)]
            base: &self.base,
        })
    }

    pub fn file(&self, rel: &str) -> PathBuf {
        inside(&self.base, rel)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_like_python_tuples() {
        for (small, large) in [
            ("1.0.7", "1.0.8"),
            ("1.0.9", "1.0.10"),
            ("1.0", "1.0.0"),
            ("", "0"),
            ("v1.9", "V2"),
            ("9", "99999999999999999999999999"),
        ] {
            assert!(version(small) < version(large), "{small} {large}");
        }
        assert_eq!(version("1.0.7.9"), version("v01.00.007-b"));
        assert_eq!(version("0"), version("000"));
    }

    #[test]
    fn a_claim_excludes_other_instances_and_leaves_no_file() {
        let folder = tempfile::tempdir().unwrap();
        let exe = folder.path().join("PKLab.exe");
        let first = Install::new(folder.path(), &exe, "1");
        let second = Install::new(folder.path(), &exe, "1");
        let claim = first.claim().unwrap();
        assert!(first.claim().is_none() && second.claim().is_none());
        drop(claim);
        assert!(second.claim().is_some());
        assert!(!folder.path().join(LOCK_FILE).exists());
    }

    #[test]
    fn a_folder_without_locks_does_not_block_the_update() {
        let folder = tempfile::tempdir().unwrap();
        let missing = folder.path().join("missing");
        let install = Install::appimage(&missing, Path::new("PKLab.AppImage"), "1");
        assert!(install.claim().is_some());
    }

    #[cfg(unix)]
    #[test]
    fn a_lock_never_truncates_a_save_or_removes_a_replacement() {
        let folder = tempfile::tempdir().unwrap();
        let install = Install::appimage(folder.path(), Path::new("PKLab.AppImage"), "1");
        let lock = folder.path().join(LOCK_FILE);
        let save = folder.path().join("main");
        std::fs::write(&save, b"saved").unwrap();
        std::os::unix::fs::symlink(&save, &lock).unwrap();
        let claim = install.claim();
        assert_eq!(std::fs::read(&save).unwrap(), b"saved");
        assert!(claim.is_none());
        std::fs::remove_file(&lock).unwrap();
        std::fs::write(&lock, []).unwrap();
        let claim = install.claim().unwrap();
        std::fs::remove_file(&lock).unwrap();
        std::fs::write(&lock, b"other").unwrap();
        drop(claim);
        assert_eq!(std::fs::read(&lock).unwrap(), b"other");
    }
}
