use std::io::{self, ErrorKind, Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use crate::clock;
use crate::error::{refuse, Error, Result};
use crate::spectate::MAX_SPECTATE_BODY;
use crate::store::SocialStore;
use crate::text::strip;
use crate::unicode::is_space;
use crate::value::{loads_bytes, Dict, Value};

const BODY_SECONDS: f64 = 10.0;
const MAX_CRASH_BODY: usize = 53248;
const MAX_BODY: usize = 8192;
const MAX_LINE: usize = 65536;
const MAX_HEADERS: usize = 100;
const SLOTS: usize = 32;
const SOCKET_TIMEOUT: Duration = Duration::from_secs(8);
const SERVER: &str = concat!("pklab-relay/", env!("CARGO_PKG_VERSION"));

pub trait Source {
    fn read_some(&mut self, most: usize) -> io::Result<Vec<u8>>;
}

struct Buffered {
    stream: TcpStream,
    buffer: Vec<u8>,
}

impl Buffered {
    fn fill(&mut self) -> io::Result<usize> {
        let mut chunk = [0; 8192];
        loop {
            match self.stream.read(&mut chunk) {
                Err(error) if error.kind() == ErrorKind::Interrupted => {}
                size => {
                    let size = size?;
                    self.buffer.extend(&chunk[..size]);
                    return Ok(size);
                }
            }
        }
    }

    fn line(&mut self, most: usize) -> io::Result<Vec<u8>> {
        let mut seen = 0;
        loop {
            if let Some(end) = self.buffer[seen..].iter().position(|&byte| byte == b'\n') {
                let size = (seen + end + 1).min(most);
                return Ok(self.buffer.drain(..size).collect());
            }
            seen = self.buffer.len();
            if seen >= most || self.fill()? == 0 {
                let size = seen.min(most);
                return Ok(self.buffer.drain(..size).collect());
            }
        }
    }
}

impl Source for Buffered {
    fn read_some(&mut self, most: usize) -> io::Result<Vec<u8>> {
        if self.buffer.is_empty() {
            self.fill()?;
        }
        let size = self.buffer.len().min(most);
        Ok(self.buffer.drain(..size).collect())
    }
}

pub fn read_body(
    stream: &mut impl Source,
    length: usize,
    deadline: f64,
    clock: impl Fn() -> f64,
) -> io::Result<Vec<u8>> {
    let late = || Err(io::Error::new(ErrorKind::TimedOut, "body"));
    let mut body = Vec::new();
    while body.len() < length {
        if clock() > deadline {
            return late();
        }
        let chunk = stream.read_some(65536.min(length - body.len()))?;
        if chunk.is_empty() {
            return Err(io::Error::new(ErrorKind::InvalidData, "body"));
        }
        body.extend(chunk);
    }
    if clock() > deadline {
        return late();
    }
    Ok(body)
}

struct Headers(Vec<(String, String)>);

impl Headers {
    fn parse(raw: &str) -> Self {
        let mut found: Vec<(String, String)> = Vec::new();
        let mut open = false;
        let mut rest = raw;
        while !rest.is_empty() {
            let end = match rest.find(['\r', '\n']) {
                Some(at) if rest[at..].starts_with("\r\n") => at + 2,
                Some(at) => at + 1,
                None => rest.len(),
            };
            let (line, tail) = rest.split_at(end);
            rest = tail;
            if line.starts_with([' ', '\t']) {
                if let (true, Some(last)) = (open, found.last_mut()) {
                    last.1.push_str(line);
                }
                continue;
            }
            let Some((name, value)) = line.split_once(':') else {
                if line.starts_with("From ") {
                    open = false;
                    continue;
                }
                break;
            };
            if line.starts_with("From ") {
                open = false;
                continue;
            }
            if !name.chars().all(|c| matches!(c, '!'..='~')) {
                break;
            }
            open = !name.is_empty();
            if open {
                found.push((
                    name.to_string(),
                    value.trim_start_matches([' ', '\t']).to_string(),
                ));
            }
        }
        for (_, value) in &mut found {
            let kept = value.trim_end_matches(['\r', '\n']).len();
            value.truncate(kept);
        }
        Self(found)
    }

    fn get(&self, name: &str) -> Option<&str> {
        self.0
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    fn content_type(&self) -> String {
        let value = self.get("Content-Type").unwrap_or("");
        strip(value.split(';').next().unwrap_or("")).to_lowercase()
    }
}

fn python_int(value: &str) -> Option<i128> {
    let value = strip(value);
    let digits = value.strip_prefix(['+', '-']).unwrap_or(value);
    let valid = digits
        .split('_')
        .all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()));
    if !valid || digits.len() > 4300 {
        return None;
    }
    let digits = digits.replace('_', "");
    let number = digits.parse().unwrap_or(i128::MAX);
    Some(if value.starts_with('-') {
        -number
    } else {
        number
    })
}

