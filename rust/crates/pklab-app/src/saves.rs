use crate::app::{remember, App};
use crate::library::{self, gba_key, gba_title, gbc_key, nds_title, title_id};
use crate::py::{self, Broken, Outcome};
use crate::trades::PENDING;
use crate::{files, states};
use chrono::Datelike;
use pklab_live::paths::normal_case;
use pklab_rom::report::side_threshold;
use pklab_rom::rom_finder::identify_file;
use pklab_save::bag::wanted_from_json;
use pklab_save::check::check_mon;
use pklab_save::copies::{self, Choice};
use pklab_save::data::{
    base_table, item_pockets_default, level_for_exp, ItemPockets, SpeciesTable,
};
use pklab_save::family::mon_extension;
use pklab_save::file::{open_save, system_random, write_save};
use pklab_save::mon::Decoded;
use pklab_save::pk::is_shiny;
use pklab_save::place::{NewMon, Today};
use pklab_save::{convert, repair, rom, Changes, Context, Error, Save, Where};
use serde_json::{json, Map, Value};
use std::collections::{BTreeSet, HashSet};
use std::path::Path;
use std::sync::Arc;

const MISSING: &str = "Sauvegarde introuvable";
const COMMON: i64 = 8;
const MON_KEYS: [&str; 24] = [
    "species",
    "nickname",
    "level",
    "item",
    "moves",
    "pp",
    "ivs",
    "evs",
    "friendship",
    "nature",
    "shiny",
    "egg",
    "bad",
    "ot",
    "tid",
    "exp",
    "hp",
    "hp_max",
    "ability",
    "ability_slot",
    "dv",
    "hp_dv",
    "pp_ups",
    "stats",
];

type Done = Result<Value, String>;

fn said(error: impl std::fmt::Display) -> String {
    error.to_string()
}

fn refused(error: impl std::fmt::Display) -> Value {
    json!({"ok": false, "error": error.to_string()})
}

fn answer(done: Done) -> Value {
    done.unwrap_or_else(refused)
}

#[derive(Debug, Clone, Default)]
pub struct Source {
    pub path: Option<String>,
    pub game: Option<String>,
    pub title: Option<String>,
}

impl Source {
    fn new(path: String, game: Option<String>, title: Option<String>) -> Self {
        Self {
            path: Some(path),
            game,
            title,
        }
    }

    fn title(&self) -> Option<&str> {
        self.title.as_deref()
    }

    fn threshold(&self, gen: u8) -> i64 {
        match &self.path {
            Some(path) if (3..=5).contains(&gen) => {
                side_threshold(Path::new(path)).clamp(1, 0x10000)
            }
            _ => COMMON,
        }
    }
}

fn azahar_saves(app: &App) -> Vec<(String, String, &'static str)> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for rom in library::scan(app, "azahar") {
        let game = identify_file(Path::new(&rom)).filter(|(engine, _)| *engine == "azahar");
        if let (Some(id), Some((_, game))) = (title_id(&rom), game) {
            let save = py::text(&states::azahar_save(app, id));
            if seen.insert(normal_case(&save)) {
                out.push((save, rom, game));
            }
        }
    }
    out
}

pub fn rom_of(app: &App, save: &str) -> Source {
    if py::base_name(save) == "main" {
        let key = normal_case(save);
        let found = azahar_saves(app)
            .into_iter()
            .find(|(path, _, _)| normal_case(path) == key);
        if let Some((_, rom, game)) = found {
            return Source::new(rom, Some(game.into()), Some(game.into()));
        }
    }
    let stem = py::stem(save);
    let near = |ext: &str| Some(format!("{stem}{ext}")).filter(|path| Path::new(path).is_file());
    if let Some(path) = near(".nds") {
        let key = nds_title(&path);
        return Source::new(path, key.clone(), key);
    }
    if let Some(path) = near(".gba") {
        let title = gba_title(&path);
        let game = title.as_deref().and_then(gba_key).map(str::to_string);
        return Source::new(path, game, title);
    }
    if let Some(path) = library::GBC.iter().find_map(|ext| near(ext)) {
        let key = gbc_key(&path).map(str::to_string);
        return Source::new(path, key.clone(), key);
    }
    Source::default()
}

struct Listed {
    path: String,
    name: String,
    game: Option<String>,
}

fn shown_name(path: &str) -> String {
    let name = py::base_name(path);
    let folder = Path::new(path).parent().and_then(Path::file_name);
    match folder.filter(|_| name == "main") {
        Some(folder) => format!("{}/{name}", folder.to_string_lossy()),
        None => name.to_string(),
    }
}

