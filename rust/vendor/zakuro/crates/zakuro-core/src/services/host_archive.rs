//! writable archives, kept as dirs on the host
//! the save data of a title is a journal on the console, nothing it writes counts till it commits
//! so writes go to a copy beside the save (.pending), the commit renames that (.committed) and only then the save itself changes
//! killed b4 the rename the old save stays whole, killed after it the next start finishes the job
//! every save goes thru that, one that never commits by itself gets committed once it's quiet (see System::settle_save)
//! what a format or a delete would lose is kept first, outside of what the title sees (savedata-secours)

use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use zakuro_common::result::{errors, ResultCode};

/// how an archive was formatted, what GetFormatInfo reports
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FormatInfo {
    pub total_size: u32,
    pub directories: u32,
    pub files: u32,
    pub duplicate_data: bool,
}

impl FormatInfo {
    pub fn encode(self) -> [u8; 16] {
        let mut out = [0u8; 16];
        out[0..4].copy_from_slice(&self.total_size.to_le_bytes());
        out[4..8].copy_from_slice(&self.directories.to_le_bytes());
        out[8..12].copy_from_slice(&self.files.to_le_bytes());
        out[12] = self.duplicate_data as u8;
        out
    }

    pub fn decode(data: &[u8]) -> Option<FormatInfo> {
        let word = |i: usize| Some(u32::from_le_bytes(data.get(i..i + 4)?.try_into().ok()?));
        Some(FormatInfo {
            total_size: word(0)?,
            directories: word(4)?,
            files: word(8)?,
            duplicate_data: *data.get(12)? != 0,
        })
    }
}

/// one entry of a dir listing
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct DirectoryEntry {
    pub name: String,
    pub is_directory: bool,
    pub size: u64,
}

/// a writable archive, a host dir standing in for one of the console's save filesystems
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct HostArchive {
    root: PathBuf,
}

/// a path a saved state holds, on this run's user folder, none when it's not in one of the folders archives live in
/// a state may come from another folder or another computer, and mustn't reach any other file
pub(crate) fn rebase(path: &Path, user_dir: &Path) -> Option<PathBuf> {
    use std::path::Component;
    const FOLDERS: [&str; 4] = ["savedata", "extdata", "nand", "sdmc"];
    let rest = match path.strip_prefix(user_dir) {
        Ok(rest) => rest.to_owned(),
        Err(_) => {
            let parts: Vec<&str> = path.to_str()?.split(['/', '\\']).collect();
            let at = parts.windows(2).position(|pair| pair[0] == "user" && FOLDERS.contains(&pair[1]))?;
            parts[at + 1..].iter().collect()
        }
    };
    let mut parts = rest.components();
    let known = matches!(parts.next(), Some(Component::Normal(first)) if FOLDERS.iter().any(|folder| first == *folder));
    (known && parts.all(|part| matches!(part, Component::Normal(_)))).then(|| user_dir.join(rest))
}

const PENDING: &str = ".pending";
const COMMITTED: &str = ".committed";
const DONE: &str = ".done";
const PART: &str = ".part";
/// where saves go b4 they're wiped, beside savedata
const KEPT: &str = "savedata-secours";

#[derive(Default)]
struct Failures {
    seen: Vec<String>,
    /// the last try failed, the next ones don't wait
    failing: bool,
}

thread_local! {
    /// what failed on the host since the last take_failures, a system runs on one thread and takes its own
    static FAILURES: std::cell::RefCell<Failures> = std::cell::RefCell::default();
}

/// what the host refused since the last call, on this thread
pub(crate) fn take_failures() -> Vec<String> {
    FAILURES.with_borrow_mut(|failures| std::mem::take(&mut failures.seen))
}

fn failed(what: String) {
    log::error!("fs: {what}");
    FAILURES.with_borrow_mut(|failures| {
        if failures.seen.len() < 32 && !failures.seen.contains(&what) {
            failures.seen.push(what);
        }
    });
}

fn beside(root: &Path, suffix: &str) -> PathBuf {
    let mut name = root.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}

/// the save a host path belongs to, None for every other kind of archive
fn save_root(path: &Path) -> Option<&Path> {
    path.ancestors().find(|p| {
        let id = p.file_name().and_then(|n| n.to_str()).unwrap_or_default();
        id.len() == 16
            && id.bytes().all(|b| b.is_ascii_hexdigit())
            && p.parent().and_then(Path::file_name).is_some_and(|n| n == "savedata")
    })
}

