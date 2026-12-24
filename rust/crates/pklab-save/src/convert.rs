use crate::bytes::View;
use crate::ctr;
use crate::diagnose::{diagnose_bytes, is_blank};
use crate::error::{Error, Result};
use crate::family::{key_family, Family, ROM_MISMATCH};
use crate::file::create_dated;
use crate::gen2;
use crate::gen4::{self, Block};
use crate::gen5;
use crate::repair::sha256;
use crate::report::{Context, Level, Report, State};
use crate::save::NDS_SIZE;
use serde_json::{json, Value};
use std::cell::Cell;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

const MAX_SIZE: usize = 8 << 20;
const FILL_SIZES: [usize; 3] = [gen2::SIZE, 0x20000, NDS_SIZE];

const DSV_TEXT: &[u8] =
    b"|<--Snip above here to create a raw sav by excluding this DeSmuME savedata footer:";
const DSV_COOKIE: &[u8] = b"|-DESMUME SAVE-|";
const DUC_MAGIC: &[u8] = b"ARDS000000000001";
const SPS_MAGIC: &[u8] = b"\x0d\0\0\0SharkPortSave\0\0\x0f\0";
const GSV_MAGIC: &[u8] = b"ADVSAVEG";
const GSV_FOOTER: &[u8] = b"xV4\x12";
const NOCASH_MAGIC: &[u8] = b"NocashGbaBackupMediaSavDataFile";

const NORMAL: &str = "La taille de ce fichier est normale.";
const NORMAL_UNKNOWN: &str =
    "La taille de ce fichier est normale, mais aucune partie n'est reconnue.";
const TOO_LONG: &str = "Ce fichier est trop long : le surplus est vide et peut être retiré.";
const TOO_SHORT: &str =
    "Ce fichier est trop court, mais il contient une partie complète : il peut être complété.";
const LOST: &str = "Ce fichier est coupé et des données indispensables manquent : il n'est pas \
                    récupérable.";
const UNKNOWN: &str = "Aucune partie reconnue dans ce fichier, ou il en manque trop pour \
                       l'identifier : rien n'est proposé.";
const EMPTY: &str = "Ce fichier est vide : il n'y a rien à récupérer.";
const AMBIGUOUS: &str = "Plusieurs lectures de ce fichier sont possibles : rien n'est proposé.";
const EXTRA: &str = "Ce fichier contient une partie, suivie de données inconnues : rien n'est \
                     retiré, par prudence.";
const NOCASH: &str = "Ce fichier vient de l'émulateur NO$GBA : ce format n'est pas converti. \
                      Exporte une sauvegarde .sav depuis NO$GBA.";
const BAD_WRAP: &str =
    "Ce fichier vient d'un autre programme, mais il est abîmé : rien n'est proposé.";
const MON_ISSUES: &str = "Ce fichier est trop court et certains Pokémon ont des problèmes : rien \
                          n'est proposé, par prudence.";
const TOO_BIG: &str = "Ce fichier est trop gros pour être une sauvegarde.";

const NOTE_OLDER: &str =
    "Le jeu chargera une version plus ancienne de la partie : la plus récente est abîmée.";
const NOTE_NEWER: &str = "La partie coupée contenait peut-être une sauvegarde plus récente.";
const NOTE_EXTRAS: &str = "Le Panthéon et les combats enregistrés peuvent être perdus.";
const NOTE_BACKUP: &str = "La copie de secours interne du jeu est incomplète : le jeu la réécrira \
                           à sa prochaine sauvegarde.";
const NOTE_DAMAGED: &str = "La sauvegarde contenue dans ce fichier a des problèmes : lance \
                            « Diagnostiquer » sur la copie convertie.";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Normal,
    Convertible,
    Lost,
    Unknown,
}

impl Verdict {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Convertible => "convertible",
            Self::Lost => "perdu",
            Self::Unknown => "inconnu",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Analysis {
    pub status: Verdict,
    pub message: &'static str,
    pub out: Option<Vec<u8>>,
    pub notes: Vec<&'static str>,
    pub missing: Vec<String>,
}

impl Analysis {
    fn told(status: Verdict, message: &'static str) -> Self {
        Self {
            status,
            message,
            out: None,
            notes: Vec::new(),
            missing: Vec::new(),
        }
    }

