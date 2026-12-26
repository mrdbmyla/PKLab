use pklab_emu::key;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    A,
    B,
    X,
    Y,
    L,
    R,
    Start,
    Select,
    Left,
    Up,
    Right,
    Down,
}

const BUTTONS: [(Button, &str, u32, u16); 12] = [
    (Button::A, "A", key::A, 0x58),
    (Button::B, "B", key::B, 0x5A),
    (Button::X, "X", key::X, 0x53),
    (Button::Y, "Y", key::Y, 0x41),
    (Button::L, "L", key::L, 0x51),
    (Button::R, "R", key::R, 0x57),
    (Button::Start, "Start", key::START, 0x0D),
    (Button::Select, "Select", key::SELECT, 0x08),
    (Button::Left, "Left", key::LEFT, 0x25),
    (Button::Up, "Up", key::UP, 0x26),
    (Button::Right, "Right", key::RIGHT, 0x27),
    (Button::Down, "Down", key::DOWN, 0x28),
];

const STICK: [(Button, u32); 4] = [
    (Button::Right, key::STICK_RIGHT),
    (Button::Left, key::STICK_LEFT),
    (Button::Up, key::STICK_UP),
    (Button::Down, key::STICK_DOWN),
];
const CROSS: [(Button, u16); 4] = [
    (Button::Up, 0x54),
    (Button::Down, 0x47),
    (Button::Left, 0x46),
    (Button::Right, 0x48),
];
const MGBA_L: u16 = 0x41;
const MGBA_R: u16 = 0x53;

impl Button {
    pub fn mask(self) -> u32 {
        let row = BUTTONS.iter().find(|(button, ..)| *button == self);
        row.map_or(0, |(_, _, mask, _)| *mask)
    }

