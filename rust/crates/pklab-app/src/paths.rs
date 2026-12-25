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

fn exe_folder() -> PathBuf {
    let exe = std::env::current_exe().unwrap_or_default();
    exe.parent().map(Path::to_path_buf).unwrap_or_default()
}

fn data_root() -> PathBuf {
    if cfg!(windows) {
        variable("LOCALAPPDATA").unwrap_or_else(home)
    } else {
        variable("XDG_DATA_HOME").unwrap_or_else(|| home().join(".local").join("share"))
    }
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
        let res = variable("PKLAB_RES_DIR").unwrap_or_else(|| {
            let packed = exe.join("pklab_res");
            if packed.is_dir() {
                packed
            } else {
                exe.clone()
            }
        });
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
        ["Downloads", "Desktop", "Documents"]
            .map(|name| home.join(name))
            .to_vec()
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