    fn unknown(message: &'static str) -> Self {
        Self::told(Verdict::Unknown, message)
    }

    fn lost(missing: Vec<String>) -> Self {
        Self {
            missing,
            ..Self::told(Verdict::Lost, LOST)
        }
    }

    fn convertible(message: &'static str, out: Vec<u8>, notes: Vec<&'static str>) -> Self {
        Self {
            out: Some(out),
            notes,
            ..Self::told(Verdict::Convertible, message)
        }
    }

    pub fn to_json(&self) -> Value {
        json!({
            "status": self.status.as_str(),
            "message": self.message,
            "notes": self.notes,
            "missing": self.missing,
        })
    }
}

fn is_good(state: State) -> bool {
    matches!(state, State::Ok | State::Backup)
}

fn is_unusable(state: State) -> bool {
    matches!(state, State::Blank | State::Unsupported)
}

fn state_notes(state: State) -> Vec<&'static str> {
    match state {
        State::Ok => Vec::new(),
        State::Backup => vec![NOTE_OLDER],
        _ => vec![NOTE_DAMAGED],
    }
}

fn clock_ok(tail: &[u8]) -> bool {
    tail.len() >= 40
        && tail.iter().any(|byte| *byte != 0)
        && (0..10).all(|register| tail.peek32(4 * register) < 0x100)
        && (tail.len() == 44 || tail.part(44, 48) == [0; 4])
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Wrapper {
    DeSmuMe,
    ActionReplay,
    SharkPort,
    GameSharkSp,
}

impl Wrapper {
    fn message(self) -> &'static str {
        match self {
            Self::DeSmuMe => "Ce fichier vient de l'émulateur DeSmuME : il peut être converti.",
            Self::ActionReplay => "Ce fichier vient d'un Action Replay DS : il peut être converti.",
            Self::SharkPort => {
                "Ce fichier vient d'un SharkPort ou d'un GameShark : il peut être converti."
            }
            Self::GameSharkSp => "Ce fichier vient d'un GameShark SP : il peut être converti.",
        }
    }
}

type Unwrapped<'a> = std::result::Result<Option<&'a [u8]>, &'static str>;
type Reader = fn(&[u8]) -> Unwrapped<'_>;

fn read_dsv(raw: &[u8]) -> Unwrapped<'_> {
    if !raw.ends_with(DSV_COOKIE) {
        return Ok(None);
    }
    let size = DSV_TEXT.len() + 24 + DSV_COOKIE.len();
    let Some((body, footer)) = raw
        .len()
        .checked_sub(size)
        .filter(|at| *at > 0)
        .and_then(|at| raw.split_at_checked(at))
    else {
        return Err(BAD_WRAP);
    };
    let fields = DSV_TEXT.len();
    let (padded, version) = (footer.peek32(fields + 4), footer.peek32(fields + 20));
    if !footer.starts_with(DSV_TEXT) || version != 0 || padded as usize != body.len() {
        return Err(BAD_WRAP);
    }
    Ok(Some(body))
}

fn read_duc(raw: &[u8]) -> Unwrapped<'_> {
    if raw.starts_with(DUC_MAGIC) {
        return Ok(Some(raw.part(500, raw.len())));
    }
    let bare = raw.len() == NDS_SIZE + 0xA4 && raw.part(0, 4) == [0; 4] && raw.peek8(0xA3) == 0xC0;
    Ok(bare.then(|| raw.part(0xA4, raw.len())))
}

fn shark_sum(header: &[u8], payload: &[u8], signed_header: bool) -> u32 {
    let mut total = 0u32;
    for (part, signed) in [(header, signed_header), (payload, true)] {
        for byte in part {
            let value = if signed {
                *byte as i8 as i32 as u32
            } else {
                u32::from(*byte)
            };
            total = total.wrapping_add(value << (total % 24));
        }
    }
    total
}

fn read_sps(raw: &[u8]) -> Unwrapped<'_> {
    if !raw.starts_with(SPS_MAGIC) {
        return Ok(None);
    }
    let word = |at| raw.le32(at).map_err(|_| BAD_WRAP);
    let mut at = SPS_MAGIC.len();
    for _ in 0..3 {
        at += 4 + word(at)? as usize;
    }
    let size = word(at)? as usize;
    let end = at + 4 + size;
    let expected = word(end)?;
    let (header, payload) = (raw.part(at + 4, at + 0x20), raw.part(at + 0x20, end));
    let sound = (0x1D..=0x2001C).contains(&size)
        && payload.len() == size - 0x1C
        && [false, true]
            .into_iter()
            .any(|signed| shark_sum(header, payload, signed) == expected);
    if !sound {
        return Err(BAD_WRAP);
    }
    if !is_blank(raw.part(end + 4, raw.len())) {
        return Err(EXTRA);
    }
    Ok(Some(payload))
}

