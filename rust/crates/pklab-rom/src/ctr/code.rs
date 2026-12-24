use super::disk::Disk;
use super::romfs::partition;
use crate::bytes::{clip, off_at, put32, u16_at, u32_at, u8_at};
use crate::error::{refuse, Res, RomError};

const GROWTH_LIMIT: usize = 0x400_0000;
const AMX_MAGIC: &[u8] = b"\xe0\xf1\x0a\x0a";

pub fn blz(data: &[u8]) -> Res<Vec<u8>> {
    let foot = data.len().checked_sub(8).ok_or(RomError::Truncated)?;
    let (info, extra) = (off_at(data, foot)?, off_at(data, foot + 4)?);
    if extra > GROWTH_LIMIT {
        return Err(RomError::Truncated);
    }
    let mut out = data.to_vec();
    out.resize(data.len() + extra, 0);
    let back = |at: usize, by: usize| at.checked_sub(by).ok_or(RomError::Truncated);
    let mut src = back(data.len(), info >> 24)?;
    let end = back(data.len(), info & 0xFF_FFFF)?;
    let mut dst = out.len();
    while src > end {
        src -= 1;
        let flags = u8_at(&out, src)?;
        for bit in 0..8 {
            if src <= end {
                break;
            }
            if flags & 0x80 >> bit != 0 {
                src = back(src, 2)?;
                let pair = usize::from(u16_at(&out, src)?);
                let gap = (pair & 0xFFF) + 3;
                for _ in 0..(pair >> 12) + 3 {
                    dst = back(dst, 1)?;
                    out[dst] = u8_at(&out, dst + gap)?;
                }
            } else {
                src -= 1;
                dst = back(dst, 1)?;
                out[dst] = out[src];
            }
        }
    }
    Ok(out)
}

pub fn exefs_code(disk: &Disk) -> Res<Vec<u8>> {
    let head = disk.read(0, 0x200)?;
    let part_at = if head.get(0x100..0x104) == Some(b"NCSD") {
        partition(&head)?
    } else {
        0
    };
    let ncch = disk.read(part_at, 0x200)?;
    let flags = ncch.get(0x18F).copied().unwrap_or(0);
    if ncch.get(0x100..0x104) != Some(b"NCCH") || flags & 4 == 0 {
        return refuse("ROM 3DS non prise en charge (chiffrée ?)");
    }
    let packed = disk.read(part_at + 0x20D, 1)?.first().copied().unwrap_or(0) & 1 != 0;
    let exefs = part_at + u64::from(u32_at(&ncch, 0x1A0)?) * 0x200;
    let table = disk.read(exefs, 0x200)?;
    for i in 0..10 {
        let row = clip(&table, 16 * i, 16 * i + 16);
        if clip(row, 0, 8) == b".code\0\0\0" {
            let (at, size) = (u32_at(row, 8)?, u32_at(row, 12)?);
            let raw = disk.read(exefs + 0x200 + u64::from(at), u64::from(size))?;
            return if packed { blz(&raw) } else { Ok(raw) };
        }
    }
    refuse("code du jeu introuvable")
}

pub fn is_amx(script: &[u8]) -> bool {
    script.get(4..8) == Some(AMX_MAGIC)
}

pub fn amx_code(script: &[u8]) -> Res<Vec<u32>> {
    let size = off_at(script, 0)?;
    let (start, last) = (off_at(script, 0x0C)?, off_at(script, 0x14)?);
    let count = last.checked_sub(start).ok_or(RomError::Truncated)? / 4;
    let (mut code, mut word, mut fresh, mut at) = (Vec::new(), 0_u32, true, start);
    while code.len() < count && at < size {
        let byte = u8_at(script, at)?;
        at += 1;
        let low = u32::from(byte & 0x7F);
        word = match (fresh, byte & 0x40 != 0) {
            (true, true) => low | !0x7F,
            (true, false) => low,
            (false, _) => word << 7 | low,
        };
        fresh = byte & 0x80 == 0;
        if fresh {
            code.push(word);
        }
    }
    if code.len() != count || at != size {
        return refuse("script AMX illisible");
    }
    Ok(code)
}

pub fn amx_pack(script: &[u8], code: &[u32]) -> Res<Vec<u8>> {
    let mut out = clip(script, 0, off_at(script, 0x0C)?).to_vec();
    for word in code {
        let signed = i64::from(*word as i32);
        let fits = |k: &u32| (-(1_i64 << (7 * k - 1))..1 << (7 * k - 1)).contains(&signed);
        let size = (1..=5).find(fits).unwrap_or(5);
        let value = if size == 5 { i64::from(*word) } else { signed };
        for i in (0..size).rev() {
            let more = if i > 0 { 0x80 } else { 0 };
            out.push((value >> (7 * i)) as u8 & 0x7F | more);
        }
    }
    let size = out.len() as u32;
    put32(&mut out, 0, size)?;
    Ok(out)
}

pub type Record = (usize, Vec<u8>);

pub fn ips(old: Option<&[u8]>, records: &[Record]) -> Res<Vec<u8>> {
    let kept = old.filter(|x| x.starts_with(b"PATCH") && x.ends_with(b"EOF"));
    let kept = kept.and_then(|x| x.get(..x.len() - 3));
    let mut out = kept.unwrap_or(b"PATCH").to_vec();
    for (at, data) in records {
        for (k, chunk) in data.chunks(0xFFFF).enumerate() {
            let place = at + k * 0xFFFF;
            if place >> 24 != 0 {
                return refuse("correctif code.ips : adresse trop grande");
            }
            out.extend(&(place as u32).to_be_bytes()[1..]);
            out.extend((chunk.len() as u16).to_be_bytes());
            out.extend(chunk);
        }
    }
    out.extend(b"EOF");
    Ok(out)
}
