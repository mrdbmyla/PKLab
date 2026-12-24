use crate::bytes::{
    clip, count, find, find_from, off_at, only, part, put, put32, u16_at, u32_at, u8_at,
};
use crate::error::{refuse, Res, RomError};
use crate::nds::{self, blz, code};
use crate::rx::{Hit, Pattern};
use crate::tables::caps::*;
use blake2::digest::consts::U8;
use blake2::{Blake2s, Digest};

const MAGIC: &[u8] = b"PKLCAP1\0";
const GROW: usize = 0x100;
const BIG_OVERLAY: u32 = 0x28000;
const DEX_MAGIC: u32 = 0xBEEF_CAFE;
const NDS_LIMIT: usize = 0x2000_0000;

type Source = (u32, u32, u32, [u8; 8]);
type Entry = [u32; 8];

pub fn steps(key: &str) -> Option<&'static [&'static [usize]]> {
    STEPS.iter().find(|(k, _)| *k == key).map(|(_, s)| *s)
}

pub fn is_gen5(key: &str) -> bool {
    matches!(key, "POKEMON B" | "POKEMON W" | "POKEMON B2" | "POKEMON W2")
}

pub fn is_gen4(key: &str) -> bool {
    matches!(
        key,
        "POKEMON D" | "POKEMON P" | "POKEMON PL" | "POKEMON HG" | "POKEMON SS"
    )
}

fn is_johto(key: &str) -> bool {
    matches!(key, "POKEMON HG" | "POKEMON SS")
}

fn one<'a>(pattern: &Pattern, data: &'a [u8], what: &str) -> Res<Hit<'a>> {
    let mut hits = pattern.all(data)?;
    match (hits.len(), hits.pop()) {
        (1, Some(hit)) => Ok(hit),
        (n, _) => refuse(format!("{what} : {n} trouvé(s) au lieu de 1")),
    }
}

pub fn bl_target(raw: &[u8], at: usize) -> Res<usize> {
    let (hi, lo) = (
        i64::from(u16_at(raw, 0)? & 0x7FF),
        i64::from(u16_at(raw, 2)? & 0x7FF),
    );
    let off = hi << 12 | lo << 1;
    let off = if off & 0x40_0000 != 0 {
        off - 0x80_0000
    } else {
        off
    };
    usize::try_from(at as i64 + 4 + off).map_err(|_| RomError::Truncated)
}

pub fn bl(at: usize, target: usize) -> Res<[u8; 4]> {
    let off = target as i64 - at as i64 - 4;
    if !(-0x40_0000..0x40_0000).contains(&off) || off & 1 != 0 {
        return refuse("appel hors de portée");
    }
    let hi = (0xF000 | off >> 12 & 0x7FF) as u16;
    let lo = (0xF800 | off >> 1 & 0x7FF) as u16;
    let ([a, b], [c, d]) = (hi.to_le_bytes(), lo.to_le_bytes());
    Ok([a, b, c, d])
}

fn call(hit: &Hit, group: &str, base: usize) -> Res<usize> {
    bl_target(hit.bytes(group)?, base + hit.at(group)?)
}

fn literal(at: usize, target: usize) -> Res<u8> {
    match target.checked_sub((at + 4) & !3) {
        Some(off) if off <= 1020 && off & 3 == 0 => Ok((off / 4) as u8),
        _ => refuse("constante hors de portée"),
    }
}

fn expect(data: &[u8], base: usize, address: usize, wanted: &[u8], what: &str) -> Res<()> {
    let found = address
        .checked_sub(base)
        .map(|o| clip(data, o, o + wanted.len()));
    if found != Some(wanted) {
        return refuse(format!("{what} : code inattendu"));
    }
    Ok(())
}

fn overlay_entry(rom: &[u8], number: usize) -> Res<(usize, Entry)> {
    let (table, size) = (off_at(rom, 0x50)?, off_at(rom, 0x54)?);
    if number >= size / 32 {
        return refuse("overlay absent");
    }
    let at = table + 32 * number;
    let mut entry = [0; 8];
    for (i, word) in entry.iter_mut().enumerate() {
        *word = u32_at(rom, at + 4 * i)?;
    }
    Ok((at, entry))
}

