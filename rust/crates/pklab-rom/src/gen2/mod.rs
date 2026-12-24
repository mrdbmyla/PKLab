pub mod data;
pub mod events;
pub mod extras;
pub mod items;
pub mod maps;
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
use crate::hardcore::Hardcore;
use crate::level_cap_gb::fix_checksum;
use crate::report::{Ready, Sections};
use crate::run::Run;
use crate::tables::gen2::UNSUPPORTED;
use rom::Rom2;
use serde_json::Value;

pub fn randomize(g: &mut Rom2, run: &mut Run) -> Res<Sections> {
    let before = moves::Before::read(g)?;
    if run.opts.is("evolutions", "everyLevel") {
        run.opts.set("evolutions", Value::from("off"));
        run.note(
            "Évolutions à chaque niveau : impossible en 2G (pas de place dans la ROM), ignoré",
        );
    }
    let abilities = run.opts.get("abilities").clone();
    run.opts.set("abilities", Value::from("off"));
    randomize_moves(g, run)?;
    randomize_personal(g, run)?;
    run.refresh_bst(g)?;
    randomize_evolutions(g, run, Some(2))?;
    randomize_learnsets(g, run)?;
    let tms = moves::randomize_tms(g, run)?;
    let labels = match &tms {
        Some(labels) => labels.clone(),
        None => g.tm_labels()?,
    };
    tm_compat_after(g, run, Some(&labels))?;
    let fiche = moves::fiche(g, run, &before, tms.as_ref())?;
    let places = starters::starter_sites(&g.rom).into_iter().flatten();
    let places = places.flat_map(|(_, places)| places).collect();
    let starters = starters::randomize_starters(g, run)?;
    if let Some(map) = starters.as_deref().filter(|_| run.opts.on("starterText")) {
        starters::write_text(g, run, map)?;
    }
    let wild = wild::randomize_wild(g, run)?;
    let mut trainers = trainers::randomize_trainers(g, run, starters.as_deref())?;
    let statics = events::randomize_statics(g, run)?;
    let gifts = events::randomize_gifts(g, run, &places)?;
    let trades = events::randomize_trades(g, run)?;
    items::randomize_shops(g, run)?;
    let ground = items::randomize_field(g, run)?;
    let mut hardcore = if run.opts.on("hardcore") {
        Some(Hardcore::new(g, run, 2, Some(&labels))?)
    } else {
        None
    };
    let mut notes = Vec::new();
    extras::enlarge(g, run, hardcore.as_mut(), &mut notes)?;
    if let Some(hc) = &hardcore {
        trainers.extend(hc.report(&mut run.log, &notes));
    }
    tweaks::shuffle_classes(g, run)?;
    tweaks::fast_text(g, run)?;
    if run.opts.on("levelCap") {
        extras::level_cap(g, run)?;
    }
    run.opts.set("abilities", abilities);
    run.note_skipped("2G", UNSUPPORTED);
    fix_checksum(&mut g.rom)?;
    Ok(Sections {
        starters,
        ready: Some(Ready {
            fiche,
            parts: vec![
                ("Dresseurs importants", trainers),
                ("Pokémon sauvages", wild),
                ("Pokémon fixes", statics),
                ("Pokémon offerts", gifts),
                ("Échanges", trades),
                ("Objets au sol", ground),
            ],
        }),
        ..Default::default()
    })
}
