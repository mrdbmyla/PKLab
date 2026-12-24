use crate::controls::Controls;
use gilrs::{Axis, Button, Gamepad, Gilrs, GilrsBuilder};
use pklab_emu::key;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

const EVERY: Duration = Duration::from_millis(4);
const STICK: f32 = 16_000.0 / 32_767.0;

const BUTTONS: [(Button, u32); 12] = [
    (Button::East, key::A),
    (Button::South, key::B),
    (Button::North, key::X),
    (Button::West, key::Y),
    (Button::LeftTrigger, key::L),
    (Button::RightTrigger, key::R),
    (Button::Start, key::START),
    (Button::Select, key::SELECT),
    (Button::DPadUp, key::UP),
    (Button::DPadDown, key::DOWN),
    (Button::DPadLeft, key::LEFT),
    (Button::DPadRight, key::RIGHT),
];

pub fn stick(x: f32, y: f32) -> u32 {
    let directions = [
        (x < -STICK, key::LEFT),
        (x > STICK, key::RIGHT),
        (y > STICK, key::UP),
        (y < -STICK, key::DOWN),
    ];
    let pushed = directions.iter().filter(|(on, _)| *on);
    pushed.fold(0, |mask, (_, button)| mask | button)
}

fn buttons(pad: &Gamepad) -> u32 {
    let held = BUTTONS.iter().filter(|(button, _)| pad.is_pressed(*button));
    let held = held.fold(0, |mask, (_, button)| mask | button);
    held | stick(pad.value(Axis::LeftStickX), pad.value(Axis::LeftStickY))
}

pub struct Pads {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

fn open() -> Option<Gilrs> {
    let builder = GilrsBuilder::new().with_default_filters(false);
    builder.build().ok()
}

impl Pads {
    pub fn start(controls: Controls) -> Result<Self, String> {
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = Arc::clone(&stop);
        let run = move || {
            let Some(mut pads) = open() else {
                return;
            };
            let mut sent = 0;
            while !stopped.load(Ordering::Relaxed) {
                while pads.next_event().is_some() {}
                let held = pads
                    .gamepads()
                    .fold(0, |mask, (_, pad)| mask | buttons(&pad));
                if held != sent {
                    sent = held;
                    controls.pad(held);
                }
                std::thread::sleep(EVERY);
            }
            controls.pad(0);
        };
        let thread = std::thread::Builder::new().name("pklab-pads".into());
        let thread = thread.spawn(run).map_err(|error| error.to_string())?;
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

    #[test]
    fn the_stick_moves_only_past_the_known_threshold() {
        assert_eq!(stick(0.48, -0.48), 0);
        assert_eq!(stick(0.49, 0.0), key::RIGHT);
        assert_eq!(stick(-1.0, 1.0), key::LEFT | key::UP);
        assert_eq!(stick(0.0, -0.5), key::DOWN);
        assert_eq!(stick(f32::NAN, 0.0), 0);
    }

    #[test]
    fn the_reader_stops_cleanly_without_a_pad() {
        let pads = Pads::start(Controls::default()).unwrap();
        std::thread::sleep(Duration::from_millis(30));
        drop(pads);
    }
}
