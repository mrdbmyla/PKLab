use crate::base::{Base, Labels};
use crate::common::EvoChange;
use crate::error::{refuse, Res, RomError};
use crate::game::Game;
use crate::opts::Opts;
use crate::run::Run;
use indexmap::IndexMap;
use serde_json::{json, Map, Value};
use std::ffi::OsString;
use std::io::Write;
use std::path::{Path, PathBuf};

#[derive(Default)]
pub struct Sections {
    pub evolutions: Vec<EvoChange>,
    pub tms: Option<Labels>,
    pub starters: Option<Vec<(u16, u16)>>,
    pub trainers: Vec<String>,
    pub gifts: Vec<String>,
    pub items: Vec<String>,
    pub statics: Vec<String>,
    pub trades: Vec<String>,
    pub wild: Vec<String>,
    pub ready: Option<Ready>,
}

pub struct Ready {
    pub fiche: Map<String, Value>,
    pub parts: Vec<(&'static str, Vec<String>)>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Summary {
    pub seed: i128,
    pub game: String,
    pub changes: Vec<String>,
    pub starters: Option<Vec<String>>,
}

pub struct Output {
    pub rom: Vec<u8>,
    pub fiche: Option<Map<String, Value>>,
    pub report: String,
    pub summary: Summary,
    pub label: &'static str,
}

pub fn evolution_text(base: &Base, method: u16, param: u16) -> Option<String> {
    let item = || base.item(param);
    let known = |m: u16| match base.move_name(m) {
        Some(name) => name.to_string(),
        None => format!("attaque {m}"),
    };
    Some(match method {
        1 => "Bonheur élevé + gain de niveau".into(),
        2 => "Bonheur élevé + gain de niveau, le jour".into(),
        3 => "Bonheur élevé + gain de niveau, la nuit".into(),
        4 | 14 => format!("Nv. {param}"),
        5 => "Échange".into(),
        6 => format!("Échange en tenant {}", item()),
        7 => "Échange contre Carabing / Escargaume".into(),
        8 => item(),
        9 => format!("Nv. {param}, Attaque > Défense"),
        10 => format!("Nv. {param}, Attaque = Défense"),
        11 => format!("Nv. {param}, Attaque < Défense"),
        12 | 13 => format!("Nv. {param}, selon la personnalité (aléatoire)"),
        15 => "Apparaît quand Ningale évolue (Nv. 20) s'il reste une place dans l'équipe et une Poké Ball".into(),
        16 => "Beauté au maximum + gain de niveau".into(),
        17 => format!("{}, mâle", item()),
        18 => format!("{}, femelle", item()),
        19 => format!("Gain de niveau en tenant {}, le jour", item()),
        20 => format!("Gain de niveau en tenant {}, la nuit", item()),
        21 => format!("Gain de niveau en connaissant {}", known(param)),
        22 => format!("Gain de niveau avec {} dans l'équipe", base.species(param)),
        23 => format!("Nv. {param}, mâle"),
        24 => format!("Nv. {param}, femelle"),
        _ => return None,
    })
}

pub fn tm_order(labels: &Labels, tm_count: u32) -> Vec<(&str, u32, u16)> {
    let mut out: Vec<(&str, u32, u16)> = labels
        .iter()
        .filter_map(|(label, m)| {
            let number: u32 = label.get(2..)?.parse().ok()?;
            let bit = number.checked_sub(1)?;
            let machine = label.starts_with("CT");
            Some((
                label.as_str(),
                if machine { bit } else { tm_count + bit },
                *m,
            ))
        })
        .collect();
    out.sort_by_key(|(label, ..)| (label.starts_with("CS"), *label));
    out
}

fn fiche_moves(g: &impl Game, base: &Base) -> Res<Map<String, Value>> {
    let mut out = Map::new();
    for m in 1..=g.limits().moves {
        let data = g.move_data(m)?;
        let name = match base.move_name(m) {
            Some(name) => name.to_string(),
            None => format!("#{m}"),
        };
        let power = (data.power > 1).then_some(data.power);
        let acc = (1..=100).contains(&data.acc).then_some(data.acc);
        let row = json!([name, base.type_name(data.kind), power, acc]);
        out.insert(m.to_string(), row);
    }
    Ok(out)
}

fn fiche_abilities(g: &impl Game, base: &Base, s: u16) -> Res<Vec<Value>> {
    let slots = g.abilities(s)?;
    let mut out = Vec::new();
    for (i, a) in slots.iter().enumerate() {
        if *a == 0 || i == 1 && *a == slots[0] {
            continue;
        }
        let name = match base.entry("abilities", a).as_str() {
            Some(name) => name.to_string(),
            None => format!("#{a}"),
        };
        let row = json!([name, i == 2]);
        if !out.contains(&row) {
            out.push(row);
        }
    }
    Ok(out)
}

pub fn fiche(g: &impl Game, base: &Base, sections: &Sections) -> Res<Map<String, Value>> {
    let mut labels = base.labels_last();
    let known = labels.len();
    for (label, m) in sections.tms.iter().flatten() {
        labels.insert(label.clone(), *m);
    }
    labels.truncate(known);
    let machines = tm_order(&labels, g.tm_count());
    let mut changed = IndexMap::<(u16, u16), u16>::new();
    for (s, old, new) in &sections.evolutions {
        changed.insert((*s, *old), *new);
    }
    let (mut species, mut kinds, mut parents) = (Map::new(), Map::new(), Vec::new());
    let last = g.limits().species;
    for s in 1..=last {
        let known = base.entry("species", s);
        let (a, b) = g.types(s)?;
        let st = g.stats(s)?;
        let bits = g.tm_bits(s)?;
        let learned = g.learnset(s)?.into_iter();
        let learned: Vec<Value> = learned.map(|(m, lv)| json!([lv, m])).collect();
        let types = g.type_list(s)?.into_iter();
        let types: Vec<&str> = types.map(|t| base.type_name(t)).collect();
        let tms = machines.iter().filter(|(_, bit, _)| bits >> bit & 1 != 0);
        let tms: Vec<Value> = tms.map(|(label, _, m)| json!([label, m])).collect();
        let stat = |i: usize| st.get(i).copied();
        let mut row = Map::new();
        row.insert("name".into(), base.species(s).into());
        row.insert("types".into(), json!(types));
        row.insert("ab".into(), fiche_abilities(g, base, s)?.into());
        row.insert("lv".into(), learned.into());
        row.insert("tm".into(), tms.into());
        row.insert("st".into(), json!([0, 1, 2, 4, 5, 3].map(stat)));
        let texts = known.get("ev").and_then(Value::as_array);
        let text_of = |target: u16| {
            let rows = texts.into_iter().flatten().rev();
            let mut mine = rows.filter(|r| r.get(0) == Some(&json!(target)));
            mine.next().and_then(|r| r.get(1)?.as_str())
        };
        let mut evolutions = Vec::new();
        for evo in g.evolutions(s)? {
            if evo.method == 0 || !(1..=last).contains(&evo.target) {
                continue;
            }
            let mut same = changed.iter();
            let old = same.find(|((x, _), n)| *x == s && **n == evo.target);
            let old = old.map_or(evo.target, |((_, o), _)| *o);
            let text = evolution_text(base, evo.method, evo.param)
                .filter(|t| !t.is_empty())
                .unwrap_or_else(|| {
                    let other = "Gain de niveau dans un lieu spécial";
                    text_of(old).unwrap_or(other).to_string()
                });
            evolutions.push(json!([evo.target, text]));
            parents.push((evo.target, s));
        }
        if !evolutions.is_empty() {
            row.insert("ev".into(), evolutions.into());
        }
        species.insert(s.to_string(), row.into());
        let second = (a != b).then(|| u16::from(b) + 1);
        kinds.insert(s.to_string(), json!([u16::from(a) + 1, second]));
    }
    for (target, s) in parents {
        if let Some(Value::Object(row)) = species.get_mut(&target.to_string()) {
            row.insert("pre".into(), s.into());
        }
    }
    let mut out = Map::new();
    out.insert("vg".into(), base.get("vg").clone());
    out.insert("gen".into(), 5.into());
    out.insert("moves".into(), fiche_moves(g, base)?.into());
    out.insert("species".into(), species.into());
    out.insert("engineTypes".into(), kinds.into());
    out.insert("randomized".into(), true.into());
    Ok(out)
}

fn file_name(path: &Path) -> String {
    let name = path.file_name().map(|n| n.to_string_lossy());
    name.unwrap_or_default().into_owned()
}

pub fn rom_label(opts: &Opts, run: &Run) -> &'static str {
    if opts.only_hardcore() {
        "Hardcore"
    } else {
        run.res.lang.random_label()
    }
}

