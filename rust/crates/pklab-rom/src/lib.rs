#![forbid(unsafe_code)]

pub mod base;
pub mod bw2_coop_patch;
pub mod bw2_coop_rom;
pub mod bytes;
pub mod capture;
pub mod common;
pub mod ctr;
pub mod error;
pub mod game;
pub mod gba;
pub mod gen2;
pub mod gen3;
pub mod gen4;
pub mod gen5;
pub mod gen6;
pub mod gen7;
pub mod hardcore;
pub mod i18n;
pub mod items;
pub mod legendary;
pub mod level_cap_ctr;
pub mod level_cap_ds;
pub mod level_cap_gb;
pub mod nature_ctr;
pub mod nature_ds;
pub mod nature_gb;
pub mod nds;
pub mod opts;
pub mod pick;
pub mod py;
pub mod report;
pub mod rom_finder;
pub mod rom_index;
pub mod rom_read;
pub mod run;
pub mod rx;
pub mod scripted;
pub mod shiny_patch;
pub mod system;
mod tables;
pub mod teams;
pub mod trade_rom;
pub mod wild;

pub use ctr::save::randomize as randomize_ctr;
pub use error::{Res, RomError};
pub use report::{Output, Summary};
pub use run::Resources;

use base::Base;
use game::Game;
use opts::Opts;
use pklab_data::pyrand::PyRandom;
use report::Sections;
use run::Run;
use serde_json::Value;
use std::path::{Path, PathBuf};

struct Job<'a> {
    res: &'a Resources,
    base: Base,
    opts: Opts,
    src: &'a Path,
    key: String,
    seed: i128,
}

impl Job<'_> {
    fn run<G: Game>(
        self,
        mut g: G,
        play: impl FnOnce(&mut G, &mut Run) -> Res<Sections>,
        take: impl FnOnce(G) -> Vec<u8>,
    ) -> Res<Output> {
        let rng = PyRandom::from_text(&self.opts.seed_text(&self.key, self.seed));
        let mut run = Run::new(self.res, &self.base, self.opts, rng, &g)?;
        let sections = play(&mut g, &mut run)?;
        let mut out = report::output(&g, run, sections, self.src, &self.key, self.seed)?;
        out.rom = take(g);
        Ok(out)
    }
}

pub fn randomize_bytes(
    res: &Resources,
    src: &Path,
    rom: Vec<u8>,
    options: &Value,
    fiche: Option<Value>,
) -> Res<Output> {
    let ext = src.extension().map(|e| e.to_ascii_lowercase());
    let gen2 = ext.is_some_and(|e| e == "gbc" || e == "gb");
    let opts = Opts::new(options, if gen2 { opts::GEN2 } else { opts::FULL })?;
    let job = |key: &str| {
        Ok::<_, RomError>(Job {
            res,
            base: Base::new(fiche),
            seed: opts.seed()?,
            opts,
            src,
            key: key.to_string(),
        })
    };
    if gen2 {
        let g = gen2::rom::Rom2::new(rom)?;
        return job(g.key)?.run(g, gen2::randomize, |g| g.rom);
    }
    let key = nds::title(&rom);
    if gen5::rom::paths(&key).is_some() {
        let g = gen5::rom::Rom5::new(rom, &key)?;
        return job(&key)?.run(g, gen5::randomize, |g| g.rom);
    }
    if gen4::rom::paths(&key).is_some() {
        let g = gen4::rom::Rom4::new(rom, &key)?;
        return job(&key)?.run(g, gen4::randomize, |g| g.rom);
    }
    let key = gba::title(&rom);
    if gen3::rom::family(&key).is_some() {
        let g = gen3::rom::Rom3::new(rom, &key)?;
        return job(&key)?.run(g, gen3::randomize, |g| g.rom);
    }
    error::refuse(format!(
        "Jeu non pris en charge pour l'instant : {key} (jeux 3G, 4G et 5G seulement)"
    ))
}

pub fn randomize(
    res: &Resources,
    src: &Path,
    options: &Value,
    out: Option<&Path>,
    fiche: Option<Value>,
) -> Res<(PathBuf, PathBuf, Summary)> {
    let rom = std::fs::read(src)?;
    report::save(randomize_bytes(res, src, rom, options, fiche)?, src, out)
}
