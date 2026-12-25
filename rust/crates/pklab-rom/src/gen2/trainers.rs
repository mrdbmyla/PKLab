use super::rom::Rom2;
use super::starters::{byte_species, line_of};
use super::wild::scaled;
use crate::bytes::{put, put8, u8_at};
use crate::common::mapped;
use crate::error::{Res, RomError};
use crate::game::Game;
use crate::pick::Set;
use crate::run::Run;
use crate::tables::gen2::{BOSS_CLASSES, RIVAL_CLASSES, STARTERS2};
use crate::teams::{mon_text, theme_text, trainers_note, Cat, DrawnMon, Follow, TeamDraw};
use std::collections::HashMap;

pub fn category(class: usize) -> Cat {
    if BOSS_CLASSES.contains(&class) {
        Cat::Boss
    } else if RIVAL_CLASSES.contains(&class) {
        Cat::Important
    } else {
        Cat::Regular
    }
}

pub fn titled(name: &str, class: usize) -> String {
    if name.is_empty() {
        return format!("classe {class}");
    }
    let mut inside = false;
    let letter = |c: char| {
        let shown = if inside {
            c.to_ascii_lowercase()
        } else {
            c.to_ascii_uppercase()
        };
        inside = c.is_alphabetic();
        shown
    };
    name.chars().map(letter).collect()
}

struct Rival {
    old: HashMap<u16, (usize, usize)>,
    new: Vec<Vec<u16>>,
}

impl Rival {
    fn read(g: &Rom2, map: &[(u16, u16)]) -> Res<Self> {
        let (mut old, mut new) = (HashMap::new(), Vec::new());
        for (i, s) in STARTERS2.iter().enumerate() {
            for (stage, x) in line_of(g, *s)?.into_iter().enumerate() {
                old.insert(x, (i, stage));
            }
            new.push(line_of(g, mapped(map, *s).ok_or(RomError::Truncated)?)?);
        }
        Ok(Self { old, new })
    }

    fn follow(&self, old: u16) -> Option<Follow> {
        let (i, stage) = *self.old.get(&old)?;
        let line = self.new.get(i)?.clone();
        Some(Follow { line, stage })
    }
}

struct Team {
    class: usize,
    name: String,
    mons: Vec<(usize, Option<usize>)>,
}

pub fn randomize_trainers(
    g: &mut Rom2,
    run: &mut Run,
    starters: Option<&[(u16, u16)]>,
) -> Res<Vec<String>> {
    let opts = run.opts.clone();
    let starters = starters.filter(|_| opts.on("rivalStarter"));
    let keys = [
        "trainerLevels",
        "fullyEvolvedAt",
        "betterMovesets",
        "evolveByLevel",
    ];
    if !opts.active("trainers") && !keys.iter().any(|k| opts.on(k)) && starters.is_none() {
        return Ok(Vec::new());
    }
    let types = g.limits().types;
    let percent = opts.int("trainerLevels");
    let mut draw = TeamDraw::new(g, run)?;
    let rival = starters.map(|map| Rival::read(g, map)).transpose()?;
    let mut teams = Vec::new();
    for (class, group) in (1..).zip(&g.trainers.groups) {
        teams.extend(group.iter().map(|t| Team {
            class,
            name: t.name.clone(),
            mons: t.mons.iter().map(|m| (m.at, m.moves)).collect(),
        }));
    }
    if opts.on("e4Unique") {
        teams.sort_by_key(|t| category(t.class) != Cat::Boss);
    }
    let (mut lines, mut rivals, count) = (Vec::new(), 0, teams.len());
    for team in teams {
        let important = category(team.class) == Cat::Boss;
        let follower = rival
            .as_ref()
            .filter(|_| RIVAL_CLASSES.contains(&team.class));
        let (source, theme) = draw.source(run, types, important);
        let (mut shown, mut used, mut settled) = (Vec::new(), Set::new(), false);
        for (at, moves_at) in team.mons {
            let old = byte_species(&g.rom, at + 1)?;
            let mut level = u8_at(&g.rom, at)?;
            if percent != 0 {
                level = scaled(level, percent);
                put8(&mut g.rom, at, level)?;
            }
            let follow = follower.and_then(|r| r.follow(old));
            settled |= follow.is_some();
            let mon = DrawnMon {
                old,
                level,
                follow,
                settled,
            };
            let new = draw.species(g, run, &source, &used, mon)?;
            draw.record(new, important, &mut used);
            put8(&mut g.rom, at + 1, new as u8)?;
            let relearn = new != old || opts.on("betterMovesets") || percent != 0;
            if let Some(at) = moves_at.filter(|_| relearn) {
                let moves = g.moves_at(new, level)?.map(|m| m as u8);
                put(&mut g.rom, at, &moves)?;
            }
            shown.push(mon_text(run, old, new, level));
        }
        rivals += usize::from(settled);
        if important || settled {
            let unnamed = matches!(team.name.as_str(), "" | "?");
            let label = if RIVAL_CLASSES.contains(&team.class) && unnamed {
                "Rival".to_string()
            } else {
                titled(&team.name, team.class)
            };
            let (theme, shown) = (theme_text(theme), shown.join(", "));
            lines.push(format!("  {label}{theme} : {shown}"));
        }
    }
    let tail = if rival.is_some() {
        format!(", lignée des starters suivie par le rival ({rivals} équipes)")
    } else {
        String::new()
    };
    run.note(trainers_note(&opts, &format!("{count} équipes"), &tail));
    Ok(lines)
}