pub fn evolution_line(run: &Run, (s, old, new): &EvoChange) -> String {
    let old = if *old == 0 {
        "chaque niveau".to_string()
    } else {
        run.name(*old)
    };
    format!("  {} : {old} -> {}", run.name(*s), run.name(*new))
}

pub fn page(
    run: &Run,
    src: &Path,
    game: &str,
    seed: i128,
    note: &str,
    parts: &[(&str, &Vec<String>)],
) -> String {
    let safe = if run.opts.on("noLegendaries") {
        "oui"
    } else {
        "non"
    };
    let changes: Vec<String> = run.log.iter().map(|x| format!("- {x}")).collect();
    let mut out = format!(
        "Randomizer PKLab\nROM d'origine : {} ({game})\nGraine : {seed}   Sans légendaires : {safe}\n{note}\n{}\n",
        file_name(src),
        changes.join("\n")
    );
    for (title, lines) in parts {
        if !lines.is_empty() {
            out += &format!("\n{title}\n{}\n", lines.join("\n"));
        }
    }
    run.res.lang.lines(&out)
}

pub fn text(run: &Run, sections: &Sections, src: &Path, game: &str, seed: i128) -> String {
    let evolutions = sections.evolutions.iter();
    let evolutions: Vec<String> = evolutions.map(|x| evolution_line(run, x)).collect();
    let ready = sections.ready.iter().flat_map(|r| &r.parts);
    let mut parts = vec![
        ("Évolutions", &evolutions),
        ("Dresseurs importants", &sections.trainers),
        ("Pokémon offerts", &sections.gifts),
        ("Objets au sol", &sections.items),
        ("Pokémon fixes", &sections.statics),
        ("Échanges en jeu", &sections.trades),
        ("Pokémon sauvages", &sections.wild),
    ];
    parts.extend(ready.map(|p| (p.0, &p.1)));
    page(run, src, game, seed, "", &parts)
}

