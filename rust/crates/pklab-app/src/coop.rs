use crate::app::App;
use crate::py::{self, Outcome};
use crate::{crew, gate, settings, social, spectate, trades};
use pklab_net::client::{expected_rom, CoopRequest};
use pklab_net::trade_any::gen_of;
use pklab_wire::error::{refuse, Error, Result};
use pklab_wire::value::{Dict, Value as Wire};
use serde_json::{json, Value};
use std::path::Path;

fn text<'a>(data: &'a Value, key: &str) -> Option<&'a str> {
    py::field(data, key).as_str()
}

pub fn identity(rom: &str) -> Result<(&'static str, &'static str)> {
    if !Path::new(rom).is_file() {
        return refuse("coop_rom_required");
    }
    let found = pklab_rom::rom_finder::identify_file(Path::new(rom));
    let Some((engine, game, gen)) = found.and_then(|(engine, game)| {
        let gen = gen_of(game)?;
        Some((engine, game, gen))
    }) else {
        return refuse("coop_incompatible_rom");
    };
    if gen > 5 {
        return refuse("coop_3ds_paused");
    }
    Ok((game, engine))
}

fn validate(data: &Value) -> Result<Dict> {
    let Some(rom) = text(data, "rom") else {
        return refuse("coop_rom_required");
    };
    let (game, engine) = identity(rom)?;
    if matches!(game, "POKEMON B2" | "POKEMON W2") {
        let verified = pklab_rom::bw2_coop_rom::verified_bw2_rom(Path::new(rom));
        if verified.ok().flatten().is_none() {
            return refuse("coop_incompatible_rom");
        }
    }
    Ok(Dict::new().with("game", game).with("engine", engine))
}

fn list(app: &App) -> Result<Dict> {
    let found = app
        .social
        .coop_request("coop_list", CoopRequest::default())?;
    let rows = found.get("sessions").as_list();
    let rows = rows.ok_or(Error::Crash("sessions"))?.iter().filter(|row| {
        let row = row.as_dict();
        let game = row.and_then(|row| row.get("game").as_str());
        let expected = game.and_then(expected_rom);
        row.zip(expected)
            .is_some_and(|(row, expected)| row.get("rom").equals_str(&expected))
    });
    let rows: Vec<Wire> = rows.cloned().collect();
    Ok(Dict::new()
        .with("available", true)
        .with("gameOpen", app.live.in_game())
        .with("active", app.live.deck().map(|deck| deck.session.clone()))
        .with("sessions", rows))
}

fn enter(app: &App, action: &str, data: &Value) -> Result<Dict> {
    let game = data.get("game");
    let game = game.map_or(Some("POKEMON W2"), Value::as_str);
    let expected = game.and_then(expected_rom);
    let Some(expected) = expected else {
        let paused = game.and_then(gen_of).is_some_and(|gen| gen > 5);
        return refuse(if paused {
            "coop_3ds_paused"
        } else {
            "coop_incompatible_rom"
        });
    };
    let nonce = gate::new_run().map_err(Error::Storage)?;
    let request = CoopRequest {
        session: text(data, "session"),
        peer: text(data, "peer"),
        nonce: Some(&nonce),
        rom_path: text(data, "rom").map(Path::new),
        game,
        expected_rom: Some(&expected),
        ..CoopRequest::default()
    };
    app.social.coop_request(action, request)
}

fn sent(app: &App, action: &str, data: &Value) -> Result<Dict> {
    let request = CoopRequest {
        session: text(data, "session"),
        peer: text(data, "peer").filter(|_| action != "coop_close"),
        ..CoopRequest::default()
    };
    app.social.coop_request(action, request)
}

fn collision(app: &App, data: &Value) -> Result<Dict> {
    if let Some(enabled) = data.get("enabled") {
        let enabled = enabled == &Value::Bool(true);
        settings::set_collision(app, enabled).map_err(|error| Error::Storage(error.to_string()))?;
        if let Some(deck) = app.live.deck() {
            deck.set_collide(enabled);
        }
    }
    Ok(Dict::new().with("collision", settings::collision(app)))
}

fn soul(app: &App, action: &str, data: &Value) -> Result<Dict> {
    let kind = action.strip_prefix("soul_").unwrap_or_default();
    let known = matches!(
        kind,
        "state" | "join" | "leave" | "starter" | "team" | "fix"
    );
    let deck = app.live.deck();
    let deck = deck.filter(|deck| known && text(data, "session") == Some(&deck.session));
    let Some(soul) = deck.and_then(|deck| deck.soul.get().cloned()) else {
        return refuse("coop_soul_duo");
    };
    let data = social::wire(data).map_err(|_| Error::Invalid)?;
    soul.menu(kind, data.get("starter"), &data.clone().into())
}

fn menu(app: &App, data: &Value) -> Outcome<Result<Dict>> {
    let Some(action) = text(data, "action") else {
        return Ok(refuse("invalid"));
    };
    let none = || Wire::from(Vec::<Wire>::new());
    Ok(match action {
        "collision" => collision(app, data),
        _ if !cfg!(windows) => Ok(Dict::new()
            .with("available", false)
            .with("sessions", none())),
        "talk" => {
            let deck = app.live.deck();
            Ok(deck.map_or_else(Dict::new, |deck| deck.take_call()))
        }
        "partners" => {
            let shown = app.live.deck().map(|deck| deck.partners());
            Ok(Dict::new().with("partners", crew::listed(&shown.unwrap_or_default())))
        }
        "spectate_list" => Ok(spectate::list(app)),
        "spectate_chat" => spectate::chat(app, data),
        "validate" => validate(data),
        "list" => list(app),
        "create" => enter(app, "coop_create", data),
        "join" => enter(app, "coop_join", data),
        "invite" => sent(app, "coop_invite", data),
        "kick" => sent(app, "coop_kick", data),
        "close" => sent(app, "coop_close", data),
        _ if action.starts_with("soul_") => soul(app, action, data),
        _ if action.starts_with("trade_") => trades::menu(app, &social::wire(data)?),
        _ => refuse("invalid"),
    })
}

pub fn answer(app: &App, data: &Value) -> Outcome<Value> {
    Ok(match menu(app, data)? {
        Ok(found) => social::plain(Dict::new().with("ok", true).merge(found))?,
        Err(error) => {
            if !matches!(error, Error::Refused(_)) {
                app.log.write(&format!("[Coop] {error}"));
            }
            json!({"ok": false, "error": trades::shown(&error)})
        }
    })
}