/// where a path's current contents are, what the title wrote and didn't commit yet included
fn live(path: &Path) -> PathBuf {
    if let Some(root) = save_root(path) {
        let rest = path.strip_prefix(root).unwrap();
        for suffix in [PENDING, COMMITTED] {
            let copy = beside(root, suffix);
            if copy.is_dir() {
                return if rest.as_os_str().is_empty() { copy } else { copy.join(rest) };
            }
        }
    }
    path.to_owned()
}

/// gets a save ready for a change, from here on it's the copy that changes
fn stage(path: &Path) -> std::io::Result<()> {
    let Some(root) = save_root(path) else { return Ok(()) };
    let pending = beside(root, PENDING);
    if pending.is_dir() {
        return Ok(());
    }
    publish(root)?;
    let copy = beside(root, PART);
    let _ = std::fs::remove_dir_all(&copy);
    copy_dir(root, &copy).and_then(|()| rename_patiently(&copy, &pending)).inspect_err(|_| {
        let _ = std::fs::remove_dir_all(&copy);
    })
}

fn copy_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir(&entry.path(), &target)?;
        } else {
            patiently(|| std::fs::copy(entry.path(), &target))?;
        }
    }
    Ok(())
}

fn sync_dir(dir: &Path) -> std::io::Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            sync_dir(&entry.path())?;
        } else {
            patiently(|| std::fs::OpenOptions::new().write(true).open(entry.path()))?.sync_all()?;
        }
    }
    Ok(())
}

/// something else on the host (a virus scanner, a save editor) can hold a file for a moment
/// so it's tried for half a second, once, a file that stays held doesn't make every access wait
fn patiently<T>(mut action: impl FnMut() -> std::io::Result<T>) -> std::io::Result<T> {
    let mut tries = if FAILURES.with_borrow(|failures| failures.failing) { 25 } else { 0 };
    loop {
        let result = action();
        match &result {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return result,
            Err(_) if tries < 25 => {
                tries += 1;
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            _ => {
                FAILURES.with_borrow_mut(|failures| failures.failing = result.is_err());
                return result;
            }
        }
    }
}

fn rename_patiently(from: &Path, to: &Path) -> std::io::Result<()> {
    patiently(|| std::fs::rename(from, to))
}

/// carries a commit over to the save, each file replaced whole, doing it twice does no harm
fn publish(root: &Path) -> std::io::Result<()> {
    let committed = beside(root, COMMITTED);
    if !committed.is_dir() {
        return Ok(());
    }
    #[cfg(feature = "coupure")]
    etape("commit");
    mirror(&committed, root, &beside(root, PART))?;
    #[cfg(feature = "coupure")]
    etape("fin");
    let done = beside(root, DONE);
    let _ = std::fs::remove_dir_all(&done);
    let _ = std::fs::remove_file(beside(root, PART));
    rename_patiently(&committed, &done)?;
    let _ = std::fs::remove_dir_all(&done);
    Ok(())
}

fn mirror(from: &Path, to: &Path, part: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            if target.is_file() {
                std::fs::remove_file(&target)?;
            }
            mirror(&entry.path(), &target, part)?;
            continue;
        }
        let data = patiently(|| std::fs::read(entry.path()))?;
        if std::fs::read(&target).is_ok_and(|old| old == data) {
            continue;
        }
        if target.is_dir() {
            std::fs::remove_dir_all(&target)?;
        }
        let mut file = std::fs::File::create(part)?;
        file.write_all(&data)?;
        file.sync_all()?;
        drop(file);
        #[cfg(feature = "coupure")]
        etape("part");
        rename_patiently(part, &target)?;
    }
    for entry in std::fs::read_dir(to)? {
        let entry = entry?;
        if !from.join(entry.file_name()).exists() {
            if entry.file_type()?.is_dir() {
                std::fs::remove_dir_all(entry.path())?;
            } else {
                std::fs::remove_file(entry.path())?;
            }
        }
    }
    Ok(())
}

impl HostArchive {
    /// does the title have changes to its save it didn't commit
    pub fn has_pending(&self) -> bool {
        beside(&self.root, PENDING).is_dir()
    }