fn read_gsv(raw: &[u8]) -> Unwrapped<'_> {
    if !raw.starts_with(GSV_MAGIC) {
        return Ok(None);
    }
    let size = match raw.peek32(0x1C) {
        5 => 0x10000,
        6 => 0x20000,
        _ => return Err(BAD_WRAP),
    };
    let end = 0x430 + size;
    if raw.part(0x42C, 0x430) != GSV_FOOTER || raw.len() < end {
        return Err(BAD_WRAP);
    }
    if !is_blank(raw.part(end, raw.len())) {
        return Err(EXTRA);
    }
    Ok(Some(raw.part(0x430, end)))
}

fn unwrap_file(raw: &[u8]) -> std::result::Result<(Option<Wrapper>, &[u8]), &'static str> {
    if raw.starts_with(NOCASH_MAGIC) {
        return Err(NOCASH);
    }
    let readers: [(Wrapper, Reader); 4] = [
        (Wrapper::DeSmuMe, read_dsv),
        (Wrapper::ActionReplay, read_duc),
        (Wrapper::SharkPort, read_sps),
        (Wrapper::GameSharkSp, read_gsv),
    ];
    for (wrapper, read) in readers {
        if let Some(body) = read(raw)? {
            return Ok((Some(wrapper), body));
        }
    }
    Ok((None, raw))
}

fn structure_errors(rep: &Report) -> Vec<String> {
    rep.structure
        .iter()
        .filter(|issue| issue.level == Level::Error)
        .map(|issue| issue.text.clone())
        .collect()
}

type Diagnose<'a> = &'a dyn Fn(&[u8]) -> Report;

fn trimmed(raw: &[u8], diagnose: Diagnose<'_>, found: &mut Vec<Analysis>) {
    let len = raw.len();
    let mut groups = vec![
        vec![gen2::SIZE, gen2::SIZE + 48, gen2::SIZE + 44],
        vec![0x20000, 0x20010],
        vec![NDS_SIZE],
    ];
    groups.extend(ctr::SIZES.map(|size| vec![size]));
    let mut extra = false;
    for group in groups {
        let base = group.first().copied().unwrap_or(0);
        if len <= base {
            continue;
        }
        let rep = diagnose(raw.part(0, base));
        if rep.family.is_none() || is_unusable(rep.state) {
            continue;
        }
        let kept = group.into_iter().find(|size| {
            let clock = raw.part(base, *size);
            len > *size
                && is_blank(raw.part(*size, len))
                && (base != gen2::SIZE || clock.is_empty() || clock_ok(clock))
        });
        match kept {
            Some(size) => found.push(Analysis::convertible(
                TOO_LONG,
                raw.part(0, size).to_vec(),
                state_notes(rep.state),
            )),
            None => extra = true,
        }
    }
    if extra {
        found.push(Analysis::unknown(EXTRA));
    }
}

fn gen2_end(family: Option<Family>) -> usize {
    let sum = gen2::layout(family.unwrap_or(Family::C)).backup_sum;
    (0x6000 + 7 * 0x450).max(sum + 2)
}

fn missing(rep: &Report, len: usize) -> Vec<String> {
    match (rep.gen, rep.family) {
        (Some(2), _) => {
            let cut: Vec<String> = (0..14)
                .filter(|b| {
                    let bank = if *b < 7 { 2 } else { 3 };
                    bank * 0x2000 + b % 7 * 0x450 + gen2::BOX_BYTES > len
                })
                .map(|b| (b + 1).to_string())
                .collect();
            vec![if cut.is_empty() {
                "Copie de secours interne coupée.".into()
            } else {
                format!("Boîtes du PC coupées : {}.", cut.join(", "))
            }]
        }
        (Some(5), Some(family)) => {
            let mut blocks = gen5::data_blocks(family);
            blocks.push(gen5::table_block(family));
            let cut = blocks.iter().filter(|block| block.check + 2 > len).count();
            if cut == 0 {
                structure_errors(rep)
            } else {
                vec![format!(
                    "{cut} blocs de données coupés sur {}.",
                    blocks.len()
                )]
            }
        }
        _ => structure_errors(rep),
    }
}

