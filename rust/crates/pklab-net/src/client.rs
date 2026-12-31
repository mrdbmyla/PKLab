use std::borrow::Cow;
use std::collections::BTreeSet;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use pklab_live::paths::normal_case;
use pklab_rom::{bw2_coop_rom, rom_finder};
use pklab_save::file::{open_save, Pending};
use pklab_save::{Body, Save};
use pklab_wire::clock;
use pklab_wire::error::{refuse, Error, Result};
use pklab_wire::text::{hex, is_lower_hex, pokemon, sha256, strip};
use pklab_wire::value::{loads, loads_bytes, Dict, Value};
use rustls::ClientConfig;

use crate::battle::battle_connection;
use crate::http;
use crate::net::Target;
use crate::stream::CoopStream;
use crate::text::{normal_path, py_str, url_token};
use crate::trade_any::gen_of;
use crate::ws::Connection;

pub const DEFAULT_RELAY: &str = "https://social.pklab.fr";
const LEGACY_PILOT_RELAY: &str = "https://bfba822639a297.app.lhr.life";
const TWO_REGIONS: [&str; 5] = ["GOLD", "SILVER", "CRYSTAL", "POKEMON HG", "POKEMON SS"];
const ALOLA: [&str; 4] = ["POKEMON S", "POKEMON M", "POKEMON US", "POKEMON UM"];
const METRICS: [&str; 3] = ["captures", "shinies", "trainers"];
const NUZLOCKE: [&str; 4] = ["alive", "dead", "miss", "pending"];
const CAP_COLORS: i64 = 6;
const BW2_DIGESTS: [(&str, &str); 2] = [
    (
        "POKEMON W2",
        "a21dc750a0a0794d70f4298083a8359182f130bf3e20b805f21ff487f97a3498",
    ),
    (
        "POKEMON B2",
        "693c009dc031e74d01e00385f7156386c457640ebf800e1a04629e1e07aa7d37",
    ),
];
pub const GEN5_GAMES: [&str; 4] = ["POKEMON B", "POKEMON W", "POKEMON B2", "POKEMON W2"];

pub fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn storage(error: impl ToString) -> Error {
    Error::Storage(error.to_string())
}

fn setting(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|value| !value.is_empty())
}

pub fn home() -> PathBuf {
    let name = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    setting(name).map(PathBuf::from).unwrap_or_default()
}

pub fn relay_url(value: &Value) -> Result<String> {
    let value = strip(value.as_str().unwrap_or("")).trim_end_matches('/');
    let http = |target: &Target| {
        let scheme = value.split(':').next().unwrap_or("");
        scheme.eq_ignore_ascii_case(if target.secure { "https" } else { "http" })
            && (target.secure || target.loopback())
    };
    match Target::parse(value) {
        Some(target) if http(&target) => Ok(value.to_string()),
        _ => refuse("relay_url"),
    }
}

