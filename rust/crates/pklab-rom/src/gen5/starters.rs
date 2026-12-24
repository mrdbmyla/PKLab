use super::quant::{quantize, Color};
use super::rom::Rom5;
use crate::bytes::{only, pack16, put, put16};
use crate::common::starter_map;
use crate::error::{refuse, Res, RomError};
use crate::nds::narc::Narc;
use crate::nds::text::{decompress, to_text, Chars, TextBank};
use crate::nds::{code, gfx, replace_file};
use crate::py::round;
use crate::run::Run;
use crate::tables::gen5::STARTERS;
use std::collections::BTreeSet;
use std::path::Path;

const SIDE: usize = 96;

fn sites(g: &Rom5) -> Vec<(usize, u16)> {
    let mut out = Vec::new();
    for id in g.p.starter_files {
        let Some(script) = g.scripts.get(*id) else {
            continue;
        };
        for o in script.places(4, 1) {
            let v = script.word(o);
            if !STARTERS.contains(&v) {
                continue;
            }
            let near = &script.code[o - 4..o];
            if matches!(near, [0x28, 0, _, 0x80] | [_, 0x57, 0, _] | [_, _, 8, 0]) {
                out.push((script.start + o, v));
            }
        }
    }
    out
}

pub fn read_sprite(path: &Path) -> Res<Vec<[u8; 4]>> {
    let bad = || RomError::Refused("image illisible".into());
    let mut decoder = png::Decoder::new(std::fs::File::open(path)?);
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().map_err(|_| bad())?;
    let mut raw = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut raw).map_err(|_| bad())?;
    let size = info.color_type.samples();
    let pixels: Vec<[u8; 4]> = raw
        .chunks_exact(size)
        .map(|p| match *p {
            [v] => [v, v, v, 255],
            [v, a] => [v, v, v, a],
            [r, g, b] => [r, g, b, 255],
            [r, g, b, a, ..] => [r, g, b, a],
            [] => [0; 4],
        })
        .collect();
    let (width, height) = (info.width as usize, info.height as usize);
    if width == SIDE && height == SIDE {
        return Ok(pixels);
    }
    let from = |i: usize, size: usize| ((i as f64 + 0.5) * size as f64 / SIDE as f64) as usize;
    (0..SIDE * SIDE)
        .map(|i| {
            let at = from(i / SIDE, height) * width + from(i % SIDE, width);
            pixels.get(at).copied().ok_or_else(bad)
        })
        .collect()
}

fn channels(color: u16) -> [u16; 3] {
    [color & 31, color >> 5 & 31, color >> 10 & 31]
}

fn light(palette: &[u16]) -> u32 {
    let parts = palette.iter().skip(1).flat_map(|c| channels(*c));
    parts.map(u32::from).sum()
}

fn colors(pixels: &[[u8; 4]]) -> (Vec<Color>, Vec<u8>) {
    let rgb = |p: &[u8; 4]| [p[0], p[1], p[2]];
    let shown = |p: &[u8; 4]| (p[3] >= 128).then(|| rgb(p));
    let colors: Vec<Color> = pixels
        .iter()
        .filter_map(shown)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    if colors.len() > 15 {
        let all: Vec<Color> = pixels.iter().map(rgb).collect();
        let (colors, chosen) = quantize(&all, 15);
        let index = |(p, at): (&[u8; 4], u8)| if p[3] >= 128 { at + 1 } else { 0 };
        return (colors, pixels.iter().zip(chosen).map(index).collect());
    }
    let index = |p: &[u8; 4]| match shown(p).and_then(|c| colors.binary_search(&c).ok()) {
        Some(at) => at as u8 + 1,
        None => 0,
    };
    let image = pixels.iter().map(index).collect();
    (colors, image)
}

