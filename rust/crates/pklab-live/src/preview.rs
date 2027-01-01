use crate::console::Console;
use crate::ctr;
use crate::engine::{serialize_mon, Chart};
use crate::gen2;
use crate::gen3;
use crate::held::held_item;
use crate::live::{game_ratio, players, Settings};
use crate::mon::Mon;
use crate::nds;
use pklab_rom::rom_finder::identify;
use pklab_save::gen5::{data_blocks, PARTY_AT};
use pklab_save::pk::PK6_BOX;
use pklab_save::{Body, Save, Where};
use serde_json::{json, Value};

const PARTY: u32 = 6;
const GBA_MARK: (usize, u8) = (0xB2, 0x96);
const GBA_CODE: std::ops::Range<usize> = 0xAC..0xB0;

pub(crate) struct Stored<'a> {
    pub at: u32,
    pub data: &'a [u8],
}

impl Console for Stored<'_> {
    fn frame_count(&self) -> u32 {
        0
    }

    fn read(&mut self, address: u32, out: &mut [u8]) {
        for (i, byte) in (0..).zip(out) {
            let place = address.wrapping_add(i).checked_sub(self.at);
            let found = place.and_then(|place| self.data.get(place as usize));
            *byte = found.copied().unwrap_or_default();
        }
    }

    fn write(&mut self, _address: u32, _data: &[u8]) {}

    fn read_rom(&mut self, _offset: usize, out: &mut [u8]) {
        out.fill(0);
    }

    fn write_rom(&mut self, _offset: usize, _data: &[u8]) {}
}

pub fn game_of(head: &[u8]) -> Option<&'static str> {
    let (engine, game) = identify(head)?;
    match engine {
        "mgba" if gen2::Game::of(game).is_some() => Some(game),
        "mgba" => {
            let (at, mark) = GBA_MARK;
            let code = head.get(GBA_CODE).filter(|_| head.get(at) == Some(&mark))?;
            let code: String = code.iter().map(|byte| char::from(*byte)).collect();
            gen3::Game::from_code(&code).map(gen3::Game::key)
        }
        "melonds" => nds::Game::of_title(head).map(|game| game.key),
        _ => ctr::Game::of(game).map(|game| game.key),
    }
}

fn save_key(game: &str) -> &str {
    match game {
        "EMERALD" => "POKEMON EMER",
        "FIRERED" => "POKEMON FIRE",
        "LEAFGREEN" => "POKEMON LEAF",
        "RUBY" => "POKEMON RUBY",
        "SAPPHIRE" => "POKEMON SAPP",
        other => other,
    }
}

fn party(save: &Save, game: &str, shiny_threshold: u32) -> Option<Vec<Mon>> {
    let count = save.party_count().ok().filter(|count| *count <= PARTY)?;
    let slots = || (0..count).map(|slot| save.read_mon(Where::Party(slot)));
    match &save.body {
        Body::Gen2(body) => {
            let raw = body.raw.get(body.party_base()..)?;
            let mons = gen2::stored_party(gen2::Game::of(game)?, raw);
            Some(mons.iter().map(gen2::finalize).collect())
        }
        Body::Gen3(_) => {
            let mons = gen3::stored_party(&slots().flatten().collect::<Vec<u8>>());
            let finalize = |mon| gen3::finalize(mon, shiny_threshold);
            Some(mons.iter().map(finalize).collect())
        }
        Body::Gen4(_) | Body::Gen5(_) => {
            if let Body::Gen5(body) = &save.body {
                let blocks = data_blocks(body.family);
                let holds = |block: &pklab_save::gen5::Block| {
                    (block.at..block.at + block.len).contains(&PARTY_AT)
                };
                let block = blocks.iter().position(holds)?;
                if body.initial_bad.contains(&block) {
                    return None;
                }
            }
            let mons = slots().map(|raw| nds::decode(&raw, save.gen(), shiny_threshold));
            let sound = |mon: &Mon| mon.hp_max.is_some() && mon.level.is_some();
            mons.map(|mon| mon.filter(sound)).collect()
        }
        Body::Ctr(_) => Some(
            slots()
                .map_while(|raw| ctr::decode(&raw, PK6_BOX))
                .collect(),
        ),
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Preview {
    game: &'static str,
    card: Option<String>,
    mons: Vec<Value>,
}

impl Preview {
    pub fn read(raw: &[u8], game: &'static str, settings: &Settings) -> Option<Self> {
        let save = Save::open(raw, Some(save_key(game))).ok()?;
        if !save.problems.is_empty() {
            return None;
        }
        let chart = if save.gen() > 5 {
            Chart::Gen6
        } else {
            settings.chart
        };
        let settings = &Settings { chart, ..*settings };
        let mons = players(party(&save, game, settings.shiny_threshold)?, settings);
        let mons = mons.iter().filter(|player| player.is_known());
        let mons = mons.filter_map(|player| {
            let mon = &player.mon;
            let mut row = serialize_mon(&player.label, mon, chart, settings.types, None)?;
            row.extend(held_item(game, mon).map(|item| ("item".into(), item)));
            Some(row)
        });
        let mons: Vec<Value> = mons.map(Value::Object).collect();
        (!mons.is_empty()).then(|| Self {
            game,
            card: settings.rom_card.map(String::from),
            mons,
        })
    }

    pub fn shown(&self, ratio: Option<f64>, now: f64) -> Value {
        json!({
            "game": self.game,
            "romFiche": self.card,
            "updated": now as i64,
            "tick": -(now * 2.0) as i64,
            "battleType": null,
            "mons": [],
            "playerMons": self.mons,
            "foeBench": [],
            "foeUnseen": 0,
            "gameRatio": game_ratio(self.game, ratio),
        })
    }
}
