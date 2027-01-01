use crate::bytes::{count, find, find_from, part, put, put16, u16_at, u32_at, u8_at};
use crate::ctr::code::{exefs_code, ips};
use crate::ctr::disk::Disk;
use crate::ctr::save::write_rom;
use crate::ctr::{read_tid, rename, Azahar};
use crate::error::{refuse, Res, RomError};
use crate::level_cap_gb::fix_checksum;
use crate::nds::code::{arm9_read, set_changed, Place};
use crate::report::{side_path, side_threshold, with_suffix, write_file};
use crate::rom_finder::base_tid;
use crate::rom_read::ext as ends;
use crate::tables::ctr::{CTR_LOOP, CTR_ROLL, CTR_TEST};
use serde_json::{json, Value};
use std::path::Path;

const LOWEST: f64 = 2.0;
const HIGHEST: f64 = 65536.0;
const CTR_HIGHEST: f64 = 4096.0;
const LOOP_MAX: u32 = 32768;
const CTR_MAX_ROLLS: u32 = 0x10000;
const ALWAYS: u32 = 0x10000;
const NOP: u16 = 0x46C0;
const LOOP: [u16; 13] = [
    0x1C21, 0x4643, 0x4019, 0x0C09, 0x4034, 0x4061, 0x9A05, 0x1C10, 0x4018, 0x0C00, 0x4041, 0x4032,
    0x4051,
];

