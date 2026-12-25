use pklab_play::hunt::{ctr, Seen};
use pklab_play::{Game, Hunt, Link};
use pklab_rom::rom_finder::identify_file;
use serde_json::{json, Value};
use std::path::Path;

pub const NO_GAME: &str = "Lance d'abord un jeu compatible dans PKLab";
pub const NO_HUNT: &str = "Mode shiny ×4 inactif";
pub const COOP_FIRST: &str = "Termine la partie coop avant de lancer le ×4";
pub const TRADE_FIRST: &str = "Sauvegarde en jeu pour terminer l’échange avant de lancer le ×4";
pub const NO_STATE: &str = "Quitte le ×4 avant de créer un état rapide.";
const GB_GAMES: [&str; 8] = [
    "EMERALD",
    "FIRERED",
    "LEAFGREEN",
    "RUBY",
    "SAPPHIRE",
    "GOLD",
    "SILVER",
    "CRYSTAL",
];

pub enum Seat {
    One(Game),
    Four(Hunt),
    Empty,
}

impl Seat {
    pub fn take(&mut self) -> Self {
        std::mem::replace(self, Self::Empty)
    }

    pub fn hunt(&self) -> Option<&Hunt> {
        match self {
            Self::Four(hunt) => Some(hunt),
            _ => None,
        }
    }

    pub fn links(&self) -> Vec<Link> {
        match self {
            Self::One(game) => vec![game.link().clone()],
            Self::Four(hunt) => hunt.links().to_vec(),
            Self::Empty => vec![],
        }
    }

    pub fn alone(self) -> Option<Game> {
        match self {
            Self::One(game) => Some(game),
            Self::Four(hunt) => hunt.quit(),
            Self::Empty => None,
        }
    }
}

pub fn supported(engine: &str, rom: &str) -> bool {
    match engine {
        "melonds" => true,
        "mgba" => identify_file(Path::new(rom)).is_some_and(|(_, game)| GB_GAMES.contains(&game)),
        "azahar" => identify_file(Path::new(rom)).is_some_and(|(_, game)| ctr::supported(game)),
        _ => false,
    }
}

fn mon(seen: &Seen) -> Value {
    json!({"species": seen.species, "name": seen.name, "level": seen.level,
           "shiny": seen.shiny, "pid": seen.id})
}

pub struct Around {
    pub kept: Option<usize>,
    pub speed: u32,
    pub available: bool,
    pub quick_state: bool,
    pub online: bool,
}

pub fn status(hunt: Option<&Hunt>, around: &Around) -> Value {
    let status = hunt.map(Hunt::status);
    let slots = status.iter().flat_map(|status| &status.board.slots);
    let slots = slots.map(|slot| {
        json!({"ready": slot.ready, "dead": slot.dead, "shiny": slot.shiny, "shinyAt": slot.shiny_at,
               "show": slot.show.iter().map(mon).collect::<Vec<_>>()})
    });
    json!({
        "active": status.is_some(),
        "found": status.as_ref().and_then(|status| status.board.found),
        "loading": status.as_ref().is_some_and(|status| status.loading),
        "kept": around.kept,
        "slots": slots.collect::<Vec<_>>(),
        "timing": {"last": 0.0, "max": 0.0, "n": 0},
        "online": around.online,
        "speed": around.speed,
        "available": around.available,
        "quickState": around.quick_state,
    })
}
