use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::time::{timeout, Instant};

use pklab_wire::handshake::{self, latin1, Headers, Lines, Parsed};
use pklab_wire::ws::Limits;
pub use pklab_wire::ws::{Closed, Message, Socket, WebSocket};

use crate::clock;
use crate::text::b64decode;
use crate::video::VIDEO_LIMIT;

const OPEN_TIMEOUT: Duration = Duration::from_secs(4);
const CLOSE_TIMEOUT: Duration = Duration::from_secs(1);
const LIMITS: Limits = Limits {
    client: false,
    max_size: VIDEO_LIMIT,
    queue: (4, 1),
    write: (2048, 512),
    ping_timeout: Duration::from_secs(10),
    close_timeout: CLOSE_TIMEOUT,
};
const SERVER: &str = concat!("pklab-relay/", env!("CARGO_PKG_VERSION"));

struct Request {
    path: String,
    method: String,
    protocol: String,
    headers: Headers,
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

enum Step<T> {
    More,
    Broken,
    Refused(Refusal),
    Done(T),
}

fn parse_request(buffer: &[u8]) -> Step<(Request, usize)> {
    let mut lines = Lines { buffer, at: 0 };
    let line = match lines.next_line() {
        Parsed::Done(line) => line,
        Parsed::More => return Step::More,
        Parsed::Broken => return Step::Broken,
        Parsed::TooLong(reason) => {
            return Step::Refused(Refusal::new(414, "Request-URI Too Long", &reason))
        }
    };
    let words: Vec<&[u8]> = line.splitn(3, |&byte| byte == b' ').collect();
    let [method, path, protocol] = words[..] else {
        return Step::Broken;
    };
    if !matches!(protocol, b"HTTP/1.1" | b"HTTP/1.0") || !method.is_ascii() || !path.is_ascii() {
        return Step::Broken;
    }
    let headers = match lines.headers() {
        Parsed::Done(headers) => headers,
        Parsed::More => return Step::More,
        Parsed::Broken => return Step::Broken,
        Parsed::TooLong(reason) => {
            let phrase = "Request Header Fields Too Large";
            return Step::Refused(Refusal::new(431, phrase, &reason));
        }
    };
    if !headers.all("Transfer-Encoding").is_empty()
        || headers.all("Content-Length").iter().any(|size| size != "0")
    {
        return Step::Broken;
    }
    let request = Request {
        path: latin1(path),
        method: latin1(method),
        protocol: latin1(protocol),
        headers,
    };
    Step::Done((request, lines.at))
}

fn single(request: &Request, name: &str) -> Result<String, Refusal> {
    let mut values = request.headers.all(name);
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
        let found = request.headers.list(name, expected, slash);
        found.map_err(|detail| Refusal::header(name, Some(&detail)))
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
    if request.headers.all("Origin").len() > 1 {
        return Err(Refusal::header("Origin", Some("multiple values")));
    }
    gather("Sec-WebSocket-Protocol", "token", false)?;
    Ok(handshake::accept_key(&key))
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

pub async fn accept(mut stream: TcpStream) -> Option<(String, WebSocket)> {
    let limit = Instant::now() + OPEN_TIMEOUT;
    let mut buffer = Vec::new();
    let mut chunk = vec![0; 16384];
    let (request, used) = loop {
        match parse_request(&buffer) {
            Step::Done(done) => break done,
            Step::More => {}
            Step::Broken => {
                refuse(&mut stream, b"", limit - Instant::now()).await;
                return None;
            }
            Step::Refused(refusal) => {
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
    let rest = buffer.split_off(used);
    let socket = WebSocket::start(stream, rest, request.headers, LIMITS);
    Some((request.path, socket))
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn hostile_handshakes_never_panic(text in "(GET / HTTP/1.1\r\n)?([ -~]{0,30}(: [ -~]{0,20})?\r\n){0,8}") {
            if let Step::Done((request, _)) = parse_request(text.as_bytes()) {
                let _ = accept_key(&request);
            }
        }
    }
}
