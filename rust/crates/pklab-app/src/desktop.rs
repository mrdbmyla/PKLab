use std::io;
use std::path::PathBuf;

#[derive(Debug, Clone)]
pub struct Ask {
    pub folder: Option<PathBuf>,
    pub name: Option<String>,
    pub kinds: Vec<(String, Vec<String>)>,
}

pub trait Desktop: Send + Sync {
    fn has_window(&self) -> bool;
    fn open_file(&self, ask: Ask) -> Option<String>;
    fn save_file(&self, ask: Ask) -> Option<String>;
    fn notify(&self, title: &str, body: &str) -> bool;

    fn warn(&self, _text: &str) {}

    fn attract(&self) {}

    fn language_changed(&self) {}

    fn choose(&self, _text: &str) -> Option<bool> {
        Some(false)
    }

    fn reveal(&self, path: &str) -> io::Result<bool> {
        system::reveal(path)
    }

    fn open(&self, path: &str) -> io::Result<()> {
        system::open(path)
    }

    fn browse(&self, url: &str) {
        let _ = system::open(url);
    }

    fn trash(&self, paths: &[String]) -> bool {
        system::trash(paths)
    }

    fn emulators_running(&self) -> bool {
        system::emulators_running()
    }
}

#[cfg(any(test, windows))]
fn is_emulator(name: &str) -> bool {
    const KNOWN: [&str; 5] = [
        "melonds.exe",
        "mgba.exe",
        "azahar.exe",
        "retroarch.exe",
        "no$gba.exe",
    ];
    let name = name.to_lowercase();
    KNOWN.contains(&name.as_str()) || name.starts_with("desmume") && name.ends_with(".exe")
}

pub fn say(text: &str) {
    system::message(text);
}

#[cfg(any(test, target_os = "linux"))]
const FILE_URI_PATH: &percent_encoding::AsciiSet = &percent_encoding::CONTROLS
    .add(b' ')
    .add(b'"')
    .add(b'#')
    .add(b'%')
    .add(b'\'')
    .add(b'?')
    .add(b'\\');

#[cfg(any(test, target_os = "linux"))]
fn file_uri(path: &str) -> String {
    format!(
        "file://{}",
        percent_encoding::utf8_percent_encode(path, FILE_URI_PATH)
    )
}

#[cfg(test)]
mod uri_tests {
    use super::file_uri;

    #[test]
    fn file_manager_uri_escapes_uri_and_gdbus_string_delimiters() {
        assert_eq!(
            file_uri("/tmp/A #%?é'\\test"),
            "file:///tmp/A%20%23%25%3F%C3%A9%27%5Ctest"
        );
    }
}

#[cfg(windows)]
mod system {
    pub use crate::win::{message, open, trash};
    use std::io;
    use std::os::windows::process::CommandExt;

    pub fn reveal(path: &str) -> io::Result<bool> {
        let path = crate::py::absolute(path);
        std::process::Command::new("explorer")
            .raw_arg(format!("/select,\"{path}\""))
            .spawn()?;
        Ok(true)
    }

    pub fn emulators_running() -> bool {
        crate::win::programs().is_none_or(|names| names.iter().any(|name| super::is_emulator(name)))
    }
}

#[cfg(any(test, target_os = "macos"))]
fn mac_emulator(path: &str) -> bool {
    let name = path.trim().rsplit('/').next().unwrap_or_default();
    matches!(
        name.to_ascii_lowercase().as_str(),
        "mgba" | "mgba-qt" | "melonds" | "azahar" | "azahar-qt" | "retroarch" | "desmume"
    )
}

#[cfg(target_os = "macos")]
pub(crate) mod system {
    use std::io;
    use std::process::Command;

    pub fn message(text: &str) {
        rfd::MessageDialog::new()
            .set_title("PKLab")
            .set_description(text)
            .show();
    }

    pub fn notify(title: &str, body: &str) -> bool {
        Command::new("/usr/bin/osascript")
            .args([
                "-e",
                "on run argv",
                "-e",
                "display notification (item 2 of argv) with title (item 1 of argv)",
                "-e",
                "end run",
                "--",
                title,
                body,
            ])
            .status()
            .is_ok_and(|s| s.success())
    }

    pub fn open(target: &str) -> io::Result<()> {
        if Command::new("/usr/bin/open")
            .args(["--", target])
            .status()?
            .success()
        {
            Ok(())
        } else {
            Err(io::Error::other("open"))
        }
    }

    pub fn reveal(path: &str) -> io::Result<bool> {
        Ok(Command::new("/usr/bin/open")
            .args(["-R", "--", &crate::py::absolute(path)])
            .status()?
            .success())
    }

    pub fn trash(paths: &[String]) -> bool {
        use objc2_foundation::{NSFileManager, NSString, NSURL};
        let files = NSFileManager::defaultManager();
        !paths.is_empty()
            && paths
                .iter()
                .all(|path| std::path::Path::new(path).is_absolute())
            && paths.iter().all(|path| {
                let url = NSURL::fileURLWithPath(&NSString::from_str(path));
                files
                    .trashItemAtURL_resultingItemURL_error(&url, None)
                    .is_ok()
            })
    }

    pub fn emulators_running() -> bool {
        let Ok(ps) = Command::new("/bin/ps")
            .args(["-ax", "-o", "comm="])
            .output()
        else {
            return true;
        };
        !ps.status.success()
            || String::from_utf8_lossy(&ps.stdout)
                .lines()
                .any(super::mac_emulator)
    }
}

