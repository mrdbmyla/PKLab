use crate::bytes::{clip, fill, find, find_all, off_at, pack32, part, put, put32, u32_at};
use crate::error::{refuse, Res, RomError};
use crate::level_cap_ds::original_overlay;
use crate::nature_ds::original_arm9;
use crate::nds::narc::Narc;
use crate::nds::{blz, code, fat, fat_entry, file_id, file_span, Span};
use crate::tables::coop::*;
use sha2::{Digest, Sha256};
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

const MIB: usize = 1 << 20;
const PACKED: u32 = 0x0100_0000;
const LOAD: usize = 0x0200_4000;
const FIELD: usize = 36;
const CACHE: usize = 24;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bw2Rom {
    pub game: String,
    pub code: [u8; 4],
    pub field_marker: usize,
    pub actor_template: usize,
    pub spawn: usize,
    pub move_: usize,
    pub remove: usize,
    pub field_bss: usize,
    pub field_bss_size: usize,
}

pub struct Layout {
    pub tms: usize,
    pub tutors: usize,
    pub shiny: Option<usize>,
}

fn region(rom: &[u8], start: usize, size: usize, limit: usize) -> Res<&[u8]> {
    match part(rom, start, size) {
        Ok(zone) if size <= limit => Ok(zone),
        _ => refuse("Invalid DS ROM region"),
    }
}

fn check_blz(data: &[u8]) -> Res<()> {
    let grow = data.len().checked_sub(4).map(|at| off_at(data, at));
    match grow {
        Some(Ok(grow)) if data.len() >= 8 && grow <= 4 * MIB => Ok(()),
        _ => refuse("Invalid DS code compression"),
    }
}

fn unpacked(data: &[u8], flags: u32) -> Res<Vec<u8>> {
    if flags & PACKED == 0 {
        return Ok(data.to_vec());
    }
    check_blz(data)?;
    blz::decompress(data)
}

pub(crate) struct Arm9 {
    pub code: Vec<u8>,
    pub module: usize,
    entry: usize,
    load: usize,
}

pub(crate) fn arm9(rom: &[u8]) -> Res<Arm9> {
    let word = |k: usize| off_at(rom, 0x20 + 4 * k);
    let (entry, load) = (word(1)?, word(2)?);
    let code = region(rom, word(0)?, word(3)?, 4 * MIB)?;
    let module = find(code, b"\x21\x06\xc0\xde").and_then(|at| at.checked_sub(0x1C));
    let Some(module) = module else {
        return refuse("Missing ARM9 module parameters");
    };
    let end = off_at(code, module + 0x14)?;
    if end != 0 {
        let size = end.checked_sub(load).ok_or(RomError::Truncated)?;
        check_blz(region(code, 0, size, usize::MAX)?)?;
    }
    let (code, module) = code::arm9_read(rom)?;
    Ok(Arm9 {
        code,
        module,
        entry,
        load,
    })
}

fn feed(digest: &mut Sha256, data: &[u8]) {
    digest.update((data.len() as u32).to_le_bytes());
    digest.update(data);
}

fn title(rom: &[u8]) -> Res<String> {
    let raw = clip(rom, 0, 12);
    let end = raw.iter().rposition(|b| !matches!(b, 0 | b' '));
    let raw = clip(raw, 0, end.map_or(0, |at| at + 1));
    match std::str::from_utf8(raw).ok().filter(|t| t.is_ascii()) {
        Some(title) => Ok(title.to_string()),
        None => Err(RomError::Truncated),
    }
}

fn clean_overlay(
    rom: &[u8],
    span: Span,
    number: usize,
    flags: u32,
    layout: &Layout,
) -> Res<Vec<u8>> {
    let size = span.1.checked_sub(span.0).ok_or(RomError::Truncated)?;
    let mut body = unpacked(region(rom, span.0, size, 4 * MIB)?, flags)?;
    if number == FIELD {
        for k in 0..60 {
            put32(&mut body, layout.tutors + 12 * k, 0)?;
        }
    } else {
        put(&mut body, 11284, &[0; 6])?;
    }
    Ok(body)
}