fn overlay_number(key: &str) -> Res<usize> {
    let found = OVERLAYS.iter().find(|(k, _)| *k == key);
    found.map(|(_, n)| *n).ok_or(RomError::Truncated)
}

fn battle_overlay(rom: &[u8], key: &str, pattern: &Pattern) -> Res<(usize, Entry, Vec<u8>)> {
    let known = overlay_number(key)?;
    let total = off_at(rom, 0x54)? / 32;
    for number in [known]
        .into_iter()
        .chain((0..total).filter(|n| *n != known))
    {
        if number >= total {
            continue;
        }
        let (_, entry) = overlay_entry(rom, number)?;
        if number != known && entry[2] < BIG_OVERLAY {
            continue;
        }
        let Ok(body) = code::overlay_read(rom, number) else {
            continue;
        };
        if find(&body, MAGIC).is_some() || pattern.found(&body)? {
            if entry[0] as usize != number || entry[2] as usize != body.len() {
                return refuse("table des overlays inattendue");
            }
            return Ok((number, entry, body));
        }
    }
    refuse("code du gain d'expérience introuvable")
}

fn table(caps: &[u8]) -> Vec<u8> {
    let mut out = caps.to_vec();
    out.resize(caps.len().next_multiple_of(4), 0);
    out
}

fn meta(source: &Source) -> Vec<u8> {
    let words = crate::bytes::pack32(&[source.0, source.1, source.2]);
    [MAGIC, &words, &source.3].concat()
}

struct Plan {
    body: Vec<u8>,
    word: Option<(usize, u32)>,
    champion: bool,
}

struct Arm9<'a> {
    code: &'a [u8],
    load: usize,
}

fn plan4(
    body: &[u8],
    entry: &Entry,
    a9: &Arm9,
    caps: &[u8],
    source: &Source,
    johto: bool,
) -> Res<Plan> {
    let base = entry[1] as usize;
    let end_ram = base + entry[2] as usize + entry[3] as usize;
    if end_ram != base + body.len() {
        return refuse("overlay de combat inattendu");
    }
    let hit = one(&EXP4, body, "gain d'expérience")?;
    if hit.start % 2 != 0 {
        return refuse("gain d'expérience : code inattendu");
    }
    let (get_data, base_exp) = (call(&hit, "g1", base)?, call(&hit, "g3", base)?);
    let frame = hit.byte("g4")?;
    let form = match base_exp.checked_sub(a9.load) {
        Some(at) => BASE_EXP4.here(a9.code, at)?,
        None => None,
    };
    let exp_at = match form {
        Some(form)
            if call(&form, "g1", a9.load)? == get_data
                && call(&form, "g2", a9.load)? == get_data =>
        {
            call(&form, "g3", a9.load)?
        }
        _ => return refuse("table d'expérience : code inattendu"),
    };
    let badges = one(&BADGES4, body, "badges")?;
    let counter = call(&badges, "g1", base)?;
    if call(&badges, "g2", base)? != counter {
        return refuse("badges : code inattendu");
    }
    let wanted = if johto { COUNT4_JOHTO } else { COUNT4 };
    expect(a9.code, a9.load, counter, wanted, "badges")?;
    let before = badges.start.saturating_sub(0x100);
    let zone = clip(body, before, badges.start);
    let trainer = call(&one(&TRAINER4, zone, "dresseur")?, "g1", base + before)?;
    let near = clip(a9.code, counter - a9.load, counter - a9.load + 0x200);
    let champion = !johto && count(near, CLEARED4) == 1;
    let mark = (end_ram as u32).to_le_bytes();
    let words: Vec<usize> = a9
        .code
        .as_chunks::<4>()
        .0
        .iter()
        .enumerate()
        .filter(|(_, w)| **w == mark)
        .map(|(i, _)| 4 * i)
        .collect();
    let [word] = words[..] else {
        return refuse(format!(
            "début de la mémoire libre : {} trouvé(s) au lieu de 1",
            words.len()
        ));
    };
    let mut new = CODE4.to_vec();
    let top = caps.len() as u8 - 1;
    new[0x18] = top;
    new[0x1C] = top;
    new[0x22] = if champion { 8 } else { 0xFF };
    new[0x44] = frame.wrapping_add(5);
    new[0x4A] = frame.wrapping_add(5);
    for (at, target) in [
        (0x04, get_data),
        (0x0E, trainer),
        (0x14, counter),
        (0x34, get_data),
        (0x3A, exp_at),
    ] {
        put(&mut new, at, &bl(end_ram + at, target)?)?;
    }
    new[0x1E] = literal(end_ram + 0x1E, end_ram + new.len())?;
    let table_at = (end_ram + new.len() + 4) as u32;
    new.extend(table_at.to_le_bytes());
    new.extend(table(caps));
    new.extend(meta(source));
    new.resize(new.len().max(GROW), 0);
    let mut out = [body, &new].concat();
    let site = hit.at("g1")?;
    put(&mut out, site, &bl(base + site, end_ram)?)?;
    Ok(Plan {
        body: out,
        word: Some((word, (end_ram + GROW) as u32)),
        champion,
    })
}