#[cfg(target_os = "linux")]
mod system {
    pub use crate::linux::message;
    use std::io;
    use std::path::{Path, PathBuf};
    use std::process::{Command, Stdio};

    const APPIMAGE: [&str; 6] = [
        "GDK_PIXBUF_MODULE_FILE",
        "GIO_MODULE_DIR",
        "GSETTINGS_SCHEMA_DIR",
        "GST_PLUGIN_SCANNER",
        "GST_PLUGIN_SYSTEM_PATH_1_0",
        "WEBKIT_DISABLE_DMABUF_RENDERER",
    ];

    fn quiet(program: &str) -> Command {
        let mut command = Command::new(program);
        if let Some(own) = std::env::var_os("APPDIR") {
            for name in APPIMAGE {
                command.env_remove(name);
            }
            let folders = std::env::var_os("XDG_DATA_DIRS").unwrap_or_default();
            let kept = std::env::split_paths(&folders).filter(|folder| !folder.starts_with(&own));
            if let Ok(folders) = std::env::join_paths(kept) {
                command.env("XDG_DATA_DIRS", folders);
            }
            command.current_dir("/");
        }
        command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        command
    }

    pub fn open(target: &str) -> io::Result<()> {
        quiet("xdg-open").arg(target).spawn().map(drop)
    }

    pub fn reveal(path: &str) -> io::Result<bool> {
        let path = crate::py::absolute(path);
        let uri = super::file_uri(&path);
        let shown = quiet("gdbus")
            .args([
                "call",
                "--session",
                "--dest",
                "org.freedesktop.FileManager1",
            ])
            .args(["--object-path", "/org/freedesktop/FileManager1"])
            .args(["--method", "org.freedesktop.FileManager1.ShowItems"])
            .arg(format!("['{uri}']"))
            .arg("")
            .status();
        if !shown.is_ok_and(|status| status.success()) {
            open(crate::py::folder(&path))?;
        }
        Ok(true)
    }

    fn bin_folder() -> Option<PathBuf> {
        let set = |key: &str| std::env::var_os(key).filter(|value| !value.is_empty());
        let data = set("XDG_DATA_HOME").map(PathBuf::from);
        let data = data.or_else(|| Some(Path::new(&set("HOME")?).join(".local/share")))?;
        Some(data.join("Trash"))
    }

    pub fn trash(paths: &[String]) -> bool {
        let done = quiet("gio").arg("trash").arg("--").args(paths).status();
        done.is_ok_and(|status| status.success())
            || bin_folder().is_some_and(|bin| crate::bin::put(&bin, paths).is_ok())
    }

    pub fn emulators_running() -> bool {
        const KNOWN: [&str; 10] = [
            "mgba-qt",
            "mgba",
            "melonds",
            "azahar",
            "azahar-qt",
            "retroarch",
            "desmume",
            "desmume-gtk",
            "desmume-cli",
            "azahar.appimage",
        ];
        let Ok(entries) = std::fs::read_dir("/proc") else {
            return true;
        };
        entries.flatten().any(|entry| {
            let name = std::fs::read_to_string(entry.path().join("comm")).unwrap_or_default();
            let exe = std::fs::read_link(entry.path().join("exe")).unwrap_or_default();
            let exe = exe
                .file_name()
                .map(|name| name.to_string_lossy().to_lowercase());
            let name = name.trim().to_lowercase();
            KNOWN
                .iter()
                .any(|known| *known == name || exe.as_deref() == Some(known))
                && Path::new("/proc").join(entry.file_name()).is_dir()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::is_emulator;

    #[test]
    fn mac_processes_match_executable_names_only() {
        assert!(super::mac_emulator(
            "/Applications/mGBA.app/Contents/MacOS/mGBA"
        ));
        assert!(super::mac_emulator("  melonDS"));
        assert!(!super::mac_emulator("/tmp/mGBA.app/Contents/MacOS/helper"));
        assert!(!super::mac_emulator("PKLab"));
    }

    #[test]
    fn every_emulator_is_known() {
        for name in [
            "melonDS.exe",
            "MGBA.EXE",
            "DeSmuME_0.9.13_x64.exe",
            "NO$GBA.EXE",
        ] {
            assert!(is_emulator(name), "{name}");
        }
        for name in ["PKLab.exe", "desmume", "melonds.exe.txt", ""] {
            assert!(!is_emulator(name), "{name}");
        }
    }
}

#[cfg(all(test, target_os = "macos"))]
mod mac_tests {
    #[test]
    fn a_deleted_file_waits_in_the_trash() {
        let folder = tempfile::tempdir().unwrap();
        let name = format!("pklab-essai-{}.sav", std::process::id());
        let path = folder.path().join(&name);
        std::fs::write(&path, b"essai").unwrap();
        assert!(!super::system::trash(&[]));
        assert!(!super::system::trash(std::slice::from_ref(&name)));
        assert!(super::system::trash(&[path.to_string_lossy().into_owned()]));
        assert!(!path.exists());
        let home = std::env::var_os("HOME").unwrap();
        let kept = std::path::Path::new(&home).join(".Trash").join(name);
        assert_eq!(std::fs::read(&kept).unwrap(), b"essai");
        std::fs::remove_file(kept).unwrap();
    }
}
