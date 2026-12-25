use std::path::{Path, PathBuf};
use std::sync::Arc;

use pklab_net::client::SocialClient;
use pklab_net::trade::{Broker, Console, LiveStory, Trades};
use pklab_net::trade_any::{
    decode, describe, family_of, gen_of, inventory, open_save, selected, Edit, LiveSave,
};
use pklab_net::trade_files::{self, step, Trade, TradeFiles, Word};
use pklab_save::family::gen4_key;
use pklab_save::gen4::{self, Block, Gen4};
use pklab_save::{gen2, gen3, Family};
use pklab_wire::error::{refuse, Error, Result};
use pklab_wire::text::hex;
use pklab_wire::value::{loads, Dict, Value};

fn storage(error: impl ToString) -> Error {
    Error::Storage(error.to_string())
}

fn text<'a>(call: &'a Dict, key: &str) -> &'a str {
    call.get(key).as_str().unwrap_or("")
}

struct Memory(PathBuf, usize, String);

impl Memory {
    fn load(&self) -> Result<Vec<u8>> {
        std::fs::read(&self.0).map_err(storage)
    }

    fn close(&self, raw: &mut [u8]) -> Result<Vec<usize>> {
        let disk = || std::fs::read(self.0.with_file_name("jeu.sav")).map_err(storage);
        let sums: Vec<(usize, u16)> = match gen_of(&self.2) {
            Some(2) => {
                let (start, end, at) = gen2::layout(Family::Gs).main;
                vec![(at, gen2::sum(raw, start, end))]
            }
            Some(3) => {
                let (save, _) = gen3::Gen3::new(&disk()?[..gen3::SIZE]).map_err(storage)?;
                let sections = (0..5).zip(&save.sections);
                sections
                    .map(|(id, section)| {
                        let data = &raw[section.at..section.at + gen3::section_size(id)];
                        (section.at + 0xFF6, gen3::checksum(data))
                    })
                    .collect()
            }
            Some(4) => {
                let family = gen4_key(Some(&self.2)).ok_or(Error::Crash("family"))?;
                let at = Gen4::new(&disk()?, family).map_err(storage)?.0.general_at;
                gen4::fix_block(raw, family, Block::General, at).map_err(storage)?;
                return Ok(vec![at + gen4::block_span(family, Block::General).1 - 2]);
            }
            _ => Vec::new(),
        };
        for (at, sum) in &sums {
            raw[*at..at + 2].copy_from_slice(&sum.to_le_bytes());
        }
        Ok(sums.into_iter().map(|(at, _)| at).collect())
    }

    fn put(&self, at: usize, data: &[u8]) -> Result<()> {
        let mut raw = self.load()?;
        let place = raw.get_mut(at..at + data.len());
        place.ok_or(Error::Crash("ram"))?.copy_from_slice(data);
        step();
        std::fs::write(&self.0, raw).map_err(storage)?;
        step();
        Ok(())
    }
}

impl LiveSave for Memory {
    fn snapshot(&self) -> Result<Vec<u8>> {
        let mut raw = self.load()?;
        self.close(&mut raw)?;
        Ok(raw)
    }

    fn changes(&self, before: &[u8], after: &[u8]) -> Result<Vec<Edit>> {
        let sums = self.close(&mut before.to_vec())?;
        let mut runs: Vec<(usize, usize)> = Vec::new();
        for (at, (old, new)) in before.iter().zip(after).enumerate() {
            if old != new && !sums.iter().any(|sum| (*sum..sum + 2).contains(&at)) {
                match runs.last_mut() {
                    Some(run) if at - run.1 <= 8 => run.1 = at + 1,
                    _ => runs.push((at, at + 1)),
                }
            }
        }
        let edits = runs.into_iter();
        Ok(edits
            .map(|(a, b)| {
                let at = (a + self.1) as u64;
                (at, before[a..b].to_vec(), after[a..b].to_vec())
            })
            .collect())
    }

    fn read(&self, address: u64, length: usize) -> Result<Vec<u8>> {
        let raw = self.load()?;
        let at = (address as usize).checked_sub(self.1);
        let part = at.and_then(|at| raw.get(at..at + length));
        match part {
            Some(part) => Ok(part.to_vec()),
            None if self.1 > 0 => Ok(vec![0xA5; length]),
            None => Err(Error::Crash("ram")),
        }
    }

