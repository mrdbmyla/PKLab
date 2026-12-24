use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;
use std::time::Duration;

use sha1::{Digest, Sha1};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::{watch, Notify};
use tokio::time::{sleep_until, timeout, Instant};

use crate::battle::{Closed, Message, Socket, VIDEO_LIMIT};
use crate::clock;
use crate::text::{b64decode, b64encode, ping_mark};

const OPEN_TIMEOUT: Duration = Duration::from_secs(4);
const CLOSE_TIMEOUT: Duration = Duration::from_secs(1);
const PING_INTERVAL: Duration = Duration::from_secs(20);
const PING_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_LINE: usize = 8192;
const MAX_HEADERS: usize = 128;
const MAX_FRAGMENTS: usize = 4096;
const QUEUE_HIGH: usize = 4;
const QUEUE_LOW: usize = 1;
const WRITE_HIGH: usize = 2048;
const WRITE_LOW: usize = 512;
const GUID: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";
const SERVER: &str = concat!("pklab-relay/", env!("CARGO_PKG_VERSION"));

pub struct Request {
    pub path: String,
    method: String,
    protocol: String,
    headers: Vec<(String, String)>,
}

impl Request {
    pub fn all(&self, name: &str) -> Vec<String> {
        self.headers
            .iter()
            .filter(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.clone())
            .collect()
    }
}

struct Refusal {
    code: u16,
    phrase: &'static str,
    extra: Option<(&'static str, &'static str)>,
    text: String,
}

impl Refusal {
    fn new(code: u16, phrase: &'static str, reason: &str) -> Self {
        Self {
            code,
            phrase,
            extra: None,
            text: format!("Failed to open a WebSocket connection: {reason}.\n"),
        }
    }

    fn header(name: &str, detail: Option<&str>) -> Self {
        Self::new(400, "Bad Request", &header_error(name, detail))
    }

    fn bytes(&self, server: bool) -> Vec<u8> {
        let mut out = format!(
            "HTTP/1.1 {} {}\r\nDate: {}\r\nConnection: close\r\nContent-Length: {}\r\nContent-Type: text/plain; charset=utf-8\r\n",
            self.code,
            self.phrase,
            clock::http_date(clock::time()),
            self.text.len()
        );
        if let Some((name, value)) = self.extra {
            out += &format!("{name}: {value}\r\n");
        }
        if server {
            out += &format!("Server: {SERVER}\r\n");
        }
        out += "\r\n";
        out += &self.text;
        out.into_bytes()
    }
}

fn header_error(name: &str, detail: Option<&str>) -> String {
    match detail {
        None => format!("missing {name} header"),
        Some("") => format!("empty {name} header"),
        Some(detail) => format!("invalid {name} header: {detail}"),
    }
}

enum Parsed<T> {
    More,
    Broken,
    Refused(Refusal),
    Done(T),
}

fn is_token(c: char) -> bool {
    c.is_ascii_alphanumeric() || "-!#$%&'*+.^_`|~".contains(c)
}

fn latin1(bytes: &[u8]) -> String {
    bytes.iter().map(|&byte| byte as char).collect()
}

struct Lines<'a> {
    buffer: &'a [u8],
    at: usize,
}