    /// makes everything written since the last commit count
    pub fn commit(&self) -> Result<(), ResultCode> {
        if save_root(&self.root).is_none() || !self.has_pending() {
            return Ok(());
        }
        let pending = beside(&self.root, PENDING);
        sync_dir(&pending)
            .and_then(|()| publish(&self.root))
            .and_then(|()| rename_patiently(&pending, &beside(&self.root, COMMITTED)))
            .map_err(|error| io_error("saving", &self.root, error))?;
        // it counts from here on, the title reads it back and the next start has it even when the save itself can't change now
        self.finish();
        Ok(())
    }

    /// carries over what a commit left to do, when smth held the save's files
    pub fn finish(&self) {
        if save_root(&self.root).is_none() {
            return;
        }
        if let Err(error) = publish(&self.root) {
            failed(format!("the last save is written beside {}, putting it in place failed and will be tried again: {error}", self.root.display()));
        }
    }

    /// does the title have to commit for its writes to count, None when nothing says how the save was formatted
    pub fn commits(&self) -> Option<bool> {
        FormatInfo::decode(&std::fs::read(self.format_path()).ok()?).map(|info| info.duplicate_data)
    }

    /// what the uncommitted files look like, it changes when they do
    pub fn pending_look(&self) -> Option<u64> {
        fn look(dir: &Path, hash: &mut u64) -> std::io::Result<()> {
            for entry in std::fs::read_dir(dir)? {
                let entry = entry?;
                let metadata = entry.metadata()?;
                let when = metadata.modified()?.duration_since(std::time::UNIX_EPOCH).map_or(0, |time| time.as_nanos() as u64);
                for word in [metadata.len(), when] {
                    *hash = (*hash ^ word).wrapping_mul(0x0100_0000_01B3);
                }
                if metadata.is_dir() {
                    look(&entry.path(), hash)?;
                }
            }
            Ok(())
        }
        let mut hash = 1;
        look(&beside(&self.root, PENDING), &mut hash).ok()?;
        Some(hash)
    }

    /// keeps a dated copy of the save as it is, for when smth besides the title replaces it
    pub fn keep_copy(&self) -> Result<(), ResultCode> {
        self.commit()?;
        publish(&self.root).and_then(|()| self.keep(false)).map_err(|error| io_error("keeping a copy of", &self.root, error))
    }

    /// what a file of a save holds once the last commit counts, w/o what the title is still writing
    pub fn committed_file(&self, name: &str) -> PathBuf {
        let committed = beside(&self.root, COMMITTED);
        if committed.is_dir() { committed.join(name) } else { self.root.join(name) }
    }

    /// forgets what was written since the last commit
    pub fn discard(&self) {
        if save_root(&self.root).is_some() {
            let _ = std::fs::remove_dir_all(beside(&self.root, PENDING));
        }
    }

    /// puts the save among the dated ones b4 smth wipes it, moved there when it may go, one w/o any file has nothing to keep
    fn keep(&self, gone: bool) -> std::io::Result<()> {
        fn holds_a_file(dir: &Path) -> std::io::Result<bool> {
            for entry in std::fs::read_dir(dir)? {
                let entry = entry?;
                if !entry.file_type()?.is_dir() || holds_a_file(&entry.path())? {
                    return Ok(true);
                }
            }
            Ok(false)
        }
        let Some(base) = save_root(&self.root).and_then(Path::parent).and_then(Path::parent) else { return Ok(()) };
        if !self.exists() || !holds_a_file(&self.root)? {
            return Ok(());
        }
        let folder = base.join(KEPT).join(self.root.file_name().unwrap_or_default());
        std::fs::create_dir_all(&folder)?;
        let now = chrono::Local::now().format("%Y%m%d-%H%M%S").to_string();
        let target = (1..)
            .map(|n| folder.join(if n == 1 { now.clone() } else { format!("{now}-{n}") }))
            .find(|path| !path.exists())
            .unwrap();
        if self.format_path().is_file() {
            std::fs::copy(self.format_path(), beside(&target, ".format"))?;
        }
        if !gone || rename_patiently(&self.root, &target).is_err() {
            let part = beside(&target, PART);
            copy_dir(&self.root, &part)?;
            sync_dir(&part)?;
            rename_patiently(&part, &target)?;
        }
        log::warn!("fs: the save about to be replaced is kept in {target:?}");
        Ok(())
    }

    /// what a console does w/ a save when it starts, finishes a commit that was cut short and forgets what never was one
    pub fn recover(&self) {
        if save_root(&self.root).is_none() {
            return;
        }
        for suffix in [PENDING, DONE] {
            let _ = std::fs::remove_dir_all(beside(&self.root, suffix));
        }
        self.finish();
        let _ = std::fs::remove_file(beside(&self.root, PART));
        let _ = std::fs::remove_dir_all(beside(&self.root, PART));
    }