fn rfind(data: &[u8], pattern: &[u8], end: usize) -> Option<usize> {
    crate::bytes::find_all(clip(data, 0, end), pattern).pop()
}

fn referenced(body: &[u8], at: usize) -> bool {
    (at.saturating_sub(1024)..at)
        .step_by(2)
        .any(|q| body[q + 1] >> 3 == 9 && ((q + 4) & !3) + 4 * usize::from(body[q]) == at)
}

fn plan5(body: &[u8], base: usize, caps: &[u8], source: &Source, names: &[&[u8]]) -> Res<Plan> {
    let bad = || refuse("gain d'expérience : code inattendu");
    let hit = one(&END5, body, "gain d'expérience")?;
    let begin = START5
        .iter()
        .filter_map(|start| rfind(body, start, hit.start))
        .max();
    let Some(begin) = begin.filter(|b| *b >= 4 && hit.start - b <= 0x400) else {
        return bad();
    };
    let head = [hit.byte("g6")?, 0xB5, hit.byte("g5")? | 0x80];
    if part(body, begin - 4, 3)? != head {
        return bad();
    }
    let member = call(&hit, "g2", base)?;
    expect(body, base, member, MEMBER5, "équipe")?;
    let badges = call(&one(&BADGES5, body, "badges")?, "g1", base)?;
    let look = badges.checked_sub(base).map(|o| clip(body, o, o + 8));
    let dex = match look {
        Some([0, 0x68, dex, 0x30, 0, 0x78, 0x70, 0x47]) if *dex >= 0x18 => dex - 0x18,
        _ => return refuse("badges : code inattendu"),
    };
    let level = one(&LEVEL5, body, "table d'expérience")?;
    let exp_at = call(&level, "g2", base)?;
    let form = u32_at(
        body,
        ((level.at("g1")? + 4) & !3) + 4 * usize::from(level.byte("g1")?),
    )?;
    if form > 0x400 {
        return refuse("table d'expérience : code inattendu");
    }
    let padded = |text: &&[u8]| {
        let mut out = text.to_vec();
        out.resize((text.len() + 1).next_multiple_of(4), 0);
        out
    };
    let block: Vec<u8> = names.iter().flat_map(padded).collect();
    if count(body, &block) != 1 {
        return refuse("place libre introuvable");
    }
    let first = find(body, &block).ok_or(RomError::Truncated)?;
    let kept_mark = [KEPT5, b"\0"].concat();
    let kept = first + find(&block, &kept_mark).ok_or(RomError::Truncated)?;
    let (second, last) = (kept + KEPT5.len() + 1, first + block.len());
    let room = 12 + table(caps).len() + 28;
    if first % 4 != 0 || kept - first < CODE5.len() || last - second < room {
        return refuse("place libre insuffisante");
    }
    let mut new = body.to_vec();
    let mut refs = 0;
    let spare = (base + kept + 5) as u32;
    for p in (0..body.len().saturating_sub(3)).step_by(4) {
        let Some(target) = off_at(body, p)?.checked_sub(base) else {
            continue;
        };
        if (first..last).contains(&target) && !(kept..second).contains(&target) {
            if !referenced(body, p) {
                return refuse("place libre utilisée autrement que prévu");
            }
            put32(&mut new, p, spare)?;
            refs += 1;
        }
    }
    if refs < names.len() - 1 {
        return refuse("place libre inattendue");
    }
    let (here, lits) = (base + first, base + second);
    let mut hook = CODE5.to_vec();
    for at in [0x0A, 0x0E, 0x14] {
        hook[at] = caps.len() as u8 - 1;
    }
    hook[0x18] = dex;
    hook[0x2E] = hit.byte("g1")?;
    hook[0x60] = hit.byte("g5")?;
    hook[0x62] = hit.byte("g6")?;
    for (at, target) in [(0x06, badges), (0x38, member), (0x46, exp_at)] {
        put(&mut hook, at, &bl(here + at, target)?)?;
    }
    for (i, at) in [0x10, 0x1E, 0x40].into_iter().enumerate() {
        hook[at] = literal(here + at, lits + 4 * i)?;
    }
    hook.resize(kept - first, 0);
    let mut data = crate::bytes::pack32(&[(lits + 12) as u32, DEX_MAGIC, form]);
    data.extend(table(caps));
    data.extend(meta(source));
    data.resize(last - second, 0);
    put(&mut new, first, &hook)?;
    put(&mut new, second, &data)?;
    let site = hit.at("g4")?;
    put(&mut new, site, &bl(base + site, here)?)?;
    Ok(Plan {
        body: new,
        word: None,
        champion: true,
    })
}

