use crate::app::App;
use crate::lang;
use crate::paths::{Paths, VERSION};
use crate::server;
use crate::window::Shell;
#[cfg(not(target_os = "macos"))]
use pklab_update::payload::packed_version;
use pklab_update::{guard, Host, Install, Mode, Source, System, Updater};
use std::net::TcpListener;
use std::sync::{Arc, OnceLock, Weak};
use std::time::Duration;

const PORT_WAIT: Duration = Duration::from_secs(15);
const LAST_CALL: Duration = Duration::from_secs(30);

#[derive(Default)]
pub struct Keeper {
    app: OnceLock<Weak<App>>,
    shell: Arc<Shell>,
}

impl Keeper {
    pub fn new(shell: &Arc<Shell>) -> Arc<Self> {
        Arc::new(Self {
            app: OnceLock::new(),
            shell: Arc::clone(shell),
        })
    }

    pub fn watch(&self, app: &Arc<App>) {
        let _ = self.app.set(Arc::downgrade(app));
    }

    fn app(&self) -> Option<Arc<App>> {
        self.app.get()?.upgrade()
    }
}

impl Host for Keeper {
    fn busy(&self) -> bool {
        self.app().is_some_and(|app| app.live.playing().is_some())
    }

    fn log(&self, text: &str) {
        if let Some(app) = self.app() {
            app.log.write(text);
        }
    }

    fn reload_page(&self) {
        self.shell.reload();
    }

    fn leave(&self) {
        self.shell.close();
        std::thread::sleep(LAST_CALL);
        if !self.busy() {
            std::process::exit(0);
        }
    }
}

#[cfg(any(test, target_os = "macos"))]
fn mac_install(paths: &Paths, exe: &std::path::Path) -> Install {
    let mut install = Install::mac(&paths.base, exe, VERSION);
    if paths.test_roms.is_some() {
        install.bundle = None;
    }
    install
}

fn install(paths: &Paths) -> Result<Install, String> {
    let exe = std::env::current_exe().map_err(|error| error.to_string())?;
    #[cfg(target_os = "macos")]
    return Ok(mac_install(paths, &exe));
    #[cfg(not(target_os = "macos"))]
    {
        let test = paths.test_roms.is_some();
        let image = std::env::var_os("APPIMAGE").filter(|_| !cfg!(windows));
        Ok(if let Some(image) = image {
            Install::appimage(&paths.base, image.as_ref(), VERSION)
        } else if cfg!(windows) && packed_version(&exe).is_some() {
            Install::windows(&paths.base, &exe, VERSION, test)
        } else {
            Install::new(&paths.base, &exe, VERSION)
        })
    }
}

fn source() -> Source {
    let mut source = Source::default();
    if let Some(site) = option_env!("PKLAB_ESSAI_MAJ") {
        source.api = format!("{site}/api");
        source.site = format!("{site}/site");
    }
    source
}

#[cfg(test)]
#[test]
fn test_launch_cannot_replace_the_host_bundle() {
    let root = tempfile::tempdir().unwrap();
    let bundle = root.path().join("PKLab.app");
    let exe = bundle.join("Contents/MacOS/PKLab");
    let mut paths = Paths::new(root.path(), root.path(), 8732, true).unwrap();
    assert!(mac_install(&paths, &exe).bundle.is_none());
    paths.test_roms = None;
    assert_eq!(mac_install(&paths, &exe).bundle, Some(bundle));
}

pub struct Ready {
    pub paths: Paths,
    pub listener: TcpListener,
    pub updater: Arc<Updater>,
}

pub fn prepare(args: &[String], keeper: Arc<Keeper>) -> Result<Option<Ready>, String> {
    let mode = Mode::read(args);
    if mode == Mode::Refused {
        return Ok(None);
    }
    let mut paths = Paths::from_environment().map_err(|error| error.to_string())?;
    let install = install(&paths)?;
    match mode {
        Mode::Guard { parent, version } => {
            if install.bundle.is_some() {
                install.run_bundle_guard(parent, &version, &mut System::default());
            } else {
                install.run_guard(parent, &version, &mut System::default());
            }
            return Ok(None);
        }
        Mode::Start { wait: Some(parent) } => guard::wait_pid(parent),
        _ => {}
    }
    let Some(listener) = server::claim(paths.port, PORT_WAIT) else {
        return Err(lang::early("PKLab est déjà ouvert.").into());
    };
    if install.frozen {
        let unpacked = install.unpack().map_err(|error| error.to_string())?;
        #[cfg(windows)]
        unpacked.load().map_err(|error| error.to_string())?;
        paths.settle_resources(&unpacked.resources());
    }
    let updater = Updater::open(install, source(), keeper);
    Ok(Some(Ready {
        paths,
        listener,
        updater,
    }))
}