fn draw_image(narc: &mut Narc, cell: &[gfx::Oam], i: usize, pixels: &[[u8; 4]]) -> Res<()> {
    let (colors, image) = colors(pixels);
    let mut bright = [0_u16; 15];
    for (slot, [r, g, b]) in bright.iter_mut().zip(&colors) {
        *slot = u16::from(r >> 3) | u16::from(g >> 3) << 5 | u16::from(b >> 3) << 10;
    }
    let (normal, dark) = (2 * i, 2 * i + 1);
    let old_normal = gfx::palette(narc.member(normal)?, 16)?;
    let old_dark = gfx::palette(narc.member(dark)?, 16)?;
    let (num, den) = (light(&old_dark), light(&old_normal));
    let share = if den != 0 {
        f64::from(num) / f64::from(den)
    } else {
        0.15
    };
    let shade = |c: &u16| {
        let [r, g, b] = channels(*c).map(|v| round(f64::from(v) * share) as u16);
        r | g << 5 | b << 10
    };
    let shaded: Vec<u16> = bright.iter().map(shade).collect();
    for (at, old, new) in [
        (normal, &old_normal, &bright[..]),
        (dark, &old_dark, &shaded),
    ] {
        let first = old.first().ok_or(RomError::Truncated)?;
        let mut data = narc.member(at)?.to_vec();
        gfx::set_palette(&mut data, &[&[*first], new].concat())?;
        narc.set(at, data)?;
    }
    let mut data = narc.member(12 + i)?.to_vec();
    let mut tiles = gfx::tiles4(&data)?;
    gfx::paint_cell(&mut tiles, cell, &image, SIDE)?;
    gfx::set_tiles4(&mut data, &tiles)?;
    narc.set(12 + i, data)
}

fn draw_images(g: &mut Rom5, chosen: &[u16], folder: &Path) -> Res<String> {
    let mut narc = Narc::open(&g.rom, g.p.starter_gfx)?;
    let known = |i: usize, magic: &[u8]| narc.member(i).is_ok_and(|m| m.starts_with(magic));
    if narc.members.len() < 26 || !known(12, b"RGCN") || !known(21, b"RECN") {
        return Ok("images NON changées (archive non reconnue)".into());
    }
    let cell = gfx::first_cell(narc.member(21)?)?;
    let mut done = 0;
    for (i, s) in chosen.iter().enumerate() {
        let path = folder.join(format!("{s}.png"));
        if path.is_file() {
            draw_image(&mut narc, &cell, i, &read_sprite(&path)?)?;
            done += 1;
        }
    }
    replace_file(&mut g.rom, g.p.starter_gfx, &narc.pack())?;
    Ok(format!("{done} images redessinées"))
}

pub fn randomize_starters(g: &mut Rom5, run: &mut Run) -> Res<Option<Vec<(u16, u16)>>> {
    if !run.opts.active("starters") {
        return Ok(None);
    }
    let sites = sites(g);
    if !STARTERS.iter().all(|s| sites.iter().any(|(_, v)| v == s)) {
        run.note("Starters : NON modifiés (scripts de ce jeu non reconnus)");
        return Ok(None);
    }
    let chosen = if run.opts.is("starters", "custom") {
        run.custom_starters(649, "Starters choisis : il faut 3 Pokémon")?
    } else {
        let basics = run.starter_basics(g, STARTERS)?;
        let distinct = run.opts.on("starterTypes");
        run.picker.three_starters(g, &basics, distinct)?
    };
    let map = starter_map(STARTERS, &chosen);
    for (at, old) in &sites {
        let new = crate::common::mapped(&map, *old).unwrap_or(*old);
        put16(&mut g.rom, *at, new)?;
    }
    let overlay = g.p.starter_overlay;
    let mut code = code::overlay_read(&g.rom, overlay)?;
    let screen = match only(&code, &pack16(STARTERS)) {
        Some(at) => {
            let new = pack16(&chosen);
            let mut screen = "écran de choix mis à jour".to_string();
            if !code::overlay_patch(&mut g.rom, overlay, at, &new)? {
                put(&mut code, at, &new)?;
                code::overlay_write(&mut g.rom, overlay, &code)?;
                screen += " (recompressé)";
            }
            let folder = run.res.data.join("sprites");
            format!("{screen}, {}", draw_images(g, &chosen, &folder)?)
        }
        None => "écran de choix NON trouvé".into(),
    };
    let names: Vec<String> = map.iter().map(|(o, n)| run.change(*o, *n)).collect();
    run.note(format!(
        "Starters : {} ({} emplacements de script, {screen})",
        names.join(", "),
        sites.len()
    ));
    Ok(Some(map))
}

