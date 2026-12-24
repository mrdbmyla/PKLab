use super::*;
use crate::error::RomError;
use crate::game::{Evo, Learnset, Limits};
use crate::opts::{Opts, FULL};
use indexmap::IndexMap;
use pklab_data::pyrand::PyRandom;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::path::PathBuf;

const NORMAL: u8 = 0;
const FIRE: u8 = 9;
const WATER: u8 = 10;
const ELECTRIC: u8 = 12;
const DARK: u8 = 16;
const MOVES: [(u16, u8, u8, u8); 17] = [
    (33, NORMAL, 1, 40),
    (53, FIRE, 2, 90),
    (52, FIRE, 2, 40),
    (57, WATER, 2, 90),
    (55, WATER, 2, 40),
    (76, 11, 2, 120),
    (89, 4, 1, 100),
    (85, ELECTRIC, 2, 90),
    (92, 3, 0, 0),
    (14, NORMAL, 0, 0),
    (104, NORMAL, 0, 0),
    (12, NORMAL, 1, 1),
    (63, NORMAL, 2, 150),
    (153, NORMAL, 1, 250),
    (399, DARK, 2, 80),
    (45, NORMAL, 0, 0),
    (412, 11, 2, 90),
];

struct Fake {
    types: (u8, u8),
    empty: bool,
}

fn refused<T>() -> Res<T> {
    Err(RomError::Truncated)
}

impl Game for Fake {
    fn limits(&self) -> Limits {
        Limits {
            species: 30,
            moves: 412,
            abilities: 123,
            types: 17,
        }
    }
    fn tm_count(&self) -> u32 {
        92
    }
    fn hm_count(&self) -> u32 {
        8
    }
    fn max_item(&self) -> u16 {
        500
    }
    fn stats(&self, _: u16) -> Res<Vec<u8>> {
        Ok(vec![80, 60, 80, 90, 110, 80])
    }
    fn types(&self, s: u16) -> Res<(u8, u8)> {
        let own = s == 6 && !self.empty;
        Ok(if own { self.types } else { (NORMAL, NORMAL) })
    }
    fn abilities(&self, _: u16) -> Res<[u16; 3]> {
        Ok([66, 0, 94])
    }
    fn tm_bits(&self, s: u16) -> Res<u128> {
        Ok(if s == 6 { 3 } else { 0 })
    }
    fn learnset(&self, s: u16) -> Res<Learnset> {
        Ok(match s {
            _ if self.empty => vec![],
            6 => vec![
                (33, 1),
                (52, 5),
                (53, 30),
                (104, 1),
                (12, 1),
                (45, 1),
                (153, 40),
                (63, 45),
            ],
            10..=15 => vec![(399, 20), (55, 5), (57, 30), (33, 1)],
            _ => vec![],
        })
    }
    fn evolutions(&self, _: u16) -> Res<Vec<Evo>> {
        Ok(vec![])
    }
    fn move_data(&self, m: u16) -> Res<Move> {
        let found = MOVES.iter().find(|row| row.0 == m);
        let (_, kind, cat, power) = found.copied().unwrap_or((m, NORMAL, 0, 0));
        Ok(Move {
            kind,
            cat,
            power,
            acc: 100,
            pp: 10,
        })
    }
    fn set_stats(&mut self, _: u16, _: &[u8]) -> Res<()> {
        refused()
    }
    fn set_types(&mut self, _: u16, _: (u8, u8)) -> Res<()> {
        refused()
    }
    fn set_abilities(&mut self, _: u16, _: [u16; 3]) -> Res<()> {
        refused()
    }
    fn set_tm_bits(&mut self, _: u16, _: u128) -> Res<()> {
        refused()
    }
    fn set_growth(&mut self, _: u16, _: u8) -> Res<()> {
        refused()
    }
    fn raise_catch_rate(&mut self, _: u16, _: u8) -> Res<()> {
        refused()
    }
    fn set_held_items(&mut self, _: u16, _: [u16; 3]) -> Res<()> {
        refused()
    }
    fn set_learnset(&mut self, _: u16, _: &[(u16, u16)]) -> Res<()> {
        refused()
    }
    fn set_evo(&mut self, _: u16, _: usize, _: Evo) -> Res<()> {
        refused()
    }
    fn set_evo_target(&mut self, _: u16, _: usize, _: u16) -> Res<()> {
        refused()
    }
    fn clear_evolutions(&mut self, _: u16) -> Res<()> {
        refused()
    }
    fn set_move(&mut self, _: u16, _: Move) -> Res<()> {
        refused()
    }
}

