use super::rom::Rom3;
use super::scan::class_names;
use crate::bytes::{part, put, put16, put32, put8, put_words, u16_at, u32_at, u8_at, words_at};
use crate::common::when;
use crate::error::{Res, RomError};
use crate::game::Game;
use crate::gba::{blank_runs, decode, pointer, GBA};
use crate::hardcore::{apply_cap, level_caps, Hardcore, AI_SMART};
use crate::pick::Set;
use crate::run::Run;
use crate::tables::gen3::BOSS_CLASSES3;
use crate::teams::{
    cat_of, enlarged_note, extras_wanted, fill_moves, harden, mon_text, new_moves, starter_line,
    theme_text, trainer_level, trainers_note, trainers_wanted, Cat, Cats, DrawnMon, Extras, Follow,
    Mon, TeamDraw,
};
use crate::{level_cap_ds, level_cap_gb, nature_gb};
use indexmap::IndexMap;
use std::collections::HashSet;

struct Trainer {
    flags: u8,
    class: usize,
    count: usize,
    team: usize,
}

impl Trainer {
    fn read(rom: &[u8], at: usize) -> Res<Self> {
        Ok(Self {
            flags: u8_at(rom, at)?,
            class: usize::from(u8_at(rom, at + 1)?),
            count: usize::from(u8_at(rom, at + 32)?),
            team: pointer(rom, at + 36)?,
        })
    }

    fn step(&self) -> usize {
        if self.flags & 1 != 0 {
            16
        } else {
            8
        }
    }

    fn moves_at(&self) -> usize {
        if self.flags & 2 != 0 {
            8
        } else {
            6
        }
    }
}

fn is_boss(name: &str) -> bool {
    let name = name.to_uppercase().replace('Î', "I").replace('É', "E");
    BOSS_CLASSES3.contains(&name.as_str())
}

fn name_of(classes: &[String], class: usize) -> &str {
    classes.get(class).map_or("", String::as_str)
}

pub fn categories(g: &Rom3, run: &Run) -> Res<Cats> {
    let classes = class_names(&g.rom);
    let lines = run.family.lines(g.t.starters);
    let mut out = Cats::new();
    for at in &g.trainers {
        let trainer = Trainer::read(&g.rom, *at)?;
        let mut rival = false;
        for k in 0..trainer.count {
            let s = g.species_at(trainer.team + trainer.step() * k + 4)?;
            rival |= lines.contains_key(&s);
        }
        let cat = if is_boss(name_of(&classes, trainer.class)) {
            Cat::Boss
        } else if rival {
            Cat::Important
        } else {
            Cat::Regular
        };
        out.insert(*at, cat);
    }
    Ok(out)
}

pub fn randomize_trainers(
    g: &mut Rom3,
    run: &mut Run,
    starters: Option<&[(u16, u16)]>,
) -> Res<Vec<String>> {
    let starters = starters.filter(|_| run.opts.on("rivalStarter"));
    if !trainers_wanted(&run.opts, starters) {
        return Ok(Vec::new());
    }
    let classes = class_names(&g.rom);
    let opts = run.opts.clone();
    let types = g.limits().types;
    let mut draw = TeamDraw::new(g, run)?;
    let mut new_lines = Vec::new();
    let mut old_lines = Default::default();
    if let Some(map) = starters {
        old_lines = run.family.lines(g.t.starters);
        for (_, new) in map {
            new_lines.push(starter_line(g, *new)?);
        }
    }
    let mut order: Vec<(usize, usize)> = (1..).zip(g.trainers.iter().copied()).collect();
    if opts.on("e4Unique") {
        let boss = |at: usize| {
            let class = u8_at(&g.rom, at + 1).map_or(255, usize::from);
            is_boss(name_of(&classes, class))
        };
        order.sort_by_key(|(_, at)| !boss(*at));
    }
    let (mut lines, mut count, mut rivals) = (Vec::new(), 0, 0);
    let mut done = HashSet::new();
    for (t, place) in order {
        let trainer = Trainer::read(&g.rom, place)?;
        if !done.insert(trainer.team) {
            continue;
        }
        let name = match classes.get(trainer.class) {
            Some(name) => name.clone(),
            None => format!("classe {}", trainer.class),
        };
        let important = is_boss(&name);
        let (source, theme) = draw.source(run, types, important);
        let (mut team, mut used, mut rival) = (Vec::new(), Set::new(), false);
        for at in (0..trainer.count).map(|k| trainer.team + trainer.step() * k) {
            let old = g.species_at(at + 4)?;
            let level = trainer_level(&opts, u8_at(&g.rom, at + 2)?);
            if opts.on("trainerLevels") {
                put16(&mut g.rom, at + 2, u16::from(level))?;
            }
            let follow = old_lines.get(&old).and_then(|(i, stage)| {
                let line: Vec<u16> = new_lines.get(*i).cloned()?;
                let stage = *stage;
                Some(Follow { line, stage })
            });
            rival |= follow.is_some();
            let mon = DrawnMon {
                old,
                level,
                follow,
                settled: false,
            };
            let new = draw.species(g, run, &source, &used, mon)?;
            draw.record(new, important, &mut used);
            if new != old {
                g.put_species(at + 4, new)?;
            }
            if trainer.flags & 1 != 0 {
                if let Some(moves) = new_moves(g, &opts, (old, new), level)? {
                    put_words(&mut g.rom, at + trainer.moves_at(), &moves)?;
                }
            }
            team.push(mon_text(run, old, new, level));
        }
        count += 1;
        rivals += usize::from(rival);
        if important || rival {
            let who = decode(&g.rom, place + 4, 12);
            let (theme, team) = (theme_text(theme), team.join(", "));
            lines.push(format!("  #{t} {name} {who}{theme} : {team}"));
        }
    }
    let better = opts.on("betterMovesets");
    let better = when(
        better,
        ", meilleures attaques (dresseurs à attaques choisies)",
    );
    let mut tail = better.to_string();
    if !old_lines.is_empty() {
        tail += &format!(", lignée des starters suivie ({rivals} équipes)");
    }
    run.note(trainers_note(&opts, &format!("{count} équipes"), &tail));
    Ok(lines)
}

