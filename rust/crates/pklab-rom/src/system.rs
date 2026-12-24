use crate::error::{Res, RomError};
use std::path::{Path, PathBuf};

const MARGIN: u64 = 64 << 20;

#[cfg(windows)]
pub fn free_space(folder: &Path) -> Res<u64> {
    let mut free = 0;
    let folder = folder.to_string_lossy();
    winsafe::GetDiskFreeSpaceEx(Some(&folder), None, None, Some(&mut free))
        .map_err(|e| std::io::Error::from_raw_os_error(e.raw() as i32))?;
    Ok(free)
}

#[cfg(not(windows))]
pub fn free_space(folder: &Path) -> Res<u64> {
    let info = rustix::fs::statvfs(folder).map_err(std::io::Error::from)?;
    Ok(info.f_bavail.saturating_mul(info.f_frsize))
}

#[cfg(windows)]
pub fn drives() -> Vec<PathBuf> {
    use winsafe::co::DRIVE;
    let mask = winsafe::GetLogicalDrives();
    (b'A'..=b'Z')
        .enumerate()
        .filter(|(bit, _)| mask >> bit & 1 != 0)
        .map(|(_, letter)| format!("{}:\\", char::from(letter)))
        .filter(|root| {
            matches!(
                winsafe::GetDriveType(Some(root)),
                DRIVE::REMOVABLE | DRIVE::FIXED
            )
        })
        .map(PathBuf::from)
        .collect()
}

#[cfg(not(windows))]
pub fn drives() -> Vec<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let mut out: Vec<PathBuf> = home.into_iter().collect();
    let media = ["/media", "/run/media"].map(PathBuf::from);
    out.extend(media.into_iter().filter(|d| d.is_dir()));
    if Path::new("/mnt").is_dir() && !Path::new("/mnt/wslg").is_dir() {
        out.push("/mnt".into());
    }
    out
}

pub fn no_room(size: u64) -> RomError {
    let need = size.saturating_add(MARGIN) >> 30;
    RomError::Refused(format!("Pas assez d'espace disque ({need} Go nécessaires)"))
}

pub fn require_room(free: u64, size: u64) -> Res<()> {
    if free < size.saturating_add(MARGIN) {
        return Err(no_room(size));
    }
    Ok(())
}
