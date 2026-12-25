use crate::app::App;
use crate::http::{Call, Method, Reply, BODY_MAX};
use crate::routes;
use crate::spectate::Feed;
use axum::body::{Body, Bytes};
use axum::extract::{Request, State};
use axum::http::request::Parts;
use axum::http::{header, HeaderName, HeaderValue, StatusCode};
use axum::response::Response;
use http_body_util::channel::Channel;
use http_body_util::{BodyExt, Limited};
use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::time::{Duration, Instant};

const REFUSED_MAX: usize = 1 << 16;
const SLOW_READER: Duration = Duration::from_secs(1);

pub fn bind(port: u16) -> io::Result<TcpListener> {
    TcpListener::bind((Ipv4Addr::LOCALHOST, port))
}

fn answers(port: u16) -> bool {
    let ask = || -> io::Result<usize> {
        let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
        let mut link = TcpStream::connect_timeout(&address, Duration::from_millis(500))?;
        link.set_read_timeout(Some(Duration::from_secs(2)))?;
        write!(
            link,
            "GET /api/check-update?local=1 HTTP/1.1\r\nHost: localhost:{port}\r\nConnection: close\r\n\r\n"
        )?;
        link.read(&mut [0; 16])
    };
    ask().is_ok_and(|size| size > 0)
}

pub fn claim(port: u16, patience: Duration) -> Option<TcpListener> {
    let end = Instant::now() + patience;
    loop {
        if let Ok(listener) = bind(port) {
            return Some(listener);
        }
        if answers(port) || Instant::now() >= end {
            return None;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

fn target(parts: &Parts) -> String {
    let raw = if parts.uri.authority().is_some() {
        parts.uri.to_string()
    } else {
        parts
            .uri
            .path_and_query()
            .map_or("/", |path| path.as_str())
            .to_string()
    };
    if raw.starts_with("//") {
        format!("/{}", raw.trim_start_matches('/'))
    } else {
        raw
    }
}

fn read(parts: &Parts, method: Method) -> Call {
    let text = |name: HeaderName| {
        let value = parts.headers.get(name)?;
        Some(String::from_utf8_lossy(value.as_bytes()).into_owned())
    };
    let mut call = Call::new(method, &target(parts));
    call.host = text(header::HOST);
    call.origin = text(header::ORIGIN);
    call.site = text(HeaderName::from_static("sec-fetch-site"));
    call.kind = text(header::CONTENT_TYPE);
    call.length = text(header::CONTENT_LENGTH);
    call.since = text(header::IF_MODIFIED_SINCE);
    call.none_match = parts.headers.contains_key(header::IF_NONE_MATCH);
    call
}

async fn body(call: &Call, body: Body) -> Vec<u8> {
    let size = call.size().and_then(|size| u64::try_from(size).ok());
    let Some(size) = size.filter(|size| (1..=BODY_MAX).contains(size)) else {
        return Vec::new();
    };
    let limit = usize::try_from(size).unwrap_or(0);
    match Limited::new(body, limit).collect().await {
        Ok(data) => data.to_bytes().to_vec(),
        Err(_) => Vec::new(),
    }
}

fn sent(reply: Reply) -> Response {
    dressed(
        Response::new(Body::from(reply.body)),
        reply.status,
        reply.headers,
    )
}

fn dressed(mut out: Response, status: u16, known: Vec<(&'static str, String)>) -> Response {
    *out.status_mut() = StatusCode::from_u16(status).unwrap_or_default();
    let headers = out.headers_mut();
    for (name, value) in known {
        if let Ok(value) = HeaderValue::from_bytes(value.as_bytes()) {
            headers.insert(HeaderName::from_static(name), value);
        }
    }
    for (name, value) in [
        (header::X_FRAME_OPTIONS, "DENY"),
        (header::CONTENT_SECURITY_POLICY, "frame-ancestors 'none'"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    ] {
        headers.insert(name, HeaderValue::from_static(value));
    }
    out
}

async fn video(app: Arc<App>, call: Call) -> Response {
    let opened = tokio::task::spawn_blocking(move || Feed::open(&app, &call.data())).await;
    let Ok(Ok(feed)) = opened else {
        return sent(Reply::error(404));
    };
    let (mut sender, body) = Channel::<Bytes>::new(1);
    let runtime = tokio::runtime::Handle::current();
    tokio::task::spawn_blocking(move || {
        feed.run(|chunk| {
            let sending = async {
                let sending = sender.send_data(chunk.into());
                tokio::time::timeout(SLOW_READER, sending).await
            };
            matches!(runtime.block_on(sending), Ok(Ok(())))
        });
    });
    let headers = [
        ("content-type", "application/octet-stream"),
        ("cache-control", "no-store"),
        ("connection", "close"),
    ];
    let headers = headers.map(|(name, value)| (name, value.to_string()));
    dressed(Response::new(Body::new(body)), 200, headers.into())
}

async fn handle(State(app): State<Arc<App>>, request: Request) -> Response {
    let (parts, content) = request.into_parts();
    let method = match parts.method.as_str() {
        "GET" => Method::Get,
        "HEAD" => Method::Head,
        "POST" => Method::Post,
        other => return sent(Reply::unsupported(other)),
    };
    let mut call = read(&parts, method);
    if !call.is_local(app.paths.port) {
        let _ = Limited::new(content, REFUSED_MAX).collect().await;
        return sent(Reply::empty(403));
    }
    if method == Method::Post {
        call.body = body(&call, content).await;
        if call.target == routes::BATTLE_VIDEO && call.small_json(routes::COOP_MAX) {
            return video(app, call).await;
        }
    }
    let done = tokio::task::spawn_blocking(move || routes::answer(&app, &call)).await;
    sent(done.unwrap_or_else(|_| Reply::broken()))
}

pub async fn serve(app: Arc<App>, listener: TcpListener) -> io::Result<()> {
    listener.set_nonblocking(true)?;
    let listener = tokio::net::TcpListener::from_std(listener)?;
    let router = axum::Router::new().fallback(handle).with_state(app);
    axum::serve(listener, router).await
}