    pub(crate) fn rebased(&self, user_dir: &Path) -> Option<HostArchive> {
        Some(HostArchive { root: rebase(&self.root, user_dir)? })
    }

    pub fn at(root: impl Into<PathBuf>) -> HostArchive {
        HostArchive { root: root.into() }
    }

    /// the running title's own save data
    pub fn save_data(base: &Path, program_id: u64) -> HostArchive {
        HostArchive::at(base.join("savedata").join(format!("{program_id:016X}")))
    }

    /// extra data, titles keep it outside their save (caches, downloaded content, data shared between versions of a game)
    pub fn ext_data(base: &Path, id: u64, shared: bool) -> HostArchive {
        let dir = if shared { "extdata/shared" } else { "extdata" };
        HostArchive::at(base.join(dir).join(format!("{id:016X}")))
    }

    pub fn system_save_data(base: &Path, id: u64) -> HostArchive {
        HostArchive::at(base.join("nand/system-save").join(format!("{id:016X}")))
    }

    pub fn sdmc(base: &Path) -> HostArchive {
        HostArchive::at(base.join("sdmc"))
    }

    pub fn exists(&self) -> bool {
        self.root.is_dir()
    }

    /// makes the archive empty, tossing anything already in it, that's how a title makes its save the first time and how it wipes one
    pub fn format(&self, info: FormatInfo) -> Result<(), ResultCode> {
        let wrong = |error| io_error("formatting", &self.root, error);
        self.forget_changes()?;
        if self.root.exists() {
            std::fs::remove_dir_all(&self.root).map_err(wrong)?;
        }
        std::fs::create_dir_all(&self.root).map_err(wrong)?;
        std::fs::write(self.format_path(), info.encode()).map_err(wrong)?;
        log::info!("fs: formatted {:?}", self.root);
        Ok(())
    }

    fn forget_changes(&self) -> Result<(), ResultCode> {
        if save_root(&self.root).is_some() {
            if self.commits() != Some(true) {
                self.commit()?;
            }
            // a commit counts, so what gets kept has it
            publish(&self.root).and_then(|()| self.keep(true)).map_err(|error| io_error("keeping a copy of", &self.root, error))?;
            let pending = beside(&self.root, PENDING);
            if pending.exists() {
                std::fs::remove_dir_all(pending).map_err(|error| io_error("clearing", &self.root, error))?;
            }
        }
        Ok(())
    }

    /// removes the archive entirely, so it reads as never created
    pub fn delete(&self) -> Result<(), ResultCode> {
        if !self.exists() {
            return Err(errors::FS_NOT_FOUND_INVALID_STATE);
        }
        self.forget_changes()?;
        if self.exists() {
            std::fs::remove_dir_all(&self.root).map_err(|error| io_error("deleting", &self.root, error))?;
        }
        let _ = std::fs::remove_file(self.format_path());
        Ok(())
    }

    /// removes a save nobody needs back, w/o the copy a delete keeps
    pub fn wipe(&self) -> Result<(), ResultCode> {
        for suffix in [PENDING, COMMITTED, DONE, ""] {
            let folder = beside(&self.root, suffix);
            if folder.exists() {
                std::fs::remove_dir_all(&folder).map_err(|error| io_error("clearing", &self.root, error))?;
            }
        }
        let _ = std::fs::remove_file(self.format_path());
        Ok(())
    }

    /// what the archive was formatted w/, None if it never was
    pub fn format_info(&self) -> Option<FormatInfo> {
        if !self.exists() {
            return None;
        }
        let data = std::fs::read(self.format_path()).unwrap_or_default();
        Some(FormatInfo::decode(&data).unwrap_or_default())
    }

    fn format_path(&self) -> PathBuf {
        let mut name = self.root.clone().into_os_string();
        name.push(".format");
        PathBuf::from(name)
    }

    /// maps a path inside the archive to a host path, refusing anything that'd step outside it
    pub fn resolve(&self, path: &str) -> Result<PathBuf, ResultCode> {
        let mut host = self.root.clone();
        for part in path.split(['/', '\\']) {
            match part {
                "" | "." => {}
                ".." => return Err(errors::FS_INVALID_PATH),
                name => host.push(name),
            }
        }
        Ok(host)
    }

