use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub type Probe = dyn Fn(&'static str, &Path) -> io::Result<()> + Send + Sync;

#[derive(Clone, Default)]
pub struct Disk {
    probe: Option<Arc<Probe>>,
}

pub fn denied(error: &io::Error) -> bool {
    error.kind() == io::ErrorKind::PermissionDenied
        || cfg!(windows)
            && matches!(
                error.raw_os_error(),
                Some(5 | 16 | 19..=36 | 65 | 82 | 83 | 108 | 158 | 167)
            )
}

pub fn suffixed(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}

pub fn inside(root: &Path, rel: &str) -> PathBuf {
    rel.split('/').fold(root.to_path_buf(), |path, part| {
        if part.is_empty() {
            path
        } else {
            path.join(part)
        }
    })
}

pub fn files(root: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut folders = vec![root.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
            match entry.file_type() {
                Ok(kind) if kind.is_dir() => folders.push(entry.path()),
                Ok(kind) if kind.is_symlink() && entry.path().is_dir() => {}
                _ => found.push(entry.path()),
            }
        }
    }
    found
}

impl Disk {
    pub fn watched(probe: Arc<Probe>) -> Self {
        Self { probe: Some(probe) }
    }

    fn step(&self, name: &'static str, path: &Path) -> io::Result<()> {
        self.probe
            .as_ref()
            .map_or(Ok(()), |probe| probe(name, path))
    }

    pub fn create(&self, path: &Path) -> io::Result<File> {
        self.step("create", path)?;
        File::create(path)
    }

    pub fn append(&self, file: &mut File, path: &Path, data: &[u8]) -> io::Result<()> {
        let (first, second) = data.split_at(data.len() / 2);
        file.write_all(first)?;
        self.step("write", path)?;
        file.write_all(second)
    }

    pub fn sync(&self, file: &File, path: &Path) -> io::Result<()> {
        self.step("sync", path)?;
        file.sync_all()
    }

    pub fn write(&self, path: &Path, data: &[u8]) -> io::Result<()> {
        let mut file = self.create(path)?;
        self.append(&mut file, path, data)?;
        self.sync(&file, path)
    }

    pub fn replace_with(&self, path: &Path, data: &[u8]) -> io::Result<()> {
        let temporary = suffixed(path, ".tmp");
        self.write(&temporary, data)?;
        self.rename(&temporary, path)
    }

    pub fn folder(&self, path: &Path) -> io::Result<()> {
        if path.is_dir() {
            return Ok(());
        }
        self.step("mkdir", path)?;
        fs::create_dir_all(path)
    }

    pub fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        self.step("rename", to)?;
        fs::rename(from, to)
    }

    pub fn place(&self, from: &Path, to: &Path) -> io::Result<()> {
        if let Some(folder) = to.parent() {
            self.folder(folder)?;
        }
        self.rename(from, to)
    }

    pub fn link(&self, from: &Path, to: &Path) -> io::Result<()> {
        self.step("link", to)?;
        fs::hard_link(from, to)
    }

    pub fn remove(&self, path: &Path) -> io::Result<()> {
        self.step("remove", path)?;
        fs::remove_file(path)
    }

    pub fn forget(&self, path: &Path) -> io::Result<()> {
        match self.remove(path) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            other => other,
        }
    }

    pub fn remove_folder(&self, path: &Path) -> io::Result<()> {
        self.step("rmdir", path)?;
        fs::remove_dir(path)
    }

    pub fn remove_tree(&self, path: &Path) -> io::Result<()> {
        let mut result = Ok(());
        for file in files(path) {
            result = result.and(self.remove(&file));
        }
        result?;
        self.step("rmdir", path)?;
        fs::remove_dir_all(path)
    }
}
