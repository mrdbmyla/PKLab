use super::decode::{decode, LAST_SPECIES, STATS, STATS_SIZE};
use super::memory::{block, exactly, word, Memory};
use super::Game;
use crate::bytes::{array, u16_at, u32_at};
use crate::mon::{Mon, Stages};

const TEAM: usize = 0x1C;
const TEAM_WORDS: usize = 7;
pub(super) const TABLE: usize = 4 * TEAM;
const TABLE_WORDS: usize = 4 * TEAM_WORDS;
const CHUNK: u32 = 32 * 1024;
const HEAD: usize = 0x50;
const MOVES: usize = 56;
const BATTLE_MON: usize = STATS + STATS_SIZE;
pub(super) const POINTERS: std::ops::Range<u32> = 0x0800_0000..0x4000_0000;
const HORDE: u8 = 4;
const LAST_ITEM: u16 = 959;

type Moves = ([u16; 4], [u8; 4]);

pub(super) fn moves(raw: &[u8]) -> Option<Moves> {
    let (mut moves, mut pp) = ([0; 4], [0; 4]);
    let slots = raw.as_chunks::<14>().0.iter();
    for (row, (id, left)) in slots.zip(moves.iter_mut().zip(pp.iter_mut())) {
        let [a, b, now, most, _, _, c, d, ..] = *row;
        let known = u16::from_le_bytes([a, b]);
        let sound = if known == 0 { most == 0 } else { most != 0 };
        if known > 1000 || [a, b] != [c, d] || now > most || most > 64 || !sound {
            return None;
        }
        (*id, *left) = (known, now);
    }
    (moves[0] != 0).then_some((moves, pp))
}

fn status(head: &[u8], new: bool) -> Option<u32> {
    let (start, step) = if new { (0x28, 8) } else { (0x20, 4) };
    let turns = |i: usize| u32_at(head, start + step * i);
    let [para, sleep, frozen, burn, poison] = [0, 1, 2, 3, 4].map(turns);
    let asleep = sleep?;
    if asleep & 7 != 0 {
        let left = if new {
            asleep >> 8 & 7
        } else {
            asleep >> 3 & 0xFF
        };
        return Some(left.clamp(1, 7));
    }
    let kinds = [(frozen?, 0x20), (para?, 0x40), (burn?, 0x10), (poison?, 8)];
    let found = kinds.iter().find(|(turns, _)| turns & 7 != 0);
    Some(found.map_or(0, |(_, flag)| *flag))
}

fn stages(raw: &[u8]) -> Option<Stages> {
    let [a, b, c, d, e, f, g] = array(raw, 0)?;
    let raw = [a, b, e, c, d, f, g];
    let near = raw.iter().all(|value: &u8| *value <= 12);
    near.then(|| raw.map(|value| value as i8 - 6))
}

struct Head {
    raw: Vec<u8>,
    holder: u32,
    species: u16,
    hp_max: u16,
    hp: u16,
    item: Option<u16>,
}

impl Head {
    fn read(raw: Vec<u8>) -> Option<Self> {
        let (holder, zero) = (u32_at(&raw, 0)?, u32_at(&raw, 4)?);
        let [species, hp_max, hp] = [12, 14, 16].map(|at| u16_at(&raw, at));
        let (species, hp_max, hp) = (species?, hp_max?, hp?);
        let item = u16_at(&raw, 18).filter(|item| *item <= LAST_ITEM);
        let sound = zero == 0
            && POINTERS.contains(&holder)
            && (1..=LAST_SPECIES).contains(&species)
            && (1..=999).contains(&hp_max)
            && hp <= hp_max;
        sound.then_some(Self {
            raw,
            holder,
            species,
            hp_max,
            hp,
            item,
        })
    }
}

fn mons(memory: &mut dyn Memory, game: &Game, places: &[u32]) -> Vec<Option<Mon>> {
    let new = game.gen == 7;
    let (moves_at, stages_at) = if new { (0x1FC, 0x1EA) } else { (0x116, 0x104) };
    let heads = places.iter().map(|at| (*at, HEAD));
    let extras = places
        .iter()
        .flat_map(|at| [(at + moves_at, MOVES), (at + stages_at, 7)]);
    let spans: Vec<_> = heads.chain(extras).collect();
    let mut raws = exactly(memory, &spans);
    let heads: Vec<Option<Head>> = raws
        .by_ref()
        .take(places.len())
        .map(|raw| Head::read(raw?))
        .collect();
    let extras: Vec<_> = raws.collect();

    let holders: Vec<_> = heads.iter().flatten().map(|h| (h.holder + 4, 4)).collect();
    let pointers = exactly(memory, &holders).map(|raw| u32_at(&raw?, 0));
    let pointers: Vec<_> = pointers
        .map(|at| at.filter(|at| POINTERS.contains(at)))
        .collect();
    let known: Vec<_> = pointers
        .iter()
        .flatten()
        .map(|at| (*at, BATTLE_MON))
        .collect();
    let mut stored = exactly(memory, &known);
    let mut pointers = pointers.into_iter();

    let read = |(head, extras): (Option<Head>, &[Option<Vec<u8>>])| {
        let head = head?;
        pointers.next().flatten()?;
        let mon = decode(&stored.next().flatten()?, STATS)?;
        if mon.species != head.species || mon.hp_max != Some(head.hp_max) {
            return None;
        }
        let extra = |i: usize| extras.get(i).and_then(Option::as_deref);
        let (moves, pp) = extra(0).and_then(moves).unzip();
        Some(Mon {
            hp: head.hp,
            item: head.item.unwrap_or(mon.item),
            status: status(&head.raw, new)?,
            moves,
            pp,
            stages: extra(1).and_then(stages),
            ..mon
        })
    };
    heads.into_iter().zip(extras.chunks(2)).map(read).collect()
}