fn alphabetic(c: u16) -> bool {
    char::from_u32(u32::from(c)).is_some_and(char::is_alphabetic)
}

fn replace_word(chars: &[u16], old: &[u16], new: &[u16]) -> Chars {
    if old.is_empty() {
        return chars.to_vec();
    }
    let (mut out, mut i) = (Vec::new(), 0);
    while i < chars.len() {
        let end = i + old.len();
        let opens = i == 0 || !alphabetic(chars[i - 1]);
        let closes = |c: &u16| *c >= 0xF000 || !alphabetic(*c);
        if chars[i..].starts_with(old) && opens && chars.get(end).is_none_or(closes) {
            out.extend(new);
            i = end;
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

fn shuffle_names(narc: &mut Narc, bank: usize, run: &mut Run) -> Res<()> {
    let mut text = TextBank::parse(narc.member(bank)?)?;
    let strings = text.first()?;
    let plain = |c: &u16| *c < 0xF000 || *c == 0xFFFF;
    let movable = |chars: &Chars| {
        !matches!(to_text(chars).trim(), "" | "Rival" | "no data" | "-")
            && decompress(chars).iter().all(plain)
    };
    let places: Vec<usize> = (1..strings.len())
        .filter(|i| movable(&strings[*i]))
        .collect();
    let mut values: Vec<Chars> = places.iter().map(|i| strings[*i].clone()).collect();
    run.picker.rng.shuffle(&mut values);
    for (i, value) in places.into_iter().zip(values) {
        strings[i] = value;
    }
    narc.set(bank, text.pack())
}

pub fn write_texts(g: &mut Rom5, run: &mut Run, starters: Option<&[(u16, u16)]>) -> Res<()> {
    let starters = starters.filter(|_| run.opts.on("starterText"));
    let wanted: Vec<(usize, &str)> = [
        ("shuffleTrainerNames", g.p.trainer_names, "dresseurs"),
        ("shuffleClassNames", g.p.classes, "classes de dresseurs"),
    ]
    .into_iter()
    .filter(|(key, ..)| run.opts.on(key))
    .map(|(_, bank, label)| (bank, label))
    .collect();
    if starters.is_none() && wanted.is_empty() {
        return Ok(());
    }
    let mut system = Narc::open(&g.rom, g.p.text)?;
    if !wanted.is_empty() {
        for (bank, _) in &wanted {
            shuffle_names(&mut system, *bank, run)?;
        }
        let labels: Vec<&str> = wanted.iter().map(|w| w.1).collect();
        run.note(format!("Noms mélangés : {}", labels.join(", ")));
        let place = replace_file(&mut g.rom, g.p.text, &system.pack())?;
        run.note(format!("Textes système : fichier {place}"));
    }
    let Some(starters) = starters else {
        return Ok(());
    };
    let mut bank = TextBank::parse(system.member(g.p.species_names)?)?;
    let species = bank.first()?;
    let name = |s: u16| match species.get(usize::from(s)) {
        Some(chars) => {
            let mut chars = decompress(chars);
            chars.retain(|c| *c != 0xFFFF);
            Ok(chars)
        }
        None => refuse("nom de Pokémon introuvable"),
    };
    let mut words = Vec::new();
    for (k, (old, new)) in (0xE000..).zip(starters) {
        words.push((name(*old)?, [k], name(*new)?));
    }
    let mut narc = Narc::open(&g.rom, g.p.story_text)?;
    let mut text = TextBank::parse(narc.member(g.p.starter_text)?)?;
    let mut count = 0;
    for chars in text.blocks.iter_mut().flatten() {
        let mut new = chars.clone();
        for (old, mark, _) in &words {
            new = replace_word(&new, old, mark);
        }
        for (_, mark, name) in &words {
            new = replace_word(&new, mark, name);
        }
        if new != *chars {
            *chars = new;
            count += 1;
        }
    }
    narc.set(g.p.starter_text, text.pack())?;
    let place = replace_file(&mut g.rom, g.p.story_text, &narc.pack())?;
    run.note(format!(
        "Textes des starters (« quel était ton premier Pokémon ? ») : {count} phrases mises à jour ; fichier {place}"
    ));
    Ok(())
}
