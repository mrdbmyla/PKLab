use super::field::{Field, Mem};
use pklab_live::nds::{MainRam, BASE};

pub const FRAME_CALL: u32 = 0x0200_5342;
pub const SCRATCH: u32 = 0x0200_3000;
pub const COMPARE: u32 = SCRATCH + 0x80;
pub const SYSTEM_SLOT: u32 = SCRATCH + 0xFC;
pub const REQUEST: u32 = SCRATCH + 0x100;
pub const PAYLOAD: u32 = REQUEST + 0x24;
pub const ACTOR_SCRATCH: usize = 0x160;
pub const STORY_SCRATCH: usize = 0x800;
pub const ORIGINAL_CALL: [u8; 4] = [0x0E, 0xF0, 0x6F, 0xF8];
pub const PARTNER_CALL: [u8; 4] = [0xFD, 0xF7, 0x5D, 0xFE];
pub const COMPARE_STORE: [u8; 36] = [
    0xF0, 0xB5, 0x03, 0x00, 0x14, 0x00, 0xE0, 0xCB, 0x2F, 0x68, 0xB7, 0x42, 0x07, 0xD1, 0x01, 0x3C,
    0xF9, 0xD1, 0xE0, 0xC8, 0x2F, 0x60, 0x01, 0x3A, 0xFB, 0xD1, 0x01, 0x20, 0xF0, 0xBD, 0x00, 0x20,
    0xF0, 0xBD, 0xC0, 0x46,
];
const HEAD: [u8; 18] = [
    0x08, 0xB5, 0x3F, 0xB4, 0x13, 0x4C, 0x25, 0x68, 0x01, 0x2D, 0x1E, 0xD1, 0x12, 0x48, 0x00, 0x68,
    0x00, 0x28,
];
const FIXED_HEAD: [u8; 20] = [
    0x08, 0xB5, 0x3F, 0xB4, 0x13, 0x4C, 0x25, 0x68, 0x01, 0x2D, 0x1F, 0xD1, 0x12, 0x48, 0x00, 0x68,
    0x00, 0x68, 0x00, 0x28,
];
const BODY: [u8; 60] = [
    0x18, 0xD0, 0x40, 0x69, 0xE1, 0x69, 0x88, 0x42, 0x14, 0xD1, 0xE8, 0x30, 0x00, 0x68, 0x21, 0x6A,
    0x88, 0x42, 0x0F, 0xD1, 0x04, 0x25, 0x25, 0x60, 0x60, 0x68, 0xA1, 0x68, 0xE2, 0x68, 0x23, 0x69,
    0x98, 0x47, 0x60, 0x61, 0xA0, 0x69, 0x00, 0x28, 0x02, 0xD0, 0x01, 0x38, 0x61, 0x68, 0x48, 0x85,
    0x02, 0x25, 0x00, 0xE0, 0x03, 0x25, 0x25, 0x60, 0x3F, 0xBC, 0x10, 0xF0,
];
const TAIL: [u8; 10] = [0xEA, 0xF9, 0x08, 0xBD, 0xC0, 0x46, 0x00, 0x31, 0x00, 0x02];
const FIXED_TAIL: [u8; 8] = [0xE9, 0xF9, 0x08, 0xBD, 0x00, 0x31, 0x00, 0x02];
const QUIET: u8 = 3;
const PATIENCE: u32 = 60;

const WAITING: u32 = 1;
const DONE: u32 = 2;
const REFUSED: u32 = 3;
const RUNNING: u32 = 4;

pub type Fault = &'static str;
pub type Scene = (u32, u32);

const BAD_ADDRESS: Fault = "Invalid DS address";

enum Stage {
    Free,
    Clearing(u8),
    Called(u32),
}

pub struct Call<'a> {
    pub scene: Scene,
    pub function: u32,
    pub actor: u32,
    pub payload: &'a [u8],
    pub direction: u32,
    pub scratch: usize,
}

pub struct Hook {
    pub field: Field,
    fixed: bool,
    installed: bool,
    dirty: usize,
    stage: Stage,
}