struct Setup {
    types: (u8, u8),
    generation: u8,
    seed: u64,
    vanilla: bool,
    sets: Option<Value>,
    options: Value,
    empty: bool,
}

impl Default for Setup {
    fn default() -> Self {
        Self {
            types: (FIRE, 2),
            generation: 4,
            seed: 1,
            vanilla: true,
            sets: None,
            options: json!({}),
            empty: false,
        }
    }
}

fn resources() -> Resources {
    let place = std::fs::canonicalize(env!("CARGO_MANIFEST_DIR")).expect("dossier");
    let data: PathBuf = place.ancestors().nth(3).expect("racine").join("data");
    Resources {
        data,
        ..Resources::default()
    }
}

fn brain(setup: &Setup) -> Brain {
    let tms = if setup.empty {
        BTreeMap::new()
    } else {
        BTreeMap::from([(0, 89), (1, 76)])
    };
    let made = BrainSetup {
        generation: setup.generation,
        tms,
        weak_moves: Vec::new(),
        vanilla: setup.vanilla,
    };
    Brain::new(&resources(), made, &IndexMap::new()).expect("sets")
}

fn with<T>(setup: Setup, play: impl FnOnce(&Fake, &mut Brain, &mut Run) -> T) -> T {
    let mut brain = brain(&setup);
    with_brain(setup, &mut brain, play)
}

fn with_brain<T>(
    setup: Setup,
    brain: &mut Brain,
    play: impl FnOnce(&Fake, &mut Brain, &mut Run) -> T,
) -> T {
    let (res, base) = (resources(), Base::new(None));
    let g = Fake {
        types: setup.types,
        empty: setup.empty,
    };
    let opts = Opts::new(&setup.options, FULL).expect("options");
    let rng = PyRandom::from_int(setup.seed);
    let mut run = Run::new(&res, &base, opts, rng, &g).expect("tirage");
    if let Some(sets) = setup.sets {
        let sets = serde_json::from_value(sets).expect("sets");
        brain.data.sets = HashMap::from([("6".to_string(), sets)]);
    }
    play(&g, brain, &mut run)
}

fn mon(s: u16) -> Mon {
    Mon {
        s,
        ..Mon::default()
    }
}

fn build(setup: Setup) -> Build {
    with(setup, |g, brain, run| {
        let mut used = HashSet::new();
        brain
            .build(g, run, &mon(6), Some(&mut used))
            .expect("équipe")
    })
}

fn chosen(sets: Value) -> Build {
    build(Setup {
        sets: Some(sets),
        ..Setup::default()
    })
}

fn golden() -> Value {
    serde_json::from_str(include_str!("../../tests/golden/hardcore.json")).expect("golden")
}

#[test]
fn builds_match_the_python_ones() {
    let golden = golden();
    let rows = golden["brains"].as_array().expect("cas");
    assert!(rows.len() > 1000);
    let mut known = BTreeMap::new();
    for row in rows {
        let int = |value: &Value| value.as_u64().expect("entier");
        let setup = Setup {
            types: (int(&row["types"][0]) as u8, int(&row["types"][1]) as u8),
            generation: int(&row["gen"]) as u8,
            seed: int(&row["seed"]),
            vanilla: row["vanilla"] == true,
            sets: Some(row["sets"].clone()).filter(|s| !s.is_null()),
            ..Setup::default()
        };
        let (real, brain) = known.entry(setup.generation).or_insert_with(|| {
            let mut made = brain(&setup);
            (std::mem::take(&mut made.data.sets), made)
        });
        brain.data.sets.clone_from(real);
        brain.vanilla = setup.vanilla;
        brain.common = None;
        let made = with_brain(setup, brain, |g, brain, run| {
            let mut used = HashSet::new();
            let mut one = |s| {
                let b = brain
                    .build(g, run, &mon(s), Some(&mut used))
                    .expect("équipe");
                json!([b.moves, b.item, b.nature, b.ability])
            };
            json!([one(6), one(6), one(12), one(9)])
        });
        assert_eq!(made, row["out"], "{row}");
    }
}

