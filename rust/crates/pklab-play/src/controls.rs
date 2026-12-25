use crate::keymap::Keymap;
use crate::locked;
use std::collections::BTreeSet;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

#[derive(Default)]
pub struct Keys {
    held: AtomicU32,
    tapped: AtomicU32,
}

impl Keys {
    pub fn hold(&self, buttons: u32) {
        let before = self.held.swap(buttons, Ordering::Relaxed);
        self.tapped.fetch_or(buttons & !before, Ordering::Relaxed);
    }

    pub fn release(&self) {
        self.held.store(0, Ordering::Relaxed);
        self.tapped.store(0, Ordering::Relaxed);
    }

    pub(crate) fn for_frame(&self) -> u32 {
        self.held.load(Ordering::Relaxed) | self.tapped.swap(0, Ordering::Relaxed)
    }
}

#[derive(Default)]
struct Desk {
    keymap: Keymap,
    pressed: BTreeSet<u16>,
    pad: u32,
    typing: bool,
    sent: u32,
    targets: Vec<Arc<Keys>>,
}

impl Desk {
    fn send(&mut self) {
        if self.typing {
            self.sent = 0;
            self.targets.iter().for_each(|keys| keys.release());
            return;
        }
        let codes = self.pressed.iter();
        let buttons = codes.fold(self.pad, |mask, code| mask | self.keymap.mask(*code));
        if buttons != self.sent {
            self.sent = buttons;
            self.targets.iter().for_each(|keys| keys.hold(buttons));
        }
    }
}

#[derive(Clone, Default)]
pub struct Controls(Arc<Mutex<Desk>>);

impl Controls {
    pub fn new(keymap: Keymap) -> Self {
        let controls = Self::default();
        controls.set_keymap(keymap);
        controls
    }

    pub fn set_keymap(&self, keymap: Keymap) {
        let mut desk = locked(&self.0);
        desk.keymap = keymap;
        desk.send();
    }

    pub fn aim(&self, targets: Vec<Arc<Keys>>) {
        let mut desk = locked(&self.0);
        desk.targets.iter().for_each(|keys| keys.release());
        desk.targets = targets;
        desk.sent = 0;
        desk.send();
    }

    pub fn key(&self, code: u16, down: bool) {
        let mut desk = locked(&self.0);
        if !down {
            desk.pressed.remove(&code);
        } else if !desk.typing {
            desk.pressed.insert(code);
        }
        desk.send();
    }

    pub fn pad(&self, buttons: u32) {
        let mut desk = locked(&self.0);
        desk.pad = buttons;
        desk.send();
    }

    pub fn held_pad(&self) -> u32 {
        locked(&self.0).pad
    }

    pub fn set_typing(&self, typing: bool) {
        let mut desk = locked(&self.0);
        desk.typing = typing;
        if typing {
            desk.pressed.clear();
        }
        desk.send();
    }

    pub fn release_all(&self) {
        let mut desk = locked(&self.0);
        desk.pressed.clear();
        desk.send();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pklab_emu::key;

    fn four() -> (Controls, Vec<Arc<Keys>>) {
        let keys: Vec<Arc<Keys>> = (0..4).map(|_| Arc::default()).collect();
        let controls = Controls::default();
        controls.aim(keys.clone());
        (controls, keys)
    }

    fn frame(keys: &[Arc<Keys>]) -> Vec<u32> {
        keys.iter().map(|keys| keys.for_frame()).collect()
    }

    #[test]
    fn a_held_key_reaches_the_four_games_and_is_released_when_the_hunt_ends() {
        let (controls, keys) = four();
        controls.key(0x58, true);
        controls.key(0x58, true);
        assert_eq!(frame(&keys), [key::A; 4]);
        assert_eq!(frame(&keys), [key::A; 4]);
        let next: Arc<Keys> = Arc::default();
        controls.aim(vec![Arc::clone(&next)]);
        assert_eq!(frame(&keys), [0; 4]);
        assert_eq!(next.for_frame(), key::A);
        controls.key(0x58, false);
        assert_eq!(next.for_frame(), 0);
    }

    #[test]
    fn a_blocked_keyboard_releases_the_held_key() {
        let (controls, keys) = four();
        controls.key(0x41, true);
        controls.pad(key::UP);
        assert_eq!(frame(&keys), [key::Y | key::UP; 4]);
        controls.set_typing(true);
        assert_eq!(frame(&keys), [0; 4]);
        controls.key(0x58, true);
        assert_eq!(frame(&keys), [0; 4]);
        controls.set_typing(false);
        assert_eq!(frame(&keys), [key::UP; 4]);
    }

    #[test]
    fn a_very_short_press_lasts_one_frame() {
        let (controls, keys) = four();
        controls.key(0x5A, true);
        controls.key(0x5A, false);
        assert_eq!(frame(&keys), [key::B; 4]);
        assert_eq!(frame(&keys), [0; 4]);
    }

    #[test]
    fn a_new_pad_state_never_loses_the_keyboard() {
        let (controls, keys) = four();
        controls.key(0x26, true);
        controls.pad(key::A);
        controls.pad(0);
        assert_eq!(frame(&keys), [key::UP | key::A; 4]);
        assert_eq!(frame(&keys), [key::UP; 4]);
    }
}
