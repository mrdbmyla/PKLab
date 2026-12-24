use std::cell::RefCell;
use std::collections::VecDeque;
use std::future::Future;
use std::rc::Rc;
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::sync::{watch, Notify};
use tokio::time::{sleep_until, Instant};

use crate::handshake::Headers;
use crate::text::random_mark;

const PING_INTERVAL: Duration = Duration::from_secs(20);
const MAX_FRAGMENTS: usize = 4096;

#[derive(Clone, Debug, PartialEq)]
pub enum Message {
    Text(String),
    Binary(Vec<u8>),
}

#[derive(Debug)]
pub struct Closed;

#[allow(async_fn_in_trait)]
pub trait Socket {
    fn header(&self, name: &str) -> Vec<String>;
    async fn recv(&self) -> std::result::Result<Message, Closed>;
    async fn send(&self, message: Message) -> std::result::Result<(), Closed>;
    async fn close(&self, code: u16, reason: &str);
}

#[derive(Clone, Copy)]
pub struct Limits {
    pub client: bool,
    pub max_size: usize,
    pub queue: (usize, usize),
    pub write: (usize, usize),
    pub ping_timeout: Duration,
    pub close_timeout: Duration,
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
    limits: Limits,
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
    fn new(buffer: Vec<u8>, limits: Limits) -> Self {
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
            limits,
        }
    }

    fn push_frame(&mut self, opcode: u8, data: &[u8]) {
        self.out.push(0x80 | opcode);
        let masked = if self.limits.client { 0x80 } else { 0 };
        match data.len() {
            size @ 0..=125 => self.out.push(masked | size as u8),
            size @ 126..=65535 => {
                self.out.push(masked | 126);
                self.out.extend((size as u16).to_be_bytes());
            }
            size => {
                self.out.push(masked | 127);
                self.out.extend((size as u64).to_be_bytes());
            }
        }
        if self.limits.client {
            let mask = random_mark();
            self.out.extend(mask);
            self.out
                .extend(data.iter().zip(mask.iter().cycle()).map(|(a, b)| a ^ b));
        } else {
            self.out.extend(data);
        }
    }

    fn expect_close(&mut self) {
        self.deadline
            .get_or_insert_with(|| Instant::now() + self.limits.close_timeout);
    }

    fn send_close(&mut self, code: u16, reason: &str) {
        let mut data = code.to_be_bytes().to_vec();
        data.extend(reason.as_bytes());
        self.push_frame(8, &data);
        self.phase = Phase::Closing;
        self.expect_close();
    }

    fn end(&mut self) {
        self.eof |= self.peer_eof || !self.limits.client;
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
        if (second & 128 == 0) != self.limits.client {
            return failure(1002, "incorrect masking");
        }
        let limit = self.limits.max_size;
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
        let most = limit - self.current_size.unwrap_or(0).min(limit);
        if size > most as u64 {
            let after = self
                .current_size
                .map_or(String::new(), |read| format!("after reading {read} bytes "));
            return failure(
                1009,
                &format!("frame with {size} bytes {after}exceeds limit of {limit} bytes"),
            );
        }
        let size = size as usize;
        let masking = if self.limits.client { 0 } else { 4 };
        let Some((mask, data)) = rest.split_at_checked(masking) else {
            return Ok(None);
        };
        let Some(data) = data.get(..size) else {
            return Ok(None);
        };
        let data: Vec<u8> = if mask.is_empty() {
            data.to_vec()
        } else {
            data.iter()
                .zip(mask.iter().cycle())
                .map(|(byte, mask)| byte ^ mask)
                .collect()
        };
        let (first, fin) = (*first, first & 128 != 0);
        self.buffer.drain(..2 + extra + masking + size);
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
        if self.frames.len() > self.limits.queue.0 {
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
            if self.frames.len() <= self.limits.queue.1 {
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
            Some((_, sent)) if now >= sent + self.limits.ping_timeout => self.fail(&Failure {
                code: 1011,
                reason: "keepalive ping timeout".to_string(),
            }),
            None if now >= self.next_ping => {
                let mark = random_mark();
                self.push_frame(9, &mark);
                self.ping = Some((mark, now));
            }
            _ => {}
        }
    }

    fn alarm(&self) -> Instant {
        let ping = match self.ping {
            Some((_, sent)) => sent + self.limits.ping_timeout,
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
    pub headers: Rc<Headers>,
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

async fn pump<S>(inner: Rc<Inner>, stream: S)
where
    S: AsyncRead + AsyncWrite + Unpin + 'static,
{
    let _guard = LostGuard(inner.clone());
    let (mut reader, mut writer) = tokio::io::split(stream);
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
                if state.inflight + state.out.len() <= state.limits.write.1 {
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
    pub fn start<S>(stream: S, buffer: Vec<u8>, headers: Headers, limits: Limits) -> Self
    where
        S: AsyncRead + AsyncWrite + Unpin + 'static,
    {
        let inner = Rc::new(Inner {
            state: RefCell::new(State::new(buffer, limits)),
            arrived: Notify::new(),
            wake: Notify::new(),
            drained: Notify::new(),
            lost: watch::Sender::new(false),
        });
        tokio::task::spawn_local(pump(inner.clone(), stream));
        Self {
            headers: Rc::new(headers),
            inner,
        }
    }

    pub async fn try_recv(&self) -> Result<Option<Message>, Closed> {
        for _ in 0..3 {
            tokio::task::yield_now().await;
            let mut received = std::pin::pin!(self.recv());
            let ready = std::future::poll_fn(|context| {
                std::task::Poll::Ready(match received.as_mut().poll(context) {
                    std::task::Poll::Ready(message) => Some(message),
                    std::task::Poll::Pending => None,
                })
            });
            if let Some(message) = ready.await {
                return message.map(Some);
            }
        }
        Ok(None)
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
        Some(state.inflight + state.out.len() > state.limits.write.0)
    }

    async fn wait_lost(&self) {
        let _ = self.inner.lost.subscribe().wait_for(|lost| *lost).await;
    }

    async fn closing(&self) {
        {
            let mut state = self.inner.state.borrow_mut();
            state.expect_close();
            if state.limits.client {
                state.paused = false;
            }
        }
        self.inner.wake.notify_one();
        self.wait_lost().await;
    }
}

impl Socket for WebSocket {
    fn header(&self, name: &str) -> Vec<String> {
        self.headers.all(name)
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
                if state.inflight + state.out.len() <= state.limits.write.1 {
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

    const SERVER: Limits = Limits {
        client: false,
        max_size: 96 * 1024,
        queue: (4, 1),
        write: (2048, 512),
        ping_timeout: Duration::from_secs(10),
        close_timeout: Duration::from_secs(1),
    };

    fn fed(bytes: &[u8]) -> State {
        let mut state = State::new(bytes.to_vec(), SERVER);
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

    #[test]
    fn a_client_masks_and_waits_for_the_server_to_leave() {
        let limits = Limits {
            client: true,
            max_size: 512,
            ..SERVER
        };
        let mut state = State::new(vec![0x81, 2, b'o', b'k', 0x88, 2, 3, 232], limits);
        state.feed();
        assert!(matches!(state.take_message(), Ok(Some(Message::Text(text))) if text == "ok"));
        assert_eq!(state.out[..2], [0x88, 0x82]);
        let open: Vec<u8> = (6..8).map(|at| state.out[at] ^ state.out[at - 4]).collect();
        assert_eq!(open, [3, 232]);
        assert!(!state.eof && state.phase == Phase::Closing);
        for bytes in [vec![0x81, 0x80, 0, 0, 0, 0], vec![0x82, 126, 2, 1]] {
            let mut state = State::new(bytes, limits);
            state.feed();
            assert!(state.phase == Phase::Closing && !state.eof);
        }
    }

    proptest! {
        #[test]
        fn hostile_servers_never_panic(bytes in proptest::collection::vec(any::<u8>(), 0..300)) {
            let mut state = State::new(bytes, Limits { client: true, max_size: 512, ..SERVER });
            state.feed();
            while let Ok(Some(_)) = state.take_message() {}
        }

        #[test]
        fn hostile_frames_never_panic(bytes in proptest::collection::vec(any::<u8>(), 0..300)) {
            let mut state = fed(&bytes);
            while let Ok(Some(_)) = state.take_message() {}
        }
    }
}
