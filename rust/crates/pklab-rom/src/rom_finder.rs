use crate::tables::finder::*;
use std::fs::File;
use std::io::Read;
use std::path::Path;

pub fn base_tid(tid: u64) -> u64 {
    if tid & 0x8000_0000 != 0 {
        tid & 0xFFFF_FFFF_00FF_FFFF
    } else {
        tid
    }
}

fn text(head: &[u8], start: usize, end: usize) -> String {
    let raw = head.get(start..end).unwrap_or(&[]);
    let raw = raw.split(|b| *b == 0).next().unwrap_or(&[]);
    let text: String = raw.iter().map(|b| char::from(*b)).collect();
    text.trim_end_matches(' ').to_string()
}

fn named(rows: &'static [(&str, &str)], key: &str) -> Option<&'static str> {
    rows.iter().find(|(k, _)| *k == key).map(|(_, game)| *game)
}

pub fn identify(head: &[u8]) -> Option<(&'static str, &'static str)> {
    let has = |at: usize, mark: &[u8]| head.get(at..at + mark.len()) == Some(mark);
    if head.len() >= 0xC0 && head[0xB2] == 0x96 {
        let game = named(GBA_TITLES, &text(head, 0xA0, 0xAC));
        let game = game.or_else(|| named(GBA_CODES, &text(head, 0xAC, 0xAF)));
        if let Some(game) = game {
            return Some(("mgba", game));
        }
    }
    if head.len() >= 0x150 && has(0x104, &[0xCE, 0xED, 0x66, 0x66]) {
        if let Some(game) = named(GBC_TITLES, &text(head, 0x134, 0x13F)) {
            return Some(("mgba", game));
        }
    }
    if head.len() >= 0x160 && has(0x15C, &[0x56, 0xCF]) {
        let title = text(head, 0, 12);
        let known = NDS_TITLES.iter().find(|t| **t == title).copied();
        let game = known.or_else(|| named(NDS_CODES, &text(head, 0x0C, 0x0F)));
        if let Some(game) = game {
            return Some(("melonds", game));
        }
    }
    let tid = base_tid(crate::ctr::read_tid(head)?);
    let found = CTR_TITLES.iter().find(|(id, _)| *id == tid);
    found.map(|(_, game)| ("azahar", *game))
}

pub fn is_ctr(path: &Path) -> bool {
    crate::rom_read::ext(path, CTR_EXTS)
}

pub fn identify_file(path: &Path) -> Option<(&'static str, &'static str)> {
    let mut head = Vec::new();
    let file = File::open(path).ok()?;
    file.take(0x160).read_to_end(&mut head).ok()?;
    identify(&head)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{level_cap_ds, level_cap_gb};
    use std::collections::BTreeSet;

    const GAMES: [&str; 25] = [
        "POKEMON D",
        "POKEMON P",
        "POKEMON PL",
        "POKEMON HG",
        "POKEMON SS",
        "POKEMON B",
        "POKEMON W",
        "POKEMON B2",
        "POKEMON W2",
        "EMERALD",
        "FIRERED",
        "LEAFGREEN",
        "RUBY",
        "SAPPHIRE",
        "CRYSTAL",
        "GOLD",
        "SILVER",
        "POKEMON X",
        "POKEMON Y",
        "POKEMON OR",
        "POKEMON AS",
        "POKEMON S",
        "POKEMON M",
        "POKEMON US",
        "POKEMON UM",
    ];

    #[test]
    fn only_real_supported_game_ids_are_known() {
        let games = NDS_TITLES.iter().copied();
        let games = games.chain(GBA_TITLES.iter().chain(GBC_TITLES).map(|t| t.1));
        let games: BTreeSet<&str> = games.chain(CTR_TITLES.iter().map(|t| t.1)).collect();
        assert_eq!(games, BTreeSet::from(GAMES));
    }

    #[test]
    fn every_game_has_a_level_cap() {
        for key in NDS_TITLES {
            assert!(level_cap_ds::steps(key).is_some(), "{key}");
        }
        for (title, _) in GBA_TITLES {
            assert!(
                level_cap_gb::game_of(title).is_some_and(level_cap_gb::is_gen3),
                "{title}"
            );
        }
        assert_eq!(NDS_TITLES.len(), 9);
    }
}