pub fn layout_digest(
    rom: &[u8],
    layout: &Layout,
    places: &impl Fn(&[u8], &str) -> Res<usize>,
    gyms: &[usize],
) -> Res<String> {
    let mut digest = Sha256::new();
    let boot = arm9(rom)?;
    let mut code = original_arm9(&boot.code, boot.load, clip(rom, 12, 16));
    put32(&mut code, boot.module + 0x14, 0)?;
    put(&mut code, layout.tms, &[0; 184])?;
    put(&mut code, layout.tms + 196, &[0; 6])?;
    if let Some(shiny) = layout.shiny {
        let start = shiny.checked_sub(SHINY_WINDOW).ok_or(RomError::Truncated)?;
        fill(&mut code, start, shiny + 4, 0);
    }
    feed(&mut digest, &pack32(&[boot.entry as u32, boot.load as u32]));
    feed(&mut digest, &code);
    let word = |at: usize| off_at(rom, at);
    feed(&mut digest, clip(rom, 0x34, 0x3C));
    feed(&mut digest, region(rom, word(0x30)?, word(0x3C)?, 4 * MIB)?);
    feed(&mut digest, region(rom, word(0x40)?, word(0x44)?, MIB)?);
    region(rom, word(0x48)?, word(0x4C)?, MIB)?;
    let files = fat(rom)?.1;
    feed(&mut digest, &(files.len() as u32).to_le_bytes());
    let allowed = RANDOMIZER_DATA.iter().map(|path| places(rom, path));
    let allowed = allowed.collect::<Res<BTreeSet<usize>>>()?;
    let archive = places(rom, "a/0/5/6")?;
    let capped = original_overlay(rom, &title(rom)?);
    let mut normal = HashMap::new();
    if let Some(capped) = &capped {
        normal.insert(capped.file, capped.data.clone());
    }
    for index in [0x50, 0x58] {
        let mut table = region(rom, word(index)?, word(index + 4)?, MIB)?.to_vec();
        if let Some(capped) = capped.as_ref().filter(|_| index == 0x50) {
            put(&mut table, 32 * capped.number, &capped.entry)?;
        }
        for at in (0..table.len()).step_by(32) {
            let (number, file) = (off_at(&table, at)?, off_at(&table, at + 24)?);
            let flags = u32_at(&table, at + 28)?;
            if allowed.contains(&file) {
                return refuse("Invalid overlay file");
            }
            if index == 0x50 && matches!(number, FIELD | 316) {
                let span = fat_entry(&files, file)?;
                normal.insert(file, clean_overlay(rom, span, number, flags, layout)?);
                put32(&mut table, at + 28, flags & 0xFE00_0000)?;
            }
        }
        feed(&mut digest, &table);
    }
    for (file, (start, end)) in files.iter().enumerate() {
        let size = end.checked_sub(*start).ok_or(RomError::Truncated);
        if let Some(data) = normal.get(&file) {
            feed(&mut digest, data);
        } else if file == archive {
            let scripts = Narc::parse(region(rom, *start, size?, 8 * MIB)?)?;
            feed(&mut digest, &(scripts.members.len() as u32).to_le_bytes());
            for script in gyms {
                feed(&mut digest, scripts.member(*script)?);
            }
        } else if !allowed.contains(&file) {
            feed(&mut digest, region(rom, *start, size?, usize::MAX)?);
        }
    }
    Ok(hex(&digest.finalize()))
}

fn hex(data: &[u8]) -> String {
    data.iter().map(|b| format!("{b:02x}")).collect()
}

fn unique(code: &[u8], pattern: &[u8]) -> Res<usize> {
    match crate::bytes::only(code, pattern) {
        Some(at) if at.is_multiple_of(2) => Ok(at),
        _ => refuse("Unrecognized BW2 routine"),
    }
}

struct Overlay {
    address: usize,
    bss: usize,
    data: Vec<u8>,
}

fn overlay(rom: &[u8], files: &[Span], index: usize) -> Res<Overlay> {
    let (table, size) = (off_at(rom, 0x50)?, off_at(rom, 0x54)?);
    if (index + 1) * 32 > size {
        return refuse("Missing BW2 overlay");
    }
    let entry = region(rom, table + 32 * index, 32, 32)?;
    let word = |k: usize| off_at(entry, 4 * k);
    let (address, loaded, bss) = (word(1)?, word(2)?, word(3)?);
    let inside = address >= LOAD && loaded + bss > 0 && address + loaded + bss <= 0x023F_0000;
    if word(0)? != index || !inside {
        return refuse("Invalid BW2 overlay");
    }
    let (start, end) = fat_entry(files, word(6)?)?;
    let size = end.checked_sub(start).ok_or(RomError::Truncated)?;
    let data = unpacked(region(rom, start, size, MIB)?, u32_at(entry, 28)?)?;
    if data.len() != loaded {
        return refuse("Invalid BW2 overlay length");
    }
    Ok(Overlay { address, bss, data })
}

