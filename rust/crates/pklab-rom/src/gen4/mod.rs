pub mod events;
pub mod items;
pub mod moves;
pub mod rom;
pub mod starters;
pub mod trainers;
pub mod tweaks;
pub mod wild;

use crate::common::{
    randomize_evolutions, randomize_learnsets, randomize_moves, randomize_personal, tm_compat_after,
};
use crate::error::Res;
use crate::hardcore::{boss_ids, Hardcore};
use crate::level_cap_ds;
use crate::report::Sections;
use crate::run::Run;
use crate::teams::mark_bosses;
use rom::Rom4;

pub fn randomize(g: &mut Rom4, run: &mut Run) -> Res<Sections> {
    randomize_moves(g, run)?;
    randomize_personal(g, run)?;
    run.refresh_bst(g)?;
    let evolutions = randomize_evolutions(g, run, None)?;
    randomize_learnsets(g, run)?;
    let wild = wild::randomize_wild(g, run)?;
    let starters = starters::randomize_starters(g, run)?;
    let mut cats = trainers::categories(g, run)?;
    let mut trainer_lines = trainers::randomize_trainers(g, run, starters.as_deref())?;
    let tms = moves::randomize_tms(g, run)?;
    tm_compat_after(g, run, tms.as_ref())?;
    moves::randomize_tutors(g, run, tms.as_ref())?;
    let gifts = events::randomize_events(g, run)?;
    tweaks::shuffle_names(g, run)?;
    let mut hardcore = None;
    if run.opts.on("hardcore") {
        let steps = level_cap_ds::steps(&g.key).unwrap_or(&[]);
        mark_bosses(&mut cats, &boss_ids(steps));
        hardcore = Some(Hardcore::new(g, run, 4, tms.as_ref())?);
    }
    trainers::enlarge(g, run, &cats, hardcore.as_mut())?;
    if let Some(hc) = &hardcore {
        trainer_lines.extend(hc.report(&mut run.log, &[]));
    }
    tweaks::make_doubles(g, run)?;
    if run.opts.on("levelCap") {
        trainers::level_cap(g, run)?;
    }
    tweaks::apply_options(g, run)?;
    Ok(Sections {
        evolutions,
        tms,
        starters,
        trainers: trainer_lines,
        gifts,
        wild,
        ..Default::default()
    })
}
