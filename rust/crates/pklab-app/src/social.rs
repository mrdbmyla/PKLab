use crate::app::App;
use crate::py::{Broken, Outcome};
use pklab_live::live::map_species_name;
use pklab_wire::error::Error;
use pklab_wire::value::{loads, loads_bytes, Dict, Value as Wire};
use serde_json::{json, Map, Value};
use std::collections::BTreeSet;

pub fn broken(error: Error) -> Broken {
    Broken(error.to_string())
}

pub fn wire(data: &Value) -> Outcome<Dict> {
    match loads(&data.to_string()).map_err(broken)? {
        Wire::Dict(data) => Ok(data),
        _ => Err(Broken::kind("objet")),
    }
}

pub fn plain(data: Dict) -> Outcome<Value> {
    serde_json::from_str(&Wire::from(data).dumps()).map_err(|error| Broken(error.to_string()))
}

fn rows<'a>(data: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> {
    data.get(key)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
}

fn species(result: &Value) -> BTreeSet<u64> {
    let id = |mon: Option<&Value>| mon.and_then(|mon| mon.get("id")).and_then(Value::as_u64);
    let avatars = rows(result, "avatarChoices").filter_map(Value::as_u64);
    let shinies = rows(result, "shinies").filter_map(|choice| id(choice.get("pokemon")));
    let sent = rows(result, "messages").filter_map(|message| id(message.get("shiny")));
    let teams = rows(result, "friends").flat_map(|friend| rows(friend, "team"));
    let teams = teams.filter_map(|mon| id(Some(mon)));
    avatars.chain(shinies).chain(sent).chain(teams).collect()
}

pub fn ask(app: &App, data: &Dict) -> Outcome<Result<Dict, Error>> {
    let shown = app.live.output();
    let shown = shown.map(|raw| loads_bytes(&raw)).transpose();
    let shown = shown.map_err(broken)?;
    let shown = shown.as_ref().and_then(Wire::as_dict);
    let journal = match app.live.playing() {
        Some(game) => app
            .journal(&game.rom, |tracker| tracker.get(&game.rom))
            .map_err(|error| Broken(error.to_string()))?,
        None => None,
    };
    let journal = journal.as_ref().map(wire).transpose()?;
    Ok(app.social.request(data, shown, journal.as_ref()))
}

pub fn answer(app: &App, data: &Value) -> Outcome<Value> {
    let mut result = match ask(app, &wire(data)?)? {
        Ok(result) => plain(result)?,
        Err(Error::Refused(reason)) => return Ok(json!({"ok": false, "error": reason})),
        Err(error) => return Err(broken(error)),
    };
    let names: Map<String, Value> = species(&result)
        .into_iter()
        .map(|id| {
            let name = u16::try_from(id).map_or_else(|_| format!("#{id}"), map_species_name);
            (id.to_string(), name.into())
        })
        .collect();
    if let Some(result) = result.as_object_mut().filter(|_| !names.is_empty()) {
        result.insert("names".into(), names.into());
    }
    Ok(result)
}
