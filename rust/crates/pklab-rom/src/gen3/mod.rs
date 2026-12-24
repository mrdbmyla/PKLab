pub mod events;
pub mod items;
pub mod moves;
pub mod rom;
pub mod scan;
pub mod starters;
pub mod trainers;
pub mod tweaks;
pub mod wild;

use crate::common::{
    randomize_evolutions, randomize_learnsets, randomize_moves, randomize_personal, tm_compat_after,
};
use crate::error::{Res, RomError};
use crate::hardcore::{boss_ids, Hardcore};
use crate::report::Sections;
use crate::run::Run;
use crate::tables::gen3::GEN3_UNSUPPORTED;
use crate::teams::mark_bosses;
use crate::{level_cap_ds, level_cap_gb, nature_gb};
use rom::Rom3;

pub fn randomize(g: &mut Rom3, run: &mut Run) -> Res<Sections> {
    randomize_moves(g, run)?;
    randomize_personal(g, run)?;
    run.refresh_bst(g)?;
    let evolutions = randomize_evolutions(g, run, Some(3))?;
    randomize_learnsets(g, run)?;
    let starters = starters::randomize_starters(g, run)?;
    if let Some(map) = starters.as_deref().filter(|_| run.opts.on("starterText")) {
        starters::write_text(g, run, map)?;
    }
    let wild = wild::randomize_wild(g, run)?;
    g.find_trainers();
    let mut cats = trainers::categories(g, run)?;
    let mut trainer_lines = trainers::randomize_trainers(g, run, starters.as_deref())?;
    let tms = moves::randomize_tms(g, run)?;
    tm_compat_after(g, run, tms.as_ref())?;
    moves::randomize_tutors(g, run)?;
    let gifts = events::randomize_events(g, run)?;
    tweaks::shuffle_names(g, run)?;
    let game = level_cap_gb::game_of(&g.key).ok_or(RomError::Truncated)?;
    let mut hardcore = None;
    if run.opts.on("hardcore") {
        let ids = boss_ids(level_cap_ds::steps(game).unwrap_or(&[])).into_iter();
        let places = ids.map(|t| g.trainers.get(t).copied().ok_or(RomError::Truncated));
        mark_bosses(&mut cats, &places.collect::<Res<_>>()?);
        hardcore = Some(Hardcore::new(g, run, 3, tms.as_ref())?);
    }
    trainers::enlarge(g, run, &cats, hardcore.as_mut())?;
    if let Some(hc) = &hardcore {
        trainer_lines.extend(hc.report(&mut run.log, &[]));
        nature_gb::patch(&mut g.rom, game, &mut run.log);
    }
    trainers::make_doubles(g, run)?;
    tweaks::apply_tweaks(g, run)?;
    if run.opts.on("levelCap") {
        trainers::level_cap(g, run)?;
    }
    run.note_skipped("3G", GEN3_UNSUPPORTED);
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
