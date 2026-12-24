use crate::bytes::View;
use crate::convert::read_limited;
use crate::diagnose::{diagnose_bytes, is_blank};
use crate::error::{Error, Kind, Result};
use crate::family::{key_family, Family, ROM_MISMATCH};
use crate::file::{local_timestamp, with_suffix};
use crate::gen2;
use crate::gen3::{self, Gen3};
use crate::gen4;
use crate::repair::{replace_if_unchanged, sha256, write_backup};
use crate::report::{Context, Level, Report, State};
use crate::save::{Body, Save};
use regex::{Regex, RegexBuilder};
use serde_json::{json, Map, Value};
use std::ffi::OsStr;
use std::fs::{self, Metadata};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

const MAX_SIZE: usize = 1 << 20;
const STAMP: &str = r"([0-9]{8}-[0-9]{6})(?:-[0-9]+)?";
const GONE: &str =
    "Cette copie n'existe plus ou a changé : affiche de nouveau les anciennes copies.";
const CHANGED: &str = "La sauvegarde a changé entre-temps : rien n'a été modifié, affiche de \
                       nouveau les anciennes copies.";
const OTHER_GAME: &str = "Cette copie vient d'un autre jeu.";
const UNKNOWN_GAME: &str = "Impossible de confirmer que cette copie vient du même jeu.";
const DAMAGED: &str = "Cette copie est abîmée.";
const BLANK: &str = "Cette copie ne contient aucune partie.";
const UNSUPPORTED: &str = "Cette copie n'est pas reconnue.";
const UNREADABLE: &str = "Cette copie est illisible.";
const IDENTICAL: &str = "Cette copie est identique à la sauvegarde actuelle.";
const OLDER: &str = "Le jeu chargera une version plus ancienne contenue dans cette copie.";
const MON_ISSUES: &str = "Des Pokémon de cette copie ont des problèmes à corriger.";
const MAYBE_OTHER: &str =
    "Cette copie vient peut-être d'un autre jeu : Rubis, Saphir et Émeraude se ressemblent.";
const NO_CLOCK: &str = "Cette copie ne contient pas l'horloge : l'heure du jeu peut être à régler.";
const OTHER_TRAINER: &str = "Le dresseur n'est pas le même que dans la sauvegarde actuelle.";

type Check<'a> = Option<&'a dyn Fn() -> Result<()>>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CopyKind {
    Original,
    BeforeRestore,
    Hunt,
    BeforeRepair,
    BeforeReturn,
    Reading,
}