    fn apply(&self, changes: &[Edit]) -> Result<()> {
        for (address, before, _) in changes {
            if self.read(*address, before.len())? != *before {
                return refuse("coop_trade_changed");
            }
        }
        for (address, _, after) in changes {
            self.put(*address as usize - self.1, after)?;
        }
        Ok(())
    }
}

struct Story(Memory, String);

impl LiveStory for Story {
    fn token(&self) -> String {
        self.1.clone()
    }

    fn snapshot(&self) -> Result<Vec<u8>> {
        self.0.load()
    }

    fn apply(&self, words: &[Word]) -> Result<()> {
        words
            .iter()
            .try_for_each(|(at, _, value)| self.0.put(*at, &value.to_le_bytes()))
    }
}

struct Desk(PathBuf);

impl Desk {
    fn state(&self) -> Dict {
        let text = std::fs::read_to_string(self.0.join("console.json")).unwrap_or_default();
        match loads(&text) {
            Ok(Value::Dict(state)) => state,
            _ => Dict::new(),
        }
    }

    fn memory(&self) -> Memory {
        let shift = self.state().get("shift").as_int().unwrap_or(0);
        let game = text(&self.state(), "game").to_string();
        Memory(self.0.join("ram.bin"), shift as usize, game)
    }
}

impl Console for Desk {
    fn busy(&self, _: &Path) -> bool {
        self.state().get("busy").is_true()
    }

    fn in_battle(&self) -> bool {
        self.state().get("battle").is_true()
    }

    fn hunting(&self, session: &str) -> bool {
        self.state().get("hunt").equals_str(session)
    }

    fn allowed(&self, _: &Path) -> bool {
        !self.state().get("forbidden").is_true()
    }

    fn save_path(&self, _: &str, rom: &Path) -> Option<PathBuf> {
        Some(rom.with_extension("sav"))
    }

    fn edited(&self, _: &Path) {}

    fn story(&self, _: Option<&Path>, _: &str) -> Option<(PathBuf, Arc<dyn LiveStory>)> {
        let state = self.state();
        let rom = PathBuf::from(state.get("story").as_str()?);
        let token = text(&state, "token").to_string();
        Some((rom, Arc::new(Story(self.memory(), token))))
    }

    fn live(&self, _: &str, _: &[u8]) -> Result<Option<Box<dyn LiveSave>>> {
        if self.state().get("away").is_true() {
            return Ok(None);
        }
        Ok(Some(Box::new(self.memory())))
    }
}

struct Cut(Arc<SocialClient>);

impl Broker for Cut {
    fn trade(&self, action: &str, session: &str, peer: &str, data: Dict) -> Result<Value> {
        step();
        let found = self.0.trade(action, session, peer, data);
        step();
        found
    }

    fn session(&self, session: &str) -> Result<Dict> {
        Broker::session(self.0.as_ref(), session)
    }

    fn bw2_game(&self, session: &str, rom: &Path) -> Result<String> {
        self.0.bw2_game(session, rom)
    }
}

pub struct Trading {
    trades: Trades,
    desk: PathBuf,
}

impl Trading {
    pub fn new(client: Arc<SocialClient>, call: &Dict) -> Self {
        let desk = PathBuf::from(text(call, "folder"));
        let files = TradeFiles::new(&desk.join("coop-trades"), Path::new(text(call, "res")));
        let console = Arc::new(Desk(desk.clone()));
        Self {
            trades: Trades::new(Arc::new(Cut(client)), console, files),
            desk,
        }
    }

