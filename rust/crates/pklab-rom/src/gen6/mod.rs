pub mod events;
pub mod rom;
pub mod trainers;
pub mod wild;

use crate::ctr::garc::Changes;
use crate::ctr::{self, items, names, Cart, Made};
use crate::error::Res;
use crate::hardcore::Hardcore;
use crate::nature_ctr;
use crate::run::Run;
use crate::tables::ctr::UNSUPPORTED6;
use events::Texts;
use rom::{Rom6, FIELD, SELECT};
use std::collections::BTreeSet;

fn write_texts(
    g: &Rom6,
    cart: &mut Cart,
    run: &mut Run,
    starters: Option<&[(u16, u16)]>,
) -> Res<()> {
    let (named, wanted) = names::files(cart.family, &run.opts)?;
    let starters = starters.filter(|_| run.opts.on("starterText"));
    let mut paths: BTreeSet<String> = named.iter().cloned().collect();
    if starters.is_some() {
        let more = events::starter_paths(&g.p.starter_text);
        paths.extend(more.into_iter().map(String::from));
    }
    let mut texts = Texts::new();
    for path in paths {
        if cart.fs.files.contains_key(&path) {
            let garc = cart.garc(&path)?;
            texts.insert(path, (garc, Changes::new()));
        }
    }
    if !named.is_empty() {
        let mut sources = names::Sources::new();
        for path in &named {
            if let Some((garc, _)) = texts.get(path) {
                let files = wanted.iter().filter(|i| **i < garc.len());
                let files = files.map(|i| (*i, garc.get(*i).to_vec())).collect();
                sources.insert(path.clone(), files);
            }
        }
        for (path, i, data) in names::shuffle(&sources, cart.family, run)? {
            texts[&path].1.insert(i, data);
        }
    }
    if let Some(map) = starters {
        events::write_starter_text(g, cart, &mut texts, map, run)?;
    }
    for (path, (garc, changes)) in texts.iter().filter(|(_, t)| !t.1.is_empty()) {
        cart.place(path, garc.build(changes)?, false)?;
    }
    Ok(())
}

pub fn randomize(g: &mut Rom6, cart: &mut Cart, run: &mut Run, made: &mut Made) -> Res<()> {
    let (field, select) = (g.field.clone(), g.select.clone());
    ctr::core(&mut g.d, cart, run, made)?;
    made.starters = events::randomize_starters(g, run)?;
    let (zones, wild) = wild::randomize_wild(g, run)?;
    made.wild = wild;
    let starters = made.starters.as_deref();
    let (mut teams, lines) = trainers::randomize_trainers(g, run, starters)?;
    made.trainers = lines;
    let mut hardcore = None;
    if run.opts.on("hardcore") {
        let mut hc = Hardcore::new(&g.d, run, 6, made.labels.as_ref())?;
        hc.brain.forms = g.d.forms();
        hardcore = Some(hc);
    }
    let room = cart.fs.entry(g.p.tr_poke)?.size as usize;
    let data = trainers::randomize_extras(g, run, &mut teams, room, hardcore.as_mut())?;
    if let Some(hc) = &hardcore {
        made.trainers.extend(hc.report(&mut run.log, &[]));
    }
    made.gifts = events::randomize_gifts(g, run)?;
    made.statics = events::randomize_statics(g, run)?;
    made.trades = events::randomize_trades(g, cart, run, &mut made.ips)?;
    if run.opts.on("levelCap") {
        let cap = trainers::level_cap(g, cart.code()?, run, &teams, &data)?;
        made.ips.extend(cap);
    }
    if hardcore.is_some() {
        let natures = nature_ctr::patch(cart.code()?, cart.family, &mut run.log);
        made.ips.extend(natures);
    }
    if run.opts.active("fieldItems") {
        let scripts = cart.garc(g.p.scripts)?;
        let (changes, lines) = items::randomize_scripts(&scripts, cart.family, run)?;
        made.items = lines;
        if !changes.is_empty() {
            cart.place(g.p.scripts, scripts.build(&changes)?, false)?;
        }
    }
    let moves = g.d.shared.moves;
    let archives = [
        (g.p.zones, &g.zones, zones),
        (g.p.tr_poke, &g.tr_poke, teams),
        (g.p.tr_data, &g.tr_data, data),
        (g.p.evolution, &g.evo, g.d.evo_changes()),
        (g.p.personal, &g.personal, g.d.personal_changes()),
        (moves, &g.moves, g.d.move_changes()),
        (g.p.learnsets, &g.learn, g.d.learn_changes()),
    ];
    for (name, garc, mut changes) in archives {
        changes.retain(|i, new| garc.get(*i) != new.as_slice());
        if !changes.is_empty() {
            let may_grow = hardcore.is_some() && name == g.p.tr_poke;
            cart.place(name, garc.build(&changes)?, may_grow)?;
        }
    }
    for (name, old, new) in [(FIELD, field, &g.field), (SELECT, select, &g.select)] {
        if old != *new {
            cart.place(name, new.clone(), false)?;
        }
    }
    run.note_skipped("6G", UNSUPPORTED6);
    ctr::native_tweaks(run);
    write_texts(g, cart, run, made.starters.as_deref())
}
