use crate::mon::{status_key, Genes, Mon, Spread};
use crate::tables::{
    ABILITIES, EFFECT, FORM_TYPES, GEN6_TYPES, MODERN_TYPES, NATURES, SPECIES, TYPE_NAMES,
};
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;

pub const SHINY_THRESHOLD: u32 = 8;

const HIDDEN_POWER_TYPES: usize = 1;
const FAIRY: usize = 18;
const STEEL: u8 = 9;

pub type TypeOverrides = BTreeMap<u16, (u8, Option<u8>)>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Chart {
    #[default]
    Classic,
    Modern,
    Gen6,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Kind {
    pub name: &'static str,
    pub first: u8,
    pub second: Option<u8>,
}

fn pair((first, second): (u8, u8)) -> (u8, Option<u8>) {
    (first, (second != 0).then_some(second))
}

fn row<K: PartialEq + Copy>(table: &[(K, (u8, u8))], key: K) -> Option<(u8, Option<u8>)> {
    let found = table.iter().find(|(id, _)| *id == key)?;
    Some(pair(found.1))
}

pub fn species_name(species: u16) -> Option<&'static str> {
    let index = usize::from(species).checked_sub(1)?;
    SPECIES.get(index).map(|(name, _, _)| *name)
}

pub fn species_data(
    species: u16,
    form: u8,
    chart: Chart,
    overrides: &TypeOverrides,
) -> Option<Kind> {
    let index = usize::from(species).checked_sub(1)?;
    let &(name, first, second) = SPECIES.get(index)?;
    let changed = overrides.get(&species).copied().or_else(|| match chart {
        Chart::Classic => None,
        Chart::Modern => row(MODERN_TYPES, species),
        Chart::Gen6 => row(FORM_TYPES, (species, form)).or_else(|| row(GEN6_TYPES, species)),
    });
    let (first, second) = changed.unwrap_or_else(|| pair((first, second)));
    Some(Kind {
        name,
        first,
        second,
    })
}

fn type_name(kind: u8) -> &'static str {
    let index = usize::from(kind).wrapping_sub(1);
    TYPE_NAMES.get(index).copied().unwrap_or_default()
}

fn effect(attack: usize, defence: u8, chart: Chart) -> u32 {
    if chart != Chart::Classic && defence == STEEL && matches!(attack, 8 | 17) {
        return 100;
    }
    let column = usize::from(defence).wrapping_sub(1);
    let row = EFFECT.get(attack.wrapping_sub(1));
    row.and_then(|row| row.get(column))
        .map_or(100, |value| u32::from(*value))
}

fn combined(attack: usize, first: u8, second: Option<u8>, chart: Chart) -> u32 {
    effect(attack, first, chart) * second.map_or(100, |kind| effect(attack, kind, chart))
}

const IMMUNE: u32 = 0;
const NEUTRAL: u32 = 10_000;
const DOUBLE: u32 = 20_000;
const QUADRUPLE: u32 = 40_000;

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Matchups {
    pub weak4: Vec<&'static str>,
    pub weak2: Vec<&'static str>,
    pub resist: Vec<&'static str>,
    pub immune: Vec<&'static str>,
}

pub fn matchups(first: u8, second: Option<u8>, chart: Chart) -> Matchups {
    let mut out = Matchups::default();
    let attacks = if chart == Chart::Classic {
        FAIRY - 1
    } else {
        FAIRY
    };
    for attack in 1..=attacks {
        let name = type_name(attack as u8);
        match combined(attack, first, second, chart) {
            IMMUNE => out.immune.push(name),
            QUADRUPLE => out.weak4.push(name),
            DOUBLE => out.weak2.push(name),
            value if value < NEUTRAL => out.resist.push(name),
            _ => {}
        }
    }
    out
}

#[derive(Debug, Clone, PartialEq)]
pub struct Player {
    pub label: String,
    pub mon: Mon,
    pub kind: Kind,
}

impl Player {
    pub(crate) fn is_known(&self) -> bool {
        self.mon.hp_max.is_some_and(|most| most > 1)
    }
}

fn threats(foe: &Kind, players: &[Player], chart: Chart) -> (Vec<String>, Vec<String>) {
    let (mut four, mut two) = (vec![], vec![]);
    for player in players {
        let hit = |kind: u8| {
            let own = &player.kind;
            combined(usize::from(kind), own.first, own.second, chart)
        };
        let (mut worst, mut by) = (hit(foe.first), foe.first);
        if let Some(second) = foe.second {
            if hit(second) > worst {
                (worst, by) = (hit(second), second);
            }
        }
        let label = format!("{} ({})", player.kind.name, type_name(by));
        match worst {
            QUADRUPLE => four.push(label),
            DOUBLE => two.push(label),
            _ => {}
        }
    }
    (four, two)
}

