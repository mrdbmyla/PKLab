use crate::app::App;
use crate::crew::{self, is_soul_only, SOUL_ONLY};
use crate::py::{self, Outcome};
use crate::{gate, settings, social, spectate, trades};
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
    let Some((engine, game)) = found.filter(|(_, game)| gen_of(game).is_some()) else {
        return refuse("coop_incompatible_rom");
    };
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
    Ok(Dict::new()
        .with("game", game)
        .with("engine", engine)
        .with("soulOnly", is_soul_only(game)))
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
        return refuse("coop_incompatible_rom");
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

fn plan(app: &App, made: Dict) -> Result<Dict> {
    let row = made.get("session").as_dict();
    let session = row.and_then(|row| row.get("id").as_str());
    let session = session.ok_or(Error::Crash("session"))?;
    let ask = Dict::new()
        .with("action", "coop_soul_plan")
        .with("session", session);
    app.social.request(&ask, None, None).inspect_err(|_| {
        let request = CoopRequest {
            session: Some(session),
            ..CoopRequest::default()
        };
        if let Err(error) = app.social.coop_request("coop_close", request) {
            app.log.write(&format!("[Coop] {error}"));
        }
    })
}

fn create(app: &App, data: &Value) -> Result<Dict> {
    let is_soul = data.get("soul") == Some(&Value::Bool(true));
    if !is_soul && text(data, "game").is_some_and(is_soul_only) {
        return refuse(SOUL_ONLY);
    }
    let made = enter(app, "coop_create", data)?;
    if !is_soul {
        return Ok(made);
    }
    let planned = plan(app, made.clone())?;
    Ok(made.merge(planned))
}

fn join(app: &App, data: &Value) -> Result<Dict> {
    if text(data, "game").is_some_and(is_soul_only) {
        let found = app
            .social
            .coop_request("coop_list", CoopRequest::default())?;
        let session = text(data, "session").unwrap_or_default();
        let mut rows = found.get("sessions").as_list().unwrap_or(&[]).iter();
        let row = rows.find_map(|row| {
            row.as_dict()
                .filter(|row| row.get("id").equals_str(session))
        });
        if row.is_some_and(|row| !row.get("soulPlanned").truthy()) {
            return refuse(SOUL_ONLY);
        }
    }
    enter(app, "coop_join", data)
}

fn is_aside(app: &App, data: &Value) -> bool {
    let deck = app.live.deck().filter(|deck| deck.apart);
    deck.is_some_and(|deck| text(data, "session") == Some(&deck.session))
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
        "spectate_chat" if is_aside(app, data) => refuse(SOUL_ONLY),
        "spectate_chat" => spectate::chat(app, data),
        "validate" => validate(data),
        "list" => list(app),
        "create" => create(app, data),
        "join" => join(app, data),
        "invite" => sent(app, "coop_invite", data),
        "kick" => sent(app, "coop_kick", data),
        "close" => sent(app, "coop_close", data),
        _ if action.starts_with("soul_") => soul(app, action, data),
        _ if action.starts_with("trade_") && is_aside(app, data) => refuse(SOUL_ONLY),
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
