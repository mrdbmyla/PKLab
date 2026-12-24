use crate::bytes::{off_at, u32_at, u8_at};
use crate::error::{Res, RomError};
use std::collections::HashMap;

const GROWTH_LIMIT: usize = 0x400_0000;
const WINDOW: usize = 0x1002;

struct Footer {
    grow: usize,
    src: usize,
    stop: usize,
}

fn footer(data: &[u8]) -> Res<Footer> {
    let len = data.len();
    let grow = off_at(data, len.checked_sub(4).ok_or(RomError::Truncated)?)?;
    let word = u32_at(data, len.checked_sub(8).ok_or(RomError::Truncated)?)? as usize;
    if grow > GROWTH_LIMIT {
        return Err(RomError::Truncated);
    }
    Ok(Footer {
        grow,
        src: len.checked_sub(word >> 24).ok_or(RomError::Truncated)?,
        stop: len.saturating_sub(word & 0xFF_FFFF),
    })
}

enum Step {
    Copy { from: usize },
    Literal { from: usize },
}

fn walk(data: &[u8], mut visit: impl FnMut(usize, Step) -> Res<()>) -> Res<bool> {
    let Footer {
        grow,
        mut src,
        stop,
    } = footer(data)?;
    let mut dst = data.len() + grow;
    let mut safe = true;
    let back = |at: usize, by: usize| at.checked_sub(by).ok_or(RomError::Truncated);
    while dst > stop {
        src = back(src, 1)?;
        let flags = u8_at(data, src)?;
        for bit in 0..8 {
            if dst <= stop {
                break;
            }
            if flags & 0x80 >> bit != 0 {
                src = back(src, 2)?;
                let pair = usize::from(crate::bytes::u16_at(data, src)?);
                let gap = (pair & 0xFFF) + 3;
                for _ in 0..(pair >> 12) + 3 {
                    dst = back(dst, 1)?;
                    visit(dst, Step::Copy { from: dst + gap })?;
                }
            } else {
                src = back(src, 1)?;
                dst = back(dst, 1)?;
                visit(dst, Step::Literal { from: src })?;
            }
            safe &= dst >= src;
        }
    }
    Ok(safe)
}

pub fn decompress(data: &[u8]) -> Res<Vec<u8>> {
    let tail = data.len().checked_sub(4).ok_or(RomError::Truncated)?;
    if u32_at(data, tail)? == 0 {
        return Ok(data.to_vec());
    }
    let mut out = data.to_vec();
    out.resize(data.len() + footer(data)?.grow, 0);
    walk(data, |at, step| {
        let value = match step {
            Step::Copy { from } => u8_at(&out, from)?,
            Step::Literal { from } => u8_at(data, from)?,
        };
        *out.get_mut(at).ok_or(RomError::Truncated)? = value;
        Ok(())
    })?;
    Ok(out)
}

pub fn patch(data: &[u8], at: usize, new: &[u8]) -> Res<Option<Vec<u8>>> {
    let foot = footer(data)?;
    let size = data.len() + foot.grow;
    let mut literal: Vec<Option<usize>> = (0..size).map(|i| (i < foot.stop).then_some(i)).collect();
    let mut copied = vec![false; size];
    walk(data, |to, step| {
        match step {
            Step::Copy { from } => {
                if let Some(flag) = copied.get_mut(from) {
                    *flag = true;
                }
            }
            Step::Literal { from } => {
                *literal.get_mut(to).ok_or(RomError::Truncated)? = Some(from);
            }
        }
        Ok(())
    })?;
    let mut out = data.to_vec();
    for (k, byte) in new.iter().enumerate() {
        let source = literal.get(at + k).copied().flatten();
        match source.and_then(|i| out.get_mut(i)) {
            Some(slot) if !copied.get(at + k).copied().unwrap_or(false) => *slot = *byte,
            _ => return Ok(None),
        }
    }
    Ok(Some(out))
}

struct Matches<'a> {
    data: &'a [u8],
    last: HashMap<[u8; 3], usize>,
    previous: Vec<Option<usize>>,
}

impl<'a> Matches<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            last: HashMap::new(),
            previous: vec![None; data.len()],
        }
    }

    fn key(&self, at: usize) -> Option<[u8; 3]> {
        self.data.get(at..at + 3)?.try_into().ok()
    }

    fn add(&mut self, at: usize) {
        if let Some(key) = self.key(at) {
            self.previous[at] = self.last.insert(key, at);
        }
    }

    fn best(&self, at: usize) -> (usize, usize) {
        let mut best = (0, 0);
        let mut next = self.key(at).and_then(|key| self.last.get(&key).copied());
        while let Some(from) = next {
            next = self.previous[from];
            let gap = at - from;
            if gap < 3 {
                continue;
            }
            if gap > WINDOW {
                break;
            }
            let run = self.data[from..].iter().zip(&self.data[at..]);
            let len = run.take(18).take_while(|(a, b)| a == b).count();
            if len > best.0 {
                best = (len, gap);
                if len == 18 {
                    break;
                }
            }
        }
        best
    }
}

fn encode(raw: &[u8]) -> Vec<u8> {
    let data: Vec<u8> = raw.iter().rev().copied().collect();
    let mut matches = Matches::new(&data);
    let mut out = Vec::with_capacity(data.len());
    let mut at = 0;
    while at < data.len() {
        let flag_at = out.len();
        out.push(0);
        for bit in 0..8 {
            if at >= data.len() {
                break;
            }
            let (len, gap) = matches.best(at);
            if len >= 3 {
                out[flag_at] |= 0x80 >> bit;
                let pair = (len - 3) << 12 | (gap - 3);
                out.extend([(pair >> 8) as u8, pair as u8]);
                for k in at..at + len {
                    matches.add(k);
                }
                at += len;
            } else {
                out.push(data[at]);
                matches.add(at);
                at += 1;
            }
        }
    }
    out.reverse();
    out
}

pub fn compress(raw: &[u8], min_prefix: usize) -> Res<Option<Vec<u8>>> {
    let mut prefix = min_prefix;
    while prefix <= raw.len() {
        let payload = encode(&raw[prefix..]);
        let mut data = raw[..prefix].to_vec();
        data.extend(&payload);
        let pad = data.len().wrapping_neg() % 4;
        let head = pad + 8;
        let total = data.len() + head;
        if raw.len() <= total {
            break;
        }
        data.resize(data.len() + pad, 0xFF);
        let word = head << 24 | (payload.len() + head);
        data.extend((word as u32).to_le_bytes());
        data.extend(((raw.len() - total) as u32).to_le_bytes());
        if walk(&data, |_, _| Ok(()))? && decompress(&data)? == raw {
            return Ok(Some(data));
        }
        prefix += 0x80;
    }
    Ok(None)
}
