use percent_encoding::percent_decode_str;
use serde_json::{json, Map, Value};

pub const BODY_MAX: u64 = 32 << 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    Get,
    Head,
    Post,
}

#[derive(Debug, Clone)]
pub struct Call {
    pub method: Method,
    pub target: String,
    pub host: Option<String>,
    pub origin: Option<String>,
    pub site: Option<String>,
    pub kind: Option<String>,
    pub length: Option<String>,
    pub since: Option<String>,
    pub none_match: bool,
    pub body: Vec<u8>,
}

impl Call {
    pub fn new(method: Method, target: &str) -> Self {
        Self {
            method,
            target: target.into(),
            host: None,
            origin: None,
            site: None,
            kind: None,
            length: None,
            since: None,
            none_match: false,
            body: Vec::new(),
        }
    }

    pub fn is_local(&self, port: u16) -> bool {
        let hosts = [format!("localhost:{port}"), format!("127.0.0.1:{port}")];
        let host = |wanted: &str| hosts.iter().any(|host| host == wanted);
        self.host.as_deref().is_some_and(host)
            && self
                .origin
                .as_deref()
                .is_none_or(|origin| origin.strip_prefix("http://").is_some_and(host))
            && matches!(self.site.as_deref(), None | Some("same-origin" | "none"))
    }

    pub fn path(&self) -> &str {
        self.target.split('?').next().unwrap_or_default()
    }

    pub fn query(&self, key: &str) -> String {
        let query = self.target.split('#').next().unwrap_or_default();
        let Some((_, query)) = query.split_once('?') else {
            return String::new();
        };
        let clean = |text: &str| {
            let text = text.replace('+', " ");
            percent_decode_str(&text).decode_utf8_lossy().into_owned()
        };
        query
            .split('&')
            .filter_map(|pair| pair.split_once('='))
            .filter(|(name, value)| !value.is_empty() && clean(name) == key)
            .map(|(_, value)| clean(value))
            .next()
            .unwrap_or_default()
    }

    pub fn size(&self) -> Option<i64> {
        match self.length.as_deref().map(str::trim) {
            None => Some(0),
            Some(text) => text.parse().ok(),
        }
    }

    pub fn is_json(&self) -> bool {
        let kind = self.kind.as_deref().unwrap_or_default();
        let kind = kind.split(';').next().unwrap_or_default().trim();
        kind.eq_ignore_ascii_case("application/json")
    }

    pub fn small_json(&self, most: i64) -> bool {
        self.is_json() && self.size().is_some_and(|size| (1..=most).contains(&size))
    }

    pub fn data(&self) -> Value {
        match serde_json::from_slice(&self.body) {
            Ok(Value::Object(data)) => Value::Object(data),
            _ => Value::Object(Map::new()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reply {
    pub status: u16,
    pub headers: Vec<(&'static str, String)>,
    pub body: Vec<u8>,
}

fn escaped(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

impl Reply {
    pub fn empty(status: u16) -> Self {
        Self {
            status,
            headers: Vec::new(),
            body: Vec::new(),
        }
    }

    pub fn typed(kind: &str, body: Vec<u8>) -> Self {
        Self {
            status: 200,
            headers: vec![("content-type", kind.into())],
            body,
        }
    }

    pub fn json(value: &Value) -> Self {
        let body = pklab_data::pyjson::dumps(value).into_bytes();
        Self::typed("application/json", body)
    }

    pub fn ok(done: bool) -> Self {
        Self::json(&json!({"ok": done}))
    }

    pub fn png(body: Vec<u8>) -> Self {
        Self::typed("image/png", body).header("cache-control", "no-store")
    }

    pub fn broken() -> Self {
        let mut reply = Self::json(&json!({"ok": false, "error": "Requête invalide"}));
        reply.status = 500;
        reply
    }

    pub fn header(mut self, name: &'static str, value: impl Into<String>) -> Self {
        self.headers.push((name, value.into()));
        self
    }

    pub fn error(status: u16) -> Self {
        match status {
            400 => Self::page(
                400,
                "Bad Request",
                "Bad request syntax or unsupported method",
            ),
            _ => Self::page(404, "Not Found", "Nothing matches the given URI"),
        }
    }

    pub fn missing_file() -> Self {
        Self::page(404, "File not found", "Nothing matches the given URI")
    }

    pub fn unsupported(method: &str) -> Self {
        let message = format!("Unsupported method ('{method}')");
        Self::page(501, &message, "Server does not support this operation")
    }

    fn page(status: u16, message: &str, explain: &str) -> Self {
        let body = include_str!("error.html")
            .replace("%code%", &status.to_string())
            .replace("%message%", &escaped(message))
            .replace("%explain%", explain);
        let mut reply = Self::typed("text/html;charset=utf-8", body.into_bytes());
        reply.status = status;
        reply
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn queries_are_read_like_python() {
        let call = Call::new(
            Method::Get,
            "/api/roms?engine=&engine=a%20b+c&x=%C3%A9#engine=z",
        );
        assert_eq!(call.query("engine"), "a b c");
        assert_eq!(call.query("x"), "é");
        assert_eq!(call.query("y"), "");
    }

    #[test]
    fn only_the_page_itself_is_local() {
        let mut call = Call::new(Method::Get, "/");
        assert!(!call.is_local(8731));
        call.host = Some("localhost:8731".into());
        assert!(call.is_local(8731));
        assert!(!call.is_local(8732));
        for origin in [
            "null",
            "https://localhost:8731",
            "http://localhost",
            "http://evil.test",
        ] {
            call.origin = Some(origin.into());
            assert!(!call.is_local(8731), "{origin}");
        }
        call.origin = Some("http://127.0.0.1:8731".into());
        assert!(call.is_local(8731));
        for site in ["cross-site", "same-site", ""] {
            call.site = Some(site.into());
            assert!(!call.is_local(8731), "{site}");
        }
    }
}