pub fn output(
    g: &impl Game,
    run: Run,
    mut sections: Sections,
    src: &Path,
    game: &str,
    seed: i128,
) -> Res<Output> {
    let report = text(&run, &sections, src, game, seed);
    let fiche = match sections.ready.take() {
        Some(mut ready) => {
            ready.fiche.insert("randomized".into(), true.into());
            Some(ready.fiche)
        }
        None if run.base.present() => Some(fiche(g, run.base, &sections)?),
        None => None,
    };
    let named = |map: &Vec<(u16, u16)>| map.iter().map(|(_, n)| run.name(*n)).collect();
    Ok(Output {
        rom: Vec::new(),
        fiche,
        report,
        label: rom_label(&run.opts, &run),
        summary: Summary {
            seed,
            game: game.to_string(),
            starters: sections.starters.as_ref().map(named),
            changes: run.log,
        },
    })
}

pub fn with_suffix(stem: &Path, suffix: &str) -> PathBuf {
    let mut name = OsString::from(stem.as_os_str());
    name.push(suffix);
    PathBuf::from(name)
}

pub fn available_path(path: &Path) -> PathBuf {
    if !path.exists() {
        return path.to_path_buf();
    }
    let ext = path.extension().map(|e| e.to_string_lossy().into_owned());
    let ext = ext.map_or(String::new(), |e| format!(".{e}"));
    let stem = path.with_extension("");
    (2_u64..)
        .map(|i| with_suffix(&stem, &format!(" ({i}){ext}")))
        .find(|p| !p.exists())
        .unwrap_or_else(|| path.to_path_buf())
}

