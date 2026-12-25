use crate::common::{best_moves, moves_at_level, when};
use crate::error::{Res, RomError};
use crate::game::{Evo, Game};
use crate::hardcore::Hardcore;
use crate::opts::Opts;
use crate::pick::Set;
use crate::py::{first_max, or_first, scaled_level};
use crate::run::Run;
use crate::tables::common::{IMPORTANT_CLASSES, LEVEL_METHODS, METRONOME, TYPE_FR};
use crate::wild::Typed;
use std::collections::{BTreeSet, HashMap};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cat {
    Regular,
    Important,
    Boss,
}

impl Cat {
    pub fn key(self, prefix: &str) -> String {
        let name = match self {
            Cat::Regular => "Regular",
            Cat::Important => "Important",
            Cat::Boss => "Boss",
        };
        format!("{prefix}{name}")
    }
}

pub type Cats = HashMap<usize, Cat>;

pub fn cat_of(cats: &Cats, id: usize) -> Cat {
    cats.get(&id).copied().unwrap_or(Cat::Regular)
}

#[derive(Clone, Debug, Default)]
pub struct Mon {
    pub s: u16,
    pub form: u16,
    pub raw: u16,
    pub level: u8,
    pub iv: u16,
    pub flags: u8,
    pub extra: u16,
    pub item: u16,
    pub moves: Option<[u16; 4]>,
    pub ivs: u8,
    pub nature: Option<u8>,
    pub ability: Option<u8>,
}

impl Mon {
    pub fn four(&self) -> [u16; 4] {
        self.moves.unwrap_or_default()
    }
}

pub struct TeamDraw {
    typed: Typed,
    elite: Set,
    used_all: Set,
}

impl TeamDraw {
    pub fn new(g: &impl Game, run: &Run) -> Res<Self> {
        let mut pool = Vec::new();
        for s in &run.pool {
            if !g.abilities(*s)?[..2].contains(&25) {
                pool.push(*s);
            }
        }
        Self::open(g, or_first(pool, || run.pool.clone()))
    }

    pub fn open(g: &impl Game, pool: Vec<u16>) -> Res<Self> {
        Ok(Self {
            typed: Typed::new(g, pool)?,
            elite: Set::new(),
            used_all: Set::new(),
        })
    }

    pub fn source(&mut self, run: &mut Run, types: u8, important: bool) -> (Vec<u16>, Option<u8>) {
        let opts = &run.opts;
        let boss = opts.on("bossTheme") && important && opts.active("trainers");
        let theme = (opts.is("trainers", "theme") || boss).then(|| run.picker.number(types));
        let mut source = match theme {
            Some(kind) => self.typed.of(kind),
            None => self.typed.pool.clone(),
        };
        if run.opts.on("e4Unique") && !important {
            source = without(source, &self.elite);
        }
        if run.opts.is("trainers", "even") {
            source = without(source, &self.used_all);
        }
        (source, theme)
    }

    pub fn species(
        &mut self,
        g: &impl Game,
        run: &mut Run,
        source: &[u16],
        used: &Set,
        mon: DrawnMon,
    ) -> Res<u16> {
        if let Some(follow) = mon.follow {
            let level = run.opts.on("evolveByLevel").then_some(mon.level);
            return follow.species(|s| g.evolutions(s), level);
        }
        let last = g.limits().species;
        let real = |s: u16| (1..=last).contains(&s);
        let mut new = mon.old;
        if run.opts.active("trainers") && real(new) {
            let similar = run.opts.on("trainerSimilar");
            new = run.picker.staged(source, new, similar, used);
        }
        if mon.settled {
            return Ok(new);
        }
        if run.opts.on("evolveByLevel") && real(new) {
            new = evolve_for_level(g, run, new, mon.level)?;
        }
        let evolved = run.opts.int("fullyEvolvedAt");
        if evolved != 0 && i64::from(mon.level) >= evolved && real(new) {
            for _ in 0..3 {
                let mut next = g.next_stages(new)?;
                next.retain(|x| *x != new);
                if next.is_empty() {
                    break;
                }
                new = run.picker.one(&next)?;
            }
        }
        Ok(new)
    }