pub fn configured_relay(resources: &Path) -> Result<String> {
    if let Some(value) = setting("PKLAB_SOCIAL_RELAY") {
        return relay_url(&value.into());
    }
    match std::fs::read_to_string(resources.join("social_endpoint.txt")) {
        Ok(value) => relay_url(&value.into()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(DEFAULT_RELAY.into()),
        Err(error) => Err(storage(error)),
    }
}

pub fn config_path() -> PathBuf {
    if let Some(path) = std::env::var_os("PKLAB_SOCIAL_CONFIG") {
        return path.into();
    }
    config_root(std::env::consts::OS, |name| std::env::var_os(name), &home())
        .join("PKLabSocial")
        .join("profile.json")
}

fn config_root(
    system: &str,
    variable: impl Fn(&str) -> Option<std::ffi::OsString>,
    home: &Path,
) -> PathBuf {
    let name = if system == "windows" {
        "LOCALAPPDATA"
    } else {
        "XDG_CONFIG_HOME"
    };
    variable(name).filter(|root| !root.is_empty()).map_or_else(
        || {
            if system == "macos" {
                home.join("Library/Application Support")
            } else {
                home.join(".config")
            }
        },
        PathBuf::from,
    )
}

pub fn coop_game_digest(game: &str) -> String {
    sha256(&format!("pklab-coop-game:{game}"))
}

pub fn watch_link(first: &str, second: &str) -> String {
    let (first, second) = (first.min(second), first.max(second));
    let mut link = sha256(&format!("pklab-watch:{first}:{second}"));
    link.truncate(32);
    link
}

fn valid_cap(value: &Value) -> Option<i64> {
    value.int_in(0, CAP_COLORS - 1)
}

fn counter(value: &Value) -> i64 {
    value.int_in(0, 100_000_000).unwrap_or(0)
}

pub trait Transport: Send + Sync {
    fn post(&self, relay: &str, token: &str, body: &str) -> io::Result<Vec<u8>>;
}

pub fn expected_rom(game: &str) -> Option<String> {
    let known = BW2_DIGESTS.iter().find(|(name, _)| *name == game);
    match known {
        Some((_, digest)) => Some((*digest).into()),
        None => gen_of(game).map(|_| coop_game_digest(game)),
    }
}

#[derive(Default)]
pub struct Https {
    pub tls: Option<Arc<ClientConfig>>,
}

impl Transport for Https {
    fn post(&self, relay: &str, token: &str, body: &str) -> io::Result<Vec<u8>> {
        let target = Target::parse(relay).ok_or(io::ErrorKind::InvalidInput)?;
        http::post(self.tls.as_ref(), &target, "/v1/social", token, body)
    }
}

pub struct Seen {
    pub me: Value,
    pub friend_names: Dict,
    pub chat_inbox: (f64, Dict),
    pub watchers: (f64, Vec<String>),
    pub coop_cap: i64,
}

impl Default for Seen {
    fn default() -> Self {
        Self {
            me: Value::Null,
            friend_names: Dict::new(),
            chat_inbox: (0.0, Dict::new()),
            watchers: (0.0, Vec::new()),
            coop_cap: 0,
        }
    }
}

pub struct SocialClient {
    path: PathBuf,
    resources: PathBuf,
    busy: Mutex<()>,
    seen: Mutex<Seen>,
    transport: Box<dyn Transport>,
    tls: Option<Arc<ClientConfig>>,
}

#[derive(Default)]
pub struct CoopRequest<'a> {
    pub rom_path: Option<&'a Path>,
    pub game: Option<&'a str>,
    pub session: Option<&'a str>,
    pub peer: Option<&'a str>,
    pub nonce: Option<&'a str>,
    pub revision: Value,
    pub event: Value,
    pub expected_rom: Option<&'a str>,
    pub encounters: Value,
    pub fix: Option<Dict>,
}

type Choices = Vec<(String, Dict)>;

pub fn reply(bytes: &[u8]) -> Result<Dict> {
    if let Ok(Value::Dict(result)) = loads_bytes(bytes) {
        if result.get("ok").is_true() {
            return Ok(result);
        }
        let reason = match result.find("error") {
            Some(reason) => Cow::Owned(py_str(reason)),
            None => Cow::Borrowed("unavailable"),
        };
        return Err(Error::Refused(reason));
    }
    refuse("unavailable")
}

impl SocialClient {
    pub fn new(resources: &Path) -> Self {
        Self::with(resources, config_path(), Box::new(Https::default()))
    }

    pub fn with(resources: &Path, path: PathBuf, transport: Box<dyn Transport>) -> Self {
        Self {
            path,
            resources: resources.into(),
            busy: Mutex::new(()),
            seen: Mutex::default(),
            transport,
            tls: None,
        }
    }

