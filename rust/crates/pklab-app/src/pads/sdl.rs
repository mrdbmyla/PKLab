#![allow(unsafe_code)]
use super::{pushed, Frame, Pad, INPUTS, TRIGGER};
use crate::app::held;
use sdl3_sys::everything::*;
use std::collections::BTreeMap;
use std::ffi::{c_char, c_int, CStr, CString};
use std::io::{Error, Result};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

const RETRY: Duration = Duration::from_secs(1);
const KNOWN: &CStr =
    match CStr::from_bytes_with_nul(concat!(include_str!("gamecontrollerdb.txt"), "\0").as_bytes())
    {
        Ok(text) => text,
        Err(_) => panic!(),
    };
const USUAL: &str = "*,a:b1,b:b2,x:b0,y:b3,leftshoulder:b4,rightshoulder:b5,lefttrigger:b6,righttrigger:b7,back:b8,start:b9,leftstick:b10,rightstick:b11,dpup:h0.1,dpright:h0.2,dpdown:h0.4,dpleft:h0.8,leftx:a0,lefty:a1,rightx:a2,righty:a3,";

static ALONE: Mutex<()> = Mutex::new(());

enum Control {
    Button(SDL_GamepadButton),
    Trigger(SDL_GamepadAxis),
}

const CONTROLS: [Control; INPUTS.len()] = [
    Control::Button(SDL_GAMEPAD_BUTTON_SOUTH),
    Control::Button(SDL_GAMEPAD_BUTTON_EAST),
    Control::Button(SDL_GAMEPAD_BUTTON_WEST),
    Control::Button(SDL_GAMEPAD_BUTTON_NORTH),
    Control::Button(SDL_GAMEPAD_BUTTON_LEFT_SHOULDER),
    Control::Button(SDL_GAMEPAD_BUTTON_RIGHT_SHOULDER),
    Control::Trigger(SDL_GAMEPAD_AXIS_LEFT_TRIGGER),
    Control::Trigger(SDL_GAMEPAD_AXIS_RIGHT_TRIGGER),
    Control::Button(SDL_GAMEPAD_BUTTON_BACK),
    Control::Button(SDL_GAMEPAD_BUTTON_START),
    Control::Button(SDL_GAMEPAD_BUTTON_GUIDE),
    Control::Button(SDL_GAMEPAD_BUTTON_LEFT_STICK),
    Control::Button(SDL_GAMEPAD_BUTTON_RIGHT_STICK),
    Control::Button(SDL_GAMEPAD_BUTTON_DPAD_UP),
    Control::Button(SDL_GAMEPAD_BUTTON_DPAD_DOWN),
    Control::Button(SDL_GAMEPAD_BUTTON_DPAD_LEFT),
    Control::Button(SDL_GAMEPAD_BUTTON_DPAD_RIGHT),
];

pub struct Reader {
    open: BTreeMap<u32, *mut SDL_Gamepad>,
    retry: Option<Instant>,
    focused: bool,
    front: fn() -> bool,
    _alone: MutexGuard<'static, ()>,
}

fn listed(list: unsafe extern "C" fn(*mut c_int) -> *mut SDL_JoystickID) -> Vec<SDL_JoystickID> {
    let mut count = 0;
    let ids = unsafe { list(&mut count) };
    if ids.is_null() {
        return Vec::new();
    }
    let count = usize::try_from(count).unwrap_or(0);
    let found = unsafe { std::slice::from_raw_parts(ids, count) }.to_vec();
    unsafe { SDL_free(ids.cast()) };
    found
}

fn give_usual_layout() {
    for id in listed(SDL_GetJoysticks) {
        let kind = unsafe { SDL_GetJoystickTypeForID(id) };
        let pad = kind == SDL_JOYSTICK_TYPE_UNKNOWN || kind == SDL_JOYSTICK_TYPE_GAMEPAD;
        if !pad || unsafe { SDL_IsGamepad(id) } {
            continue;
        }
        let mut guid: [c_char; 33] = [0; 33];
        unsafe { SDL_GUIDToString(SDL_GetJoystickGUIDForID(id), guid.as_mut_ptr(), 33) };
        let guid = unsafe { CStr::from_ptr(guid.as_ptr()) }.to_string_lossy();
        if let Ok(layout) = CString::new(format!("{guid},{USUAL}")) {
            unsafe { SDL_SetGamepadMapping(id, layout.as_ptr()) };
        }
    }
}

fn axis(pad: *mut SDL_Gamepad, axis: SDL_GamepadAxis) -> f32 {
    f32::from(unsafe { SDL_GetGamepadAxis(pad, axis) }) / 32_767.0
}