    fn parent_exists(host: &Path) -> bool {
        host.parent().is_some_and(Path::is_dir)
    }

    /// the host file behind path, created empty first if create is set and it doesn't exist yet
    pub fn open_file(&self, path: &str, create: bool) -> Result<PathBuf, ResultCode> {
        let host = self.resolve(path)?;
        let now = live(&host);
        if now.is_file() {
            return Ok(host);
        }
        if now.is_dir() {
            return Err(errors::FS_UNEXPECTED_FILE_OR_DIRECTORY);
        }
        if !Self::parent_exists(&now) {
            return Err(errors::FS_PATH_NOT_FOUND);
        }
        if !create {
            return Err(errors::FS_FILE_NOT_FOUND);
        }
        stage(&host).map_err(|error| io_error("changing", &self.root, error))?;
        std::fs::File::create(live(&host)).map_err(|error| io_error("changing", &self.root, error))?;
        Ok(host)
    }

    pub fn create_file(&self, path: &str, size: u64) -> Result<(), ResultCode> {
        let host = self.changed(path)?;
        if host.exists() {
            return Err(errors::FS_FILE_ALREADY_EXISTS);
        }
        if !Self::parent_exists(&host) {
            return Err(errors::FS_PATH_NOT_FOUND);
        }
        let file = std::fs::File::create(&host).map_err(|error| io_error("changing", &self.root, error))?;
        file.set_len(size).map_err(|error| io_error("changing", &self.root, error))
    }

    /// where to change a path of the archive
    fn changed(&self, path: &str) -> Result<PathBuf, ResultCode> {
        let host = self.resolve(path)?;
        stage(&host).map_err(|error| io_error("changing", &self.root, error))?;
        Ok(live(&host))
    }

    pub fn delete_file(&self, path: &str) -> Result<(), ResultCode> {
        let host = self.changed(path)?;
        if !host.is_file() {
            return Err(errors::FS_FILE_NOT_FOUND);
        }
        std::fs::remove_file(host).map_err(|error| io_error("changing", &self.root, error))
    }

    pub fn rename_file(&self, from: &str, to: &str) -> Result<(), ResultCode> {
        let (from, to) = (self.changed(from)?, self.changed(to)?);
        if !from.is_file() {
            return Err(errors::FS_FILE_NOT_FOUND);
        }
        if to.exists() {
            return Err(errors::FS_FILE_ALREADY_EXISTS);
        }
        std::fs::rename(from, to).map_err(|error| io_error("changing", &self.root, error))
    }

    pub fn create_directory(&self, path: &str) -> Result<(), ResultCode> {
        let host = self.changed(path)?;
        if host.exists() {
            return Err(errors::FS_DIRECTORY_ALREADY_EXISTS);
        }
        if !Self::parent_exists(&host) {
            return Err(errors::FS_PATH_NOT_FOUND);
        }
        std::fs::create_dir(host).map_err(|error| io_error("changing", &self.root, error))
    }

    pub fn delete_directory(&self, path: &str, recursive: bool) -> Result<(), ResultCode> {
        let host = self.changed(path)?;
        if !host.is_dir() || host == live(&self.root) {
            return Err(errors::FS_PATH_NOT_FOUND);
        }
        if recursive {
            return std::fs::remove_dir_all(host).map_err(|error| io_error("changing", &self.root, error));
        }
        if std::fs::read_dir(&host).map_err(|error| io_error("changing", &self.root, error))?.next().is_some() {
            return Err(errors::FS_DIRECTORY_NOT_EMPTY);
        }
        std::fs::remove_dir(host).map_err(|error| io_error("changing", &self.root, error))
    }

    pub fn rename_directory(&self, from: &str, to: &str) -> Result<(), ResultCode> {
        let (from, to) = (self.changed(from)?, self.changed(to)?);
        if !from.is_dir() {
            return Err(errors::FS_PATH_NOT_FOUND);
        }
        if to.exists() {
            return Err(errors::FS_DIRECTORY_ALREADY_EXISTS);
        }
        std::fs::rename(from, to).map_err(|error| io_error("changing", &self.root, error))
    }