    pub fn trusting(resources: &Path, path: PathBuf, tls: Arc<ClientConfig>) -> Self {
        let transport = Https {
            tls: Some(tls.clone()),
        };
        Self {
            tls: Some(tls),
            ..Self::with(resources, path, Box::new(transport))
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn seen(&self) -> MutexGuard<'_, Seen> {
        lock(&self.seen)
    }

    pub fn load(&self) -> Result<Dict> {
        let bytes = match std::fs::read(&self.path) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Dict::new()),
            read => read.map_err(storage)?,
        };
        let text = std::str::from_utf8(&bytes).ok();
        if let Some(Value::Dict(data)) = text.and_then(|text| loads(text).ok()) {
            return Ok(data);
        }
        std::fs::rename(&self.path, self.path.with_extension("corrompu")).map_err(storage)?;
        Ok(Dict::new())
    }

    pub fn save(&self, data: &Dict) -> Result<()> {
        if let Some(folder) = self.path.parent() {
            std::fs::create_dir_all(folder).map_err(storage)?;
        }
        let text = Value::from(data.clone()).dumps_raw();
        Pending::write(&self.path, text.as_bytes())
            .and_then(|staging| staging.replace(&self.path))
            .map_err(storage)
    }

    pub fn crash_profile(&self) -> Result<Option<Dict>> {
        let cfg = {
            let _guard = lock(&self.busy);
            self.load()?
        };
        let token = cfg.get("token").as_str().is_some_and(url_token);
        if cfg.get("registered").is_true()
            && token
            && cfg.get("relay").equals_str(&relay_url(cfg.get("relay"))?)
        {
            return Ok(Some(cfg));
        }
        Ok(None)
    }

    pub fn send(&self, cfg: &Dict, action: &str, data: Dict) -> Result<Dict> {
        let body = Value::from(data.with("action", action)).dumps();
        match self
            .transport
            .post(cfg.str("relay")?, cfg.str("token")?, &body)
        {
            Ok(bytes) => reply(&bytes),
            Err(_) => refuse("unavailable"),
        }
    }

    fn party(snapshot: Option<&Dict>) -> Result<(Value, Vec<Dict>)> {
        let Some(snapshot) = snapshot.filter(|snapshot| snapshot.get("game").truthy()) else {
            return Ok((Value::Null, Vec::new()));
        };
        let updated = match snapshot.find("updated") {
            Some(Value::Int(moment)) => *moment as f64,
            Some(Value::Float(moment)) => *moment,
            Some(_) => return Err(Error::Crash("updated")),
            None => 0.0,
        };
        if clock::time() - updated > 10.0 {
            return Ok((Value::Null, Vec::new()));
        }
        let mons = snapshot.get("playerMons").as_list().unwrap_or(&[]);
        let team = mons.iter().take(6).filter_map(|mon| pokemon(mon).ok());
        Ok((snapshot.get("game").clone(), team.collect()))
    }

    fn shiny_choices(team: &[Dict], journal: Option<&Dict>) -> Choices {
        let mut choices = Choices::new();
        let mut put = |key: String, mon: &Dict, source: &str| {
            let choice = Dict::new()
                .with("pokemon", mon.clone())
                .with("source", source);
            match choices.iter_mut().find(|(known, _)| *known == key) {
                Some(entry) => entry.1 = choice,
                None => choices.push((key, choice)),
            }
        };
        for (index, mon) in team.iter().enumerate() {
            if mon.get("shiny").truthy() {
                put(
                    format!("party-{index}-{}", py_str(mon.get("id"))),
                    mon,
                    "party",
                );
            }
        }
        let events = journal.and_then(|journal| journal.get("events").as_list());
        let events = events.unwrap_or(&[]);
        let recent = &events[events.len().saturating_sub(40)..];
        for (index, event) in recent.iter().enumerate() {
            let Some(event) = event
                .as_dict()
                .filter(|event| event.get("k").equals_str("capture"))
                .filter(|event| event.get("shiny").truthy())
            else {
                continue;
            };
            let mon = Dict::new()
                .with("id", event.get("sp").clone())
                .with("level", event.get("level").clone())
                .with("shiny", true);
            if let Ok(mon) = pokemon(&mon.into()) {
                let key = format!(
                    "catch-{}-{index}-{}",
                    py_str(event.get("t")),
                    py_str(mon.get("id"))
                );
                put(key, &mon, "catch");
            }
        }
        choices
    }

    fn progress(
        cfg: &Dict,
        game: &Value,
        journal: Option<&Dict>,
    ) -> Result<Option<(String, Dict)>> {
        let (Some(name), Some(journal)) = (game.as_str().filter(|name| !name.is_empty()), journal)
        else {
            return Ok(None);
        };
        let Some(rom) = journal
            .get("rom")
            .as_str()
            .filter(|rom| !rom.is_empty() && journal.get("live").truthy())
        else {
            return Ok(None);
        };
        let identifier = format!("{name}\0{}", normal_case(&normal_path(rom)));
        let key =
            aws_lc_rs::hmac::Key::new(aws_lc_rs::hmac::HMAC_SHA256, cfg.str("token")?.as_bytes());
        let mark = hex(aws_lc_rs::hmac::sign(&key, identifier.as_bytes()).as_ref());
        let run = mark[..32].to_string();
        let badge_max = if TWO_REGIONS.contains(&name) {
            Some(16)
        } else {
            (!ALOLA.contains(&name)).then_some(8)
        };
        let badges = badge_max
            .and_then(|_| cfg.get("badges").as_dict())
            .map_or(Value::Null, |badges| badges.get(&run).clone());
        let nuzlocke = journal.get("nuzlocke").truthy().then(|| {
            let mut counts = [0i64; 4];
            for (_, route) in journal
                .get("routes")
                .as_dict()
                .iter()
                .flat_map(|routes| routes.iter())
            {
                let state = route.as_dict().and_then(|route| route.get("st").as_str());
                if let Some(at) = NUZLOCKE.iter().position(|name| Some(*name) == state) {
                    counts[at] += 1;
                }
            }
            NUZLOCKE
                .iter()
                .zip(counts)
                .fold(Dict::new(), |all, (name, count)| all.with(name, count))
        });
        let areas = match journal.get("areas") {
            Value::List(areas) => areas.len(),
            Value::Dict(areas) => areas.len(),
            _ => 0,
        };
        let play = match journal.get("play") {
            Value::Int(play) => *play,
            Value::Float(play) if play.is_finite() => *play as i64,
            Value::Bool(play) => i64::from(*play),
            _ => 0,
        };
        let stats = Dict::new()
            .with("game", name)
            .with("badgeMax", badge_max)
            .with("captures", counter(journal.get("captures")))
            .with("shinies", counter(journal.get("shiny")))
            .with("trainers", counter(journal.get("trainers")))
            .with("areas", areas as i64)
            .with("play", counter(&play.into()))
            .with("badges", badges)
            .with("nuzlocke", nuzlocke);
        Ok(Some((run, stats)))
    }

    fn trophies(&self, cfg: &mut Dict, stats: Option<&Dict>) -> Result<BTreeSet<String>> {
        let known: BTreeSet<String> = names(cfg.get("trophies"));
        let mut earned = known.clone();
        if let Some(stats) = stats {
            let alive = stats.get("nuzlocke").as_dict();
            let alive = alive.map_or(0, |counts| counter(counts.get("alive")));
            for (name, count, goal) in [
                ("first_catch", stats.int("captures")?, 1),
                ("first_shiny", stats.int("shinies")?, 1),
                ("ten_trainers", stats.int("trainers")?, 10),
                ("nuzlocke_five", alive, 5),
            ] {
                if count >= goal {
                    earned.insert(name.into());
                }
            }
        }
        if earned != known {
            cfg.set("trophies", sorted(&earned));
            self.save(cfg)?;
        }
        Ok(earned)
    }

    fn migrate_pilot(&self, cfg: Dict) -> Result<Dict> {
        if cfg.get("registered").truthy()
            && cfg.get("relay").equals_str(LEGACY_PILOT_RELAY)
            && configured_relay(&self.resources)? == DEFAULT_RELAY
        {
            let migrated = cfg.with("relay", DEFAULT_RELAY);
            self.send(&migrated, "sync", Dict::new())?;
            self.save(&migrated)?;
            return Ok(migrated);
        }
        Ok(cfg)
    }

    pub fn identity(&self) -> Result<Dict> {
        let _guard = lock(&self.busy);
        let cfg = self.migrate_pilot(self.load()?)?;
        if cfg.get("registered").truthy() {
            Ok(cfg)
        } else {
            refuse("identity")
        }
    }

    fn read_cap(&self, cfg: &Dict) {
        self.seen().coop_cap = valid_cap(cfg.get("coopCap")).unwrap_or(0);
    }

    pub fn bw2_rom(path: &Path) -> Result<(String, &'static str)> {
        let found = bw2_coop_rom::verified_bw2_rom(path).map_err(storage)?;
        let game = found.map(|rom| rom.game.to_string()).unwrap_or_default();
        match BW2_DIGESTS.iter().find(|(name, _)| *name == game) {
            Some((_, digest)) => Ok((game, digest)),
            None => refuse("coop_incompatible_rom"),
        }
    }

    fn rom_digest(path: Option<&Path>, game: &str) -> Result<String> {
        let Some(path) = path.filter(|_| !game.is_empty()) else {
            return refuse("coop_rom_required");
        };
        if let Some((_, digest)) = BW2_DIGESTS.iter().find(|(name, _)| *name == game) {
            std::fs::File::open(path)
                .map_err(|_| Error::Refused(Cow::Borrowed("coop_rom_required")))?;
            let found = bw2_coop_rom::verified_bw2_rom(path).ok().flatten();
            return if found.is_some_and(|rom| rom.game == game) {
                Ok(digest.to_string())
            } else {
                refuse("coop_incompatible_rom")
            };
        }
        if !path.is_file() {
            return refuse("coop_rom_required");
        }
        match rom_finder::identify_file(path) {
            Some((_, found)) if found == game => Ok(coop_game_digest(game)),
            _ => refuse("coop_incompatible_rom"),
        }
    }

    pub fn coop_request(&self, action: &str, request: CoopRequest) -> Result<Dict> {
        let session = Dict::new().with("session", request.session);
        let mut params = match action {
            "coop_create" => Dict::new()
                .with("peer", request.peer)
                .with("nonce", request.nonce),
            "coop_list" => Dict::new(),
            "coop_invite" | "coop_kick" => session.with("peer", request.peer),
            "coop_join" | "coop_state" | "coop_soul_state" | "coop_soul_join"
            | "coop_soul_leave" | "coop_close" => session,
            "coop_soul_sync" => session.with("encounters", request.encounters),
            "coop_soul_fix" => request.fix.unwrap_or_default().merge(session),
            "coop_checkpoint" => session
                .with("revision", request.revision)
                .with("event", request.event),
            "coop_saved" => session.with("revision", request.revision),
            "coop_live_win" => session.with("event", request.event),
            _ => return refuse("invalid"),
        };
        let cfg = self.identity()?;
        self.read_cap(&cfg);
        if matches!(action, "coop_create" | "coop_join") {
            let game = request.game.unwrap_or("");
            let digest = Self::rom_digest(request.rom_path, game)?;
            if request
                .expected_rom
                .is_some_and(|expected| expected != digest)
            {
                return refuse("coop_incompatible_rom");
            }
            params = params.with("game", game).with("rom", digest);
        }
        let result = self.send(&cfg, action, params)?;
        if matches!(action, "coop_state" | "coop_live_win" | "coop_saved")
            && !state_ok(&result, request.session)
        {
            return refuse("coop_transport_unsupported");
        }
        Ok(result)
    }

    pub fn coop_transport(self: &Arc<Self>, session: &str) -> Result<Exchange> {
        Ok(Exchange {
            cfg: self.identity()?,
            client: self.clone(),
            session: session.into(),
        })
    }

    pub fn coop_spectate(&self, session: &str, op: &str, data: Dict) -> Result<Dict> {
        let cfg = self.identity()?;
        let fields = Dict::new().with("session", session).with("op", op);
        self.send(&cfg, "coop_spectate", fields.merge(data))
    }

    pub fn coop_battle_connection(&self, link: &str, role: &str) -> Result<Connection> {
        let cfg = self.identity()?;
        let (relay, token) = (cfg.str("relay")?, cfg.str("token")?);
        battle_connection(relay, token, link, role, self.tls.clone())
    }

    pub fn watch_friend(&self, peer: &str) -> Result<String> {
        let cfg = self.identity()?;
        let result = self.send(&cfg, "watch", Dict::new().with("peer", peer))?;
        Ok(result.str("link")?.to_string())
    }

    pub fn coop_battle_chat(&self, link: &str, data: Dict) -> Result<Dict> {
        let cfg = self.identity()?;
        let fields = Dict::new().with("session", link).merge(data);
        self.send(&cfg, "battle_chat", fields)
    }

    pub fn coop_trade(&self, action: &str, session: &str, peer: &str, data: Dict) -> Result<Value> {
        let cfg = self.identity()?;
        let fields = Dict::new().with("session", session).with("peer", peer);
        let action = format!("coop_trade_{action}");
        let result = self.send(&cfg, &action, fields.merge(data))?;
        let trade = result.find("trade").cloned();
        trade.ok_or(Error::Crash("trade"))
    }

    pub fn confirm_saved_gen5_badge(
        &self,
        session: &str,
        revision: i64,
        save_path: &Path,
        game: &str,
    ) -> Result<Dict> {
        let request = || CoopRequest {
            session: Some(session),
            ..CoopRequest::default()
        };
        let state = self.coop_request("coop_state", request())?;
        let state = state
            .get("session")
            .as_dict()
            .ok_or(Error::Crash("session"))?;
        if !state.get("game").equals_str(game) || !GEN5_GAMES.contains(&game) {
            return refuse("coop_incompatible_rom");
        }
        let checkpoint = state.get("checkpoint").as_str().unwrap_or("");
        let badge = match checkpoint.strip_prefix("badge.").map(str::as_bytes) {
            Some([digit @ b'1'..=b'8']) if state.get("revision").equals_int(revision) => {
                digit - b'1'
            }
            _ => return refuse("coop_revision_conflict"),
        };
        let unreadable = || Error::Refused(Cow::Borrowed("coop_save_unreadable"));
        let earned = match open_save(save_path, Some(game)) {
            Ok(Save {
                body: Body::Gen5(save),
                ..
            }) => save.badge_mask().map_err(|_| unreadable())?,
            Ok(_) => 0,
            Err(_) => return Err(unreadable()),
        };
        if u32::from(earned) & (1 << badge) == 0 {
            return refuse("coop_save_pending");
        }
        self.coop_request(
            "coop_saved",
            CoopRequest {
                revision: revision.into(),
                ..request()
            },
        )
    }

    fn setup(&self, cfg: &Dict, data: &Dict) -> Result<Dict> {
        if cfg.get("registered").truthy() {
            return refuse("invalid");
        }
        let relay = configured_relay(&self.resources)?;
        let nickname = strip(data.get("nickname").as_str().unwrap_or(""));
        if !(1..=24).contains(&nickname.chars().count()) {
            return refuse("invalid");
        }
        let kept = cfg.get("token").clone();
        let token = if cfg.get("relay").equals_str(&relay) && kept.truthy() {
            kept
        } else {
            Value::from(fresh_token()?)
        };
        let mut cfg = Dict::new()
            .with("relay", relay)
            .with("nickname", nickname)
            .with("token", token)
            .with("share", false)
            .with("registered", false);
        self.save(&cfg)?;
        self.send(&cfg, "register", Dict::new().with("nickname", nickname))?;
        cfg.set("registered", true);
        self.save(&cfg)?;
        Ok(Dict::new().with("ok", true))
    }

    pub fn request(
        &self,
        data: &Dict,
        snapshot: Option<&Dict>,
        journal: Option<&Dict>,
    ) -> Result<Dict> {
        let _guard = lock(&self.busy);
        let mut cfg = self.migrate_pilot(self.load()?)?;
        let action = data.get("action").as_str().unwrap_or("");
        if action == "setup" {
            return self.setup(&cfg, data);
        }
        if !cfg.get("registered").truthy() {
            return Ok(Dict::new().with("ok", true).with("ready", false));
        }
        self.read_cap(&cfg);
        match action {
            "coop_cap" => {
                let Some(cap) = valid_cap(data.get("cap")) else {
                    return refuse("invalid");
                };
                cfg.set("coopCap", cap);
                self.save(&cfg)?;
                self.seen().coop_cap = cap;
                return Ok(Dict::new().with("coopCap", cap));
            }
            "status" => {
                return Ok(Dict::new()
                    .with("ok", true)
                    .with("ready", true)
                    .with("share", share(&cfg)?))
            }
            "delete_account" => {
                match self.send(&cfg, "delete_account", Dict::new()) {
                    Err(Error::Refused(reason)) if reason == "identity" => {}
                    sent => drop(sent?),
                }
                match std::fs::remove_file(&self.path) {
                    Err(error) if error.kind() != io::ErrorKind::NotFound => {
                        return Err(storage(error))
                    }
                    _ => {}
                }
                let mut seen = self.seen();
                (seen.me, seen.friend_names) = (Value::Null, Dict::new());
                seen.chat_inbox = (0.0, Dict::new());
                return Ok(Dict::new().with("ok", true).with("ready", false));
            }
            _ => {}
        }
        let (game, team) = Self::party(snapshot)?;
        match action {
            "sync" | "share_team" | "progress_settings" | "set_badges" => {
                self.sync(cfg, action, data, &game, team, journal)
            }
            "share_shiny" => {
                let choices = Self::shiny_choices(&team, journal);
                let key = data.get("key").as_str();
                let Some((_, choice)) = choices.iter().find(|(name, _)| Some(name.as_str()) == key)
                else {
                    return refuse("shiny_missing");
                };
                let fields = Dict::new()
                    .with("room", data.get("room").clone())
                    .with("nonce", data.get("nonce").clone())
                    .with("pokemon", choice.get("pokemon").clone());
                self.send(&cfg, action, fields)
            }
            _ => {
                let Some(names) = fields(action) else {
                    return refuse("invalid");
                };
                let sent = names.iter().fold(Dict::new(), |sent, name| {
                    sent.with(name, data.get(name).clone())
                });
                self.send(&cfg, action, sent)
            }
        }
    }

    fn sync(
        &self,
        mut cfg: Dict,
        action: &str,
        data: &Dict,
        game: &Value,
        team: Vec<Dict>,
        journal: Option<&Dict>,
    ) -> Result<Dict> {
        let mut progress = Self::progress(&cfg, game, journal)?;
        match action {
            "share_team" => {
                cfg.set("share", data.get("share").is_true());
                self.save(&cfg)?;
            }
            "progress_settings" => {
                cfg.set("shareProgress", data.get("shareProgress").is_true());
                cfg.set("community", data.get("community").is_true());
                self.save(&cfg)?;
            }
            "set_badges" => {
                let Some((run, stats)) = progress.as_mut() else {
                    return refuse("invalid");
                };
                let limit = stats.get("badgeMax").as_int();
                let Some(count) = limit.and_then(|limit| data.get("count").int_in(0, limit)) else {
                    return refuse("invalid");
                };
                let badges = cfg.get("badges").as_dict().cloned().unwrap_or_default();
                cfg.set("badges", badges.with(run, count));
                stats.set("badges", count);
                self.save(&cfg)?;
            }
            _ => {}
        }
        let (run, stats) = progress.unzip();
        let or_false = |key: &str| cfg.find(key).cloned().unwrap_or(false.into());
        let (friends, community) = (or_false("shareProgress"), or_false("community"));
        let share = share(&cfg)?;
        let nickname = cfg.find("nickname").cloned();
        let earned = self.trophies(&mut cfg, stats.as_ref())?;
        let published = if friends.truthy() {
            stats.clone()
        } else {
            stats.as_ref().filter(|_| community.truthy()).map(|stats| {
                METRICS.iter().fold(Dict::new(), |all, key| {
                    all.with(key, stats.get(key).clone())
                })
            })
        };
        let choices = Self::shiny_choices(&team, journal);
        let shown = share.truthy().then(|| {
            let plain = team.iter().map(|mon| mon.clone().with("shiny", false));
            plain.collect::<Vec<_>>()
        });
        let run = run.filter(|_| friends.truthy() || community.truthy());
        let sent = Dict::new()
            .with("room", data.get("room").clone())
            .with("game", game.clone())
            .with("peer", data.get("peer").clone())
            .with("inbox", true)
            .with("team", shown)
            .with(
                "progress",
                Dict::new()
                    .with("friends", friends.clone())
                    .with("community", community.clone())
                    .with("run", run)
                    .with("snapshot", published),
            )
            .with("rankGame", data.get("rankGame").clone())
            .with("rankMetric", data.get("rankMetric").clone())
            .with("compare", data.get("compare").is_true());
        let result = self.send(&cfg, "sync", sent)?;
        let cap = self.remember(&result)?;
        let mut trophies = names(result.get("trophies"));
        trophies.extend(earned);
        let shinies: Vec<Dict> = choices
            .into_iter()
            .map(|(key, choice)| Dict::new().with("key", key).merge(choice))
            .collect();
        Ok(result.merge(
            Dict::new()
                .with("ready", true)
                .with("share", share)
                .with("nickname", nickname.ok_or(Error::Crash("nickname"))?)
                .with("shareProgress", friends)
                .with("community", community)
                .with("localProgress", stats)
                .with("coopCap", cap)
                .with("myGame", game.clone())
                .with("myTeam", team)
                .with("trophies", sorted(&trophies))
                .with("shinies", shinies),
        ))
    }

    fn remember(&self, result: &Dict) -> Result<i64> {
        let mut friend_names = Dict::new();
        let mut counted = Dict::new();
        for friend in result.get("friends").as_list().unwrap_or(&[]) {
            let friend = friend.as_dict().ok_or(Error::Crash("friend"))?;
            if !friend.get("state").equals_str("friend") {
                continue;
            }
            let id = friend.str("id")?;
            friend_names.set(id, friend.str("nickname")?);
            if let Some(count) = friend.get("unread").as_int().filter(|&count| count > 0) {
                counted.set(id, count);
            }
        }
        let unread = match result.find("unread") {
            Some(unread) => unread.as_dict().cloned().unwrap_or_default(),
            None => counted,
        };
        let watchers = result.get("watchers").as_list().unwrap_or(&[]).iter();
        let watchers = watchers
            .filter_map(Value::as_str)
            .filter(|peer| friend_names.has(peer))
            .map(str::to_string)
            .collect();
        let now = clock::monotonic();
        let mut seen = self.seen();
        seen.chat_inbox = (now, unread);
        seen.me = result.get("me").clone();
        seen.watchers = (now, watchers);
        seen.friend_names = friend_names;
        Ok(seen.coop_cap)
    }
}

