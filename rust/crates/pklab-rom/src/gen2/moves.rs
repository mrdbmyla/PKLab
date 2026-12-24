use super::data::LAST;
use super::rom::Rom2;
use crate::base::Labels;
use crate::bytes::put8;
use crate::common::{breaking, when};
use crate::error::{Res, RomError};
use crate::game::{Evo, Game, Learnset};
use crate::report::tm_order;
use crate::run::Run;
use crate::tables::common::TYPE_FR;
use crate::tables::gen2::{FIELD_TMS2, HM_MOVES2};
use serde_json::{json, Map, Value};

pub fn randomize_tms(g: &mut Rom2, run: &mut Run) -> Res<Option<Labels>> {
    if !run.opts.active("tmMoves") {
        return Ok(None);
    }
    let Some(at) = g.tm_list else {
        run.note("CT : NON modifiées (liste des CT introuvable)");
        return Ok(None);
    };
    let mut labels = g.tm_labels()?;
    let field = run.opts.on("keepFieldTMs");
    let kept = |label: &str| field && FIELD_TMS2.contains(&label);
    let mut banned = breaking(&run.opts);
    banned.extend(HM_MOVES2);
    banned.extend(labels.iter().filter(|(l, _)| kept(l)).map(|(_, m)| *m));
    let mut pool: Vec<u16> = (1..=LAST).filter(|m| !banned.contains(m)).collect();
    run.picker.rng.shuffle(&mut pool);
    for (i, (label, m)) in labels.iter_mut().enumerate() {
        if label.starts_with("CT") && !kept(label) {
            *m = pool.pop().ok_or(RomError::Truncated)?;
            put8(&mut g.rom, at + i, *m as u8)?;
        }
    }
    let kept = when(
        field,
        ", Coup d'Boule et Éclate-Roc gardées pour le terrain",
    );
    run.note(format!(
        "CT : attaques aléatoires (sans doublon, CS inchangées{kept})"
    ));
    Ok(Some(labels))
}

pub struct Before {
    stats: Vec<u8>,
    moves: Vec<u8>,
    learned: Vec<Learnset>,
    evolved: Vec<Vec<Evo>>,
}

impl Before {
    pub fn read(g: &Rom2) -> Res<Self> {
        Ok(Self {
            stats: g.stats_block()?.to_vec(),
            moves: g.moves_block()?.to_vec(),
            learned: g.learned()?,
            evolved: g.evolved()?,
        })
    }

    fn unchanged(&self, g: &Rom2) -> Res<bool> {
        Ok(self.stats == g.stats_block()?
            && self.moves == g.moves_block()?
            && self.learned == g.learned()?
            && self.evolved == g.evolved()?)
    }
}

fn new_evolutions(row: &Value, old: &[Evo], new: &[Evo]) -> Option<Value> {
    let rows = row.get("ev")?.as_array()?;
    if old == new || rows.is_empty() || rows.len() != new.len() {
        return None;
    }
    let all = rows.iter().zip(old).zip(new).map(|((row, o), n)| {
        let level = n.method == 4 && (o.method, o.param) != (n.method, n.param);
        let text = if level {
            Value::from(format!("Nv. {}", n.param))
        } else {
            row.get(1).cloned().unwrap_or_default()
        };
        let mut out = vec![n.target.into(), text];
        out.extend(row.as_array().into_iter().flatten().skip(2).cloned());
        Value::from(out)
    });
    Some(all.collect())
}

pub fn fiche(
    g: &Rom2,
    run: &Run,
    before: &Before,
    tms: Option<&Labels>,
) -> Res<Map<String, Value>> {
    let Some(mut out) = run.base.map().cloned() else {
        let mut empty = Map::new();
        empty.insert("species".into(), json!({}));
        empty.insert("moves".into(), json!({}));
        return Ok(empty);
    };
    if tms.is_none() && before.unchanged(g)? || !out.contains_key("species") {
        return Ok(out);
    }
    let own: Vec<String> = match run.base.get("typeNames").as_array() {
        Some(names) if !names.is_empty() => {
            let text = |v: &Value| v.as_str().unwrap_or("?").to_string();
            names.iter().map(text).collect()
        }
        _ => TYPE_FR.iter().map(|t| t.to_string()).collect(),
    };
    let type_name = |t: u8| own.get(usize::from(t)).map(String::as_str);
    if before.moves != g.moves_block()? {
        let mut moves = run
            .base
            .get("moves")
            .as_object()
            .cloned()
            .unwrap_or_default();
        for (key, row) in &mut moves {
            let Some(id) = key.parse().ok().filter(|m| (1..=LAST).contains(m)) else {
                continue;
            };
            let data = g.move_data(id)?;
            let power = (data.power > 1).then_some(data.power);
            let acc = (1..=100).contains(&data.acc).then_some(data.acc);
            *row = json!([row.get(0), type_name(data.kind).unwrap_or("?"), power, acc]);
        }
        out.insert("moves".into(), moves.into());
    }
    let labels = match tms {
        Some(labels) => labels.clone(),
        None => g.tm_labels()?,
    };
    let machines = tm_order(&labels, g.tm_count());
    let species = out.get_mut("species").and_then(Value::as_object_mut);
    if let Some(species) = species {
        for (s, old) in (1..=LAST).zip(&before.evolved) {
            let Some(row) = species.get_mut(&s.to_string()) else {
                continue;
            };
            let evolutions = new_evolutions(row, old, &g.evolutions(s)?);
            let Some(row) = row.as_object_mut() else {
                continue;
            };
            let types = g.type_list(s)?.into_iter();
            let types: Vec<&str> = types.filter_map(type_name).collect();
            let bits = g.tm_bits(s)?;
            let mine = machines.iter().filter(|(_, bit, _)| bits >> bit & 1 != 0);
            let mine: Vec<Value> = mine.map(|(label, _, m)| json!([label, m])).collect();
            let learned = g.learnset(s)?.into_iter();
            let learned: Vec<Value> = learned.map(|(m, lv)| json!([lv, m])).collect();
            row.insert("types".into(), json!(types));
            row.insert("tm".into(), mine.into());
            row.insert("lv".into(), learned.into());
            if let Some(evolutions) = evolutions {
                row.insert("ev".into(), evolutions);
            }
        }
    }
    Ok(out)
}
