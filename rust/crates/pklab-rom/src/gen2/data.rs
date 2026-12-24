use crate::bytes::{clip, find, find_all, part, u16_at, u8_at};
use crate::error::{refuse, Res, RomError};
use crate::tables::gen2::CHARS2;

pub const BANK: usize = 0x4000;
pub const LAST: u16 = 251;
pub const END: u8 = 0x50;

pub fn game_key(rom: &[u8]) -> Option<&'static str> {
    let title = clip(rom, 0x134, 0x13F);
    let known = [
        (&b"PM_CRYSTAL"[..], "CRYSTAL"),
        (b"POKEMON_GLD", "GOLD"),
        (b"POKEMON_SLV", "SILVER"),
    ];
    let mine = known.iter().find(|(head, _)| title.starts_with(head));
    mine.map(|(_, key)| *key)
}

pub fn shown(b: u8) -> Option<&'static str> {
    CHARS2.iter().find(|(k, _)| *k == b).map(|(_, text)| *text)
}

pub fn text(raw: &[u8]) -> String {
    let name = raw.iter().take_while(|b| **b != END);
    name.map(|b| shown(*b).unwrap_or("?")).collect()
}

pub fn in_bank(at: usize) -> [u8; 2] {
    ((at % BANK + BANK) as u16).to_le_bytes()
}

pub fn pointer(rom: &[u8], bank: usize, at: usize) -> Res<Option<usize>> {
    let value = usize::from(u16_at(rom, at)?);
    let near = (BANK..2 * BANK).contains(&value);
    Ok(near.then(|| bank * BANK + value - BANK))
}

fn numbered_table(rom: &[u8], width: usize) -> Option<usize> {
    let count = usize::from(LAST);
    let numbered = |at: usize, n: usize| rom.get(at + width * (n - 1)) == Some(&(n as u8));
    let last = rom.len().checked_sub(width * count)?;
    (0..=last).find(|at| (1..=count).all(|n| numbered(*at, n)))
}

fn table(rom: &[u8], first: &[u8], width: usize, what: &str) -> Res<usize> {
    match find(rom, first).or_else(|| numbered_table(rom, width)) {
        Some(at) => Ok(at),
        None => refuse(format!("2G : table des {what} introuvable")),
    }
}

pub fn stats_offset(rom: &[u8]) -> Res<usize> {
    let first = [1, 45, 49, 49, 45, 65, 65, 22, 3];
    table(rom, &first, 32, "statistiques")
}

pub fn moves_offset(rom: &[u8]) -> Res<usize> {
    table(rom, &[1, 0, 40, 0, 255, 35, 0, 2], 7, "attaques")
}

pub fn base_stats(rom: &[u8]) -> Res<Vec<[u8; 12]>> {
    let at = stats_offset(rom)?;
    (0..usize::from(LAST))
        .map(|i| {
            let e = part(rom, at + 32 * i, 32)?;
            if usize::from(e[0]) != i + 1 {
                return refuse("2G : table des statistiques incohérente");
            }
            Ok([
                e[1], e[2], e[3], e[4], e[5], e[6], e[22], e[13], 70, 0, 0, 0,
            ])
        })
        .collect()
}

pub struct Pockets(Vec<u8>);

impl Pockets {
    pub const KEY: u8 = 2;
    pub const TM: u8 = 4;

    pub fn read(rom: &[u8]) -> Res<Self> {
        let fits = |b: usize| -> Res<bool> {
            Ok(u8_at(rom, b + 5)? == 3
                && u8_at(rom, b + 12)? == 3
                && u16_at(rom, b + 21)? == 600
                && u16_at(rom, b + 28)? == 200
                && u8_at(rom, b + 26)? == 3
                && u8_at(rom, b + 33)? == 3)
        };
        let hits = find_all(rom, &1200_u16.to_le_bytes()).into_iter();
        let mut bases = hits.filter_map(|o| o.checked_sub(7));
        let Some(at) = bases.find(|b| fits(*b).unwrap_or(false)) else {
            return refuse("2G : table des objets introuvable");
        };
        let mut out = vec![0];
        for i in 0..0xF9 {
            let pocket = u8_at(rom, at + 7 * i + 5)?;
            out.push(if pocket <= 4 { pocket } else { 0 });
        }
        Ok(Self(out))
    }

    pub fn read_or_none(rom: &[u8]) -> Self {
        Self::read(rom).unwrap_or_else(|_| Self(Vec::new()))
    }

    pub fn of(&self, item: u8) -> u8 {
        self.0.get(usize::from(item)).copied().unwrap_or(0)
    }

    pub fn known(&self) -> impl Iterator<Item = (u8, u8)> + '_ {
        let all = self.0.iter().enumerate();
        all.filter(|(_, p)| **p != 0).map(|(i, p)| (i as u8, *p))
    }
}

fn encoded(name: &str) -> Vec<u8> {
    name.bytes().map(|c| c - b'A' + 0x80).collect()
}

pub fn species_names(rom: &[u8]) -> Res<Vec<Vec<u8>>> {
    let (first, second) = (encoded("BULBIZARRE"), encoded("HERBIZARRE"));
    let follows = |o: &usize| part(rom, o + 10, 10).is_ok_and(|b| b == second);
    let Some(at) = find_all(rom, &first).into_iter().find(follows) else {
        return refuse("2G : noms des Pokémon introuvables");
    };
    (0..usize::from(LAST))
        .map(|i| {
            let raw = part(rom, at + 10 * i, 10)?;
            let name = raw.split(|b| *b == END).next();
            Ok(name.ok_or(RomError::Truncated)?.to_vec())
        })
        .collect()
}