    /// lists a dir, sorted by name so the order stays stable
    pub fn list(&self, path: &str) -> Result<Vec<DirectoryEntry>, ResultCode> {
        let host = live(&self.resolve(path)?);
        if !host.is_dir() {
            return Err(errors::FS_PATH_NOT_FOUND);
        }
        let mut entries: Vec<DirectoryEntry> = std::fs::read_dir(host)
            .map_err(|error| io_error("changing", &self.root, error))?
            .flatten()
            .filter_map(|entry| {
                let metadata = entry.metadata().ok()?;
                Some(DirectoryEntry {
                    name: entry.file_name().to_string_lossy().into_owned(),
                    is_directory: metadata.is_dir(),
                    size: if metadata.is_dir() { 0 } else { metadata.len() },
                })
            })
            .collect();
        entries.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(entries)
    }
}

/// reads up to buffer.len() bytes at offset, returns how many were there to read
pub fn read_at(path: &Path, offset: u64, buffer: &mut [u8]) -> usize {
    let path = live(path);
    let mut file = match patiently(|| std::fs::File::open(&path)) {
        Ok(file) => file,
        Err(error) => {
            if error.kind() != std::io::ErrorKind::NotFound {
                failed(format!("reading {} failed: {error}", path.display()));
            }
            return 0;
        }
    };
    if file.seek(SeekFrom::Start(offset)).is_err() {
        return 0;
    }
    let mut total = 0;
    while total < buffer.len() {
        match file.read(&mut buffer[total..]) {
            Ok(0) | Err(_) => break,
            Ok(n) => total += n,
        }
    }
    total
}

/// writes data at offset, growing the file if needed
pub fn write_at(path: &Path, offset: u64, data: &[u8]) -> usize {
    #[cfg(feature = "coupure")]
    coupure(path);
    let result = stage(path)
        .and_then(|()| patiently(|| std::fs::OpenOptions::new().write(true).open(live(path))))
        .and_then(|mut file| {
            file.seek(SeekFrom::Start(offset))?;
            file.write_all(data)
        });
    match result {
        Ok(()) => data.len(),
        Err(error) => {
            failed(format!("writing {} failed: {error}", path.display()));
            0
        }
    }
}

/// test only, kills the process at a step of a commit
#[cfg(feature = "coupure")]
fn etape(name: &str) {
    if std::env::var("COUPURE").is_ok_and(|n| n == name) {
        println!("COUPURE");
        std::process::abort();
    }
}

/// test only, kills the process b4 the nth write to a save
#[cfg(feature = "coupure")]
fn coupure(path: &Path) {
    use std::sync::atomic::{AtomicU32, Ordering};
    static WRITES: AtomicU32 = AtomicU32::new(1);
    if path.components().any(|c| c.as_os_str() == "savedata") && std::env::var("COUPURE").is_ok_and(|n| n.parse() == Ok(WRITES.fetch_add(1, Ordering::Relaxed))) {
        println!("COUPURE");
        std::process::abort();
    }
}

pub fn size_of(path: &Path) -> u64 {
    std::fs::metadata(live(path)).map_or(0, |m| m.len())
}

pub fn set_size(path: &Path, size: u64) -> Result<(), ResultCode> {
    stage(path)
        .and_then(|()| patiently(|| std::fs::OpenOptions::new().write(true).open(live(path))))
        .and_then(|file| file.set_len(size))
        .map_err(|error| io_error("resizing", path, error))
}

