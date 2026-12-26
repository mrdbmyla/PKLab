use crate::app::held;
use crate::stage::{Stage, Wanted};
use gilrs::{Axis, Button, Gamepad, GilrsBuilder};
use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

const EVERY: Duration = Duration::from_millis(4);
const LISTENED: Duration = Duration::from_millis(600);
const STICK: f32 = 16_000.0 / 32_767.0;
const TRIGGER: f32 = 0.5;

pub const INPUTS: [(&str, Button); 17] = [
    ("South", Button::South),
    ("East", Button::East),
    ("West", Button::West),
    ("North", Button::North),
    ("LeftTrigger", Button::LeftTrigger),
    ("RightTrigger", Button::RightTrigger),
    ("LeftTrigger2", Button::LeftTrigger2),
    ("RightTrigger2", Button::RightTrigger2),
    ("Select", Button::Select),
    ("Start", Button::Start),
    ("Mode", Button::Mode),
    ("LeftThumb", Button::LeftThumb),
    ("RightThumb", Button::RightThumb),
    ("DPadUp", Button::DPadUp),
    ("DPadDown", Button::DPadDown),
    ("DPadLeft", Button::DPadLeft),
    ("DPadRight", Button::DPadRight),
];
const STICKS: [(&str, usize); 4] = [
    ("StickUp", 9),
    ("StickDown", 11),
    ("StickLeft", 8),
    ("StickRight", 10),
];

pub fn known(input: &str) -> bool {
    INPUTS.iter().any(|(name, _)| *name == input) || STICKS.iter().any(|(name, _)| *name == input)
}

type Held = BTreeSet<&'static str>;

#[derive(Default)]
struct Seen {
    held: Held,
    pads: Vec<String>,
}

#[derive(Default)]
pub struct PadDesk {
    bound: Mutex<Vec<(String, u32)>>,
    actions: Mutex<Vec<(String, Wanted)>>,
    seen: Mutex<Seen>,
    listened: Mutex<Option<Instant>>,
}

fn stick(x: f32, y: f32) -> impl Iterator<Item = &'static str> {
    let pushed = [y > STICK, y < -STICK, x < -STICK, x > STICK];
    let names = STICKS.iter().map(|(name, _)| *name);
    names
        .zip(pushed)
        .filter(|(_, on)| *on)
        .map(|(name, _)| name)
}

fn pressed(pad: &Gamepad, button: Button) -> bool {
    pad.is_pressed(button)
        || pad
            .button_data(button)
            .is_some_and(|data| data.value() > TRIGGER)
}

fn inputs(pad: &Gamepad) -> Held {
    let buttons = INPUTS.iter().filter(|(_, button)| pressed(pad, *button));
    let stick = stick(pad.value(Axis::LeftStickX), pad.value(Axis::LeftStickY));
    buttons.map(|(name, _)| *name).chain(stick).collect()
}

impl PadDesk {
    pub fn bind(&self, bound: Vec<(String, u32)>) {
        *held(&self.bound) = bound;
    }

    pub fn bind_actions(&self, actions: Vec<(String, Wanted)>) {
        *held(&self.actions) = actions;
    }

    pub fn listen(&self) -> (Vec<&'static str>, Vec<String>) {
        *held(&self.listened) = Some(Instant::now());
        let seen = held(&self.seen);
        (seen.held.iter().copied().collect(), seen.pads.clone())
    }

    fn listening(&self) -> bool {
        held(&self.listened).is_some_and(|since| since.elapsed() < LISTENED)
    }

    fn mask(&self, inputs: &Held) -> u32 {
        if self.listening() {
            return 0;
        }
        let buttons = held(&self.bound);
        let actions = held(&self.actions);
        let bound = buttons.iter().filter(|(input, _)| {
            inputs.contains(input.as_str()) && !actions.iter().any(|(action, _)| action == input)
        });
        let sticks = STICKS.iter().filter(|(name, _)| {
            inputs.contains(name)
                && !actions.iter().any(|(action, _)| action.as_str() == *name)
                && !buttons
                    .iter()
                    .any(|(assigned, _)| assigned.as_str() == *name)
        });
        let sticks = sticks.filter_map(|(_, at)| crate::prefs::BUTTONS.get(*at));
        let sticks = sticks.fold(0, |mask, (_, button)| mask | button.stick());
        bound.fold(sticks, |mask, (_, button)| mask | button)
    }

