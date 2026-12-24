pub mod events;
pub mod rom;
pub mod trainers;
pub mod wild;

use crate::bytes::part_mut;
use crate::ctr::garc::{Changes, GarcFile};
use crate::ctr::{self, items, names, romfs, Cart, Made};
use crate::error::{Res, RomError};
use crate::hardcore::{Hardcore, AI_SMART};
use crate::nature_ctr;
use crate::run::Run;
use crate::tables::ctr::UNSUPPORTED7;
use rom::{Rom7, SHOP};
use std::collections::BTreeSet;

fn write_trainers(
    g: &Rom7,
    cart: &mut Cart,
    teams: Changes,
    counts: &trainers::Counts,
    hard: bool,
) -> Res<()> {
    let mut touched: BTreeSet<usize> = counts.keys().copied().collect();
    if hard {
        touched.extend(teams.keys());
    }
    for i in touched {
        let mut data = g.tr_data.get(i).to_vec();
        if let Some(count) = counts.get(&i) {
            part_mut(&mut data, 3, 1)?[0] = *count;
        }
        if let Some(flags) = data.get_mut(0xC).filter(|_| hard) {
            *flags |= AI_SMART as u8;
        }
        g.tr_data_file.patch(&mut cart.disk, i, data)?;
    }
    if counts.is_empty() {
        for (i, team) in teams {
            g.tr_poke_file.patch(&mut cart.disk, i, team)?;
        }
        return Ok(());
    }
    let mut whole: Changes = g.teams.iter().cloned().enumerate().collect();
    whole.extend(teams);
    romfs::put(&mut cart.disk, g.p.tr_poke, g.tr_poke.build(&whole)?)?;
    Ok(())
}

fn write_names(cart: &mut Cart, run: &mut Run) -> Res<()> {
    let (paths, wanted) = names::files(cart.family, &run.opts)?;
    if paths.is_empty() {
        return Ok(());
    }
    let (mut files, mut sources) = (Vec::new(), names::Sources::new());
    for path in paths.iter().filter(|p| cart.fs.files.contains_key(*p)) {
        let file = GarcFile::open(&cart.disk, &cart.fs, path)?;
        let mut texts = Vec::new();
        for i in wanted.iter().filter(|i| **i < file.len()) {
            texts.push((*i, file.read(&cart.disk, *i)?.unwrap_or_default()));
        }
        sources.insert(path.clone(), texts);
        files.push(file);
    }
    for (path, i, data) in names::shuffle(&sources, cart.family, run)? {
        let file = files.iter().find(|f| f.name == path);
        file.ok_or(RomError::Truncated)?
            .patch(&mut cart.disk, i, data)?;
    }
    Ok(())
}

pub fn randomize(g: &mut Rom7, cart: &mut Cart, run: &mut Run, made: &mut Made) -> Res<()> {
    let before = [g.gifts.clone(), g.statics.clone(), g.trades.clone()];
    ctr::core(&mut g.d, cart, run, made)?;
    made.starters = events::randomize_starters(g, run)?;
    let (areas, wild) = wild::randomize_wild(g, run)?;
    made.wild = wild;
    let starters = made.starters.as_deref();
    let (mut teams, lines) = trainers::randomize_trainers(g, run, starters)?;
    made.trainers = lines;
    let mut hardcore = None;
    if run.opts.on("hardcore") {
        let mut hc = Hardcore::new(&g.d, run, 7, made.labels.as_ref())?;
        hc.brain.forms = g.d.forms();
        hardcore = Some(hc);
    }
    let counts = trainers::randomize_extras(g, run, &mut teams, hardcore.as_mut())?;
    if let Some(hc) = &hardcore {
        made.trainers.extend(hc.report(&mut run.log, &[]));
        nature_ctr::patch(&[], cart.family, &mut run.log);
    }
    if run.opts.on("levelCap") {
        let cap = trainers::level_cap(g, cart.code()?, run, &teams, &counts)?;
        made.ips.extend(cap);
    }
    made.gifts = events::randomize_gifts(g, run)?;
    made.statics = events::randomize_statics(g, run)?;
    made.trades = events::randomize_trades(g, run)?;
    let (ground, lines) = wild::randomize_ground(g, cart, run)?;
    made.items = lines;
    let shops = items::randomize_shops(&g.shop, cart.family, run)?;
    if let Some(map) = made
        .starters
        .as_deref()
        .filter(|_| run.opts.on("starterText"))
    {
        events::write_starter_text(g, cart, map, run)?;
    }
    for (i, data) in areas.into_iter().chain(ground) {
        g.areas.patch(&mut cart.disk, i, data)?;
    }
    write_trainers(g, cart, teams, &counts, hardcore.is_some())?;
    let after = [&g.gifts, &g.statics, &g.trades];
    for ((i, old), new) in [0, 1, 4].into_iter().zip(before).zip(after) {
        if old != *new {
            g.statics_file.patch(&mut cart.disk, i, new.clone())?;
        }
    }
    if !shops.is_empty() {
        let shop = cart.fs.entry(SHOP)?.at;
        for (at, data) in shops {
            cart.disk.write(shop + at as u64, data);
        }
    }
    for (file, changes) in [
        (&g.evo, g.d.evo_changes()),
        (&g.personal, g.d.personal_changes()),
        (&g.moves, g.d.move_changes()),
        (&g.learn, g.d.learn_changes()),
    ] {
        for (i, data) in changes {
            file.patch(&mut cart.disk, i, data)?;
        }
    }
    run.note_skipped("7G", UNSUPPORTED7);
    ctr::native_tweaks(run);
    write_names(cart, run)
}
