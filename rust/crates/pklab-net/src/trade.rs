use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use pklab_rom::rom_finder;
use pklab_wire::error::{refuse, Error, Result};
use pklab_wire::value::{Dict, Value};

use crate::client::{lock, CoopRequest, SocialClient};
use crate::trade_any::{
    describe as any_describe, family_of, gen_of, inventory as any_inventory, open_save, AnyTrades,
    LiveSave,
};
use crate::trade_files::{
    describe, inventory, open_bw2, path_stamp, real_path, refused, storage, Trade, TradeFiles, Word,
};

const BW2: [&str; 2] = ["POKEMON W2", "POKEMON B2"];
const ACTIONS: [&str; 7] = [
    "begin",
    "state",
    "inventory",
    "offer",
    "prepare",
    "cancel",
    "resolve",
];

pub trait Broker: Send + Sync {
    fn trade(&self, action: &str, session: &str, peer: &str, data: Dict) -> Result<Value>;
    fn session(&self, session: &str) -> Result<Dict>;
    fn bw2_game(&self, session: &str, rom: &Path) -> Result<String>;
}

impl Broker for SocialClient {
    fn trade(&self, action: &str, session: &str, peer: &str, data: Dict) -> Result<Value> {
        self.coop_trade(action, session, peer, data)
    }

    fn session(&self, session: &str) -> Result<Dict> {
        let request = CoopRequest {
            session: Some(session),
            ..CoopRequest::default()
        };
        let result = self.coop_request("coop_state", request)?;
        let state = result.get("session").as_dict().cloned();
        state.ok_or(Error::Crash("session"))
    }

    fn bw2_game(&self, session: &str, rom: &Path) -> Result<String> {
        let (game, digest) = Self::bw2_rom(rom)?;
        let state = Broker::session(self, session)?;
        if !state.get("game").equals_str(&game) || !state.get("rom").equals_str(digest) {
            return refuse("coop_incompatible_rom");
        }
        if state.get("closed").truthy() || !state.get("joined").truthy() {
            return refuse("coop_session_inactive");
        }
        Ok(game)
    }
}

pub trait LiveStory: Send + Sync {
    fn token(&self) -> String;
    fn snapshot(&self) -> Result<Vec<u8>>;
    fn apply(&self, words: &[Word]) -> Result<()>;
}

pub trait Console: Send + Sync {
    fn busy(&self, save: &Path) -> bool;
    fn in_battle(&self) -> bool;
    fn hunting(&self, session: &str) -> bool;
    fn allowed(&self, rom: &Path) -> bool;
    fn save_path(&self, engine: &str, rom: &Path) -> Option<PathBuf>;
    fn edited(&self, save: &Path);
    fn story(&self, save: Option<&Path>, session: &str) -> Option<(PathBuf, Arc<dyn LiveStory>)>;
    fn live(&self, game: &str, disk: &[u8]) -> Result<Option<Box<dyn LiveSave>>>;
}

pub struct Trades {
    broker: Arc<dyn Broker>,
    console: Arc<dyn Console>,
    pub files: Arc<TradeFiles>,
    pub any: AnyTrades,
    turn: Mutex<()>,
}

type Parts<'a> = (&'a str, &'a str, &'a str);

fn parts(record: &Dict) -> Result<Parts<'_>> {
    Ok((
        record.str("session")?,
        record.str("peer")?,
        record.str("trade")?,
    ))
}

fn lists(state: &Dict, key: &str) -> bool {
    let players = state.get(key).as_list().unwrap_or(&[]);
    players.iter().any(|player| player.same(state.get("me")))
}

fn phase(state: &Dict) -> &str {
    state.get("phase").as_str().unwrap_or("")
}

fn state_of(value: Value) -> Result<Dict> {
    match value {
        Value::Dict(state) => Ok(state),
        _ => refuse("coop_trade_unavailable"),
    }
}

fn answer(state: Dict, evolution: &Value) -> Dict {
    state.with("evolution", evolution.clone())
}

impl Trades {
    pub fn new(broker: Arc<dyn Broker>, console: Arc<dyn Console>, files: TradeFiles) -> Self {
        let files = Arc::new(files);
        Self {
            broker,
            console,
            any: AnyTrades::new(files.clone()),
            files,
            turn: Mutex::new(()),
        }
    }

    fn ask(&self, action: &str, (session, peer, trade): Parts, data: Dict) -> Result<Dict> {
        let data = Dict::new().with("trade", trade).merge(data);
        state_of(self.broker.trade(action, session, peer, data)?)
    }

    fn revised(&self, action: &str, parts: Parts, revision: &Value) -> Result<Dict> {
        let data = Dict::new().with("revision", revision.clone());
        self.ask(action, parts, data)
    }

