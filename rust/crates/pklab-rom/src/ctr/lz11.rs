use crate::bytes::{off_at, u8_at};
use crate::error::{Res, RomError};

const SIZE_LIMIT: usize = 0x1000_0000;
const WINDOW: usize = 0x1000;
const LONGEST: usize = 0x1_0110;
const BUCKETS: usize = 1 << 15;
const NONE: u32 = u32::MAX;

pub fn unpack(data: &[u8]) -> Res<Vec<u8>> {
    if data.first() != Some(&0x11) {
        return Ok(data.to_vec());
    }
    let (mut size, mut at) = (off_at(data, 0)? >> 8, 4);
    if size == 0 {
        (size, at) = (off_at(data, 4)?, 8);
    }
    if size > SIZE_LIMIT {
        return Err(RomError::Truncated);
    }
    let mut out = Vec::with_capacity(size.min(data.len() * 8));
    while out.len() < size && at < data.len() {
        let flags = data[at];
        at += 1;
        for bit in 0..8 {
            if out.len() >= size || at >= data.len() {
                break;
            }
            if flags & 0x80 >> bit == 0 {
                out.push(data[at]);
                at += 1;
                continue;
            }
            let byte = |k: usize| u8_at(data, at + k).map(usize::from);
            let first = byte(0)?;
            let (len, tail) = match first >> 4 {
                0 => ((first & 15) << 4 | byte(1)? >> 4, 1),
                1 => ((first & 15) << 12 | byte(1)? << 4 | byte(2)? >> 4, 2),
                n => (n, 0),
            };
            let len = len + [1, 0x11, 0x111][tail];
            let gap = ((byte(tail)? & 15) << 8 | byte(tail + 1)?) + 1;
            at += tail + 2;
            let from = out.len().checked_sub(gap).ok_or(RomError::Truncated)?;
            for k in from..from + len {
                out.push(out[k]);
            }
        }
    }
    out.truncate(size);
    Ok(out)
}

struct Matches<'a> {
    data: &'a [u8],
    last: Vec<u32>,
    previous: Vec<u32>,
    added: usize,
}

impl<'a> Matches<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            last: vec![NONE; BUCKETS],
            previous: vec![NONE; data.len()],
            added: 0,
        }
    }

    fn bucket(&self, at: usize) -> usize {
        let key = &self.data[at..at + 3];
        let word = u32::from(key[0]) << 16 | u32::from(key[1]) << 8 | u32::from(key[2]);
        (word.wrapping_mul(0x9E37_79B1) >> 17) as usize
    }

    fn add_to(&mut self, limit: usize) {
        while self.added < limit.min(self.data.len().saturating_sub(2)) {
            let bucket = self.bucket(self.added);
            self.previous[self.added] = self.last[bucket];
            self.last[bucket] = self.added as u32;
            self.added += 1;
        }
    }

    fn best(&self, at: usize) -> (usize, usize) {
        if at + 3 > self.data.len() {
            return (0, 0);
        }
        let (mut best, here) = ((0, 0), &self.data[at..]);
        let limit = here.len().min(LONGEST);
        let mut next = self.last[self.bucket(at)];
        while next != NONE {
            let from = next as usize;
            let gap = at - from;
            if gap > WINDOW {
                break;
            }
            next = self.previous[from];
            let there = &self.data[from..];
            if best.0 > 0 && there[best.0] != here[best.0] {
                continue;
            }
            let run = there.iter().zip(&here[..limit]);
            let len = run.take_while(|(a, b)| a == b).count();
            if len >= 3 && len > best.0 {
                best = (len, gap);
                if len == limit {
                    break;
                }
            }
        }
        best
    }
}

pub fn pack(data: &[u8]) -> Vec<u8> {
    let size = data.len() as u32;
    let mut out = if size < 0x100_0000 {
        (size << 8 | 0x11).to_le_bytes().to_vec()
    } else {
        [0x11_u32.to_le_bytes(), size.to_le_bytes()].concat()
    };
    let mut matches = Matches::new(data);
    let mut at = 0;
    while at < data.len() {
        let flag_at = out.len();
        out.push(0);
        for bit in 0..8 {
            if at >= data.len() {
                break;
            }
            matches.add_to(at);
            let (mut len, gap) = matches.best(at);
            if len >= 3 {
                matches.add_to(at + 1);
                if matches.best(at + 1).0 > len + 1 {
                    len = 0;
                }
            }
            if len < 3 {
                out.push(data[at]);
                at += 1;
                continue;
            }
            out[flag_at] |= 0x80 >> bit;
            let gap = gap - 1;
            let tail = |low: usize| [(low << 4 | gap >> 8) as u8, gap as u8];
            if len <= 0x10 {
                out.extend(tail(len - 1));
            } else if len <= 0x110 {
                let v = len - 0x11;
                out.push((v >> 4) as u8);
                out.extend(tail(v & 15));
            } else {
                let v = len - 0x111;
                out.extend([(0x10 | v >> 12) as u8, (v >> 4) as u8]);
                out.extend(tail(v & 15));
            }
            at += len;
        }
    }
    out.resize(out.len().next_multiple_of(4), 0);
    out
}