fn fill_notes(rep: &Report, len: usize) -> Vec<&'static str> {
    let mut notes = Vec::new();
    if rep.state == State::Backup {
        notes.push(NOTE_OLDER);
    }
    let (Some(gen @ 3..=5), Some(family)) = (rep.gen, rep.family) else {
        return notes;
    };
    let (start, size) = gen4::block_span(family, Block::Storage);
    let (needed, note) = match gen {
        3 => (0x1C000, NOTE_NEWER),
        4 => (gen4::COPY + start + size, NOTE_NEWER),
        _ => (2 * gen5::backup_at(family), NOTE_BACKUP),
    };
    if len < needed {
        notes.push(note);
    }
    notes.push(NOTE_EXTRAS);
    notes
}

fn filled(raw: &[u8], diagnose: Diagnose<'_>, found: &mut Vec<Analysis>) {
    let len = raw.len();
    for size in FILL_SIZES.into_iter().filter(|size| len < *size) {
        let mut out = raw.to_vec();
        out.resize(size, 0xFF);
        let rep = diagnose(&out);
        if rep.gen.is_none() || is_unusable(rep.state) {
            continue;
        }
        let cut = rep.gen == Some(2) && len < gen2_end(rep.family);
        found.push(if cut || rep.has_structure_error() {
            Analysis::lost(missing(&rep, len))
        } else if is_good(rep.state) {
            Analysis::convertible(TOO_SHORT, out, fill_notes(&rep, len))
        } else {
            Analysis::unknown(MON_ISSUES)
        });
    }
}

fn expected_size(key: Option<&str>) -> usize {
    match key_family(key) {
        Some((2, _)) => gen2::SIZE,
        Some((3, _)) => 0x20000,
        Some((4 | 5, _)) => NDS_SIZE,
        Some((_, family)) => ctr::family_size(family).unwrap_or(0),
        None => 0,
    }
}

fn is_normal_size(len: usize) -> bool {
    (gen2::SIZE..=gen2::SIZE + 0x40).contains(&len)
        || matches!(len, 0x20000 | 0x20010 | NDS_SIZE)
        || ctr::SIZES.contains(&len)
}

fn plain(raw: &[u8], diagnose: Diagnose<'_>, expected: usize) -> Analysis {
    if raw.is_empty() {
        return Analysis::unknown(EMPTY);
    }
    let rep = is_normal_size(raw.len()).then(|| diagnose(raw));
    let normal = rep.filter(|_| raw.len() >= expected);
    if let Some(rep) = &normal {
        let known = rep.family.is_some()
            || matches!(rep.state, State::Repairable | State::Lost)
            || is_blank(raw);
        let refused = rep.state == State::Unsupported
            && !rep
                .structure
                .last()
                .is_some_and(|issue| issue.text.contains("DS non reconnue"));
        if known || refused {
            return Analysis::told(Verdict::Normal, NORMAL);
        }
    }
    if is_blank(raw) {
        return Analysis::unknown(UNKNOWN);
    }
    let mut found = Vec::new();
    trimmed(raw, diagnose, &mut found);
    filled(raw, diagnose, &mut found);
    for status in [Verdict::Convertible, Verdict::Lost, Verdict::Unknown] {
        let mut hits = found.iter().filter(|hit| hit.status == status);
        match (hits.next(), hits.next()) {
            (Some(only), None) => return only.clone(),
            (Some(_), Some(_)) => return Analysis::unknown(AMBIGUOUS),
            _ => {}
        }
    }
    if normal.is_some() {
        Analysis::told(Verdict::Normal, NORMAL_UNKNOWN)
    } else {
        Analysis::unknown(UNKNOWN)
    }
}

