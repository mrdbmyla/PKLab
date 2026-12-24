use crate::error::{refuse, Res, RomError};
use regex::bytes::{Captures, Regex};

pub struct Pattern {
    pub text: &'static str,
    pub backs: &'static [(&'static str, &'static str)],
}

pub struct Hit<'a> {
    pub start: usize,
    pub end: usize,
    captures: Captures<'a>,
}

impl<'a> Hit<'a> {
    pub fn at(&self, name: &str) -> Res<usize> {
        self.captures
            .name(name)
            .map(|m| m.start())
            .ok_or(RomError::Truncated)
    }

    pub fn bytes(&self, name: &str) -> Res<&'a [u8]> {
        self.captures
            .name(name)
            .map(|m| m.as_bytes())
            .ok_or(RomError::Truncated)
    }

    pub fn byte(&self, name: &str) -> Res<u8> {
        self.bytes(name)?
            .first()
            .copied()
            .ok_or(RomError::Truncated)
    }
}

impl Pattern {
    fn regex(&self) -> Res<Regex> {
        Regex::new(self.text).or_else(|error| refuse(format!("motif invalide : {error}")))
    }

    fn next<'a>(&self, regex: &Regex, data: &'a [u8], mut from: usize) -> Option<Hit<'a>> {
        while from <= data.len() {
            let captures = regex.captures_at(data, from)?;
            let whole = captures.get(0)?;
            let (start, end) = (whole.start(), whole.end());
            let text = |name: &str| captures.name(name).map(|m| m.as_bytes());
            if self.backs.iter().all(|(a, b)| text(a) == text(b)) {
                return Some(Hit {
                    start,
                    end,
                    captures,
                });
            }
            from = start + 1;
        }
        None
    }

    pub fn all<'a>(&self, data: &'a [u8]) -> Res<Vec<Hit<'a>>> {
        self.within(data, 0, data.len())
    }

    pub fn within<'a>(&self, data: &'a [u8], start: usize, end: usize) -> Res<Vec<Hit<'a>>> {
        let regex = self.regex()?;
        let data = crate::bytes::clip(data, 0, end);
        let (mut out, mut from) = (Vec::new(), start);
        while let Some(hit) = self.next(&regex, data, from) {
            from = hit.end.max(hit.start + 1);
            out.push(hit);
        }
        Ok(out)
    }

    pub fn found(&self, data: &[u8]) -> Res<bool> {
        Ok(self.next(&self.regex()?, data, 0).is_some())
    }

    pub fn here<'a>(&self, data: &'a [u8], at: usize) -> Res<Option<Hit<'a>>> {
        let hit = self.next(&self.regex()?, crate::bytes::clip(data, 0, at + 0x100), at);
        Ok(hit.filter(|h| h.start == at))
    }
}
