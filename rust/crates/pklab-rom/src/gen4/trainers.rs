use super::rom::Rom4;
use crate::bytes::{put16, put32, put8, put_words, u16_at, u32_at, u8_at, words_at};
use crate::common::when;
use crate::error::Res;
use crate::game::Game;
use crate::hardcore::{apply_cap, level_caps, Hardcore, AI_SMART};
use crate::nds::narc::{spans, Narc};
use crate::nds::text::Messages;
use crate::nds::{replace_file, Span};
use crate::pick::Set;
use crate::run::Run;
use crate::tables::common::{BERRIES, HELD_ITEMS};
use crate::teams::{
    cat_of, enlarged_note, extras_wanted, fill_moves, harden, is_boss_class, mon_text, new_moves,
    starter_line, theme_text, trainer_level, trainers_note, trainers_wanted, Cat, Cats, DrawnMon,
    Extras, Follow, Mon, TeamDraw,
};
use crate::{level_cap_ds, nature_ds};

const SPECIES: u16 = 0x3FF;

struct Trainer {
    at: usize,
    size: usize,
    flags: u8,
    class: usize,
    count: usize,
    seal: usize,
}

impl Trainer {
    fn read(g: &Rom4, span: Option<&Span>) -> Res<Option<Self>> {
        let Some((start, end)) = span.filter(|(s, e)| *e >= s + 4) else {
            return Ok(None);
        };
        Ok(Some(Self {
            at: *start,
            size: end - start,
            flags: u8_at(&g.rom, *start)?,
            class: usize::from(u8_at(&g.rom, start + 1)?),
            count: usize::from(u8_at(&g.rom, start + 3)?),
            seal: 2 * usize::from(g.p.seal),
        }))
    }

    fn moves_at(&self) -> usize {
        6 + usize::from(self.flags & 2)
    }

    fn mon_size(&self) -> usize {
        self.moves_at() + 8 * usize::from(self.flags & 1) + self.seal
    }
}

pub fn class_bank<'a>(
    run: &Run,
    members: impl Iterator<Item = &'a Vec<u8>>,
    short: bool,
) -> Option<(usize, Vec<String>)> {
    let title = |n: &String| matches!(n.as_str(), "Conseil 4" | "Elite Four");
    let names = members.map(|m| Some(Messages::parse(m).ok()?.names(&run.res.charmap)));
    let mut banks = names.enumerate().filter_map(|(i, n)| Some((i, n?)));
    banks.find(|(_, names)| {
        (60..=200).contains(&names.len())
            && names.iter().any(title)
            && (!short || names.iter().all(|n| n.chars().count() < 30))
    })
}

fn class_names(g: &Rom4, run: &Run) -> Vec<String> {
    let narc = Narc::open(&g.rom, g.p.msg).ok();
    let bank = narc.and_then(|n| class_bank(run, n.members.iter(), true));
    bank.map(|(_, names)| names).unwrap_or_default()
}

fn name_of(classes: &[String], class: usize) -> &str {
    classes.get(class).map_or("", String::as_str)
}

fn is_boss(name: &str) -> bool {
    is_boss_class(name) || name.starts_with("Champion")
}

fn trainers(g: &Rom4) -> Res<Vec<(usize, Trainer, Span)>> {
    let (data, teams) = (spans(&g.rom, g.p.trdata)?, spans(&g.rom, g.p.trpoke)?);
    let mut out = Vec::new();
    for (t, (span, team)) in data.iter().zip(teams).enumerate().skip(1) {
        if let Some(trainer) = Trainer::read(g, Some(span))? {
            out.push((t, trainer, team));
        }
    }
    Ok(out)
}

pub fn categories(g: &Rom4, run: &Run) -> Res<Cats> {
    let classes = class_names(g, run);
    let lines = run.family.lines(g.starters);
    let mut out = Cats::new();
    for (t, trainer, (start, end)) in trainers(g)? {
        let size = trainer.mon_size();
        let mut rival = false;
        for at in (0..trainer.count).map(|k| start + k * size) {
            if at + size <= end {
                rival |= lines.contains_key(&(u16_at(&g.rom, at + 4)? & SPECIES));
            }
        }
        let cat = if is_boss(name_of(&classes, trainer.class)) {
            Cat::Boss
        } else if rival {
            Cat::Important
        } else {
            Cat::Regular
        };
        out.insert(t, cat);
    }
    Ok(out)
}

