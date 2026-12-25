use crate::app::App;
use crate::dual::Screens;
use crate::{files, pads, py};
use pklab_play::{Button, Keymap, Model};
use serde_json::{json, Map, Value};
use std::path::PathBuf;

const FILE: &str = "reglages_jeu.json";
const UNBOUND: u16 = u16::MAX;
const F1: u16 = 0x70;
const ESCAPE: u16 = 0x1B;
const ALWAYS: &str = "Cette touche est déjà réservée par PKLab.";

pub const BUTTONS: [(&str, Button); 12] = [
    ("A", Button::A),
    ("B", Button::B),
    ("X", Button::X),
    ("Y", Button::Y),
    ("L", Button::L),
    ("R", Button::R),
    ("Start", Button::Start),
    ("Select", Button::Select),
    ("Left", Button::Left),
    ("Up", Button::Up),
    ("Right", Button::Right),
    ("Down", Button::Down),
];
const PAD: [&str; 12] = [
    "East",
    "South",
    "North",
    "West",
    "LeftTrigger",
    "RightTrigger",
    "Start",
    "Select",
    "DPadLeft",
    "DPadUp",
    "DPadRight",
    "DPadDown",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Prefs {
    pub ds: Keymap,
    pub gb: Keymap,
    pub pad: Vec<String>,
    pub screens: Screens,
    pub screens_3ds: Screens,
    own: Map<String, Value>,
}

const SWAP_CHOSEN: &str = "swapChosen";
pub const ON_3DS: &str = "screens3ds";

fn mgba_folder() -> PathBuf {
    let folder = if cfg!(windows) {
        std::env::var_os("APPDATA").map(|folder| PathBuf::from(folder).join("mGBA"))
    } else {
        let config = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from);
        config
            .or_else(|| Some(crate::paths::home().join(".config")))
            .map(|folder| folder.join("mgba"))
    };
    folder.unwrap_or_default()
}

fn melon_screens(settings: &str) -> Screens {
    let mut screens = Screens::default();
    let mut inside = false;
    for line in settings.lines().map(str::trim) {
        if line.starts_with('[') {
            inside = line == "[Instance0.Window0]";
        } else if let Some((name, value)) = line.split_once('=').filter(|_| inside) {
            set_screen(&mut screens, name.trim(), value.trim());
        }
    }
    screens.swapped = false;
    screens
}

fn set_screen(screens: &mut Screens, name: &str, value: &str) -> bool {
    let number = value.parse::<u16>().ok();
    let within = |known: &[u16]| {
        let number = number.filter(|number| known.contains(number));
        number.and_then(|number| u8::try_from(number).ok())
    };
    let set = |to: &mut u8, known: &[u16]| within(known).map(|value| *to = value).is_some();
    let switch = |to: &mut bool| value.parse().map(|value| *to = value).is_ok();
    match name {
        "ScreenLayout" if number == Some(3) => {
            screens.layout = 2;
            true
        }
        "ScreenLayout" => set(&mut screens.layout, &[0, 1, 2]),
        "ScreenRotation" => set(&mut screens.rotation, &[0, 1, 2, 3]),
        "ScreenSizing" => set(&mut screens.sizing, &[0, 1, 2, 4, 5]),
        "ScreenAspectTop" => set(&mut screens.top_aspect, &[0, 1, 2, 3, 4]),
        "ScreenAspectBot" => set(&mut screens.bottom_aspect, &[0, 1, 2, 3, 4]),
        "ScreenGap" => number.map(|gap| screens.gap = gap.min(500)).is_some(),
        "IntegerScaling" => switch(&mut screens.integer),
        "ScreenSwap" => switch(&mut screens.swapped),
        _ => false,
    }
}

