use std::path::{Path, PathBuf};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const DEFAULT_PORT: u16 = 8731;
pub const TEST_PORTS: [u16; 3] = [8732, 8733, 8734];

#[derive(Debug, Clone)]
pub struct Paths {
    pub base: PathBuf,
    pub res: PathBuf,
    pub port: u16,
    pub test_roms: Option<PathBuf>,
}

fn slashed(path: &Path) -> PathBuf {
    if cfg!(windows) {
        PathBuf::from(path.to_string_lossy().replace('\\', "/"))
    } else {
        path.to_path_buf()
    }
}

fn variable(name: &str) -> Option<PathBuf> {
    std::env::var_os(name)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

pub fn home() -> PathBuf {
    std::env::home_dir().unwrap_or_default()
}

fn default_user_dirs(home: &Path) -> [PathBuf; 3] {
    ["Downloads", "Desktop", "Documents"].map(|name| home.join(name))
}

#[cfg(any(test, target_os = "macos"))]
fn mac_data_root(home: &Path) -> PathBuf {
    home.join("Library").join("Application Support")
}

fn bundle_resources(exe: &Path) -> Option<PathBuf> {
    exe.ends_with("Contents/MacOS")
        .then(|| exe.parent().map(|dir| dir.join("Resources")))?
}

fn resource_dir(exe: &Path, mac: bool) -> PathBuf {
    let packed = exe.join("pklab_res");
    if packed.is_dir() {
        return packed;
    }
    if mac {
        if let Some(res) = bundle_resources(exe).filter(|dir| dir.join("pklab.html").is_file()) {
            return res;
        }
    }
    exe.to_owned()
}

#[cfg(not(windows))]
fn user_dir(line: &str, home: &Path) -> Option<PathBuf> {
    let (_, value) = line.split_once('=')?;
    let value = value
        .trim()
        .strip_prefix('"')?
        .strip_suffix('"')?
        .replace("\\\"", "\"")
        .replace("\\\\", "\\");
    let home = home.to_string_lossy();
    let value = value.replace("${HOME}", &home).replace("$HOME", &home);
    if value.contains('$') {
        return None;
    }
    let path = PathBuf::from(value);
    path.is_absolute().then_some(path)
}

#[cfg(not(windows))]
fn user_dirs(text: &str, home: &Path) -> [PathBuf; 3] {
    let mut folders = default_user_dirs(home);
    let names = ["XDG_DOWNLOAD_DIR", "XDG_DESKTOP_DIR", "XDG_DOCUMENTS_DIR"];
    for (name, folder) in names.into_iter().zip(folders.iter_mut()) {
        if let Some(path) = text
            .lines()
            .filter(|line| {
                line.split_once('=')
                    .is_some_and(|(key, _)| key.trim() == name)
            })
            .find_map(|line| user_dir(line, home))
        {
            *folder = path;
        }
    }
    folders
}

#[cfg(all(test, not(windows)))]
mod tests {
    use super::{user_dir, user_dirs};
    use std::path::{Path, PathBuf};

    #[test]
    fn linux_user_directories_follow_the_desktop_configuration() {
        let home = Path::new("/home/test");
        let text = concat!(
            "XDG_DOWNLOAD_DIR=\"$HOME/Téléchargements\"\n",
            "XDG_DESKTOP_DIR=\"${HOME}/Bureau\"\n",
            "XDG_DOCUMENTS_DIR=\"$HOME/Documents\"\n",
        );
        assert_eq!(
            user_dirs(text, home),
            [
                PathBuf::from("/home/test/Téléchargements"),
                PathBuf::from("/home/test/Bureau"),
                PathBuf::from("/home/test/Documents"),
            ]
        );
    }

    #[test]
    fn invalid_or_missing_desktop_directories_keep_english_fallbacks() {
        let home = Path::new("/home/test");
        let text = "XDG_DOWNLOAD_DIR=\"relative\"\nXDG_DESKTOP_DIR=\"/home/test/Desktop\"\n";
        assert_eq!(
            user_dirs(text, home),
            [
                PathBuf::from("/home/test/Downloads"),
                PathBuf::from("/home/test/Desktop"),
                PathBuf::from("/home/test/Documents"),
            ]
        );
        assert_eq!(user_dir("XDG_DESKTOP_DIR=\"$OTHER/Bureau\"", home), None);
    }
}

fn exe_folder() -> PathBuf {
    let exe = std::env::current_exe().unwrap_or_default();
    exe.parent().map(Path::to_path_buf).unwrap_or_default()
}

#[cfg(windows)]
fn data_root() -> PathBuf {
    variable("LOCALAPPDATA").unwrap_or_else(home)
}

#[cfg(target_os = "linux")]
fn data_root() -> PathBuf {
    variable("XDG_DATA_HOME").unwrap_or_else(|| home().join(".local").join("share"))
}

#[cfg(target_os = "macos")]
fn data_root() -> PathBuf {
    variable("XDG_DATA_HOME").unwrap_or_else(|| mac_data_root(&home()))
}

impl Paths {
    pub fn new(base: &Path, res: &Path, port: u16, test: bool) -> std::io::Result<Self> {
        let base = slashed(base);
        std::fs::create_dir_all(&base)?;
        let test_roms = test.then(|| base.join("roms"));
        if let Some(roms) = &test_roms {
            std::fs::create_dir_all(roms)?;
        }
        Ok(Self {
            base,
            res: slashed(res),
            port,
            test_roms,
        })
    }

    pub fn from_environment() -> std::io::Result<Self> {
        let port = std::env::var("PKLAB_PORT").unwrap_or_default();
        let port = if port.is_empty() {
            DEFAULT_PORT
        } else {
            port.trim()
                .parse()
                .map_err(|_| std::io::Error::other("PKLAB_PORT invalide"))?
        };
        let exe = exe_folder();
        let res = variable("PKLAB_RES_DIR")
            .unwrap_or_else(|| resource_dir(&exe, cfg!(target_os = "macos")));
        let test = variable("PKLAB_TEST_DATA_DIR").filter(|_| TEST_PORTS.contains(&port));
        if let Some(base) = &test {
            return Self::new(base, &res, port, true);
        }
        if exe.join("pklab.html").is_file() {
            return Self::new(&exe, &res, port, false);
        }
        Self::new(&data_root().join("PKLab"), &res, port, false)
            .or_else(|_| Self::new(&exe, &res, port, false))
    }

    pub fn settle_resources(&mut self, res: &Path) {
        if variable("PKLAB_RES_DIR").is_none() {
            self.res = slashed(res);
        }
    }

    pub fn resource(&self, name: &str) -> PathBuf {
        let own = self.base.join(name);
        if own.exists() {
            own
        } else {
            self.res.join(name)
        }
    }

    pub fn file(&self, name: &str) -> PathBuf {
        self.base.join(name)
    }

    pub fn azahar(&self) -> PathBuf {
        self.base.join("azahar")
    }

    pub fn rom_folders(&self) -> Vec<PathBuf> {
        if let Some(roms) = &self.test_roms {
            return vec![roms.clone()];
        }
        let home = home();
        #[cfg(any(windows, target_os = "macos"))]
        return default_user_dirs(&home).into();
        #[cfg(target_os = "linux")]
        {
            let config = variable("XDG_CONFIG_HOME")
                .filter(|path| path.is_absolute())
                .unwrap_or_else(|| home.join(".config"));
            let text = std::fs::read_to_string(config.join("user-dirs.dirs")).unwrap_or_default();
            user_dirs(&text, &home).into()
        }
    }

    pub fn in_test_library(&self, path: &str) -> bool {
        let Some(roms) = &self.test_roms else {
            return true;
        };
        let key = |path: &str| pklab_live::paths::normal_case(&crate::py::real(path));
        let (folder, target) = (key(&crate::py::text(roms)), key(path));
        Path::new(&target).starts_with(&folder)
    }
}

#[cfg(test)]
mod mac_data_path_tests {
    use super::{bundle_resources, mac_data_root, resource_dir};
    use std::path::{Path, PathBuf};

    #[test]
    fn packed_resources_win_over_a_complete_bundle() {
        let temp = tempfile::tempdir().unwrap();
        let contents = temp.path().join("PKLab.app/Contents");
        let exe = contents.join("MacOS");
        let resources = contents.join("Resources");
        std::fs::create_dir_all(&resources).unwrap();
        assert_eq!(resource_dir(&exe, true), exe);
        std::fs::write(resources.join("pklab.html"), "page").unwrap();
        assert_eq!(resource_dir(&exe, true), resources);
        assert_eq!(resource_dir(&exe, false), exe);
        let packed = exe.join("pklab_res");
        std::fs::create_dir_all(&packed).unwrap();
        assert_eq!(resource_dir(&exe, true), packed);
    }

    #[test]
    fn only_a_bundle_uses_contents_resources() {
        assert_eq!(
            bundle_resources(Path::new("PKLab.app/Contents/MacOS")),
            Some(PathBuf::from("PKLab.app/Contents/Resources"))
        );
        assert_eq!(bundle_resources(Path::new("target/debug")), None);
    }

    #[test]
    fn macos_data_lives_in_user_application_support() {
        assert_eq!(
            mac_data_root(Path::new("home")),
            PathBuf::from("home/Library/Application Support")
        );
    }
}