fn fixed_code() -> Vec<u8> {
    let slot = SYSTEM_SLOT.to_le_bytes();
    let mut code = [&FIXED_HEAD[..], &BODY, &FIXED_TAIL, &slot].concat();
    code.resize((COMPARE - SCRATCH) as usize, 0);
    code.extend(COMPARE_STORE);
    code
}

fn live_code(system: u32) -> Vec<u8> {
    [&HEAD[..], &BODY, &TAIL, &system.to_le_bytes()].concat()
}

pub fn word(ram: &dyn MainRam, at: u32) -> Result<u32, Fault> {
    Mem(ram.bytes()).u32(at).ok_or(BAD_ADDRESS)
}

fn write(ram: &mut dyn MainRam, at: u32, data: &[u8]) -> Result<(), Fault> {
    Mem(ram.bytes()).bytes(at, data.len()).ok_or(BAD_ADDRESS)?;
    ram.write((at - BASE) as usize, data);
    Ok(())
}

fn command(words: [u32; 9], payload: &[u8]) -> Vec<u8> {
    let words = words.iter().flat_map(|word| word.to_le_bytes());
    words.chain(payload.iter().copied()).collect()
}

impl Hook {
    pub fn new(field: Field, fixed: bool) -> Self {
        Self {
            field,
            fixed,
            installed: false,
            dirty: ACTOR_SCRATCH,
            stage: Stage::Free,
        }
    }

    pub fn is_free(&self) -> bool {
        matches!(self.stage, Stage::Free)
    }

    fn code(&self) -> Option<Vec<u8>> {
        let system = self.field.system?;
        Some(if self.fixed {
            fixed_code()
        } else {
            live_code(system)
        })
    }

    fn holds_code(&self, ram: &dyn MainRam) -> bool {
        let code = self.code();
        code.is_some_and(|code| Mem(ram.bytes()).starts(SCRATCH, &code))
    }

    pub fn resident(&self, ram: &dyn MainRam) -> bool {
        Mem(ram.bytes()).starts(FRAME_CALL, &PARTNER_CALL) && self.holds_code(ram)
    }

    pub fn is_busy(&self, ram: &dyn MainRam) -> bool {
        (self.installed || self.resident(ram))
            && matches!(word(ram, REQUEST), Ok(WAITING | RUNNING))
    }

    pub fn clear(&mut self, ram: &mut dyn MainRam) -> Result<bool, Fault> {
        if self.fixed {
            return Ok(true);
        }
        self.installed |= self.resident(ram);
        if !self.installed {
            return Ok(true);
        }
        if !self.holds_code(ram) {
            self.installed = false;
            return Ok(true);
        }
        if Mem(ram.bytes()).starts(FRAME_CALL, &PARTNER_CALL) {
            write(ram, FRAME_CALL, &ORIGINAL_CALL)?;
        } else if !Mem(ram.bytes()).starts(FRAME_CALL, &ORIGINAL_CALL) {
            return Ok(true);
        }
        match word(ram, REQUEST)? {
            WAITING => write(ram, REQUEST, &[0; 4])?,
            RUNNING => return Ok(true),
            _ => {}
        }
        self.stage = Stage::Clearing(QUIET);
        Ok(false)
    }

    pub fn step(&mut self, ram: &mut dyn MainRam) -> Option<Result<u32, Fault>> {
        match self.stage {
            Stage::Free => None,
            Stage::Clearing(images) if images > 1 => {
                self.stage = Stage::Clearing(images - 1);
                None
            }
            Stage::Clearing(_) => {
                self.stage = Stage::Free;
                self.wipe(ram).err().map(Err)
            }
            Stage::Called(images) => {
                let found = self.answer(ram, images)?;
                self.stage = Stage::Free;
                Some(match self.clear(ram) {
                    Ok(_) => found,
                    Err(fault) => Err(fault),
                })
            }
        }
    }

