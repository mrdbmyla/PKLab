use crate::exe::{Progress, APPIMAGE_NAME, EXE_NAME};
use crate::fetch::{self, Failure};
use crate::install::{version, Install};
use crate::light::ZIP_NAME;
use crate::mac::MAC_NAME;
use serde_json::{json, Map, Value};
use std::io::Read;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Duration;

pub const REPO: &str = "mrdbmyla/PKLab";
const GITHUB_JSON: &str = "application/vnd.github+json";
const CHECK_STEP: Duration = Duration::from_secs(8);
const PAGE_WAIT: Duration = Duration::from_secs(90);
const MAX_ANSWER: u64 = 16 * 1024 * 1024;

#[derive(Clone, Debug)]
pub struct Source {
    pub api: String,
    pub site: String,
    pub repo: String,
}

impl Default for Source {
    fn default() -> Self {
        Self {
            api: "https://api.github.com".into(),
            site: "https://github.com".into(),
            repo: REPO.into(),
        }
    }
}

pub trait Host: Send + Sync {
    fn busy(&self) -> bool;
    fn log(&self, text: &str);
    fn reload_page(&self);
    fn leave(&self);

    fn sleep(&self, time: Duration) {
        thread::sleep(time);
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Asset {
    pub url: String,
    pub digest: String,
    pub version: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Release {
    pub page: String,
    pub zip: Option<Asset>,
    pub exe: Option<Asset>,
    pub appimage: Option<Asset>,
    pub mac: Option<Asset>,
}

#[derive(Default)]
struct State {
    version: String,
    release: Release,
    installed: String,
    pending: Option<String>,
    reloading: bool,
}

pub struct Updater {
    pub install: Install,
    pub progress: Progress,
    source: Source,
    host: Arc<dyn Host>,
    state: Mutex<State>,
}

fn field(value: &Value, name: &str) -> String {
    crate::install::text_or_empty(value.get(name))
}

impl Updater {
    pub fn open(install: Install, source: Source, host: Arc<dyn Host>) -> Arc<Self> {
        install.cleanup_old_exe(&mut |time| host.sleep(time));
        let version = install.settle();
        Arc::new(Self {
            install,
            progress: Progress::default(),
            source,
            host,
            state: Mutex::new(State {
                version,
                ..State::default()
            }),
        })
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn version(&self) -> String {
        self.state().version.clone()
    }

    pub fn release(&self) -> Release {
        self.state().release.clone()
    }

    pub fn installed(&self) -> String {
        self.state().installed.clone()
    }

    pub fn page(&self) -> Option<String> {
        Some(self.state().release.page.clone()).filter(|page| !page.is_empty())
    }

    pub fn local(&self) -> Value {
        json!({"ok": true, "version": self.version(), "configured": true})
    }

    fn latest(&self) -> Result<Map<String, Value>, Failure> {
        let Source { api, repo, .. } = &self.source;
        let url = format!("{api}/repos/{repo}/releases/latest");
        let reply = fetch::get(&url, GITHUB_JSON, CHECK_STEP)?;
        let mut body = Vec::new();
        reply.take(MAX_ANSWER).read_to_end(&mut body)?;
        serde_json::from_slice(&body).map_err(|error| Failure::Link(error.into()))
    }

    pub fn check(&self) -> Value {
        let own = self.version();
        let release = match self.latest() {
            Ok(release) => Value::Object(release),
            Err(Failure::Status(404)) => {
                return json!({"ok": true, "version": own, "configured": true,
                    "latest": "", "newer": false, "notes": []});
            }
            Err(_) => {
                return json!({"ok": false, "version": own, "configured": true,
                    "error": "Pas de connexion au serveur de mises à jour"});
            }
        };
        let tag = field(&release, "tag_name");
        let latest = tag.trim_start_matches(['v', 'V', '.']).to_string();
        let body = field(&release, "body");
        let found = self.assets(&release, &latest);
        let install = &self.install;
        let blocked = install.bundle.as_ref().and_then(|_| install.mac_blocked());
        let mac = install.bundle.is_some() && found.mac.is_some() && blocked.is_none();
        let light = install.updatable && (found.zip.is_some() || found.exe.is_some())
            || install.appimage && found.appimage.is_some()
            || mac;
        self.state().release = found;
        let rejected = install.rejected_version();
        let rejected = !rejected.is_empty() && version(&latest) <= version(&rejected);
        let optional = body.contains("pklab:optional");
        let mut answer = json!({"ok": true, "version": own, "configured": true, "latest": latest,
            "newer": version(&latest) > version(&own), "notes": notes(&body), "light": light,
            "canUpdate": (install.updatable || install.appimage || mac) && !rejected && !optional});
        if install.bundle.is_some() {
            answer["blocked"] = json!(blocked);
        }
        answer
    }

    fn assets(&self, release: &Value, latest: &str) -> Release {
        let site = format!("{}/{}/", self.source.site, self.source.repo);
        let downloads = format!("{site}releases/download/");
        let page = field(release, "html_url");
        let mut found = Release {
            page: if page.starts_with(&site) {
                page
            } else {
                String::new()
            },
            ..Release::default()
        };
        let assets = release.get("assets").and_then(Value::as_array);
        for asset in assets.into_iter().flatten() {
            let info = Asset {
                url: field(asset, "browser_download_url"),
                digest: field(asset, "digest"),
                version: latest.to_string(),
            };
            if !info.url.starts_with(&downloads) || !info.digest.starts_with("sha256:") {
                continue;
            }
            match asset.get("name").and_then(Value::as_str) {
                Some(ZIP_NAME) => found.zip = Some(info),
                Some(EXE_NAME) => found.exe = Some(info),
                Some(APPIMAGE_NAME) => found.appimage = Some(info),
                Some(MAC_NAME) => found.mac = Some(info),
                _ => {}
            }
        }
        found
    }

    pub fn apply(self: &Arc<Self>) -> Value {
        if let Some(waiting) = self.waiting() {
            return waiting;
        }
        let result = self.install_release();
        if result.get("restart").is_some() {
            let this = Arc::clone(self);
            thread::spawn(move || this.restart_after_update());
        }
        result
    }

    fn waiting(&self) -> Option<Value> {
        let is_installed = !self.installed().is_empty();
        is_installed.then(
            || json!({"ok": true, "exe": true, "restart": true, "deferred": self.host.busy()}),
        )
    }

    pub fn install_release(&self) -> Value {
        if let Some(waiting) = self.waiting() {
            return waiting;
        }
        let release = self.release();
        let mac = self.install.bundle.is_some();
        let exe = if self.install.appimage {
            release.appimage
        } else if mac {
            release.mac
        } else {
            release.exe
        };
        let mut result = json!({"ok": false, "needExe": true,
            "error": "Aucune mise à jour automatique disponible"});
        if let Some(zip) = &release.zip {
            result = self
                .install
                .apply_light_update(&zip.url, &zip.digest, &zip.version);
        }
        if result["ok"] == true {
            let own = field(&result, "version");
            self.host.log(&format!("Mise à jour installée : {own}"));
            let mut state = self.state();
            state.version.clone_from(&own);
            state.pending = Some(own);
            state.reloading = false;
            result["reload"] = true.into();
            return result;
        }
        let Some(exe) = exe.filter(|_| result.get("needExe").is_some()) else {
            return result;
        };
        result = if mac {
            self.install
                .apply_mac_update(&exe.url, &exe.digest, &exe.version, &self.progress)
        } else {
            self.install
                .apply_exe_update(&exe.url, &exe.digest, &self.progress)
        };
        if result.get("needPage").is_some() {
            result["needExe"] = true.into();
        }
        if result["ok"] == true {
            self.host
                .log(&format!("Mise à jour installée : {}", exe.version));
            self.state().installed = exe.version;
            result["restart"] = true.into();
            result["deferred"] = self.host.busy().into();
        }
        result
    }

    pub fn restart_after_update(&self) {
        self.host.sleep(Duration::from_secs(1));
        while self.host.busy() {
            self.host.sleep(Duration::from_secs(2));
        }
        let version = self.installed();
        let guard = if self.install.bundle.is_some() {
            self.install.mac_guard_command(&version)
        } else {
            self.install.guard_command(&version)
        };
        if guard.spawn().is_ok() {
            self.host.leave();
        }
    }

    pub fn reloading(self: &Arc<Self>) -> Value {
        let mut state = self.state();
        if let (Some(version), false) = (state.pending.clone(), state.reloading) {
            state.reloading = true;
            let this = Arc::clone(self);
            thread::spawn(move || this.light_guard(&version));
        }
        json!({"ok": true})
    }

    pub fn light_guard(&self, version: &str) {
        self.host.sleep(PAGE_WAIT);
        let mut state = self.state();
        if state.pending.as_deref() != Some(version) || !state.reloading {
            return;
        }
        state.pending = None;
        state.reloading = false;
        self.install.drop_light_update();
        self.install.reject_version(version);
        state.version.clone_from(&self.install.app_version);
        drop(state);
        self.host.log(&format!(
            "Mise à jour {version} annulée : la page ne démarrait pas"
        ));
        self.host.reload_page();
    }

    pub fn page_started(self: &Arc<Self>) -> Value {
        let mut state = self.state();
        let light = state.reloading;
        if light {
            state.reloading = false;
            state.pending = None;
        }
        drop(state);
        let confirmed = self.install.confirm_started();
        if confirmed {
            let this = Arc::clone(self);
            thread::spawn(move || {
                this.install
                    .cleanup_after_guard(&mut |time| this.host.sleep(time));
            });
        }
        json!({"ok": true, "confirmed": confirmed || light})
    }
}

fn notes(body: &str) -> Vec<String> {
    let edges = |c: char| c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c);
    body.replace("\r\n", "\n")
        .split([
            '\n', '\r', '\u{b}', '\u{c}', '\u{1c}', '\u{1d}', '\u{1e}', '\u{85}', '\u{2028}',
            '\u{2029}',
        ])
        .map(|line| line.trim_matches(edges))
        .filter(|line| line.starts_with("- ") || line.starts_with("* "))
        .map(|line| line[2..].trim_matches(edges).to_string())
        .take(6)
        .collect()
}