fn files_known(app: &App) -> Vec<Listed> {
    let mut paths = Vec::new();
    for engine in ["melonds", "mgba"] {
        let roms = library::scan(app, engine);
        paths.extend(roms.iter().map(|rom| format!("{}.sav", py::stem(rom))));
    }
    paths.extend(app.picked().saves.iter().cloned());
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for path in paths {
        if Path::new(&path).is_file() && seen.insert(normal_case(&path)) {
            out.push(Listed {
                name: shown_name(&path),
                game: rom_of(app, &path).game,
                path,
            });
        }
    }
    for (path, _, game) in azahar_saves(app) {
        if Path::new(&path).is_file() && seen.insert(normal_case(&path)) {
            out.push(Listed {
                path: py::absolute(&path),
                name: "Azahar".into(),
                game: Some(game.into()),
            });
        }
    }
    out
}

pub fn list(app: &App) -> Value {
    let row = |save: Listed| json!({"path": save.path, "name": save.name, "game": save.game});
    files_known(app).into_iter().map(row).collect()
}

pub fn allowed(app: &App, path: &str) -> bool {
    let key = normal_case(path);
    files_known(app)
        .iter()
        .any(|save| normal_case(&save.path) == key)
}

fn text_path(app: &App, data: &Value) -> Option<String> {
    let path = match py::given(data, "path") {
        None => "",
        Some(path) => path.as_str()?,
    };
    allowed(app, path).then(|| path.to_string())
}

fn any_path(app: &App, data: &Value) -> Outcome<Option<String>> {
    match py::given(data, "path") {
        Some(Value::String(_)) | None => Ok(text_path(app, data)),
        Some(_) if files_known(app).is_empty() => Ok(None),
        Some(_) => Err(Broken::kind("chemin")),
    }
}

fn table(app: &App, source: &Source, gen: u8) -> Result<Arc<SpeciesTable>, String> {
    Ok(match rom_table(app, source)? {
        Some(table) if !table.is_empty() => table,
        _ => Arc::new(base_table(gen).clone()),
    })
}

fn rom_table(app: &App, source: &Source) -> Result<Option<Arc<SpeciesTable>>, String> {
    let Some(path) = &source.path else {
        return Ok(None);
    };
    let build = || rom::species_table(Path::new(path)).map(Some);
    app.tables.get(path, build, &app.log).map_err(said)
}

fn rom_pockets(app: &App, source: &Source) -> Result<Option<Arc<ItemPockets>>, String> {
    let Some(path) = &source.path else {
        return Ok(None);
    };
    let build = || rom::item_pockets(Path::new(path)).map(Some);
    app.pockets.get(path, build, &app.log).map_err(said)
}

fn pockets(app: &App, source: &Source, save: &Save) -> Result<Arc<ItemPockets>, String> {
    Ok(match rom_pockets(app, source)? {
        Some(pockets) if !pockets.is_empty() => pockets,
        _ => Arc::new(item_pockets_default(save.item_family())),
    })
}

fn names(
    app: &App,
    source: &Source,
) -> Result<Option<Arc<pklab_save::data::SpeciesNames>>, String> {
    let Some(path) = &source.path else {
        return Ok(None);
    };
    let build = || rom::species_names_raw(Path::new(path));
    app.names.get(path, build, &app.log).map_err(said)
}

fn trade_rules(source: &Source, save: &Save) -> pklab_save::Result<pklab_save::data::TradeRules> {
    let path = source.path.as_deref().map(Path::new);
    rom::trade_evolution_rules(path, save.gen(), save.family())
}

fn mon_json(mon: &Decoded, threshold: i64, warnings: Vec<String>) -> Value {
    let all = mon.to_json();
    let mut out = Map::new();
    let level = mon.good().and_then(|good| good.level).map(Value::from);
    for key in MON_KEYS {
        let own = level.as_ref().filter(|_| key == "level");
        if let Some(value) = own.or_else(|| all.get(key)) {
            out.insert(key.into(), value.clone());
        }
    }
    if let Some(good) = mon.good() {
        if threshold != COMMON {
            let shiny = is_shiny(good.tid, good.sid, good.pid, threshold as u32);
            out.insert("shiny".into(), shiny.into());
        }
    }
    out.insert("warnings".into(), warnings.into());
    Value::Object(out)
}

fn backup_info(path: &str) -> Result<Value, String> {
    let copy = py::with(path, ".bak");
    if !copy.is_file() {
        return Ok(json!({"exists": false}));
    }
    let time = std::fs::metadata(copy).and_then(|info| py::modified(&info));
    let date = (time.map_err(said)? * 1000.0) as i64;
    Ok(json!({"exists": true, "date": date}))
}