    pub fn record(&mut self, new: u16, important: bool, used: &mut Set) {
        used.insert(new);
        self.used_all.insert(new);
        if important {
            self.elite.insert(new);
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Follow {
    pub line: Vec<u16>,
    pub stage: usize,
}

impl Follow {
    pub fn species(
        &self,
        evolutions: impl Fn(u16) -> Res<Vec<Evo>>,
        level: Option<u8>,
    ) -> Res<u16> {
        let (Some(last), Some(level)) = (self.line.len().checked_sub(1), level) else {
            let fixed = self.line.get(self.stage).or(self.line.last());
            return fixed.copied().ok_or(RomError::Truncated);
        };
        let mut stage = self.stage.min(last);
        while let Some(next) = self.line.get(stage + 1) {
            let mut ways = evolutions(self.line[stage])?.into_iter();
            if !ways.any(|e| e.target == *next && ready(&e, level)) {
                break;
            }
            stage += 1;
        }
        Ok(self.line[stage])
    }
}

fn ready(evo: &Evo, level: u8) -> bool {
    if evo.method == 0 {
        false
    } else if LEVEL_METHODS.contains(&evo.method) {
        evo.param > 0 && evo.param <= u16::from(level)
    } else {
        level >= 40
    }
}

pub struct DrawnMon {
    pub old: u16,
    pub level: u8,
    pub follow: Option<Follow>,
    pub settled: bool,
}

fn without(source: Vec<u16>, skip: &Set) -> Vec<u16> {
    let left = source.iter().copied().filter(|x| !skip.contains(x));
    or_first(left.collect(), || source)
}

fn evolve_for_level(g: &impl Game, run: &mut Run, species: u16, level: u8) -> Res<u16> {
    let last = g.limits().species;
    let mut current = species;
    for _ in 0..2 {
        let next: Vec<u16> = g
            .evolutions(current)?
            .into_iter()
            .filter(|e| (1..=last).contains(&e.target) && e.target != current)
            .filter(|e| ready(e, level))
            .map(|e| e.target)
            .collect();
        if next.is_empty() {
            break;
        }
        current = run.picker.one(&next)?;
    }
    Ok(current)
}

pub fn trainer_level(opts: &Opts, level: u8) -> u8 {
    if opts.on("trainerLevels") {
        scaled_level(i64::from(level), opts.int("trainerLevels"))
    } else {
        level
    }
}

pub fn new_moves(g: &impl Game, opts: &Opts, mon: (u16, u16), level: u8) -> Res<Option<[u16; 4]>> {
    let (old, new) = mon;
    if opts.is("learnsets", "metronome") {
        return Ok(Some([METRONOME, 0, 0, 0]));
    }
    if opts.on("betterMovesets") {
        return best_moves(g, new, level).map(Some);
    }
    if new != old || opts.active("learnsets") {
        return moves_at_level(g, new, level).map(Some);
    }
    Ok(None)
}

pub fn trainers_wanted(opts: &Opts, starters: Option<&[(u16, u16)]>) -> bool {
    opts.active("trainers")
        || opts.on("trainerLevels")
        || opts.on("fullyEvolvedAt")
        || opts.on("betterMovesets")
        || opts.on("evolveByLevel")
        || opts.is("learnsets", "metronome")
        || starters.is_some() && opts.on("rivalStarter")
}

pub fn mon_text(run: &Run, old: u16, new: u16, level: u8) -> String {
    if new == old {
        format!("{} Nv{level}", run.name(new))
    } else {
        format!("{}→{} Nv{level}", run.name(old), run.name(new))
    }
}

pub fn theme_text(theme: Option<u8>) -> String {
    match theme.and_then(|t| TYPE_FR.get(usize::from(t))) {
        Some(name) => format!(" (type {name})"),
        None => String::new(),
    }
}

pub fn trainers_note(opts: &Opts, count: &str, tail: &str) -> String {
    let on = opts.active("trainers");
    let mut text = format!("Dresseurs : {}, {count}", opts.text("trainers"));
    text += when(opts.on("trainerSimilar") && on, ", force similaire");
    text += when(
        opts.on("bossTheme") && on,
        ", Champions / Conseil 4 / Maître : un type chacun",
    );
    if opts.on("trainerLevels") {
        text += &format!(", niveaux {:+} %", opts.int("trainerLevels"));
    }
    text += when(
        opts.on("evolveByLevel"),
        ", Pokémon évolués selon leur niveau",
    );
    if opts.on("fullyEvolvedAt") {
        let level = opts.int("fullyEvolvedAt");
        text += &format!(", complètement évolués dès le Nv. {level}");
    }
    text + tail
}

pub fn is_boss_class(name: &str) -> bool {
    IMPORTANT_CLASSES.contains(&name)
}

pub fn extras_wanted(opts: &Opts) -> bool {
    [Cat::Boss, Cat::Important, Cat::Regular]
        .iter()
        .any(|c| opts.on(&c.key("extra")) || opts.on(&c.key("items")))
}

#[derive(Default)]
pub struct Extras {
    pub held: Vec<u16>,
    pub berries: Vec<u16>,
    pub added: usize,
    pub items: usize,
}

impl Extras {
    pub fn enlarge(
        &mut self,
        run: &mut Run,
        mons: &mut Vec<Mon>,
        extra: i64,
        raw_of: impl Fn(u16) -> Res<u16>,
    ) -> Res<()> {
        for _ in 0..extra.min(6 - mons.len() as i64).max(0) {
            let Some(top) = first_max(mons, |m| m.level) else {
                break;
            };
            let model = mons[top].clone();
            let used: Set = mons.iter().map(|m| m.s).collect();
            let old = if run.picker.bst.contains_key(&model.s) {
                model.s
            } else {
                run.picker.one(&run.pool)?
            };
            let s = run.picker.plain(&run.pool, old, true, &used);
            mons.push(Mon {
                s,
                raw: raw_of(s)?,
                level: model.level,
                iv: model.iv,
                ..Default::default()
            });
            self.added += 1;
        }
        Ok(())
    }

    pub fn give_items(&mut self, run: &mut Run, mons: &mut [Mon], berries: bool) -> Res<()> {
        let choices = if berries { &self.berries } else { &self.held };
        let top = first_max(mons, |m| m.level);
        let only_top = run.opts.on("itemsHighestOnly");
        for (i, mon) in mons.iter_mut().enumerate() {
            if !only_top || top == Some(i) {
                mon.item = run.picker.one(choices)?;
                self.items += 1;
            }
        }
        Ok(())
    }

    pub fn parts(&self, opts: &Opts) -> Vec<String> {
        let mut parts = Vec::new();
        if self.added > 0 {
            parts.push(format!(
                "{} Pokémon en plus (boss {}, importants {}, autres {})",
                self.added,
                opts.int("extraBoss"),
                opts.int("extraImportant"),
                opts.int("extraRegular")
            ));
        }
        if self.items > 0 {
            parts.push(format!(
                "{} objets tenus{}{}",
                self.items,
                when(opts.on("itemsConsumable"), " (baies seulement)"),
                when(opts.on("itemsHighestOnly"), " (plus haut niveau seulement)")
            ));
        }
        parts
    }
}

pub fn fill_moves(g: &impl Game, opts: &Opts, mons: &mut [Mon]) -> Res<()> {
    for mon in mons.iter_mut().filter(|m| m.moves.is_none()) {
        mon.moves = Some(if opts.is("learnsets", "metronome") {
            [METRONOME, 0, 0, 0]
        } else if opts.on("betterMovesets") {
            best_moves(g, mon.s, mon.level)?
        } else {
            moves_at_level(g, mon.s, mon.level)?
        });
    }
    Ok(())
}

pub fn enlarged_note(parts: Vec<String>, tail: &str) -> String {
    let what = if parts.is_empty() {
        "rien à changer".to_string()
    } else {
        parts.join(", ")
    };
    format!("Dresseurs, équipes agrandies : {what}{tail}")
}

pub fn mark_bosses(cats: &mut Cats, ids: &BTreeSet<usize>) {
    cats.extend(ids.iter().map(|id| (*id, Cat::Boss)));
}

pub fn harden(
    g: &impl Game,
    run: &mut Run,
    hc: &mut Hardcore,
    cat: Cat,
    mons: &mut Vec<Mon>,
    label: &str,
    raw_of: impl Fn(u16) -> Res<u16>,
) -> Res<()> {
    hc.grow(g, run, cat, mons, raw_of)?;
    hc.equip(g, run, cat, mons, label)?;
    for mon in mons {
        mon.iv = mon.iv.max(crate::hardcore::iv_byte(mon.ivs));
    }
    Ok(())
}

pub fn starter_line(g: &impl Game, first: u16) -> Res<Vec<u16>> {
    let mut line = vec![first];
    let mut current = first;
    while line.len() < 3 {
        let Some(next) = g.next_stages(current)?.first().copied() else {
            break;
        };
        line.push(next);
        current = next;
    }
    Ok(line)
}

#[cfg(test)]
mod tests;