fn read(pad: *mut SDL_Gamepad) -> super::Held {
    let controls = INPUTS.iter().zip(&CONTROLS);
    let buttons = controls.filter(|(_, control)| match control {
        Control::Button(button) => unsafe { SDL_GetGamepadButton(pad, *button) },
        Control::Trigger(trigger) => axis(pad, *trigger) > TRIGGER,
    });
    let stick = pushed(
        axis(pad, SDL_GAMEPAD_AXIS_LEFTX),
        -axis(pad, SDL_GAMEPAD_AXIS_LEFTY),
    );
    buttons.map(|(name, _)| *name).chain(stick).collect()
}

fn name(pad: *mut SDL_Gamepad) -> String {
    let name = unsafe { SDL_GetGamepadName(pad) };
    if name.is_null() {
        return String::new();
    }
    unsafe { CStr::from_ptr(name) }
        .to_string_lossy()
        .into_owned()
}

impl Reader {
    pub fn open() -> Result<Self> {
        Self::watching(crate::win::in_front)
    }

    fn watching(front: fn() -> bool) -> Result<Self> {
        let alone = held(&ALONE);
        unsafe {
            SDL_SetMainReady();
            SDL_SetHint(SDL_HINT_NO_SIGNAL_HANDLERS, c"1".as_ptr());
            SDL_SetHint(SDL_HINT_JOYSTICK_ALLOW_BACKGROUND_EVENTS, c"1".as_ptr());
            SDL_SetHint(SDL_HINT_JOYSTICK_ENHANCED_REPORTS, c"0".as_ptr());
            if !SDL_InitSubSystem(SDL_INIT_GAMEPAD) {
                let why = CStr::from_ptr(SDL_GetError()).to_string_lossy();
                return Err(Error::other(why.into_owned()));
            }
            let known = SDL_IOFromConstMem(KNOWN.as_ptr().cast(), KNOWN.count_bytes());
            SDL_AddGamepadMappingsFromIO(known, true);
        }
        Ok(Self {
            open: BTreeMap::new(),
            retry: Some(Instant::now()),
            focused: false,
            front,
            _alone: alone,
        })
    }

    fn follow(&mut self) -> bool {
        self.retry = None;
        give_usual_layout();
        let present = listed(SDL_GetGamepads);
        self.open.retain(|id, pad| {
            let kept = present.contains(&SDL_JoystickID(*id));
            if !kept {
                unsafe { SDL_CloseGamepad(*pad) };
            }
            kept
        });
        let mut fresh = false;
        for id in present {
            if self.open.contains_key(&id.0) {
                continue;
            }
            let pad = unsafe { SDL_OpenGamepad(id) };
            if pad.is_null() {
                self.retry = Some(Instant::now() + RETRY);
            } else {
                self.open.insert(id.0, pad);
                fresh = true;
            }
        }
        fresh
    }