fn load_known(app: &App, path: &str) -> Done {
    let source = rom_of(app, path);
    let save = open_save(Path::new(path), source.title()).map_err(said)?;
    let gen = save.gen();
    let (mut boxes, box_names) = save.pc();
    let threshold = source.threshold(gen);
    let table = table(app, &source, gen)?;
    for mon in boxes.iter_mut().flatten().flatten() {
        if let Decoded::Good(mon) = mon {
            let stats = mon.species.and_then(|species| table.get(&species));
            if let Some([_, _, _, _, _, _, growth, ..]) = stats {
                mon.level = u8::try_from(level_for_exp(*growth, mon.exp)).ok();
            }
        }
    }
    let pockets = pockets(app, &source, &save)?;
    let mut bag = Vec::new();
    for pocket in save.bag().map_err(said)? {
        let fits = |code: u8| pocket.code.is_none_or(|own| own == code);
        let mut allowed: BTreeSet<u32> = pockets
            .iter()
            .filter(|(_, code)| fits(**code))
            .map(|(item, _)| *item)
            .collect();
        allowed.extend(pocket.items.iter().map(|(item, _)| u32::from(*item)));
        let mut row = pocket.to_json();
        if let Some(row) = row.as_object_mut() {
            row.insert("allowed".into(), json!(allowed));
        }
        bag.push(row);
    }
    let show = |mon: &Option<Decoded>| -> Done {
        let Some(mon) = mon else {
            return Ok(Value::Null);
        };
        let family = save.family();
        let warnings = check_mon(gen, Some(mon), Some(&table), Some(&pockets), family);
        Ok(mon_json(mon, threshold, warnings.map_err(said)?))
    };
    let show_all = |mons: &[Option<Decoded>]| {
        mons.iter()
            .map(show)
            .collect::<Result<Vec<Value>, String>>()
    };
    let evolutions = trade_rules(&source, &save).unwrap_or_else(|error| {
        app.log.ignored(&error);
        Default::default()
    });
    let evolutions: Map<String, Value> = evolutions
        .iter()
        .map(|(species, rules)| (species.to_string(), json!(rules)))
        .collect();
    let stats: Map<String, Value> = table
        .iter()
        .map(|(species, [hp, atk, def, spe, spa, spd, ..])| {
            (species.to_string(), json!([hp, atk, def, spe, spa, spd]))
        })
        .collect();
    let party = show_all(&save.party())?;
    let boxes: Result<Vec<Vec<Value>>, String> = boxes.iter().map(|mons| show_all(mons)).collect();
    Ok(json!({
        "ok": true,
        "gen": gen,
        "game": source.game,
        "family": save.family().as_str(),
        "problems": save.problems,
        "readOnly": save.read_only,
        "bag": bag,
        "dex": save.dex().map_err(said)?.to_json(),
        "ext": mon_extension(gen),
        "baseStats": stats,
        "tradeEvolutions": evolutions,
        "tradeRom": source.path.is_some(),
        "shinyForced": threshold == 0x10000,
        "trainer": save.trainer().map_err(said)?.to_json(),
        "party": party,
        "boxes": boxes?,
        "boxNames": box_names,
        "backup": backup_info(path)?,
    }))
}

pub fn load(app: &App, data: &Value) -> Outcome<Value> {
    Ok(match any_path(app, data)? {
        Some(path) => answer(load_known(app, &path)),
        None => refused(MISSING),
    })
}

