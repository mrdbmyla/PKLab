pub mod events;
pub mod items;
pub mod moves;
pub mod quant;
pub mod rom;
pub mod starters;
pub mod trainers;
pub mod wild;

use crate::common::{
    randomize_evolutions, randomize_learnsets, randomize_moves, randomize_personal, tm_compat_after,
};
use crate::error::Res;
use crate::hardcore::{boss_ids, Forms, Hardcore};
use crate::level_cap_ds;
use crate::report::Sections;
use crate::run::Run;
use rom::Rom5;

pub fn randomize(g: &mut Rom5, run: &mut Run) -> Res<Sections> {
    randomize_moves(g, run)?;
    randomize_personal(g, run)?;
    run.refresh_bst(g)?;
    let evolutions = randomize_evolutions(g, run, None)?;
    randomize_learnsets(g, run)?;
    g.snapshot()?;
    let tms = moves::randomize_tms(g, run)?;
    tm_compat_after(g, run, tms.as_ref())?;
    moves::randomize_tutors(g, run, tms.as_ref())?;
    let starters = starters::randomize_starters(g, run)?;
    let wild = wild::randomize_wild(g, run)?;
    let mut cats = trainers::categories(g)?;
    let mut trainer_lines = trainers::randomize_trainers(g, run, starters.as_deref())?;
    let mut hardcore = None;
    if run.opts.on("hardcore") {
        let mut hc = Hardcore::new(g, run, 5, tms.as_ref())?;
        hc.brain.forms = Forms::read(&g.personal_entries(), g.form_limit());
        let steps = level_cap_ds::steps(&g.key).unwrap_or(&[]);
        crate::teams::mark_bosses(&mut cats, &boss_ids(steps));
        hardcore = Some(hc);
    }
    trainers::enlarge(g, run, &cats, hardcore.as_mut())?;
    if let Some(hc) = &hardcore {
        trainer_lines.extend(hc.report(&mut run.log, &[]));
    }
    starters::write_texts(g, run, starters.as_deref())?;
    let trades = events::randomize_trades(g, run)?;
    let statics = events::randomize_statics(g, run)?;
    let mut gifts = events::randomize_gifts(g, run)?;
    gifts.extend(events::randomize_fossils_eggs(g, run)?);
    let field_items = items::randomize_field_items(g, run)?;
    items::randomize_shops(g, run)?;
    if run.opts.on("levelCap") {
        trainers::level_cap(g, run)?;
    }
    for (key, name) in [
        ("runIndoors", "Course en intérieur"),
        ("startShoes", "Chaussures dès le début"),
        ("fastText", "Texte rapide"),
    ] {
        if run.opts.on(key) {
            run.note(format!("{name} : NON appliqué (code non localisé en 5G)"));
        }
    }
    Ok(Sections {
        evolutions,
        tms,
        starters,
        trainers: trainer_lines,
        gifts,
        items: field_items,
        statics,
        trades,
        wild,
        ready: None,
    })
}
