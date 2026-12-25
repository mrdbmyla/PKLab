use percent_encoding::{utf8_percent_encode, AsciiSet, NON_ALPHANUMERIC};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

const QUOTED: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'/')
    .remove(b'_')
    .remove(b'.')
    .remove(b'-')
    .remove(b'~');

fn is_taken(path: &Path) -> bool {
    path.symlink_metadata().is_ok()
}

fn carry(from: &Path, to: &Path) -> io::Result<()> {
    match fs::rename(from, to) {
        Err(error) if from.symlink_metadata()?.is_file() => {
            let copied = fs::copy(from, to).and_then(|_| fs::remove_file(from));
            if copied.is_err() && is_taken(from) {
                let _ = fs::remove_file(to);
            }
            copied.map_err(|_| error)
        }
        done => done,
    }
}

fn free_name(files: &Path, info: &Path, name: &str) -> (PathBuf, PathBuf) {
    let (stem, dot, end) = match name.rfind('.') {
        Some(at) if !name[..at].trim_matches('.').is_empty() => (&name[..at], ".", &name[at + 1..]),
        _ => (name, "", ""),
    };
    let mut tried = name.to_string();
    let mut number = 1;
    loop {
        let (file, note) = (files.join(&tried), info.join(format!("{tried}.trashinfo")));
        if !is_taken(&file) && !is_taken(&note) {
            return (file, note);
        }
        number += 1;
        tried = format!("{stem}.{number}{dot}{end}");
    }
}

pub fn put(bin: &Path, paths: &[String]) -> io::Result<()> {
    let (files, info) = (bin.join("files"), bin.join("info"));
    fs::create_dir_all(&files)?;
    fs::create_dir_all(&info)?;
    for path in paths {
        let path = PathBuf::from(crate::py::absolute(path));
        let Some(name) = path.file_name().filter(|_| is_taken(&path)) else {
            continue;
        };
        let (file, note) = free_name(&files, &info, &name.to_string_lossy());
        let full = path.to_string_lossy();
        let day = chrono::Local::now().format("%Y-%m-%dT%H:%M:%S");
        let text = format!(
            "[Trash Info]\nPath={}\nDeletionDate={day}\n",
            utf8_percent_encode(&full, QUOTED)
        );
        fs::File::create_new(&note)?.write_all(text.as_bytes())?;
        if let Err(error) = carry(&path, &file) {
            let _ = fs::remove_file(&note);
            return Err(error);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_go_to_the_bin_without_replacing_older_ones() -> io::Result<()> {
        let folder = tempfile::tempdir()?;
        let (bin, game) = (folder.path().join("Trash"), folder.path().join("a é.sav"));
        let paths = [game.to_string_lossy().into_owned(), "absent.sav".into()];
        for text in ["one", "two"] {
            fs::write(&game, text)?;
            put(&bin, &paths)?;
            assert!(!game.exists());
        }
        assert_eq!(fs::read(bin.join("files/a é.sav"))?, b"one");
        assert_eq!(fs::read(bin.join("files/a é.2.sav"))?, b"two");
        let note = fs::read_to_string(bin.join("info/a é.2.sav.trashinfo"))?;
        assert!(note.starts_with("[Trash Info]\nPath="));
        assert!(note.contains("a%20%C3%A9.sav\nDeletionDate="));
        assert_eq!(fs::read_dir(bin.join("info"))?.count(), 2);
        Ok(())
    }
}
