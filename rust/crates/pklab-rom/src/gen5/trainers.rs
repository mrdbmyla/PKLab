use super::rom::Rom5;
use crate::bytes::{put32, put8, put_words, u16_at, u32_at, u8_at, words_at};
use crate::common::when;
use crate::error::Res;
use crate::game::Game;
use crate::hardcore::{apply_cap, level_caps, Hardcore, AI_SMART};
use crate::nds::narc::{spans, Narc};
use crate::nds::text::names5;
use crate::nds::{replace_file, Span};
use crate::pick::Set;
use crate::run::Run;
use crate::tables::common::{BERRIES, HELD_ITEMS};
use crate::tables::gen5::STARTERS;
use crate::teams::{
    cat_of, enlarged_note, extras_wanted, fill_moves, harden, is_boss_class, mon_text, new_moves,
    theme_text, trainer_level, trainers_note, trainers_wanted, Cat, Cats, DrawnMon, Extras, Mon,
    TeamDraw,
};
use crate::{level_cap_ds, nature_ds};
use std::collections::HashMap;

struct Trainer {
    at: usize,
    size: usize,
    flags: u8,
    class: usize,
    count: usize,
}

impl Trainer {
    fn read(rom: &[u8], span: Option<&Span>) -> Res<Option<Self>> {
        let Some((start, end)) = span.filter(|(s, e)| *e >= s + 4) else {
            return Ok(None);
        };
        Ok(Some(Self {
            at: *start,
            size: end - start,
            flags: u8_at(rom, *start)?,
            class: usize::from(u8_at(rom, start + 1)?),
            count: usize::from(u8_at(rom, start + 3)?),
        }))
    }

    fn mon_size(&self) -> usize {
        self.moves_at() + if self.flags & 1 != 0 { 8 } else { 0 }
    }

    fn moves_at(&self) -> usize {
        if self.flags & 2 != 0 {
            10
        } else {
            8
        }
    }
}

fn class_names(g: &Rom5) -> Vec<String> {
    let read = || names5(Narc::open(&g.rom, g.p.text)?.member(g.p.classes)?);
    read().unwrap_or_default()
}

fn name_of(classes: &[String], class: usize) -> &str {
    classes.get(class).map_or("", String::as_str)
}

pub fn categories(g: &Rom5) -> Res<Cats> {
    let classes = class_names(g);
    let (data, teams) = (spans(&g.rom, g.p.trdata)?, spans(&g.rom, g.p.trpoke)?);
    let mut out = Cats::new();
    for (t, (span, team)) in data.iter().zip(&teams).enumerate().skip(1) {
        let Some(trainer) = Trainer::read(&g.rom, Some(span))? else {
            continue;
        };
        let size = trainer.mon_size();
        let mut rival = false;
        for k in 0..trainer.count {
            if team.0 + (k + 1) * size <= team.1 {
                let s = u16_at(&g.rom, team.0 + k * size + 4)?;
                rival |= (495..=503).contains(&s);
            }
        }
        let name = name_of(&classes, trainer.class);
        let cat = if is_boss_class(name) {
            Cat::Boss
        } else if rival || name == "Boss" {
            Cat::Important
        } else {
            Cat::Regular
        };
        out.insert(t, cat);
    }
    Ok(out)
}

fn evolution_line(g: &Rom5, first: u16) -> Res<Vec<u16>> {
    let (mut line, mut current) = (vec![first], first);
    while line.len() < 3 {
        let next = g.next_stages(current)?;
        let Some(next) = next.into_iter().find(|t| !line.contains(t)) else {
            break;
        };
        line.push(next);
        current = next;
    }
    Ok(line)
}

fn rival_line(g: &Rom5, run: &Run, starters: Option<&[(u16, u16)]>) -> Res<HashMap<u16, u16>> {
    let mut out = HashMap::new();
    if !run.opts.on("rivalStarter") {
        return Ok(out);
    }
    for first in STARTERS.iter().copied() {
        let new = starters.and_then(|map| crate::common::mapped(map, first));
        let line = match new {
            Some(new) => evolution_line(g, new)?,
            None => vec![first, first + 1, first + 2],
        };
        for stage in 0..3 {
            let new = line.get(stage).or(line.last()).copied().unwrap_or(first);
            out.insert(first + stage as u16, new);
        }
    }
    Ok(out)
}

