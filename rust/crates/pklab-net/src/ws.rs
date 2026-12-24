use std::io;
use std::sync::Arc;
use std::time::Duration;

use pklab_wire::handshake::{accept_key, latin1, Headers, Lines, Parsed};
use pklab_wire::text::{b64encode, random};
use pklab_wire::ws::{Limits, WebSocket};
use rustls::ClientConfig;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::time::timeout;

use crate::net::{self, Target};

pub const STREAM_PATH: &str = "/v1/coop-stream";
const HEAD_LIMIT: usize = 65_536;

#[derive(Clone)]
pub struct Connection {
    pub target: Target,
    pub headers: Vec<(&'static str, String)>,
    pub limits: Limits,
    pub open_timeout: Duration,
    pub proxied: bool,
    pub tls: Option<Arc<ClientConfig>>,
}

fn broken(reason: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, reason)
}

async fn head(stream: &mut (impl AsyncRead + Unpin)) -> io::Result<(Vec<u8>, Vec<u8>)> {
    let mut buffer = Vec::new();
    let mut chunk = [0; 4096];
    loop {
        if let Some(end) = net::head_end(&buffer) {
            let rest = buffer.split_off(end);
            return Ok((buffer, rest));
        }
        if buffer.len() > HEAD_LIMIT {
            return Err(broken("head too long"));
        }
        match stream.read(&mut chunk).await? {
            0 => return Err(io::ErrorKind::UnexpectedEof.into()),
            size => buffer.extend(&chunk[..size]),
        }
    }
}

fn accepted(head: &[u8], key: &str) -> Option<Headers> {
    let mut lines = Lines {
        buffer: head,
        at: 0,
    };
    let Parsed::Done(status) = lines.next_line() else {
        return None;
    };
    let status = latin1(status);
    let mut words = status.splitn(3, ' ');
    if words.next() != Some("HTTP/1.1") || words.next() != Some("101") {
        return None;
    }
    let Parsed::Done(headers) = lines.headers() else {
        return None;
    };
    let connection = headers.list("Connection", "token", false).ok()?;
    let upgrade = headers.list("Upgrade", "token", true).ok()?;
    let is = |wanted: &'static str| move |value: &String| value.eq_ignore_ascii_case(wanted);
    let sound = connection.iter().any(is("upgrade"))
        && upgrade.len() == 1
        && upgrade.iter().any(is("websocket"))
        && headers.all("Sec-WebSocket-Accept") == [accept_key(key)]
        && headers.all("Sec-WebSocket-Extensions").is_empty()
        && headers.all("Sec-WebSocket-Protocol").is_empty();
    sound.then_some(headers)
}

impl Connection {
    fn request(&self, key: &str) -> String {
        let target = &self.target;
        let port = match (target.secure, target.port) {
            (true, 443) | (false, 80) => String::new(),
            (_, port) => format!(":{port}"),
        };
        let extra: String = self
            .headers
            .iter()
            .map(|(name, value)| format!("{name}: {value}\r\n"))
            .collect();
        format!(
            "GET {STREAM_PATH} HTTP/1.1\r\nHost: {}{port}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\
             Sec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\n{extra}\
             User-Agent: Python/3.11 websockets/17.4\r\n\r\n",
            target.bracketed()
        )
    }

    async fn shake<S>(&self, mut stream: S) -> io::Result<WebSocket>
    where
        S: AsyncRead + AsyncWrite + Unpin + 'static,
    {
        let key = b64encode(&random::<16>().map_err(io::Error::other)?);
        stream.write_all(self.request(&key).as_bytes()).await?;
        stream.flush().await?;
        let (head, rest) = head(&mut stream).await?;
        let headers = accepted(&head, &key).ok_or_else(|| broken("handshake"))?;
        Ok(WebSocket::start(stream, rest, headers, self.limits))
    }

    async fn establish(&self) -> io::Result<WebSocket> {
        if self
            .headers
            .iter()
            .any(|(_, value)| value.chars().any(char::is_control))
        {
            return Err(broken("header"));
        }
        let target = &self.target;
        let schemes: &[&str] = if target.secure {
            &["wss", "socks", "https"]
        } else {
            &["ws", "socks", "https", "http"]
        };
        let proxy = if self.proxied {
            net::proxy_for(target, schemes)?
        } else {
            None
        };
        let (host, port) = proxy.as_ref().map_or((&target.host, target.port), |proxy| {
            (&proxy.host, proxy.port)
        });
        net::guard(host)?;
        let mut stream = TcpStream::connect((host.as_str(), port)).await?;
        stream.set_nodelay(true)?;
        if let Some(proxy) = &proxy {
            let request = net::connect_request(target, proxy);
            stream.write_all(request.as_bytes()).await?;
            net::tunnel_open(&head(&mut stream).await?.0)?;
        }
        if !target.secure {
            return self.shake(stream).await;
        }
        let config = match &self.tls {
            Some(config) => config.clone(),
            None => net::tls()?,
        };
        let connector = tokio_rustls::TlsConnector::from(config);
        let stream = connector.connect(target.server_name()?, stream).await?;
        self.shake(stream).await
    }

    pub async fn open(&self) -> io::Result<WebSocket> {
        timeout(self.open_timeout, self.establish())
            .await
            .unwrap_or_else(|_| Err(io::ErrorKind::TimedOut.into()))
    }
}

pub fn run_local<T>(work: impl std::future::Future<Output = T>) -> io::Result<T> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let local = tokio::task::LocalSet::new();
    Ok(local.block_on(&runtime, work))
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn only_an_exact_upgrade_is_accepted() {
        let good = |accept: &str, more: &str| {
            format!(
                "HTTP/1.1 101 Switching\r\nUpgrade: WebSocket\r\nConnection: keep-alive, Upgrade\r\n\
                 Sec-WebSocket-Accept: {accept}\r\n{more}\r\n"
            )
        };
        let key = "dGhlIHNhbXBsZSBub25jZQ==";
        let accept = "s3pPLMBiTxaQ9kYGzzhZRbK+xOo=";
        assert!(accepted(good(accept, "").as_bytes(), key).is_some());
        for bad in [
            good("autre", ""),
            good(accept, "Sec-WebSocket-Extensions: permessage-deflate\r\n"),
            good(accept, "Sec-WebSocket-Protocol: x\r\n"),
            good(accept, &format!("Sec-WebSocket-Accept: {accept}\r\n")),
            good(accept, "").replace("101", "200"),
            good(accept, "").replace("WebSocket\r\nC", "h2c\r\nC"),
            good(accept, "").replace("keep-alive, Upgrade", "close"),
        ] {
            assert!(accepted(bad.as_bytes(), key).is_none(), "{bad}");
        }
    }

    proptest! {
        #[test]
        fn hostile_answers_never_panic(bytes in proptest::collection::vec(any::<u8>(), 0..300)) {
            let _ = accepted(&bytes, "x");
            let _ = net::head_end(&bytes);
            let _ = net::tunnel_open(&bytes);
        }
    }
}
