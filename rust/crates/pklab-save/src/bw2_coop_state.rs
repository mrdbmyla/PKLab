use crate::error::Result;
use crate::file::with_suffix;
use crate::melonds_states::{file_sha, forget, matches, metadata_path, seal};
use pklab_rom::bw2_coop_patch::{patched_state, prepare, upgraded_state, Prepared};
use serde_json::Value;
use std::fs::{self, File, FileTimes, Metadata, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

fn backup_path(state: &Path) -> PathBuf {
    with_suffix(state, ".avant_jit")
}

fn set_times(file: &File, stamp: &Metadata) -> io::Result<()> {
    let times = FileTimes::new()
        .set_accessed(stamp.accessed()?)
        .set_modified(stamp.modified()?);
    file.set_times(times)
}

fn write_temporary(path: &Path, data: &[u8], stamp: &Metadata) -> io::Result<()> {
    let mut output = File::create(path)?;
    output.write_all(data)?;
    output.sync_all()?;
    set_times(&output, stamp)
}

fn write_state(state: &Path, data: &[u8], stamp: &Metadata) -> io::Result<()> {
    let temporary = with_suffix(state, ".jit_tmp");
    let written =
        write_temporary(&temporary, data, stamp).and_then(|()| fs::rename(&temporary, state));
    if written.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    forget(state);
    written
}

fn keep(state: &Path, backup: &Path, stamp: &Metadata) -> io::Result<()> {
    fs::copy(state, backup)?;
    forget(backup);
    set_times(&OpenOptions::new().write(true).open(backup)?, stamp)
}

fn restore(state: &Path, backup: &Path) -> io::Result<()> {
    write_state(state, &fs::read(backup)?, &fs::metadata(backup)?)
}

fn replace_state(state: &Path, data: &[u8]) -> Result<()> {
    let stamp = fs::metadata(state)?;
    let backup = backup_path(state);
    keep(state, &backup, &stamp)?;
    write_state(state, data, &stamp)?;
    if let Err(error) = seal(state) {
        restore(state, &backup)?;
        return Err(error);
    }
    Ok(())
}

fn recover(state: &Path) -> Result<()> {
    let backup = backup_path(state);
    if !backup.is_file() || !state.is_file() || matches(Some(state)) {
        return Ok(());
    }
    let (now, old) = (fs::metadata(state)?, fs::metadata(&backup)?);
    if (now.len(), now.modified()?) != (old.len(), old.modified()?) {
        return Ok(());
    }
    let sealed = fs::read(metadata_path(state))?;
    let sealed = serde_json::from_slice::<Value>(&sealed).unwrap_or_default();
    if sealed.get("state").and_then(Value::as_str) == Some(&file_sha(&backup)?) {
        restore(state, &backup)?;
    }
    Ok(())
}

pub fn recover_state(state: Option<&Path>) {
    if let Some(state) = state.filter(|state| !state.as_os_str().is_empty()) {
        let _ = recover(state);
    }
}

fn upgrade(rom: &Path, state: &Path) -> Option<Vec<u8>> {
    if !matches(Some(state)) {
        return None;
    }
    upgraded_state(rom, state).ok().flatten()
}

#[doc(hidden)]
pub fn launch<T>(
    rom: &Path,
    bw2_coop: bool,
    state: Option<&Path>,
    jit: bool,
    prepare: impl FnOnce() -> Result<T>,
) -> Result<Option<T>> {
    let Some(state) = state.filter(|state| !state.as_os_str().is_empty()) else {
        return Ok((bw2_coop && jit).then(|| prepare().ok()).flatten());
    };
    if patched_state(rom, state)? {
        return prepare().map(Some);
    }
    if !bw2_coop || !jit {
        return Ok(None);
    }
    let ready = upgrade(rom, state).and_then(|data| Some((data, prepare().ok()?)));
    Ok(ready.and_then(|(data, ready)| replace_state(state, &data).ok().map(|()| ready)))
}

pub fn for_launch(
    rom: &Path,
    base: &Path,
    bw2_coop: bool,
    state: Option<&Path>,
    jit: bool,
) -> Result<Option<Prepared>> {
    launch(rom, bw2_coop, state, jit, || Ok(prepare(rom, base)?))
}