fn find_meta(body: &[u8]) -> Res<Option<(usize, Source)>> {
    let Some(at) = find(body, MAGIC) else {
        return Ok(None);
    };
    let digest = part(body, at + 20, 8)?
        .try_into()
        .map_err(|_| RomError::Truncated)?;
    let word = |i: usize| u32_at(body, at + 8 + 4 * i);
    Ok(Some((at, (word(0)?, word(1)?, word(2)?, digest))))
}

fn digest(data: &[u8]) -> [u8; 8] {
    Blake2s::<U8>::digest(data).into()
}

fn store_arm9(rom: &mut Vec<u8>, at: usize, value: u32) -> Res<()> {
    let value = value.to_le_bytes();
    let head = code::arm9_head(rom)?;
    let (a9, module) = code::arm9_read(rom)?;
    let end = off_at(&a9, module + 0x14)?;
    if end != 0 {
        let size = end.checked_sub(head.load).ok_or(RomError::Truncated)?;
        if let Some(raw) = blz::patch(clip(rom, head.at, head.at + size), at, &value)? {
            return put(rom, head.at, &raw);
        }
    }
    code::set_bytes(rom, code::Place::Arm9, at, &value)
}

fn blank(rom: &[u8], start: usize) -> bool {
    start <= rom.len() && rom[start..].iter().all(|b| *b == 0xFF)
}

fn slot(rom: &[u8], entry: &Entry, size: usize, reserved: usize) -> Res<usize> {
    let (_, spans) = nds::fat(rom)?;
    let (start, end) = nds::fat_entry(&spans, entry[6] as usize)?;
    if start + size <= nds::next_start(rom, &spans, end)? {
        return Ok(start);
    }
    let at = (nds::content_end(rom)?.max(reserved) + 0x1FF) & !0x1FF;
    if at + size > NDS_LIMIT || !(at > rom.len() || blank(rom, at)) {
        return refuse("place insuffisante dans la ROM");
    }
    Ok(at)
}

