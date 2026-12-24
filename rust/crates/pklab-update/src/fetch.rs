use pklab_net::http::dial;
use pklab_net::net::{self, Target};
use rustls::{ClientConnection, StreamOwned};
use std::collections::HashMap;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::time::Duration;
use url::Url;

const HEAD_LIMIT: u64 = 65_536;
const MAX_REPEATS: u32 = 4;
const MAX_REDIRECTS: usize = 10;

#[derive(Debug)]
pub enum Failure {
    Status(u16),
    Link(io::Error),
}

impl From<io::Error> for Failure {
    fn from(error: io::Error) -> Self {
        Self::Link(error)
    }
}

enum Conn {
    Plain(TcpStream),
    Tls(Box<StreamOwned<ClientConnection, TcpStream>>),
}

impl Read for Conn {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let read = match self {
            Conn::Plain(stream) => stream.read(buffer),
            Conn::Tls(stream) => stream.read(buffer),
        };
        match read {
            Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => Ok(0),
            other => other,
        }
    }
}

impl Conn {
    fn send(&mut self, bytes: &[u8]) -> io::Result<()> {
        match self {
            Conn::Plain(stream) => stream.write_all(bytes),
            Conn::Tls(stream) => stream.write_all(bytes).and_then(|()| stream.flush()),
        }
    }
}

enum Body {
    Sized(u64),
    Chunked { left: u64, first: bool },
    Open,
    Done,
}

pub struct Reply {
    conn: BufReader<Conn>,
    body: Body,
    pub announced: u64,
}

fn broken(reason: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, reason)
}

fn line(from: &mut BufReader<Conn>) -> io::Result<String> {
    let mut raw = Vec::new();
    from.by_ref().take(HEAD_LIMIT).read_until(b'\n', &mut raw)?;
    if raw.pop() != Some(b'\n') {
        return Err(broken("ligne"));
    }
    Ok(raw.iter().map(|&byte| byte as char).collect::<String>())
}

struct Head {
    status: u16,
    fields: Vec<(String, String)>,
}

impl Head {
    fn read(from: &mut BufReader<Conn>) -> io::Result<Self> {
        loop {
            let first = line(from)?;
            let mut words = first.split_ascii_whitespace();
            let status = words
                .next()
                .filter(|word| word.starts_with("HTTP/"))
                .and_then(|_| words.next()?.parse().ok())
                .filter(|status| (100..1000).contains(status))
                .ok_or_else(|| broken("statut"))?;
            let mut fields = Vec::new();
            loop {
                let next = line(from)?;
                let next = next.trim_end_matches('\r');
                if next.is_empty() {
                    break;
                }
                if fields.len() >= 100 {
                    return Err(broken("trop d'en-têtes"));
                }
                if let Some((name, value)) = next.split_once(':') {
                    fields.push((name.to_ascii_lowercase(), value.trim().to_string()));
                }
            }
            if status != 100 {
                return Ok(Self { status, fields });
            }
        }
    }

    fn field(&self, name: &str) -> Option<&str> {
        let found = self.fields.iter().find(|(known, _)| known == name);
        found.map(|(_, value)| value.as_str())
    }
}

impl Reply {
    fn chunk(&mut self, first: bool) -> io::Result<u64> {
        if !first && !line(&mut self.conn)?.trim().is_empty() {
            return Err(broken("morceau"));
        }
        let size = line(&mut self.conn)?;
        let size = size.split(';').next().unwrap_or("").trim();
        u64::from_str_radix(size, 16).map_err(|_| broken("morceau"))
    }
}

impl Read for Reply {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if buffer.is_empty() {
            return Ok(0);
        }
        if let Body::Chunked { left: 0, first } = self.body {
            let left = self.chunk(first)?;
            self.body = if left == 0 {
                Body::Done
            } else {
                Body::Chunked { left, first: false }
            };
        }
        let left = match self.body {
            Body::Done => return Ok(0),
            Body::Open => u64::MAX,
            Body::Sized(left) | Body::Chunked { left, .. } => left,
        };
        let size = usize::try_from(left).map_or(buffer.len(), |left| left.min(buffer.len()));
        let read = self.conn.read(&mut buffer[..size])?;
        match &mut self.body {
            Body::Chunked { .. } if read == 0 => return Err(io::ErrorKind::UnexpectedEof.into()),
            Body::Sized(left) | Body::Chunked { left, .. } => *left -= read as u64,
            Body::Open | Body::Done => {}
        }
        Ok(read)
    }
}

