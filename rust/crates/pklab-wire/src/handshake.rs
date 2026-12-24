use sha1::{Digest, Sha1};

use crate::text::b64encode;

const MAX_LINE: usize = 8192;
const MAX_HEADERS: usize = 128;
const GUID: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";

#[derive(Debug, Default)]
pub struct Headers(pub Vec<(String, String)>);

impl Headers {
    pub fn all(&self, name: &str) -> Vec<String> {
        self.0
            .iter()
            .filter(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.clone())
            .collect()
    }

    pub fn list(&self, name: &str, expected: &str, slash: bool) -> Result<Vec<String>, String> {
        let mut items = Vec::new();
        for value in self.all(name) {
            items.extend(parse_list(&value, expected, slash)?);
        }
        Ok(items)
    }
}

pub enum Parsed<T> {
    More,
    Broken,
    TooLong(String),
    Done(T),
}

fn is_token(c: char) -> bool {
    c.is_ascii_alphanumeric() || "-!#$%&'*+.^_`|~".contains(c)
}

pub fn latin1(bytes: &[u8]) -> String {
    bytes.iter().map(|&byte| byte as char).collect()
}

pub fn accept_key(key: &str) -> String {
    b64encode(&Sha1::digest(format!("{key}{GUID}")))
}

pub struct Lines<'a> {
    pub buffer: &'a [u8],
    pub at: usize,
}

impl<'a> Lines<'a> {
    pub fn next_line(&mut self) -> Parsed<&'a [u8]> {
        let rest = &self.buffer[self.at..];
        let (found, size) = match rest.iter().position(|&byte| byte == b'\n') {
            Some(end) => (true, end + 1),
            None => (false, rest.len()),
        };
        if size > MAX_LINE {
            return Parsed::TooLong(format!(
                "read {size} bytes, expected no more than {MAX_LINE} bytes"
            ));
        }
        if !found {
            return Parsed::More;
        }
        self.at += size;
        match rest[..size].strip_suffix(b"\r\n") {
            Some(line) => Parsed::Done(line),
            None => Parsed::Broken,
        }
    }

    pub fn headers(&mut self) -> Parsed<Headers> {
        let mut headers = Vec::new();
        loop {
            let line = match self.next_line() {
                Parsed::Done(line) => line,
                Parsed::More => return Parsed::More,
                Parsed::Broken => return Parsed::Broken,
                Parsed::TooLong(reason) => return Parsed::TooLong(reason),
            };
            if line.is_empty() {
                return Parsed::Done(Headers(headers));
            }
            let Some(colon) = line.iter().position(|&byte| byte == b':') else {
                return Parsed::Broken;
            };
            let name = latin1(&line[..colon]);
            let value = latin1(&line[colon + 1..]);
            let value = value.trim_matches([' ', '\t']);
            if name.is_empty()
                || !name.chars().all(is_token)
                || value
                    .chars()
                    .any(|c| c != '\t' && (c < ' ' || c == '\u{7f}'))
            {
                return Parsed::Broken;
            }
            headers.push((name, value.to_string()));
            if headers.len() > MAX_HEADERS {
                return Parsed::TooLong(format!("expected no more than {MAX_HEADERS} headers"));
            }
        }
    }
}

fn parse_list(header: &str, expected: &str, slash: bool) -> Result<Vec<String>, String> {
    let chars: Vec<char> = header.chars().collect();
    let fail = |what: &str, at: usize| format!("expected {what} at {at} in {header}");
    let spaces = |mut at: usize| {
        while matches!(chars.get(at), Some(' ' | '\t')) {
            at += 1;
        }
        at
    };
    let commas = |mut at: usize| {
        while chars.get(at) == Some(&',') {
            at = spaces(at + 1);
        }
        at
    };
    let token = |mut at: usize| {
        while chars.get(at).is_some_and(|&c| is_token(c)) {
            at += 1;
        }
        at
    };
    let mut items = Vec::new();
    let mut at = commas(0);
    loop {
        let mut end = token(at);
        if end == at {
            return Err(fail(expected, at));
        }
        if slash && chars.get(end) == Some(&'/') {
            let more = token(end + 1);
            if more > end + 1 {
                end = more;
            }
        }
        items.push(chars[at..end].iter().collect());
        at = spaces(end);
        if at == chars.len() {
            return Ok(items);
        }
        if chars[at] != ',' {
            return Err(fail("comma", at));
        }
        at = commas(at);
        if at == chars.len() {
            return Ok(items);
        }
    }
}
