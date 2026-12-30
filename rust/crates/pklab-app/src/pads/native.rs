use super::{pushed, Frame, Held, Pad, INPUTS, TRIGGER};
use gilrs::{Axis, Button, EventType, Gamepad, Gilrs, GilrsBuilder};
use std::io::{Error, Result};

const BUTTONS: [Button; INPUTS.len()] = [
    Button::South,
    Button::East,
    Button::West,
    Button::North,
    Button::LeftTrigger,
    Button::RightTrigger,
    Button::LeftTrigger2,
    Button::RightTrigger2,
    Button::Select,
    Button::Start,
    Button::Mode,
    Button::LeftThumb,
    Button::RightThumb,
    Button::DPadUp,
    Button::DPadDown,
    Button::DPadLeft,
    Button::DPadRight,
];

pub struct Reader(Gilrs);

fn pressed(pad: &Gamepad, button: Button) -> bool {
    let data = pad.button_data(button);
    pad.is_pressed(button) || data.is_some_and(|data| data.value() > TRIGGER)
}

fn read(pad: &Gamepad) -> Held {
    let buttons = INPUTS.iter().zip(BUTTONS);
    let buttons = buttons.filter(|(_, button)| pressed(pad, *button));
    let stick = pushed(pad.value(Axis::LeftStickX), pad.value(Axis::LeftStickY));
    buttons.map(|(name, _)| *name).chain(stick).collect()
}

impl Reader {
    pub fn open() -> Result<Self> {
        let pads = GilrsBuilder::new().build();
        pads.map(Self)
            .map_err(|error| Error::other(error.to_string()))
    }

    pub fn read(&mut self) -> Frame {
        let mut fresh = false;
        while let Some(event) = self.0.next_event() {
            fresh |= matches!(event.event, EventType::Connected);
        }
        let pads = self.0.gamepads().map(|(id, pad)| Pad {
            id: id.into(),
            name: pad.name().to_string(),
            held: read(&pad),
        });
        Frame {
            fresh,
            pads: pads.collect(),
        }
    }
}
