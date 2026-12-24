use crate::base::Base;
use crate::error::Res;
use crate::game::Game;
use crate::i18n::Lang;
use crate::nds::text::Charmap;
use crate::opts::Opts;
use crate::pick::{Family, Picker, Set};
use crate::py::or_first;
use pklab_data::pyrand::PyRandom;
use std::path::PathBuf;

#[derive(Clone, Default)]
pub struct Resources {
    pub data: PathBuf,
    pub lang: Lang,
    pub charmap: Charmap,
}

pub struct Run<'a> {
    pub res: &'a Resources,
    pub base: &'a Base,
    pub opts: Opts,
    pub picker: Picker,
    pub family: Family,
    pub pool: Vec<u16>,
    pub legendaries: Vec<u16>,
    pub log: Vec<String>,
}

impl<'a> Run<'a> {
    pub fn new(
        res: &'a Resources,
        base: &'a Base,
        opts: Opts,
        rng: PyRandom,
        g: &impl Game,
    ) -> Res<Self> {
        let family = Family::read(g)?;
        let last = g.limits().species;
        let legends = opts.on("noLegendaries");
        let legendaries = g.legendaries();
        Ok(Self {
            res,
            base,
            picker: Picker::new(rng, &family, last, opts.on("sameStage")),
            family,
            pool: (1..=last)
                .filter(|s| !(legends && legendaries.contains(s)))
                .collect(),
            legendaries,
            opts,
            log: Vec::new(),
        })
    }

    pub fn note(&mut self, text: impl Into<String>) {
        self.log.push(text.into());
    }

    pub fn note_skipped(&mut self, generation: &str, unsupported: &[(&str, &str)]) {
        let wanted = unsupported.iter().filter(|(key, _)| self.opts.wanted(key));
        let labels: std::collections::BTreeSet<&str> = wanted.map(|(_, l)| *l).collect();
        if !labels.is_empty() {
            let labels: Vec<&str> = labels.into_iter().collect();
            self.note(format!(
                "Pas encore disponible en {generation} (ignoré) : {}",
                labels.join(", ")
            ));
        }
    }

    pub fn name(&self, id: u16) -> String {
        self.base.species(id)
    }

    pub fn change(&self, old: u16, new: u16) -> String {
        format!("{} -> {}", self.name(old), self.name(new))
    }

    pub fn basics(&self) -> Vec<u16> {
        let basic = |s: &u16| self.family.is_basic(*s);
        self.pool.iter().copied().filter(basic).collect()
    }

    pub fn refresh_bst(&mut self, g: &impl Game) -> Res<()> {
        for s in 1..=g.limits().species {
            self.picker.bst.insert(s, g.bst(s)?);
        }
        Ok(())
    }

    pub fn starter_basics(&self, g: &impl Game, old: &[u16]) -> Res<Vec<u16>> {
        let fresh = |s: &u16| !old.contains(s);
        if self.opts.is("starters", "randomAny") {
            return Ok(self.pool.iter().copied().filter(fresh).collect());
        }
        let mut basics = Vec::new();
        for s in self.basics().into_iter().filter(fresh) {
            if !g.next_stages(s)?.is_empty() {
                basics.push(s);
            }
        }
        if self.opts.on("starter3stage") {
            let mut three = Vec::new();
            for s in &basics {
                for t in g.next_stages(*s)? {
                    if !g.next_stages(t)?.is_empty() {
                        three.push(*s);
                        break;
                    }
                }
            }
            basics = or_first(three, || basics);
        }
        Ok(basics)
    }

    pub fn custom_starters(&self, last: u16, message: &str) -> Res<Vec<u16>> {
        let chosen: Vec<u16> = self
            .opts
            .starter_list()
            .into_iter()
            .flatten()
            .filter_map(|v| u16::try_from(v).ok())
            .filter(|v| (1..=last).contains(v))
            .collect();
        if chosen.len() != 3 {
            return crate::error::refuse(message);
        }
        Ok(chosen)
    }

    pub fn move_draw(&self, g: &impl Game, banned: &Set, used: Set) -> Res<MoveDraw> {
        let mut draw = MoveDraw {
            used,
            percent: self.opts.good_percent(),
            ..Default::default()
        };
        for m in 1..=g.limits().moves {
            if !banned.contains(&m) && !draw.used.contains(&m) {
                draw.pool.push(m);
                if g.move_data(m)?.strong() {
                    draw.good.push(m);
                }
            }
        }
        Ok(draw)
    }
}

pub use crate::pick::MoveDraw;