fn read_team(g: &Rom3, trainer: &Trainer) -> Res<Vec<Mon>> {
    (0..trainer.count)
        .map(|k| {
            let raw = part(&g.rom, trainer.team + trainer.step() * k, trainer.step())?;
            let species = u16_at(raw, 4)?;
            let mut mon = Mon {
                s: g.dex.nat(species),
                raw: species,
                iv: u16_at(raw, 0)?,
                level: raw[2],
                ..Default::default()
            };
            if trainer.flags & 2 != 0 {
                mon.item = u16_at(raw, 6)?;
            }
            if trainer.flags & 1 != 0 {
                mon.moves = words_at(raw, trainer.moves_at(), 4)?.try_into().ok();
            }
            Ok(mon)
        })
        .collect()
}

fn write_team(mons: &[Mon], flags: u8) -> Res<Vec<u8>> {
    let mut out = Vec::new();
    for mon in mons {
        out.extend(mon.iv.to_le_bytes());
        out.extend([mon.level, nature_gb::mark(mon.nature, mon.ability)?]);
        out.extend(mon.raw.to_le_bytes());
        let item = if flags & 2 != 0 { mon.item } else { 0 };
        let moves = crate::bytes::pack16(&mon.four());
        match flags & 3 {
            3 => {
                out.extend(item.to_le_bytes());
                out.extend(moves);
            }
            1 => {
                out.extend(moves);
                out.extend([0, 0]);
            }
            _ => out.extend(item.to_le_bytes()),
        }
    }
    Ok(out)
}

fn free_space(rom: &[u8], size: usize) -> Option<usize> {
    let mut best = (0, 0);
    for run in blank_runs(rom) {
        if run.0 > best.0 {
            best = run;
        }
    }
    let at = (best.1 + 0x1003) & !3;
    (at + size <= best.0 + best.1).then_some(at)
}

struct Team {
    at: usize,
    room: usize,
    owners: Vec<usize>,
    data: Vec<u8>,
    flags: u8,
    count: usize,
}

fn new_extras(g: &Rom3) -> Res<Extras> {
    let held = g.held_item_pool()?;
    let items = g.item_table()?;
    let pocket = |i: u16| u8_at(&g.rom, items + 44 * usize::from(i) + 26);
    let berry = pocket(133)?;
    let mut berries = Vec::new();
    for i in &held {
        if pocket(*i)? == berry {
            berries.push(*i);
        }
    }
    Ok(Extras {
        held,
        berries,
        ..Default::default()
    })
}