    fn actions_pressed(&self, inputs: &Held, before: &Held, focused: bool) -> Vec<Wanted> {
        if self.listening() || !focused {
            return Vec::new();
        }
        held(&self.actions)
            .iter()
            .filter(|(input, _)| {
                inputs.contains(input.as_str()) && !before.contains(input.as_str())
            })
            .map(|(_, wanted)| *wanted)
            .collect()
    }
}

pub struct Pads {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Pads {
    pub fn start(desk: Arc<PadDesk>, stage: Arc<Stage>) -> std::io::Result<Self> {
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = Arc::clone(&stop);
        let run = move || {
            let builder = GilrsBuilder::new().with_default_filters(false);
            let Ok(mut pads) = builder.build() else {
                return;
            };
            let mut sent = 0;
            let mut before = Held::new();
            let mut primed = false;
            while !stopped.load(Ordering::Relaxed) {
                while pads.next_event().is_some() {}
                let now = Seen {
                    held: pads.gamepads().flat_map(|(_, pad)| inputs(&pad)).collect(),
                    pads: pads
                        .gamepads()
                        .map(|(_, pad)| pad.name().to_string())
                        .collect(),
                };
                let mask = desk.mask(&now.held);
                if primed {
                    for wanted in desk.actions_pressed(&now.held, &before, stage.shortcut_focus()) {
                        stage.wish(wanted);
                    }
                } else {
                    primed = true;
                }
                before.clone_from(&now.held);
                *held(&desk.seen) = now;
                if mask != sent {
                    sent = mask;
                    stage.controls.pad(mask);
                }
                std::thread::sleep(EVERY);
            }
            stage.controls.pad(0);
        };
        let thread = std::thread::Builder::new()
            .name("pklab-manettes".into())
            .spawn(run)?;
        Ok(Self {
            stop,
            thread: Some(thread),
        })
    }
}

impl Drop for Pads {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pklab_play::Button as Key;

    #[test]
    fn chosen_buttons_and_the_stick_reach_the_game_unless_the_settings_listen() {
        let desk = PadDesk::default();
        desk.bind(vec![
            ("LeftTrigger2".into(), Key::A.mask()),
            ("South".into(), Key::B.mask()),
        ]);
        let held = Held::from(["LeftTrigger2", "StickLeft", "East"]);
        assert_eq!(desk.mask(&held), Key::A.mask() | Key::Left.stick());
        let up: Vec<_> = stick(0.48, 0.5).collect();
        assert_eq!(up, ["StickUp"]);
        assert_eq!(desk.mask(&Held::from(["StickUp"])), Key::Up.stick());
        assert_eq!(desk.mask(&Held::from(["StickDown"])), Key::Down.stick());
        assert_eq!(desk.mask(&Held::from(["StickRight"])), Key::Right.stick());
        desk.listen();
        assert_eq!(desk.mask(&held), 0);
    }

    #[test]
    fn stick_directions_can_be_assigned_in_settings() {
        assert!(known("StickUp"));
        assert!(known("StickDown"));
        assert!(known("StickLeft"));
        assert!(known("StickRight"));
        assert!(!known("StickDiagonal"));
    }

    #[test]
    fn remapped_stick_direction_does_not_also_move_the_game() {
        let desk = PadDesk::default();
        desk.bind(vec![("StickLeft".into(), Key::A.mask())]);
        assert_eq!(desk.mask(&Held::from(["StickLeft"])), Key::A.mask());
        desk.bind(Vec::new());
        assert_eq!(desk.mask(&Held::from(["StickLeft"])), Key::Left.stick());
    }

    #[test]
    fn a_held_pad_shortcut_fires_only_on_its_press_edge() {
        let desk = PadDesk::default();
        desk.bind(vec![("South".into(), Key::A.mask())]);
        desk.bind_actions(vec![("South".into(), Wanted::SaveState)]);
        let south = Held::from(["South"]);
        assert_eq!(
            desk.actions_pressed(&south, &Held::new(), true),
            [Wanted::SaveState]
        );
        assert!(desk.actions_pressed(&south, &south, true).is_empty());
        assert!(desk.actions_pressed(&Held::new(), &south, true).is_empty());
        assert_eq!(
            desk.actions_pressed(&south, &Held::new(), true),
            [Wanted::SaveState]
        );
        assert_eq!(desk.mask(&south), 0);
        assert!(desk.actions_pressed(&south, &Held::new(), false).is_empty());
    }

    #[test]
    fn the_reader_stops_without_a_pad() {
        let pads = Pads::start(Arc::default(), Arc::new(Stage::default())).unwrap();
        std::thread::sleep(Duration::from_millis(30));
        drop(pads);
    }
}