impl<'a> Lines<'a> {
    fn next(&mut self) -> Parsed<&'a [u8]> {
        let rest = &self.buffer[self.at..];
        let (found, size) = match rest.iter().position(|&byte| byte == b'\n') {
            Some(end) => (true, end + 1),
            None => (false, rest.len()),
        };
        if size > MAX_LINE {
            let reason = format!("read {size} bytes, expected no more than {MAX_LINE} bytes");
            return Parsed::Refused(Refusal::new(0, "", &reason));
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
}

fn parse_request(buffer: &[u8]) -> Parsed<(Request, usize)> {
    let mut lines = Lines { buffer, at: 0 };
    let line = match lines.next() {
        Parsed::Done(line) => line,
        Parsed::More => return Parsed::More,
        Parsed::Broken => return Parsed::Broken,
        Parsed::Refused(refusal) => {
            return Parsed::Refused(Refusal {
                code: 414,
                phrase: "Request-URI Too Long",
                ..refusal
            })
        }
    };
    let words: Vec<&[u8]> = line.splitn(3, |&byte| byte == b' ').collect();
    let [method, path, protocol] = words[..] else {
        return Parsed::Broken;
    };
    if !matches!(protocol, b"HTTP/1.1" | b"HTTP/1.0") || !method.is_ascii() || !path.is_ascii() {
        return Parsed::Broken;
    }
    let too_large = |refusal: Refusal| Refusal {
        code: 431,
        phrase: "Request Header Fields Too Large",
        ..refusal
    };
    let mut headers = Vec::new();
    loop {
        let line = match lines.next() {
            Parsed::Done(line) => line,
            Parsed::More => return Parsed::More,
            Parsed::Broken => return Parsed::Broken,
            Parsed::Refused(refusal) => return Parsed::Refused(too_large(refusal)),
        };
        if line.is_empty() {
            break;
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
            let reason = format!("expected no more than {MAX_HEADERS} headers");
            return Parsed::Refused(too_large(Refusal::new(0, "", &reason)));
        }
    }
    let request = Request {
        path: latin1(path),
        method: latin1(method),
        protocol: latin1(protocol),
        headers,
    };
    if !request.all("Transfer-Encoding").is_empty()
        || request.all("Content-Length").iter().any(|size| size != "0")
    {
        return Parsed::Broken;
    }
    Parsed::Done((request, lines.at))
}

fn parse_list(
    name: &str,
    header: &str,
    expected: &str,
    slash: bool,
) -> Result<Vec<String>, Refusal> {
    let chars: Vec<char> = header.chars().collect();
    let fail = |what: &str, at: usize| {
        Refusal::header(name, Some(&format!("expected {what} at {at} in {header}")))
    };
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

fn single(request: &Request, name: &str) -> Result<String, Refusal> {
    let mut values = request.all(name);
    match (values.pop(), values.is_empty()) {
        (Some(value), true) => Ok(value),
        (None, _) => Err(Refusal::header(name, None)),
        _ => Err(Refusal::header(name, Some("multiple values"))),
    }
}

fn upgrade_error(name: &str, found: &[String]) -> Refusal {
    let joined = found.join(", ");
    let detail = (!found.is_empty()).then_some(joined.as_str());
    let mut refusal = Refusal::new(426, "Upgrade Required", &header_error(name, detail));
    refusal.text += "\nYou cannot access a WebSocket server directly with a browser. You need a WebSocket client.\n";
    refusal.extra = Some(("Upgrade", "websocket"));
    refusal
}

fn accept_key(request: &Request) -> Result<String, Refusal> {
    if request.method != "GET" {
        let reason = format!("unsupported HTTP method: {}", request.method);
        let mut refusal = Refusal::new(405, "Method Not Allowed", &reason);
        refusal.extra = Some(("Allow", "GET"));
        return Err(refusal);
    }
    if request.protocol != "HTTP/1.1" {
        let reason = format!("unsupported HTTP version: {}", request.protocol);
        return Err(Refusal::new(505, "HTTP Version Not Supported", &reason));
    }
    let gather = |name: &str, expected: &str, slash: bool| {
        let mut items = Vec::new();
        for value in request.all(name) {
            items.extend(parse_list(name, &value, expected, slash)?);
        }
        Ok(items)
    };
    let connection = gather("Connection", "token", false)?;
    if !connection
        .iter()
        .any(|value| value.eq_ignore_ascii_case("upgrade"))
    {
        return Err(upgrade_error("Connection", &connection));
    }
    let upgrade = gather("Upgrade", "protocol", true)?;
    if !matches!(&upgrade[..], [only] if only.eq_ignore_ascii_case("websocket")) {
        return Err(upgrade_error("Upgrade", &upgrade));
    }
    let name = "Sec-WebSocket-Key";
    let key = single(request, name)?;
    match b64decode(key.as_bytes()) {
        Ok(raw) if raw.len() == 16 => {}
        Ok(_) => return Err(Refusal::header(name, Some(&key))),
        Err(cause) => {
            let reason = format!("{}; {cause}", header_error(name, Some(&key)));
            return Err(Refusal::new(400, "Bad Request", &reason));
        }
    }
    let name = "Sec-WebSocket-Version";
    let version = single(request, name)?;
    if version != "13" {
        return Err(Refusal::header(name, Some(&version)));
    }
    if request.all("Origin").len() > 1 {
        return Err(Refusal::header("Origin", Some("multiple values")));
    }
    gather("Sec-WebSocket-Protocol", "token", false)?;
    Ok(b64encode(&Sha1::digest(format!("{key}{GUID}"))))
}

async fn drain_peer(stream: &mut TcpStream, limit: Duration) {
    let _ = timeout(limit, async {
        let mut chunk = [0; 4096];
        while matches!(stream.read(&mut chunk).await, Ok(size) if size > 0) {}
    })
    .await;
}

async fn refuse(stream: &mut TcpStream, answer: &[u8], limit: Duration) {
    let sent = async {
        stream.write_all(answer).await?;
        stream.shutdown().await
    };
    if timeout(limit, sent).await.is_ok_and(|sent| sent.is_ok()) {
        drain_peer(stream, limit).await;
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Phase {
    Open,
    Closing,
}

struct Frame {
    opcode: u8,
    fin: bool,
    data: Vec<u8>,
}

struct Partial {
    text: bool,
    fragments: usize,
    data: Vec<u8>,
}

struct State {
    phase: Phase,
    lost: bool,
    buffer: Vec<u8>,
    discard: bool,
    peer_eof: bool,
    current_size: Option<usize>,
    frames: VecDeque<Frame>,
    partial: Option<Partial>,
    paused: bool,
    out: Vec<u8>,
    inflight: usize,
    eof: bool,
    deadline: Option<Instant>,
    ping: Option<([u8; 4], Instant)>,
    next_ping: Instant,
}

struct Failure {
    code: u16,
    reason: String,
}

fn failure<T>(code: u16, reason: &str) -> Result<T, Failure> {
    Err(Failure {
        code,
        reason: reason.to_string(),
    })
}

fn utf8_failure(bytes: &[u8], error: std::str::Utf8Error) -> Failure {
    let at = error.valid_up_to();
    let reason = match (error.error_len(), bytes.get(at)) {
        (None, _) => "unexpected end of data",
        (_, Some(0x80..=0xc1 | 0xf5..)) => "invalid start byte",
        _ => "invalid continuation byte",
    };
    Failure {
        code: 1007,
        reason: format!("{reason} at position {at}"),
    }
}

impl State {
    fn new(buffer: Vec<u8>) -> Self {
        Self {
            phase: Phase::Open,
            lost: false,
            buffer,
            discard: false,
            peer_eof: false,
            current_size: None,
            frames: VecDeque::new(),
            partial: None,
            paused: false,
            out: Vec::new(),
            inflight: 0,
            eof: false,
            deadline: None,
            ping: None,
            next_ping: Instant::now() + PING_INTERVAL,
        }
    }

    fn push_frame(&mut self, opcode: u8, data: &[u8]) {
        self.out.push(0x80 | opcode);
        match data.len() {
            size @ 0..=125 => self.out.push(size as u8),
            size @ 126..=65535 => {
                self.out.push(126);
                self.out.extend((size as u16).to_be_bytes());
            }
            size => {
                self.out.push(127);
                self.out.extend((size as u64).to_be_bytes());
            }
        }
        self.out.extend(data);
    }

    fn expect_close(&mut self) {
        self.deadline
            .get_or_insert_with(|| Instant::now() + CLOSE_TIMEOUT);
    }

    fn send_close(&mut self, code: u16, reason: &str) {
        let mut data = code.to_be_bytes().to_vec();
        data.extend(reason.as_bytes());
        self.push_frame(8, &data);
        self.phase = Phase::Closing;
        self.expect_close();
    }

    fn end(&mut self) {
        self.eof = true;
        self.discard = true;
        self.buffer.clear();
        self.expect_close();
    }

    fn fail(&mut self, failure: &Failure) {
        if self.phase == Phase::Open {
            self.send_close(failure.code, &failure.reason);
        }
        self.end();
    }

    fn feed(&mut self) {
        while !self.discard {
            match self.next_frame() {
                Ok(Some(frame)) => {
                    if let Err(failure) = self.accept_frame(frame) {
                        self.fail(&failure);
                    }
                }
                Ok(None) => break,
                Err(failure) => self.fail(&failure),
            }
        }
        if self.discard {
            self.buffer.clear();
        }
    }

    fn next_frame(&mut self) -> Result<Option<Frame>, Failure> {
        let [first, second, rest @ ..] = &self.buffer[..] else {
            return Ok(None);
        };
        let opcode = first & 15;
        if !matches!(opcode, 0..=2 | 8..=10) {
            return failure(1002, "invalid opcode");
        }
        if second & 128 == 0 {
            return failure(1002, "incorrect masking");
        }
        let extra = match second & 127 {
            126 => 2,
            127 => 8,
            _ => 0,
        };
        let Some((size, rest)) = rest.split_at_checked(extra) else {
            return Ok(None);
        };
        let size = if extra == 0 {
            u64::from(second & 127)
        } else {
            size.iter()
                .fold(0, |size, &byte| size << 8 | u64::from(byte))
        };
        let most = VIDEO_LIMIT - self.current_size.unwrap_or(0).min(VIDEO_LIMIT);
        if size > most as u64 {
            let after = self
                .current_size
                .map_or(String::new(), |read| format!("after reading {read} bytes "));
            return failure(
                1009,
                &format!("frame with {size} bytes {after}exceeds limit of {VIDEO_LIMIT} bytes"),
            );
        }
        let size = size as usize;
        let Some((mask, data)) = rest.split_at_checked(4) else {
            return Ok(None);
        };
        let Some(data) = data.get(..size) else {
            return Ok(None);
        };
        let data: Vec<u8> = data
            .iter()
            .zip(mask.iter().cycle())
            .map(|(byte, mask)| byte ^ mask)
            .collect();
        let (first, fin) = (*first, first & 128 != 0);
        self.buffer.drain(..2 + extra + 4 + size);
        if first & 0x70 != 0 {
            return failure(1002, "reserved bits must be 0");
        }
        if opcode >= 8 && size > 125 {
            return failure(1002, "control frame too long");
        }
        if opcode >= 8 && !fin {
            return failure(1002, "fragmented control frame");
        }
        Ok(Some(Frame { opcode, fin, data }))
    }

    fn accept_frame(&mut self, frame: Frame) -> Result<(), Failure> {
        match frame.opcode {
            1 | 2 => {
                if self.current_size.is_some() {
                    return failure(1002, "expected a continuation frame");
                }
                if !frame.fin {
                    self.current_size = Some(frame.data.len());
                }
            }
            0 => {
                let Some(size) = self.current_size else {
                    return failure(1002, "unexpected continuation frame");
                };
                self.current_size = (!frame.fin).then_some(size + frame.data.len());
            }
            9 => {
                self.push_frame(10, &frame.data);
                return Ok(());
            }
            10 => {
                if let Some((mark, sent)) = self.ping {
                    if frame.data == mark {
                        self.ping = None;
                        self.next_ping = sent + PING_INTERVAL;
                    }
                }
                return Ok(());
            }
            _ => return self.accept_close(&frame.data),
        }
        self.frames.push_back(frame);
        if self.frames.len() > QUEUE_HIGH {
            self.paused = true;
        }
        Ok(())
    }

    fn accept_close(&mut self, data: &[u8]) -> Result<(), Failure> {
        match data {
            [] => {}
            [_] => return failure(1002, "close frame too short"),
            [high, low, reason @ ..] => {
                std::str::from_utf8(reason).map_err(|error| utf8_failure(reason, error))?;
                let code = u16::from_be_bytes([*high, *low]);
                if !matches!(code, 1000..=1003 | 1007..=1014 | 3000..=4999) {
                    return failure(1002, "invalid status code");
                }
            }
        }
        if self.current_size.is_some() {
            return failure(1002, "incomplete fragmented message");
        }
        if self.phase == Phase::Open {
            self.push_frame(8, data);
            self.phase = Phase::Closing;
        }
        self.end();
        Ok(())
    }

    fn take_message(&mut self) -> Result<Option<Message>, Failure> {
        while let Some(frame) = self.frames.pop_front() {
            if self.frames.len() <= QUEUE_LOW {
                self.paused = false;
            }
            let partial = match self.partial.take() {
                None => Partial {
                    text: frame.opcode == 1,
                    fragments: 1,
                    data: frame.data,
                },
                Some(partial) if partial.fragments >= MAX_FRAGMENTS => {
                    return failure(1009, "too many fragments");
                }
                Some(mut partial) => {
                    partial.fragments += 1;
                    partial.data.extend(frame.data);
                    partial
                }
            };
            if !frame.fin {
                self.partial = Some(partial);
                continue;
            }
            if !partial.text {
                return Ok(Some(Message::Binary(partial.data)));
            }
            return match String::from_utf8(partial.data) {
                Ok(text) => Ok(Some(Message::Text(text))),
                Err(error) => {
                    let cause = error.utf8_error();
                    Err(utf8_failure(error.as_bytes(), cause))
                }
            };
        }
        Ok(None)
    }

    fn keep_alive(&mut self, now: Instant) {
        if self.phase != Phase::Open {
            return;
        }
        match self.ping {
            Some((_, sent)) if now >= sent + PING_TIMEOUT => self.fail(&Failure {
                code: 1011,
                reason: "keepalive ping timeout".to_string(),
            }),
            None if now >= self.next_ping => {
                let mark = ping_mark();
                self.push_frame(9, &mark);
                self.ping = Some((mark, now));
            }
            _ => {}
        }
    }

    fn alarm(&self) -> Instant {
        let ping = match self.ping {
            Some((_, sent)) => sent + PING_TIMEOUT,
            None => self.next_ping,
        };
        match (self.deadline, self.phase) {
            (Some(deadline), Phase::Closing) => deadline,
            (Some(deadline), Phase::Open) => deadline.min(ping),
            (None, _) => ping,
        }
    }
}

struct Inner {
    state: RefCell<State>,
    arrived: Notify,
    wake: Notify,
    drained: Notify,
    lost: watch::Sender<bool>,
}

#[derive(Clone)]
pub struct WebSocket {
    pub request: Rc<Request>,
    inner: Rc<Inner>,
}

struct LostGuard(Rc<Inner>);

impl Drop for LostGuard {
    fn drop(&mut self) {
        self.0.state.borrow_mut().lost = true;
        self.0.lost.send_replace(true);
        self.0.arrived.notify_one();
        self.0.drained.notify_waiters();
    }
}

async fn pump(inner: Rc<Inner>, mut stream: TcpStream) {
    let _guard = LostGuard(inner.clone());
    let (mut reader, mut writer) = stream.split();
    let mut chunk = vec![0; 65536];
    let mut pending = Vec::new();
    let mut offset = 0;
    let mut ended = false;
    loop {
        let (paused, peer_eof, eof, alarm) = {
            let mut state = inner.state.borrow_mut();
            state.feed();
            if !state.frames.is_empty() {
                inner.arrived.notify_one();
            }
            if offset == pending.len() {
                pending = std::mem::take(&mut state.out);
                offset = 0;
                state.inflight = pending.len();
            }
            (state.paused, state.peer_eof, state.eof, state.alarm())
        };
        let writable = offset < pending.len();
        if !writable && eof && !ended {
            ended = true;
            let _ = writer.shutdown().await;
        }
        if peer_eof && ended && !writable {
            return;
        }
        tokio::select! {
            read = reader.read(&mut chunk), if !paused && !peer_eof => {
                let mut state = inner.state.borrow_mut();
                match read {
                    Ok(0) => {
                        state.feed();
                        state.peer_eof = true;
                        state.end();
                    }
                    Ok(size) => state.buffer.extend(&chunk[..size]),
                    Err(_) => return,
                }
            }
            written = writer.write(&pending[offset..]), if writable => {
                let Ok(size) = written else { return };
                offset += size;
                let mut state = inner.state.borrow_mut();
                state.inflight -= size;
                if state.inflight + state.out.len() <= WRITE_LOW {
                    inner.drained.notify_waiters();
                }
            }
            _ = inner.wake.notified() => {}
            _ = sleep_until(alarm) => {
                let now = Instant::now();
                let mut state = inner.state.borrow_mut();
                if state.deadline.is_some_and(|deadline| now >= deadline) {
                    return;
                }
                state.keep_alive(now);
            }
        }
    }
}

impl WebSocket {
    pub async fn accept(mut stream: TcpStream) -> Option<Self> {
        let limit = Instant::now() + OPEN_TIMEOUT;
        let mut buffer = Vec::new();
        let mut chunk = vec![0; 16384];
        let (request, used) = loop {
            match parse_request(&buffer) {
                Parsed::Done(done) => break done,
                Parsed::More => {}
                Parsed::Broken => {
                    refuse(&mut stream, b"", limit - Instant::now()).await;
                    return None;
                }
                Parsed::Refused(refusal) => {
                    refuse(&mut stream, &refusal.bytes(false), limit - Instant::now()).await;
                    return None;
                }
            }
            match tokio::time::timeout_at(limit, stream.read(&mut chunk)).await {
                Ok(Ok(size)) if size > 0 => buffer.extend(&chunk[..size]),
                _ => return None,
            }
        };
        let accept = match accept_key(&request) {
            Ok(accept) => accept,
            Err(refusal) => {
                refuse(&mut stream, &refusal.bytes(true), CLOSE_TIMEOUT).await;
                return None;
            }
        };
        let answer = format!(
            "HTTP/1.1 101 Switching Protocols\r\nDate: {}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\nServer: {SERVER}\r\n\r\n",
            clock::http_date(clock::time())
        );
        let sent = tokio::time::timeout_at(limit, stream.write_all(answer.as_bytes())).await;
        if !matches!(sent, Ok(Ok(()))) {
            return None;
        }
        let inner = Rc::new(Inner {
            state: RefCell::new(State::new(buffer.split_off(used))),
            arrived: Notify::new(),
            wake: Notify::new(),
            drained: Notify::new(),
            lost: watch::Sender::new(false),
        });
        tokio::task::spawn_local(pump(inner.clone(), stream));
        Some(Self {
            request: Rc::new(request),
            inner,
        })
    }

    fn queue(&self, message: &Message) -> Option<bool> {
        let mut state = self.inner.state.borrow_mut();
        if state.phase != Phase::Open || state.lost {
            return None;
        }
        match message {
            Message::Text(text) => state.push_frame(1, text.as_bytes()),
            Message::Binary(data) => state.push_frame(2, data),
        }
        Some(state.inflight + state.out.len() > WRITE_HIGH)
    }

    async fn wait_lost(&self) {
        let _ = self.inner.lost.subscribe().wait_for(|lost| *lost).await;
    }

    async fn closing(&self) {
        self.inner.state.borrow_mut().expect_close();
        self.inner.wake.notify_one();
        self.wait_lost().await;
    }
}

impl Socket for WebSocket {
    fn header(&self, name: &str) -> Vec<String> {
        self.request.all(name)
    }

    async fn recv(&self) -> Result<Message, Closed> {
        loop {
            let (found, lost) = {
                let mut state = self.inner.state.borrow_mut();
                let paused = state.paused;
                let found = state.take_message();
                if let Err(failure) = &found {
                    state.fail(failure);
                }
                if found.is_err() || paused != state.paused {
                    self.inner.wake.notify_one();
                }
                (found, state.lost)
            };
            match found {
                Ok(Some(message)) => return Ok(message),
                Ok(None) if lost => return Err(Closed),
                Ok(None) => self.inner.arrived.notified().await,
                Err(_) => {
                    self.wait_lost().await;
                    return Err(Closed);
                }
            }
        }
    }

    async fn send(&self, message: Message) -> Result<(), Closed> {
        let Some(waiting) = self.queue(&message) else {
            self.closing().await;
            return Err(Closed);
        };
        self.inner.wake.notify_one();
        if !waiting {
            return Ok(());
        }
        loop {
            let drained = self.inner.drained.notified();
            {
                let state = self.inner.state.borrow();
                if state.lost {
                    return Err(Closed);
                }
                if state.inflight + state.out.len() <= WRITE_LOW {
                    return Ok(());
                }
            }
            drained.await;
        }
    }

    async fn close(&self, code: u16, reason: &str) {
        {
            let mut state = self.inner.state.borrow_mut();
            if state.lost {
                return;
            }
            if state.phase == Phase::Open {
                state.send_close(code, reason);
            }
        }
        self.closing().await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn frame(first: u8, data: &[u8]) -> Vec<u8> {
        let mut out = vec![first];
        match data.len() {
            size @ 0..=125 => out.push(0x80 | size as u8),
            size => {
                out.push(0xfe);
                out.extend((size as u16).to_be_bytes());
            }
        }
        out.extend([1, 2, 3, 4]);
        out.extend(
            data.iter()
                .zip([1, 2, 3, 4].iter().cycle())
                .map(|(a, b)| a ^ b),
        );
        out
    }

    fn fed(bytes: &[u8]) -> State {
        let mut state = State::new(bytes.to_vec());
        state.feed();
        state
    }

    fn close_code(state: &State) -> Option<u16> {
        match state.out[..] {
            [0x88, _, high, low, ..] => Some(u16::from_be_bytes([high, low])),
            _ => None,
        }
    }

    #[test]
    fn broken_frames_close_with_the_expected_code() {
        let long = vec![0; 126];
        let cases = [
            (frame(0x83, b""), 1002),
            (vec![0x81, 0x00], 1002),
            (frame(0xc1, b"a"), 1002),
            (frame(0x80, b"a"), 1002),
            (frame(0x09, b"a"), 1002),
            (frame(0x89, &long), 1002),
            (frame(0x88, b"a"), 1002),
            (frame(0x88, &[3, 237]), 1002),
            (frame(0x88, &[3, 232, 0xff]), 1007),
            (vec![0x82, 0xff, 0, 0, 0, 0, 0, 1, 128, 1], 1009),
            (
                vec![0x82, 0xff, 255, 255, 255, 255, 255, 255, 255, 255],
                1009,
            ),
        ];
        for (bytes, code) in cases {
            let state = fed(&bytes);
            assert_eq!(close_code(&state), Some(code), "{bytes:?}");
            assert!(state.eof && state.buffer.is_empty());
        }
    }

    #[test]
    fn fragments_and_invalid_text() {
        let mut state = fed(&[frame(0x01, b"sal"), frame(0x89, b"p"), frame(0x80, b"ut")].concat());
        assert!(matches!(state.take_message(), Ok(Some(Message::Text(text))) if text == "salut"));
        assert_eq!(state.out, [0x8a, 1, b'p']);
        let mut state = fed(&frame(0x81, &[0xc3]));
        assert!(matches!(
            state.take_message(),
            Err(Failure { code: 1007, .. })
        ));
    }

    #[test]
    fn a_slow_reader_pauses_the_socket() {
        let mut state = fed(&frame(0x81, b"{}").repeat(5));
        assert!(state.paused);
        for _ in 0..4 {
            assert!(matches!(state.take_message(), Ok(Some(_))));
        }
        assert!(!state.paused);
    }

    proptest! {
        #[test]
        fn hostile_frames_never_panic(bytes in proptest::collection::vec(any::<u8>(), 0..300)) {
            let mut state = fed(&bytes);
            while let Ok(Some(_)) = state.take_message() {}
        }

        #[test]
        fn hostile_handshakes_never_panic(text in "(GET / HTTP/1.1\r\n)?([ -~]{0,30}(: [ -~]{0,20})?\r\n){0,8}") {
            if let Parsed::Done((request, _)) = parse_request(text.as_bytes()) {
                let _ = accept_key(&request);
            }
        }
    }
}