#[derive(Debug, Clone, PartialEq)]
pub struct Odds {
    pub threshold: u32,
    pub label: String,
    chance: Option<Chance>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Chance {
    direct: (u32, u32),
    looped: (u32, u32),
}

fn halved(t: f64, most: u32) -> (u32, u32) {
    let round = |k: u32| (t / f64::from(1_u32 << k) + 0.5) as u32;
    let k = (0..31).find(|k| round(*k) <= most).unwrap_or(31);
    (k, round(k).clamp(1, most))
}

fn comma(value: f64) -> String {
    format!("{value:.1}").replace('.', ",")
}

fn label(t: u32) -> String {
    if t >= ALWAYS {
        return "100 %".into();
    }
    let real = 65536.0 / f64::from(t);
    if (real - real.round_ties_even()).abs() < 0.05 {
        format!("1 / {real:.0}")
    } else {
        format!("1 / {}", comma(real))
    }
}

fn wanted(value: &str) -> Res<Option<f64>> {
    let value = value.trim();
    if value == "always" {
        return Ok(None);
    }
    match value.replace(',', ".").parse() {
        Ok(n) => Ok(Some(n)),
        Err(_) => refuse("Chance invalide : tape un nombre (1 sur N)"),
    }
}

fn always() -> Odds {
    Odds {
        threshold: ALWAYS,
        label: "100 %".into(),
        chance: None,
    }
}

pub fn resolve(value: &str, ds: bool) -> Res<Odds> {
    let Some(n) = wanted(value)? else {
        return Ok(always());
    };
    if !(LOWEST..=HIGHEST).contains(&n) {
        return refuse("Chance hors limites : 1 sur 2 à 1 sur 65536 (ou « Tous shiny »)");
    }
    let most = if ds { 255 } else { 256 };
    let direct = halved(65536.0 / n, most);
    let threshold = direct.1 << direct.0;
    Ok(Odds {
        threshold,
        label: label(threshold),
        chance: Some(Chance {
            direct,
            looped: halved(f64::from(threshold.min(LOOP_MAX)), most),
        }),
    })
}

pub fn threshold(value: &str, ds: bool) -> u32 {
    resolve(value, ds).map_or(8, |odds| odds.threshold)
}

struct Site {
    at: usize,
    cond: u16,
    looped: bool,
}

fn sites(code: &[u8], value: u16, end: usize) -> Vec<Site> {
    let half = |at: usize| u16_at(code, at).unwrap_or(0);
    let mut out = Vec::new();
    for at in (24..end.min(code.len().saturating_sub(4))).step_by(2) {
        if half(at) >> 11 != 5 || half(at) & 0xFF != value {
            continue;
        }
        let branch = half(at + 2);
        let cond = branch >> 8 & 15;
        if branch >> 12 != 0xD || !matches!(cond, 2 | 3 | 8 | 9) {
            continue;
        }
        let xors = (at - 24..at).step_by(2).filter(|k| half(*k) >> 6 == 0x101);
        if xors.count() >= 2 {
            out.push(Site {
                at,
                cond,
                looped: branch & 0xFF >= 0x80,
            });
        }
    }
    out
}

fn forced(code: &[u8], site: &Site) -> Res<u16> {
    if !matches!(site.cond, 3 | 9) {
        return Ok(NOP);
    }
    let gap = i16::from(u8_at(code, site.at + 2)? as i8);
    Ok(0xE000 | gap as u16 & 0x7FF)
}

fn lsl(d: u16, s: u16, n: u16) -> u16 {
    n << 6 | s << 3 | d
}

fn lsr(d: u16, s: u16, n: u16) -> u16 {
    0x0800 | n << 6 | s << 3 | d
}

fn eor(d: u16, s: u16) -> u16 {
    0x4040 | s << 3 | d
}

fn and(d: u16, s: u16) -> u16 {
    0x4000 | s << 3 | d
}

type Edit = (usize, Vec<u16>);

fn loop_block(rom: &[u8], at: usize, shift: u16) -> Option<Edit> {
    let start = at.checked_sub(2 * LOOP.len())?;
    if crate::bytes::words_at(rom, start, LOOP.len()).ok()? != LOOP {
        return None;
    }
    let mut new = vec![
        0x9A05,
        eor(2, 4),
        lsr(1, 2, shift),
        lsl(2, 2, 16),
        lsr(2, 2, shift),
        eor(1, 2),
        0x4643,
        lsl(4, 4, 16),
        lsr(4, 4, 16),
    ];
    new.resize(LOOP.len(), NOP);
    Some((start, new))
}

fn test_block(rom: &[u8], at: usize, shift: u16) -> Option<Edit> {
    let start = at.checked_sub(16)?;
    let old = crate::bytes::words_at(rom, start, 8).ok()?;
    let high = |h: u16| h >> 6 == 0x0800 >> 6 | 16;
    if !high(old[0]) || old[1] >> 11 != 9 || !high(old[4]) {
        return None;
    }
    let (a, x) = (old[0] & 7, old[0] >> 3 & 7);
    let m = old[1] >> 8 & 7;
    let (b, y) = (old[4] & 7, old[4] >> 3 & 7);
    if old[2..4] != [and(x, m), eor(a, x)] || old[5..] != [eor(a, b), and(y, m), eor(a, y)] {
        return None;
    }
    let four: std::collections::BTreeSet<u16> = [a, x, y, m].into();
    if four.len() != 4 || u16_at(rom, at).ok()? & 7 << 8 != a << 8 {
        return None;
    }
    let new = vec![
        eor(x, y),
        old[1],
        lsr(a, x, shift),
        lsl(x, x, 16),
        lsr(x, x, shift),
        eor(a, x),
        NOP,
        NOP,
    ];
    Some((start, new))
}

pub fn patch_gba(rom: &mut [u8], value: &str, log: &mut Vec<String>) -> Res<bool> {
    let odds = resolve(value, false)?;
    let sites = sites(rom, 7, 0x40_0000);
    if sites.len() != 5 || sites.iter().filter(|s| s.looped).count() != 1 {
        log.push(format!(
            "Chance de shiny : NON changée (tests introuvables : {} au lieu de 5)",
            sites.len()
        ));
        return Ok(false);
    }
    let (mut blocks, mut limits) = (Vec::new(), Vec::new());
    for site in &sites {
        let Some(chance) = odds.chance else {
            if !site.looped {
                blocks.push((site.at + 2, vec![forced(rom, site)?]));
            }
            continue;
        };
        let (k, m) = if site.looped {
            chance.looped
        } else {
            chance.direct
        };
        if k != 0 {
            let make = if site.looped { loop_block } else { test_block };
            let Some(block) = make(rom, site.at, 16 + k as u16) else {
                log.push("Chance de shiny : NON changée (code d'un test inattendu)".into());
                return Ok(false);
            };
            blocks.push(block);
        }
        limits.push((site.at, (m - 1) as u8));
    }
    for (at, words) in blocks {
        crate::bytes::put_words(rom, at, &words)?;
    }
    for (at, limit) in limits {
        put(rom, at, &[limit])?;
    }
    log.push(format!(
        "Chance de shiny : {} (au lieu de 1 / 8192 ; non testé en jeu)",
        odds.label
    ));
    Ok(true)
}

fn dv_sites(rom: &[u8]) -> Vec<usize> {
    let (mut out, mut at) = (Vec::new(), 0);
    while let Some(start) = find_from(rom, &[0xCD], at) {
        let Some(code) = rom.get(start..start + 14) else {
            break;
        };
        let same = code[3] == 0x47 && code[4..7] == code[..3] && code[7..9] == [0x4F, 0x21];
        let place = matches!(code[9..11], [0x0C, 0xD2] | [0xF5, 0xD0]);
        if same && place && code[11..] == [0x78, 0x22, 0x71] {
            out.push(start);
            at = start + 14;
        } else {
            at = start + 1;
        }
    }
    out
}

fn dv_routine(call: &[u8], odds: &Odds) -> Vec<u8> {
    let mut code = [call, &[0x47], call, &[0x4F, 0xC5]].concat();
    if odds.chance.is_some() {
        let [high, low] = (odds.threshold.min(0xFFFF) as u16).to_be_bytes();
        code.extend(call);
        code.extend([
            0xFE,
            high,
            0x38,
            8 + call.len() as u8,
            0x20,
            4 + call.len() as u8,
        ]);
        code.extend(call);
        code.extend([0xFE, low, 0x38, 2, 0xC1, 0xC9]);
    }
    code.extend([0xC1, 0x78, 0xE6, 0xF0, 0xF6, 0x2A, 0x47, 0x0E, 0xAA, 0xC9]);
    code
}

pub fn patch_gbc(rom: &mut [u8], value: &str, log: &mut Vec<String>) -> Res<bool> {
    const BANK: usize = 0x4000;
    let odds = resolve(value, false)?;
    let sites = dv_sites(rom);
    let [site] = sites[..] else {
        log.push(format!(
            "Chance de shiny : NON changée (code des DV introuvable : {} au lieu de 1)",
            sites.len()
        ));
        return Ok(false);
    };
    let code = dv_routine(part(rom, site, 3)?, &odds);
    let bank = site / BANK;
    let zone = part(rom, bank * BANK, BANK)?;
    let used = zone.iter().rposition(|b| *b != 0).map_or(0, |i| i + 1);
    let at = used + 16;
    if at + code.len() > BANK {
        log.push("Chance de shiny : NON changée (pas de place libre dans la ROM)".into());
        return Ok(false);
    }
    put(rom, bank * BANK + at, &code)?;
    let shown = if bank != 0 { BANK + at } else { at };
    let [low, high] = (shown as u16).to_le_bytes();
    put(rom, site, &[0xCD, low, high, 0, 0, 0, 0, 0])?;
    fix_checksum(rom)?;
    log.push(format!(
        "Chance de shiny : {} pour les Pokémon sauvages (au lieu de 1 / 8192)",
        odds.label
    ));
    Ok(true)
}

pub fn patch_nds(rom: &mut Vec<u8>, value: &str, log: &mut Vec<String>) -> Res<bool> {
    let odds = resolve(value, true)?;
    let (old, _) = arm9_read(rom)?;
    let sites = sites(&old, 8, usize::MAX);
    let tests = sites.iter().filter(|s| !s.looped).count();
    if tests != 1 || sites.len() > 2 {
        log.push(format!(
            "Chance de shiny : NON changée (test introuvable : {tests} trouvés)"
        ));
        return Ok(false);
    }
    let mut new = old.clone();
    for site in &sites {
        let Some(chance) = odds.chance else {
            if !site.looped {
                put16(&mut new, site.at + 2, forced(&old, site)?)?;
            }
            continue;
        };
        let (k, m) = if site.looped {
            chance.looped
        } else {
            chance.direct
        };
        if k != 0 {
            let start = site.at.checked_sub(0x24).ok_or(RomError::Truncated)?;
            let mut shifts = Vec::new();
            for at in (start..site.at).step_by(2) {
                let half = u16_at(&old, at)?;
                if half >> 6 == 0x0800 >> 6 | 16 {
                    shifts.push((at, half & !(31 << 6) | (16 + k as u16) << 6));
                }
            }
            if shifts.len() != 4 {
                log.push(format!(
                    "Chance de shiny : NON changée (code d'un test inattendu : {} décalages)",
                    shifts.len()
                ));
                return Ok(false);
            }
            for (at, half) in shifts {
                put16(&mut new, at, half)?;
            }
        }
        put(&mut new, site.at, &[m as u8])?;
    }
    set_changed(rom, Place::Arm9, &old, &new)?;
    log.push(format!(
        "Chance de shiny : {} (au lieu de 1 / 8192 ; non testé en jeu)",
        odds.label
    ));
    Ok(true)
}

fn arm_imm(value: u32) -> Option<u32> {
    let found = |r: &u32| value.rotate_left(2 * r) < 256;
    let r = (0..16).find(found)?;
    Some(r << 8 | value.rotate_left(2 * r))
}

#[derive(Debug, Clone, PartialEq)]
pub struct CtrOdds {
    pub threshold: u32,
    pub label: String,
    rolls: Option<u32>,
}

pub fn ctr_resolve(value: &str) -> Res<CtrOdds> {
    let Some(n) = wanted(value)? else {
        return Ok(CtrOdds {
            threshold: ALWAYS,
            label: "100 %".into(),
            rolls: None,
        });
    };
    if !(LOWEST..=CTR_HIGHEST).contains(&n) {
        return refuse("Chance hors limites : 1 sur 2 à 1 sur 4096 (ou « Tous shiny »)");
    }
    let miss: f64 = 1.0 - 1.0 / 4096.0;
    let want = (1.0 - 1.0 / n).ln() / miss.ln();
    let gap = |k: u32| (f64::from(k) / want).ln().abs();
    let mut rolls = 1;
    for k in (2..=CTR_MAX_ROLLS).filter(|k| arm_imm(*k).is_some()) {
        if gap(k) < gap(rolls) {
            rolls = k;
        }
    }
    let odds = 1.0 - miss.powf(f64::from(rolls));
    let real = 1.0 / odds;
    let shown = if real >= 10.0 {
        format!("{real:.0}")
    } else {
        comma(real)
    };
    Ok(CtrOdds {
        threshold: crate::py::round(65536.0 * odds).clamp(1, 0xFFFF) as u32,
        label: format!("1 / {shown}"),
        rolls: Some(rolls),
    })
}

pub fn ctr_patch(code: &[u8], value: &str) -> Res<(Vec<u8>, CtrOdds)> {
    ctr_patch_with_existing(code, value, None)
}

fn ctr_patch_with_existing(
    code: &[u8],
    value: &str,
    old: Option<&[u8]>,
) -> Res<(Vec<u8>, CtrOdds)> {
    let odds = ctr_resolve(value)?;
    if count(code, CTR_TEST) != 1 {
        return refuse("Chance de shiny : test introuvable dans le code du jeu");
    }
    let place = find(code, CTR_ROLL).and_then(|a| Some((a, find_from(code, CTR_LOOP, a)?)));
    let place = place.filter(|(a, b)| {
        (1..0x100).contains(&(b - a)) && find_from(code, CTR_ROLL, a + 1).is_none()
    });
    let Some((roll, again)) = place else {
        return refuse("Chance de shiny : boucle des PID introuvable");
    };
    let branch = roll.checked_sub(0x18).ok_or(RomError::Truncated)?;
    let word = u32_at(code, branch)?;
    if word >> 24 != 0x0A {
        return refuse("Chance de shiny : code inattendu");
    }
    let records = match odds.rolls.and_then(arm_imm) {
        Some(value) => {
            let set = (0xE3A0_0000 | value).to_le_bytes().to_vec();
            vec![(roll, set.clone()), (again, set)]
        }
        None => {
            let to = crate::level_cap_ctr::branch_target(branch, word);
            let gap = to - roll as i64 - 8;
            let jump = 0xEA00_0000 | (gap >> 2) as u32 & 0xFF_FFFF;
            vec![(roll, jump.to_le_bytes().to_vec())]
        }
    };
    Ok((ips(old, &records)?, odds))
}

fn write_side(src: &Path, out: &Path, value: &str, threshold: u32, tid: Option<u64>) -> Res<()> {
    let old = side_path(&src.with_extension(""));
    let stem = out.with_extension("");
    if old.is_file() {
        let mut data: Value = serde_json::from_slice(&std::fs::read(old)?)
            .map_err(|e| RomError::Io(std::io::Error::other(e)))?;
        if let Some(map) = data.as_object_mut() {
            map.insert("shinyThreshold".into(), threshold.into());
        }
        return write_file(
            &with_suffix(&stem, ".pklab.json"),
            data.to_string().as_bytes(),
        );
    }
    let name = src.file_name().map(|n| n.to_string_lossy().into_owned());
    let mut data = json!({"shinyThreshold": threshold, "source": name, "choice": value});
    if let (Some(tid), Some(map)) = (tid, data.as_object_mut()) {
        map.insert("tid".into(), format!("{tid:016X}").into());
    }
    let text = pklab_data::pyjson::dumps(&data);
    write_file(&with_suffix(&stem, ".shiny.json"), text.as_bytes())
}

fn make_ctr(src: &Path, out: &Path, value: &str, azahar: &Azahar) -> Res<String> {
    let mut disk = Disk::open(src)?;
    let old = match std::fs::read(with_suffix(src, ".exefsdir").join("code.ips")) {
        Ok(data) if data.starts_with(b"PATCH") && data.ends_with(b"EOF") => Some(data),
        Ok(_) => return refuse("Correctif code.ips existant invalide"),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(e.into()),
    };
    let (patch, odds) = ctr_patch_with_existing(&exefs_code(&disk)?, value, old.as_deref())?;
    let tid = read_tid(&disk.read(0, 0x200)?).unwrap_or(0);
    let tid = azahar.pick_tid(base_tid(tid))?;
    rename(&mut disk, tid)?;
    write_rom(&disk, src, out)?;
    let folder = with_suffix(out, ".exefsdir");
    let made = std::fs::create_dir_all(&folder).map_err(RomError::Io);
    if let Err(error) = made.and_then(|()| write_file(&folder.join("code.ips"), &patch)) {
        let _ = std::fs::remove_file(out);
        let _ = std::fs::remove_dir_all(&folder);
        return Err(error);
    }
    write_side(src, out, value, odds.threshold, Some(tid))?;
    Ok(format!(
        "Chance de shiny : {} (au lieu de 1 / 4096)",
        odds.label
    ))
}

pub fn make_shiny_rom(src: &Path, out: &Path, value: &str, azahar: &Azahar) -> Res<String> {
    let ds = ends(src, &[".nds"]);
    let ctr = ends(src, crate::tables::finder::CTR_EXTS);
    let threshold = if ctr {
        ctr_resolve(value)?.threshold
    } else {
        resolve(value, ds)?.threshold
    };
    if side_threshold(src) != 8 {
        return refuse("Cette ROM a déjà une chance de shiny modifiée : pars de la ROM d'avant");
    }
    if ctr {
        return make_ctr(src, out, value, azahar);
    }
    let mut rom = std::fs::read(src)?;
    let mut log = Vec::new();
    let done = if ends(src, &[".gbc", ".gb"]) {
        patch_gbc(&mut rom, value, &mut log)?
    } else if ds {
        patch_nds(&mut rom, value, &mut log)?
    } else {
        patch_gba(&mut rom, value, &mut log)?
    };
    let line = log
        .pop()
        .unwrap_or_else(|| "ROM non prise en charge".into());
    if !done {
        return refuse(line);
    }
    write_file(out, &rom)?;
    write_side(src, out, value, threshold, None)?;
    Ok(line)
}