    pub fn call(&self, op: &str, call: &Dict) -> Result<Value> {
        let any = &self.trades.any;
        let files = &self.trades.files;
        let memory = Memory(self.desk.join("ram.bin"), 0, String::new());
        let live = call.get("live").is_true();
        let state = call.get("state").as_dict().cloned().unwrap_or_default();
        let record = || -> Result<Dict> {
            let found = files.get(text(call, "trade"))?;
            found.ok_or(Error::Crash("record"))
        };
        match op {
            "menu" => self.trades.menu(&dict(call, "data")).map(Value::from),
            "inventory" => {
                let raw = std::fs::read(text(call, "save")).map_err(storage)?;
                if call.get("bw2").is_true() {
                    let save = trade_files::open_bw2(&raw)?;
                    return trade_files::inventory(&files.names, &save).map(Value::from);
                }
                let save = open_save(&raw, text(call, "game"))?;
                inventory(&files.names, &save, live).map(Value::from)
            }
            "describe" => {
                let offer = dict(call, "offer");
                if call.get("bw2").is_true() {
                    return trade_files::describe(&files.names, &offer).map(Value::from);
                }
                let gen = call.int("gen")? as u8;
                let family = family_of(text(call, "game"));
                describe(&files.names, gen, &offer, family).map(Value::from)
            }
            "decode" => {
                let raw = pklab_wire::text::unhex(text(call, "raw"));
                let mon = decode(call.int("gen")? as u8, &raw);
                Ok(mon.map(|mon| mon.to_json().to_string()).into())
            }
            "swap" => {
                let raw = std::fs::read(text(call, "save")).map_err(storage)?;
                let mut save = open_save(&raw, text(call, "game"))?;
                let selection = call.get("selection").as_dict();
                let offer = selection
                    .map(|selection| selected(&save, selection, live))
                    .transpose()?;
                let rom = call.get("rom").as_str().map(Path::new);
                let incoming = call.get("incoming").as_dict();
                let result = any.exchange(&mut save, selection, incoming, rom, live)?;
                let updated = save.to_bytes(&raw).map_err(storage)?;
                std::fs::write(self.desk.join("apres.bin"), updated).map_err(storage)?;
                Ok(Dict::new()
                    .with("offer", offer)
                    .with("result", result)
                    .into())
            }
            "select" => {
                let selection = call.get("selection").as_dict();
                let wanted = Trade {
                    id: text(call, "trade"),
                    session: "s",
                    peer: "p",
                    rom: Path::new(text(call, "rom")),
                    game: text(call, "game"),
                    selection,
                };
                if call.get("bw2").is_true() {
                    let snapshot = live.then(|| memory.load()).transpose()?;
                    return files.select(&wanted, snapshot.as_deref()).map(Value::from);
                }
                let place = live.then_some(&memory as &dyn LiveSave);
                let save = Path::new(text(call, "save"));
                any.select(&wanted, save, place).map(Value::from)
            }
            "prepare" => {
                let mut record = record()?;
                if call.get("bw2").is_true() {
                    let snapshot = live.then(|| memory.load()).transpose()?;
                    files.prepare(&mut record, &state, "m", snapshot.as_deref())?;
                } else {
                    let place = live.then_some(&memory as &dyn LiveSave);
                    any.prepare(&mut record, &state, "m", place)?;
                }
                Ok(Value::Null)
            }
            "apply" => {
                let mut record = record()?;
                if live {
                    any.apply_live(&mut record, &state, "m", &memory)?;
                } else {
                    files.apply(&record)?;
                }
                Ok(Value::Null)
            }
            "story_apply" => {
                let mut record = record()?;
                let save = PathBuf::from(record.str("save")?);
                let stamp = std::fs::metadata(save)
                    .and_then(|data| data.modified())
                    .map_err(storage)?;
                let stamp = stamp
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_err(storage)?;
                let words = TradeFiles::words(&record)?;
                for (at, _, value) in words {
                    memory.put(at, &value.to_le_bytes())?;
                }
                files.applied_live(&mut record, text(call, "token"), stamp.as_nanos() as i64)?;
                Ok(Value::Null)
            }
            "saved" => {
                let mut record = record()?;
                if live {
                    Ok(Dict::new()
                        .with("saved", any.saved_live(&mut record))
                        .with("proof", any.disk_proof(&mut record, true))
                        .into())
                } else {
                    files.saved(&record, text(call, "token")).map(Value::from)
                }
            }
            "resolve" => {
                let mut record = record()?;
                any.resolve_live(Some(&mut record), &state, &dict(call, "data"))
                    .map(|()| Value::Null)
            }
            "finish" => files.finish(&record()?).map(|()| Value::Null),
            "pending" => {
                let found = files.pending(Path::new(text(call, "save")))?;
                Ok(found.map(|record| record.get("trade").clone()).into())
            }
            "words" => Ok(hex(&memory.load()?).len().to_string().into()),
            _ => Err(Error::Crash("op")),
        }
    }
}

fn dict(call: &Dict, key: &str) -> Dict {
    call.get(key).as_dict().cloned().unwrap_or_default()
}