#[test]
fn pure_tables_match_the_python_ones() {
    let golden = &golden()["pure"];
    let ivs: Vec<u8> = (0..=255).map(trainer_iv).collect();
    assert_eq!(golden["trainer_iv"], json!(ivs));
    let bytes: Vec<u16> = (0..32).map(iv_byte).collect();
    assert_eq!(golden["iv_byte"], json!(bytes));
    let six = |old: u8| (0..32).map(|v| iv_byte6(old, v)).collect::<Vec<u8>>();
    let six: Vec<Vec<u8>> = (0..=255).map(six).collect();
    assert_eq!(golden["iv_byte6"], json!(six));
    let mut sum = Sha256::new();
    for old in 0..=u16::MAX {
        for level in [1, 9, 25, 40, 60, 100] {
            sum.update(class_dvs(old.to_be_bytes(), level));
        }
    }
    let sum: String = sum.finalize().iter().map(|b| format!("{b:02x}")).collect();
    assert_eq!(golden["class_dvs"], sum);
    for cat in [Cat::Regular, Cat::Important, Cat::Boss] {
        for n in 1..=6 {
            for level in 0..=100 {
                let size = team_size(cat, n, level);
                let row = &golden["team_size"][cat.key("")][n - 1][usize::from(level)];
                assert_eq!(*row, size, "{cat:?} {n} {level}");
                assert!(level == 0 || (n..=6).contains(&size));
            }
        }
    }
    for (i, rows) in golden["effect"]
        .as_array()
        .expect("table")
        .iter()
        .enumerate()
    {
        for attack in 0..18 {
            for defend in 0..18 {
                let wanted = rows[usize::from(attack)][usize::from(defend)].as_f64();
                assert_eq!(Some(effect(i as u8 + 2, attack, defend)), wanted);
            }
        }
    }
}

#[test]
fn moves_are_unique_and_never_banned() {
    for seed in 0..30 {
        let out = build(Setup {
            seed,
            sets: Some(json!([])),
            ..Setup::default()
        });
        let moves: Vec<u16> = out.moves.into_iter().filter(|m| *m != 0).collect();
        assert_eq!(moves.iter().collect::<HashSet<_>>().len(), moves.len());
        assert!(!moves.iter().any(|m| [12, 104, 153].contains(m)));
    }
}

#[test]
fn chosen_set_is_used_as_is() {
    let out = chosen(json!([[[57, 89, 14, 85], [53], [234], 13, 66, ""]]));
    assert_eq!(out.moves, [57, 89, 14, 85]);
    assert_eq!((out.item, out.nature, out.ability), (234, 13, Some(0)));
}

#[test]
fn unusable_moves_are_replaced_by_the_next_ones() {
    let out = chosen(json!([[[57, 237, 226, 999], [89, 53], [], 3, 94, ""]]));
    assert_eq!(out.moves[..3], [57, 89, 53]);
    assert_ne!(out.moves[3], 0);
    assert_eq!(out.ability, Some(2));
}

#[test]
fn filler_does_not_repeat_a_type_first() {
    let out = chosen(json!([[[57, 89, 85], [], [], 3, 66, ""]]));
    assert_eq!(out.moves[..3], [57, 89, 85]);
    let g = Fake {
        types: (FIRE, 2),
        empty: false,
    };
    let last = g.move_data(out.moves[3]).expect("attaque");
    assert!(last.cat == 0 || ![WATER, 4, ELECTRIC].contains(&last.kind));
}

