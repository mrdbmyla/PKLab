use crate::app::App;
use crate::http::{Call, Reply};

pub const AZAHAR: &str = if cfg!(windows) {
    "azahar.exe"
} else {
    "azahar.AppImage"
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Playing {
    pub engine: String,
    pub rom: String,
}

pub struct Launch<'a> {
    pub engine: &'a str,
    pub rom: &'a str,
    pub load_state: bool,
    pub coop_session: Option<&'a str>,
}

pub trait Live: Send + Sync {
    fn start(&self, _app: &App) {}

    fn answer(&self, _app: &App, _call: &Call) -> Option<Reply> {
        None
    }

    fn playing(&self) -> Option<Playing> {
        None
    }

    fn launch(&self, app: &App, launch: &Launch) -> Result<String, String> {
        if launch.engine == "azahar" && !app.paths.azahar().join(AZAHAR).is_file() {
            return Err("AZAHAR_MISSING".into());
        }
        Err("Exécutable introuvable dans l'appli".into())
    }

    fn may_close(&self, _app: &App) -> bool {
        true
    }

    fn stop(&self) {}
}

pub struct NoGame;

impl Live for NoGame {}
