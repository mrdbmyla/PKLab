use crate::{cpu::Engine, emu::Emu, utils::mem_prelude::*};

pub fn div(numer: u32, denom: u32) -> (u32, u32, u32) {
    if denom == 0 {
        // This would get stuck
        (0, numer, 0)
    } else {
        let quot = (numer as i32).wrapping_div(denom as i32);
        let rem = (numer as i32).wrapping_rem(denom as i32);
        (quot as u32, rem as u32, quot.unsigned_abs())
    }
}

pub fn sqrt(mut input: u32) -> u32 {
    let mut bit = 1 << 30;
    let mut result = 0;
    while bit > input {
        bit >>= 2;
    }
    while bit != 0 {
        if input >= result + bit {
            input -= result + bit;
            result = (result >> 1) + bit;
        } else {
            result >>= 1;
        }
        bit >>= 2;
    }
    result
}

static CRC_TABLE: [u16; 16] = [
    0x0000, 0xCC01, 0xD801, 0x1400, 0xF001, 0x3C00, 0x2800, 0xE401, 0xA001, 0x6C00, 0x7800, 0xB401,
    0x5000, 0x9C01, 0x8801, 0x4400,
];

pub fn crc16(init: u32, len: u32, r3: u32, mut f: impl FnMut() -> u16) -> (u32, u32) {
    let mut crc = init as u16;
    let mut value = r3;
    for _ in 0..len {
        value = f() as u32;
        for shift in (0..16).step_by(4) {
            let crc_xor = CRC_TABLE[crc as usize & 0xF];
            crc = crc >> 4 ^ crc_xor ^ CRC_TABLE[(value >> shift & 0xF) as usize];
        }
    }
    (crc as u32, value)
}

pub fn is_debugger<E: Engine, const ADDR: usize>(emu: &Emu<E>) -> (u32, u32, u32) {
    emu.main_mem().write_le::<u16>(
        ADDR & emu.main_mem_mask().get() as usize,
        emu.is_debugger() as u16,
    );
    (
        emu.is_debugger() as u32,
        (emu.is_debugger() as u32) << 2,
        0x027F_FFE0,
    )
}

pub trait Memory {
    fn read_8(&mut self, addr: u32) -> u8;
    fn write_8(&mut self, addr: u32, value: u8);
    fn write_16(&mut self, addr: u32, value: u16);
    fn write_32(&mut self, addr: u32, value: u32);

    fn read_16(&mut self, addr: u32) -> u16 {
        u16::from_le_bytes([self.read_8(addr), self.read_8(addr.wrapping_add(1))])
    }
    fn read_32(&mut self, addr: u32) -> u32 {
        self.read_16(addr) as u32 | (self.read_16(addr.wrapping_add(2)) as u32) << 16
    }
}

pub fn bit_unpack(m: &mut impl Memory, mut src: u32, mut dst: u32, info: u32) {
    let len = m.read_16(info);
    let src_width = m.read_8(info.wrapping_add(2)) as u32;
    let dst_width = m.read_8(info.wrapping_add(3)) as u32;
    let offset = m.read_32(info.wrapping_add(4));
    if !matches!(src_width, 1 | 2 | 4 | 8) || !matches!(dst_width, 1 | 2 | 4 | 8 | 16 | 32) {
        return;
    }
    let (mut out, mut filled) = (0, 0);
    for _ in 0..len {
        let byte = m.read_8(src) as u32;
        src = src.wrapping_add(1);
        for shift in (0..8).step_by(src_width as usize) {
            let mut value = byte >> shift & ((1 << src_width) - 1);
            if value != 0 || offset >> 31 != 0 {
                value = value.wrapping_add(offset & 0x7FFF_FFFF);
            }
            out |= value << filled;
            filled += dst_width;
            if filled == 32 {
                m.write_32(dst, out);
                dst = dst.wrapping_add(4);
                (out, filled) = (0, 0);
            }
        }
    }
}

pub fn lz77_write_8(m: &mut impl Memory, mut src: u32, mut dst: u32) {
    let mut remaining = m.read_32(src) >> 8;
    src = src.wrapping_add(4);
    while remaining != 0 {
        let flags = m.read_8(src);
        src = src.wrapping_add(1);
        for bit in (0..8).rev() {
            if remaining == 0 {
                break;
            }
            if flags >> bit & 1 == 0 {
                let value = m.read_8(src);
                m.write_8(dst, value);
                src = src.wrapping_add(1);
                dst = dst.wrapping_add(1);
                remaining -= 1;
            } else {
                let (a, b) = (m.read_8(src) as u32, m.read_8(src.wrapping_add(1)) as u32);
                src = src.wrapping_add(2);
                let distance = ((a & 0xF) << 8 | b) + 1;
                for _ in 0..((a >> 4) + 3).min(remaining) {
                    let value = m.read_8(dst.wrapping_sub(distance));
                    m.write_8(dst, value);
                    dst = dst.wrapping_add(1);
                    remaining -= 1;
                }
            }
        }
    }
}

pub fn rl_write_8(m: &mut impl Memory, mut src: u32, mut dst: u32) {
    let mut remaining = m.read_32(src) >> 8;
    src = src.wrapping_add(4);
    while remaining != 0 {
        let flags = m.read_8(src) as u32;
        src = src.wrapping_add(1);
        let run = flags & 0x80 != 0;
        for _ in 0..((flags & 0x7F) + if run { 3 } else { 1 }).min(remaining) {
            let value = m.read_8(src);
            m.write_8(dst, value);
            dst = dst.wrapping_add(1);
            remaining -= 1;
            if !run {
                src = src.wrapping_add(1);
            }
        }
        if run {
            src = src.wrapping_add(1);
        }
    }
}

pub fn diff_8_write_8(m: &mut impl Memory, src: u32, dst: u32) {
    let mut value = 0_u8;
    for i in 0..m.read_32(src) >> 8 {
        value = value.wrapping_add(m.read_8(src.wrapping_add(4 + i)));
        m.write_8(dst.wrapping_add(i), value);
    }
}

pub fn diff_16(m: &mut impl Memory, src: u32, dst: u32) {
    let mut value = 0_u16;
    for i in (0..m.read_32(src) >> 8 & !1).step_by(2) {
        value = value.wrapping_add(m.read_16(src.wrapping_add(4 + i)));
        m.write_16(dst.wrapping_add(i), value);
    }
}
