use crate::app::App;
use crate::dual::Screens;
use crate::stage::Wanted;
use crate::{files, pads, py};
use pklab_play::{Button, Keymap, Model};
use serde_json::{json, Map, Value};
use std::path::PathBuf;

const FILE: &str = "reglages_jeu.json";
const UNBOUND: u16 = u16::MAX;
const F1: u16 = 0x70;
const ESCAPE: u16 = 0x1B;
const ALWAYS: &str = "Cette touche est déjà réservée par PKLab.";
pub const ACTIONS: [(&str, Wanted); 4] = [
    ("speedUp", Wanted::SpeedUp),
    ("speedDown", Wanted::SpeedDown),
    ("save", Wanted::SaveState),
    ("load", Wanted::LoadState),
];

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
const CIRCLE: [(&str, Button); 4] = [
    ("CircleLeft", Button::Left),
    ("CircleUp", Button::Up),
    ("CircleRight", Button::Right),
    ("CircleDown", Button::Down),
];
const PAD: [&str; 16] = [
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
    "StickLeft",
    "StickUp",
    "StickRight",
    "StickDown",
];

#[derive(Debug, Clone, PartialEq, Eq)]
struct Layout([Vec<String>; 16]);

fn commands() -> impl Iterator<Item = (&'static str, Button)> {
    BUTTONS.into_iter().chain(CIRCLE)
}

impl Layout {
    fn read(saved: &Value, ctr: bool) -> Self {
        let mut layout = Self(std::array::from_fn(|_| Vec::new()));
        for (i, ((name, _), default)) in commands().zip(PAD).enumerate() {
            let values = match saved.get(name) {
                Some(Value::Null) => continue,
                Some(Value::Array(values)) => values
                    .iter()
                    .filter_map(Value::as_str)
                    .filter(|s| pads::known(s))
                    .take(2)
                    .collect(),
                Some(Value::String(s)) if pads::known(s) => vec![s.as_str()],
                _ => vec![default],
            };
            for value in values {
                if !layout.0.iter().flatten().any(|other| other == value) {
                    let at = if !ctr && i >= 12 { i - 4 } else { i };
                    if let Some(slot) = layout.0.get_mut(at).filter(|v| v.len() < 2) {
                        slot.push(value.into());
                    }
                }
            }
        }
        layout
    }

    fn json(&self) -> Value {
        Value::Object(
            commands()
                .zip(&self.0)
                .map(|((name, _), inputs)| {
                    let value = match inputs.as_slice() {
                        [] => Value::Null,
                        [one] => json!(one),
                        _ => json!(inputs),
                    };
                    (name.into(), value)
                })
                .collect(),
        )
    }

    fn movement(&mut self, mode: &str, ctr: bool) {
        for slot in &mut self.0[..8] {
            slot.retain(|s| !PAD[8..].contains(&s.as_str()));
        }
        let (buttons, circles) = self.0.split_at_mut(12);
        for ((direction, circle), (cross, stick)) in buttons
            .iter_mut()
            .skip(8)
            .zip(circles)
            .zip(PAD[8..12].iter().copied().zip(PAD[12..].iter().copied()))
        {
            direction.clear();
            circle.clear();
            if ctr && mode != "both" {
                direction.push(if mode == "cross" { stick } else { cross }.into());
            }
            let target = if ctr { circle } else { direction };
            if mode != "cross" {
                target.push(stick.into());
            }
            if mode != "stick" {
                target.push(cross.into());
            }
        }
    }