fn screens_json(screens: &Screens) -> Value {
    json!({
        "ScreenLayout": screens.layout, "ScreenRotation": screens.rotation,
        "ScreenSizing": screens.sizing, "ScreenGap": screens.gap,
        "IntegerScaling": screens.integer, "ScreenSwap": screens.swapped,
        "ScreenAspectTop": screens.top_aspect, "ScreenAspectBot": screens.bottom_aspect,
    })
}

fn keys_json(keys: &Keymap, on_ds: bool) -> Value {
    let shown = BUTTONS
        .iter()
        .filter(|(_, button)| on_ds || !matches!(button, Button::X | Button::Y));
    let shown = shown.map(|(name, button)| {
        let code = keys.get(*button).filter(|code| *code != UNBOUND);
        ((*name).to_string(), json!(code))
    });
    Value::Object(shown.collect())
}

fn button(name: &str) -> Option<(usize, Button)> {
    let mut known = BUTTONS.iter().enumerate();
    known
        .find(|(_, (known, _))| *known == name)
        .map(|(at, (_, button))| (at, *button))
}

fn read_keys(keys: &mut Keymap, saved: &Value) {
    for (name, code) in saved.as_object().into_iter().flatten() {
        let code = match code {
            Value::Null => Some(UNBOUND),
            code => code.as_u64().and_then(|code| u16::try_from(code).ok()),
        };
        if let Some(((_, button), code)) = button(name).zip(code) {
            if keys.get(button).is_some() {
                keys.set(button, code);
            }
        }
    }
}

impl Prefs {
    pub fn load(app: &App) -> Self {
        let own = std::fs::read(app.paths.file(FILE)).ok();
        let own = own.and_then(|raw| serde_json::from_slice(&raw).ok());
        Self::build(app, own.unwrap_or_default())
    }

    fn build(app: &App, own: Map<String, Value>) -> Self {
        let melon = app.paths.file("melonds").join("melonDS.toml");
        let settings = std::fs::read_to_string(melon).unwrap_or_default();
        let mut ds = Keymap::melonds(&settings);
        let mut gb = Keymap::load_mgba(&mgba_folder().join("config.ini"));
        let mut screens = melon_screens(&settings);
        let mut pad: Vec<String> = PAD.map(String::from).to_vec();
        let saved = |name: &str| own.get(name).unwrap_or(&Value::Null);
        read_keys(&mut ds, saved("ds"));
        read_keys(&mut gb, saved("gb"));
        for (name, input) in saved("pad").as_object().into_iter().flatten() {
            let slot = button(name).and_then(|(at, _)| pad.get_mut(at));
            let input = input.as_str().filter(|input| pads::known(input));
            if let Some((slot, input)) = slot.zip(input) {
                *slot = input.into();
            }
        }
        for (name, value) in saved("screens").as_object().into_iter().flatten() {
            set_screen(&mut screens, name, &value.to_string());
        }
        screens.swapped = saved("screens").get(SWAP_CHOSEN) == Some(&json!(true));
        let mut screens_3ds = Screens::default();
        for (name, value) in saved(ON_3DS).as_object().into_iter().flatten() {
            set_screen(&mut screens_3ds, name, &value.to_string());
        }
        Self {
            ds,
            gb,
            pad,
            screens,
            screens_3ds,
            own,
        }
    }

    pub fn keymap(&self, model: Model) -> Keymap {
        match model {
            Model::NintendoDs => self.ds.clone(),
            Model::Nintendo3Ds => self.ds.clone().with_stick(),
            _ => self.gb.clone(),
        }
    }

    pub fn screens_of(&self, model: Option<Model>) -> Screens {
        match model {
            Some(Model::Nintendo3Ds) => self.screens_3ds,
            _ => self.screens,
        }
    }

    pub fn pad_masks(&self) -> Vec<(String, u32)> {
        let buttons = BUTTONS.iter().map(|(_, button)| button.mask());
        self.pad.iter().cloned().zip(buttons).collect()
    }

