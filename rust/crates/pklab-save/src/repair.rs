use crate::bytes::{Patch, View};
use crate::changes::Changes;
use crate::check::move_max;
use crate::ctr::Ctr;
use crate::data::SpeciesTable;
use crate::diagnose::{box_count, diagnose_bytes, gen2_list_len, max_pp, real_party_len, repack};
use crate::error::{Error, Result};
use crate::family::Family;
use crate::file::{atomic_write, create_dated, with_suffix, Pending};
use crate::gen2::{self, Gen2};
use crate::gen3::{self, slot_report, Gen3};
use crate::gen4::{self, Gen4};
use crate::gen5::{self, Gen5};
use crate::memecrypto;
use crate::mon::Decoded;
use crate::pk::{decode_pk3, decode_pk45, pk3_pack, pk3_unpack, pk45_pack, pk45_unpack};
use crate::report::{Action, Context, Level, MonFix, Report, State};
use crate::save::{Body, Save, Where};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

const MIXED: &str = "Applique d'abord les corrections de structure seules, puis relance le \
                     diagnostic pour les autres.";
const INTACT: &str = "Réparation annulée : des données censées rester intactes auraient changé.";
const NOT_APPLICABLE: &str = "Correction non applicable à cette sauvegarde.";
const CHANGED: &str = "La sauvegarde a changé pendant la réparation : rien n'a été écrit, relance \
                       le diagnostic.";

type Zones = Vec<(usize, usize)>;
type Check<'a> = Option<&'a dyn Fn() -> Result<()>>;