fn pack(rom: &[u8], body: &[u8], entry: &Entry, reserved: usize) -> Res<(Vec<u8>, usize)> {
    let data = if entry[7] >> 24 & 1 != 0 {
        blz::compress(body, 0)?
    } else {
        Some(body.to_vec())
    };
    let Some(data) = data else {
        return refuse("compression impossible");
    };
    let at = slot(rom, entry, data.len(), reserved)?;
    Ok((data, at))
}

fn backup_place(rom: &[u8], size: usize) -> Res<usize> {
    let at = (nds::content_end(rom)? + 0x1FF) & !0x1FF;
    let fits = at + size <= rom.len() && blank(rom, at);
    Ok(if fits { at } else { 0 })
}

fn claim(rom: &mut [u8], end: usize) -> Res<()> {
    if end > off_at(rom, 0x80)? {
        put32(rom, 0x80, end as u32)?;
        nds::fix_header(rom)?;
    }
    nds::keep_readable(rom, end)
}

fn store_overlay(rom: &mut Vec<u8>, number: usize, data: &[u8], at: usize, grow: usize) -> Res<()> {
    let (entry_at, entry) = overlay_entry(rom, number)?;
    let fat_at = off_at(rom, 0x48)?;
    let id = entry[6] as usize;
    let (start, end) = (
        off_at(rom, fat_at + 8 * id)?,
        off_at(rom, fat_at + 8 * id + 4)?,
    );
    nds::grow(rom, at + data.len())?;
    crate::bytes::fill(rom, start, end, 0xFF);
    put(rom, at, data)?;
    nds::set_span(rom, fat_at, id, at, at + data.len())?;
    put32(rom, entry_at + 8, entry[2] + grow as u32)?;
    if entry[7] >> 24 & 1 != 0 {
        put32(
            rom,
            entry_at + 28,
            entry[7] & 0xFF00_0000 | data.len() as u32,
        )?;
    }
    claim(rom, at + data.len())
}

fn build(
    rom: &[u8],
    key: &str,
    caps: &[u8],
    body: &[u8],
    entry: &Entry,
    source: &Source,
) -> Res<Plan> {
    if is_gen5(key) {
        let names = if key.ends_with('2') {
            NAMES5_B2W2
        } else {
            NAMES5_BW
        };
        return plan5(body, entry[1] as usize, caps, source, names);
    }
    let (a9, _) = code::arm9_read(rom)?;
    let load = off_at(rom, 0x28)?;
    let a9 = Arm9 { code: &a9, load };
    plan4(body, entry, &a9, caps, source, is_johto(key))
}

fn label(key: &str, caps: &[u8], champion: bool) -> String {
    let rows: Vec<String> = caps
        .iter()
        .enumerate()
        .map(|(k, c)| format!("{k} badge{} = N.{c}", if k > 1 { "s" } else { "" }))
        .collect();
    let end = match (is_johto(key), champion, is_gen5(key)) {
        (true, ..) => "",
        (_, false, _) => " (reste au dernier plafond après le titre de Maître)",
        (_, _, true) => " ; plus de plafond avec le Pokédex National",
        _ => " ; plus de plafond après le titre de Maître",
    };
    format!("Level cap : {}{end}", rows.join(", "))
}

fn valid(key: &str, caps: &[u8]) -> bool {
    steps(key).is_some_and(|s| s.len() == caps.len()) && caps.iter().all(|c| (1..=100).contains(c))
}