    fn answer(&mut self, ram: &mut dyn MainRam, images: u32) -> Option<Result<u32, Fault>> {
        match word(ram, REQUEST) {
            Err(fault) => Some(Err(fault)),
            Ok(DONE) => Some(word(ram, REQUEST + 20)),
            Ok(REFUSED) => Some(Err("The White 2 scene changed")),
            Ok(_) if images < PATIENCE => {
                self.stage = Stage::Called(images + 1);
                None
            }
            Ok(status) => {
                if self.fixed && status == WAITING && self.resident(ram) {
                    let _ = write(ram, REQUEST, &[0; 4]);
                }
                Some(Err("The White 2 frame hook did not finish"))
            }
        }
    }

    fn wipe(&mut self, ram: &mut dyn MainRam) -> Result<(), Fault> {
        if matches!(word(ram, REQUEST)?, WAITING | RUNNING) {
            return Ok(());
        }
        if self.holds_code(ram) {
            write(ram, SCRATCH, &vec![0; self.dirty])?;
        }
        self.installed = false;
        Ok(())
    }

    fn untouched(&self, ram: &dyn MainRam, scratch: usize) -> bool {
        let mem = Mem(ram.bytes());
        !self.installed
            && mem.starts(FRAME_CALL, &ORIGINAL_CALL)
            && mem.starts(SCRATCH, &vec![0; scratch])
    }

    fn same_field(&self, ram: &dyn MainRam, field: u32) -> Result<bool, Fault> {
        let Some(system) = self.field.system else {
            return Ok(false);
        };
        Ok(word(ram, word(ram, system)?.wrapping_add(0x14))? == field)
    }

    fn intact(&self, ram: &dyn MainRam, function: u32) -> bool {
        const SPAWN: [u8; 28] = [
            0x08, 0xB5, 0x00, 0x23, 0xFF, 0xF7, 0xAE, 0xFF, 0x08, 0xBD, 0x00, 0x00, 0xF0, 0xB5,
            0x89, 0xB0, 0x07, 0x1C, 0x0D, 0x1C, 0x14, 0x1C, 0x00, 0xA8, 0x00, 0x21, 0x24, 0x22,
        ];
        const MOVE: [u8; 14] = [
            0x70, 0xB5, 0x0C, 0x1C, 0x21, 0x68, 0x16, 0x1C, 0x0A, 0x11, 0xD1, 0x12, 0x09, 0x0D,
        ];
        const REMOVE: [u8; 28] = [
            0x10, 0xB5, 0x04, 0x1C, 0x88, 0x30, 0x00, 0x68, 0x00, 0xF0, 0x34, 0xFD, 0x00, 0x28,
            0x07, 0xD0, 0x20, 0x1C, 0x90, 0x30, 0x00, 0x68, 0x81, 0x68, 0x00, 0x29, 0x01, 0xD0,
        ];
        let rom = &self.field.rom;
        let signature: &[u8] = match function as usize {
            at if at == rom.spawn => &SPAWN,
            at if at == rom.move_ => &MOVE,
            at if at == rom.remove => &REMOVE,
            _ => return false,
        };
        Mem(ram.bytes()).starts(function & !1, signature)
    }

    pub fn call(&mut self, ram: &mut dyn MainRam, call: &Call) -> Result<bool, Fault> {
        if !self.clear(ram)? {
            return Ok(false);
        }
        if call.payload.len() > call.scratch - (PAYLOAD - SCRATCH) as usize {
            return Err("White 2 command is too large");
        }
        if self.fixed {
            if !self.resident(ram) || !matches!(word(ram, REQUEST)?, 0 | DONE | REFUSED) {
                return Err("The BW2 static frame hook is unavailable");
            }
        } else if !self.untouched(ram, call.scratch) {
            return Err("The White 2 frame hook is unavailable");
        }
        if !self.same_field(ram, call.scene.0)? {
            return Err("The BW2 system pointer changed");
        }
        let store = (if self.fixed { COMPARE } else { PAYLOAD }) | 1;
        if call.function != store && !self.intact(ram, call.function) {
            return Err("The BW2 actor routine changed");
        }
        let words = [
            0,
            call.actor,
            PAYLOAD,
            call.direction,
            call.function,
            0,
            0,
            call.scene.0,
            call.scene.1,
        ];
        self.enter(ram, call.scratch)?;
        write(ram, REQUEST, &command(words, call.payload))?;
        if !self.fixed {
            write(ram, FRAME_CALL, &PARTNER_CALL)?;
        }
        write(ram, REQUEST, &WAITING.to_le_bytes())?;
        self.stage = Stage::Called(0);
        Ok(true)
    }