pub fn sha256(raw: &[u8]) -> String {
    Sha256::digest(raw)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

type Counted = BTreeMap<(String, String), i64>;

fn count_errors(rep: &Report, removed: &BTreeSet<u32>) -> Counted {
    let mut out = Counted::new();
    for issue in &rep.structure {
        if issue.level == Level::Error {
            *out.entry((issue.id.clone(), issue.text.clone()))
                .or_default() += 1;
        }
    }
    for mon in &rep.mons {
        let place = match mon.place {
            Where::Party(slot) if removed.contains(&slot) => continue,
            Where::Party(slot) => Where::Party(slot - removed.range(..slot).count() as u32),
            place => place,
        };
        for note in mon.issues.iter().filter(|note| note.level == Level::Error) {
            *out.entry((format!("{place:?}"), note.text.clone()))
                .or_default() += 1;
        }
    }
    out
}

pub fn has_new_errors(before: &Report, after: &Report, removed: &BTreeSet<u32>) -> bool {
    let known = count_errors(before, removed);
    count_errors(after, &BTreeSet::new())
        .iter()
        .any(|(error, count)| *count > known.get(error).copied().unwrap_or(0))
}

fn open_345(raw: &[u8], gen: u8, family: Family) -> Result<Save> {
    let body = match gen {
        3 => Body::Gen3(Gen3::new(raw.part(0, gen3::SIZE))?.0),
        4 => Body::Gen4(Gen4::new(raw, family)?.0),
        _ => Body::Gen5(Gen5::new(raw, family)?.0),
    };
    Ok(Save::from_body(body))
}

fn gen5_block(family: Family, index: usize) -> Result<gen5::Block> {
    gen5::data_blocks(family)
        .get(index)
        .copied()
        .ok_or_else(|| Error::value(NOT_APPLICABLE))
}

fn zones(raw: &[u8], gen: u8, family: Family, chosen: &[Action]) -> Result<Zones> {
    let individual = chosen.iter().any(|action| action.is_individual());
    let mut out = Zones::new();
    match gen {
        3 => {
            for action in chosen {
                if let Action::Gen3Recalc(slot) = action {
                    let sectors = slot_report(raw, *slot)?.sectors;
                    out.extend(sectors.iter().map(|(at, _)| (at + 0xFF6, at + 0xFF8)));
                }
            }
            if individual {
                let (save, _) = Gen3::new(raw.part(0, gen3::SIZE))?;
                out.extend(
                    save.sections
                        .iter()
                        .enumerate()
                        .filter(|(id, _)| *id == 1 || *id >= 5)
                        .map(|(_, section)| (section.at, section.at + 0x1000)),
                );
            }
        }
        4 => {
            for action in chosen {
                if let Action::Gen4Recalc(block, copy) = action {
                    let (start, size) = gen4::block_span(family, *block);
                    let end = copy * gen4::COPY + start + size;
                    out.push((end - 2, end));
                }
            }
            if individual {
                let (save, _) = Gen4::new(raw, family)?;
                out.extend(gen4::BLOCKS.map(|block| {
                    let at = save.block_at(block);
                    (at, at + gen4::block_span(family, block).1)
                }));
            }
        }
        5 => {
            let table = gen5::table_block(family);
            if chosen.iter().any(|action| !action.is_individual()) {
                out.push((table.at, table.check + 2));
            }
            for action in chosen {
                match action {
                    Action::Gen5Restore(i) => {
                        let block = gen5_block(family, *i)?;
                        out.push((block.at, block.check + 2));
                    }
                    Action::Gen5Checksum(i) | Action::Gen5Recalc(i) => {
                        let block = gen5_block(family, *i)?;
                        out.push((block.check, block.check + 2));
                    }
                    _ => {}
                }
            }
            if individual {
                let backup = gen5::backup_at(family);
                let party = gen5_block(family, 26)?;
                out.extend([
                    (0x400, 0x18400),
                    (party.at, party.check + 2),
                    (table.at, table.check + 2),
                    (backup, 2 * backup),
                ]);
            }
        }
        2 => {
            let save = Gen2::shell(raw.part(0, gen2::SIZE), family);
            let layout = save.layout();
            let check = layout.main.2;
            out.extend(
                layout
                    .blocks
                    .iter()
                    .chain(layout.backup)
                    .map(|(first, last, at)| (*at, at + last - first)),
            );
            out.push((check, check + 2));
            out.push((layout.backup_sum, layout.backup_sum + 2));
            for action in chosen {
                if let Action::Gen2BoxCount(b) = action {
                    let base = save.box_base(*b);
                    out.push((base, base + 1));
                }
            }
        }
        _ => {
            out.push((raw.len().saturating_sub(0x200), raw.len()));
            if gen == 7 {
                let (at, _) =
                    memecrypto::signature_place(raw.len()).ok_or_else(|| Error::key(raw.len()))?;
                out.push((at, at + 0x80));
            }
        }
    }
    Ok(out)
}

fn changed_outside(before: &[u8], after: &[u8], zones: &Zones) -> bool {
    before.len() != after.len()
        || before.iter().zip(after).enumerate().any(|(i, (a, b))| {
            a != b && !zones.iter().any(|(start, end)| (*start..*end).contains(&i))
        })
}

fn removed_party(chosen: &[Action]) -> BTreeSet<u32> {
    chosen
        .iter()
        .filter_map(|action| match action {
            Action::Mon(Where::Party(slot), MonFix::Remove) => Some(*slot),
            _ => None,
        })
        .collect()
}

fn other_mons_intact(
    before: &[u8],
    after: &[u8],
    gen: u8,
    family: Family,
    chosen: &[Action],
) -> Result<bool> {
    let targets: BTreeSet<Where> = chosen
        .iter()
        .filter_map(|action| match action {
            Action::Mon(place, _) => Some(*place),
            _ => None,
        })
        .collect();
    if !(3..=5).contains(&gen) || targets.is_empty() {
        return Ok(true);
    }
    let removed = removed_party(chosen);
    let (old, new) = (
        open_345(before, gen, family)?,
        open_345(after, gen, family)?,
    );
    let party = (0..old.party_count()?.min(6))
        .filter(|slot| !removed.contains(slot))
        .zip(0..)
        .map(|(from, to)| (Where::Party(from), Where::Party(to)));
    let boxes = (0..box_count(gen))
        .flat_map(|b| (0..30).map(move |slot| (Where::Box(b, slot), Where::Box(b, slot))));
    Ok(party
        .chain(boxes)
        .all(|(from, to)| targets.contains(&from) || old.read_mon(from) == new.read_mon(to)))
}

type Apply<'a> = &'a dyn Fn(&[u8], u8, Family, &[Action], Option<&SpeciesTable>) -> Result<Vec<u8>>;

pub fn repair_bytes(raw: &[u8], ids: &[&str], context: &Context) -> Result<(Vec<u8>, Report)> {
    repair_with(raw, ids, context, &apply)
}

fn repair_with(
    raw: &[u8],
    ids: &[&str],
    context: &Context,
    apply: Apply<'_>,
) -> Result<(Vec<u8>, Report)> {
    let before = diagnose_bytes(raw, context);
    if ids.is_empty() {
        return Ok((raw.to_vec(), before));
    }
    if matches!(before.state, State::Blank | State::Unsupported) {
        return Err(Error::value("Rien à réparer dans cette sauvegarde."));
    }
    let offered: BTreeMap<String, Action> = before
        .fixes
        .iter()
        .map(|fix| (fix.action.id(), fix.action))
        .collect();
    let mut chosen = Vec::new();
    let mut unknown = Vec::new();
    for id in ids {
        match offered.get(*id) {
            Some(action) if !chosen.contains(action) => chosen.push(*action),
            None if !unknown.contains(id) => unknown.push(*id),
            _ => {}
        }
    }
    if !unknown.is_empty() {
        return Err(Error::value(format!(
            "Correction inconnue ou plus proposée : {}",
            unknown.join(", ")
        )));
    }
    let individual = chosen
        .iter()
        .filter(|action| action.is_individual())
        .count();
    if individual != 0 && individual != chosen.len() {
        return Err(Error::value(MIXED));
    }
    let (Some(gen), Some(family)) = (before.gen, before.family.or(gen3_unknown(&before))) else {
        return Err(Error::value(NOT_APPLICABLE));
    };
    let out = apply(raw, gen, family, &chosen, context.table)?;
    if changed_outside(raw, &out, &zones(raw, gen, family, &chosen)?)
        || !other_mons_intact(raw, &out, gen, family, &chosen)?
    {
        return Err(Error::value(INTACT));
    }
    let after = diagnose_bytes(&out, context);
    if has_new_errors(&before, &after, &removed_party(&chosen)) {
        return Err(Error::value(
            "Réparation annulée : elle ferait apparaître de nouvelles erreurs.",
        ));
    }
    Ok((out, after))
}

fn gen3_unknown(before: &Report) -> Option<Family> {
    (before.gen == Some(3)).then_some(Family::Rse)
}

fn apply(
    raw: &[u8],
    gen: u8,
    family: Family,
    chosen: &[Action],
    table: Option<&SpeciesTable>,
) -> Result<Vec<u8>> {
    let individual = chosen.iter().any(|action| action.is_individual());
    match gen {
        2 => apply_gen2(raw, family, chosen),
        3..=5 => {
            let mut buf = raw.to_vec();
            match gen {
                3 => recalc_gen3(&mut buf, chosen)?,
                4 => recalc_gen4(&mut buf, family, chosen)?,
                _ => fix_gen5(&mut buf, family, chosen)?,
            }
            if individual {
                let mut save = open_345(&buf, gen, family)?;
                apply_mons(&mut save, chosen, table)?;
                buf = save.to_bytes(raw)?;
            }
            Ok(buf)
        }
        _ if chosen == [Action::CtrRecalc] => Ctr::open(raw, gen, None)?.0.finish(),
        _ => Err(Error::value(NOT_APPLICABLE)),
    }
}

fn apply_gen2(raw: &[u8], family: Family, chosen: &[Action]) -> Result<Vec<u8>> {
    let mut save = Gen2::shell(raw, family);
    for action in chosen {
        let (base, cap) = match action {
            Action::Gen2Restore => {
                save.restore_from_backup();
                continue;
            }
            Action::Gen2PartyCount => (save.party_base(), 6),
            Action::Gen2BoxCount(b) => (save.box_base(*b), gen2::BOX_SLOTS),
            _ => continue,
        };
        let count = gen2_list_len(&save.raw, base, cap);
        save.raw.set(base, count as u8)?;
    }
    save.finish()
}

fn recalc_gen3(buf: &mut [u8], chosen: &[Action]) -> Result<()> {
    for action in chosen {
        if let Action::Gen3Recalc(slot) = action {
            for (at, id) in slot_report(buf, *slot)?.sectors {
                let sum = gen3::checksum(buf.part(at, at + gen3::section_size(id)));
                buf.put16(at + 0xFF6, sum)?;
            }
        }
    }
    Ok(())
}

fn recalc_gen4(buf: &mut [u8], family: Family, chosen: &[Action]) -> Result<()> {
    for action in chosen {
        if let Action::Gen4Recalc(block, copy) = action {
            let at = copy * gen4::COPY + gen4::block_span(family, *block).0;
            gen4::fix_block(buf, family, *block, at)?;
        }
    }
    Ok(())
}

fn fix_gen5(buf: &mut [u8], family: Family, chosen: &[Action]) -> Result<()> {
    if chosen.iter().all(|action| action.is_individual()) {
        return Ok(());
    }
    let backup = gen5::backup_at(family);
    for action in chosen {
        let index = match action {
            Action::Gen5Restore(i) | Action::Gen5Checksum(i) | Action::Gen5Recalc(i) => *i,
            _ => continue,
        };
        let block = gen5_block(family, index)?;
        if matches!(action, Action::Gen5Restore(_)) {
            let saved = buf
                .part(backup + block.at, backup + block.check + 2)
                .to_vec();
            buf.store(block.at, &saved)?;
        } else {
            let sum = gen5::block_sum(buf, 0, &block);
            if matches!(action, Action::Gen5Checksum(_)) && buf.le16(block.mirror)? != sum {
                return Err(Error::value(NOT_APPLICABLE));
            }
            buf.put16(block.check, sum)?;
        }
        let sum = buf.le16(block.check)?;
        buf.put16(block.mirror, sum)?;
    }
    for block in gen5::data_blocks(family) {
        if gen5::block_ok(buf, 0, &block)? {
            let sum = buf.le16(block.check)?;
            buf.put16(block.mirror, sum)?;
        }
    }
    let table = gen5::table_block(family);
    let sum = gen5::block_sum(buf, 0, &table);
    buf.put16(table.check, sum)
}

fn apply_mons(save: &mut Save, chosen: &[Action], table: Option<&SpeciesTable>) -> Result<()> {
    if chosen.contains(&Action::PartyCount) {
        let keep = real_party_len(save);
        save.set_party_count(keep)?;
        match &mut save.body {
            Body::Gen3(save) => save.fix(1)?,
            Body::Gen4(save) => save.fix(gen4::Block::General)?,
            Body::Gen5(save) => save.fix(gen5::PARTY_BLOCK)?,
            Body::Gen2(_) | Body::Ctr(_) => {}
        }
    }
    let mut removed = Vec::new();
    for action in chosen {
        match action {
            Action::Mon(place, MonFix::Remove) => removed.push(*place),
            Action::Mon(place, fix) => apply_mon(save, *place, *fix, table)?,
            _ => {}
        }
    }
    removed.sort();
    for place in removed.into_iter().rev() {
        save.remove_mon(place)?;
    }
    Ok(())
}

fn apply_mon(
    save: &mut Save,
    place: Where,
    fix: MonFix,
    table: Option<&SpeciesTable>,
) -> Result<()> {
    let gen = save.gen();
    let mut raw = save.read_mon(place);
    if fix == MonFix::Checksum {
        return save.write_mon(place, &repack(gen, &raw)?);
    }
    let decoded = if gen == 3 {
        decode_pk3(&raw)
    } else {
        decode_pk45(&raw, gen)
    };
    let Some(Decoded::Good(mon)) = decoded else {
        return Err(Error::value(NOT_APPLICABLE));
    };
    let changes = match fix {
        MonFix::Moves => {
            let mut moves: Vec<i64> = mon
                .moves
                .iter()
                .filter(|mv| **mv != 0 && **mv <= move_max(gen, save.family()))
                .map(|mv| i64::from(*mv))
                .collect();
            moves.resize(4, 0);
            Changes {
                moves: Some(moves),
                ..Changes::default()
            }
        }
        MonFix::Item => Changes {
            item: Some(0),
            ..Changes::default()
        },
        MonFix::Exp => Changes {
            level: Some(100),
            ..Changes::default()
        },
        MonFix::Level => {
            if gen == 3 {
                raw.set(0x54, 0)?;
            } else {
                let mut pk = pk45_unpack(&raw)?;
                pk.tail.set(4, 0)?;
                raw = pk45_pack(&pk)?;
            }
            save.write_mon(place, &raw)?;
            Changes::recalculated()
        }
        MonFix::Pp => {
            let mut pk = if gen == 3 {
                pk3_unpack(&raw)?
            } else {
                pk45_unpack(&raw)?
            };
            let [_, attacks, _, _] = &mut pk.parts;
            for slot in 0..4 {
                if let Some(max) = max_pp(gen, &mon, slot) {
                    let shown = attacks.byte(8 + slot)?;
                    attacks.set(8 + slot, u32::from(shown).min(max) as u8)?;
                }
            }
            let raw = if gen == 3 {
                pk3_pack(&pk)?
            } else {
                pk45_pack(&pk)?
            };
            return save.write_mon(place, &raw);
        }
        MonFix::Remove | MonFix::Checksum => return Ok(()),
    };
    save.edit_mon(place, &changes, table)
}

pub fn diagnose_file(path: &Path, context: &Context) -> Result<Report> {
    let raw = fs::read(path)?;
    let mut rep = diagnose_bytes(&raw, context);
    rep.sha256 = Some(sha256(&raw));
    Ok(rep)
}

pub(crate) fn write_backup(
    path: &Path,
    raw: &[u8],
    now: Option<i64>,
    tag: &str,
) -> Result<PathBuf> {
    create_dated(&with_suffix(path, &format!(".{tag}-")), "", raw, now)
}

pub(crate) fn replace_if_unchanged(
    path: &Path,
    out: &[u8],
    expected: &str,
    check: Check<'_>,
    changed: &str,
) -> Result<()> {
    let pending = Pending::write(path, out)?;
    if let Some(check) = check {
        check()?;
    }
    if sha256(&fs::read(path)?) != expected {
        return Err(Error::value(changed));
    }
    Ok(pending.replace(path)?)
}

#[derive(Debug, Clone)]
pub struct Repaired {
    pub changed: bool,
    pub backup: Option<PathBuf>,
    pub sha256: String,
    pub report: Report,
}

impl Repaired {
    pub fn to_json(&self) -> Value {
        json!({
            "changed": self.changed,
            "backup": self.backup.as_ref().map(|path| path.to_string_lossy()),
            "sha256": self.sha256,
            "report": self.report.to_json(),
        })
    }
}

pub fn repair_file(
    path: &Path,
    expected: &str,
    ids: &[&str],
    context: &Context,
    now: Option<i64>,
) -> Result<Repaired> {
    let raw = fs::read(path)?;
    if sha256(&raw) != expected {
        return Err(Error::value(
            "La sauvegarde a changé depuis le diagnostic : relance le diagnostic.",
        ));
    }
    if ids.is_empty() {
        return Err(Error::value("Aucune correction choisie."));
    }
    let (out, after) = repair_bytes(&raw, ids, context)?;
    if out == raw {
        return Ok(Repaired {
            changed: false,
            backup: None,
            sha256: expected.to_string(),
            report: after,
        });
    }
    let backup = write_backup(path, &raw, now, "avant_reparation")?;
    let original = with_suffix(path, ".bak");
    if !original.exists() {
        atomic_write(&original, &raw)?;
    }
    replace_if_unchanged(path, &out, expected, None, CHANGED)?;
    let written = fs::read(path)?;
    if written != out {
        return Err(Error::system(
            "Relecture de la sauvegarde réparée différente : copie d'avant réparation conservée.",
        ));
    }
    let mut report = diagnose_bytes(&written, context);
    let sha256 = sha256(&written);
    report.sha256 = Some(sha256.clone());
    Ok(Repaired {
        changed: true,
        backup: Some(backup),
        sha256,
        report,
    })
}

#[cfg(test)]
#[path = "repair_tests.rs"]
mod tests;