    fn ready(&self, record: &Dict, state: Dict) -> Result<Dict> {
        if phase(&state) != "open" || lists(&state, "ready") {
            return Ok(state);
        }
        if !record.get("revision").same(state.get("revision")) {
            self.files.finish(record)?;
            return refuse("coop_trade_changed");
        }
        self.revised("prepare", parts(record)?, record.get("revision"))
    }

    pub fn resume(&self, record: &mut Dict) -> Result<Dict> {
        let state = self.ask("state", parts(record)?, Dict::new())?;
        if record.get("generic").truthy() && record.get("live").truthy() {
            return self.resume_live(record, state);
        }
        if phase(&state) == "cancelled" {
            self.files.finish(record)?;
            return Ok(state);
        }
        let save = PathBuf::from(record.str("save")?);
        let live = if record.has("words") {
            self.console.story(Some(&save), record.str("session")?)
        } else {
            None
        };
        if live.is_none() && self.console.busy(&save) {
            return Ok(state);
        }
        let state = self.ready(record, state)?;
        if !matches!(phase(&state), "committed" | "done") {
            return Ok(state);
        }
        let result = record.get("evolution").clone();
        if let Some((_, story)) = live {
            let token = story.token();
            if !record.get("live_token").equals_str(&token) {
                let stamp = path_stamp(&save)?;
                story.apply(&TradeFiles::words(record)?)?;
                self.files.applied_live(record, &token, stamp)?;
            }
            if !self.files.saved(record, &token)? {
                return Ok(answer(state.with("liveApplied", true), &result));
            }
        } else {
            self.files.apply(record)?;
        }
        self.console.edited(&save);
        let state = self.revised("done", parts(record)?, record.get("revision"))?;
        self.files.finish(record)?;
        Ok(answer(state, &result))
    }

    pub fn settle(&self, save: &Path) -> Result<Option<Dict>> {
        let _turn = lock(&self.turn);
        let Some(mut record) = self.files.pending(save)? else {
            return Ok(None);
        };
        if !self.console.hunting(record.str("session")?) {
            self.resume(&mut record)?;
        }
        self.files.pending(save)
    }

    fn live(&self, game: &str, save: &Path) -> Result<Option<Box<dyn LiveSave>>> {
        if BW2.contains(&game) || !self.console.busy(save) {
            return Ok(None);
        }
        if self.console.in_battle() {
            return refuse("coop_trade_live_field");
        }
        let disk = std::fs::read(save).map_err(storage)?;
        match self.console.live(game, &disk) {
            Ok(Some(live)) => Ok(Some(live)),
            Err(Error::Refused(reason)) => Err(Error::Refused(reason)),
            _ => refuse("coop_trade_live_field"),
        }
    }

    pub fn resume_live(&self, record: &mut Dict, state: Dict) -> Result<Dict> {
        if phase(&state) == "cancelled" {
            self.files.finish(record)?;
            return Ok(state);
        }
        let state = self.ready(record, state)?;
        if !matches!(phase(&state), "committed" | "done") {
            return Ok(state);
        }
        let me = state.str("me")?.to_string();
        let game = record.str("game")?.to_string();
        let save = PathBuf::from(record.str("save")?);
        let mine = lists(&state, "done");
        let settled = mine || record.get("resolution").truthy();
        let applied = record.get("applied").truthy();
        let mut problem = None;
        if !applied || !settled && !record.get("changes").is_null() {
            let found = match self.live(&game, &save) {
                Ok(None) if !applied => return Ok(state),
                Ok(None) => Ok(()),
                Ok(Some(live)) => self.any.apply_live(record, &state, &me, live.as_ref()),
                Err(Error::Refused(reason)) if !applied && !record.get("changes").truthy() => {
                    return Ok(state.with("liveError", reason.into_owned()))
                }
                Err(error) => Err(error),
            };
            match found {
                Ok(()) => {}
                Err(Error::Refused(reason)) if record.get("changes").truthy() || applied => {
                    problem = Some(reason.into_owned());
                }
                Err(Error::Storage(_)) if applied => {
                    problem = Some("coop_trade_live_field".to_string());
                }
                Err(error) => return Err(error),
            }
        }
        let overdue = applied && !mine && self.any.overdue(record, &state, &me);
        if !record.get("resolution").truthy() && (overdue || !self.any.saved_live(record)) {
            let proof = self.any.disk_proof(record, true);
            let answer = answer(state, record.get("evolution"))
                .with("live", true)
                .with("savePending", true)
                .with("resolution", proof);
            return Ok(match problem {
                Some(reason) => answer.with("liveError", reason),
                None => answer,
            });
        }
        let state = if phase(&state) != "done" || !lists(&state, "done") {
            self.revised("done", parts(record)?, record.get("revision"))?
        } else {
            state
        };
        self.files.finish(record)?;
        Ok(answer(state, record.get("evolution")).with("live", true))
    }

