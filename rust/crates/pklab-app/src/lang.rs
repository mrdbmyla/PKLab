use crate::log::Log;
use pklab_rom::i18n::Lang;
use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};

const KNOWN: [&str; 3] = ["fr", "en", "es"];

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
        self.dictionary(log).lines(text)
    }
}
