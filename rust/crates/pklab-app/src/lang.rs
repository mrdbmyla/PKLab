use crate::log::Log;
use pklab_rom::i18n::Lang;
use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};

const KNOWN: [&str; 3] = ["fr", "en", "es"];

const OWN: [(&str, &str, &str); 36] = [
    ("Masquer PKLab", "Hide PKLab", "Ocultar PKLab"),
    ("Quitter PKLab", "Quit PKLab", "Salir de PKLab"),
    ("Fichier", "File", "Archivo"),
    ("Édition", "Edit", "Edición"),
    ("Annuler la saisie", "Undo", "Deshacer"),
    ("Rétablir", "Redo", "Rehacer"),
    ("Couper", "Cut", "Cortar"),
    ("Coller", "Paste", "Pegar"),
    ("Ouvrir", "Open", "Abrir"),
    (
        "Touches et écrans",
        "Controls and screens",
        "Controles y pantallas",
    ),
    (
        "État rapide incompatible ou non vérifié. Charge ta sauvegarde normale ou crée un nouvel état dans PKLab.",
        "This save state is incompatible or unverified. Load your normal save or create a new save state in PKLab.",
        "Estado rápido incompatible o no verificado. Carga tu partida normal o crea un nuevo estado en PKLab.",
    ),
    (
        "Aucun état rapide pour ce jeu. Crée-en un d'abord.",
        "No save state for this game yet. Create one first.",
        "Aún no hay un estado rápido para este juego. Crea uno primero.",
    ),
    (
        "Cet état rapide est plus ancien que ta sauvegarde modifiée dans PKLab. Crée un nouvel état.",
        "This save state is older than the save you edited in PKLab. Create a new save state.",
        "Este estado rápido es anterior a la partida que modificaste en PKLab. Crea un nuevo estado.",
    ),
    (
        "Aucun jeu en cours",
        "No game is running",
        "No hay ningún juego en marcha",
    ),
    (
        "Cette touche est déjà réservée par PKLab.",
        "PKLab already uses this key.",
        "PKLab ya usa esta tecla.",
    ),
    (
        "Ta sauvegarde a été modifiée hors de cette partie. L'autre version est gardée à côté :",
        "Your save was changed outside this game. The other version is kept next to it:",
        "Tu partida se modificó fuera de este juego. La otra versión se guarda al lado:",
    ),
    (
        "Ta sauvegarde n'a pas pu être écrite. Ne ferme pas la partie, PKLab réessaie :",
        "Your save could not be written. Do not close the game, PKLab is trying again:",
        "No se pudo escribir tu partida. No cierres el juego, PKLab lo intenta de nuevo:",
    ),
    (
        "Le jeu s'est arrêté. Ta dernière sauvegarde est gardée. Retourne à la bibliothèque pour le relancer.",
        "The game stopped. Your last save is kept. Go back to the library to start it again.",
        "El juego se detuvo. Tu última partida está guardada. Vuelve a la biblioteca para iniciarlo de nuevo.",
    ),
    (
        "Le jeu ne répond plus. Ta dernière sauvegarde est gardée. Retourne à la bibliothèque pour le relancer.",
        "The game stopped responding. Your last save is kept. Go back to the library to start it again.",
        "El juego ya no responde. Tu última partida está guardada. Vuelve a la biblioteca para iniciarlo de nuevo.",
    ),
    (
        "Ta sauvegarde n'a pas pu être écrite :",
        "Your save could not be written:",
        "No se pudo escribir tu partida:",
    ),
    (
        "Elle est gardée dans ce fichier :",
        "It is kept in this file:",
        "Se guarda en este archivo:",
    ),
    (
        "Quitte le ×4 avant de créer un état rapide.",
        "Leave ×4 before creating a quick state.",
        "Sal del ×4 antes de crear un estado rápido.",
    ),
    (
        "PKLab est déjà ouvert.",
        "PKLab is already open.",
        "PKLab ya está abierto.",
    ),
    (
        "Termine la chasse ×4 avant de lancer une autre partie coop",
        "Finish the ×4 hunt before starting another co-op game",
        "Termina la búsqueda ×4 antes de iniciar otra partida cooperativa",
    ),
    (
        "La console 3DS signale un problème :",
        "The 3DS console reports a problem:",
        "La consola 3DS informa de un problema:",
    ),
    (
        "Lance d'abord un jeu compatible dans PKLab",
        "Start a compatible game in PKLab first",
        "Primero inicia un juego compatible en PKLab",
    ),
    (
        "Termine la partie coop avant de lancer le ×4",
        "Finish the co-op game before starting ×4",
        "Termina la partida cooperativa antes de iniciar el ×4",
    ),
    (
        "Sauvegarde en jeu pour terminer l’échange avant de lancer le ×4",
        "Save in the game to finish the trade before starting ×4",
        "Guarda en el juego para terminar el intercambio antes de iniciar el ×4",
    ),
    (
        "dossier des états introuvable",
        "save state folder not found",
        "no se encuentra la carpeta de estados",
    ),
    (
        "Type de jeu inconnu",
        "Unknown game type",
        "Tipo de juego desconocido",
    ),
    (
        "La partie est fermée",
        "The game is closed",
        "El juego está cerrado",
    ),
    (
        "La console s'est arrêtée",
        "The console stopped",
        "La consola se detuvo",
    ),
    (
        "La sauvegarde n'a pas pu être reprise",
        "The save could not be loaded",
        "No se pudo recuperar la partida",
    ),
    (
        "Le jeu ne répond plus",
        "The game stopped responding",
        "El juego ya no responde",
    ),
    (
        "Partie inconnue",
        "Unknown game",
        "Partida desconocida",
    ),
    (
        "Cette partie est arrêtée",
        "This game has stopped",
        "Esta partida está detenida",
    ),
];

pub fn early(text: &'static str) -> &'static str {
    let own = OWN.iter().find(|(french, ..)| *french == text);
    own.map_or(text, |(_, english, _)| english)
}

struct State {
    code: &'static str,
    dict: Option<Lang>,
}

pub struct Speech {
    data: PathBuf,
    state: Mutex<State>,
}

impl Speech {
    pub fn new(data: PathBuf) -> Self {
        let state = State {
            code: "en",
            dict: None,
        };
        Self {
            data,
            state: Mutex::new(state),
        }
    }

    pub fn set(&self, code: &str) -> &'static str {
        let code = KNOWN
            .into_iter()
            .find(|known| *known == code)
            .unwrap_or("en");
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        if state.code != code {
            *state = State { code, dict: None };
        }
        code
    }

    pub fn dictionary(&self, log: &Log) -> Lang {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(dict) = &state.dict {
            return dict.clone();
        }
        let dict = Lang::load(&self.data, state.code).unwrap_or_else(|error| {
            log.ignored(&error);
            Lang::default()
        });
        state.dict = Some(dict.clone());
        dict
    }

    pub fn say(&self, text: &str, log: &Log) -> String {
        let code = {
            let state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
            state.code
        };
        let own = OWN.iter().find(|(french, ..)| *french == text);
        match (own, code) {
            (Some((_, english, _)), "en") => (*english).into(),
            (Some((.., spanish)), "es") => (*spanish).into(),
            _ => self.dictionary(log).lines(text),
        }
    }
}