pub fn ability_and_nature(
    species: u16,
    pid: u32,
    slot: u8,
) -> (Option<&'static str>, Option<&'static str>) {
    let abilities = usize::from(species)
        .checked_sub(1)
        .and_then(|index| ABILITIES.get(index));
    let ability =
        abilities.map(|(first, second, _)| second.filter(|_| slot == 1).unwrap_or(*first));
    (ability, nature_name((pid % 25) as u8))
}

pub fn nature_name(nature: u8) -> Option<&'static str> {
    NATURES.get(usize::from(nature)).copied()
}

pub fn modern_ability(species: u16, pid: u32, gen: u8, hidden: bool) -> Option<&'static str> {
    let index = usize::from(species).checked_sub(1)?;
    let (first, second, rare) = ABILITIES.get(index)?;
    let slot = if gen == 5 { pid >> 16 } else { pid } & 1;
    let rare = rare.filter(|_| gen == 5 && hidden);
    rare.or(second.filter(|_| slot == 1)).or(Some(first))
}

pub fn slot_ability(species: u16, slot: u8) -> Option<&'static str> {
    let index = usize::from(species).checked_sub(1)?;
    let (first, second, rare) = ABILITIES.get(index)?;
    let other = match slot {
        2 => *second,
        4 => *rare,
        _ => None,
    };
    other.or(Some(first))
}

fn hidden_power_type(index: u32) -> &'static str {
    let index = index as usize + HIDDEN_POWER_TYPES;
    TYPE_NAMES.get(index).copied().unwrap_or_default()
}

fn hidden_power_gen2(dvs: Spread) -> Option<(&'static str, u32)> {
    let [atk, def, spe, spc] = [dvs.atk, dvs.def, dvs.spe, dvs.spa].map(u32::from);
    if [atk, def, spe, spc].iter().any(|value| *value > 15) {
        return None;
    }
    let bits = (atk >> 3) + 2 * (def >> 3) + 4 * (spe >> 3) + 8 * (spc >> 3);
    let kind = hidden_power_type(4 * (atk % 4) + def % 4);
    Some((kind, (5 * bits + spc % 4) / 2 + 31))
}

fn hidden_power_modern(ivs: Spread, fixed: bool) -> Option<(&'static str, u32)> {
    let values = ivs.in_game_order().map(u32::from);
    if values.iter().any(|value| *value > 31) {
        return None;
    }
    let sum = |bit: u32| -> u32 {
        let bits = values.iter().enumerate();
        bits.map(|(i, value)| ((value >> bit) & 1) << i).sum()
    };
    let power = if fixed { 60 } else { sum(1) * 40 / 63 + 30 };
    Some((hidden_power_type(sum(0) * 15 / 63), power))
}

pub fn hidden_power(genes: Option<Genes>, fixed: bool) -> Option<(&'static str, u32)> {
    match genes? {
        Genes::Dvs(dvs) => hidden_power_gen2(dvs),
        Genes::Ivs(ivs) => hidden_power_modern(ivs, fixed),
    }
}

pub fn serialize_mon(
    label: &str,
    mon: &Mon,
    chart: Chart,
    overrides: &TypeOverrides,
    players: Option<&[Player]>,
) -> Option<Map<String, Value>> {
    let kind = species_data(mon.species, mon.form, chart, overrides)?;
    let found = matchups(kind.first, kind.second, chart);
    let power = hidden_power(mon.genes, mon.fixed_hidden_power)
        .map(|(kind, power)| json!({"type": kind, "power": power}));
    let Value::Object(mut out) = json!({
        "label": label,
        "id": mon.species,
        "name": kind.name,
        "type1": type_name(kind.first),
        "type2": kind.second.map(type_name),
        "level": mon.level,
        "ability": mon.ability,
        "nature": mon.nature,
        "hpCur": mon.hp,
        "hpMax": mon.hp_max,
        "ivs": mon.genes.map(Genes::to_json),
        "evs": mon.evs.map(Spread::to_json),
        "hiddenPower": power,
        "pid": mon.pid,
        "shiny": mon.shiny,
        "status": status_key(mon.status),
        "weak4": found.weak4,
        "weak2": found.weak2,
        "resist": found.resist,
        "immune": found.immune,
    }) else {
        return None;
    };
    if let Some(ability) = mon.ability_id {
        out.insert("abilityId".into(), ability.into());
    }
    if let Some(moves) = mon.moves {
        out.insert("moves".into(), json!(moves));
    }
    if let Some(pp) = mon.pp {
        out.insert("pp".into(), json!(pp));
    }
    if let Some(most) = mon.pp_max {
        out.insert("ppMaxMoves".into(), json!(most));
    }
    if let Some(players) = players {
        let (four, two) = threats(&kind, players, chart);
        out.insert("threat4".into(), json!(four));
        out.insert("threat2".into(), json!(two));
    }
    Some(out)
}