pub fn randomize_trainers(
    g: &mut Rom5,
    run: &mut Run,
    starters: Option<&[(u16, u16)]>,
) -> Res<Vec<String>> {
    if !trainers_wanted(&run.opts) {
        return Ok(Vec::new());
    }
    let classes = class_names(g);
    let (data, teams) = (spans(&g.rom, g.p.trdata)?, spans(&g.rom, g.p.trpoke)?);
    let opts = run.opts.clone();
    let types = g.limits().types;
    let mut draw = TeamDraw::new(g, run)?;
    let line = rival_line(g, run, starters)?;
    let mut order = Vec::new();
    for t in 1..data.len().min(teams.len()) {
        if let Some(trainer) = Trainer::read(&g.rom, data.get(t))? {
            order.push((t, trainer));
        }
    }
    if opts.on("e4Unique") {
        order.sort_by_key(|(_, x)| !is_boss_class(name_of(&classes, x.class)));
    }
    let (mut lines, mut count, mut rival) = (Vec::new(), 0, 0);
    for (t, trainer) in order {
        let (size, (start, end)) = (trainer.mon_size(), teams[t]);
        if trainer.count == 0 || end < start + trainer.count * size {
            continue;
        }
        let name = match classes.get(trainer.class) {
            Some(name) => name.clone(),
            None => format!("classe {}", trainer.class),
        };
        let important = is_boss_class(&name);
        let (source, theme) = draw.source(run, types, important);
        let (mut team, mut used) = (Vec::new(), Set::new());
        for at in (0..trainer.count).map(|k| start + k * size) {
            let old = u16_at(&g.rom, at + 4)?;
            let level = trainer_level(&opts, u8_at(&g.rom, at + 2)?);
            put8(&mut g.rom, at + 2, level)?;
            let follow = line.get(&old).copied();
            rival += usize::from(follow.is_some());
            let mon = DrawnMon {
                old,
                level,
                follow,
                settled: false,
            };
            let new = draw.species(g, run, &source, &used, mon)?;
            draw.record(new, important, &mut used);
            if new != old {
                put_words(&mut g.rom, at + 4, &[new, 0])?;
            }
            if trainer.flags & 1 != 0 {
                if let Some(moves) = new_moves(g, &opts, (old, new), level)? {
                    put_words(&mut g.rom, at + trainer.moves_at(), &moves)?;
                }
            }
            team.push(mon_text(run, old, new, level));
        }
        count += 1;
        if important {
            let (theme, team) = (theme_text(theme), team.join(", "));
            lines.push(format!("  #{t} {name}{theme} : {team}"));
        }
    }
    let mut tail = when(
        opts.on("betterMovesets"),
        ", meilleures attaques (dresseurs à attaques choisies)",
    )
    .to_string();
    if opts.on("rivalStarter") {
        tail += &format!(", le rival garde la lignée du starter ({rival} Pokémon)");
    }
    run.note(trainers_note(&opts, &format!("{count} dresseurs"), &tail));
    Ok(lines)
}

fn read_team(raw: &[u8], trainer: &Trainer) -> Res<Vec<Mon>> {
    (0..trainer.count)
        .map(|k| {
            let at = k * trainer.mon_size();
            let species = u16_at(raw, at + 4)?;
            let mut mon = Mon {
                s: species,
                raw: species,
                iv: u16::from(u8_at(raw, at)?),
                flags: u8_at(raw, at + 1)?,
                level: u8_at(raw, at + 2)?,
                extra: u16::from(u8_at(raw, at + 3)?),
                form: u16_at(raw, at + 6)? & 0xFF,
                ..Default::default()
            };
            if trainer.flags & 2 != 0 {
                mon.item = u16_at(raw, at + 8)?;
            }
            if trainer.flags & 1 != 0 {
                let moves = words_at(raw, at + trainer.moves_at(), 4)?;
                mon.moves = moves.try_into().ok();
            }
            Ok(mon)
        })
        .collect()
}