impl CopyKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Original => "origine",
            Self::BeforeRestore => "restauration",
            Self::Hunt => "chasse",
            Self::BeforeRepair => "reparation",
            Self::BeforeReturn => "retour",
            Self::Reading => "lecture",
        }
    }

    fn is_dated(self) -> bool {
        matches!(
            self,
            Self::BeforeRestore | Self::BeforeRepair | Self::BeforeReturn
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Copy {
    pub name: String,
    pub path: PathBuf,
    pub kind: CopyKind,
    pub size: u64,
    pub date: i64,
}

fn patterns(path: &Path) -> Result<Vec<(CopyKind, Regex)>> {
    let escaped = |part: Option<&OsStr>| {
        let part = part.unwrap_or_default().to_string_lossy();
        regex::escape(&part)
    };
    let (base, stem) = (escaped(path.file_name()), escaped(path.file_stem()));
    [
        (CopyKind::Original, format!(r"{base}\.bak")),
        (
            CopyKind::BeforeRestore,
            format!(r"{base}\.avant_restauration(?:-{STAMP})?"),
        ),
        (CopyKind::Hunt, format!(r"{base}\.avant_shiny4_garde")),
        (
            CopyKind::BeforeRepair,
            format!(r"{base}\.avant_reparation-{STAMP}"),
        ),
        (
            CopyKind::BeforeReturn,
            format!(r"{base}\.avant_retour-{STAMP}"),
        ),
        (CopyKind::Reading, format!(r"{base}\.([0-9]+)\.bak")),
        (CopyKind::Reading, format!(r"{base}\.[a-z0-9_]{{8}}\.bak")),
        (
            CopyKind::Reading,
            format!(r"{stem}\.ml[0-9]\.sav(?:\.[a-z0-9_]{{8}})?\.bak"),
        ),
    ]
    .into_iter()
    .map(|(kind, pattern)| {
        RegexBuilder::new(&format!(r"\A(?:{pattern})\z"))
            .case_insensitive(cfg!(windows))
            .build()
            .map(|regex| (kind, regex))
            .map_err(|error| Error::system(error.to_string()))
    })
    .collect()
}

fn modified(info: &Metadata) -> i64 {
    let since = info
        .modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .unwrap_or_default();
    ((since.as_secs() as f64 + 1e-9 * f64::from(since.subsec_nanos())) * 1000.0) as i64
}

fn date(kind: CopyKind, stamp: Option<&str>, info: &Metadata) -> i64 {
    stamp
        .and_then(|stamp| {
            if kind.is_dated() {
                local_timestamp(stamp)
            } else {
                stamp
                    .parse()
                    .ok()
                    .filter(|seconds| (1_000_000_000..=0xFFFF_FFFF).contains(seconds))
            }
        })
        .map_or_else(|| modified(info), |seconds| seconds * 1000)
}

pub fn find_copies(path: &Path) -> Result<Vec<Copy>> {
    let path = std::path::absolute(path)?;
    let patterns = patterns(&path)?;
    let mut out = Vec::new();
    for entry in fs::read_dir(path.parent().unwrap_or(&path))? {
        let entry = entry?;
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        let found = patterns
            .iter()
            .find_map(|(kind, regex)| regex.captures(&name).map(|groups| (*kind, groups)));
        let Some((kind, groups)) = found else {
            continue;
        };
        let stamp = groups.get(1).map(|group| group.as_str());
        let Some(info) = entry.metadata().ok().filter(Metadata::is_file) else {
            continue;
        };
        out.push(Copy {
            kind,
            size: info.len(),
            date: date(kind, stamp, &info),
            path: entry.path(),
            name: name.clone(),
        });
    }
    out.sort_by(|a, b| b.date.cmp(&a.date).then_with(|| a.name.cmp(&b.name)));
    Ok(out)
}

fn read(path: &Path) -> Result<Vec<u8>> {
    read_limited(path, MAX_SIZE, UNSUPPORTED)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Player {
    pub name: String,
    pub tid: u16,
    pub sid: u16,
    pub playtime: Option<[u16; 2]>,
}

impl Player {
    pub fn to_json(&self) -> Value {
        json!({
            "name": self.name,
            "tid": self.tid,
            "sid": self.sid,
            "playtime": self.playtime,
        })
    }

    fn same(&self, other: &Self) -> bool {
        (&self.name, self.tid, self.sid) == (&other.name, other.tid, other.sid)
    }
}

fn playtime(save: &Save) -> Option<[u16; 2]> {
    let read = |raw: &[u8], at: usize| Some((raw.le16(at).ok()?, raw.byte(at + 2).ok()?));
    let (hours, minutes) = match &save.body {
        Body::Gen2(save) => {
            let at = save.at(save.layout().time);
            (save.raw.be16(at).ok()?, save.raw.byte(at + 2).ok()?)
        }
        Body::Gen3(save) => read(save.section(0), 0xE)?,
        Body::Gen4(save) => read(
            &save.raw,
            save.general_at + gen4::trainer_at(save.family) + 0x22,
        )?,
        Body::Gen5(save) => read(&save.raw, 0x19424)?,
        Body::Ctr(save) => {
            let index = if save.gen == 6 { 6 } else { 16 };
            read(&save.raw, save.blocks.get(index)?.at)?
        }
    };
    (hours <= 999 && minutes < 60).then_some([hours, u16::from(minutes)])
}

fn player(raw: &[u8], key: Option<&str>) -> Option<Player> {
    let save = Save::open(raw, key).ok()?;
    let trainer = save.trainer().ok()?;
    Some(Player {
        name: trainer.name,
        tid: trainer.tid,
        sid: trainer.sid,
        playtime: playtime(&save),
    })
}

fn problem_count(rep: &Report) -> usize {
    let structure = rep.structure.iter().map(|issue| issue.level);
    let mons = rep
        .mons
        .iter()
        .flat_map(|mon| &mon.issues)
        .map(|note| note.level);
    structure
        .chain(mons)
        .filter(|level| *level != Level::Info)
        .count()
}

type Game = (u8, Family);

fn expected_game(raw: &[u8], context: &Context) -> Option<Game> {
    let rep = diagnose_bytes(raw, context);
    match (rep.gen, rep.family) {
        (Some(gen), Some(family)) if rep.state != State::Unsupported => Some((gen, family)),
        _ => key_family(context.key),
    }
}

fn has_clock(raw: &[u8]) -> bool {
    let tail = raw.part(gen2::SIZE, raw.len());
    !tail.is_empty() && !is_blank(tail)
}

fn gen3_game(raw: &[u8]) -> Option<Family> {
    let (save, _) = Gen3::new(raw.part(0, gen3::SIZE)).ok()?;
    match (save.is_frlg(), save.is_emerald()) {
        (true, _) => None,
        (_, true) => Some(Family::E),
        _ => Some(Family::Rs),
    }
}

fn gen3_verdict(raw: &[u8], current: &[u8], key: Option<&str>) -> Option<&'static str> {
    let key = key.unwrap_or_default();
    let rom = if key.starts_with("POKEMON RUBY") || key.starts_with("POKEMON SAPP") {
        Some(Family::Rs)
    } else {
        key.starts_with("POKEMON EMER").then_some(Family::E)
    };
    let copy = gen3_game(raw)?;
    match (rom, gen3_game(current)) {
        (Some(rom), Some(actual)) if rom != actual => Some(MAYBE_OTHER),
        (rom, actual) => rom
            .or(actual)
            .filter(|game| *game != copy)
            .map(|_| OTHER_GAME),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Assessment {
    pub state: State,
    pub problems: usize,
    pub identical: bool,
    pub refusal: Option<&'static str>,
    pub warnings: Vec<&'static str>,
    pub player: Option<Player>,
}

impl Assessment {
    fn unusable(refusal: &'static str) -> Self {
        Self {
            state: State::Unsupported,
            problems: 0,
            identical: false,
            refusal: Some(refusal),
            warnings: Vec::new(),
            player: None,
        }
    }
}

fn assess(
    raw: &[u8],
    current: &[u8],
    expected: Option<Game>,
    owner: Option<&Player>,
    context: &Context,
) -> Assessment {
    let rep = diagnose_bytes(raw, context);
    let mut warnings = Vec::new();
    let found = rep.gen.zip(rep.family);
    let damaged = rep.has_structure_error();
    let mut refusal = match (rep.state, found, expected) {
        (State::Blank, _, _) => Some(BLANK),
        (State::Unsupported, _, _) => {
            let other = rep.structure.iter().any(|issue| issue.text == ROM_MISMATCH);
            Some(if other { OTHER_GAME } else { UNSUPPORTED })
        }
        (_, None, _) => Some(if damaged { DAMAGED } else { UNSUPPORTED }),
        (_, _, None) => Some(UNKNOWN_GAME),
        (_, Some(found), Some(expected)) if found != expected => Some(OTHER_GAME),
        _ if damaged => Some(DAMAGED),
        (_, Some((3, _)), _) => match gen3_verdict(raw, current, context.key) {
            Some(MAYBE_OTHER) => {
                warnings.push(MAYBE_OTHER);
                None
            }
            verdict => verdict,
        },
        _ => None,
    };
    let shown = matches!(refusal, None | Some(OTHER_GAME | UNKNOWN_GAME));
    let player = shown.then(|| player(raw, context.key)).flatten();
    let identical = raw == current;
    if refusal.is_none() {
        match rep.state {
            State::Backup => warnings.push(OLDER),
            State::Repairable | State::Lost => warnings.push(MON_ISSUES),
            _ => {}
        }
        if rep.gen == Some(2) && has_clock(current) && !has_clock(raw) {
            warnings.push(NO_CLOCK);
        }
        if let (Some(owner), Some(player)) = (owner, &player) {
            if !owner.same(player) {
                warnings.push(OTHER_TRAINER);
            }
        }
        refusal = identical.then_some(IDENTICAL);
    }
    Assessment {
        state: rep.state,
        problems: problem_count(&rep),
        identical,
        refusal,
        warnings,
        player,
    }
}

#[derive(Debug, Clone)]
pub struct Listed {
    pub copy: Copy,
    pub assessment: Assessment,
    pub sha256: Option<String>,
}

impl Listed {
    pub fn to_json(&self) -> Value {
        let (copy, found) = (&self.copy, &self.assessment);
        let mut out = Map::new();
        out.insert("name".into(), json!(copy.name));
        out.insert("kind".into(), json!(copy.kind.as_str()));
        out.insert("size".into(), json!(copy.size));
        out.insert("date".into(), json!(copy.date));
        out.insert("state".into(), json!(found.state.as_str()));
        out.insert("problems".into(), json!(found.problems));
        out.insert("identical".into(), json!(found.identical));
        out.insert("refusal".into(), json!(found.refusal));
        out.insert("warnings".into(), json!(found.warnings));
        out.insert(
            "player".into(),
            json!(found.player.as_ref().map(Player::to_json)),
        );
        out.insert("sha256".into(), json!(self.sha256));
        Value::Object(out)
    }
}

#[derive(Debug, Clone)]
pub struct Copies {
    pub sha256: String,
    pub player: Option<Player>,
    pub copies: Vec<Listed>,
}

impl Copies {
    pub fn to_json(&self) -> Value {
        json!({
            "sha256": self.sha256,
            "player": self.player.as_ref().map(Player::to_json),
            "copies": self.copies.iter().map(Listed::to_json).collect::<Vec<_>>(),
        })
    }
}

pub fn list_copies(path: &Path, context: &Context) -> Result<Copies> {
    let current = read(path)?;
    let expected = expected_game(&current, context);
    let owner = player(&current, context.key);
    let copies = find_copies(path)?
        .into_iter()
        .map(|copy| match read(&copy.path) {
            Ok(raw) => Listed {
                assessment: assess(&raw, &current, expected, owner.as_ref(), context),
                sha256: Some(sha256(&raw)),
                copy,
            },
            Err(error) => Listed {
                assessment: Assessment::unusable(if error.kind == Kind::Value {
                    UNSUPPORTED
                } else {
                    UNREADABLE
                }),
                sha256: None,
                copy,
            },
        })
        .collect();
    Ok(Copies {
        sha256: sha256(&current),
        player: owner,
        copies,
    })
}

fn refuse_link(path: &Path) -> Result<()> {
    if fs::symlink_metadata(path).is_ok_and(|info| info.is_symlink()) {
        return Err(Error::value(
            "Cette sauvegarde est un raccourci vers un autre fichier : rien n'est modifié.",
        ));
    }
    Ok(())
}

struct Swap<'a> {
    tag: &'a str,
    now: Option<i64>,
    check: Check<'a>,
    changed: &'a str,
}

fn swap(path: &Path, current: &[u8], raw: &[u8], plan: &Swap<'_>) -> Result<PathBuf> {
    let backup = write_backup(path, current, plan.now, plan.tag)?;
    if read(&backup)? != current {
        return Err(Error::system(
            "La copie de la sauvegarde actuelle n'a pas pu être vérifiée : rien n'a été modifié.",
        ));
    }
    replace_if_unchanged(path, raw, &sha256(current), plan.check, plan.changed)?;
    if read(path)? != raw {
        return Err(Error::system(
            "La sauvegarde relue est différente : ta partie d'avant est gardée dans la copie \
             créée à côté.",
        ));
    }
    Ok(backup)
}

pub fn restore_original(
    path: &Path,
    now: Option<i64>,
    check: Check<'_>,
) -> Result<Option<PathBuf>> {
    refuse_link(path)?;
    if let Some(check) = check {
        check()?;
    }
    let current = read(path)?;
    let raw = read(&with_suffix(path, ".bak"))?;
    if raw.is_empty() {
        return Err(Error::value(BLANK));
    }
    if raw == current {
        return Ok(None);
    }
    let plan = Swap {
        tag: "avant_restauration",
        now,
        check,
        changed: "La sauvegarde a changé entre-temps : rien n'a été modifié, recommence.",
    };
    swap(path, &current, &raw, &plan).map(Some)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Restored {
    pub backup: PathBuf,
    pub sha256: String,
}

pub struct Choice<'a> {
    pub name: &'a str,
    pub sha256: &'a str,
    pub copy_sha256: &'a str,
}

pub fn restore_copy(
    path: &Path,
    choice: &Choice<'_>,
    context: &Context,
    now: Option<i64>,
    check: Check<'_>,
) -> Result<Restored> {
    refuse_link(path)?;
    let copy = find_copies(path)?
        .into_iter()
        .find(|copy| copy.name == choice.name)
        .ok_or_else(|| Error::value(GONE))?;
    let current = read(path)?;
    if sha256(&current) != choice.sha256 {
        return Err(Error::value(CHANGED));
    }
    let raw = read(&copy.path)?;
    if sha256(&raw) != choice.copy_sha256 {
        return Err(Error::value(GONE));
    }
    let expected = expected_game(&current, context);
    if let Some(refusal) = assess(&raw, &current, expected, None, context).refusal {
        return Err(Error::value(refusal));
    }
    let plan = Swap {
        tag: "avant_retour",
        now,
        check,
        changed: CHANGED,
    };
    Ok(Restored {
        backup: swap(path, &current, &raw, &plan)?,
        sha256: sha256(&raw),
    })
}
