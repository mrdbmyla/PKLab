use super::read::{in_battle, Ram};
use super::Game;
use crate::console::Console;

const OBJECTS: [u32; 2] = [0xD4D6, 0xD1FD];
const FIRST_GAP: u32 = 99;

struct Step {
    at: (u8, u8),
    frame: u32,
    gap: u32,
}

#[derive(Default)]
pub(super) struct Look {
    frame: u32,
    object: Option<u32>,
    step: Option<Step>,
    seen: Option<[u8; 3]>,
}

fn stands_at(ram: &mut Ram, object: u32, (x, y): (u8, u8)) -> bool {
    let found: [u8; 2] = ram.bytes(object + 0x10);
    found.map(u16::from) == [x, y].map(|value| u16::from(value) + 4)
}

impl Look {
    pub fn seen(&self) -> Option<[u8; 3]> {
        self.seen
    }

    fn sprite(&mut self, ram: &mut Ram, at: (u8, u8)) -> (u8, u8) {
        self.object = self
            .object
            .filter(|object| stands_at(ram, *object, at))
            .or_else(|| {
                let mut known = OBJECTS.into_iter();
                known.find(|object| stands_at(ram, *object, at) && ram.u8(*object) > 0)
            });
        self.object.map_or((0, 0), |object| {
            let face = (ram.u8(object + 8) & 0x0C) / 4 + 1;
            (ram.u8(object), face)
        })
    }

    pub fn follow(&mut self, console: &mut dyn Console) {
        self.frame = self.frame.wrapping_add(1);
        self.seen = None;
        let Some(game) = Game::detect(console) else {
            return;
        };
        let layout = game.layout();
        let ram = &mut Ram(console);
        if in_battle(ram, layout) || ram.u8(layout.party) == 0 {
            return;
        }
        let at = (ram.u8(layout.map + 3), ram.u8(layout.map + 2));
        let (sprite, face) = self.sprite(ram, at);
        let frame = self.frame;
        let since = |step: &Step| frame.wrapping_sub(step.frame);
        let step = match self.step.take() {
            Some(step) if step.at == at => step,
            before => Step {
                at,
                frame,
                gap: before.as_ref().map_or(FIRST_GAP, since),
            },
        };
        let walking = since(&step) <= 20 && step.gap <= 11;
        self.step = Some(step);
        self.seen = Some([sprite, face, u8::from(walking)]);
    }
}
