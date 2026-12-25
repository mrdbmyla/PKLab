use pklab_live::nds::{Game, BASE, SIZE};
use pklab_net::pose::Pose;
use pklab_rom::bw2_coop_rom::Bw2Rom;

const CARTRIDGE: u32 = 0x023F_FE0C;
const GAME_SYSTEM: u32 = 0x021D_BC9C;
const SCAN_EVERY: f64 = 0.5;
const PLAYER: u16 = 0xFF;
const LIMIT: i32 = 0x2000 << 16;
const NATIVE_RUN: u16 = 10;
const FIELD_MARKER: [u8; 20] = [
    0x40, 0x6C, 0x70, 0x47, 0x40, 0x69, 0x70, 0x47, 0x80, 0x69, 0x70, 0x47, 0xC0, 0x69, 0x70, 0x47,
    0x00, 0x6A, 0x70, 0x47,
];

#[derive(Clone, Copy)]
pub struct Mem<'a>(pub &'a [u8]);

impl<'a> Mem<'a> {
    pub fn holds(at: u32) -> bool {
        at.checked_sub(BASE).is_some_and(|at| (at as usize) < SIZE)
    }

    pub fn bytes(self, at: u32, len: usize) -> Option<&'a [u8]> {
        let start = at.checked_sub(BASE)? as usize;
        let end = start.checked_add(len).filter(|end| *end <= SIZE)?;
        self.0.get(start..end)
    }

    fn array<const N: usize>(self, at: u32) -> Option<[u8; N]> {
        self.bytes(at, N)?.try_into().ok()
    }

    pub fn u16(self, at: u32) -> Option<u16> {
        self.array(at).map(u16::from_le_bytes)
    }

    pub fn u32(self, at: u32) -> Option<u32> {
        self.array(at).map(u32::from_le_bytes)
    }

    pub fn i32(self, at: u32) -> Option<i32> {
        self.array(at).map(i32::from_le_bytes)
    }

    pub fn starts(self, at: u32, expected: &[u8]) -> bool {
        self.bytes(at, expected.len()) == Some(expected)
    }

    pub fn past(self, at: u32, offset: u32) -> Option<u32> {
        self.u32(at.checked_add(offset)?)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Active {
    pub field: u32,
    pub actor: u32,
    pub pose: Pose,
}

impl Active {
    pub fn scene(&self) -> (u32, u32) {
        (self.field, self.pose.zone as u32)
    }
}

#[derive(Clone)]
pub struct Field {
    pub rom: Bw2Rom,
    pub system: Option<u32>,
    native: bool,
    zones: u32,
    scan_at: f64,
}

fn aligned(at: u32) -> bool {
    at.is_multiple_of(4) && Mem::holds(at)
}

impl Field {
    pub fn new(rom: Bw2Rom) -> Option<Self> {
        let game = Game::of(&rom.game).filter(|game| game.is_sequel())?;
        let native = match rom.game.as_str() {
            "POKEMON W2" => b"IRDF",
            _ => b"IREF",
        };
        Some(Self {
            native: rom.code == *native,
            zones: game.zones.into(),
            rom,
            system: None,
            scan_at: f64::NEG_INFINITY,
        })
    }

    fn scan(&self, mem: Mem) -> Option<u32> {
        let word = |at: u32, offset: u32| mem.past(at, offset).unwrap_or(0);
        let mut found: Option<(u32, u32)> = None;
        let start = self.rom.field_bss as u32;
        for at in (start..start.saturating_add(self.rom.field_bss_size as u32)).step_by(4) {
            let system = word(at, 0);
            let field = word(system, 0x14);
            if !aligned(system)
                || !aligned(field)
                || word(system, 0x20) != field
                || word(field, 4) != system
                || word(field, 0xD4) != 3
            {
                continue;
            }
            let game = word(field, 8);
            if !Mem::holds(game) || word(system, 0x1C) != game {
                continue;
            }
            let (zone, player) = (word(field, 0xE8), word(field, 0x94));
            let core = word(player, 4);
            let actor = word(core, 0x1C);
            let sound = (2..self.zones).contains(&zone)
                && word(player, 0) == field
                && word(core, 8) == field
                && word(actor, 0) & 1 != 0
                && word(actor, 8) as u16 == PLAYER;
            match found {
                _ if !sound => {}
                Some((known, _)) if known != system => return None,
                Some(_) => {}
                None => found = Some((system, at)),
            }
        }
        found.map(|(_, at)| at)
    }

    pub fn read(&mut self, ram: &[u8], now: f64) -> Option<Active> {
        let mem = Mem(ram);
        if !mem.starts(CARTRIDGE, &self.rom.code)
            || !mem.starts(self.rom.field_marker as u32, &FIELD_MARKER)
        {
            return None;
        }
        if self.native {
            self.system = Some(GAME_SYSTEM);
        } else if self.system.is_none() && now >= self.scan_at {
            self.scan_at = now + SCAN_EVERY;
            self.system = self.scan(mem);
        }
        let system = mem.u32(self.system?)?;
        let field = if aligned(system) {
            mem.past(system, 0x14)?
        } else {
            0
        };
        if !aligned(field) || mem.past(system, 0x20)? != field || mem.past(field, 4)? != system {
            self.system = None;
            return None;
        }
        self.active(mem, field)
    }

    fn active(&self, mem: Mem, field: u32) -> Option<Active> {
        let zone = mem.past(field, 0xE8)?;
        if !(2..self.zones).contains(&zone) || mem.past(field, 0xD4)? != 3 {
            return None;
        }
        let player = mem.past(field, 0x94)?;
        let core = mem.past(player, 4)?;
        if mem.u32(player)? != field || mem.past(core, 8)? != field {
            return None;
        }
        let actor = mem.past(core, 0x1C)?;
        mem.bytes(actor, 0x50)?;
        let facing = mem.u16(actor + 0x18)?;
        if mem.u32(actor)? & 1 == 0 || mem.u16(actor + 8)? != PLAYER || facing > 3 {
            return None;
        }
        let place = |k: u32| mem.i32(actor + 0x44 + 4 * k);
        let (x, height, z) = (place(0)?, place(1)?, place(2)?);
        let inside =
            (0..LIMIT).contains(&x) && (0..LIMIT).contains(&z) && (-LIMIT..LIMIT).contains(&height);
        let (action, native) = (mem.u16(actor + 0x26)?, mem.u16(actor + 0x2A)?);
        let gait = match action {
            0x58..=0x5B => 2,
            _ if native == NATIVE_RUN => 2,
            0x04..=0x17 => 1,
            _ => 0,
        };
        inside.then_some(Active {
            field,
            actor,
            pose: Pose {
                zone: zone as i32,
                x,
                height,
                z,
                facing: facing as u8,
                gait: Some(gait),
                cap: None,
                battle: false,
            },
        })
    }
}
