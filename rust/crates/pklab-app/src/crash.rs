use crate::files;
use crate::py::{Broken, Outcome};
use pklab_data::pyjson::dumps;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

pub trait Sender: Send + Sync {
    fn submit(&self, kind: &str, message: &str, stack: &str);
}

pub struct Crashes {
    path: PathBuf,
    enabled: AtomicBool,
    writing: Mutex<()>,
    sender: OnceLock<Box<dyn Sender>>,
}

impl Crashes {
    pub fn new(path: PathBuf) -> Self {
        let data = std::fs::read(&path).ok();
        let data = data.and_then(|raw| serde_json::from_slice::<Value>(&raw).ok());
        let enabled = data.is_some_and(|data| data.get("enabled") == Some(&Value::Bool(true)));
        Self {
            path,
            enabled: enabled.into(),
            writing: Mutex::default(),
            sender: OnceLock::new(),
        }
    }

    pub fn connect(&self, sender: Box<dyn Sender>) -> bool {
        self.sender.set(sender).is_ok()
    }

    pub fn enabled(&self) -> bool {
        self.enabled.load(Ordering::SeqCst)
    }

    pub fn set(&self, value: &Value) -> Outcome<()> {
        let wanted = value.as_bool().ok_or_else(|| Broken::kind("booléen"))?;
        let _alone = self.writing.lock().unwrap_or_else(PoisonError::into_inner);
        files::write(&self.path, dumps(&json!({"enabled": wanted})).as_bytes())
            .map_err(|error| Broken(error.to_string()))?;
        self.enabled.store(wanted, Ordering::SeqCst);
        Ok(())
    }

    pub fn submit(&self, kind: &str, message: &str, stack: &str) {
        if let Some(sender) = self.sender.get().filter(|_| self.enabled()) {
            sender.submit(kind, message, stack);
        }
    }

    pub fn install(self: &Arc<Self>) {
        let previous = std::panic::take_hook();
        let own = Arc::clone(self);
        std::panic::set_hook(Box::new(move |info| {
            let place = info.location().map_or_else(String::new, |place| {
                let file = place.file().rsplit(['/', '\\']).next().unwrap_or_default();
                format!("{file}:{}", place.line())
            });
            let text = info.payload_as_str().unwrap_or("panne interne");
            own.submit("python", text, &place);
            previous(info);
        }));
    }
}