#[test]
fn nature_never_lowers_a_used_attack() {
    let g = Fake {
        types: (FIRE, 2),
        empty: false,
    };
    for role in [
        "Staller",
        "Bulky Support",
        "Wallbreaker",
        "Fast Attacker",
        "Setup Sweeper",
    ] {
        for seed in 0..20 {
            let out = build(Setup {
                seed,
                sets: Some(json!([[[], [57, 89, 85, 53, 14, 200], [], -1, 0, role]])),
                ..Setup::default()
            });
            for m in out.moves {
                let lowered: &[u8] = match g.move_data(m).expect("attaque").cat {
                    1 => &[5, 10, 15, 20],
                    2 => &[3, 8, 13, 23],
                    _ => &[],
                };
                assert!(!lowered.contains(&out.nature), "{role} {seed}");
            }
        }
    }
}

#[test]
fn ability_missing_from_the_game_is_left_alone() {
    let out = chosen(json!([[[57, 89, 85, 53], [], [273], 3, 62, ""]]));
    assert_eq!(out.ability, None);
    assert_ne!(out.item, 273);
}

#[test]
fn role_pool_only_uses_its_moves() {
    for seed in 0..20 {
        let sets = json!([[[], [57, 89, 85, 53, 14], [234], -1, 66, "Setup Sweeper"]]);
        let out = build(Setup {
            seed,
            sets: Some(sets),
            ..Setup::default()
        });
        assert!(out.moves.iter().all(|m| [57, 89, 85, 53, 14].contains(m)));
    }
}

#[test]
fn attack_follows_the_randomized_type() {
    for (kind, wanted) in [(WATER, 57), (DARK, 399)] {
        let out = build(Setup {
            types: (kind, kind),
            ..Setup::default()
        });
        assert!(out.moves.contains(&wanted));
    }
}

#[test]
fn choice_item_never_comes_with_a_status_move() {
    for (last, item) in [(14, 234), (53, 287)] {
        let out = chosen(json!([[[57, 89, 85, last], [], [287, 234], 3, 66, ""]]));
        assert_eq!(out.item, item);
    }
}

#[test]
fn sets_are_dropped_when_types_changed() {
    let count = |setup: Setup| with(setup, |g, b, _| b.sets(g, 6, 0, 6).expect("sets").len());
    assert!(count(Setup::default()) > 0);
    let changed = Setup {
        types: (WATER, WATER),
        ..Setup::default()
    };
    assert_eq!(count(changed), 0);
    let shuffled = Setup {
        vanilla: false,
        ..Setup::default()
    };
    assert_eq!(count(shuffled), 0);
}

#[test]
fn metronome_mode_is_kept() {
    let out = build(Setup {
        options: json!({"learnsets": "metronome"}),
        ..Setup::default()
    });
    assert_eq!(out.moves, [118, 0, 0, 0]);
}

#[test]
fn species_without_moves() {
    let setup = Setup {
        empty: true,
        sets: Some(json!([])),
        ..Setup::default()
    };
    let out = with(setup, |g, b, run| {
        b.build(g, run, &mon(9), None).expect("équipe").moves
    });
    assert_eq!(out, [33, 0, 0, 0]);
}

#[test]
fn type_chart_by_generation() {
    assert_eq!(effect(5, DARK, 8), 0.5);
    assert_eq!(effect(6, DARK, 8), 1.0);
    assert_eq!(effect(6, 15, 17), 0.0);
    assert_eq!(effect(5, 15, 17), 1.0);
    assert_eq!(effect(7, ELECTRIC, WATER) * effect(7, ELECTRIC, 2), 4.0);
}

#[test]
fn rom_without_randomization_is_not_called_random() {
    let label = |changes: Value| {
        let mut opts = Opts::new(&json!({}), FULL).expect("options");
        for key in crate::tables::common::STRING_DEFAULTS {
            opts.set(key, "off".into());
        }
        for (key, value) in changes.as_object().expect("options") {
            opts.set(key, value.clone());
        }
        let setup = Setup::default();
        with(setup, |_, _, run| crate::report::rom_label(&opts, run))
    };
    assert_eq!(
        label(json!({"hardcore": true, "levelCap": true})),
        "Hardcore"
    );
    assert_ne!(label(json!({"hardcore": true, "wild": "zone"})), "Hardcore");
    assert_ne!(label(json!({})), "Hardcore");
}