    fn assign(&mut self, at: usize, index: usize, input: Option<&str>) -> Option<()> {
        let slot = self.0.get(at)?;
        if index > slot.len() || index >= 2 {
            return None;
        }
        let Some(input) = input else {
            slot.get(index)?;
            self.0.get_mut(at)?.remove(index);
            return Some(());
        };
        let previous = slot.get(index).cloned();
        for (i, other) in self.0.iter_mut().enumerate() {
            if let Some(j) = other.iter().position(|name| name == input) {
                if let Some(old) = previous {
                    *other.get_mut(j)? = old;
                } else if i == at {
                    return None;
                } else {
                    other.remove(j);
                }
                break;
            }
        }
        let target = self.0.get_mut(at)?;
        if index == target.len() {
            target.push(input.into());
        } else {
            *target.get_mut(index)? = input.into();
        }
        Some(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Prefs {
    pub ds: Keymap,
    pub gb: Keymap,
    ctr: Keymap,
    pad: Layout,
    pad_3ds: Layout,
    pub shortcuts: Vec<Shortcut>,
    pub screens: Screens,
    pub screens_3ds: Screens,
    own: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Shortcut {
    pub key: Option<u16>,
    pub pad: Option<String>,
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

fn ctr_json(keys: &Keymap) -> Value {
    let mut out = keys_json(keys, true);
    if let Some(map) = out.as_object_mut() {
        for (name, button) in CIRCLE {
            let dir = name.trim_start_matches("Circle");
            let old = map.insert(
                dir.into(),
                json!(keys.cross(button).filter(|code| *code != UNBOUND)),
            );
            map.insert(name.into(), old.unwrap_or_default());
        }
    }
    out
}

fn ctr_keys(ds: &Keymap, saved: &Value) -> Keymap {
    let mut keys = ds.clone().with_stick();
    for (name, b) in CIRCLE {
        if keys
            .cross(b)
            .is_some_and(|code| BUTTONS.iter().any(|(_, k)| keys.get(*k) == Some(code)))
        {
            keys.set_cross(b, UNBOUND);
        }
        if let Some(code) = saved
            .get(name.trim_start_matches("Circle"))
            .and_then(key_code)
        {
            keys.set_cross(b, code);
        }
    }
    for (name, b) in commands() {
        if b.stick() == 0 || name.starts_with("Circle") {
            if let Some(code) = saved.get(name).and_then(key_code) {
                keys.set(b, code);
            }
        }
    }
    keys
}

fn key_code(value: &Value) -> Option<u16> {
    if value.is_null() {
        return Some(UNBOUND);
    }
    u16::try_from(value.as_u64()?)
        .ok()
        .filter(|v| (8..255).contains(v))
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

fn read_shortcuts(saved: &Value) -> Vec<Shortcut> {
    ACTIONS
        .iter()
        .map(|(name, _)| {
            let shortcut = saved.get(name).unwrap_or(&Value::Null);
            let key = shortcut
                .get("key")
                .and_then(Value::as_u64)
                .and_then(|code| u16::try_from(code).ok())
                .filter(|code| allowed_shortcut_key(*code));
            let pad = shortcut
                .get("pad")
                .and_then(Value::as_str)
                .filter(|input| pads::known(input))
                .map(str::to_string);
            Shortcut { key, pad }
        })
        .collect()
}

fn allowed_shortcut_key(code: u16) -> bool {
    (8..255).contains(&code)
        && !matches!(code, F1 | ESCAPE | 0x09 | 0x10 | 0x11 | 0x12 | 0x5B | 0x5C)
}

fn shortcuts_json(shortcuts: &[Shortcut]) -> Value {
    let values = ACTIONS.iter().zip(shortcuts).map(|((name, _), shortcut)| {
        (
            (*name).to_string(),
            json!({"key": shortcut.key, "pad": shortcut.pad}),
        )
    });
    Value::Object(values.collect())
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
        let saved = |name: &str| own.get(name).unwrap_or(&Value::Null);
        let shortcuts = read_shortcuts(saved("shortcuts"));
        read_keys(&mut ds, saved("ds"));
        read_keys(&mut gb, saved("gb"));
        let ctr = ctr_keys(&ds, saved("ctr"));
        let pad = Layout::read(saved("pad"), false);
        let pad_3ds = Layout::read(own.get("pad3ds").unwrap_or(saved("pad")), true);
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
            ctr,
            pad_3ds,
            shortcuts,
            screens,
            screens_3ds,
            own,
        }
    }

    pub fn keymap(&self, model: Model) -> Keymap {
        match model {
            Model::NintendoDs => self.ds.clone(),
            Model::Nintendo3Ds => self.ctr.clone(),
            _ => self.gb.clone(),
        }
    }

    pub fn screens_of(&self, model: Option<Model>) -> Screens {
        match model {
            Some(Model::Nintendo3Ds) => self.screens_3ds,
            _ => self.screens,
        }
    }

    pub fn pad_masks(&self, ctr: bool) -> Vec<(String, u32)> {
        let layout = if ctr { &self.pad_3ds } else { &self.pad };
        let mut masks = Vec::new();
        for ((name, b), inputs) in commands().zip(&layout.0) {
            let mask = if name.starts_with("Circle") {
                b.stick()
            } else {
                b.mask()
            };
            masks.extend(inputs.iter().map(|s| (s.clone(), mask)));
        }
        for stick in &PAD[12..] {
            if !masks.iter().any(|(s, _)| s == stick) {
                masks.push((stick.to_string(), 0));
            }
        }
        masks
    }

    pub fn json(&self) -> Value {
        json!({
            "ds": keys_json(&self.ds, true), "gb": keys_json(&self.gb, false),
            "ctr": ctr_json(&self.ctr), "pad": self.pad.json(), "pad3ds": self.pad_3ds.json(), "shortcuts": shortcuts_json(&self.shortcuts),
            "screens": screens_json(&self.screens),
            ON_3DS: screens_json(&self.screens_3ds),
        })
    }

    pub fn change(&mut self, app: &App, data: &Value) -> Result<(), String> {
        let refused = || "Réglage invalide".to_string();
        let text = |key: &str| py::field(data, key).as_str().unwrap_or_default();
        let part = text("part");
        let mut next = self.clone();
        match (text("action"), part) {
            (
                "reset",
                "ds" | "gb" | "pad" | "ctr" | "pad3ds" | "shortcuts" | "screens" | ON_3DS,
            ) => {
                let mut own = self.own.clone();
                if part == "ds" {
                    own.insert("ctr".into(), ctr_json(&self.ctr));
                }
                if part == "pad" {
                    own.insert("pad3ds".into(), self.pad_3ds.json());
                }
                own.remove(part);
                if part == "pad3ds" {
                    own.insert(part.into(), Layout::read(&Value::Null, true).json());
                }
                if part == "ctr" {
                    own.insert(part.into(), ctr_json(&Keymap::default().with_stick()));
                }
                next = Self::build(app, own);
            }
            ("set", "ctr") => {
                let name = text("button");
                let mut values = ctr_json(&self.ctr);
                let previous = values.get(name).cloned().ok_or_else(refused)?;
                let code = key_code(&data["code"])
                    .filter(|v| !matches!(*v, UNBOUND | F1 | ESCAPE))
                    .ok_or_else(refused)?;
                for (_, value) in values.as_object_mut().ok_or_else(refused)? {
                    if *value == code {
                        *value = previous.clone();
                    }
                }
                *values.get_mut(name).ok_or_else(refused)? = json!(code);
                next.ctr = ctr_keys(&self.ds, &values);
                next.own.insert(part.into(), values);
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
                if on_ds {
                    next.own.insert("ctr".into(), ctr_json(&self.ctr));
                }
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
            (action @ ("set" | "move"), "pad" | "pad3ds") => {
                let ctr = part == "pad3ds";
                let layout = if ctr {
                    &mut next.pad_3ds
                } else {
                    next.own.insert("pad3ds".into(), self.pad_3ds.json());
                    &mut next.pad
                };
                if action == "move" {
                    let mode = text("mode");
                    if !matches!(mode, "stick" | "cross" | "both") {
                        return Err(refused());
                    }
                    layout.movement(mode, ctr);
                } else {
                    let at = commands()
                        .position(|(name, _)| name == text("button"))
                        .ok_or_else(refused)?;
                    if !ctr && at >= 12 {
                        return Err(refused());
                    }
                    let index = match data.get("index") {
                        None => 0,
                        Some(v) => usize::try_from(v.as_u64().ok_or_else(refused)?)
                            .map_err(|_| refused())?,
                    };
                    let input = match data.get("input") {
                        Some(Value::Null) => None,
                        Some(Value::String(s)) if pads::known(s) => Some(s.as_str()),
                        _ => return Err(refused()),
                    };
                    layout.assign(at, index, input).ok_or_else(refused)?;
                }
                next.own.insert(part.into(), layout.json());
            }
            ("set", "shortcuts") => {
                let name = text("shortcut");
                let Some(at) = ACTIONS.iter().position(|(known, _)| *known == name) else {
                    return Err(refused());
                };
                let device = text("device");
                let mut shortcut = next.shortcuts.get(at).cloned().ok_or_else(refused)?;
                match device {
                    "key" => {
                        let code = data
                            .get("code")
                            .and_then(Value::as_u64)
                            .and_then(|code| u16::try_from(code).ok())
                            .filter(|code| allowed_shortcut_key(*code));
                        if data.get("code").is_some_and(Value::is_null) {
                            shortcut.key = None;
                        } else {
                            let code = code.ok_or_else(refused)?;
                            if next
                                .shortcuts
                                .iter()
                                .enumerate()
                                .any(|(other, item)| other != at && item.key == Some(code))
                            {
                                return Err(refused());
                            }
                            shortcut.key = Some(code);
                        }
                    }
                    "pad" => {
                        let input = data.get("input").and_then(Value::as_str);
                        if data.get("input").is_some_and(Value::is_null) {
                            shortcut.pad = None;
                        } else {
                            let input = input
                                .filter(|input| pads::known(input))
                                .ok_or_else(refused)?;
                            if next.shortcuts.iter().enumerate().any(|(other, item)| {
                                other != at && item.pad.as_deref() == Some(input)
                            }) {
                                return Err(refused());
                            }
                            shortcut.pad = Some(input.to_string());
                        }
                    }
                    _ => return Err(refused()),
                }
                *next.shortcuts.get_mut(at).ok_or_else(refused)? = shortcut;
                next.own
                    .insert(part.into(), shortcuts_json(&next.shortcuts));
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

    #[test]
    fn shortcut_settings_round_trip_and_reject_unknown_inputs() {
        let shortcuts = ACTIONS
            .iter()
            .map(|(name, _)| ((*name).to_string(), json!({"key": null, "pad": null})))
            .collect::<Map<_, _>>();
        let mut saved = Value::Object(shortcuts);
        saved["speedUp"] = json!({"key": 65, "pad": "StickLeft"});
        let parsed = read_shortcuts(&saved);
        assert_eq!(
            parsed[0],
            Shortcut {
                key: Some(65),
                pad: Some("StickLeft".into()),
            }
        );
        assert_eq!(shortcuts_json(&parsed), saved);
        saved["speedUp"] = json!({"key": 112, "pad": "StickDiagonal"});
        assert_eq!(read_shortcuts(&saved)[0], Shortcut::default());
        saved["speedUp"] = json!({"key": 16, "pad": null});
        assert_eq!(read_shortcuts(&saved)[0], Shortcut::default());
    }
}