fn share(cfg: &Dict) -> Result<Value> {
    cfg.find("share").cloned().ok_or(Error::Crash("share"))
}

fn names(value: &Value) -> BTreeSet<String> {
    let items = value.as_list().unwrap_or(&[]).iter();
    items
        .filter_map(Value::as_str)
        .map(str::to_string)
        .collect()
}

fn sorted(names: &BTreeSet<String>) -> Vec<String> {
    names.iter().cloned().collect()
}

fn fresh_token() -> Result<String> {
    let bytes = pklab_wire::text::random::<32>()?;
    let text = pklab_wire::text::b64encode(&bytes);
    Ok(text
        .trim_end_matches('=')
        .replace('+', "-")
        .replace('/', "_"))
}

fn fields(action: &str) -> Option<&'static [&'static str]> {
    Some(match action {
        "add_friend" | "accept_friend" | "remove_friend" | "block" | "unblock" | "join_room" => {
            &["code"]
        }
        "report" => &["code", "reason", "room"],
        "create_room" => &["name"],
        "leave_room" | "rotate_invite" => &["room"],
        "send" => &["room", "body", "nonce"],
        "send_dm" => &["peer", "body", "nonce"],
        "set_avatar" => &["species"],
        "coop_name_color" => &["color"],
        "create_challenge" => &["room", "game", "metric", "goal"],
        "join_challenge" | "close_challenge" => &["room", "challenge"],
        "coop_soul_plan" => &["session"],
        "coop_soul_rules" => &["session", "rules"],
        _ => return None,
    })
}