fn io_error(what: &str, path: &Path, error: std::io::Error) -> ResultCode {
    failed(format!("{what} {} failed: {error}", path.display()));
    errors::FS_NOT_IMPLEMENTED
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("zakuro-archive-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    fn journaled(name: &str) -> (PathBuf, HostArchive, PathBuf) {
        let base = scratch(name);
        let archive = HostArchive::save_data(&base, 0x55E00);
        archive.format(FormatInfo { duplicate_data: true, ..FormatInfo::default() }).unwrap();
        archive.create_file("/main", 4).unwrap();
        let main = archive.open_file("/main", false).unwrap();
        write_at(&main, 0, b"old!");
        archive.commit().unwrap();
        assert_eq!(std::fs::read(&main).unwrap(), b"old!");
        (base, archive, main)
    }

    #[test]
    fn a_save_changes_only_when_committed_and_reads_back_b4() {
        let (base, archive, main) = journaled("commit");
        assert_eq!(write_at(&main, 0, b"new"), 3);
        archive.create_file("/extra", 2).unwrap();
        let mut seen = [0; 4];
        assert_eq!(read_at(&main, 0, &mut seen), 4);
        assert_eq!((&seen, archive.list("/").unwrap().len()), (b"new!", 2));
        assert_eq!(std::fs::read(&main).unwrap(), b"old!");
        archive.commit().unwrap();
        assert_eq!(std::fs::read(&main).unwrap(), b"new!");
        archive.delete_file("/extra").unwrap();
        assert_eq!(archive.open_file("/extra", false), Err(errors::FS_FILE_NOT_FOUND));
        archive.commit().unwrap();
        assert!(!main.with_file_name("extra").exists());
        assert_eq!(std::fs::read_dir(base.join("savedata")).unwrap().count(), 2);
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn a_start_forgets_what_was_not_committed() {
        let (base, archive, main) = journaled("cut");
        write_at(&main, 0, b"ne");
        archive.recover();
        assert_eq!(size_of(&main), 4);
        assert_eq!(std::fs::read(&main).unwrap(), b"old!");
        assert!(!archive.has_pending());
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn a_start_finishes_a_commit_cut_short() {
        let (base, archive, main) = journaled("finish");
        write_at(&main, 0, b"new!");
        std::fs::rename(beside(&archive.root, PENDING), beside(&archive.root, COMMITTED)).unwrap();
        std::fs::write(beside(&archive.root, PART), b"n").unwrap();
        archive.recover();
        assert_eq!(std::fs::read(&main).unwrap(), b"new!");
        assert_eq!(std::fs::read_dir(base.join("savedata")).unwrap().count(), 2);
        let _ = std::fs::remove_dir_all(base);
    }

    /// a save w/o a word on how it was formatted, what one brought over from Azahar may be
    fn imported(name: &str) -> (PathBuf, HostArchive, PathBuf) {
        let base = scratch(name);
        let archive = HostArchive::save_data(&base, 0x55E00);
        let main = base.join("savedata").join("0000000000055E00").join("main");
        std::fs::create_dir_all(main.parent().unwrap()).unwrap();
        std::fs::write(&main, b"old!").unwrap();
        (base, archive, main)
    }

    fn files_under(dir: &Path) -> Vec<Vec<u8>> {
        let mut found = Vec::new();
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            if entry.path().is_dir() {
                found.extend(files_under(&entry.path()));
            } else {
                found.push(std::fs::read(entry.path()).unwrap());
            }
        }
        found
    }

    #[test]
    fn a_format_keeps_a_copy_the_title_does_not_see() {
        let (base, archive, main) = journaled("backup");
        let info = archive.format_info().unwrap();
        archive.format(info).unwrap();
        assert!(archive.list("/").unwrap().is_empty());
        assert_eq!(archive.format_info(), Some(info));
        assert!(!main.exists());
        assert_eq!(std::fs::read_dir(base.join("savedata")).unwrap().count(), 2);
        assert!(files_under(&base.join("savedata-secours")).contains(&b"old!".to_vec()));
        // an empty one leaves nothing worth keeping
        let kept = files_under(&base.join("savedata-secours")).len();
        archive.format(info).unwrap();
        assert_eq!(files_under(&base.join("savedata-secours")).len(), kept);
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn a_save_without_format_info_is_journaled_too() {
        let (base, archive, main) = imported("imported");
        let host = archive.open_file("/main", false).unwrap();
        write_at(&host, 0, b"new!");
        assert_eq!(std::fs::read(&main).unwrap(), b"old!");
        archive.recover();
        assert_eq!(std::fs::read(&main).unwrap(), b"old!");
        write_at(&host, 0, b"new!");
        archive.commit().unwrap();
        assert_eq!(std::fs::read(&main).unwrap(), b"new!");
        let _ = std::fs::remove_dir_all(base);
    }

    #[cfg(windows)]
    fn hold(path: &Path) -> std::fs::File {
        use std::os::windows::fs::OpenOptionsExt;
        std::fs::OpenOptions::new().read(true).write(true).share_mode(0).open(path).unwrap()
    }

    #[test]
    #[cfg(windows)]
    fn a_commit_the_host_refuses_is_told_and_finished_later() {
        let (base, archive, main) = journaled("held");
        take_failures();
        write_at(&main, 0, b"new!");
        let held = hold(&main);
        archive.commit().unwrap();
        let told = take_failures();
        assert!(told.len() == 1 && told[0].contains("0000000000055E00"), "{told:?}");
        let mut seen = [0; 4];
        assert_eq!((read_at(&main, 0, &mut seen), &seen), (4, b"new!"));
        drop(held);
        assert_eq!(std::fs::read(&main).unwrap(), b"old!");
        archive.finish();
        assert_eq!(std::fs::read(&main).unwrap(), b"new!");
        assert!(take_failures().is_empty());
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    #[cfg(windows)]
    fn a_write_the_host_refuses_is_told_and_the_old_save_stays() {
        let (base, archive, main) = journaled("full");
        take_failures();
        write_at(&main, 0, b"new!");
        let held = hold(&live(&main));
        assert_eq!(write_at(&main, 0, b"lost"), 0);
        assert!(archive.commit().is_err());
        assert_eq!(take_failures().len(), 2);
        drop(held);
        assert_eq!(std::fs::read(&main).unwrap(), b"old!");
        archive.commit().unwrap();
        assert_eq!(std::fs::read(&main).unwrap(), b"new!");
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    #[cfg(windows)]
    fn a_save_that_can_not_be_kept_is_not_wiped() {
        let (base, archive, main) = journaled("unkept");
        take_failures();
        let held = hold(&main);
        assert!(archive.format(archive.format_info().unwrap()).is_err());
        drop(held);
        assert_eq!(std::fs::read(&main).unwrap(), b"old!");
        assert!(!take_failures().is_empty());
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn an_archive_that_was_never_formatted_does_not_exist() {
        let base = scratch("fresh");
        let archive = HostArchive::save_data(&base, 0x0004_0000_0011_C500);
        assert!(!archive.exists());
        assert_eq!(archive.format_info(), None);
    }

    #[test]
    fn format_records_its_parameters_and_empties_the_archive() {
        let base = scratch("format");
        let archive = HostArchive::save_data(&base, 1);
        let info = FormatInfo { total_size: 0x10_0000, directories: 4, files: 8, duplicate_data: true };
        archive.format(info).unwrap();
        archive.create_file("/main", 0x100).unwrap();
        assert_eq!(archive.format_info(), Some(info));

        archive.format(info).unwrap();
        assert_eq!(archive.open_file("/main", false), Err(errors::FS_FILE_NOT_FOUND));
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn files_round_trip_through_the_host() {
        let base = scratch("files");
        let archive = HostArchive::ext_data(&base, 0x11C5, false);
        archive.format(FormatInfo::default()).unwrap();
        archive.create_directory("/dir").unwrap();
        archive.create_file("/dir/data.bin", 4).unwrap();
        assert_eq!(archive.create_file("/dir/data.bin", 4), Err(errors::FS_FILE_ALREADY_EXISTS));
        assert_eq!(archive.create_file("/missing/x", 4), Err(errors::FS_PATH_NOT_FOUND));

        let host = archive.open_file("/dir/data.bin", false).unwrap();
        assert_eq!(write_at(&host, 2, b"abcd"), 4);
        assert_eq!(size_of(&host), 6);
        let mut buffer = [0u8; 8];
        assert_eq!(read_at(&host, 0, &mut buffer), 6);
        assert_eq!(&buffer[..6], b"\0\0abcd");

        let listing = archive.list("/dir").unwrap();
        assert_eq!(listing, vec![DirectoryEntry { name: "data.bin".into(), is_directory: false, size: 6 }]);
        assert_eq!(archive.delete_directory("/dir", false), Err(errors::FS_DIRECTORY_NOT_EMPTY));
        archive.delete_directory("/dir", true).unwrap();
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn a_state_reaches_no_file_but_this_run_s() {
        let here = Path::new("C:/games/ctr/user");
        let moved = |path: &str| rebase(Path::new(path), here);
        let main = here.join("savedata").join("0000000000055E00").join("main");
        assert_eq!(moved("C:/games/ctr/user/savedata/0000000000055E00/main"), Some(main.clone()));
        assert_eq!(moved(r"D:\other\user\savedata\0000000000055E00\main"), Some(main));
        for wrong in ["C:/Windows/system.ini", "C:/games/ctr/user/other", "C:/games/ctr/user/savedata/../../x", r"D:\user\savedata\..\..\..\x", "C:/games/ctr/user", ""] {
            assert_eq!(moved(wrong), None, "{wrong}");
        }
        // elsewhere C: is a folder like any other, below this run's
        let drive = moved("user/savedata/C:/x");
        assert_eq!(drive, (!cfg!(windows)).then(|| here.join("savedata/C:/x")));
    }

    #[test]
    fn paths_cannot_escape_the_archive() {
        let archive = HostArchive::at("/tmp/zakuro-never-created");
        assert_eq!(archive.resolve("/../etc/passwd"), Err(errors::FS_INVALID_PATH));
    }
}