fn try_patch(rom: &mut Vec<u8>, key: &str, caps: &[u8]) -> Res<String> {
    let steps = match steps(key) {
        Some(steps) if is_gen5(key) || is_gen4(key) => steps,
        _ => return refuse("jeu non pris en charge"),
    };
    if !valid(key, caps) {
        return refuse(format!(
            "plafonds invalides : {} niveaux de 1 à 100 attendus",
            steps.len()
        ));
    }
    if !nds::has_title(rom, key) {
        return refuse("la ROM ne correspond pas au jeu");
    }
    let gen5 = is_gen5(key);
    let (number, entry, body) = battle_overlay(rom, key, if gen5 { &END5 } else { &EXP4 })?;
    if let Some((at, source)) = find_meta(&body)? {
        let table = table(caps);
        let start = at.checked_sub(table.len()).ok_or(RomError::Truncated)?;
        let flag = start.checked_sub(4 + CODE4.len()).map(|o| o + 0x22);
        let champion = gen5 || u8_at(&body, flag.ok_or(RomError::Truncated)?)? == 8;
        let mut new = body;
        put(&mut new, start, &table)?;
        let (data, at) = pack(rom, &new, &entry, source.1 as usize)?;
        store_overlay(rom, number, &data, at, 0)?;
        return Ok(label(key, caps, champion) + " (mis à jour)");
    }
    let (start, end) = nds::fat_entry(&nds::fat(rom)?.1, entry[6] as usize)?;
    let before = clip(rom, start, end).to_vec();
    let backup = if gen5 {
        backup_place(rom, before.len())?
    } else {
        0
    };
    let backup_end = if backup != 0 {
        backup + before.len()
    } else {
        0
    };
    let source = (backup as u32, backup_end as u32, entry[7], digest(&before));
    let plan = build(rom, key, caps, &body, &entry, &source)?;
    let (data, mut at) = pack(rom, &plan.body, &entry, backup_end)?;
    let mut grow = 0;
    if let Some((word, value)) = plan.word {
        store_arm9(rom, word, value)?;
        at = slot(rom, &entry, data.len(), 0)?;
        grow = GROW;
    }
    store_overlay(rom, number, &data, at, grow)?;
    if backup != 0 {
        put(rom, backup, &before)?;
        claim(rom, backup_end)?;
    }
    Ok(label(key, caps, plan.champion))
}

pub fn patch(rom: &mut Vec<u8>, key: &str, caps: &[u8], log: &mut Vec<String>) -> bool {
    match try_patch(rom, key, caps) {
        Ok(text) => {
            log.push(text);
            true
        }
        Err(error) => {
            log.push(format!("Level cap : NON appliqué ({error})"));
            false
        }
    }
}

pub struct OriginalOverlay {
    pub number: usize,
    pub file: usize,
    pub data: Vec<u8>,
    pub entry: Vec<u8>,
}

fn try_original(rom: &[u8], key: &str) -> Res<Option<OriginalOverlay>> {
    if !is_gen5(key) {
        return Ok(None);
    }
    let number = overlay_number(key)?;
    let (entry_at, entry) = overlay_entry(rom, number)?;
    let body = code::overlay_read(rom, number)?;
    let Some((at, source)) = find_meta(&body)? else {
        return Ok(None);
    };
    let raw = clip(rom, source.0 as usize, source.1 as usize);
    if raw.is_empty() || raw.len() > 0x20_0000 || digest(raw) != source.3 {
        return Ok(None);
    }
    let before = if source.2 >> 24 & 1 != 0 {
        blz::decompress(raw)?
    } else {
        raw.to_vec()
    };
    let size = steps(key).map_or(0, <[_]>::len);
    let start = at
        .checked_sub(size.next_multiple_of(4))
        .ok_or(RomError::Truncated)?;
    let caps = part(&body, start, size)?;
    if !valid(key, caps) || build(rom, key, caps, &before, &entry, &source)?.body != body {
        return Ok(None);
    }
    Ok(Some(OriginalOverlay {
        number,
        file: entry[6] as usize,
        data: raw.to_vec(),
        entry: [part(rom, entry_at, 28)?, &source.2.to_le_bytes()].concat(),
    }))
}

pub fn original_overlay(rom: &[u8], key: &str) -> Option<OriginalOverlay> {
    try_original(rom, key).ok().flatten()
}

pub fn unique(data: &[u8], pattern: &[u8]) -> Option<usize> {
    only(data, pattern)
}

pub fn after(data: &[u8], pattern: &[u8], from: usize) -> Option<usize> {
    find_from(data, pattern, from)
}
