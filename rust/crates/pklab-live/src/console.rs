use pklab_emu::{gb::GameBoy, gba::GameBoyAdvance, Emulator};

pub trait Console {
    fn frame_count(&self) -> u32;
    fn read(&mut self, address: u32, out: &mut [u8]);
    fn write(&mut self, address: u32, data: &[u8]);
    fn load16(&mut self, address: u32) -> u16 {
        let mut out = [0; 2];
        self.read(address & !1, &mut out);
        u16::from_le_bytes(out)
    }
    fn load32(&mut self, address: u32) -> u32 {
        let mut out = [0; 4];
        self.read(address & !3, &mut out);
        u32::from_le_bytes(out).rotate_right((address & 3) * 8)
    }
    fn read_work_ram(&mut self, address: u32, out: &mut [u8]) {
        self.read(address, out);
    }
    fn write_work_ram(&mut self, address: u32, data: &[u8]) {
        self.write(address, data);
    }
    fn read_rom(&mut self, offset: usize, out: &mut [u8]);
    fn write_rom(&mut self, offset: usize, data: &[u8]);
    fn read_save(&mut self, _offset: usize, _out: &mut [u8]) -> bool {
        false
    }
    fn write_save(&mut self, _offset: usize, _data: &[u8]) -> bool {
        false
    }
}

fn copy_from(source: &[u8], offset: usize, out: &mut [u8]) {
    let found = source.get(offset..).unwrap_or_default();
    let mut bytes = found.iter().copied().chain(std::iter::repeat(0));
    out.fill_with(|| bytes.next().unwrap_or_default());
}

fn copy_into(target: &mut [u8], offset: usize, data: &[u8]) {
    for (byte, value) in target.iter_mut().skip(offset).zip(data) {
        *byte = *value;
    }
}

const FIXED_BANK: i32 = 1;

impl Console for GameBoy {
    fn frame_count(&self) -> u32 {
        self.0.video.frame_counter
    }

    fn read(&mut self, address: u32, out: &mut [u8]) {
        Emulator::read(self, address, out);
    }

    fn write(&mut self, address: u32, data: &[u8]) {
        Emulator::write(self, address, data);
    }

    fn read_work_ram(&mut self, address: u32, out: &mut [u8]) {
        for (at, byte) in (address..).zip(out) {
            *byte = self.0.view8(at as u16, FIXED_BANK);
        }
    }

    fn write_work_ram(&mut self, address: u32, data: &[u8]) {
        for (at, byte) in (address..).zip(data) {
            self.0.patch8(at as u16, *byte, None, FIXED_BANK);
        }
    }

    fn read_rom(&mut self, offset: usize, out: &mut [u8]) {
        copy_from(&self.0.memory.rom, offset, out);
    }

    fn write_rom(&mut self, offset: usize, data: &[u8]) {
        copy_into(&mut self.0.memory.rom, offset, data);
    }

    fn read_save(&mut self, offset: usize, out: &mut [u8]) -> bool {
        let found = self.0.memory.sram.get(offset..offset + out.len());
        found.is_some_and(|found| {
            out.copy_from_slice(found);
            true
        })
    }

    fn write_save(&mut self, offset: usize, data: &[u8]) -> bool {
        let cells = self.0.memory.sram.get_mut(offset..offset + data.len());
        cells.is_some_and(|cells| {
            cells.copy_from_slice(data);
            true
        })
    }
}

impl Console for GameBoyAdvance {
    fn frame_count(&self) -> u32 {
        self.0.video.frame_counter
    }

    fn read(&mut self, address: u32, out: &mut [u8]) {
        for (i, byte) in out.iter_mut().enumerate() {
            *byte = self.0.load8(address.wrapping_add(i as u32), &mut 0) as u8;
        }
    }

    fn load16(&mut self, address: u32) -> u16 {
        self.0.load16(address, &mut 0) as u16
    }

    fn load32(&mut self, address: u32) -> u32 {
        self.0.load32(address, &mut 0)
    }

    fn write(&mut self, address: u32, data: &[u8]) {
        Emulator::write(self, address, data);
    }

    fn read_rom(&mut self, offset: usize, out: &mut [u8]) {
        copy_from(&self.0.memory.rom, offset, out);
    }

    fn write_rom(&mut self, offset: usize, data: &[u8]) {
        copy_into(&mut self.0.memory.rom, offset, data);
    }
}
