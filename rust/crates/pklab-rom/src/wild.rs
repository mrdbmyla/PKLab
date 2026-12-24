use crate::common::when;
use crate::error::Res;
use crate::game::Game;
use crate::pick::Set;
use crate::py::or_first;
use crate::run::Run;
use crate::tables::common::WATER;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::hash::Hash;

pub struct Typed {
    pub pool: Vec<u16>,
    types: HashMap<u16, Vec<u8>>,
}

impl Typed {
    pub fn new(g: &impl Game, pool: Vec<u16>) -> Res<Self> {
        let types = pool
            .iter()
            .map(|s| Ok((*s, g.type_list(*s)?)))
            .collect::<Res<_>>()?;
        Ok(Self { pool, types })
    }

    pub fn has(&self, s: u16, kind: u8) -> bool {
        self.types.get(&s).is_some_and(|t| t.contains(&kind))
    }

    pub fn of(&self, kind: u8) -> Vec<u16> {
        let mine = self.pool.iter().copied().filter(|s| self.has(*s, kind));
        or_first(mine.collect(), || self.pool.clone())
    }
}

type Key = (u16, bool);

pub struct WildDraw<Zone> {
    typed: Typed,
    water: Vec<u16>,
    global: HashMap<Key, u16>,
    zones: HashMap<Zone, HashMap<Key, u16>>,
    pub seen: Set,
    pub changes: BTreeMap<Zone, BTreeSet<(u16, u16)>>,
    pub count: usize,
}

impl<Zone: Clone + Eq + Hash + Ord> WildDraw<Zone> {
    pub fn new(g: &impl Game, run: &Run) -> Res<Self> {
        let typed = Typed::new(g, run.pool.clone())?;
        let wet = |s: &u16| typed.has(*s, WATER);
        Ok(Self {
            water: run.pool.iter().copied().filter(wet).collect(),
            typed,
            global: HashMap::new(),
            zones: HashMap::new(),
            seen: Set::new(),
            changes: BTreeMap::new(),
            count: 0,
        })
    }

    pub fn pick(
        &mut self,
        run: &mut Run,
        zone: &Zone,
        old: u16,
        water: bool,
        theme: Option<u8>,
    ) -> u16 {
        if !run.opts.active("wild") {
            return old;
        }
        let key = (old, water);
        let global = run.opts.is("wild", "global");
        let known = if global {
            Some(&self.global)
        } else if run.opts.is("wild", "zone") {
            Some(&*self.zones.entry(zone.clone()).or_default())
        } else {
            None
        };
        if let Some(new) = known.and_then(|map| map.get(&key)) {
            self.seen.insert(*new);
            return *new;
        }
        let avoid: Set = known
            .into_iter()
            .flat_map(|map| map.values().copied())
            .collect();
        let mut source = match theme {
            Some(kind) => self.typed.of(kind),
            None => self.typed.pool.clone(),
        };
        if water && run.opts.on("wildWater") {
            let wet = source.iter().copied().filter(|s| self.water.contains(s));
            source = or_first(or_first(wet.collect(), || self.water.clone()), || source);
        }
        if run.opts.on("catchEmAll") {
            let fresh = source.iter().copied().filter(|s| !self.seen.contains(s));
            source = or_first(fresh.collect(), || source);
        }
        let similar = run.opts.on("wildSimilar");
        let new = run.picker.staged(&source, old, similar, &avoid);
        if global {
            self.global.insert(key, new);
        } else if let Some(map) = self.zones.get_mut(zone) {
            map.insert(key, new);
        }
        self.seen.insert(new);
        new
    }

    pub fn record(&mut self, zone: &Zone, old: u16, new: u16) {
        self.changes
            .entry(zone.clone())
            .or_default()
            .insert((old, new));
        self.count += 1;
    }
}

pub fn theme_for<Zone: Clone + Eq + Hash>(
    run: &mut Run,
    types: u8,
    themes: &mut HashMap<Zone, u8>,
    zone: &Zone,
) -> Option<u8> {
    if !run.opts.on("wildTheme") {
        return None;
    }
    let drawn = run.picker.number(types);
    Some(*themes.entry(zone.clone()).or_insert(drawn))
}

pub fn wild_wanted(run: &Run) -> bool {
    run.opts.active("wild") || run.opts.on("wildLevels")
}

pub fn wild_note(run: &Run, places: &str, water: &str, extra: &str) -> String {
    let opts = &run.opts;
    let similar = opts.on("wildSimilar") && opts.active("wild");
    let mut text = format!("Pokémon sauvages : mode {}, {places}", opts.text("wild"));
    text += when(similar, ", force similaire");
    text += when(opts.on("wildTheme"), ", un type par zone");
    text += when(opts.on("wildWater"), water);
    text += extra;
    if opts.on("wildLevels") {
        text += &format!(", niveaux {:+} %", opts.int("wildLevels"));
    }
    text
}

pub fn change_lines(run: &Run, changes: &BTreeSet<(u16, u16)>) -> Vec<String> {
    changes
        .iter()
        .filter(|(old, new)| old != new)
        .map(|(old, new)| format!("    {}", run.change(*old, *new)))
        .collect()
}
