use std::io::{self, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::Arc;
use std::time::{Duration, Instant};

use rustls::{ClientConfig, ClientConnection, StreamOwned};

use crate::net::{self, Target, STEP};

const HEAD_LIMIT: usize = 65_536;
const BODY_LIMIT: usize = 1_000_000;
const TOTAL: Duration = Duration::from_secs(60);

enum Conn {
    Plain(TcpStream),
    Tls(Box<StreamOwned<ClientConnection, TcpStream>>),
}

struct Exchange {
    conn: Conn,
    buffer: Vec<u8>,
    deadline: Instant,
    ended: bool,
}

fn late() -> io::Error {
    io::ErrorKind::TimedOut.into()
}

fn broken(reason: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, reason)
}

pub fn dial(host: &str, port: u16, step: Duration) -> io::Result<TcpStream> {
    net::guard(host)?;
    let mut last = io::Error::from(io::ErrorKind::AddrNotAvailable);
    for address in (host, port).to_socket_addrs()? {
        match TcpStream::connect_timeout(&address, step) {
            Ok(stream) => return Ok(stream),
            Err(error) => last = error,
        }
    }
    Err(last)
}

impl Conn {
    fn socket(&self) -> &TcpStream {
        match self {
            Conn::Plain(stream) => stream,
            Conn::Tls(stream) => &stream.sock,
        }
    }

    fn step(&self, deadline: Instant) -> io::Result<()> {
        let left = deadline.saturating_duration_since(Instant::now()).min(STEP);
        if left.is_zero() {
            return Err(late());
        }
        self.socket().set_read_timeout(Some(left))?;
        self.socket().set_write_timeout(Some(left))
    }
}

impl Exchange {
    fn write(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.conn.step(self.deadline)?;
        match &mut self.conn {
            Conn::Plain(stream) => stream.write_all(bytes),
            Conn::Tls(stream) => stream.write_all(bytes).and_then(|()| stream.flush()),
        }
    }

