use super::data::CtrData;
use crate::base::{Base, Labels};
use crate::error::Res;
use crate::game::{Evo, Game};
use crate::report::evolution_text;
use crate::tables::common::TYPE_FR;
use serde_json::{json, Map, Value};

type Fiche = Map<String, Value>;

pub fn type_name(id: u8) -> Option<&'static str> {
    let known = TYPE_FR.get(usize::from(id)).copied();
    known.or((id == 17).then_some("Fée"))
}

pub fn first(base: &Base) -> Fiche {
    let mut out = base.map().cloned().unwrap_or_else(|| {
        let empty = || Value::Object(Map::new());
        Map::from_iter([("species".into(), empty()), ("moves".into(), empty())])
    });
    out.insert("randomized".into(), true.into());
    out
}

fn evolution_rows(d: &CtrData, base: &Base, s: u16, known: &Value) -> Res<Vec<Value>> {
    let rows = known.as_array();
    let text_of = |target: u16| {
        let rows = rows.into_iter().flatten().rev();
        let mut mine = rows.filter(|r| r.get(0) == Some(&json!(target)));
        let text = mine.next().and_then(|r| r.get(1)?.as_str());
        text.filter(|t| !t.is_empty())
    };
    let old = d.first_evolutions(s)?;
    let none = Evo {
        method: 0,
        param: 0,
        target: 0,
    };
    let mut out = Vec::new();
    for (slot, evo) in d.evolutions(s)?.into_iter().enumerate() {
        if evo.method == 0 || !(1..=d.max).contains(&evo.target) {
            continue;
        }
        let first = old.get(slot).copied().unwrap_or(none);
        let same = (first.method, first.param) == (evo.method, evo.param);
        let kept = text_of(first.target).filter(|_| same).map(String::from);
        let made = || evolution_text(base, evo.method, evo.param).filter(|t| !t.is_empty());
        let text = kept
            .or_else(made)
            .or_else(|| text_of(first.target).map(String::from))
            .unwrap_or_else(|| "Gain de niveau".into());
        out.push(json!([evo.target, text]));
    }
    Ok(out)
}

pub fn evolutions(fiche: &mut Fiche, base: &Base, d: &CtrData) -> Res<()> {
    if !base.present() || d.evo_changes().is_empty() {
        return Ok(());
    }
    let Some(Value::Object(species)) = fiche.get_mut("species") else {
        return Ok(());
    };
    for sp in species.values_mut().filter_map(Value::as_object_mut) {
        sp.shift_remove("pre");
    }
    for s in 1..=d.max {
        let Some(Value::Object(sp)) = species.get_mut(&s.to_string()) else {
            continue;
        };
        let rows = evolution_rows(d, base, s, sp.get("ev").unwrap_or(&Value::Null))?;
        if rows.is_empty() {
            sp.shift_remove("ev");
        } else {
            sp.insert("ev".into(), rows.into());
        }
    }
    let mut parents = Vec::new();
    for (s, sp) in species.iter() {
        let rows = sp.get("ev").and_then(Value::as_array);
        for target in rows.into_iter().flatten().filter_map(|r| r.get(0)) {
            parents.push((target.to_string(), s.parse::<u16>().unwrap_or(0)));
        }
    }
    for (target, s) in parents {
        if let Some(Value::Object(sp)) = species.get_mut(&target) {
            sp.insert("pre".into(), s.into());
        }
    }
    Ok(())
}

fn move_rows(fiche: &mut Fiche, d: &CtrData, name: &impl Fn(u8) -> Option<String>) -> Res<()> {
    let slot = fiche.entry("moves").or_insert_with(|| json!({}));
    for (id, row) in slot.as_object_mut().into_iter().flatten() {
        let id = id.parse::<u16>().unwrap_or(0);
        if !(1..=d.limits().moves).contains(&id) {
            continue;
        }
        let data = d.move_data(id)?;
        let power = (data.power > 1).then_some(data.power);
        let acc = (1..=100).contains(&data.acc).then_some(data.acc);
        let kind = name(data.kind).unwrap_or_else(|| "?".into());
        *row = json!([row.get(0), kind, power, acc]);
    }
    Ok(())
}

pub fn update(fiche: &mut Fiche, base: &Base, d: &CtrData, labels: Option<&Labels>) -> Res<()> {
    if !base.present() || !fiche.contains_key("species") {
        return Ok(());
    }
    let names = base.get("typeNames").as_array().filter(|n| !n.is_empty());
    let name = |id: u8| match names {
        Some(names) => names.get(usize::from(id))?.as_str().map(String::from),
        None => type_name(id).map(String::from),
    };
    if !d.move_changes().is_empty() {
        move_rows(fiche, d, &name)?;
    }
    let (pers, learn) = (
        !d.personal_changes().is_empty(),
        !d.learn_changes().is_empty(),
    );
    let labels = labels.filter(|l| !l.is_empty());
    if !pers && !learn && labels.is_none() {
        return Ok(());
    }
    let machines = labels.cloned().unwrap_or_else(|| base.labels_first());
    let mut order: Vec<(bool, u32, &String, u16)> = Vec::new();
    for (label, m) in &machines {
        if let Some(number) = label.get(2..).and_then(|n| n.parse().ok()) {
            order.push((label.starts_with("CS"), number, label, *m));
        }
    }
    order.sort_by_key(|(hidden, number, ..)| (*hidden, *number));
    let Some(Value::Object(species)) = fiche.get_mut("species") else {
        return Ok(());
    };
    for s in 1..=d.max {
        let Some(Value::Object(sp)) = species.get_mut(&s.to_string()) else {
            continue;
        };
        if pers {
            let types: Vec<String> = d.type_list(s)?.into_iter().filter_map(&name).collect();
            sp.insert("types".into(), json!(types));
            let slots = d.abilities(s)?;
            let mut rows = Vec::new();
            for (i, a) in slots.iter().enumerate() {
                if *a != 0 && !slots[..i].contains(a) {
                    let known = base.entry("abilities", a).as_str().map(String::from);
                    let shown = known.unwrap_or_else(|| format!("#{a}"));
                    rows.push(json!([shown, i == 2]));
                }
            }
            sp.insert("ab".into(), rows.into());
            let st = d.stats(s)?;
            sp.insert("st".into(), json!([0, 1, 2, 4, 5, 3].map(|i| st[i])));
        }
        if pers || labels.is_some() {
            let bits = d.tm_bits(s)?;
            let mut rows = Vec::new();
            for (hidden, number, label, m) in &order {
                let bit = number.saturating_sub(1) + if *hidden { 100 } else { 0 };
                if bits.checked_shr(bit).unwrap_or(0) & 1 != 0 {
                    rows.push(json!([label, m]));
                }
            }
            sp.insert("tm".into(), rows.into());
        }
        if learn {
            let rows = d.learnset(s)?.into_iter().map(|(m, lv)| json!([lv, m]));
            sp.insert("lv".into(), rows.collect());
        }
    }
    Ok(())
}
