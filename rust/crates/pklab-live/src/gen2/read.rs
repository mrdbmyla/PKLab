use super::{
    Battle, Field, Game, Layout, Position, RawMon, Reader, Snapshot, BALL_CAP, CONTEST, MON_SIZE,
    TUTORIAL,
};
use crate::console::Console;
use crate::mon::Stages;
use crate::preview::Stored;

const EGG: u8 = 0xFD;

pub(super) struct Ram<'a>(pub &'a mut dyn Console);

impl Ram<'_> {
    pub fn u8(&mut self, address: u32) -> u8 {
        let [byte] = self.bytes(address);
        byte
    }

    pub fn bytes<const N: usize>(&mut self, address: u32) -> [u8; N] {
        let mut out = [0; N];
        self.0.read_work_ram(address, &mut out);
        out
    }

    pub fn u16(&mut self, address: u32) -> u16 {
        u16::from_be_bytes(self.bytes(address))
    }

    pub fn write(&mut self, address: u32, value: u8) {
        self.0.write_work_ram(address, &[value]);
    }
}

pub(super) fn in_battle(ram: &mut Ram, layout: &Layout) -> bool {
    matches!(ram.u8(layout.battle_mode), 1 | 2)
}

pub(super) fn party_ok(ram: &mut Ram, count_at: u32) -> bool {
    let count = u32::from(ram.u8(count_at));
    if !(1..=6).contains(&count) {
        return false;
    }
    for slot in 1..=count {
        let listed = ram.u8(count_at + slot);
        if listed != EGG && !(1..=251).contains(&listed) {
            return false;
        }
    }
    if ram.u8(count_at + count + 1) != 0xFF {
        return false;
    }
    (0..count).all(|slot| {
        let mon = count_at + 8 + slot * MON_SIZE;
        let listed = ram.u8(count_at + 1 + slot);
        (listed == EGG || ram.u8(mon) == listed) && (1..=100).contains(&ram.u8(mon + 0x1F))
    })
}

fn read_mon(ram: &mut Ram, at: u32, in_battle: bool) -> Option<RawMon> {
    let species = ram.u8(at);
    if !(1..=251).contains(&species) {
        return None;
    }
    let (trainer, genes, level, status, hp) = if in_battle {
        (None, at + 6, at + 13, at + 14, at + 16)
    } else {
        (
            Some(ram.u16(at + 6)),
            at + 21,
            at + 0x1F,
            at + 0x20,
            at + 0x22,
        )
    };
    let pp_at = at + if in_battle { 8 } else { 23 };
    let mon = RawMon {
        species,
        level: ram.u8(level),
        hp: ram.u16(hp),
        hp_max: ram.u16(hp + 2),
        trainer,
        original_trainer: None,
        egg: false,
        item: ram.u8(at + 1),
        status: ram.u8(status),
        attack_defence: ram.u8(genes),
        speed_special: ram.u8(genes + 1),
        moves: ram.bytes(at + 2),
        pp: ram.bytes(pp_at).map(|pp: u8| pp & 0x3F),
        stages: None,
        active: false,
    };
    let sound =
        (1..=100).contains(&mon.level) && (1..=999).contains(&mon.hp_max) && mon.hp <= mon.hp_max;
    sound.then_some(mon)
}

fn read_stages(ram: &mut Ram, at: u32) -> Option<Stages> {
    let raw: [u8; 7] = ram.bytes(at);
    let sound = raw.iter().all(|value| (1..=13).contains(value));
    sound.then(|| raw.map(|value| value as i8 - 7))
}

pub(super) fn read_party(ram: &mut Ram, layout: &Layout) -> Vec<RawMon> {
    let count_at = layout.party;
    if !party_ok(ram, count_at) {
        return vec![];
    }
    let fighter: Option<[u8; 14]> = in_battle(ram, layout).then(|| ram.bytes(layout.battle_mon));
    let mut fighter = fighter.map(|raw| {
        let [species, item, _, _, _, _, dv_a, dv_b, _, _, _, _, _, level] = raw;
        ((species, level, dv_a, dv_b), item)
    });
    let mut out = vec![];
    for slot in 0..u32::from(ram.u8(count_at)) {
        let Some(mut mon) = read_mon(ram, count_at + 8 + slot * MON_SIZE, false) else {
            return vec![];
        };
        mon.original_trainer = Some(ram.bytes(count_at + 8 + 6 * MON_SIZE + slot * 11));
        mon.egg = ram.u8(count_at + 1 + slot) == EGG;
        if mon.egg {
            mon.hp = mon.hp_max;
        }
        let seen = (
            mon.species,
            mon.level,
            mon.attack_defence,
            mon.speed_special,
        );
        if let Some((_, item)) = fighter.take_if(|(known, _)| *known == seen) {
            mon.stages = read_stages(ram, layout.stages);
            mon.item = item;
        }
        out.push(mon);
    }
    out
}

