use crate::bytes::{clip, pack32, u32_at};
use crate::ctr::code::Record;
use crate::ctr::family::Family;
use crate::error::{refuse, Res};
use crate::rx::Pattern;
use crate::tables::ctr::*;

const BASE: usize = 0x10_0000;

pub enum Word {
    Raw(u32),
    Jump(u32, &'static str),
    Slot(&'static str),
}

pub fn branch(from: usize, to: usize, op: u32) -> Res<u32> {
    let gap = to as i64 - from as i64 - 8;
    if !from.is_multiple_of(4) || !to.is_multiple_of(4) || !(-0x200_0000..0x200_0000).contains(&gap)
    {
        return refuse("branche hors de portée");
    }
    Ok(op << 24 | (gap >> 2) as u32 & 0xFF_FFFF)
}

pub fn branch_target(from: usize, word: u32) -> i64 {
    from as i64 + 8 + i64::from((word << 8) as i32 >> 6)
}

fn one(pattern: &Pattern, code: &[u8], end: usize, what: &str) -> Res<usize> {
    let hits = pattern.within(code, 0, end)?;
    let mut hits = hits.iter().map(|h| h.start).filter(|at| at % 4 == 0);
    match (hits.next(), hits.next()) {
        (Some(at), None) => Ok(at),
        (None, _) => refuse(format!("{what} introuvable")),
        _ => refuse(format!("{what} ambigu")),
    }
}

fn holds(code: &[u8], start: usize, end: usize, word: u32) -> bool {
    crate::bytes::find(clip(code, start, end), &word.to_le_bytes()).is_some()
}

fn check6(code: &[u8], progress: &Pattern, end: usize, setup: usize, flag: usize) -> Res<()> {
    if !holds(code, setup.saturating_sub(0x140), setup, 0xE584_507C)
        || !holds(code, setup, setup + 0x60, 0xE5C4_00A3)
    {
        return refuse("compteur de badges introuvable");
    }
    let hits = progress.within(code, setup, end.min(setup + 0x100))?;
    let mut hits = hits.iter().filter(|h| h.start % 4 == 0);
    let (Some(hit), None) = (hits.next(), hits.next()) else {
        return refuse("drapeaux d'événements introuvables");
    };
    let at = hit.end - 4;
    if branch_target(at, u32_at(code, at)?) != flag as i64 {
        return refuse("lecture des drapeaux inattendue");
    }
    Ok(())
}

fn check7(code: &[u8], obey: u32, setup: usize) -> Res<()> {
    let part = clip(code, setup, setup + 0x80);
    let word = |at: usize| u32_at(part, at);
    let mut hits = Vec::new();
    for at in (0..part.len().saturating_sub(7)).step_by(4) {
        if word(at)? == 0xE7D1_0000 && word(at + 4)? == 0xE5C6_0000 | obey {
            hits.push(at);
        }
    }
    let [hit] = hits[..] else {
        return refuse("niveau des tampons introuvable");
    };
    for at in (0..hit).step_by(4) {
        let w = word(at)?;
        if w & 0xFFFF_F000 == 0xE59F_1000 {
            let place = u32_at(code, setup + at + 8 + (w & 0xFFF) as usize)? as usize;
            let table = place.checked_sub(BASE);
            if table.is_some_and(|t| clip(code, t, t + 6) == OBEY_LEVELS) {
                return Ok(());
            }
        }
    }
    refuse("table des tampons inattendue")
}

struct Symbols {
    egg: usize,
    grow: usize,
    minexp: usize,
    getflag: usize,
    flags: (u32, u32),
    obey: u32,
}

fn assemble(hook: &[Word], base: usize, symbols: &Symbols, caps: &[u8]) -> Res<Vec<u8>> {
    let mut words = Vec::new();
    for (i, word) in hook.iter().enumerate() {
        words.push(match word {
            Word::Raw(value) => *value,
            Word::Jump(op, name) => {
                let to = match *name {
                    "egg" => symbols.egg,
                    "grow" => symbols.grow,
                    "minexp" => symbols.minexp,
                    _ => symbols.getflag,
                };
                branch(base + 4 * i, to, *op)?
            }
            Word::Slot("flags") => symbols.flags.0,
            Word::Slot("flag") => symbols.flags.1,
            Word::Slot(_) => 0xE5D7_6000 | symbols.obey,
        });
    }
    let mut out = pack32(&words);
    out.extend(caps);
    out.resize(out.len().next_multiple_of(4), 0);
    Ok(out)
}

fn records(code: &[u8], family: Family, caps: &[u8]) -> Res<Vec<Record>> {
    let end = family.shared()?.text_end;
    if code.len() < end {
        return refuse("code du jeu trop court");
    }
    let six = family.is_gen6();
    let (grow, minexp, hook) = if six {
        (GROW6, MINEXP6, HOOK6)
    } else {
        (GROW7, MINEXP7, HOOK7)
    };
    let setup = one(&SETUP, code, end, "préparation du combat")?;
    let egg = one(&EGG, code, end, "test d'œuf")?;
    let mut symbols = Symbols {
        egg: egg + 4,
        grow: one(&grow, code, end, "courbe d'expérience")?,
        minexp: one(&minexp, code, end, "seuil d'expérience")?,
        getflag: 0,
        flags: (0, 0),
        obey: 0,
    };
    if six {
        let (progress, flags) = if family == Family::Xy {
            (PROGRESS_XY, FLAG_XY)
        } else {
            (PROGRESS_ORAS, FLAG_ORAS)
        };
        symbols.getflag = one(&GETFLAG, code, end, "drapeau de Maître")?;
        symbols.flags = flags;
        check6(code, &progress, end, setup, symbols.getflag)?;
    } else {
        symbols.obey = if family == Family::Sm {
            OBEY_SM
        } else {
            OBEY_USUM
        };
        check7(code, symbols.obey, setup)?;
    }
    let used = clip(code, 0, end).iter().rposition(|b| *b != 0);
    let used = used.map_or(0, |at| at + 1);
    let start = (used + 0x13) & !0xF;
    if end - used >= 0x1000 {
        return refuse("fin du code inattendue");
    }
    let blob = assemble(hook, start, &symbols, caps)?;
    if start + blob.len() > end {
        return refuse("pas assez de place");
    }
    let jump = branch(egg, start, 0xEA)?;
    Ok(vec![(start, blob), (egg, jump.to_le_bytes().to_vec())])
}

pub fn patch(code: &[u8], family: Family, caps: &[u8], log: &mut Vec<String>) -> Vec<Record> {
    let made = family.shared().and_then(|shared| {
        let wanted = shared.steps.len();
        if caps.len() != wanted || caps.iter().any(|c| !(1..=100).contains(c)) {
            return refuse(format!("{wanted} plafonds entre 1 et 100 attendus"));
        }
        records(code, family, caps)
    });
    match (made, caps.split_last()) {
        (Ok(out), Some((last, steps))) => {
            let what = if family.is_gen6() {
                "badges obtenus"
            } else {
                "grandes épreuves réussies"
            };
            let steps: Vec<String> = steps.iter().map(u8::to_string).collect();
            log.push(format!(
                "Level cap : {} selon les {what}, {last} pour la Ligue, puis aucun plafond après le titre de Maître",
                steps.join(" / ")
            ));
            out
        }
        (Err(error), _) => {
            log.push(format!("Level cap : NON appliqué ({error})"));
            Vec::new()
        }
        _ => Vec::new(),
    }
}
