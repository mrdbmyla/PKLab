use super::blocks::storage;
use super::config::Config;
use crate::console::Console;
use crate::mon::Mon;
use pklab_save::mon::Decoded;
use pklab_save::pk::{decode_pk3, PK3_BOX};

const SIZE: usize = 0x83D0;
const NAMES: usize = 0x8344;

pub(super) fn read(console: &mut dyn Console, config: &Config) -> Option<Vec<Mon>> {
    let at = storage(console, config)?;
    if at & 3 != 0 || !(0x0200_0000..=0x0204_0000 - SIZE as u32).contains(&at) {
        return None;
    }
    let mut raw = vec![0; SIZE];
    console.read(at, &mut raw);
    if *raw.first()? >= 14
        || !raw
            .get(NAMES..0x83C2)?
            .as_chunks::<9>()
            .0
            .iter()
            .all(|name| name.contains(&0xFF))
    {
        return None;
    }
    let mut mons = vec![];
    for cell in raw.get(4..NAMES)?.as_chunks::<PK3_BOX>().0 {
        if cell.iter().all(|byte| *byte == 0) {
            continue;
        }
        let flags = *cell.get(0x13)?;
        let Decoded::Good(mon) = decode_pk3(cell)? else {
            return None;
        };
        if flags & 1 != 0 {
            return None;
        }
        mons.push(Mon {
            species: u16::try_from(mon.species?).ok()?,
            pid: Some(mon.pid),
            egg: mon.egg,
            shiny: mon.shiny,
            level: (mon.met_level != 0).then_some(mon.met_level),
            ..Mon::default()
        });
    }
    Some(mons)
}