fn state_ok(result: &Dict, session: Option<&str>) -> bool {
    let Some(state) = result.get("session").as_dict() else {
        return false;
    };
    let (Some(members), Some(links)) =
        (state.get("members").as_dict(), state.get("links").as_list())
    else {
        return false;
    };
    state.get("id").as_str() == session
        && state.get("transport_version").equals_int(2)
        && links.len() <= 3
        && links.iter().all(|link| {
            link.as_dict().is_some_and(|link| {
                let id = link.get("id").as_str();
                id.is_some_and(|id| is_lower_hex(id, 32))
                    && id != session
                    && link
                        .get("peer")
                        .as_str()
                        .is_some_and(|peer| members.has(peer))
                    && matches!(link.get("offer"), Value::Bool(_))
            })
        })
}

pub struct Exchange {
    client: Arc<SocialClient>,
    cfg: Dict,
    session: String,
}

impl Exchange {
    pub fn call(&self, data: Dict) -> Result<Dict> {
        let fields = Dict::new()
            .with("session", self.session.as_str())
            .merge(data);
        self.client.send(&self.cfg, "coop_transport", fields)
    }

    pub fn stream(&self) -> Result<CoopStream> {
        let (relay, token) = (self.cfg.str("relay")?, self.cfg.str("token")?);
        CoopStream::new(relay, token, &self.session, self.client.tls.clone())
    }
}

