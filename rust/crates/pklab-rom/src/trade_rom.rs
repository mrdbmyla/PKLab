use crate::base::Base;
use crate::common::simplify_evolutions;
use crate::ctr::data::CtrData;
use crate::ctr::disk::Disk;
use crate::ctr::family::Family;
use crate::ctr::garc::GarcFile;
use crate::ctr::save::write_rom;
use crate::ctr::{rename, Azahar, Cart};
use crate::error::{refuse, Res, RomError};
use crate::game::Game;
use crate::opts::Opts;
use crate::report::{evolution_text, side_path, side_threshold, write_file};
use crate::rom_read::{ext, Reader};
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use std::path::Path;

type Targets = BTreeMap<u16, Vec<u16>>;

fn by_trade(method: u16) -> bool {
    matches!(method, 5..=7)
}

fn convert(g: &mut impl Game, total: u16, generation: u8) -> Res<Targets> {
    let mut out = Targets::new();
    for s in 1..=total {
        let evolutions = g.evolutions(s)?.into_iter();
        let traded = evolutions.filter(|e| by_trade(e.method) && e.target != 0);
        let traded: Vec<u16> = traded.map(|e| e.target).collect();
        if !traded.is_empty() {
            out.insert(s, traded);
        }
    }
    if out.is_empty() {
        return refuse("Aucune évolution par échange à modifier dans cette ROM");
    }
    let opts = Opts::new(&json!({"evoImpossible": true}), &[])?;
    simplify_evolutions(g, &opts, total, Some(generation), &mut Vec::new())?;
    Ok(out)
}

fn update(
    g: &impl Game,
    base: &Base,
    fiche: &mut Map<String, Value>,
    changed: &Targets,
) -> Res<()> {
    for (s, targets) in changed {
        let sheet = fiche
            .get_mut("species")
            .and_then(|x| x.get_mut(s.to_string()));
        let Some(sheet) = sheet
            .and_then(Value::as_object_mut)
            .filter(|x| !x.is_empty())
        else {
            continue;
        };
        let mut labels = BTreeMap::<u16, Vec<String>>::new();
        for pair in sheet
            .get("ev")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let target = pair.get(0).and_then(Value::as_u64);
            let target = target.and_then(|t| u16::try_from(t).ok());
            let text = pair.get(1).and_then(Value::as_str);
            if let (Some(target), Some(text)) = (target, text) {
                if !targets.contains(&target) {
                    labels.insert(target, vec![text.to_string()]);
                }
            }
        }
        for evo in g.evolutions(*s)? {
            if !targets.contains(&evo.target) || evo.method == 0 {
                continue;
            }
            if let Some(text) = evolution_text(base, evo.method, evo.param) {
                let known = labels.entry(evo.target).or_default();
                if !known.contains(&text) {
                    known.push(text);
                }
            }
        }
        let rows = labels
            .iter()
            .map(|(t, texts)| json!([t, texts.join(" ou ")]));
        sheet.insert("ev".into(), rows.collect());
    }
    Ok(())
}

fn refuse_existing(path: &Path) -> Res<()> {
    if path.exists() {
        return Err(RomError::Io(std::io::ErrorKind::AlreadyExists.into()));
    }
    Ok(())
}

fn convert_ctr(src: &Path, out: &Path, family: Family, azahar: &Azahar) -> Res<(CtrData, Targets)> {
    let disk = Disk::open(src)?;
    let name = family.evolution()?;
    let moddir = crate::report::with_suffix(src, ".romfsdir");
    if moddir.join(name).is_file() {
        return refuse("Un mod externe remplace la table des évolutions de cette ROM");
    }
    let mut cart = Cart::load(disk)?;
    let mut table = CtrData::open(&cart)?;
    let archive = GarcFile::open(&cart.disk, &cart.fs, name)?;
    let total = table.evolution_count().min(archive.len()).saturating_sub(1) as u16;
    let generation = if family.is_gen6() { 6 } else { 7 };
    let changed = convert(&mut table, total, generation)?;
    let tid = azahar.pick_tid(crate::rom_finder::base_tid(cart.tid))?;
    rename(&mut cart.disk, tid)?;
    for (i, data) in table.evo_changes() {
        let room = archive.room(i);
        if room.is_none_or(|room| data.len() > room) {
            return refuse("Table des évolutions trop grande pour cette ROM");
        }
        archive.patch(&mut cart.disk, i, data)?;
    }
    write_rom(&cart.disk, src, out)?;
    Ok((table, changed))
}

pub fn make_trade_rom(
    src: &Path,
    out: &Path,
    game: &str,
    fiche: Map<String, Value>,
    azahar: &Azahar,
) -> Res<usize> {
    refuse_existing(out)?;
    let side = side_path(&out.with_extension(""));
    refuse_existing(&side)?;
    let base = Base::new(Some(Value::Object(fiche.clone())));
    let mut sheet = Map::new();
    sheet.insert("tradeOnly".into(), true.into());
    sheet.extend(fiche.into_iter().filter(|(k, _)| k != "tradeOnly"));
    let changed = if let Ok(family) = Family::of(game) {
        let (table, changed) = convert_ctr(src, out, family, azahar)?;
        update(&table, &base, &mut sheet, &changed)?;
        changed
    } else {
        let generation = if crate::gen5::rom::paths(game).is_some() {
            5
        } else if crate::gen4::rom::paths(game).is_some() {
            4
        } else if ext(src, &[".gba"]) {
            3
        } else {
            2
        };
        let mut reader = Reader::open(std::fs::read(src)?, generation)?;
        let changed = match &mut reader {
            Reader::Two(g) => {
                let changed = convert(g, 251, 2)?;
                crate::level_cap_gb::fix_checksum(&mut g.rom)?;
                update(g, &base, &mut sheet, &changed)?;
                changed
            }
            Reader::Three(g) => traded(g, 386, 3, &base, &mut sheet)?,
            Reader::Four(g) => traded(g, 493, 4, &base, &mut sheet)?,
            Reader::Five(g) => traded(g, 649, 5, &base, &mut sheet)?,
        };
        write_file(out, reader.rom())?;
        changed
    };
    let threshold = side_threshold(src);
    if threshold != 8 {
        sheet.insert("shinyThreshold".into(), threshold.into());
    }
    write_file(&side, Value::Object(sheet).to_string().as_bytes())?;
    Ok(changed.values().map(Vec::len).sum())
}

fn traded(
    g: &mut impl Game,
    last: u16,
    generation: u8,
    base: &Base,
    sheet: &mut Map<String, Value>,
) -> Res<Targets> {
    let changed = convert(g, last, generation)?;
    update(g, base, sheet, &changed)?;
    Ok(changed)
}
