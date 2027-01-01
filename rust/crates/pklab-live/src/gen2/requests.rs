use super::order::reorder;
use super::read::{in_battle, party_ok, Ram};
use super::{Game, Layout, Reader, Sites, BALL_CAP, ITEM_CAP, MON_SIZE};
use crate::bytes::{find_masked, hex, unhex};
use crate::console::Console;
use crate::request::{pp_table, Answer, Request, CHANGED, IN_BATTLE, OUTSIDE, UNKNOWN};
use std::collections::BTreeMap;

const NOT_LOADED: &str = "partie non chargée";
const MASTER_BALL: u8 = 1;
const RARE_CANDY: u8 = 0x20;
const MAX_MONEY: u32 = 999_999;
const QUANTITY: u8 = 99;
const EXP_BANK: usize = 0x3C000;
const RAM: std::ops::Range<u32> = 0xC000..0xE000;

const EXP_SHARE_CODE: [Option<u8>; 11] = [
    Some(0x7E),
    Some(0xE1),
    Some(0xFE),
    Some(0x39),
    None,
    None,
    Some(0x7A),
    Some(0xB1),
    Some(0x57),
    Some(0xCB),
    Some(0x21),
];
const EXP_SPLIT_CODE: [Option<u8>; 11] = [
    Some(0xAF),
    Some(0xCB),
    Some(0x38),
    Some(0x8A),
    Some(0x57),
    Some(0x0D),
    Some(0x20),
    Some(0xF8),
    Some(0xFE),
    Some(0x02),
    None,
];

fn give(ram: &mut Ram, count_at: u32, cap: u32, item: u8) -> Answer {
    let count = u32::from(ram.u8(count_at));
    if count > cap {
        return Err("sac non localisé (vérifie que la partie est bien chargée)".into());
    }
    for slot in 0..count {
        if ram.u8(count_at + 1 + slot * 2) == item {
            ram.write(count_at + 2 + slot * 2, QUANTITY);
            return Ok(String::new());
        }
    }
    if count >= cap {
        return Err("sac plein".into());
    }
    for (at, value) in (count_at + 1 + count * 2..).zip([item, QUANTITY, 0xFF]) {
        ram.write(at, value);
    }
    ram.write(count_at, count as u8 + 1);
    Ok(String::new())
}

fn heal(ram: &mut Ram, layout: &Layout, base: &BTreeMap<u32, u32>) -> Answer {
    if in_battle(ram, layout) {
        return Err("pas pendant un combat".into());
    }
    let count = u32::from(ram.u8(layout.party));
    for slot in 0..count {
        let mon = layout.party + 8 + slot * MON_SIZE;
        for k in 0..4 {
            let number = ram.u8(mon + 2 + k);
            let Some(base) = base.get(&number.into()).filter(|_| number != 0) else {
                continue;
            };
            let ups = ram.u8(mon + 23 + k) >> 6;
            let most = base.saturating_add(u32::from(ups) * (base / 5).min(7));
            ram.write(mon + 23 + k, ups << 6 | most.min(63) as u8);
        }
        let hp_max: [u8; 2] = ram.bytes(mon + 0x24);
        for (at, value) in (mon + 0x22..).zip(hp_max) {
            ram.write(at, value);
        }
        ram.write(mon + 0x20, 0);
    }
    Ok(count.to_string())
}

fn holds(ram: &mut Ram, at: u32, bytes: &[u8]) -> bool {
    (at..).zip(bytes).all(|(at, byte)| ram.u8(at) == *byte)
}

impl Reader {
    fn exp_sites(&mut self, console: &mut dyn Console) -> Option<Sites> {
        if self.exp_sites.is_none() {
            let mut bank = vec![0; 0x4000];
            console.read_rom(EXP_BANK, &mut bank);
            let share = EXP_BANK + find_masked(&bank, &EXP_SHARE_CODE)?;
            let split = EXP_BANK + find_masked(&bank, &EXP_SPLIT_CODE)?;
            self.exp_sites = Some([
                (share + 4, 0x20, 0x00),
                (share + 5, 0x03, 0x00),
                (split + 10, 0xD8, 0xC9),
            ]);
        }
        self.exp_sites
    }