pub fn enlarge(g: &mut Rom3, run: &mut Run, cats: &Cats, mut hc: Option<&mut Hardcore>) -> Res<()> {
    let opts = run.opts.clone();
    let wanted = extras_wanted(&opts);
    if !wanted && hc.is_none() {
        return Ok(());
    }
    let classes = class_names(&g.rom);
    let mut extras = new_extras(g)?;
    let mut sharers = IndexMap::<usize, Vec<usize>>::new();
    for at in &g.trainers {
        let team = pointer(&g.rom, at + 36)?;
        sharers.entry(team).or_default().push(*at);
    }
    let mut teams = Vec::new();
    for (at, owners) in sharers {
        let Some(first) = owners.first().copied() else {
            continue;
        };
        let trainer = Trainer::read(&g.rom, first)?;
        let mut mons = read_team(g, &trainer)?;
        let cat = cat_of(cats, first);
        let raw_of = |s: u16| g.dex.internal(s);
        extras.enlarge(run, &mut mons, opts.int(&cat.key("extra")), raw_of)?;
        let mut flags = trainer.flags;
        if opts.on(&cat.key("items")) && !extras.held.is_empty() {
            flags |= 2;
            let berries = opts.on("itemsConsumable") && !extras.berries.is_empty();
            extras.give_items(run, &mut mons, berries)?;
        }
        if flags & 1 != 0 {
            fill_moves(g, &opts, &mut mons)?;
        }
        if let Some(hc) = hc.as_deref_mut() {
            let who = decode(&g.rom, first + 4, 12);
            let label = format!("{} {who}", name_of(&classes, trainer.class));
            harden(g, run, hc, cat, &mut mons, &label, raw_of)?;
            flags |= 3;
            for owner in &owners {
                let smart = u32_at(&g.rom, owner + 0x1C)? | AI_SMART;
                put32(&mut g.rom, owner + 0x1C, smart)?;
            }
        }
        teams.push(Team {
            at,
            room: trainer.step() * trainer.count,
            owners,
            data: write_team(&mons, flags)?,
            flags,
            count: mons.len(),
        });
    }
    let sizes = teams.iter().filter(|t| t.data.len() > t.room);
    let sizes: Vec<usize> = sizes.map(|t| t.data.len().next_multiple_of(4)).collect();
    let mut free = 0;
    if !sizes.is_empty() {
        let Some(at) = free_space(&g.rom, sizes.iter().sum()) else {
            run.note("Dresseurs : équipes NON modifiées (pas assez de place libre dans la ROM)");
            return Ok(());
        };
        free = at;
    }
    for team in teams {
        let mut to = team.at;
        if team.data.len() > team.room {
            to = free;
            free += team.data.len().next_multiple_of(4);
        }
        put(&mut g.rom, to, &team.data)?;
        for owner in team.owners {
            put8(&mut g.rom, owner, team.flags)?;
            put8(&mut g.rom, owner + 32, team.count as u8)?;
            put32(&mut g.rom, owner + 36, GBA + to as u32)?;
        }
    }
    if wanted {
        let tail = if sizes.is_empty() {
            String::new()
        } else {
            let moved = sizes.len();
            format!(" ; {moved} équipes déplacées dans l'espace libre de la ROM")
        };
        run.note(enlarged_note(extras.parts(&opts), &tail));
    }
    Ok(())
}

pub fn make_doubles(g: &mut Rom3, run: &mut Run) -> Res<()> {
    if !run.opts.on("doubleBattles") {
        return Ok(());
    }
    let mut count = 0;
    for at in &g.trainers {
        if u8_at(&g.rom, at + 32)? >= 2 && u8_at(&g.rom, at + 0x18)? == 0 {
            put8(&mut g.rom, at + 0x18, 1)?;
            count += 1;
        }
    }
    run.note(format!(
        "Combats doubles : {count} dresseurs de plus (ceux qui ont au moins 2 Pokémon) (phase expérimentale)"
    ));
    Ok(())
}

pub fn level_cap(g: &mut Rom3, run: &mut Run) -> Res<()> {
    let game = level_cap_gb::game_of(&g.key).ok_or(RomError::Truncated)?;
    let steps = level_cap_ds::steps(game).unwrap_or(&[]);
    let caps = level_caps(steps, |t| {
        let at = g.trainers.get(t).ok_or(RomError::Truncated)?;
        let trainer = Trainer::read(&g.rom, *at)?;
        let mut top = 0;
        for k in 0..trainer.count {
            top = top.max(u8_at(&g.rom, trainer.team + trainer.step() * k + 2)?);
        }
        Ok(top)
    })?;
    apply_cap(&mut run.log, |log| {
        level_cap_gb::patch(&mut g.rom, game, &caps, log)
    });
    Ok(())
}
