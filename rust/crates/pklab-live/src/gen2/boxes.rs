use super::{finalize, Game, RawMon};
use crate::console::Console;
use crate::mon::Mon;
use pklab_save::gen2::{self, BOX_BYTES, BOX_SLOTS, EGG, MON_BOX};
use pklab_save::Family;

const NAME: usize = 11;

fn read_box(console: &mut dyn Console, at: usize, mons: &mut Vec<Mon>) -> Option<()> {
    let mut raw = [0; BOX_BYTES];
    if !console.read_save(at, &mut raw) {
        return None;
    }
    let count = usize::from(raw[0]);
    if count > BOX_SLOTS || raw.get(count + 1) != Some(&0xFF) {
        return None;
    }
    for i in 0..count {
        let at = BOX_SLOTS + 2 + i * MON_BOX;
        let data: &[u8; MON_BOX] = raw.get(at..at + MON_BOX)?.try_into().ok()?;
        let species = data[0];
        let listed = *raw.get(i + 1)?;
        let egg = listed == EGG;
        let level = data[31];
        if !(1..=251).contains(&species)
            || (!egg && listed != species)
            || !(1..=100).contains(&level)
        {
            return None;
        }
        let name = BOX_SLOTS + 2 + BOX_SLOTS * MON_BOX + i * NAME;
        mons.push(finalize(&RawMon {
            species,
            level,
            trainer: Some(u16::from_be_bytes([data[6], data[7]])),
            original_trainer: Some(raw.get(name..name + NAME)?.try_into().ok()?),
            egg,
            attack_defence: data[21],
            speed_special: data[22],
            ..RawMon::default()
        }));
    }
    Some(())
}

pub(super) fn read(console: &mut dyn Console, game: Game) -> Option<Vec<Mon>> {
    let family = if game == Game::Crystal {
        Family::C
    } else {
        Family::Gs
    };
    let layout = gen2::layout(family);
    let mut index = [0];
    console.read_work_ram(layout.box_number as u32, &mut index);
    let active = usize::from(index[0] & 0x7F);
    if active >= 14 {
        return None;
    }
    let mut mons = vec![];
    for i in 0..14 {
        let at = if i == active {
            layout.current_box
        } else {
            (2 + i / 7) * 0x2000 + (i % 7) * 0x450
        };
        read_box(console, at, &mut mons)?;
    }
    Some(mons)
}
