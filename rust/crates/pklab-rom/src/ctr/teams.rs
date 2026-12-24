use super::data::CtrData;
use crate::error::Res;
use crate::opts::Opts;
use crate::run::Run;
use crate::tables::common::{BERRIES, HELD_ITEMS};
use crate::tables::ctr::{BOSS_CLASSES, IMPORTANT_CLASSES};
use crate::teams::{enlarged_note, Cat, Extras};
use std::collections::{HashMap, HashSet};

pub fn has_any(name: &str, words: &[&str]) -> bool {
    words.iter().any(|w| name.contains(w))
}

pub fn category(name: &str, team: &[u16], starters: &HashSet<u16>) -> Cat {
    if has_any(name, BOSS_CLASSES) {
        Cat::Boss
    } else if has_any(name, IMPORTANT_CLASSES)
        || name.starts_with("Dresse") && team.iter().any(|s| starters.contains(s))
    {
        Cat::Important
    } else {
        Cat::Regular
    }
}

pub fn starter_species(d: &CtrData, starters: &[u16]) -> Res<HashSet<u16>> {
    let mut out = HashSet::new();
    for s in starters {
        out.extend(d.chain(*s)?);
    }
    Ok(out)
}

pub fn rival_lines(
    d: &CtrData,
    opts: &Opts,
    starters: Option<&[(u16, u16)]>,
) -> Res<HashMap<u16, u16>> {
    let mut out = HashMap::new();
    for (old, new) in starters.unwrap_or(&[]) {
        if !opts.on("rivalStarter") {
            break;
        }
        let line = d.chain(*new)?;
        for (stage, s) in d.chain(*old)?.into_iter().enumerate() {
            let follow = line.get(stage).or(line.last()).copied();
            out.insert(s, follow.unwrap_or(*new));
        }
    }
    Ok(out)
}

pub fn scaled(level: u8, percent: i64, low: i64) -> u8 {
    let value = crate::py::round(f64::from(level) * (1.0 + percent as f64 / 100.0));
    value.clamp(low.min(100), 100) as u8
}

pub fn trainer_level(opts: &Opts, level: u8) -> u8 {
    if opts.on("trainerLevels") {
        scaled(level, opts.int("trainerLevels"), 2)
    } else {
        level
    }
}

pub fn touched(opts: &Opts, starters: Option<&[(u16, u16)]>) -> bool {
    opts.active("trainers")
        || opts.on("trainerLevels")
        || opts.on("fullyEvolvedAt")
        || opts.on("betterMovesets")
        || starters.is_some() && opts.on("rivalStarter")
}

pub fn extras() -> Extras {
    Extras {
        held: HELD_ITEMS.to_vec(),
        berries: BERRIES.to_vec(),
        ..Default::default()
    }
}

pub fn extras_note(run: &mut Run, extras: &Extras, doubles: usize, skipped: usize) {
    let mut parts = extras.parts(&run.opts);
    if doubles > 0 {
        parts.push(format!(
            "{doubles} dresseurs en combat double (phase expérimentale)"
        ));
    }
    if skipped > 0 {
        parts.push(format!(
            "{skipped} dresseurs laissés tels quels faute de place dans la ROM"
        ));
    }
    run.note(enlarged_note(parts, ""));
}

pub fn theme_text(theme: Option<u8>) -> String {
    match theme.and_then(super::fiche::type_name) {
        Some(name) => format!(" (type {name})"),
        None => String::new(),
    }
}
