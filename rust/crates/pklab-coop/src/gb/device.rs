use pklab_emu::{gb::GameBoy, gba::GameBoyAdvance};
use pklab_live::console::Console;

const COLOR_OBJECTS: usize = 32;
const ADVANCE_OBJECTS: usize = 0x200;

pub trait Device: Console {
    fn video_ram(&self) -> &[u8];
    fn objects(&self) -> &[u8];
    fn register(&mut self, offset: u16) -> u16;
    fn object_color(&self, index: usize) -> u16;
}

pub(super) fn half(bytes: &[u8], at: usize) -> u16 {
    let pair = bytes.get(at..at + 2).and_then(|pair| pair.try_into().ok());
    u16::from_le_bytes(pair.unwrap_or_default())
}

pub(super) fn byte(console: &mut dyn Device, at: u32) -> u8 {
    let mut out = [0];
    console.read(at, &mut out);
    let [byte] = out;
    byte
}

pub(super) fn work_byte(console: &mut dyn Device, at: u32) -> u8 {
    let mut out = [0];
    console.read_work_ram(at, &mut out);
    let [byte] = out;
    byte
}

impl Device for GameBoy {
    fn video_ram(&self) -> &[u8] {
        &self.0.video.vram
    }

    fn objects(&self) -> &[u8] {
        &self.0.video.oam
    }

    fn register(&mut self, offset: u16) -> u16 {
        u16::from(byte(self, 0xFF00 | u32::from(offset)))
    }

    fn object_color(&self, index: usize) -> u16 {
        let color = self.0.video.palette.get(COLOR_OBJECTS + index);
        color.copied().unwrap_or_default()
    }
}

impl Device for GameBoyAdvance {
    fn video_ram(&self) -> &[u8] {
        &self.0.video.vram
    }

    fn objects(&self) -> &[u8] {
        &self.0.video.oam
    }

    fn register(&mut self, offset: u16) -> u16 {
        self.0.view16(0x0400_0000 | u32::from(offset))
    }

    fn object_color(&self, index: usize) -> u16 {
        half(&self.0.video.palette, ADVANCE_OBJECTS + 2 * index)
    }
}