    pub fn stick(self) -> u32 {
        let row = STICK.iter().find(|(button, _)| *button == self);
        row.map_or(0, |(_, mask)| *mask)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Keymap(Vec<(Button, u16)>, Option<[(Button, u16); 4]>);

fn windows_key(code: i64) -> Option<u16> {
    Some(match code {
        0x20 | 0x30..=0x39 | 0x41..=0x5A => u16::try_from(code).ok()?,
        0x0100_0030..=0x0100_003B => u16::try_from(0x70 + code - 0x0100_0030).ok()?,
        0x0100_0000 => 0x1B,
        0x0100_0001 => 0x09,
        0x0100_0003 => 0x08,
        0x0100_0004 | 0x0100_0005 => 0x0D,
        0x0100_0006 => 0x2D,
        0x0100_0007 => 0x2E,
        0x0100_0010 => 0x24,
        0x0100_0011 => 0x23,
        0x0100_0012 => 0x25,
        0x0100_0013 => 0x26,
        0x0100_0014 => 0x27,
        0x0100_0015 => 0x28,
        0x0100_0016 => 0x21,
        0x0100_0017 => 0x22,
        0x0100_0020 => 0x10,
        0x0100_0021 => 0x11,
        0x0100_0023 => 0x12,
        _ => return None,
    })
}

impl Default for Keymap {
    fn default() -> Self {
        Self(
            BUTTONS.map(|(button, _, _, code)| (button, code)).to_vec(),
            None,
        )
    }
}

impl Keymap {
    pub fn melonds(settings: &str) -> Self {
        let mut keys = Self::default();
        keys.read(settings, "[Instance0.Keyboard]", "");
        keys
    }

    pub fn mgba(settings: &str) -> Self {
        let mut keys = Self::default();
        keys.set(Button::L, MGBA_L);
        keys.set(Button::R, MGBA_R);
        keys.read(settings, "[gba.input.QT_K]", "key");
        keys.0
            .retain(|(button, _)| !matches!(button, Button::X | Button::Y));
        keys
    }

    pub fn with_stick(mut self) -> Self {
        self.1 = Some(CROSS);
        self
    }

    pub fn cross(&self, button: Button) -> Option<u16> {
        self.1
            .as_ref()?
            .iter()
            .find(|(b, _)| *b == button)
            .map(|(_, code)| *code)
    }

    pub fn set_cross(&mut self, button: Button, code: u16) {
        if let Some((_, slot)) = self.1.iter_mut().flatten().find(|(b, _)| *b == button) {
            *slot = code;
        }
    }

    pub fn load_melonds(path: &Path) -> Self {
        Self::melonds(&std::fs::read_to_string(path).unwrap_or_default())
    }

    pub fn load_mgba(path: &Path) -> Self {
        Self::mgba(&std::fs::read_to_string(path).unwrap_or_default())
    }

    pub fn get(&self, button: Button) -> Option<u16> {
        let found = self.0.iter().find(|(known, _)| *known == button);
        found.map(|(_, code)| *code)
    }

    pub fn set(&mut self, button: Button, code: u16) {
        self.0.retain(|(known, _)| *known != button);
        self.0.push((button, code));
    }

    pub fn mask(&self, code: u16) -> u32 {
        let bound = self.0.iter().filter(|(_, known)| *known == code);
        let sent = |button: Button| {
            let mut stick = STICK.iter().filter(|_| self.1.is_some());
            let pushed = stick.find(|(known, _)| *known == button);
            pushed.map_or_else(|| button.mask(), |(_, mask)| *mask)
        };
        let mask = bound.fold(0, |mask, (button, _)| mask | sent(*button));
        if mask != 0 {
            return mask;
        }
        let cross = self.1.iter().flatten().find(|(_, known)| *known == code);
        cross.map_or(0, |(button, _)| button.mask())
    }

    fn read(&mut self, settings: &str, section: &str, prefix: &str) {
        let mut inside = false;
        for line in settings.lines().map(str::trim) {
            if line.starts_with('[') {
                inside = line == section;
                continue;
            }
            let Some((name, value)) = line.split_once('=').filter(|_| inside) else {
                continue;
            };
            let name = name.trim().strip_prefix(prefix).unwrap_or_default();
            let row = BUTTONS.iter().find(|(_, known, ..)| *known == name);
            let code = value.trim().parse().ok().and_then(windows_key);
            if let Some(((button, ..), code)) = row.zip(code) {
                self.set(*button, code);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn player_keys_are_used_and_missing_ones_are_mgba_defaults() {
        let keys = Keymap::mgba(
            "[ports.qt]\nvideoSync=1\nkeyB=75\n\n[gba.input.QT_K]\nkeyA=74\nkeyUp=87\n",
        );
        let found = [Button::A, Button::Up, Button::L, Button::R].map(|button| keys.get(button));
        assert_eq!(found, [Some(74), Some(87), Some(0x41), Some(0x53)]);
        assert_eq!(keys.get(Button::B), Some(0x5A));
        assert_eq!(keys.get(Button::X), None);
    }

    #[test]
    fn melonds_keys_are_read_in_their_section_only() {
        let keys = Keymap::melonds(
            "A = 1\n[Instance0.Joystick]\nA = 74\n[Instance0.Keyboard]\nB = 16777220\nX = -1\nY = 16777264\nL = oups\n",
        );
        assert_eq!(keys.get(Button::A), Some(0x58));
        assert_eq!(keys.get(Button::B), Some(0x0D));
        assert_eq!(keys.get(Button::X), Some(0x53));
        assert_eq!(keys.get(Button::Y), Some(0x70));
        assert_eq!(keys.get(Button::L), Some(0x51));
        assert_eq!(keys.mask(0x0D), key::B | key::START);
        assert_eq!(keys.mask(0x99), 0);
    }

    #[test]
    fn a_3ds_moves_with_its_stick_and_keeps_its_cross() {
        let mut keys = Keymap::default().with_stick();
        let found = [0x26, 0x25, 0x54, 0x46, 0x58].map(|code| keys.mask(code));
        let wanted = [key::STICK_UP, key::STICK_LEFT, key::UP, key::LEFT, key::A];
        assert_eq!(found, wanted);
        keys.set(Button::B, 0x54);
        assert_eq!(keys.mask(0x54), key::B);
        assert_eq!(Keymap::default().mask(0x54), 0);
    }

    #[test]
    fn a_missing_file_gives_the_defaults() {
        let absent = Path::new("nulle-part").join("melonDS.toml");
        assert_eq!(Keymap::load_melonds(&absent), Keymap::default());
    }
}