type Teams = [Vec<u32>; 4];

fn teams(words: &[u32], game: &Game) -> Option<Teams> {
    let (first, last) = game.battle;
    let mut out = Teams::default();
    for (team, row) in out.iter_mut().zip(words.chunks(TEAM_WORDS)) {
        let [slots @ .., count] = row else {
            return None;
        };
        let (here, rest) = slots.split_at_checked(*count as usize)?;
        let inside = |at: &u32| (first..last).contains(at) && at.is_multiple_of(4);
        if !here.iter().all(inside) || rest.iter().any(|at| *at != 0) {
            return None;
        }
        *team = here.to_vec();
    }
    let [mine, foes, ..] = &out;
    (!mine.is_empty() && !foes.is_empty()).then_some(out)
}

fn words(raw: &[u8]) -> Vec<u32> {
    let words = raw.as_chunks().0.iter();
    words.map(|word| u32::from_le_bytes(*word)).collect()
}

pub(super) fn find_table(memory: &mut dyn Memory, game: &Game) -> Option<u32> {
    let (first, last) = game.battle;
    let chunks = (first..last).step_by(CHUNK as usize);
    let spans: Vec<_> = chunks.map(|at| (at, CHUNK as usize)).collect();
    let raws = exactly(memory, &spans).map(|raw| raw.unwrap_or(vec![0; CHUNK as usize]));
    let words: Vec<u32> = raws.flat_map(|raw| words(&raw)).collect();
    let table = |row: &[u32]| {
        let [at, _, _, _, _, _, mine, _, _, _, _, _, _, foes, ..] = row else {
            return None;
        };
        let counts = (1..=6).contains(mine) && (1..=6).contains(foes);
        let likely = counts && (first..last).contains(at);
        likely.then(|| teams(row, game)).flatten()
    };
    let rows = words.windows(TABLE_WORDS).zip((first..).step_by(4));
    let rows = rows.take(words.len().saturating_sub(TABLE_WORDS));
    for (row, at) in rows {
        let Some([mine, foes, ..]) = table(row) else {
            continue;
        };
        let firsts: Vec<u32> = mine.iter().take(1).chain(foes.first()).copied().collect();
        if mons(memory, game, &firsts).iter().all(Option::is_some) {
            return Some(at);
        }
    }
    None
}

fn style(memory: &mut dyn Memory, game: &Game, table: u32) -> u8 {
    let (back, most) = if game.gen == 7 { (4, 3) } else { (0x7C, 4) };
    let mut setup = word(memory, table - back);
    if game.gen == 7 && setup != 0 {
        setup = word(memory, setup.wrapping_add(0xC));
    }
    if !POINTERS.contains(&setup) {
        return 0;
    }
    match block(memory, setup, 2).as_deref() {
        Some([_, style]) if *style <= most => *style,
        _ => 0,
    }
}

pub(super) struct Field {
    pub mine: Vec<Mon>,
    pub foes: Vec<Mon>,
    pub bench: Vec<u32>,
}

pub(super) fn field(memory: &mut dyn Memory, game: &Game, table: u32, raw: &[u8]) -> Option<Field> {
    let teams = teams(&words(raw), game)?;
    let [_, places, others @ ..] = &teams;
    let places = places.clone();
    let duel = others.iter().all(Vec::is_empty);
    let mut found = mons(memory, game, &teams.concat()).into_iter();
    let mut teams = teams
        .into_iter()
        .map(|team| found.by_ref().take(team.len()).collect::<Vec<_>>());
    let mut sides = [vec![], vec![]];
    for (i, team) in teams.by_ref().enumerate() {
        let [mine, foes] = &mut sides;
        let side = if i % 2 == 0 { mine } else { foes };
        if !team.is_empty() {
            side.push(team);
        }
    }
    let [mine, foes] = &sides;
    if [mine, foes]
        .iter()
        .any(|side| side.iter().flatten().flatten().next().is_none())
    {
        return None;
    }
    let style = style(memory, game, table);
    let bench = match sides[1].as_slice() {
        [team] if duel && style == 0 && team.iter().all(Option::is_some) => places,
        _ => vec![],
    };
    let fronts = match style {
        HORDE => [1, 5],
        style => [usize::from(style + 1).min(3); 2],
    };
    let mut sides = sides.into_iter().zip(fronts).map(|(mut side, front)| {
        let share = (front / side.len()).max(1);
        let fighters = side.iter_mut().flat_map(|team| team.iter_mut().take(share));
        for mon in fighters.flatten() {
            mon.active = true;
        }
        side.into_iter().flatten().flatten().collect::<Vec<Mon>>()
    });
    Some(Field {
        mine: sides.next()?,
        foes: sides.next()?,
        bench,
    })
}

pub(super) fn refresh(party: &mut [Mon], mine: Vec<Mon>) {
    for mon in mine {
        let known = party.iter_mut().rev().find(|known| known.pid == mon.pid);
        let Some(known) = known else {
            continue;
        };
        known.active |= mon.active;
        (known.hp, known.hp_max, known.status) = (mon.hp, mon.hp_max, mon.status);
        known.item = mon.item;
        known.level = known.level.max(mon.level);
        if mon.moves.is_some() {
            (known.moves, known.pp) = (mon.moves, mon.pp);
        }
        if mon.stages.is_some() {
            known.stages = mon.stages;
        }
    }
}
