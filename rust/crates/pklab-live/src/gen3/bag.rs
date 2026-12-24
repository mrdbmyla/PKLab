use super::config::{Config, Pocket};
use super::{Bag, Reader};
use crate::console::Console;

const OWNED_AT: u32 = 0x28;
const MOST_CARRIED: u16 = 99;

impl Reader {
    pub(super) fn read_bag(
        &mut self,
        console: &mut dyn Console,
        config: &Config,
        first: u32,
        now: f64,
    ) -> Option<Bag> {
        let (key, second) = self.resolve_bag(console, config, first, now)?;
        let base = first.wrapping_add(config.balls.at);
        let slots = (0..config.balls.slots).map(|slot| {
            let at = base.wrapping_add(slot * 4);
            let item = console.load16(at);
            (item, console.load16(at.wrapping_add(2)) ^ key as u16)
        });
        let balls = slots
            .filter(|(item, quantity)| *item != 0 && (1..=999).contains(quantity))
            .collect();
        let mut owned = [0; 49];
        console.read(second.wrapping_add(OWNED_AT), &mut owned);
        Some(Bag { balls, owned })
    }
}

pub(super) fn give(
    console: &mut dyn Console,
    first: u32,
    key: u16,
    pocket: &Pocket,
    item: u16,
    quantity: u16,
) -> Option<u16> {
    let base = first.wrapping_add(pocket.at);
    for slot in 0..pocket.slots {
        let at = base.wrapping_add(slot * 4);
        let held = console.load16(at);
        let raw = console.load16(at.wrapping_add(2));
        let empty = held == 0 && raw == key;
        if held == item || empty {
            let total = (raw ^ key).saturating_add(quantity).min(MOST_CARRIED);
            console.write(at, &item.to_le_bytes());
            console.write(at.wrapping_add(2), &(total ^ key).to_le_bytes());
            return Some(total);
        }
    }
    None
}
