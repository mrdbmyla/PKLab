use crate::error::Res;
use crate::game::Game;
use crate::py::or_first;
use indexmap::IndexMap;
use pklab_data::pyrand::PyRandom;
use std::collections::{HashMap, HashSet};

pub type Set = HashSet<u16>;
pub type Bst = HashMap<u16, i64>;

#[derive(Default, Clone)]
pub struct Family {
    pub order: Vec<u16>,
    pub pre: IndexMap<u16, u16>,
}

impl Family {
    pub fn read(g: &impl Game) -> Res<Self> {
        let last = g.limits().species;
        let mut pre = IndexMap::new();
        for s in 1..=last {
            for target in g.next_stages(s)? {
                pre.entry(target).or_insert(s);
            }
        }
        let (mut order, mut seen) = (Vec::new(), Set::new());
        for s in 1..=last {
            let (mut line, mut next) = (Vec::new(), Some(s));
            while let Some(x) = next.filter(|x| seen.insert(*x)) {
                line.push(x);
                next = pre.get(&x).copied();
            }
            order.extend(line.into_iter().rev());
        }
        Ok(Self { order, pre })
    }

    pub fn is_basic(&self, s: u16) -> bool {
        !self.pre.contains_key(&s)
    }

    pub fn lines(&self, starters: &[u16]) -> HashMap<u16, (usize, usize)> {
        let mut out = HashMap::new();
        for (i, s) in starters.iter().enumerate() {
            let mut current = vec![*s];
            for stage in 0..3 {
                for x in &current {
                    out.entry(*x).or_insert((i, stage));
                }
                let next = self.pre.iter().filter(|(_, p)| current.contains(p));
                current = next.map(|(t, _)| *t).collect();
            }
        }
        out
    }
}

pub struct Picker {
    pub rng: PyRandom,
    pub bst: Bst,
    pub same_stage: bool,
    usage: HashMap<u16, u32>,
    stage: HashMap<u16, u8>,
}

impl Picker {
    pub fn new(rng: PyRandom, family: &Family, last: u16, same_stage: bool) -> Self {
        let parents: Set = family.pre.values().copied().collect();
        let stage = |s: u16| match (parents.contains(&s), family.is_basic(s)) {
            (false, _) => 2,
            (true, false) => 1,
            (true, true) => 0,
        };
        Self {
            rng,
            bst: Bst::new(),
            same_stage,
            usage: HashMap::new(),
            stage: (1..=last).map(|s| (s, stage(s))).collect(),
        }
    }

    pub fn weighted(&mut self, items: &[u16]) -> u16 {
        let used = |s: &u16| f64::from(1 + self.usage.get(s).copied().unwrap_or(0));
        let weights: Vec<f64> = items.iter().map(|s| 1.0 / (used(s) * used(s))).collect();
        let picked = items[self.rng.weighted_index(&weights)];
        *self.usage.entry(picked).or_insert(0) += 1;
        picked
    }

    fn choose(&mut self, pool: &[u16], old: u16, similar: bool, avoid: &Set, stage: bool) -> u16 {
        let free = pool.iter().copied().filter(|s| !avoid.contains(s));
        let mut cands = or_first(free.collect(), || pool.to_vec());
        if let Some(wanted) = self.stage.get(&old).filter(|_| stage) {
            let same = cands.iter().copied();
            let same = same.filter(|s| self.stage.get(s) == Some(wanted)).collect();
            cands = or_first(same, || cands);
        }
        if cands.is_empty() {
            return old;
        }
        let Some(base) = self.bst.get(&old).copied().filter(|_| similar) else {
            return *self.rng.choice(&cands);
        };
        for margin in [0.10, 0.20, 0.35, 10.0] {
            let close = |s: &u16| {
                let gap = (self.bst.get(s).copied().unwrap_or(0) - base).abs();
                gap as f64 <= base as f64 * margin
            };
            let near: Vec<u16> = cands.iter().copied().filter(close).collect();
            if !near.is_empty() {
                return self.weighted(&near);
            }
        }
        self.weighted(&cands)
    }

    pub fn plain(&mut self, pool: &[u16], old: u16, similar: bool, avoid: &Set) -> u16 {
        self.choose(pool, old, similar, avoid, false)
    }

    pub fn staged(&mut self, pool: &[u16], old: u16, similar: bool, avoid: &Set) -> u16 {
        self.choose(pool, old, similar, avoid, self.same_stage)
    }

    pub fn percent(&mut self, percent: i64) -> bool {
        percent != 0 && self.rng.random() * 100.0 < percent as f64
    }

    pub fn one<T: Copy>(&mut self, items: &[T]) -> Res<T> {
        if items.is_empty() {
            return crate::error::refuse("Cannot choose from an empty sequence");
        }
        Ok(*self.rng.choice(items))
    }

    pub fn number(&mut self, count: u8) -> u8 {
        self.rng.below(u64::from(count)) as u8
    }

    pub fn sample3(&mut self, pool: &[u16]) -> Res<Vec<u16>> {
        if pool.len() < 3 {
            return crate::error::refuse("Sample larger than population or is negative");
        }
        Ok(self.rng.sample(pool, 3))
    }

    pub fn three_starters(&mut self, g: &impl Game, pool: &[u16], distinct: bool) -> Res<Vec<u16>> {
        for _ in 0..if distinct { 300 } else { 0 } {
            let trio = self.sample3(pool)?;
            let kinds = trio.iter().map(|s| Ok(g.types(*s)?.0));
            if kinds.collect::<Res<HashSet<u8>>>()?.len() == 3 {
                return Ok(trio);
            }
        }
        self.sample3(pool)
    }

    pub fn weighted_subset(&mut self, items: &[u32], weights: Vec<f64>, count: u32) -> u128 {
        let (mut items, mut weights) = (items.to_vec(), weights);
        let mut bits = 0;
        for _ in 0..count {
            if items.is_empty() {
                break;
            }
            let at = self.rng.weighted_index(&weights);
            bits |= 1_u128 << items.remove(at);
            weights.remove(at);
        }
        bits
    }
}

#[derive(Default)]
pub struct MoveDraw {
    pub pool: Vec<u16>,
    pub good: Vec<u16>,
    pub used: Set,
    pub percent: i64,
}

impl MoveDraw {
    pub fn next(&mut self, picker: &mut Picker) -> Res<u16> {
        let source = if picker.percent(self.percent) {
            &self.good
        } else {
            &self.pool
        };
        let free = |list: &[u16]| -> Vec<u16> {
            list.iter()
                .copied()
                .filter(|m| !self.used.contains(m))
                .collect()
        };
        let cands = or_first(free(source), || free(&self.pool));
        let picked = picker.one(&cands)?;
        self.used.insert(picked);
        Ok(picked)
    }
}
