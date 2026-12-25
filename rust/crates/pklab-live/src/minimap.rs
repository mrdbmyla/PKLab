use crate::engine::species_name;
use crate::live::Place;
use crate::nds::maps4;
use serde_json::{json, Map, Value};
use std::collections::BTreeSet;

fn less(bundle: &mut Map<String, Value>, axis: &str, origin: &str) {
    let number = |value: Option<&Value>| value.and_then(Value::as_i64).unwrap_or(0);
    let origin = number(bundle.shift_remove(origin).as_ref());
    let at = number(bundle.get(axis)) - origin;
    bundle.insert(axis.into(), at.into());
}

fn hours(bundle: &mut Map<String, Value>, maps: &maps4::Maps, hour: u8) -> Result<(), String> {
    let Some(game) = bundle.shift_remove("gen4Game") else {
        return Ok(());
    };
    let raw = bundle.shift_remove("gen4Raw").unwrap_or_default();
    let game = game.as_str().and_then(maps4::MapGame::of);
    let found = match game {
        Some(game) => maps.encounters(game, &raw, hour)?,
        None => None,
    };
    bundle.insert("encounters".into(), json!(found));
    let (_, label) = maps4::time_of_day(hour);
    bundle.insert("timeOfDay".into(), label.into());
    Ok(())
}

pub fn shown(
    source: &Map<String, Value>,
    place: Place,
    maps: &maps4::Maps,
    hour: u8,
    owned: Option<&BTreeSet<u16>>,
) -> Result<Map<String, Value>, String> {
    let mut bundle = source.clone();
    if bundle.is_empty() {
        return Ok(bundle);
    }
    if bundle.shift_remove("pending") == Some(Value::Bool(true)) {
        let name = bundle.get("name").and_then(Value::as_str).unwrap_or("");
        bundle.insert("name".into(), format!("{name}_").into());
    }
    bundle.insert("playerX".into(), place.x.into());
    bundle.insert("playerY".into(), place.y.into());
    if bundle.contains_key("originX") {
        less(&mut bundle, "playerX", "originX");
        less(&mut bundle, "playerY", "originY");
    }
    if let Some(x) = bundle.shift_remove("dotX") {
        let y = bundle.shift_remove("dotY").unwrap_or_default();
        bundle.insert("playerX".into(), x);
        bundle.insert("playerY".into(), y);
    }
    bundle.shift_remove("soulArea");
    hours(&mut bundle, maps, hour)?;
    let mut species = BTreeSet::new();
    let Some(Value::Object(found)) = bundle.get_mut("encounters").filter(|found| {
        let found = found.as_object();
        found.is_some_and(|found| !found.is_empty())
    }) else {
        return Ok(bundle);
    };
    for row in found.values_mut().filter_map(Value::as_array_mut).flatten() {
        let number = row.get("species").and_then(Value::as_u64);
        let Some(number) = number.and_then(|number| u16::try_from(number).ok()) else {
            continue;
        };
        species.insert(number);
        row["name"] = species_name(number).unwrap_or("???").into();
    }
    if let Some(owned) = owned {
        let mine: Vec<u16> = species.intersection(owned).copied().collect();
        bundle.insert("owned".into(), json!(mine));
        bundle.insert("ownedTotal".into(), species.len().into());
    }
    Ok(bundle)
}
