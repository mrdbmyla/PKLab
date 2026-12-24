use super::rom::{Ops, Rom2};
use super::starters::byte_species;
use crate::bytes::{clip, part, put8};
use crate::error::Res;
use crate::run::Run;
use crate::scripted::{self, Gift};
use serde_json::Value;
use std::collections::HashSet;

const TRADE: usize = 32;

fn mon_fits(raw: &[u8]) -> bool {
    (1..=0xFB).contains(&raw[1]) && (1..=0x64).contains(&raw[2])
}

fn jumping<T>(
    rom: &[u8],
    size: usize,
    fits: impl Fn(&[u8]) -> bool,
    mut take: impl FnMut(usize) -> Option<T>,
) -> Vec<T> {
    let (mut out, mut at) = (Vec::new(), 0);
    while let Ok(raw) = part(rom, at, size) {
        if fits(raw) {
            out.extend(take(at));
            at += size;
        } else {
            at += 1;
        }
    }
    out
}

fn static_sites(rom: &[u8], op: &Ops) -> Vec<usize> {
    let battle = |at: usize| {
        let next = clip(rom, at + 3, at + 7);
        next.first() == Some(&op.start)
            || matches!(next, [0x1E, 0x03, _, start] if *start == op.start)
    };
    let known = |at: usize| {
        let raw = part(rom, at.checked_sub(3)?, 5).ok()?;
        let fits = raw[..3] == [op.cry, raw[4], 0]
            || raw[..2] == [0x1E, 0x03]
            || raw[0] == 0x0F
            || raw[2] == 0x49 && raw[1] != op.load;
        fits.then_some(at)
    };
    let (mut out, mut at) = (Vec::new(), 0);
    while let Ok(raw) = part(rom, at, 3) {
        if raw[0] == op.load && mon_fits(raw) && battle(at) {
            out.extend(known(at));
            at += 3;
        } else {
            at += 1;
        }
    }
    out
}

fn replace_cries(
    rom: &mut [u8],
    op: &Ops,
    zone: (usize, usize),
    old: u8,
    new: u8,
    pic: bool,
) -> Res<()> {
    for at in zone.0..zone.1 {
        let raw = part(rom, at, 3)?;
        let cry = raw[0] == op.cry && raw[2] == 0;
        if raw[1] == old && (cry || pic && raw[0] == op.pic) {
            put8(rom, at + 1, new)?;
        }
    }
    Ok(())
}

pub fn randomize_statics(g: &mut Rom2, run: &mut Run) -> Res<Vec<String>> {
    let mut lines = Vec::new();
    if !run.opts.active("statics") {
        return Ok(lines);
    }
    let sites = static_sites(&g.rom, g.ops);
    if sites.is_empty() {
        run.note("Pokémon fixes : NON modifiés (scripts introuvables)");
        return Ok(lines);
    }
    let entries = sites
        .iter()
        .map(|at| Ok((byte_species(&g.rom, at + 1)?, byte_species(&g.rom, at + 2)?)))
        .collect::<Res<Vec<_>>>()?;
    let chosen = scripted::statics(run, &entries, &mut lines);
    for ((at, (old, _)), new) in sites.into_iter().zip(entries).zip(chosen) {
        put8(&mut g.rom, at + 1, new as u8)?;
        let zone = (at.saturating_sub(8), at);
        replace_cries(&mut g.rom, g.ops, zone, old as u8, new as u8, false)?;
    }
    Ok(lines)
}

struct GiftSite {
    kind: Gift,
    at: usize,
    level: usize,
    other: Option<usize>,
}

fn gift_sites(rom: &[u8], op: &Ops, starters: &HashSet<usize>) -> Vec<GiftSite> {
    let site = |kind, at| GiftSite {
        kind,
        at,
        level: at + 2,
        other: None,
    };
    let announced = |at: usize, back: usize| {
        let raw = at.checked_sub(back).and_then(|o| part(rom, o, 4).ok());
        raw.is_some_and(|w| w[0] == op.sound && w[2] == 0 && w[3] == op.wait)
    };
    let given = |raw: &[u8]| raw[0] == 0x2D && mon_fits(raw) && raw[4] <= 1;
    let mut out = jumping(rom, 5, given, |at| {
        let fits = !starters.contains(&(at + 1)) && (announced(at, 4) || announced(at, 5));
        fits.then(|| site(Gift::Given, at))
    });
    let egg = |raw: &[u8]| raw[0] == 0x2E && mon_fits(raw);
    out.extend(jumping(rom, 3, egg, |at| {
        let head = part(rom, at.checked_sub(6)?, 4).ok()?;
        (head == [0x1C, 1, 6, 6]).then(|| site(Gift::Egg, at))
    }));
    out
}