fn python_repr(value: &str) -> String {
    let quote = if value.contains('\'') && !value.contains('"') {
        '"'
    } else {
        '\''
    };
    let mut out = String::from(quote);
    for c in value.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c == quote => {
                out.push('\\');
                out.push(c);
            }
            '\0'..='\x1f' | '\x7f'..='\u{a0}' | '\u{ad}' => {
                out.push_str(&format!("\\x{:02x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push(quote);
    out
}

struct Reply {
    versioned: bool,
    bare: bool,
}

impl Reply {
    fn head(&self, code: u16, message: &str, extra: &[(&str, &str)]) -> Vec<u8> {
        if !self.versioned {
            return Vec::new();
        }
        let mut out = format!(
            "HTTP/1.0 {code} {message}\r\nServer: {SERVER}\r\nDate: {}\r\n",
            clock::http_date(clock::time())
        );
        for (name, value) in extra {
            out += &format!("{name}: {value}\r\n");
        }
        out += "\r\n";
        out.chars().map(|c| c as u32 as u8).collect()
    }

    fn error(&self, code: u16, message: &str, explain: &str) -> Vec<u8> {
        let escape = |text: &str| {
            text.replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;")
        };
        let body = format!(
            "<!DOCTYPE HTML>\n<html lang=\"en\">\n    <head>\n        <meta charset=\"utf-8\">\n        <title>Error response</title>\n    </head>\n    <body>\n        <h1>Error response</h1>\n        <p>Error code: {code}</p>\n        <p>Message: {}.</p>\n        <p>Error code explanation: {code} - {}.</p>\n    </body>\n</html>\n",
            escape(message),
            escape(explain)
        );
        let mut out = self.head(
            code,
            message,
            &[
                ("Connection", "close"),
                ("Content-Type", "text/html;charset=utf-8"),
                ("Content-Length", &body.len().to_string()),
            ],
        );
        if !self.bare {
            out.extend(body.as_bytes());
        }
        out
    }
}

const BAD_REQUEST: &str = "Bad request syntax or unsupported method";

fn check_version(version: &str) -> Option<(u64, u64)> {
    let (major, minor) = version.strip_prefix("HTTP/")?.split_once('.')?;
    let number = |part: &str| {
        ((1..=10).contains(&part.len()) && part.bytes().all(|byte| byte.is_ascii_digit()))
            .then(|| part.parse().ok())
            .flatten()
    };
    Some((number(major)?, number(minor)?))
}

fn respond(input: &mut Buffered, store: &SocialStore, client: &str) -> io::Result<Vec<u8>> {
    let mut reply = Reply {
        versioned: false,
        bare: false,
    };
    let raw = input.line(MAX_LINE + 1)?;
    if raw.len() > MAX_LINE {
        reply.versioned = true;
        return Ok(reply.error(414, "Request-URI Too Long", "URI is too long"));
    }
    let latin1 = |bytes: &[u8]| -> String { bytes.iter().map(|&byte| byte as char).collect() };
    let line = latin1(&raw);
    let line = line.trim_end_matches(['\r', '\n']);
    let words: Vec<&str> = line
        .split(is_space)
        .filter(|word| !word.is_empty())
        .collect();
    let (Some(command), Some(last)) = (words.first(), words.last()) else {
        return Ok(Vec::new());
    };
    if words.len() >= 3 {
        match check_version(last) {
            None => {
                let message = format!("Bad request version ({})", python_repr(last));
                return Ok(reply.error(400, &message, BAD_REQUEST));
            }
            Some((2.., _)) => {
                let message = format!("Invalid HTTP version ({})", &last["HTTP/".len()..]);
                return Ok(reply.error(505, &message, "Cannot fulfill request"));
            }
            Some(_) => reply.versioned = *last != "HTTP/0.9",
        }
    }
    if !(2..=3).contains(&words.len()) {
        let message = format!("Bad request syntax ({})", python_repr(line));
        return Ok(reply.error(400, &message, BAD_REQUEST));
    }
    if words.len() == 2 && *command != "GET" {
        let message = format!("Bad HTTP/0.9 request type ({})", python_repr(command));
        return Ok(reply.error(400, &message, BAD_REQUEST));
    }
    reply.bare = *command == "HEAD";
    let mut head = Vec::new();
    for count in 1.. {
        let line = input.line(MAX_LINE + 1)?;
        if line.len() > MAX_LINE {
            let explain = "got more than 65536 bytes when reading header line";
            return Ok(reply.error(431, "Line too long", explain));
        }
        if count > MAX_HEADERS {
            return Ok(reply.error(431, "Too many headers", "got more than 100 headers"));
        }
        let done = matches!(&line[..], b"\r\n" | b"\n" | b"");
        head.extend(line);
        if done {
            break;
        }
    }
    if *command != "POST" {
        let message = format!("Unsupported method ({})", python_repr(command));
        return Ok(reply.error(501, &message, "Server does not support this operation"));
    }
    let path = match words[1].strip_prefix("//") {
        Some(rest) => format!("/{}", rest.trim_start_matches('/')),
        None => words[1].to_string(),
    };
    if path != "/v1/social" {
        return Ok(reply.error(404, "Not Found", "Nothing matches the given URI"));
    }
    let headers = Headers::parse(&latin1(&head));
    let (code, phrase, out) = match answer(input, &headers, store, client) {
        Ok(result) => (200, "OK", Dict::new().with("ok", true).merge(result)),
        Err(error) => {
            let (code, phrase, reason) = match &error {
                Error::Refused(reason) if reason == "identity" => {
                    (401, "Unauthorized", reason.as_ref())
                }
                Error::Refused(reason) => (400, "Bad Request", reason.as_ref()),
                Error::Invalid => (400, "Bad Request", "invalid"),
                Error::Storage(_) => (503, "Service Unavailable", "unavailable"),
                Error::Crash(reason) => {
                    eprintln!("relay request failed: {reason}");
                    return Ok(Vec::new());
                }
            };
            let out = Dict::new().with("ok", false).with("error", reason);
            (code, phrase, out)
        }
    };
    let payload = Value::Dict(out).dumps();
    let mut answer = reply.head(
        code,
        phrase,
        &[
            ("Content-Type", "application/json"),
            ("Cache-Control", "no-store"),
            ("Content-Length", &payload.len().to_string()),
        ],
    );
    answer.extend(payload.as_bytes());
    Ok(answer)
}

fn answer(
    input: &mut Buffered,
    headers: &Headers,
    store: &SocialStore,
    client: &str,
) -> Result<Dict> {
    let length = python_int(headers.get("Content-Length").unwrap_or("0")).ok_or(Error::Invalid)?;
    let length = usize::try_from(length)
        .ok()
        .filter(|length| (1..=MAX_SPECTATE_BODY.max(MAX_CRASH_BODY)).contains(length));
    let Some(length) = length.filter(|_| headers.content_type() == "application/json") else {
        return refuse("invalid");
    };
    let deadline = clock::monotonic() + BODY_SECONDS;
    let body = read_body(input, length, deadline, clock::monotonic).map_err(|error| match error
        .kind()
    {
        ErrorKind::TimedOut | ErrorKind::WouldBlock | ErrorKind::InvalidData => Error::Invalid,
        _ => Error::Crash("connection"),
    })?;
    let Value::Dict(data) = loads_bytes(&body)? else {
        return refuse("invalid");
    };
    let crash = data.get("action").equals_str("crash_report") && length <= MAX_CRASH_BODY;
    let frame = data.get("action").equals_str("coop_spectate")
        && data.get("op").equals_str("frame")
        && length <= MAX_SPECTATE_BODY;
    if length > MAX_BODY && !crash && !frame {
        return refuse("invalid");
    }
    let authorization = headers.get("Authorization").unwrap_or("");
    let (scheme, token) = authorization.split_once(' ').unwrap_or((authorization, ""));
    if scheme != "Bearer" {
        return refuse("identity");
    }
    let forwarded = headers.get("X-Forwarded-For").unwrap_or("");
    let forwarded = strip(forwarded.split(',').next().unwrap_or(""));
    let address = if forwarded.is_empty() {
        client
    } else {
        forwarded
    };
    store.request(token, data.get("action"), &data, Some(address))
}

fn connection(stream: TcpStream, store: &SocialStore) -> io::Result<()> {
    stream.set_read_timeout(Some(SOCKET_TIMEOUT))?;
    stream.set_write_timeout(Some(SOCKET_TIMEOUT))?;
    let client = stream.peer_addr()?.ip().to_string();
    let mut input = Buffered {
        stream,
        buffer: Vec::new(),
    };
    let sent =
        respond(&mut input, store, &client).and_then(|answer| input.stream.write_all(&answer));
    let _ = input.stream.shutdown(Shutdown::Write);
    sent
}

struct Slot(Arc<AtomicUsize>);

impl Slot {
    fn take(used: &Arc<AtomicUsize>) -> Option<Self> {
        let free = |count| (count < SLOTS).then_some(count + 1);
        used.try_update(Ordering::AcqRel, Ordering::Acquire, free)
            .ok()
            .map(|_| Self(used.clone()))
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

pub fn serve(listener: &TcpListener, store: &Arc<SocialStore>) {
    let used = Arc::new(AtomicUsize::new(0));
    loop {
        let Ok((stream, _)) = listener.accept() else {
            std::thread::sleep(Duration::from_millis(50));
            continue;
        };
        let Some(slot) = Slot::take(&used) else {
            let _ = stream.shutdown(Shutdown::Write);
            continue;
        };
        let store = store.clone();
        let work = move || {
            let _slot = slot;
            let _ = connection(stream, &store);
        };
        let _ = std::thread::Builder::new()
            .name("pklab-relay-http".to_string())
            .spawn(work);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    struct Trickle<'a> {
        data: &'a [u8],
        clock: &'a Cell<f64>,
        step: f64,
    }

    impl Source for Trickle<'_> {
        fn read_some(&mut self, _: usize) -> io::Result<Vec<u8>> {
            self.clock.set(self.clock.get() + self.step);
            let (chunk, rest) = self.data.split_at(self.data.len().min(1));
            self.data = rest;
            Ok(chunk.to_vec())
        }
    }

    fn read(data: &[u8], length: usize, step: f64) -> io::Result<Vec<u8>> {
        let clock = Cell::new(0.0);
        let mut stream = Trickle {
            data,
            clock: &clock,
            step,
        };
        read_body(&mut stream, length, 10.0, || clock.get())
    }

    fn kind(result: io::Result<Vec<u8>>) -> Option<ErrorKind> {
        result.err().map(|error| error.kind())
    }

    #[test]
    fn complete_body_is_returned() {
        assert!(matches!(read(b"{\"a\": 1}", 8, 0.1), Ok(body) if body == b"{\"a\": 1}"));
    }

    #[test]
    fn slow_body_is_cut_at_the_deadline() {
        let body = vec![b'x'; 33000];
        assert_eq!(kind(read(&body, 33000, 7.0)), Some(ErrorKind::TimedOut));
    }

    #[test]
    fn short_body_is_invalid() {
        assert_eq!(kind(read(b"{}", 8, 0.1)), Some(ErrorKind::InvalidData));
    }
}