    pub fn read(&mut self) -> Frame {
        let changed = unsafe {
            SDL_UpdateGamepads();
            let changed = SDL_HasEvents(
                SDL_EVENT_JOYSTICK_ADDED.into(),
                SDL_EVENT_JOYSTICK_REMOVED.into(),
            );
            SDL_FlushEvents(SDL_EVENT_FIRST.into(), SDL_EVENT_LAST.into());
            changed
        };
        let due = self.retry.is_some_and(|at| at <= Instant::now());
        let connected = (changed || due) && self.follow();
        let focused = (self.front)();
        let returned = focused && !self.focused;
        self.focused = focused;
        let pads = self.open.iter().map(|(id, pad)| Pad {
            id: *id as usize,
            name: name(*pad),
            held: if focused {
                read(*pad)
            } else {
                Default::default()
            },
        });
        Frame {
            fresh: connected || returned,
            pads: pads.collect(),
        }
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        for pad in self.open.values() {
            unsafe { SDL_CloseGamepad(*pad) };
        }
        unsafe { SDL_QuitSubSystem(SDL_INIT_GAMEPAD) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};

    static FRONT: AtomicBool = AtomicBool::new(true);

    fn plug(kind: SDL_JoystickType, name: &CStr, product: u16) -> SDL_JoystickID {
        let mut desc = SDL_VirtualJoystickDesc::new();
        desc.r#type = kind.0 as u16;
        desc.vendor_id = 0x1209;
        desc.product_id = product;
        desc.naxes = 6;
        desc.nbuttons = 15;
        desc.nhats = 1;
        desc.name = name.as_ptr();
        let id = unsafe { SDL_AttachVirtualJoystick(&desc) };
        assert_ne!(id.0, 0);
        id
    }

    fn button(id: SDL_JoystickID, button: c_int, down: bool) {
        unsafe {
            assert!(SDL_SetJoystickVirtualButton(
                SDL_GetJoystickFromID(id),
                button,
                down
            ))
        };
    }

    fn tilt(id: SDL_JoystickID, axis: SDL_GamepadAxis, value: i16) {
        unsafe {
            assert!(SDL_SetJoystickVirtualAxis(
                SDL_GetJoystickFromID(id),
                axis.0,
                value
            ))
        };
    }

    fn seen(
        reader: &mut Reader,
        id: SDL_JoystickID,
    ) -> (bool, Option<(String, Vec<&'static str>)>) {
        let frame = reader.read();
        let pad = frame.pads.into_iter().find(|pad| pad.id == id.0 as usize);
        let pad = pad.map(|pad| (pad.name, pad.held.into_iter().collect()));
        (frame.fresh, pad)
    }

    #[test]
    fn pads_are_read_whatever_their_brand_and_only_while_the_app_is_in_front() {
        let mut reader = Reader::watching(|| FRONT.load(Ordering::Relaxed)).unwrap();
        reader.read();
        let id = plug(SDL_JOYSTICK_TYPE_GAMEPAD, c"Virtual Pad", 1);
        let released = i16::MIN;
        let (fresh, pad) = seen(&mut reader, id);
        assert!(fresh);
        assert_eq!(pad.unwrap().0, "Virtual Pad");
        tilt(id, SDL_GAMEPAD_AXIS_LEFT_TRIGGER, released);
        tilt(id, SDL_GAMEPAD_AXIS_RIGHT_TRIGGER, released);
        let held = |reader: &mut Reader, id| seen(reader, id).1.unwrap().1;
        assert!(held(&mut reader, id).is_empty());

        for (at, control) in CONTROLS.iter().enumerate() {
            match control {
                Control::Button(b) => button(id, b.0, true),
                Control::Trigger(axis) => tilt(id, *axis, i16::MAX),
            }
            assert_eq!(held(&mut reader, id), [INPUTS[at]]);
            match control {
                Control::Button(b) => button(id, b.0, false),
                Control::Trigger(axis) => tilt(id, *axis, released),
            }
        }
        tilt(id, SDL_GAMEPAD_AXIS_LEFTY, i16::MIN);
        assert_eq!(held(&mut reader, id), ["StickUp"]);
        tilt(id, SDL_GAMEPAD_AXIS_LEFTY, 0);
        tilt(id, SDL_GAMEPAD_AXIS_LEFTX, i16::MAX);
        assert_eq!(held(&mut reader, id), ["StickRight"]);
        tilt(id, SDL_GAMEPAD_AXIS_LEFTX, 15_000);
        assert!(held(&mut reader, id).is_empty());

        button(id, SDL_GAMEPAD_BUTTON_SOUTH.0, true);
        assert_eq!(held(&mut reader, id), ["South"]);
        FRONT.store(false, Ordering::Relaxed);
        assert!(held(&mut reader, id).is_empty());
        FRONT.store(true, Ordering::Relaxed);
        let (fresh, pad) = seen(&mut reader, id);
        assert!(fresh);
        assert_eq!(pad.unwrap().1, ["South"]);
        assert!(!seen(&mut reader, id).0);

        let other = plug(SDL_JOYSTICK_TYPE_UNKNOWN, c"No Name Pad", 2);
        let (fresh, pad) = seen(&mut reader, other);
        assert!(fresh);
        assert_eq!(pad.unwrap().0, "No Name Pad");
        button(other, 1, true);
        assert_eq!(held(&mut reader, other), ["South"]);
        let wheel = plug(SDL_JOYSTICK_TYPE_WHEEL, c"Wheel", 3);
        assert!(seen(&mut reader, wheel).1.is_none());

        assert!(unsafe { SDL_DetachVirtualJoystick(id) });
        assert!(seen(&mut reader, id).1.is_none());
        assert_eq!(held(&mut reader, other), ["South"]);
        let back = plug(SDL_JOYSTICK_TYPE_GAMEPAD, c"Virtual Pad", 1);
        assert!(seen(&mut reader, back).0);
        button(back, SDL_GAMEPAD_BUTTON_EAST.0, true);
        assert_eq!(held(&mut reader, back), ["East"]);
        for id in [other, wheel, back] {
            assert!(unsafe { SDL_DetachVirtualJoystick(id) });
        }
    }
}