    fn rom<'a>(&self, data: &'a Dict) -> Result<&'a Path> {
        let rom = data.get("rom").as_str().map(Path::new);
        rom.filter(|rom| self.console.allowed(rom))
            .ok_or_else(|| refused("coop_rom_required"))
    }

    fn game_save(&self, rom: &Path, game: &str) -> Result<PathBuf> {
        if !rom.is_file() {
            return refuse("coop_rom_required");
        }
        let hit = rom_finder::identify_file(rom);
        let gen = hit.and_then(|(_, found)| gen_of(found));
        let (Some((engine, found)), Some(gen)) = (hit, gen) else {
            return refuse("coop_incompatible_rom");
        };
        if gen >= 6 {
            return refuse("coop_3ds_soul_only");
        }
        if found != game {
            return refuse("coop_incompatible_rom");
        }
        let save = self.console.save_path(engine, rom);
        save.filter(|save| save.is_file())
            .ok_or_else(|| refused("coop_trade_bad_save"))
    }

    fn may_offer(record: Option<&Dict>, trade: &Dict) -> Result<()> {
        let prepared = record.is_some_and(|record| record.get("prepared").truthy());
        if phase(trade) != "open" || trade.get("ready").truthy() || prepared {
            return refuse("coop_trade_changed");
        }
        Ok(())
    }

    fn may_accept(trade: &Dict) -> Result<()> {
        let offers = trade.get("offers").as_dict().filter(|all| !all.is_empty());
        let me = trade.str("me")?;
        if phase(trade) != "open" || offers.is_none_or(|offers| offers.has(me)) {
            return refuse("coop_trade_changed");
        }
        Ok(())
    }

    fn may_prepare(trade: &Dict) -> Result<()> {
        if phase(trade) != "open" || !trade.get("offers").truthy() {
            return refuse("coop_trade_changed");
        }
        Ok(())
    }

    fn same_revision(data: &Dict, trade: &Dict) -> Result<()> {
        match data.find("revision") {
            Some(revision) if !revision.same(trade.get("revision")) => refuse("coop_trade_changed"),
            _ => Ok(()),
        }
    }

    fn offer(&self, parts: Parts, trade: &Dict, offer: Option<Dict>) -> Result<Dict> {
        let data = Dict::new().with("revision", trade.get("revision").clone());
        self.ask("offer", parts, data.with("offer", offer))
    }

    fn cancel(&self, parts: Parts, trade: &Dict, record: &mut Option<Dict>) -> Result<Dict> {
        let trade = self.revised("cancel", parts, trade.get("revision"))?;
        if let Some(record) = record.take() {
            self.files.finish(&record)?;
        }
        Ok(trade)
    }

    fn view(&self, trade: Dict, show: impl Fn(&Dict) -> Result<Dict>) -> Result<Dict> {
        let mut offers = Dict::new();
        for (player, offer) in trade.get("offers").as_dict().ok_or(Error::Invalid)?.iter() {
            offers.set(player, show(offer.as_dict().ok_or(Error::Invalid)?)?);
        }
        Ok(Dict::new().with("trade", trade.with("offers", offers)))
    }

    fn generic(
        &self,
        action: &str,
        data: &Dict,
        parts: Parts,
        mut trade: Dict,
        mut record: Option<Dict>,
        game: &str,
    ) -> Result<Dict> {
        if action == "resolve" {
            self.any.resolve_live(record.as_mut(), &trade, data)?;
            let mut held = record.take().ok_or(Error::Crash("record"))?;
            trade = self.resume_live(&mut held, trade)?;
        }
        if matches!(action, "offer" | "inventory") || (action == "prepare" && record.is_none()) {
            let rom = self.rom(data)?;
            let save = self.game_save(rom, game)?;
            let live = self.live(game, &save)?;
            if action == "inventory" {
                let raw = match &live {
                    Some(live) => live.snapshot()?,
                    None => std::fs::read(&save).map_err(storage)?,
                };
                let save = open_save(&raw, game)?;
                return any_inventory(&self.files.names, &save, live.is_some());
            }
            let selection = data.get("selection").as_dict();
            let wanted = Trade {
                id: parts.2,
                session: parts.0,
                peer: parts.1,
                rom,
                game,
                selection: selection.filter(|_| action == "offer"),
            };
            if action == "offer" {
                if selection.is_none() {
                    return refuse("invalid");
                }
                Self::may_offer(record.as_ref(), &trade)?;
                let offer = self.any.select(&wanted, &save, live.as_deref())?;
                trade = self.offer(parts, &trade, offer)?;
            } else {
                Self::may_accept(&trade)?;
                self.any.select(&wanted, &save, live.as_deref())?;
                record = self.files.get(parts.2)?;
            }
        }
        if action == "prepare" {
            Self::same_revision(data, &trade)?;
            let record = record.as_mut().ok_or(Error::Crash("record"))?;
            let save = PathBuf::from(record.str("save")?);
            let live = if record.get("live").truthy() {
                self.live(game, &save)?
            } else {
                None
            };
            if live.is_none() && self.console.busy(&save) {
                return refuse(if record.get("live").truthy() {
                    "coop_trade_live_field"
                } else {
                    "coop_trade_game_open"
                });
            }
            Self::may_prepare(&trade)?;
            let me = trade.str("me")?;
            self.any.prepare(record, &trade, me, live.as_deref())?;
        } else if action == "cancel" {
            trade = self.cancel(parts, &trade, &mut record)?;
        }
        if let Some(record) = record.as_mut() {
            if record.get("prepared").truthy() {
                trade = self.resume(record)?;
            }
        }
        let gen = gen_of(game).ok_or(Error::Crash("game"))?;
        self.view(trade, |offer| {
            any_describe(&self.files.names, gen, offer, family_of(game))
        })
    }

    pub fn menu(&self, data: &Dict) -> Result<Dict> {
        let action = data.str("action")?;
        let action = action.strip_prefix("trade_").unwrap_or(action);
        let session = data.get("session").as_str().unwrap_or("");
        let peer = data.get("peer").as_str().unwrap_or("");
        if !ACTIONS.contains(&action) {
            return refuse("invalid");
        }
        let _turn = lock(&self.turn);
        if self.console.hunting(session) {
            return refuse("Les échanges reprennent après la chasse ×4");
        }
        let start = if action == "begin" { "begin" } else { "state" };
        let mut trade = match self.broker.trade(start, session, peer, Dict::new())? {
            Value::Dict(trade) => trade,
            _ => return Ok(Dict::new().with("trade", Value::Null)),
        };
        let id = trade.str("id")?.to_string();
        let parts = (session, peer, id.as_str());
        let mut record = self.files.get(&id)?;
        let generic = record
            .as_ref()
            .filter(|record| record.get("generic").truthy());
        let game = match generic {
            Some(record) => record.str("game")?.to_string(),
            None => {
                let state = self.broker.session(session)?;
                state.get("game").as_str().unwrap_or("").to_string()
            }
        };
        if !BW2.contains(&game.as_str()) {
            return self.generic(action, data, parts, trade, record, &game);
        }
        if action == "resolve" {
            return refuse("invalid");
        }
        if matches!(action, "offer" | "inventory") || (action == "prepare" && record.is_none()) {
            let live = self.console.story(None, session);
            let rom = match &live {
                Some((rom, _)) if self.console.allowed(rom) => rom.as_path(),
                Some(_) => return refuse("coop_rom_required"),
                None => self.rom(data)?,
            };
            let game = self.broker.bw2_game(session, rom)?;
            let save = real_path(rom).with_extension("sav");
            if live.is_none() && self.console.busy(&save) {
                return refuse("coop_trade_live_field");
            }
            let snapshot = live.as_ref().map(|(_, story)| story.snapshot());
            let snapshot = snapshot.transpose()?;
            if action == "inventory" {
                let read = || std::fs::read(&save).map_err(storage);
                let raw = snapshot.map_or_else(read, Ok)?;
                return inventory(&self.files.names, &open_bw2(&raw)?);
            }
            let selection = data.get("selection").as_dict();
            let wanted = Trade {
                id: &id,
                session,
                peer,
                rom,
                game: &game,
                selection: selection.filter(|_| action == "offer"),
            };
            if action == "offer" {
                if selection.is_none() {
                    return refuse("invalid");
                }
                Self::may_offer(record.as_ref(), &trade)?;
                let offer = self.files.select(&wanted, snapshot.as_deref())?;
                trade = self.offer(parts, &trade, offer)?;
            } else {
                Self::may_accept(&trade)?;
                self.files.select(&wanted, snapshot.as_deref())?;
                record = self.files.get(&id)?;
            }
        }
        if action == "prepare" {
            Self::same_revision(data, &trade)?;
            let record = record.as_mut().ok_or(Error::Crash("record"))?;
            let save = PathBuf::from(record.str("save")?);
            let live = self.console.story(Some(&save), session);
            if live.is_none() && self.console.busy(&save) {
                return refuse("coop_trade_live_field");
            }
            Self::may_prepare(&trade)?;
            let snapshot = live.map(|(_, story)| story.snapshot()).transpose()?;
            let me = trade.str("me")?;
            self.files
                .prepare(record, &trade, me, snapshot.as_deref())?;
        } else if action == "cancel" {
            trade = self.cancel(parts, &trade, &mut record)?;
        }
        if let Some(record) = record.as_mut() {
            if record.get("prepared").truthy() {
                trade = self.resume(record)?;
            }
        }
        self.view(trade, |offer| describe(&self.files.names, offer))
    }
}