pub fn randomize_trainers(
    g: &mut Rom4,
    run: &mut Run,
    starters: Option<&[(u16, u16)]>,
) -> Res<Vec<String>> {
    let starters = starters.filter(|_| run.opts.on("rivalStarter"));
    if !trainers_wanted(&run.opts, starters) {
        return Ok(Vec::new());
    }
    let opts = run.opts.clone();
    let types = g.limits().types;
    let (mut old_lines, mut new_lines) = (Default::default(), Vec::new());
    if let Some(map) = starters {
        old_lines = run.family.lines(g.starters);
        for (_, new) in map {
            new_lines.push(starter_line(g, *new)?);
        }
    }
    let classes = class_names(g, run);
    let mut draw = TeamDraw::new(g, run)?;
    let mut order = trainers(g)?;
    if opts.on("e4Unique") {
        order.sort_by_key(|(_, x, _)| !is_boss(name_of(&classes, x.class)));
    }
    let (mut lines, mut count) = (Vec::new(), 0);
    for (t, trainer, (start, end)) in order {
        let size = trainer.mon_size();
        if trainer.count == 0 || end < start + trainer.count * size {
            continue;
        }
        let name = match classes.get(trainer.class) {
            Some(name) => name.clone(),
            None => format!("classe {}", trainer.class),
        };
        let important = is_boss(&name);
        let (source, theme) = draw.source(run, types, important);
        let (mut team, mut used) = (Vec::new(), Set::new());
        for at in (0..trainer.count).map(|k| start + k * size) {
            let old = u16_at(&g.rom, at + 4)? & SPECIES;
            let level = trainer_level(&opts, u8_at(&g.rom, at + 2)?);
            if opts.on("trainerLevels") {
                put16(&mut g.rom, at + 2, u16::from(level))?;
            }
            let follow = old_lines.get(&old).and_then(|(i, stage)| {
                let line: Vec<u16> = new_lines.get(*i).cloned()?;
                let stage = *stage;
                Some(Follow { line, stage })
            });
            let mon = DrawnMon {
                old,
                level,
                follow,
                settled: false,
            };
            let new = draw.species(g, run, &source, &used, mon)?;
            draw.record(new, important, &mut used);
            if new != old {
                put16(&mut g.rom, at + 4, new)?;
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
    let better = when(
        opts.on("betterMovesets"),
        ", meilleures attaques (dresseurs à attaques choisies)",
    );
    let followed = when(!old_lines.is_empty(), ", lignée des starters suivie");
    let tail = format!("{better}{followed}");
    run.note(trainers_note(&opts, &format!("{count} dresseurs"), &tail));
    Ok(lines)
}

fn read_team(raw: &[u8], trainer: &Trainer) -> Res<Vec<Mon>> {
    let size = trainer.mon_size();
    (0..trainer.count)
        .map(|k| {
            let at = k * size;
            let species = u16_at(raw, at + 4)?;
            let mut mon = Mon {
                s: species & SPECIES,
                raw: species,
                iv: u16::from(u8_at(raw, at)?),
                flags: u8_at(raw, at + 1)?,
                level: u8_at(raw, at + 2)?,
                ..Default::default()
            };
            if trainer.flags & 2 != 0 {
                mon.item = u16_at(raw, at + 6)?;
            }
            if trainer.flags & 1 != 0 {
                mon.moves = words_at(raw, at + trainer.moves_at(), 4)?.try_into().ok();
            }
            if trainer.seal != 0 {
                mon.extra = u16_at(raw, at + size - 2)?;
            }
            Ok(mon)
        })
        .collect()
}

fn write_team(mons: &[Mon], flags: u8, seal: bool, natures: Option<&str>) -> Res<Vec<u8>> {
    let mut out = Vec::new();
    for mon in mons {
        let mut head = vec![mon.iv as u8, mon.flags, mon.level, 0];
        head.extend(mon.raw.to_le_bytes());
        if let Some(key) = natures {
            nature_ds::write(&mut head, key, mon.nature, mon.ability)?;
        }
        if flags & 2 != 0 {
            head.extend(mon.item.to_le_bytes());
        }
        if flags & 1 != 0 {
            head.extend(crate::bytes::pack16(&mon.four()));
        }
        if seal {
            head.extend(mon.extra.to_le_bytes());
        }
        out.extend(head);
    }
    Ok(out)
}

pub fn enlarge(g: &mut Rom4, run: &mut Run, cats: &Cats, mut hc: Option<&mut Hardcore>) -> Res<()> {
    let opts = run.opts.clone();
    let wanted = extras_wanted(&opts);
    if !wanted && hc.is_none() {
        return Ok(());
    }
    let natures = hc.is_some() && nature_ds::patch(&mut g.rom, &g.key, &mut run.log);
    let classes = if hc.is_some() {
        class_names(g, run)
    } else {
        Vec::new()
    };
    let data = spans(&g.rom, g.p.trdata)?;
    let mut narc = Narc::open(&g.rom, g.p.trpoke)?;
    let real = |ids: &[u16]| ids.iter().copied().filter(|i| *i <= g.max_item()).collect();
    let mut extras = Extras {
        held: real(HELD_ITEMS),
        berries: real(BERRIES),
        ..Default::default()
    };
    for t in 1..data.len().min(narc.members.len()) {
        let Some(trainer) = Trainer::read(g, data.get(t))? else {
            continue;
        };
        let raw = narc.member(t)?;
        if trainer.count == 0 || raw.len() < trainer.count * trainer.mon_size() {
            continue;
        }
        let mut mons = read_team(raw, &trainer)?;
        let cat = cat_of(cats, t);
        extras.enlarge(run, &mut mons, opts.int(&cat.key("extra")), Ok)?;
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
        narc.set(t, write_team(&mons, flags, g.p.seal, key)?)?;
        put8(&mut g.rom, trainer.at, flags)?;
        put8(&mut g.rom, trainer.at + 3, mons.len() as u8)?;
    }
    let place = replace_file(&mut g.rom, g.p.trpoke, &narc.pack())?;
    if wanted {
        let parts = extras.parts(&opts);
        run.note(enlarged_note(parts, &format!(" ; fichier {place}")));
    }
    Ok(())
}

pub fn level_cap(g: &mut Rom4, run: &mut Run) -> Res<()> {
    let data = spans(&g.rom, g.p.trdata)?;
    let narc = Narc::open(&g.rom, g.p.trpoke)?;
    let steps = level_cap_ds::steps(&g.key).unwrap_or(&[]);
    let caps = level_caps(steps, |t| {
        let Some(trainer) = Trainer::read(g, data.get(t))? else {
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

pub fn count_doubles(g: &Rom4) -> Res<usize> {
    let mut count = 0;
    for (start, end) in spans(&g.rom, g.p.trdata)?.into_iter().skip(1) {
        let big = end >= start + 20 && u8_at(&g.rom, start + 3)? >= 2;
        count += usize::from(big && u32_at(&g.rom, start + 0x10)? == 0);
    }
    Ok(count)
}