fn write_team(mons: &[Mon], flags: u8, natures: Option<&str>) -> Res<Vec<u8>> {
    let mut out = Vec::new();
    for mon in mons {
        let mut head = vec![mon.iv as u8, mon.flags, mon.level, mon.extra as u8];
        head.extend(crate::bytes::pack16(&[mon.s, mon.form]));
        if let Some(key) = natures {
            nature_ds::write(&mut head, key, mon.nature, mon.ability)?;
        }
        if flags & 2 != 0 {
            head.extend(mon.item.to_le_bytes());
        }
        if flags & 1 != 0 {
            head.extend(crate::bytes::pack16(&mon.four()));
        }
        out.extend(head);
    }
    Ok(out)
}

pub fn enlarge(g: &mut Rom5, run: &mut Run, cats: &Cats, mut hc: Option<&mut Hardcore>) -> Res<()> {
    let opts = run.opts.clone();
    let doubles = opts.on("doubleBattles");
    let wanted = extras_wanted(&opts) || doubles;
    if !wanted && hc.is_none() {
        return Ok(());
    }
    let natures = hc.is_some() && nature_ds::patch(&mut g.rom, &g.key, &mut run.log);
    let classes = class_names(g);
    let data = spans(&g.rom, g.p.trdata)?;
    let mut narc = Narc::open(&g.rom, g.p.trpoke)?;
    let mut extras = Extras {
        held: HELD_ITEMS.to_vec(),
        berries: BERRIES.to_vec(),
        ..Default::default()
    };
    let mut pairs = 0;
    for t in 1..data.len().min(narc.members.len()) {
        let Some(trainer) = Trainer::read(&g.rom, data.get(t))? else {
            continue;
        };
        let raw = narc.member(t)?;
        let count = trainer.count;
        if count == 0 || raw.len() < count * trainer.mon_size() {
            continue;
        }
        let mut mons = read_team(raw, &trainer)?;
        let cat = cat_of(cats, t);
        let mut extra = opts.int(&cat.key("extra"));
        let double = doubles && u8_at(&g.rom, trainer.at + 2)? == 0;
        if double && count as i64 + extra < 2 {
            extra = 2 - count as i64;
        }
        extras.enlarge(run, &mut mons, extra, Ok)?;
        let mut flags = trainer.flags;
        if opts.on(&cat.key("items")) {
            flags |= 2;
            extras.give_items(run, &mut mons, opts.on("itemsConsumable"))?;
        }
        if flags & 1 != 0 {
            fill_moves(g, &opts, &mut mons)?;
        }
        if let Some(hc) = hc.as_deref_mut() {
            let label = format!("#{t} {}", name_of(&classes, trainer.class));
            harden(g, run, hc, cat, &mut mons, &label, Ok)?;
            flags |= 3;
            if trainer.size >= 16 {
                let smart = u32_at(&g.rom, trainer.at + 12)? | AI_SMART;
                put32(&mut g.rom, trainer.at + 12, smart)?;
            }
        }
        let key = natures.then_some(g.key.as_str());
        narc.set(t, write_team(&mons, flags, key)?)?;
        put8(&mut g.rom, trainer.at, flags)?;
        put8(&mut g.rom, trainer.at + 3, mons.len() as u8)?;
        if double && mons.len() >= 2 {
            put8(&mut g.rom, trainer.at + 2, 1)?;
            pairs += 1;
        }
    }
    let place = replace_file(&mut g.rom, g.p.trpoke, &narc.pack())?;
    let mut parts = extras.parts(&opts);
    if pairs > 0 {
        parts.push(format!(
            "{pairs} dresseurs en combat double (phase expérimentale)"
        ));
    }
    if wanted {
        run.note(enlarged_note(parts, &format!(" ; fichier {place}")));
    }
    Ok(())
}

pub fn level_cap(g: &mut Rom5, run: &mut Run) -> Res<()> {
    let data = spans(&g.rom, g.p.trdata)?;
    let narc = Narc::open(&g.rom, g.p.trpoke)?;
    let steps = level_cap_ds::steps(&g.key).unwrap_or(&[]);
    let caps = level_caps(steps, |t| {
        let Some(trainer) = Trainer::read(&g.rom, data.get(t))? else {
            return Ok(0);
        };
        let mut top = 0;
        for k in 0..trainer.count {
            top = top.max(u8_at(narc.member(t)?, k * trainer.mon_size() + 2)?);
        }
        Ok(top)
    })?;
    apply_cap(&mut run.log, |log| {
        level_cap_ds::patch(&mut g.rom, &g.key, &caps, log)
    });
    Ok(())
}