pub(crate) fn stored_party(game: Game, data: &[u8]) -> Vec<RawMon> {
    let layout = game.layout();
    let at = layout.party;
    read_party(&mut Ram(&mut Stored { at, data }), layout)
}

fn read_enemy(ram: &mut Ram, layout: &Layout) -> (Vec<RawMon>, Option<Battle>) {
    let kind = match ram.u8(layout.battle_mode) {
        1 => Battle::Wild,
        2 => Battle::Trainer,
        _ => return (vec![], None),
    };
    let active = read_mon(ram, layout.foe, true).map(|mon| RawMon {
        stages: read_stages(ram, layout.stages + 8),
        active: true,
        ..mon
    });
    let count = u32::from(ram.u8(layout.foe_party));
    if kind == Battle::Wild || !(1..=6).contains(&count) {
        return (active.into_iter().collect(), Some(kind));
    }
    let current = u32::from(ram.u8(layout.foe_slot));
    let party = (0..count).filter_map(|slot| match &active {
        Some(active) if slot == current => Some(active.clone()),
        _ => read_mon(ram, layout.foe_party + 8 + slot * MON_SIZE, false),
    });
    (party.collect(), Some(kind))
}

fn read_balls(ram: &mut Ram, layout: &Layout) -> Option<Vec<(u8, u8)>> {
    let count = u32::from(ram.u8(layout.balls));
    if count > BALL_CAP {
        return None;
    }
    let slots = (0..count).map(|slot| {
        let [item, quantity] = ram.bytes(layout.balls + 1 + slot * 2);
        (item, quantity)
    });
    Some(
        slots
            .filter(|(item, quantity)| !matches!(item, 0 | 0xFF) && (1..=99).contains(quantity))
            .collect(),
    )
}

impl Reader {
    pub(super) fn watch_capture(&mut self, console: &mut dyn Console) {
        let Some(game) = Game::detect(console) else {
            return;
        };
        let layout = game.layout();
        let ram = &mut Ram(console);
        let is_wild = ram.u8(layout.battle_mode) == 1;
        let can_catch = is_wild && !matches!(ram.u8(layout.battle_type), TUTORIAL | CONTEST);
        let caught = ram.u8(layout.wild_caught);
        let is_caught = caught != 0 && caught == ram.u8(layout.foe);
        let is_fighting = in_battle(ram, layout);
        self.capture.step(is_fighting, can_catch, is_caught);
    }

    pub fn snapshot(&mut self, console: &mut dyn Console) -> Snapshot {
        let Some(game) = Game::detect(console) else {
            return Snapshot(None);
        };
        self.watch_capture(console);
        let layout = game.layout();
        let exp_all = self.exp_all_on(console);
        let pc = self.pc_ready(console, layout);
        let frame = console.frame_count();
        let ram = &mut Ram(console);
        let player = read_party(ram, layout);
        let (enemy, battle) = read_enemy(ram, layout);
        let battle_type = ram.u8(layout.battle_type);
        let capture_success = self.capture.is_caught();
        let may_catch = battle == Some(Battle::Wild) || capture_success;
        let capture_boxes = (may_catch && player.len() == 6)
            .then(|| super::boxes::read(ram.0, game))
            .flatten();
        let [group, map, y, x] = ram.bytes(layout.map);
        let position = Position { x, y, group, map };
        Snapshot(Some(Field {
            game,
            frame,
            position: (!player.is_empty()).then_some(position),
            look: self.look.seen(),
            time_of_day: ram.u8(layout.time_of_day),
            battle,
            battle_type,
            capture_success,
            capture_boxes,
            player,
            exp_all,
            pc,
            enemy,
            balls: read_balls(ram, layout),
            owned: ram.bytes(layout.caught),
            alone: group != 0 && ram.bytes(layout.party) == [0, 0xFF],
        }))
    }
}