#[test]
fn ivs_rise_with_the_level() {
    let curve: Vec<u8> = (1..=100).map(trainer_iv).collect();
    assert!(curve.is_sorted());
    assert_eq!([5, 12, 50, 100].map(trainer_iv), [1, 6, 31, 31]);
    for v in 0..32 {
        assert_eq!(iv_byte(v) * 31 / 255, u16::from(v));
    }
    assert_eq!((iv_byte(0), iv_byte(31)), (0, 255));
    assert_eq!([0, 6, 16, 31].map(|v| iv_byte6(0, v)), [0, 6, 16, 31]);
    assert_eq!(
        (iv_byte6(250, 6), iv_byte6(250, 31), iv_byte6(160, 6)),
        (26, 31, 6)
    );
}

#[test]
fn only_the_ace_of_a_boss_is_perfect() {
    with(Setup::default(), |g, _, run| {
        let mut hard = Hardcore::new(g, run, 4, None).expect("hardcore");
        for (cat, wanted) in [(Cat::Boss, [6, 31, 6]), (Cat::Regular, [6, 7, 6])] {
            let mut mons = [12, 14, 12].map(|level| Mon { level, ..mon(6) });
            hard.equip(g, run, cat, &mut mons, "Albert")
                .expect("équipe");
            assert_eq!(mons.map(|m| m.ivs), wanted);
        }
    });
}

#[test]
fn gold_class_ivs_never_drop_and_never_make_a_shiny() {
    assert_eq!(class_dvs([0x9A, 0x77], 9), [0x9A, 0x77]);
    assert_eq!(class_dvs([0x9A, 0x77], 60), [0xFF, 0xFF]);
    for old in [[0, 0], [0xEA, 0xAA], [0x98, 0x88]] {
        for level in 1..=100 {
            let [a, b] = class_dvs(old, level);
            assert!(!(a & 15 == 10 && b == 0xAA && a >> 4 & 2 != 0));
        }
    }
}

#[test]
fn team_size_grows_with_level() {
    let boss = [8, 14, 30, 50].map(|level| team_size(Cat::Boss, 2, level));
    assert_eq!(boss, [2, 3, 5, 6]);
    assert_eq!(team_size(Cat::Regular, 1, 60), 1);
}

#[test]
fn level_caps_never_go_down() {
    let level = |id: usize| Ok([0, 14, 12, 30, 0][id]);
    let steps: [&[usize]; 5] = [&[1], &[2], &[3, 1], &[4], &[]];
    assert_eq!(
        level_caps(&steps, level).expect("plafonds"),
        [14, 14, 30, 30, 30]
    );
}

#[test]
fn cap_receives_the_final_levels() {
    let steps: [&[usize]; 2] = [&[1], &[2, 3]];
    let caps = level_caps(&steps, |id| Ok([0, 12, 20, 25][id])).expect("plafonds");
    assert_eq!(caps, [12, 25]);
    assert_eq!(boss_ids(&steps), BTreeSet::from([1, 2, 3]));
    assert_eq!(boss_ids(&[]), BTreeSet::new());
    let mut log = Vec::new();
    assert!(apply_cap(&mut log, |lines| {
        lines.push("Level cap : 12, 25".into());
        true
    }));
    assert_eq!(log, ["Niveau maximum : 12, 25"]);
}

#[test]
fn data_covers_every_generation() {
    let raw = std::fs::read(resources().data.join("strat_sets.json")).expect("sets");
    let data: Value = serde_json::from_slice(&raw).expect("sets");
    for (generation, count) in [(2, 251), (3, 386), (4, 493), (5, 649), (6, 721), (7, 807)] {
        let block = data[generation.to_string()].clone();
        let block: Strategies = serde_json::from_value(block).expect("génération");
        assert_eq!(block.types.len(), count);
        assert!(block.sets.len() > 130);
        assert!(block.items.contains_key("leftovers"));
        for StratSet(moves, more, _, nature, ability, _) in block.sets.values().flatten() {
            assert!(moves.len() >= 3 || !moves.is_empty() || !more.is_empty());
            assert!((-1..25).contains(nature));
            assert!(generation > 2 || *nature < 0 && *ability == 0);
        }
    }
}