fn trade_pending(app: &App, path: &str) -> Outcome<bool> {
    let key = normal_case(&py::real(path));
    let Ok(entries) = std::fs::read_dir(app.paths.file("coop-trades")) else {
        return Ok(false);
    };
    for entry in entries.flatten() {
        let file = entry.path();
        if file
            .extension()
            .is_none_or(|ext| !ext.eq_ignore_ascii_case("json"))
        {
            continue;
        }
        let record = std::fs::read(&file).map_err(|error| Broken(error.to_string()))?;
        let record: Value =
            serde_json::from_slice(&record).map_err(|error| Broken(error.to_string()))?;
        if py::given(&record, "prepared").is_some() {
            let save = py::field(&record, "save").as_str();
            let save = save.ok_or_else(|| Broken::kind("échange"))?;
            if normal_case(save) == key {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

pub fn change(
    app: &App,
    data: &Value,
    action: fn(&App, &Value) -> Outcome<Value>,
) -> Outcome<Value> {
    let path = py::given(data, "path").and_then(Value::as_str);
    let _alone = app.launching();
    if let Some(path) = path {
        let current = app
            .live
            .playing()
            .and_then(|game| states::battery(app, &game.engine, &game.rom));
        let same =
            |other: &Path| normal_case(&py::real(&py::text(other))) == normal_case(&py::real(path));
        if current.is_some_and(|current| same(&current)) {
            return Ok(refused(
                "Quitte la partie avant de modifier cette sauvegarde.",
            ));
        }
        if trade_pending(app, path)? {
            return Ok(refused(PENDING));
        }
    }
    let done = action(app, data)?;
    let changed = done.get("changed").is_none_or(py::truthy);
    if let (Some(path), true, true) = (path, done.get("ok") == Some(&Value::Bool(true)), changed) {
        app.edits.record(path);
    }
    Ok(done)
}

fn quiet<'a>(app: &'a App, refusal: &'static str) -> impl Fn() -> pklab_save::Result<()> + use<'a> {
    move || {
        if app.desktop.emulators_running() {
            Err(Error::value(refusal))
        } else {
            Ok(())
        }
    }
}

fn file_name(path: &Path) -> String {
    py::base_name(&py::text(path)).to_string()
}

pub fn restore(app: &App, data: &Value) -> Outcome<Value> {
    let Some(path) = text_path(app, data) else {
        return Ok(refused(MISSING));
    };
    if !py::with(&path, ".bak").is_file() {
        return Ok(refused("Pas de copie d'origine pour cette sauvegarde"));
    }
    let check = quiet(
        app,
        "Quitte le jeu ou l'émulateur avant de restaurer la sauvegarde.",
    );
    let done = copies::restore_original(Path::new(&path), None, Some(&check));
    Ok(answer(done.map_err(said).map(|kept| {
        json!({"ok": true, "changed": kept.is_some(), "kept": kept.as_deref().map(file_name)})
    })))
}

struct Reading {
    source: Source,
    table: Option<Arc<SpeciesTable>>,
    pockets: Option<Arc<ItemPockets>>,
}

impl Reading {
    fn new(app: &App, path: &str) -> Self {
        let source = rom_of(app, path);
        let (mut table, mut pockets) = (None, None);
        if source.path.is_some() {
            let read = || -> Result<_, String> {
                open_save(Path::new(path), source.title()).map_err(said)?;
                Ok((rom_table(app, &source)?, rom_pockets(app, &source)?))
            };
            match read() {
                Ok(found) => (table, pockets) = found,
                Err(error) => app.log.ignored(&error),
            }
        }
        Self {
            source,
            table,
            pockets,
        }
    }

    fn context(&self) -> Context<'_> {
        Context {
            key: self.source.title(),
            table: self.table.as_deref(),
            pockets: self.pockets.as_deref(),
        }
    }
}

pub fn diagnose(app: &App, data: &Value) -> Outcome<Value> {
    let Some(path) = text_path(app, data) else {
        return Ok(refused(MISSING));
    };
    let reading = Reading::new(app, &path);
    let done = repair::diagnose_file(Path::new(&path), &reading.context()).map_err(said);
    Ok(answer(done.map(|report| {
        let mut shown = report.to_json();
        if reading.table.is_none() && report.gen.is_some() {
            if let Some(rows) = shown.get_mut("structure").and_then(Value::as_array_mut) {
                rows.push(json!({"id": "rom", "level": "info", "text":
                    "ROM introuvable ou illisible : les Pokémon ne sont contrôlés que sur leur structure \
                     (espèces, objets et niveaux non vérifiés contre la ROM)."}));
            }
        }
        json!({"ok": true, "game": reading.source.game, "sha256": report.sha256, "report": shown})
    })))
}

pub fn repair(app: &App, data: &Value) -> Outcome<Value> {
    let Some(path) = text_path(app, data) else {
        return Ok(refused(MISSING));
    };
    let fixes = py::field(data, "fixes").as_array();
    let fixes: Option<Vec<&str>> =
        fixes.and_then(|fixes| fixes.iter().map(Value::as_str).collect());
    let (Some(expected), Some(fixes)) = (py::field(data, "sha256").as_str(), fixes) else {
        return Ok(refused("Requête de réparation invalide"));
    };
    if app.desktop.emulators_running() {
        return Ok(refused(
            "Quitte le jeu ou l'émulateur avant de réparer la sauvegarde.",
        ));
    }
    let reading = Reading::new(app, &path);
    let done = repair::repair_file(Path::new(&path), expected, &fixes, &reading.context(), None);
    Ok(answer(done.map_err(said).map(|done| {
        json!({
            "ok": true,
            "changed": done.changed,
            "backup": done.backup.as_deref().map(file_name),
            "sha256": done.sha256,
            "report": done.report.to_json(),
        })
    })))
}

fn accepted(value: Value) -> Value {
    let mut out = Map::new();
    out.insert("ok".into(), true.into());
    if let Value::Object(value) = value {
        out.extend(value);
    }
    Value::Object(out)
}

pub fn list_copies(app: &App, data: &Value) -> Outcome<Value> {
    let Some(path) = text_path(app, data) else {
        return Ok(refused(MISSING));
    };
    let reading = Reading::new(app, &path);
    let done = copies::list_copies(Path::new(&path), &reading.context()).map_err(said);
    Ok(answer(done.map(|copies| accepted(copies.to_json()))))
}

pub fn restore_copy(app: &App, data: &Value) -> Outcome<Value> {
    let text = |key: &str| {
        py::field(data, key)
            .as_str()
            .filter(|text| !text.is_empty())
    };
    let (Some(path), Some(name), Some(sha256), Some(copy_sha256)) = (
        text("path"),
        text("name"),
        text("sha256"),
        text("copySha256"),
    ) else {
        return Ok(refused("Demande invalide"));
    };
    if !allowed(app, path) {
        return Ok(refused(MISSING));
    }
    let check = quiet(
        app,
        "Quitte le jeu ou l'émulateur avant de revenir à une ancienne copie.",
    );
    if let Err(error) = check() {
        return Ok(refused(error));
    }
    let reading = Reading::new(app, path);
    let choice = Choice {
        name,
        sha256,
        copy_sha256,
    };
    let done = copies::restore_copy(
        Path::new(path),
        &choice,
        &reading.context(),
        None,
        Some(&check),
    );
    Ok(answer(done.map_err(said).map(
        |done| json!({"ok": true, "backup": file_name(&done.backup), "sha256": done.sha256}),
    )))
}

pub fn check_size(app: &App, data: &Value) -> Outcome<Value> {
    let Some(path) = text_path(app, data) else {
        return Ok(refused(MISSING));
    };
    let reading = Reading::new(app, &path);
    let done = convert::check_file(Path::new(&path), &reading.context()).map_err(said);
    Ok(answer(done.map(|found| accepted(found.to_json()))))
}

pub fn convert(app: &App, data: &Value) -> Outcome<Value> {
    let Some(path) = text_path(app, data) else {
        return Ok(refused(MISSING));
    };
    let Some(expected) = py::field(data, "sha256").as_str() else {
        return Ok(refused("Demande invalide"));
    };
    let reading = Reading::new(app, &path);
    let done = convert::convert_file(Path::new(&path), expected, &reading.context(), None);
    Ok(answer(done.map_err(said).map(|made| {
        let path = py::text(&made.path);
        remember(&mut app.picked().saves, &path);
        json!({
            "ok": true,
            "path": path,
            "name": py::base_name(&path),
            "folder": py::folder(&path),
            "size": made.size,
        })
    })))
}

fn whole(value: &Value) -> Result<i64, String> {
    let number = py::int(value).and_then(|number| i64::try_from(number).ok());
    number.ok_or_else(|| format!("nombre invalide : {}", py::shown(value)))
}

fn wholes(value: &Value) -> Result<Vec<i64>, String> {
    let rows = value.as_array().ok_or("liste attendue")?;
    rows.iter().map(whole).collect()
}

fn place_of(value: &Value) -> Result<Where, String> {
    let bad = || "Emplacement du Pokémon invalide".to_string();
    let row = value.as_array().ok_or_else(bad)?;
    let number = |at: usize| row.get(at).ok_or_else(bad).and_then(whole);
    let place = match row.first().and_then(Value::as_str) {
        Some("party") => json!(["party", number(1)?]),
        _ => json!(["box", number(1)?, number(2)?]),
    };
    Where::from_json(&place).map_err(said)
}

fn inside(save: &Save, place: Where) -> Result<Where, String> {
    let known = match place {
        Where::Party(slot) => slot < 6,
        Where::Box(number, slot) => {
            let boxes = save.pc().0;
            let slots = boxes.get(number as usize).map_or(0, Vec::len);
            (slot as usize) < slots
        }
    };
    known
        .then_some(place)
        .ok_or_else(|| "Emplacement du Pokémon invalide".into())
}

fn wanted_bag(value: &Value) -> Result<Value, String> {
    let bag = value.as_object().ok_or("contenu du sac invalide")?;
    let mut out = Map::new();
    for (key, items) in bag {
        let items = items.as_array().ok_or("contenu du sac invalide")?;
        let items: Result<Vec<Vec<i64>>, String> = items.iter().map(wholes).collect();
        out.insert(key.clone(), json!(items?));
    }
    Ok(Value::Object(out))
}

fn set_bag(app: &App, source: &Source, save: &mut Save, wanted: &Value) -> Result<(), String> {
    let wanted = wanted_bag(wanted)?;
    let pockets = pockets(app, source, save)?;
    for pocket in save.bag().map_err(said)? {
        let items = wanted.get(pocket.key).and_then(Value::as_array);
        for item in items.into_iter().flatten() {
            let item = item.get(0).and_then(Value::as_i64).unwrap_or(0);
            let code = u32::try_from(item).ok().and_then(|item| pockets.get(&item));
            let had = pocket.items.iter().any(|(own, _)| i64::from(*own) == item);
            if pocket.code.is_some() && code.copied() != pocket.code && !had {
                return Err(format!("objet {item} : pas dans la poche {}", pocket.label));
            }
        }
    }
    let wanted = wanted_from_json(&wanted).map_err(said)?;
    save.set_bag(&wanted).map_err(said)
}

fn plain_change(key: &str, value: &Value) -> Result<Value, String> {
    match key {
        "species" | "item" | "friendship" | "level" | "nature" => Ok(whole(value)?.into()),
        "moves" | "ivs" | "evs" => Ok(wholes(value)?.into()),
        _ => Ok(value.clone()),
    }
}

fn changes_of(edit: &Value) -> Result<Option<Changes>, String> {
    const ALLOWED: [&str; 10] = [
        "species",
        "item",
        "moves",
        "ivs",
        "evs",
        "friendship",
        "level",
        "nature",
        "nickname",
        "shiny",
    ];
    if !edit.is_object() {
        return Err("modification attendue".into());
    }
    let Some(wanted) = py::given(edit, "changes") else {
        return Ok(None);
    };
    let wanted = wanted.as_object().ok_or("modifications attendues")?;
    let kept: Result<Map<String, Value>, String> = wanted
        .iter()
        .filter(|(key, _)| ALLOWED.contains(&key.as_str()))
        .map(|(key, value)| Ok((key.clone(), plain_change(key, value)?)))
        .collect();
    let kept = kept?;
    if kept.is_empty() {
        return Ok(None);
    }
    let changes = Changes::from_json(&Value::Object(kept)).map_err(said)?;
    Ok(Some(changes))
}

fn write_known(app: &App, path: &str, data: &Value) -> Done {
    let source = rom_of(app, path);
    let mut save = open_save(Path::new(path), source.title()).map_err(said)?;
    let gen = save.gen();
    save.shiny_threshold = source.threshold(gen) as u32;
    if let Some(money) = data.get("money").filter(|money| !money.is_null()) {
        save.set_money(whole(money)?).map_err(said)?;
    }
    let table = table(app, &source, gen)?;
    if let Some(bag) = py::given(data, "bag") {
        set_bag(app, &source, &mut save, bag)?;
    }
    if let Some(dex) = py::given(data, "dex") {
        let list = |key: &str| dex.get(key).map_or_else(|| Ok(Vec::new()), wholes);
        save.set_dex(&list("seen")?, &list("caught")?, Some(&table))
            .map_err(said)?;
    }
    let edits = match py::given(data, "edits") {
        None => &[],
        Some(edits) => edits.as_array().ok_or("liste attendue")?.as_slice(),
    };
    let mut evolved = BTreeSet::new();
    let mut known = None;
    for edit in edits {
        let changes = changes_of(edit)?;
        let place = py::given(edit, "where");
        if let Some(trade) = py::given(edit, "tradeEvolution") {
            let place = place.ok_or("Emplacement du Pokémon invalide")?;
            let place = inside(&save, Where::from_json(place).map_err(said)?)?;
            if known.is_none() {
                let rules = trade_rules(&source, &save).map_err(said)?;
                known = Some((rules, names(app, &source)?));
            }
            let trade = wholes(trade)?;
            let [from, to] = trade.as_slice() else {
                return Err("évolution invalide".into());
            };
            let species = |number: &i64| u32::try_from(*number).map_err(said);
            let (from, to) = (species(from)?, species(to)?);
            if let Some((rules, names)) = &known {
                save.trade_evolve(
                    place,
                    (from, to),
                    &changes.unwrap_or_default(),
                    rules,
                    &table,
                    names.as_deref(),
                )
                .map_err(said)?;
            }
            evolved.insert(i64::from(to));
        } else if let (Some(changes), Some(place)) = (changes, place) {
            let place = inside(&save, Where::from_json(place).map_err(said)?)?;
            save.edit_mon(place, &changes, Some(&table)).map_err(said)?;
        }
    }
    if !evolved.is_empty() {
        let dex = save.dex().map_err(said)?;
        let with = |known: &BTreeSet<u32>| -> Vec<i64> {
            let known = known.iter().map(|species| i64::from(*species));
            known.chain(evolved.iter().copied()).collect()
        };
        save.set_dex(&with(&dex.seen), &with(&dex.caught), Some(&table))
            .map_err(said)?;
    }
    write_save(&mut save, Path::new(path)).map_err(said)?;
    Ok(json!({"ok": true}))
}

pub fn write(app: &App, data: &Value) -> Outcome<Value> {
    Ok(match any_path(app, data)? {
        Some(path) => answer(write_known(app, &path, data)),
        None => refused(MISSING),
    })
}

fn export_known(app: &App, path: &str, data: &Value) -> Done {
    let save = open_save(Path::new(path), rom_of(app, path).title()).map_err(said)?;
    let place = inside(&save, place_of(py::field(data, "where"))?)?;
    let Some(raw) = save.export_mon(place).map_err(said)? else {
        return Err("place vide".into());
    };
    let ext = mon_extension(save.gen());
    let name = match py::given(data, "name") {
        None => "pokemon",
        Some(name) => name.as_str().ok_or("nom attendu")?,
    };
    let name: String = name
        .chars()
        .filter(|c| c.is_alphanumeric() || " -_".contains(*c))
        .collect();
    let name = if name.is_empty() {
        "pokemon".to_string()
    } else {
        name
    };
    let folder = app.paths.file("pokemon_exportes");
    std::fs::create_dir_all(&folder).map_err(said)?;
    let mut ask = library::ask(app, "Pokémon", &[ext], Some(folder.clone()));
    ask.name = Some(format!("{name}{ext}"));
    let target = match app.desktop.save_file(ask) {
        Some(target) => target.into(),
        None if app.desktop.has_window() => return Err("annulé".into()),
        None => {
            let mut target = folder.join(format!("{name}{ext}"));
            let mut number = 2;
            while target.exists() {
                target = folder.join(format!("{name} ({number}){ext}"));
                number += 1;
            }
            target
        }
    };
    files::write(&target, &raw).map_err(said)?;
    Ok(json!({"ok": true, "file": py::text(&target)}))
}

pub fn export_mon(app: &App, data: &Value) -> Outcome<Value> {
    Ok(match any_path(app, data)? {
        Some(path) => answer(export_known(app, &path, data)),
        None => refused(MISSING),
    })
}

fn import_known(app: &App, path: &str, data: &Value) -> Done {
    let source = rom_of(app, path);
    let mut save = open_save(Path::new(path), source.title()).map_err(said)?;
    let ext = mon_extension(save.gen());
    let file = match py::given(data, "file") {
        Some(file) => Some(file.as_str().ok_or("chemin attendu")?.to_string()),
        None => {
            let folder = app.paths.file("pokemon_exportes");
            let ask = library::ask(app, "Pokémon", &[ext], Some(folder));
            app.desktop.open_file(ask)
        }
    };
    let file = file.ok_or("annulé")?;
    if !py::ends_with(&file, &[".pk2", ".pk3", ".pk4", ".pk5", ".pk6", ".pk7"]) {
        return Err("choisis un fichier .pk2, .pk3, .pk4, .pk5, .pk6 ou .pk7".into());
    }
    if !py::ends_with(&file, &[ext]) {
        return Err(format!(
            "cette sauvegarde prend les fichiers {ext} (Pokémon de la même génération)"
        ));
    }
    let mut raw = std::fs::read(&file).map_err(said)?;
    raw.truncate(400);
    let table = table(app, &source, save.gen())?;
    let place = inside(&save, place_of(py::field(data, "where"))?)?;
    save.import_mon(place, &raw, Some(&table)).map_err(said)?;
    write_save(&mut save, Path::new(path)).map_err(said)?;
    Ok(json!({"ok": true, "file": file}))
}

pub fn import_mon(app: &App, data: &Value) -> Outcome<Value> {
    Ok(match any_path(app, data)? {
        Some(path) => answer(import_known(app, &path, data)),
        None => refused(MISSING),
    })
}

fn create_known(app: &App, path: &str, data: &Value) -> Done {
    let source = rom_of(app, path);
    let mut save = open_save(Path::new(path), source.title()).map_err(said)?;
    save.shiny_threshold = source.threshold(save.gen()) as u32;
    let or = |key: &str, other: i64| py::given(data, key).map_or(Ok(other), whole);
    let today = chrono::Local::now();
    let wanted = NewMon {
        species: whole(data.get("species").ok_or("'species'")?)?,
        level: or("level", 5)?,
        nature: or("nature", 0)?,
        shiny: py::given(data, "shiny").is_some(),
        moves: py::given(data, "moves").map_or(Ok(Vec::new()), wholes)?,
        ivs: None,
        today: Today {
            year: today.year(),
            month: today.month() as u8,
            day: today.day() as u8,
        },
    };
    let place = inside(&save, place_of(py::field(data, "where"))?)?;
    let table = table(app, &source, save.gen())?;
    let names = names(app, &source)?;
    let mut random = system_random();
    save.create_mon(place, &wanted, Some(&table), names.as_deref(), &mut random)
        .map_err(said)?;
    write_save(&mut save, Path::new(path)).map_err(said)?;
    Ok(json!({"ok": true}))
}

pub fn create_mon(app: &App, data: &Value) -> Outcome<Value> {
    Ok(match any_path(app, data)? {
        Some(path) => answer(create_known(app, &path, data)),
        None => refused(MISSING),
    })
}

fn remove_known(app: &App, path: &str, data: &Value) -> Done {
    let mut save = open_save(Path::new(path), rom_of(app, path).title()).map_err(said)?;
    let place = inside(&save, place_of(py::field(data, "where"))?)?;
    save.remove_mon(place).map_err(said)?;
    write_save(&mut save, Path::new(path)).map_err(said)?;
    Ok(json!({"ok": true}))
}

pub fn remove_mon(app: &App, data: &Value) -> Outcome<Value> {
    Ok(match any_path(app, data)? {
        Some(path) => answer(remove_known(app, &path, data)),
        None => refused(MISSING),
    })
}

pub fn pick(app: &App) -> Value {
    let exts = [".sav", ".dsv", ".duc", ".srm", ".sps", ".gsv"];
    let label = app.say("Sauvegarde (*.sav;*.dsv;*.duc;*.srm;*.sps;*.gsv)");
    let label = label
        .split(" (*")
        .next()
        .unwrap_or("Sauvegarde")
        .to_string();
    let mut ask = library::ask(app, &label, &exts, None);
    ask.kinds.reverse();
    let path = app.desktop.open_file(ask);
    let mut path = path.filter(|path| app.paths.in_test_library(path));
    if let Some(rom) = path
        .as_ref()
        .filter(|path| py::ends_with(path, library::CTR))
    {
        let save = title_id(rom).map(|id| states::azahar_save(app, id));
        let Some(save) = save.filter(|save| save.is_file()) else {
            return refused(app.say(MISSING));
        };
        path = Some(py::absolute(&py::text(&save)));
    }
    if let Some(path) = &path {
        remember(&mut app.picked().saves, path);
    }
    json!({"ok": path.is_some(), "path": path})
}

pub fn reveal(app: &App, data: &Value) -> bool {
    let path = py::field(data, "path").as_str();
    path.is_some_and(|path| allowed(app, path) && app.desktop.reveal(path).unwrap_or(false))
}

pub fn has_save(app: &App, rom: &str) -> bool {
    if py::ends_with(rom, library::CTR) {
        return title_id(rom).is_some_and(|id| states::azahar_save(app, id).is_file());
    }
    let path = py::with(py::stem(rom), ".sav");
    let raw = match std::fs::read(&path) {
        Ok(raw) => raw,
        Err(_) => return path.is_file(),
    };
    if raw.iter().all(|byte| Some(byte) == raw.first()) {
        return false;
    }
    let title = if py::ends_with(rom, library::GBC) {
        gbc_key(rom).map(str::to_string)
    } else if py::ends_with(rom, &[".gba"]) {
        None
    } else {
        nds_title(rom)
    };
    let good = |mon: &Option<Decoded>| mon.as_ref().is_some_and(|mon| !mon.is_bad());
    let read = || -> pklab_save::Result<bool> {
        let save = Save::open(&raw, title.as_deref())?;
        if save.gen() == 2 {
            return Ok(save.party().iter().any(good));
        }
        let count = save.party_count()?;
        let party = save.party();
        Ok((1..=6).contains(&count) && party.iter().take(count as usize).any(good))
    };
    read().unwrap_or(true)
}
