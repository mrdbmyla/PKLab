use crate::app::App;
use crate::crew::Deck;
use crate::http::{Call, Reply};
use crate::screens::Image;
use crate::trades::Booth;
use pklab_live::tracker::Tracker;
use pklab_play::Link;
use std::sync::Arc;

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

pub fn no_emulator(app: &App, launch: &Launch) -> Result<String, String> {
    if launch.engine == "azahar" && !app.paths.azahar().join(AZAHAR).is_file() {
        return Err("AZAHAR_MISSING".into());
    }
    Err("Exécutable introuvable dans l'appli".into())
}

pub trait Live: Send + Sync {
    fn start(&self, _app: &Arc<App>) {}

    fn sight(&self) -> Option<Image> {
        None
    }

    fn answer(&self, _app: &App, _call: &Call) -> Option<Reply> {
        None
    }

    fn playing(&self) -> Option<Playing> {
        None
    }

    fn run(&self) -> Option<String> {
        None
    }

    fn output(&self) -> Option<Arc<Vec<u8>>> {
        None
    }

    fn launch(&self, app: &App, launch: &Launch) -> Result<String, String> {
        no_emulator(app, launch)
    }

    fn in_game(&self) -> bool {
        false
    }

    fn deck(&self) -> Option<Arc<Deck>> {
        None
    }

    fn alone(&self) -> Option<Link> {
        None
    }

    fn booth(&self) -> Arc<Booth> {
        Arc::default()
    }

    fn journal(&self, _rom: &str, _work: &mut dyn FnMut(&mut Tracker)) -> bool {
        false
    }

    fn save_state(&self, _app: &App) -> Result<(), String> {
        Ok(())
    }

    fn load_state(&self, _app: &App) -> Result<(), String> {
        Ok(())
    }

    fn adjust_speed(&self, _app: &App, _up: bool) {}

    fn stop(&self, _app: &App) -> Option<String> {
        None
    }
}

pub struct NoGame;

impl Live for NoGame {}
