use std::fs::{self, File};
use std::io::{self, Write};
use std::path::Path;

fn staged(target: &Path, fill: impl FnOnce(&mut File) -> io::Result<()>) -> io::Result<()> {
    let folder = target.parent().filter(|path| !path.as_os_str().is_empty());
    let mut near = tempfile::Builder::new()
        .prefix(".pklab-")
        .suffix(".tmp")
        .tempfile_in(folder.unwrap_or(Path::new(".")))?;
    fill(near.as_file_mut())?;
    near.as_file().sync_all()?;
    near.persist(target).map_err(|error| error.error)?;
    Ok(())
}

pub fn write(target: &Path, data: &[u8]) -> io::Result<()> {
    staged(target, |file| file.write_all(data))
}

pub fn copy(source: &Path, target: &Path) -> io::Result<()> {
    let modified = fs::metadata(source)?.modified()?;
    staged(target, |file| {
        io::copy(&mut File::open(source)?, file)?;
        file.set_modified(modified)
    })
}

pub fn copy_folder(source: &Path, target: &Path) -> io::Result<()> {
    fs::create_dir_all(target)?;
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let to = target.join(entry.file_name());
        if fs::metadata(entry.path())?.is_dir() {
            copy_folder(&entry.path(), &to)?;
        } else {
            copy(&entry.path(), &to)?;
        }
    }
    Ok(())
}

pub fn exists(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_write_keeps_the_old_file() {
        let folder = tempfile::tempdir().expect("dossier");
        let target = folder.path().join("a.json");
        write(&target, b"avant").expect("écriture");
        let failed = staged(&target, |file| {
            file.write_all(b"moit")?;
            Err(io::Error::other("coupure"))
        });
        assert!(failed.is_err());
        assert_eq!(fs::read(&target).expect("lecture"), b"avant");
        assert_eq!(fs::read_dir(folder.path()).expect("liste").count(), 1);
    }
}