    fn fill(&mut self) -> io::Result<bool> {
        if self.ended {
            return Ok(false);
        }
        self.conn.step(self.deadline)?;
        let mut chunk = [0; 16_384];
        let read = match &mut self.conn {
            Conn::Plain(stream) => stream.read(&mut chunk),
            Conn::Tls(stream) => stream.read(&mut chunk),
        };
        match read {
            Ok(0) => self.ended = true,
            Ok(size) => self.buffer.extend(&chunk[..size]),
            Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => self.ended = true,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
        Ok(!self.ended)
    }

    fn head(&mut self) -> io::Result<Vec<u8>> {
        loop {
            if let Some(end) = net::head_end(&self.buffer) {
                let rest = self.buffer.split_off(end);
                return Ok(std::mem::replace(&mut self.buffer, rest));
            }
            if self.buffer.len() > HEAD_LIMIT {
                return Err(broken("head too long"));
            }
            if !self.fill()? {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
        }
    }

    fn take(&mut self, size: usize) -> io::Result<Vec<u8>> {
        while self.buffer.len() < size && self.fill()? {}
        let size = size.min(self.buffer.len());
        let rest = self.buffer.split_off(size);
        Ok(std::mem::replace(&mut self.buffer, rest))
    }

    fn line(&mut self) -> io::Result<Vec<u8>> {
        loop {
            if let Some(end) = self.buffer.iter().position(|&byte| byte == b'\n') {
                return self.take(end + 1);
            }
            if self.buffer.len() > HEAD_LIMIT || !self.fill()? {
                return Err(broken("chunk"));
            }
        }
    }

    fn chunked(&mut self) -> io::Result<Vec<u8>> {
        let mut body = Vec::new();
        while body.len() < BODY_LIMIT {
            let line = self.line()?;
            let line = String::from_utf8_lossy(&line);
            let size = line.split(';').next().unwrap_or("").trim();
            let size = usize::from_str_radix(size, 16).map_err(|_| broken("chunk"))?;
            if size == 0 {
                return Ok(body);
            }
            let size = size.min(BODY_LIMIT - body.len());
            let part = self.take(size)?;
            if part.len() < size {
                return Err(broken("chunk"));
            }
            body.extend(part);
            if body.len() < BODY_LIMIT && self.line()?.iter().any(|b| !b"\r\n".contains(b)) {
                return Err(broken("chunk"));
            }
        }
        Ok(body)
    }

    fn response(&mut self) -> io::Result<Vec<u8>> {
        loop {
            let head = self.head()?;
            let head: String = head.iter().map(|&byte| byte as char).collect();
            let mut lines = head.lines();
            let mut words = lines.next().unwrap_or("").split_ascii_whitespace();
            if !words.next().is_some_and(|word| word.starts_with("HTTP/")) {
                return Err(broken("status"));
            }
            let status = words.next().and_then(|word| word.parse::<u16>().ok());
            let status = status
                .filter(|status| (100..1000).contains(status))
                .ok_or_else(|| broken("status"))?;
            if status == 100 {
                continue;
            }
            if status < 200 || matches!(status, 204 | 304) {
                return Ok(Vec::new());
            }
            let find = |name: &str| {
                lines
                    .clone()
                    .filter_map(|line| line.split_once(':'))
                    .find(|(key, _)| key.eq_ignore_ascii_case(name))
                    .map(|(_, value)| value.trim().to_string())
            };
            if find("Transfer-Encoding").is_some_and(|value| value.eq_ignore_ascii_case("chunked"))
            {
                return self.chunked();
            }
            let length = find("Content-Length").and_then(|value| value.parse::<usize>().ok());
            return self.take(length.unwrap_or(BODY_LIMIT).min(BODY_LIMIT));
        }
    }
}

pub fn request_bytes(prefix: &str, target: &Target, path: &str, token: &str, body: &str) -> String {
    format!(
        "POST {prefix}{path} HTTP/1.1\r\nAccept-Encoding: identity\r\nContent-Length: {}\r\nHost: {}\r\n\
         User-Agent: Python-urllib/3.11\r\nAuthorization: Bearer {token}\r\n\
         Content-Type: application/json\r\nConnection: close\r\n\r\n{body}",
        body.len(),
        target.netloc
    )
}

pub fn post(
    tls: Option<&Arc<ClientConfig>>,
    target: &Target,
    path: &str,
    token: &str,
    body: &str,
) -> io::Result<Vec<u8>> {
    if token.chars().any(char::is_control) {
        return Err(broken("header"));
    }
    let scheme = if target.secure { "https" } else { "http" };
    let proxy = net::proxy_for(target, &[scheme])?;
    let (host, port) = proxy.as_ref().map_or((&target.host, target.port), |proxy| {
        (&proxy.host, proxy.port)
    });
    let stream = dial(host, port, STEP)?;
    stream.set_nodelay(true)?;
    let mut exchange = Exchange {
        conn: Conn::Plain(stream),
        buffer: Vec::new(),
        deadline: Instant::now() + TOTAL,
        ended: false,
    };
    let mut prefix = String::new();
    if let Some(proxy) = &proxy {
        if target.secure {
            exchange.write(net::connect_request(target, proxy).as_bytes())?;
            net::tunnel_open(&exchange.head()?)?;
        } else {
            prefix = format!("http://{}", target.netloc);
        }
    }
    if target.secure {
        let config = match tls {
            Some(config) => config.clone(),
            None => net::tls()?,
        };
        let session =
            ClientConnection::new(config, target.server_name()?).map_err(io::Error::other)?;
        exchange.conn = match exchange.conn {
            Conn::Plain(stream) => Conn::Tls(Box::new(StreamOwned::new(session, stream))),
            conn => conn,
        };
    }
    exchange.write(request_bytes(&prefix, target, path, token, body).as_bytes())?;
    exchange.response()
}
