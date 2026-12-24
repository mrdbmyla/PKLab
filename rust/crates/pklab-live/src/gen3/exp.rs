use super::Reader;
use crate::bytes::{find, u16_at};
use crate::console::Console;
use crate::request::Answer;

const SEARCHED: usize = 0x80000;
const MARGIN: usize = 0x400;
const LOOP_START: &[u8] = &[0x19, 0x2C, 0x00, 0xD1, 0x01, 0x36, 0x01, 0x37, 0x05, 0x2F];
const LOOP_END: &[u8] = &[0x19, 0x2C, 0x05, 0xD1];

pub(super) struct Site {
    at: usize,
    off: u16,
    on: u16,
}

fn aligned(at: usize) -> usize {
    (at + 4) & !3
}

fn literal(rom: &[u8], at: usize) -> Option<usize> {
    let code = u16_at(rom, at)?;
    (code & 0xF800 == 0x4800).then(|| aligned(at) + usize::from(code & 0xFF) * 4)
}

fn load_r1(at: usize, literal: usize) -> u16 {
    0x4900 | (literal.wrapping_sub(aligned(at)) >> 2) as u16
}

fn branch(at: usize, to: usize) -> u16 {
    0xE000 | (to.wrapping_sub(at + 4) >> 1) as u16 & 0x7FF
}

fn call_target(rom: &[u8], at: usize) -> Option<usize> {
    let (high, low) = (u16_at(rom, at)?, u16_at(rom, at + 2)?);
    if high & 0xF800 != 0xF000 || low & 0xF800 != 0xF800 {
        return None;
    }
    let offset = isize::from(high as i16 & 0x7FF) << 12 | isize::from(low as i16 & 0x7FF) << 1;
    let back = if offset >= 0x40_0000 { 0x80_0000 } else { 0 };
    Some((at + 4).wrapping_add_signed(offset - back))
}

fn call(at: usize, to: usize) -> [u16; 2] {
    let offset = to.wrapping_sub(at + 4);
    [
        0xF000 | (offset >> 12) as u16 & 0x7FF,
        0xF800 | (offset >> 1) as u16 & 0x7FF,
    ]
}

struct Patch<'a> {
    rom: &'a [u8],
    at: usize,
    sites: Vec<Site>,
}

impl Patch<'_> {
    fn put(&mut self, at: usize, on: u16) -> Option<()> {
        let off = u16_at(self.rom, at)?;
        self.sites.push(Site { at, off, on });
        Some(())
    }

    fn emit(&mut self, code: u16) -> Option<()> {
        self.put(self.at, code)?;
        self.at += 2;
        Some(())
    }
}

fn find_sites(rom: &[u8]) -> Option<Vec<Site>> {
    let head = rom.get(..SEARCHED)?;
    let start = find(head, LOOP_START, 0)?;
    let old = u16_at(rom, start + 0x112)? == 0x2C19;
    let (site, entry, ok) = if old {
        (start + 0x112, start.checked_sub(0x2C)?, start + 0x13C)
    } else {
        (start + 0x106, start.checked_sub(0x34)?, start + 0x12C)
    };
    let end = find(head, LOOP_END, start + 0x140)?;
    let get_mon = call_target(rom, entry + 4)?;
    let expected = end - start <= 0x240
        && u16_at(rom, site)? == 0x2C19
        && u16_at(rom, site + 2)? & 0xFF00 == 0xD000
        && u16_at(rom, entry)? == 0x1C20
        && u16_at(rom, entry + 2)? == 0x210C;
    if !expected {
        return None;
    }
    let mut patch = Patch {
        rom,
        at: entry + 2,
        sites: vec![],
    };
    patch.put(entry, branch(entry, start + 4))?;
    patch.put(start + 4, 0x2601)?;
    let party = if old {
        patch.emit(load_r1(patch.at, literal(rom, ok)?))?;
        patch.emit(0x1868)?;
        patch.emit(0x7801)?;
        literal(rom, ok + 0xA)?
    } else {
        patch.emit(0x6828)?;
        patch.emit(0x7C01)?;
        literal(rom, ok + 8)?
    };
    patch.emit(0x2064)?;
    patch.emit(0x4348)?;
    patch.emit(load_r1(patch.at, party))?;
    patch.emit(0x1840)?;
    patch.emit(0x212D)?;
    for half in call(patch.at, get_mon) {
        patch.emit(half)?;
    }
    if old {
        patch.emit(branch(patch.at, entry + 0x24))?;
        patch.at = entry + 0x24;
    }
    patch.emit(0x2800)?;
    patch.emit(0xD100)?;
    patch.emit(branch(patch.at, ok))?;
    patch.emit(branch(patch.at, site + 4))?;
    patch.put(end + 2, 0x46C0)?;
    patch.put(site, branch(site, entry + 2))?;
    Some(patch.sites)
}

fn rom16(console: &mut dyn Console, at: usize) -> u16 {
    let mut out = [0; 2];
    console.read_rom(at, &mut out);
    u16::from_le_bytes(out)
}

impl Reader {
    fn sites(&mut self, console: &mut dyn Console) -> Option<&[Site]> {
        let sites = self.exp_sites.get_or_insert_with(|| {
            let mut rom = vec![0; SEARCHED + MARGIN];
            console.read_rom(0, &mut rom);
            find_sites(&rom)
        });
        sites.as_deref()
    }

    pub(super) fn exp_all_on(&mut self, console: &mut dyn Console) -> bool {
        let first = self.sites(console).and_then(<[Site]>::first);
        first.is_some_and(|site| rom16(console, site.at) == site.on)
    }

    pub(super) fn set_exp_all(&mut self, console: &mut dyn Console, on: bool) -> Answer {
        let Some(sites) = self.sites(console) else {
            return Err("calcul d'expérience introuvable".into());
        };
        let wanted = |site: &Site| if on { site.on } else { site.off };
        for site in sites {
            console.write_rom(site.at, &wanted(site).to_le_bytes());
        }
        let mut sites = sites.iter();
        if sites.any(|site| rom16(console, site.at) != wanted(site)) {
            return Err("écriture impossible".into());
        }
        Ok(u8::from(on).to_string())
    }
}
