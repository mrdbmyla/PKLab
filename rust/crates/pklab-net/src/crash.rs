use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use pklab_wire::clock;
use pklab_wire::crash::{is_control, redact, signature};
use pklab_wire::error::{Error, Result};
use pklab_wire::unicode::is_space;
use pklab_wire::value::{loads, Dict, Value};

use crate::client::{home, lock, SocialClient};

fn fold(c: char) -> char {
    match c {
        '\u{130}' | '\u{131}' => 'i',
        '\u{17f}' => 's',
        '\u{b5}' => '\u{3bc}',
        '\u{3c2}' => '\u{3c3}',
        _ => c.to_lowercase().next().unwrap_or(c),
    }
}

fn hide(text: &str, value: &str, marker: &str) -> String {
    let wanted: Vec<char> = value.chars().map(fold).collect();
    if wanted.is_empty() {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut at = 0;
    while at < chars.len() {
        let same = |part: &[char]| part.iter().zip(&wanted).all(|(&a, &b)| fold(a) == b);
        if chars.get(at..at + wanted.len()).is_some_and(same) {
            out.push_str(marker);
            at += wanted.len();
        } else {
            out.push(chars[at]);
            at += 1;
        }
    }
    out
}

#[derive(Clone, Copy)]
pub struct Place<'a> {
    pub home: &'a str,
    pub username: &'a str,
    pub base: &'a str,
}

pub fn prepare(
    kind: &str,
    message: &str,
    stack: &str,
    version: &str,
    platform: &str,
    place: Place,
    secrets: &[&str],
) -> Dict {
    let clean = |text: &str| {
        let mut text = text
            .replace("\r\n", "\n")
            .replace('\r', "\n")
            .replace('\\', "/");
        for (value, marker) in [(place.base, "<path>"), (place.home, "<home>")] {
            text = hide(
                &text,
                value.replace('\\', "/").trim_end_matches('/'),
                marker,
            );
        }
        text = redact(&text);
        for name in [place.username].iter().chain(secrets) {
            text = hide(&text, name, "<user>");
        }
        text.chars()
            .map(|c| if is_control(c) { ' ' } else { c })
            .collect::<String>()
    };
    let words = clean(message);
    let words: Vec<&str> = words
        .split(is_space)
        .filter(|word| !word.is_empty())
        .collect();
    let mut message: String = words.join(" ").chars().take(300).collect();
    if message.is_empty() {
        message = kind.to_string();
    }
    let stack: String = clean(stack).chars().take(4000).collect();
    let mark = signature(kind, &message, &stack);
    Dict::new()
        .with("kind", kind)
        .with("version", version)
        .with("platform", platform)
        .with("message", message)
        .with("stack", stack)
        .with("signature", mark)
}

fn username() -> String {
    ["LOGNAME", "USER", "LNAME", "USERNAME"]
        .iter()
        .filter_map(|name| std::env::var(name).ok())
        .find(|name| !name.is_empty())
        .unwrap_or_default()
}

#[derive(Default)]
struct Sent {
    seen: HashSet<String>,
    next: f64,
}

pub struct Reporter {
    path: PathBuf,
    client: Arc<SocialClient>,
    version: Box<dyn Fn() -> String + Send + Sync>,
    enabled: AtomicBool,
    busy: AtomicBool,
    sent: Mutex<Sent>,
}

struct Busy<'a>(&'a AtomicBool);

impl Drop for Busy<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

impl Reporter {
    pub fn new(
        base: &Path,
        client: Arc<SocialClient>,
        version: impl Fn() -> String + Send + Sync + 'static,
    ) -> Self {
        let path = base.join("crash-setting.json");
        let enabled = std::fs::read_to_string(&path)
            .ok()
            .and_then(|text| loads(&text).ok())
            .and_then(|value| Some(value.as_dict()?.get("enabled").is_true()))
            .unwrap_or(false);
        Self {
            path,
            client,
            version: Box::new(version),
            enabled: AtomicBool::new(enabled),
            busy: AtomicBool::new(false),
            sent: Mutex::default(),
        }
    }

    pub fn enabled(&self) -> bool {
        self.enabled.load(Ordering::Relaxed)
    }

    pub fn set_enabled(&self, value: &Value) -> Result<()> {
        let Value::Bool(enabled) = value else {
            return Err(Error::Invalid);
        };
        let _guard = lock(&self.sent);
        let text = Value::from(Dict::new().with("enabled", *enabled)).dumps();
        pklab_save::file::atomic_write(&self.path, text.as_bytes())
            .map_err(|error| Error::Storage(error.to_string()))?;
        self.enabled.store(*enabled, Ordering::Relaxed);
        Ok(())
    }

    fn open(&self, sent: &Sent) -> bool {
        self.enabled() && clock::monotonic() >= sent.next && sent.seen.len() < 10
    }

    pub fn submit(
        self: &Arc<Self>,
        kind: &str,
        message: &str,
        stack: &str,
    ) -> Option<JoinHandle<()>> {
        let open = match self.sent.try_lock() {
            Ok(sent) => self.open(&sent),
            Err(_) => false,
        };
        if !open || self.busy.swap(true, Ordering::Acquire) {
            return None;
        }
        let (reporter, kind) = (self.clone(), kind.to_string());
        let (message, stack) = (message.to_string(), stack.to_string());
        let worker = std::thread::Builder::new().spawn(move || {
            let _busy = Busy(&reporter.busy);
            let _ = reporter.send(&kind, &message, &stack);
        });
        if worker.is_err() {
            self.busy.store(false, Ordering::Release);
        }
        worker.ok()
    }

    fn send(&self, kind: &str, message: &str, stack: &str) -> Result<()> {
        let Some(cfg) = self.client.crash_profile()? else {
            return Ok(());
        };
        let platform = if cfg!(windows) { "windows" } else { "linux" };
        let base = self.path.parent().unwrap_or(Path::new(""));
        let payload = prepare(
            kind,
            message,
            stack,
            &(self.version)(),
            platform,
            Place {
                home: &home().to_string_lossy(),
                username: &username(),
                base: &base.to_string_lossy(),
            },
            &[
                cfg.get("token").as_str().unwrap_or(""),
                cfg.get("nickname").as_str().unwrap_or(""),
            ],
        );
        {
            let mut sent = lock(&self.sent);
            if !self.open(&sent) || !sent.seen.insert(payload.str("signature")?.to_string()) {
                return Ok(());
            }
            sent.next = clock::monotonic() + 10.0;
        }
        self.client.send(&cfg, "crash_report", payload).map(|_| ())
    }

    pub fn install(self: &Arc<Self>) {
        let reporter = self.clone();
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            if reporter.enabled() {
                let message = info
                    .payload()
                    .downcast_ref::<&str>()
                    .map(|text| text.to_string())
                    .or_else(|| info.payload().downcast_ref::<String>().cloned())
                    .unwrap_or_default();
                let place = info.location().map_or(String::new(), |place| {
                    let name = Path::new(place.file()).file_stem();
                    let name = name.map_or("?".into(), |name| name.to_string_lossy());
                    format!("{name}:{}", place.line())
                });
                reporter.submit("python", &format!("panic: {message}"), &place);
            }
            previous(info);
        }));
    }
}