fn check_maps(rom: &[u8]) -> Res<()> {
    let data = |path: &str, limit: usize| {
        let (start, end) = file_span(rom, path)?;
        let size = end.checked_sub(start).ok_or(RomError::Truncated)?;
        region(rom, start, size, limit)
    };
    for (path, digest) in MAP_DIGESTS {
        if hex(&Sha256::digest(data(path, 40 * MIB)?)) != *digest {
            return refuse("Unrecognized BW2 maps");
        }
    }
    let scripts = Narc::parse(data("a/0/5/6", 8 * MIB)?)?;
    let mut gym = Sha256::new();
    for script in GYM_SCRIPTS {
        gym.update(scripts.member(*script)?);
    }
    if hex(&gym.finalize()) != GYM_DIGEST {
        return refuse("Unrecognized BW2 gym scripts");
    }
    Ok(())
}

fn locate(rom: &[u8], game: String, code: [u8; 4], verify_maps: bool) -> Res<Bw2Rom> {
    let boot = arm9(rom)?;
    if boot.load != LOAD
        || clip(&boot.code, 0x1342, 0x134A) != FRAME_CODE
        || clip(&boot.code, 0xF424, 0xF436) != TIMER_CODE
    {
        return refuse("Unrecognized BW2 frame routine");
    }
    let (at, size) = (off_at(rom, 0x48)?, off_at(rom, 0x4C)?);
    if size != 662 * 8 {
        return refuse("Unrecognized BW2 file table");
    }
    region(rom, at, size, usize::MAX)?;
    let files = fat(rom)?.1;
    if verify_maps {
        check_maps(rom)?;
    }
    let actor = overlay(rom, &files, 12)?;
    let field = overlay(rom, &files, FIELD)?;
    let mut templates = find_all(&field.data, ACTOR_TEMPLATE);
    templates.retain(|at| {
        let address = (field.address + at) as u32;
        let links = pack32(&[0x40, 0x10, 0x3C].map(|gap| address - gap));
        let start = at + ACTOR_TEMPLATE.len();
        at.is_multiple_of(4) && clip(&field.data, start, start + 12) == links
    });
    let [template] = templates[..] else {
        return refuse("Unrecognized BW2 field template");
    };
    if field.bss > MIB / 8 {
        return refuse("Unrecognized BW2 field template");
    }
    let routine =
        |pattern: &[u8]| -> Res<usize> { Ok(actor.address + unique(&actor.data, pattern)? + 1) };
    Ok(Bw2Rom {
        game,
        code,
        field_marker: field.address + unique(&field.data, FIELD_MARKER)?,
        actor_template: field.address + template,
        spawn: routine(SPAWN_CODE)?,
        move_: routine(MOVE_CODE)?,
        remove: routine(REMOVE_CODE)?,
        field_bss: field.address + field.data.len(),
        field_bss_size: field.bss,
    })
}

pub fn verify(rom: &[u8]) -> Res<Bw2Rom> {
    let header = part(rom, 0, 16)?;
    let game = title(rom)?;
    let code = [header[12], header[13], header[14], header[15]];
    let known = GAME_CODES.iter().find(|(name, _)| *name == game);
    let localized = LOCALIZED_CODES.contains(&code[3]);
    if known.is_none_or(|(_, start)| code[..3] != **start)
        || !localized
        || rom.get(0x1E) != Some(&0)
    {
        return refuse("Unrecognized BW2 revision");
    }
    let layout = ROM_LAYOUTS.iter().find(|(known, ..)| *known == header);
    if let Some((_, tms, tutors, digest, shiny)) = layout {
        let layout = Layout {
            tms: *tms,
            tutors: *tutors,
            shiny: Some(*shiny),
        };
        if layout_digest(rom, &layout, &file_id, GYM_SCRIPTS)? != *digest {
            return refuse("Unrecognized BW2 layout");
        }
    }
    locate(rom, game, code, layout.is_none())
}

pub(crate) type Version = (u64, Option<SystemTime>, Option<SystemTime>);
type Known = (PathBuf, Version, Option<Bw2Rom>);

static VERIFIED: Mutex<Vec<Known>> = Mutex::new(Vec::new());

pub(crate) fn version(path: &Path) -> std::io::Result<Version> {
    let info = std::fs::metadata(path)?;
    Ok((info.len(), info.modified().ok(), info.created().ok()))
}

pub fn verified_bw2_rom(path: &Path) -> Res<Option<Bw2Rom>> {
    let path = std::fs::canonicalize(path)?;
    let before = version(&path)?;
    let lock = || VERIFIED.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(known) = lock().iter().find(|k| k.0 == path && k.1 == before) {
        return Ok(known.2.clone());
    }
    let found = verify(&std::fs::read(&path)?).ok();
    let found = found.filter(|_| version(&path).is_ok_and(|now| now == before));
    let mut cache = lock();
    cache.retain(|k| k.0 != path);
    if cache.len() >= CACHE {
        cache.remove(0);
    }
    cache.push((path, before, found.clone()));
    Ok(found)
}