pub fn side_path(stem: &Path) -> PathBuf {
    let (new, old) = (
        with_suffix(stem, ".pklab.json"),
        with_suffix(stem, ".pwh.json"),
    );
    if !new.is_file() && old.is_file() && std::fs::rename(&old, &new).is_err() {
        return old;
    }
    new
}

pub fn side_threshold(rom_path: &Path) -> i64 {
    let stem = rom_path.with_extension("");
    for side in [with_suffix(&stem, ".shiny.json"), side_path(&stem)] {
        let data = std::fs::read(side).ok();
        let data = data.and_then(|raw| serde_json::from_slice::<Value>(&raw).ok());
        let value = data.as_ref().and_then(|d| d.get("shinyThreshold"));
        let value = value.filter(|v| crate::py::truthy(v));
        if let Some(value) = value.and_then(crate::py::int) {
            return value as i64;
        }
    }
    8
}

pub fn write_file(path: &Path, data: &[u8]) -> Res<()> {
    let name = file_name(path);
    let near = path.with_file_name(format!("{name}.{}.tmp", std::process::id()));
    let write = || {
        let mut file = std::fs::File::create(&near)?;
        file.write_all(data)?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&near, path)
    };
    write().map_err(|error| {
        let _ = std::fs::remove_file(&near);
        RomError::Io(error)
    })
}

pub fn out_path(
    src: &Path,
    wanted: Option<&Path>,
    label: &str,
    seed: i128,
    numbered: bool,
) -> Res<PathBuf> {
    let path = match wanted {
        Some(path) => path.to_path_buf(),
        None => {
            let ext = src.extension().map(|e| e.to_string_lossy().into_owned());
            let ext = ext.map_or(String::new(), |e| format!(".{e}"));
            let tail = format!(" ({label} {seed}){ext}");
            let path = with_suffix(&src.with_extension(""), &tail);
            if numbered {
                available_path(&path)
            } else {
                path
            }
        }
    };
    let same = std::path::absolute(&path)? == std::path::absolute(src)?;
    if same || path.exists() && std::fs::canonicalize(&path)? == std::fs::canonicalize(src)? {
        return refuse("refus d'écraser la ROM d'origine");
    }
    Ok(path)
}

pub fn write_sides(
    path: &Path,
    src: &Path,
    fiche: Option<Map<String, Value>>,
    report: String,
) -> Res<PathBuf> {
    let stem = path.with_extension("");
    if let Some(mut fiche) = fiche {
        let threshold = side_threshold(src);
        if threshold != 8 {
            fiche.insert("shinyThreshold".into(), threshold.into());
        }
        let text = Value::Object(fiche).to_string();
        write_file(&with_suffix(&stem, ".pklab.json"), text.as_bytes())?;
    }
    let place = with_suffix(&stem, ".txt");
    let text = if cfg!(windows) {
        report.replace('\n', "\r\n")
    } else {
        report
    };
    write_file(&place, text.as_bytes())?;
    Ok(place)
}

pub fn save(out: Output, src: &Path, wanted: Option<&Path>) -> Res<(PathBuf, PathBuf, Summary)> {
    let path = out_path(src, wanted, out.label, out.summary.seed, true)?;
    write_file(&path, &out.rom)?;
    let report = write_sides(&path, src, out.fiche, out.report)?;
    Ok((path, report, out.summary))
}