    fn enter(&mut self, ram: &mut dyn MainRam, scratch: usize) -> Result<(), Fault> {
        let system = self.field.system.ok_or("The BW2 system pointer changed")?;
        if self.fixed {
            return write(ram, SYSTEM_SLOT, &system.to_le_bytes());
        }
        write(ram, SCRATCH, &live_code(system))?;
        self.installed = true;
        self.dirty = scratch;
        Ok(())
    }

    pub fn store(
        &mut self,
        ram: &mut dyn MainRam,
        scene: Scene,
        records: &[[u32; 3]],
    ) -> Result<bool, Fault> {
        let records = records.iter().flatten().flat_map(|word| word.to_le_bytes());
        let (function, actor, payload) = if self.fixed {
            (COMPARE | 1, PAYLOAD, records.collect::<Vec<u8>>())
        } else {
            let payload = COMPARE_STORE.into_iter().chain(records).collect();
            (PAYLOAD | 1, PAYLOAD + COMPARE_STORE.len() as u32, payload)
        };
        let head = if self.fixed { 0 } else { COMPARE_STORE.len() };
        self.call(
            ram,
            &Call {
                scene,
                function,
                actor,
                payload: &payload,
                direction: ((payload.len() - head) / 12) as u32,
                scratch: STORY_SCRATCH,
            },
        )
    }

    fn install_move(&mut self, ram: &mut dyn MainRam) -> Result<bool, Fault> {
        let changed = "The BW2 actor routine changed";
        let intact = self.intact(ram, self.field.rom.move_ as u32);
        if self.fixed {
            return Ok(self.resident(ram) && intact);
        }
        let known = self.holds_code(ram);
        let calls = Mem(ram.bytes()).starts(FRAME_CALL, &PARTNER_CALL);
        let original = Mem(ram.bytes()).starts(FRAME_CALL, &ORIGINAL_CALL);
        if !self.installed && known && (calls || original) {
            if !intact {
                return Err(changed);
            }
            self.installed = true;
        }
        if self.installed && calls {
            return Ok(known);
        }
        if !self.clear(ram)? || !self.untouched(ram, ACTOR_SCRATCH) {
            return Ok(false);
        }
        if !intact {
            return Err(changed);
        }
        self.enter(ram, ACTOR_SCRATCH)?;
        write(ram, FRAME_CALL, &PARTNER_CALL)?;
        Ok(true)
    }

    pub fn queue_move(
        &mut self,
        ram: &mut dyn MainRam,
        scene: Scene,
        actor: u32,
        pose: Move,
        queued: &mut Option<Move>,
    ) -> Result<bool, Fault> {
        const NATIVE: [u32; 3] = [0, 3, 10];
        if !self.same_field(ram, scene.0)? || !self.install_move(ram)? {
            return Ok(false);
        }
        match word(ram, REQUEST)? {
            DONE if *queued == Some(pose) => return Ok(true),
            0 | DONE | REFUSED => {}
            _ => return Ok(false),
        }
        let gait = NATIVE.get(usize::from(pose.gait)).copied().unwrap_or(0);
        let words = [
            0,
            actor,
            PAYLOAD,
            pose.facing.into(),
            self.field.rom.move_ as u32,
            0,
            gait + 1,
            scene.0,
            scene.1,
        ];
        let place: Vec<u8> = [pose.x, pose.height, pose.z]
            .iter()
            .flat_map(|value| value.to_le_bytes())
            .collect();
        if self.fixed {
            let system = self.field.system.unwrap_or_default();
            write(ram, SYSTEM_SLOT, &system.to_le_bytes())?;
        }
        write(ram, REQUEST, &command(words, &place))?;
        write(ram, REQUEST, &WAITING.to_le_bytes())?;
        *queued = Some(pose);
        Ok(true)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Move {
    pub x: i32,
    pub height: i32,
    pub z: i32,
    pub facing: u8,
    pub gait: u8,
}