    pub(super) fn exp_all_on(&mut self, console: &mut dyn Console) -> bool {
        let Some([(at, _, on), ..]) = self.exp_sites(console) else {
            return false;
        };
        let mut byte = [0];
        console.read_rom(at, &mut byte);
        byte == [on]
    }

    fn set_exp_all(&mut self, console: &mut dyn Console, on: bool) -> Answer {
        let Some(sites) = self.exp_sites(console) else {
            return Err("calcul d'expérience introuvable".into());
        };
        for (at, off_byte, on_byte) in sites {
            console.write_rom(at, &[if on { on_byte } else { off_byte }]);
        }
        if self.exp_all_on(console) != on {
            return Err("écriture impossible".into());
        }
        Ok(u8::from(on).to_string())
    }

    pub fn request(&mut self, console: &mut dyn Console, text: &str) -> Answer {
        let Some(game) = Game::detect(console) else {
            return Err("jeu non pris en charge".into());
        };
        let layout = game.layout();
        let Some(request) = Request::parse(text) else {
            return Err(UNKNOWN.into());
        };
        if let Request::ExpAll(on) = request {
            return self.set_exp_all(console, on);
        }
        if request == Request::Pc {
            return self.open_pc(console, layout);
        }
        let ram = &mut Ram(console);
        match &request {
            Request::Layout if in_battle(ram, layout) => return Err(IN_BATTLE.into()),
            Request::Layout => return Ok(game.key().into()),
            Request::Peek { at, len } => {
                if *at < RAM.start || u64::from(*at) + u64::from(*len) > u64::from(RAM.end) {
                    return Err(OUTSIDE.into());
                }
                let mut out = vec![0; *len as usize];
                ram.0.read_work_ram(*at, &mut out);
                return Ok(hex(&out));
            }
            Request::Swap { at, old, new } => {
                if in_battle(ram, layout) {
                    return Err(IN_BATTLE.into());
                }
                let (Some(old), Some(new)) = (unhex(old), unhex(new)) else {
                    return Err(CHANGED.into());
                };
                let end = u64::from(*at) + new.len() as u64;
                let inside = *at >= RAM.start && end <= u64::from(RAM.end);
                if old.len() != new.len() || !inside || !holds(ram, *at, &old) {
                    return Err(CHANGED.into());
                }
                ram.0.write_work_ram(*at, &new);
                return if holds(ram, *at, &new) {
                    Ok(String::new())
                } else {
                    Err(String::new())
                };
            }
            Request::Order(wish) => {
                let done = reorder(ram, layout, wish);
                return done.map(|()| String::new()).map_err(|no| no.to_string());
            }
            _ => {}
        }
        if !party_ok(ram, layout.party) {
            return Err(NOT_LOADED.into());
        }
        match request {
            Request::Heal(list) => heal(ram, layout, &pp_table(&list)),
            Request::Repel(steps) => {
                let steps = steps.unwrap_or(250).min(255);
                ram.0.write(layout.repel, &[steps as u8]);
                Ok(steps.to_string())
            }
            Request::Money => {
                let [_, high, middle, low] = MAX_MONEY.to_be_bytes();
                for (at, value) in (layout.money..).zip([high, middle, low]) {
                    ram.write(at, value);
                }
                Ok(MAX_MONEY.to_string())
            }
            Request::MasterBall => give(ram, layout.balls, BALL_CAP, MASTER_BALL),
            Request::RareCandy => give(ram, layout.items, ITEM_CAP, RARE_CANDY),
            _ => Err(UNKNOWN.into()),
        }
    }
}