fn connect(url: &Url, step: Duration) -> io::Result<(Conn, String, String)> {
    let host = url.host_str().ok_or_else(|| broken("adresse"))?;
    let port = url.port().map_or(String::new(), |port| format!(":{port}"));
    let target = Target::parse(&format!("{}://{host}{port}", url.scheme()))
        .filter(|_| url.username().is_empty() && url.password().is_none())
        .ok_or_else(|| broken("adresse"))?;
    let proxy = net::proxy_for(&target, &[url.scheme()])?;
    let (host, port) = proxy.as_ref().map_or((&target.host, target.port), |proxy| {
        (&proxy.host, proxy.port)
    });
    let stream = dial(host, port, step)?;
    stream.set_nodelay(true)?;
    stream.set_read_timeout(Some(step))?;
    stream.set_write_timeout(Some(step))?;
    let mut conn = Conn::Plain(stream);
    let mut prefix = String::new();
    let mut extra = String::new();
    if let Some(proxy) = &proxy {
        if target.secure {
            conn.send(net::connect_request(&target, proxy).as_bytes())?;
            let mut head = Vec::new();
            while net::head_end(&head).is_none() {
                let mut byte = [0];
                if head.len() as u64 > HEAD_LIMIT || conn.read(&mut byte)? == 0 {
                    return Err(broken("mandataire"));
                }
                head.extend(byte);
            }
            net::tunnel_open(&head)?;
        } else {
            prefix = format!("http://{}", target.netloc);
            if let Some(auth) = &proxy.auth {
                extra = format!("Proxy-Authorization: {auth}\r\n");
            }
        }
    }
    if let (true, Conn::Plain(stream)) = (target.secure, &conn) {
        let session =
            ClientConnection::new(net::tls()?, target.server_name()?).map_err(io::Error::other)?;
        conn = Conn::Tls(Box::new(StreamOwned::new(session, stream.try_clone()?)));
    }
    Ok((conn, prefix, format!("Host: {}\r\n{extra}", target.netloc)))
}

fn once(url: &Url, accept: &str, step: Duration) -> io::Result<(Head, BufReader<Conn>)> {
    let (mut conn, prefix, host) = connect(url, step)?;
    let query = url
        .query()
        .map_or(String::new(), |query| format!("?{query}"));
    let request = format!(
        "GET {prefix}{}{query} HTTP/1.1\r\nAccept-Encoding: identity\r\n{host}\
         User-Agent: PKLab\r\nAccept: {accept}\r\nConnection: close\r\n\r\n",
        url.path()
    );
    conn.send(request.as_bytes())?;
    let mut reader = BufReader::with_capacity(65_536, conn);
    Ok((Head::read(&mut reader)?, reader))
}

pub fn get(url: &str, accept: &str, step: Duration) -> Result<Reply, Failure> {
    let web = |url: &Url| matches!(url.scheme(), "http" | "https");
    let mut url = Url::parse(url)
        .ok()
        .filter(web)
        .ok_or_else(|| broken("adresse"))?;
    let mut seen: HashMap<Url, u32> = HashMap::new();
    loop {
        let (head, conn) = once(&url, accept, step)?;
        let next = head.field("location").or_else(|| head.field("uri"));
        match (head.status, next) {
            (200..=299, _) => {
                let number = |value: &str| value.trim().parse::<i64>().ok();
                let length = head
                    .field("content-length")
                    .and_then(number)
                    .and_then(|size| u64::try_from(size).ok());
                let chunked = head
                    .field("transfer-encoding")
                    .is_some_and(|value| value.eq_ignore_ascii_case("chunked"));
                let body = match length {
                    _ if head.status == 204 => Body::Done,
                    _ if chunked => Body::Chunked {
                        left: 0,
                        first: true,
                    },
                    Some(size) => Body::Sized(size),
                    None => Body::Open,
                };
                return Ok(Reply {
                    conn,
                    body,
                    announced: length.unwrap_or(0),
                });
            }
            (301 | 302 | 303 | 307 | 308, Some(next)) => {
                let next = url.join(next).ok().filter(web);
                let next = next.ok_or(Failure::Status(head.status))?;
                let repeats = seen.get(&next).copied().unwrap_or(0);
                if repeats >= MAX_REPEATS || seen.len() >= MAX_REDIRECTS {
                    return Err(Failure::Status(head.status));
                }
                seen.insert(next.clone(), repeats + 1);
                url = next;
            }
            (status, _) => return Err(Failure::Status(status)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tests_never_leave_the_machine() {
        for url in [
            "https://api.github.com/",
            "https://github.com/x",
            "https://social.pklab.fr/",
            "http://192.0.2.1/",
            "http://exemple.invalid/",
        ] {
            match get(url, "*/*", Duration::from_secs(1)) {
                Err(Failure::Link(error)) => {
                    assert_eq!(error.kind(), io::ErrorKind::PermissionDenied, "{url}");
                }
                _ => panic!("{url}"),
            }
        }
        for url in ["", "ftp://127.0.0.1/", "file:///C:/x", "http://"] {
            assert!(get(url, "*/*", Duration::from_secs(1)).is_err(), "{url}");
        }
    }
}
