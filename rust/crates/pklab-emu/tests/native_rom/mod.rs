use super::Build;
use sha2::{Digest, Sha256};
use std::fs::write;
use std::path::{Path, PathBuf};
use zakuro_fs::testing::ncch;

pub const TITLE: u64 = 0x0004_0000_0FF3_DE02;
pub const CODE: u32 = 0x0010_0000;
pub const HOLE: u32 = CODE + 32;
pub const RODATA: u32 = CODE + 0x1000;
pub const DATA: u32 = CODE + 0x2000;
pub const BSS: u32 = CODE + 0x3000;
pub const COUNT: [u32; 8] = [
    0xE59F_2014,
    0xE592_1000,
    0xE281_1001,
    0xE582_1000,
    0xEAFF_FFFB,
    0xE1A0_0000,
    0xE1A0_0000,
    0x0FFF_FF00,
];
const SEGMENTS: [[u32; 3]; 3] = [[CODE, 1, 32], [RODATA, 1, 16], [DATA, 1, 16]];
const BSS_SIZE: u32 = 0x2000;

pub fn code() -> Vec<u8> {
    let mut code = vec![0; 0x3000];
    for (at, word) in COUNT.iter().enumerate() {
        code[at * 4..][..4].copy_from_slice(&word.to_le_bytes());
    }
    code[0x1000..0x1010].fill(0xA5);
    code[0x2000..0x2010].fill(0x5A);
    code
}

pub fn rom_of(folder: &Path, code: &[u8]) -> PathBuf {
    let mut image = ncch(TITLE, Some(code), &[]);
    let [text, rodata, data] = SEGMENTS.map(|segment| segment.map(u32::to_le_bytes).concat());
    for (at, bytes) in [(0x210, text), (0x220, rodata), (0x230, data)] {
        image[at..at + 12].copy_from_slice(&bytes);
    }
    image[0x23C..0x240].copy_from_slice(&BSS_SIZE.to_le_bytes());
    let path = folder.join("game.3ds");
    write(&path, image).unwrap();
    path
}

pub fn build_of(code: &[u8]) -> Build {
    let [text, rodata, data] = SEGMENTS;
    Build {
        title: TITLE,
        text,
        rodata,
        data,
        bss: BSS_SIZE,
        code_size: code.len() as u32,
        sha256: Sha256::digest(code).into(),
        words: &[(CODE, 0xE59F_2014), (CODE + 28, 0x0FFF_FF00)],
    }
}

pub fn build() -> Build {
    build_of(&code())
}