    fn pad_json(&self) -> Value {
        let names = BUTTONS.iter().map(|(name, _)| (*name).to_string());
        Value::Object(names.zip(self.pad.iter().map(|pad| json!(pad))).collect())
    }

    pub fn json(&self) -> Value {
        json!({
            "ds": keys_json(&self.ds, true), "gb": keys_json(&self.gb, false),
            "pad": self.pad_json(), "screens": screens_json(&self.screens),
            ON_3DS: screens_json(&self.screens_3ds),
        })
    }

    pub fn change(&mut self, app: &App, data: &Value) -> Result<(), String> {
        let refused = || "Réglage invalide".to_string();
        let text = |key: &str| py::field(data, key).as_str().unwrap_or_default();
        let part = text("part");
        let mut next = self.clone();
        match (text("action"), part) {
            ("reset", "ds" | "gb" | "pad" | "screens" | ON_3DS) => {
                let mut own = self.own.clone();
                own.remove(part);
                next = Self::build(app, own);
            }
            ("set", "ds" | "gb") => {
                let (_, button) = button(text("button")).ok_or_else(refused)?;
                let code = py::field(data, "code").as_u64();
                let code = code.and_then(|code| u16::try_from(code).ok());
                let code = code.filter(|code| (8..255).contains(code));
                let code = code.ok_or_else(refused)?;
                if matches!(code, F1 | ESCAPE) {
                    return Err(app.say(ALWAYS));
                }
                let on_ds = part == "ds";
                let keys = if on_ds { &mut next.ds } else { &mut next.gb };
                let before = keys.get(button).ok_or_else(refused)?;
                for (_, other) in BUTTONS.iter().filter(|(_, other)| *other != button) {
                    if keys.get(*other) == Some(code) {
                        keys.set(*other, before);
                    }
                }
                keys.set(button, code);
                let shown = keys_json(keys, on_ds);
                next.own.insert(part.into(), shown);
            }
            ("set", "pad") => {
                let (at, _) = button(text("button")).ok_or_else(refused)?;
                let input = text("input");
                if !pads::known(input) {
                    return Err(refused());
                }
                let before = next.pad.get(at).cloned().ok_or_else(refused)?;
                for (other, slot) in next.pad.iter_mut().enumerate() {
                    if other == at {
                        *slot = input.into();
                    } else if slot == input {
                        slot.clone_from(&before);
                    }
                }
                let shown = next.pad_json();
                next.own.insert(part.into(), shown);
            }
            ("set", "screens" | ON_3DS) => {
                let screens = if part == ON_3DS {
                    &mut next.screens_3ds
                } else {
                    &mut next.screens
                };
                let given = py::field(data, "screens");
                let given = given.as_object().ok_or_else(refused)?;
                for (name, value) in given {
                    if !set_screen(screens, name, &value.to_string()) {
                        return Err(refused());
                    }
                }
                let mut shown = screens_json(screens);
                if let Some(shown) = shown.as_object_mut() {
                    shown.insert(SWAP_CHOSEN.into(), json!(screens.swapped));
                }
                next.own.insert(part.into(), shown);
            }
            _ => return Err(refused()),
        }
        let text = serde_json::to_vec_pretty(&next.own).map_err(|error| error.to_string())?;
        files::write(&app.paths.file(FILE), &text).map_err(|error| error.to_string())?;
        *self = next;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn melonds_screens_are_read_in_their_window_only_and_never_upside_down() {
        let settings = "[Instance0.Window1]\nScreenLayout = 1\n[Instance0.Window0]\nScreenLayout = 3\nScreenGap = 9000\nScreenSwap = true\nScreenSizing = 3\nScreenRotation = 1\n[LAN]\nIntegerScaling = true\n";
        let found = melon_screens(settings);
        let wanted = Screens {
            layout: 2,
            rotation: 1,
            gap: 500,
            swapped: false,
            ..Screens::default()
        };
        assert_eq!(found, wanted);
    }
}