fn shuckle_site(rom: &[u8]) -> Option<GiftSite> {
    let fits = |raw: &[u8]| raw[..3] == [0x3E, 0xD5, 0xEA] && raw[5..] == [0x3E, 0x0F, 0xEA];
    let hits = jumping(rom, 8, fits, Some);
    let [at] = hits[..] else {
        return None;
    };
    let place = part(rom, at + 3, 2).ok()?;
    let check = [&[0xFA], place, &[0xFE, 0xD5]].concat();
    Some(GiftSite {
        kind: Gift::Given,
        at,
        level: at + 6,
        other: crate::bytes::find_in(rom, &check, at, at + 0x100).map(|o| o + 4),
    })
}

pub fn randomize_gifts(g: &mut Rom2, run: &mut Run, starters: &HashSet<usize>) -> Res<Vec<String>> {
    let mut lines = Vec::new();
    if !run.opts.active("gifts") && !run.opts.active("eggs") {
        return Ok(lines);
    }
    let mut sites = gift_sites(&g.rom, g.ops, starters);
    let scripts = sites.len();
    sites.extend(shuckle_site(&g.rom));
    let entries = sites
        .iter()
        .map(|s| {
            Ok((
                s.kind,
                byte_species(&g.rom, s.at + 1)?,
                byte_species(&g.rom, s.level)?,
            ))
        })
        .collect::<Res<Vec<_>>>()?;
    let asked = run.opts.get("fossils").clone();
    run.opts.set("fossils", Value::from("off"));
    let chosen = scripted::gifts(run, &entries, &mut lines)?;
    run.opts.set("fossils", asked);
    for (i, (site, new)) in sites.iter().zip(chosen).enumerate() {
        let Some(new) = new.map(|s| s as u8) else {
            continue;
        };
        put8(&mut g.rom, site.at + 1, new)?;
        if i < scripts {
            let zone = (site.at.saturating_sub(14), site.at);
            replace_cries(&mut g.rom, g.ops, zone, entries[i].1 as u8, new, true)?;
        } else if let Some(at) = site.other {
            put8(&mut g.rom, at, new)?;
        }
    }
    if !lines.is_empty() {
        run.note("Pokémon offerts 2G : les dialogues citent encore les anciens Pokémon");
    }
    Ok(lines)
}

fn trade_fits(rom: &[u8], at: usize) -> bool {
    let named = |raw: &[u8]| {
        let end = raw.iter().position(|b| *b == 0x50);
        end.is_some_and(|k| {
            k > 0 && raw[..k].iter().all(|b| *b >= 0x7F) && raw[k..].iter().all(|b| *b == 0x50)
        })
    };
    part(rom, at, TRADE).is_ok_and(|r| {
        r[0] <= 3
            && r[31] == 0
            && r[1..3].iter().all(|s| (1..=251).contains(s))
            && named(&r[3..14])
            && named(&r[19..30])
    })
}

pub fn randomize_trades(g: &mut Rom2, run: &mut Run) -> Res<Vec<String>> {
    let mut lines = Vec::new();
    if !run.opts.active("trades") {
        return Ok(lines);
    }
    let rom = &g.rom;
    let mut places = 0..rom.len().saturating_sub(TRADE * 6);
    let found = places.find(|at| (0..5).all(|i| trade_fits(rom, at + TRADE * i)));
    let Some(first) = found else {
        run.note("Échanges en jeu : NON modifiés (table introuvable)");
        return Ok(lines);
    };
    let sites: Vec<usize> = (0..)
        .map(|i| first + TRADE * i)
        .take_while(|at| trade_fits(rom, *at))
        .collect();
    let entries = sites
        .iter()
        .map(|at| Ok((byte_species(rom, at + 2)?, byte_species(rom, at + 1)?)))
        .collect::<Res<Vec<_>>>()?;
    let chosen = scripted::trades(run, &entries, &mut lines);
    for (at, (got, asked)) in sites.into_iter().zip(chosen) {
        put8(&mut g.rom, at + 2, got as u8)?;
        put8(&mut g.rom, at + 1, asked as u8)?;
    }
    run.note("Échanges 2G : les surnoms et dialogues d'origine restent");
    Ok(lines)
}
