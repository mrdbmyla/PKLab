mod support;

use pklab_data::pyrand::PyRandom;
use pklab_rom::items::{mix, mix_where, other, renew_shops};
use pklab_rom::pick::{Family, Picker};
use pklab_rom::randomize_bytes;
use serde_json::json;
use support::{resources, rom_path};

fn picker(seed: u32) -> Picker {
    let rng = PyRandom::from_text(&seed.to_string());
    Picker::new(rng, &Family::default(), 1, false)
}

fn sorted(items: &[u16]) -> Vec<u16> {
    let mut items = items.to_vec();
    items.sort_unstable();
    items
}

#[test]
fn a_mix_keeps_the_items_and_moves_them_all() {
    let old = [1, 1, 1, 1, 2, 2, 3, 4, 5, 90];
    for seed in 0..300 {
        let new = mix(&mut picker(seed), &old);
        assert_eq!(sorted(&new), sorted(&old));
        assert!(old.iter().zip(&new).all(|(a, b)| a != b), "{seed} {new:?}");
        let new = mix_where(&mut picker(seed), &old, |i| *i < 90);
        assert_eq!(new[9], 90);
        assert!(old[..9].iter().zip(&new).all(|(a, b)| a != b));
    }
}

#[test]
fn a_mix_without_enough_other_items_keeps_the_fewest() {
    for seed in 0..100 {
        let old = [1, 1, 1, 1, 2, 3];
        let new = mix(&mut picker(seed), &old);
        assert_eq!(old.iter().zip(&new).filter(|(a, b)| a == b).count(), 2);
    }
    assert_eq!(mix(&mut picker(1), &[7_u16]), [7]);
    assert!(mix::<u16>(&mut picker(1), &[]).is_empty());
}

#[test]
fn a_draw_never_gives_the_old_item_back() {
    for seed in 0..100 {
        assert_eq!(other(&mut picker(seed), &[4, 5], 4).expect("tirage"), 5);
        assert_eq!(other(&mut picker(seed), &[4], 4).expect("tirage"), 4);
    }
}

#[test]
fn shops_change_every_item_without_selling_one_twice() {
    let old = vec![vec![4, 10, 11, 12], vec![4, 10, 13], vec![11, 14]];
    let pool = [10, 11, 12, 13, 14, 15];
    for seed in 0..300 {
        let mut lists = old.clone();
        renew_shops(&mut picker(seed), &old, &mut lists, |i| *i != 4, &pool).expect("magasins");
        for (a, b) in old.iter().zip(&lists) {
            assert!(a.iter().zip(b).all(|(x, y)| (x == y) == (*x == 4)));
            assert!((1..b.len()).all(|k| !b[..k].contains(&b[k])), "{b:?}");
        }
    }
}

fn found_items(rom: &[u8], call: u8) -> Vec<(usize, u16)> {
    let fits = |r: &[u8]| {
        r[..3] == [0x1A, 0, 0x80] && r[5..8] == [0x1A, 1, 0x80] && r[10..] == [0x09, call]
    };
    let places = rom.windows(12).enumerate().filter(|(_, r)| fits(r));
    let read = |(at, r): (usize, &[u8])| (at + 3, u16::from_le_bytes([r[3], r[4]]));
    places.map(read).collect()
}

#[test]
fn gba_items_all_change_and_key_items_stay() {
    for name in ["em", "ru", "sa", "rf", "vf"] {
        let src = rom_path(name);
        let Ok(rom) = std::fs::read(&src) else {
            continue;
        };
        let ground = found_items(&rom, 1);
        let gifts = found_items(&rom, 0);
        assert!(ground.len() > 130);
        for mode in ["shuffle", "random"] {
            for seed in 1..=4 {
                let options = json!({"wild": "off", "seed": seed, "fieldItems": mode});
                let out = randomize_bytes(&resources("fr"), &src, rom.clone(), &options, None);
                let new = out.expect("ROM").rom;
                assert_eq!(new.len(), rom.len());
                let now = |at: usize| u16::from_le_bytes([new[at], new[at + 1]]);
                let key = |i: u16| (259..=288).contains(&i) || (339..=376).contains(&i);
                for (at, item) in &ground {
                    assert_eq!(now(*at) == *item, key(*item), "{name} {mode} {seed} {item}");
                }
                let kept = |i: u16| key(i) || i >= 289 || matches!(i, 1 | 4 | 46 | 47);
                assert!(gifts.iter().all(|(at, i)| !kept(*i) || now(*at) == *i));
                let changed = gifts.iter().filter(|(at, i)| now(*at) != *i);
                let wanted = if name == "rf" || name == "vf" { 1 } else { 30 };
                assert!(changed.count() >= wanted, "{name} {mode} {seed}");
            }
        }
    }
}