pub fn analyse(raw: &[u8], context: &Context) -> Analysis {
    let expected = expected_size(context.key);
    let mismatch = Cell::new(false);
    let diagnose = |data: &[u8]| {
        let rep = diagnose_bytes(data, context);
        let other = rep.state == State::Unsupported
            && rep.structure.iter().any(|issue| issue.text == ROM_MISMATCH);
        if other && diagnose_bytes(data, &Context::default()).family.is_some() {
            mismatch.set(true);
        }
        rep
    };
    let (wrapper, body) = match unwrap_file(raw) {
        Ok(found) => found,
        Err(reason) => return Analysis::unknown(reason),
    };
    let mut res = plain(body, &diagnose, expected);
    if let Some(wrapper) = wrapper {
        if res.status == Verdict::Normal {
            let rep = diagnose(body);
            if rep.family.is_some() && !is_unusable(rep.state) {
                let notes = state_notes(rep.state);
                return Analysis::convertible(wrapper.message(), body.to_vec(), notes);
            }
            res = Analysis::unknown(UNKNOWN);
        } else if let (Verdict::Convertible, Some(out)) = (res.status, &res.out) {
            let note = if out.len() < body.len() {
                TOO_LONG
            } else {
                TOO_SHORT
            };
            res.message = wrapper.message();
            res.notes.insert(0, note);
        }
    }
    let mismatch = mismatch.get();
    if mismatch && res.status == Verdict::Unknown {
        return Analysis::unknown(ROM_MISMATCH);
    }
    let unknown = res.message == UNKNOWN || res.message == NORMAL_UNKNOWN;
    if unknown && body.len() < expected && !mismatch && !is_blank(body) {
        return Analysis::lost(vec![format!(
            "Taille du fichier : {} Ko, au lieu de {} Ko.",
            body.len() / 1024,
            expected / 1024
        )]);
    }
    res
}

pub(crate) fn read_limited(path: &Path, max: usize, reason: &str) -> Result<Vec<u8>> {
    let mut raw = Vec::new();
    File::open(path)?
        .take(max as u64 + 1)
        .read_to_end(&mut raw)?;
    if raw.len() > max {
        return Err(Error::value(reason));
    }
    Ok(raw)
}

fn read(path: &Path) -> Result<Vec<u8>> {
    read_limited(path, MAX_SIZE, TOO_BIG)
}

#[derive(Debug, Clone)]
pub struct Checked {
    pub analysis: Analysis,
    pub size: usize,
    pub sha256: String,
}

impl Checked {
    pub fn to_json(&self) -> Value {
        let mut out = self.analysis.to_json();
        if let Some(out) = out.as_object_mut() {
            let new_size = self.analysis.out.as_ref().map(Vec::len);
            out.insert("size".into(), json!(self.size));
            out.insert("newSize".into(), json!(new_size));
            out.insert("sha256".into(), json!(self.sha256));
        }
        out
    }
}

pub fn check_file(path: &Path, context: &Context) -> Result<Checked> {
    let raw = read(path)?;
    Ok(Checked {
        analysis: analyse(&raw, context),
        size: raw.len(),
        sha256: sha256(&raw),
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Converted {
    pub path: PathBuf,
    pub size: usize,
    pub sha256: String,
}

impl Converted {
    pub fn to_json(&self) -> Value {
        json!({
            "path": self.path.to_string_lossy(),
            "size": self.size,
            "sha256": self.sha256,
        })
    }
}

pub fn convert_file(
    path: &Path,
    expected: &str,
    context: &Context,
    now: Option<i64>,
) -> Result<Converted> {
    let changed = || {
        Error::value(
            "Le fichier a changé entre-temps : aucune copie n'a été créée, vérifie de nouveau sa \
             taille.",
        )
    };
    let raw = read(path)?;
    if sha256(&raw) != expected {
        return Err(changed());
    }
    let res = analyse(&raw, context);
    let out = match res.out {
        Some(out) if res.status == Verdict::Convertible => out,
        _ => return Err(Error::value(res.message)),
    };
    let mut prefix = path.with_extension("").into_os_string();
    prefix.push(".converti-");
    let created = create_dated(Path::new(&prefix), ".sav", &out, now)?;
    let verify = || {
        if read(&created)? != out {
            return Err(Error::system(
                "La copie convertie n'a pas pu être vérifiée : elle a été retirée.",
            ));
        }
        if sha256(&read(path)?) != expected {
            return Err(changed());
        }
        Ok(())
    };
    if let Err(error) = verify() {
        fs::remove_file(&created)?;
        return Err(error);
    }
    Ok(Converted {
        size: out.len(),
        sha256: sha256(&out),
        path: created,
    })
}
