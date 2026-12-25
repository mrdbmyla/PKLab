use super::{Look, Seen};
use crate::game::{Cabin, Link};
use crate::live::CtrDraft;
use crate::unix_now;
use pklab_live::ctr::{Game, Reader};
use pklab_save::file::random_word;
use std::collections::BTreeSet;
use std::time::Duration;

const TABLE: usize = 624 * 4;
const LAST: u32 = 624;
const LEAST_WORDS: usize = 620;
const EVEN: std::ops::RangeInclusive<usize> = 237..=387;
const BLOCK: [u32; 2] = [0x5544, 0x9E4];
const BLOCK_HEAD: u32 = 0x30;
const LOOKS: usize = 20;
const LOOK_EVERY: Duration = Duration::from_millis(50);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Luck {
    table: u32,
    index: u32,
    tiny: Option<u32>,
}

const fn at(table: u32, index: u32, tiny: Option<u32>) -> Luck {
    Luck { table, index, tiny }
}

const XY: &[Luck] = &[at(0x08C5_284C, 0x08C5_2848, Some(0x08C5_2808))];
const ORAS: &[Luck] = &[
    at(0x08C5_9E48, 0x08C5_9E44, Some(0x08C5_9E04)),
    at(0x08C5_5E68, 0x08C5_5E64, Some(0x08C5_5E24)),
];
const SM: &[Luck] = &[at(0x3319_5B7C, 0x3319_653C, None)];
const USUM: &[Luck] = &[at(0x330D_35CC, 0x330D_3F8C, None)];

fn places(game: &str) -> &'static [Luck] {
    match game {
        "POKEMON X" | "POKEMON Y" => XY,
        "POKEMON OR" | "POKEMON AS" => ORAS,
        "POKEMON S" | "POKEMON M" => SM,
        "POKEMON US" | "POKEMON UM" => USUM,
        _ => &[],
    }
}

pub fn supported(game: &str) -> bool {
    !places(game).is_empty()
}

fn random(size: usize) -> Vec<u8> {
    let words = std::iter::repeat_with(random_word);
    words.flat_map(u64::to_le_bytes).take(size).collect()
}

fn read(cabin: &mut Cabin, at: u32, size: usize) -> Option<Vec<u8>> {
    cabin.spans(&[(at, size)]).ok()?.pop()?
}

fn position(cabin: &mut Cabin, luck: Luck) -> Option<u32> {
    let raw = read(cabin, luck.index, 4)?;
    let at = u32::from_le_bytes(raw.try_into().ok()?);
    (at <= LAST).then_some(at)
}

fn is_random(table: &[u8]) -> bool {
    let words = || table.as_chunks().0.iter().map(|w| u32::from_le_bytes(*w));
    let even = |bit: u32| EVEN.contains(&words().filter(|word| word >> bit & 1 == 1).count());
    words().collect::<BTreeSet<_>>().len() >= LEAST_WORDS && (0..32).all(even)
}

fn table(cabin: &mut Cabin, luck: Luck) -> Option<Vec<u8>> {
    position(cabin, luck)?;
    if let Some(tiny) = luck.tiny {
        read(cabin, tiny, 16)?.iter().find(|byte| **byte != 0)?;
    }
    read(cabin, luck.table, TABLE).filter(|table| is_random(table))
}

fn is_framed(cabin: &mut Cabin, luck: Luck) -> bool {
    let start = luck.index - BLOCK_HEAD;
    let next = luck.table + TABLE as u32;
    let mut words = |at| -> Option<[u32; 3]> {
        let raw = read(cabin, at, 12)?;
        let mut words = raw.as_chunks().0.iter().map(|w| u32::from_le_bytes(*w));
        Some([words.next()?, words.next()?, words.next()?])
    };
    let sound = |[mark, size, _]: [u32; 3]| [mark, size] == BLOCK;
    luck.tiny.is_some()
        && words(start).is_some_and(sound)
        && words(next).is_some_and(|[mark, _, before]| [mark, before] == [BLOCK[0], start])
}

fn is_there(link: &Link, luck: Luck) -> bool {
    let sound = link.call(move |cabin| {
        let sound = table(cabin, luck).is_some();
        (sound, sound && is_framed(cabin, luck))
    });
    let (is_sound, is_framed) = sound.unwrap_or_default();
    is_framed || is_sound && moves(link, luck)
}

fn moves(link: &Link, luck: Luck) -> bool {
    let look = || link.call(move |cabin| position(cabin, luck)).ok()?;
    let Some(first) = look() else {
        return false;
    };
    for _ in 0..LOOKS {
        std::thread::sleep(LOOK_EVERY);
        match look() {
            None => return false,
            Some(now) if now != first => return true,
            Some(_) => {}
        }
    }
    false
}

fn write(cabin: &mut Cabin, luck: Luck) -> Option<()> {
    let old = table(cabin, luck)?;
    cabin.poke(luck.table, random(TABLE)).ok()?;
    let changed = read(cabin, luck.table, TABLE)? != old;
    cabin.poke(luck.index, LAST.to_le_bytes().into()).ok()?;
    if let Some(tiny) = luck.tiny {
        cabin.poke(tiny, random(16)).ok()?;
    }
    changed.then_some(())
}

pub(super) fn reseed(link: &Link) -> bool {
    let game = link.title().and_then(Game::of_title);
    let places = game.map_or(&[][..], |game| places(game.key));
    let Some(luck) = places.iter().copied().find(|luck| is_there(link, *luck)) else {
        return false;
    };
    let done = link.call(move |cabin| write(cabin, luck));
    done.is_ok_and(|done| done.is_some())
}

#[derive(Default)]
pub(super) struct Watcher(Reader);

impl Watcher {
    pub fn look(&mut self, link: &Link) -> Look {
        let now = unix_now();
        if self.0.watch(link.title(), now).is_none() {
            return Look::default();
        }
        let Some(found) = self.0.snapshot(&mut CtrDraft::new(link), now) else {
            return Look::default();
        };
        Look {
            ready: !found.party.is_empty(),
            party: found.party.iter().map(Seen::of).collect(),
            foes: found.foes.iter().map(Seen::of).collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_3ds_game_has_its_luck_table() {
        for game in Game::all() {
            assert!(supported(game.key));
            for luck in places(game.key) {
                let apart = luck.index.abs_diff(luck.table) as usize;
                assert!(apart == 4 || apart == TABLE);
                assert_eq!(luck.tiny.is_none(), game.gen == 7);
            }
        }
        assert_eq!(places("POKEMON OR").len(), 2);
        assert_eq!(places("POKEMON OR"), places("POKEMON AS"));
        assert_eq!(Game::all().len(), 8);
        assert!(!supported("POKEMON B2"));
    }

    #[test]
    fn only_a_random_table_is_accepted() {
        let raw = |word: &dyn Fn(u32) -> u32| -> Vec<u8> {
            (0..LAST).flat_map(|i| word(i).to_le_bytes()).collect()
        };
        assert!((0..200).all(|_| is_random(&random(TABLE))));
        assert!(!is_random(&raw(&|_| 0)));
        assert!(!is_random(&raw(&|i| i)));
        assert!(!is_random(&raw(&|i| 0x08C5_0000 + 0x1234 * i)));
        assert!(!is_random(&raw(&|i| if i % 2 == 0 {
            0x5A5A_5A5A
        } else {
            !0x5A5A_5A5A
        })));
    }
}
