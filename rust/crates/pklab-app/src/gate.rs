use crate::app::App;
use crate::play::FOREIGN_STATE;
use crate::trades;
use pklab_play::Link;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Moment {
    Launch,
    Playing,
    Hunt,
}

#[derive(Debug, Clone, Copy)]
pub struct Loading<'a> {
    pub run: &'a str,
    pub moment: Moment,
    pub engine: &'a str,
    pub rom: &'a str,
    pub save: &'a Path,
    pub state: &'a Path,
    pub data: &'a [u8],
}

pub type Rule = Box<dyn Fn(&App, &Loading) -> Result<(), String> + Send + Sync>;

pub fn open() -> Rule {
    Box::new(|_, _| Ok(()))
}

pub fn settled() -> Rule {
    Box::new(|app, loading| {
        if trades::waiting(app, loading.save) {
            return Err(app.say(trades::SAVE_FIRST));
        }
        Ok(())
    })
}

pub fn new_run() -> Result<String, String> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).map_err(|error| error.to_string())?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

pub fn allowed(app: &App, rule: &Rule, loading: &Loading) -> Result<(), String> {
    rule(app, loading).inspect_err(|error| {
        app.log
            .write(&format!("[Partie] état non autorisé : {error}"));
    })
}

pub fn load(app: &App, rule: &Rule, link: &Link, loading: &Loading) -> Result<(), String> {
    allowed(app, rule, loading)?;
    link.load_state(loading.data.to_vec()).map_err(|error| {
        app.log.write(&format!("[Partie] état refusé : {error}"));
        app.say(FOREIGN_STATE)
    })
}