#[cfg(test)]
mod place_tests {
    use super::{config_root, configured_relay, DEFAULT_RELAY};
    use std::ffi::OsString;
    use std::path::{Path, PathBuf};

    #[test]
    fn the_social_identity_lives_in_each_system_data_folder() {
        let home = Path::new("home");
        let none = |_: &str| None;
        let set = |name: &str| Some(OsString::from(name));
        assert_eq!(
            config_root("macos", none, home),
            home.join("Library/Application Support")
        );
        assert_eq!(config_root("linux", none, home), home.join(".config"));
        assert_eq!(config_root("windows", none, home), home.join(".config"));
        assert_eq!(
            config_root("macos", set, home),
            PathBuf::from("XDG_CONFIG_HOME")
        );
        assert_eq!(
            config_root("linux", set, home),
            PathBuf::from("XDG_CONFIG_HOME")
        );
        assert_eq!(
            config_root("windows", set, home),
            PathBuf::from("LOCALAPPDATA")
        );
        let empty = |_: &str| Some(OsString::new());
        assert_eq!(
            config_root("macos", empty, home),
            home.join("Library/Application Support")
        );
    }

    #[test]
    fn a_build_without_an_endpoint_file_still_reaches_the_relay() {
        if std::env::var_os("PKLAB_SOCIAL_RELAY").is_some() {
            return;
        }
        let empty = tempfile::tempdir().unwrap();
        let found = configured_relay(empty.path()).unwrap();
        assert!(found == DEFAULT_RELAY && found.starts_with("https://"));
    }
}
