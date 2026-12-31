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

#[cfg(any(test, target_os = "macos"))]
fn mac_volumes(mounts: &str) -> Vec<PathBuf> {
    mounts
        .lines()
        .filter_map(|line| {
            let (_, mounted) = line.split_once(" on ")?;
            let (folder, options) = mounted.strip_suffix(')')?.rsplit_once(" (")?;
            let has = |wanted| options.split(", ").any(|option| option == wanted);
            (folder.starts_with("/Volumes/") && has("local") && !has("nobrowse"))
                .then(|| PathBuf::from(folder))
        })
        .collect()
}

#[cfg(any(test, target_os = "macos"))]
pub(crate) fn cloud_folder(path: &Path, home: &Path) -> bool {
    ["Library/CloudStorage", "Library/Mobile Documents"]
        .iter()
        .any(|folder| path == home.join(folder))
}

#[cfg(target_os = "macos")]
pub fn drives() -> Vec<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let mut out: Vec<PathBuf> = home.into_iter().collect();
    let mounts = std::process::Command::new("/sbin/mount").output();
    if let Ok(mounts) = mounts {
        if mounts.status.success() {
            out.extend(mac_volumes(&String::from_utf8_lossy(&mounts.stdout)));
        }
    }
    out
}

#[cfg(not(any(windows, target_os = "macos")))]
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

#[cfg(test)]
mod tests {
    use super::{cloud_folder, mac_volumes};
    use std::path::{Path, PathBuf};

    #[test]
    fn only_local_visible_volumes_are_searched() {
        let mounts = concat!(
            "/dev/disk3s1s1 on / (apfs, sealed, local, read-only, journaled)\n",
            "devfs on /dev (devfs, local, nobrowse)\n",
            "/dev/disk3s5 on /System/Volumes/Data (apfs, local, journaled, nobrowse)\n",
            "/dev/disk4s1 on /Volumes/Clé (on the go) (exfat, local, nodev, nosuid, noowners)\n",
            "/dev/disk5s2 on /Volumes/Jeux (hfs, local, journaled)\n",
            "/dev/disk6s1 on /Volumes/Sauvegarde (apfs, local, journaled, nobrowse)\n",
            "//moi@nas/roms on /Volumes/roms (smbfs, nodev, nosuid, mounted by moi)\n",
            "nas:/srv on /Volumes/srv (nfs, nodev, nosuid)\n",
            "map auto_home on /System/Volumes/Data/home (autofs, automounted, nobrowse)\n",
            "ligne inattendue\n",
        );
        assert_eq!(
            mac_volumes(mounts),
            [
                PathBuf::from("/Volumes/Clé (on the go)"),
                PathBuf::from("/Volumes/Jeux"),
            ]
        );
        assert!(mac_volumes("").is_empty());
    }

    #[test]
    fn online_folders_of_the_mac_home_are_left_alone() {
        let home = Path::new("/Users/test");
        for folder in ["Library/CloudStorage", "Library/Mobile Documents"] {
            assert!(cloud_folder(&home.join(folder), home), "{folder}");
        }
        for folder in [
            "Library",
            "Library/Application Support",
            "Documents/CloudStorage",
        ] {
            assert!(!cloud_folder(&home.join(folder), home), "{folder}");
        }
    }
}
