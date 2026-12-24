use super::maps4::{Kind, MapGame};
use super::rom::shown;
use crate::gen3::maps::write_atomic;
use crate::maps::locked;
use regex::Regex;
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

pub type Fetch = Box<dyn Fn(&str) -> Result<Option<Vec<u8>>, String> + Send + Sync>;
type Fields = HashMap<String, String>;

#[derive(Default, Clone)]
pub(super) struct Header {
    pub area: Option<usize>,
    pub matrix: Option<usize>,
    pub wild: Option<[usize; 2]>,
    pub section: Option<String>,
    pub background: String,
    pub interior: bool,
}

pub(super) struct Location {
    pub index: Option<usize>,
    pub interior: bool,
    pub section: String,
}

#[derive(Default)]
struct Memory {
    texts: HashMap<(String, String), Arc<String>>,
    defines: HashMap<(String, String), Arc<HashMap<String, i64>>>,
    lines: HashMap<String, Arc<Vec<String>>>,
    names: HashMap<String, Arc<HashMap<i64, String>>>,
    fields: Option<Arc<HashMap<i64, Fields>>>,
    headers: Option<Arc<Vec<Header>>>,
    lists: HashMap<String, Arc<Vec<Value>>>,
}

pub(super) struct Sources {
    root: PathBuf,
    fetch: Fetch,
    memory: Mutex<Memory>,
}

fn number(text: &str) -> Option<usize> {
    let text = text.trim();
    match text.strip_prefix("0x").or(text.strip_prefix("0X")) {
        Some(digits) => usize::from_str_radix(digits, 16).ok(),
        None => text.parse().ok(),
    }
}

fn first(pattern: &str, text: &str) -> Option<Vec<usize>> {
    let found = Regex::new(pattern).ok()?.captures(text)?;
    let groups = found.iter().skip(1).flatten();
    groups.map(|group| group.as_str().parse().ok()).collect()
}

fn read_header(body: &str) -> Header {
    let one = |pattern: &str| first(pattern, body)?.first().copied();
    let section = Regex::new(r"\b(MAPSEC_\w+)").ok();
    let section = section.and_then(|pattern| pattern.find(body));
    let after = section.map_or("", |found| body.get(found.end()..).unwrap_or_default());
    let mut after = after.split(',').skip(3).map(str::trim);
    let interior = after.next() == Some("4");
    let wild = r"ENCDATA\(NARC_d_enc_data_narc_([0-9]+)_bin,\s*NARC_p_enc_data_narc_([0-9]+)_bin\)";
    Header {
        area: one(r"NARC_area_data_narc_([0-9]+)_bin"),
        matrix: one(r"NARC_map_matrix_narc_([0-9]+)_bin"),
        wild: first(wild, body).and_then(|found| found.try_into().ok()),
        section: section.map(|found| found.as_str().to_string()),
        background: after.next().unwrap_or_default().to_string(),
        interior,
    }
}

pub(super) fn filled<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key)?.as_str()
}

type Bank = (usize, Map<String, Value>);

impl Sources {
    pub fn new(root: PathBuf, fetch: Fetch) -> Self {
        Self {
            root,
            fetch,
            memory: Mutex::default(),
        }
    }

    pub fn folder(&self, repo: &str) -> PathBuf {
        self.root.join(repo)
    }

    pub fn cached(
        &self,
        game: &MapGame,
        remote: &str,
        local: &str,
    ) -> Result<Option<Vec<u8>>, String> {
        let inside = Path::new(local).components();
        let mut inside = inside.map(|part| matches!(part, std::path::Component::Normal(_)));
        if !inside.all(|normal| normal) || local.contains(':') {
            return Err(format!("chemin hors du cache des cartes : {local}"));
        }
        let path = self.folder(game.repo).join(local);
        if path.exists() {
            return fs::read(path).map(Some).map_err(shown);
        }
        let mut absent = path.as_os_str().to_owned();
        absent.push(".none");
        if Path::new(&absent).exists() {
            return Ok(None);
        }
        let (repo, branch) = (game.repo, game.branch);
        let url = format!("https://raw.githubusercontent.com/pret/{repo}/{branch}/{remote}");
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder).map_err(shown)?;
        }
        let found = (self.fetch)(&url)?;
        match &found {
            Some(data) => write_atomic(&path, data).map_err(shown)?,
            None => fs::write(&absent, b"").map_err(shown)?,
        }
        Ok(found)
    }

    fn text(&self, game: &MapGame, remote: &str, local: &str) -> Result<Arc<String>, String> {
        let key = (game.repo.to_string(), local.to_string());
        if let Some(known) = locked(&self.memory).texts.get(&key) {
            return Ok(Arc::clone(known));
        }
        let raw = self.cached(game, remote, local)?.unwrap_or_default();
        let text = Arc::new(String::from_utf8(raw).map_err(shown)?);
        let mut memory = locked(&self.memory);
        memory.texts.insert(key, Arc::clone(&text));
        Ok(text)
    }

    fn lines(&self, game: &MapGame, remote: &str, local: &str) -> Result<Arc<Vec<String>>, String> {
        if let Some(known) = locked(&self.memory).lines.get(local) {
            return Ok(Arc::clone(known));
        }
        let text = self.text(game, remote, local)?;
        let lines = text.lines().map(str::trim);
        let kept =
            |line: &&str| !line.is_empty() && !line.contains('=') && !line.ends_with("_COUNT");
        let lines: Arc<Vec<String>> = Arc::new(lines.filter(kept).map(Into::into).collect());
        let mut memory = locked(&self.memory);
        memory.lines.insert(local.into(), Arc::clone(&lines));
        Ok(lines)
    }

    fn defines(
        &self,
        game: &MapGame,
        file: &str,
        prefix: &str,
    ) -> Result<Arc<HashMap<String, i64>>, String> {
        let key = (game.repo.to_string(), file.to_string());
        if let Some(known) = locked(&self.memory).defines.get(&key) {
            return Ok(Arc::clone(known));
        }
        let text = self.text(game, &format!("include/constants/{file}"), file)?;
        let pattern = format!(r"#define\s+({prefix}\w+)\s+([0-9]+)\b");
        let pattern = Regex::new(&pattern).map_err(shown)?;
        let (mut found, mut names) = (HashMap::new(), HashMap::new());
        for row in pattern.captures_iter(&text) {
            let (_, [name, value]) = row.extract();
            let Ok(value) = value.parse::<i64>() else {
                continue;
            };
            found.insert(name.to_string(), value);
            let short = name.strip_prefix(prefix).unwrap_or(name);
            names.insert(value, short.to_string());
        }
        let found = Arc::new(found);
        let mut memory = locked(&self.memory);
        if file == "maps.h" {
            memory.names.insert(game.repo.into(), Arc::new(names));
        }
        memory.defines.insert(key, Arc::clone(&found));
        Ok(found)
    }

    pub fn platinum_headers(&self, game: &MapGame) -> Result<Arc<Vec<String>>, String> {
        self.lines(game, "generated/map_headers.txt", "map_headers.txt")
    }

    pub fn header(&self, game: &MapGame, zone: usize) -> Result<Option<String>, String> {
        if game.kind == Kind::Pt {
            let headers = self.platinum_headers(game)?;
            let short = |name: &String| name.strip_prefix("MAP_HEADER_").unwrap_or(name).into();
            return Ok(headers.get(zone).map(short));
        }
        self.defines(game, "maps.h", "MAP_")?;
        let memory = locked(&self.memory);
        let names = memory.names.get(game.repo);
        Ok(names.and_then(|names| names.get(&(zone as i64)).cloned()))
    }

    fn diamond(&self, game: &MapGame, zone: usize) -> Result<Header, String> {
        let known = locked(&self.memory).headers.clone();
        let headers = match known {
            Some(known) => known,
            None => {
                let text = self.text(game, "arm9/src/map_header.c", "map_header.c")?;
                let pattern = r"(?m)^\s*\{(.*)\},\s*//\s*(MAP_\w+)\s*$";
                let pattern = Regex::new(pattern).map_err(shown)?;
                let rows = pattern.captures_iter(&text).filter_map(|row| row.get(1));
                let headers = rows.map(|body| read_header(body.as_str())).collect();
                let headers: Arc<Vec<Header>> = Arc::new(headers);
                locked(&self.memory).headers = Some(Arc::clone(&headers));
                headers
            }
        };
        Ok(headers.get(zone).cloned().unwrap_or_default())
    }

    fn johto(&self, game: &MapGame, zone: usize) -> Result<Fields, String> {
        let known = locked(&self.memory).fields.clone();
        let headers = match known {
            Some(known) => known,
            None => {
                let text = self.text(game, "src/data/map_headers.h", "map_headers.h")?;
                let ids = self.defines(game, "maps.h", "MAP_")?;
                let row = r"(?s)\[(MAP_\w+)\]\s*=\s*\{(.*?)\n\s*\},";
                let row = Regex::new(row).map_err(shown)?;
                let field = Regex::new(r"\.(\w+)\s*=\s*([^,\n]+),").map_err(shown)?;
                let mut out = HashMap::new();
                for found in row.captures_iter(&text) {
                    let (_, [name, body]) = found.extract();
                    let Some(id) = ids.get(name) else {
                        continue;
                    };
                    let fields = field.captures_iter(body).map(|found| {
                        let (_, [key, value]) = found.extract();
                        (key.to_string(), value.to_string())
                    });
                    out.insert(*id, fields.collect());
                }
                let headers = Arc::new(out);
                locked(&self.memory).fields = Some(Arc::clone(&headers));
                headers
            }
        };
        Ok(headers.get(&(zone as i64)).cloned().unwrap_or_default())
    }

    fn platinum(&self, game: &MapGame, zone: usize) -> Result<Option<Value>, String> {
        let Some(header) = self.header(game, zone)? else {
            return Ok(None);
        };
        let folder = header.to_lowercase();
        let raw = self.cached(
            game,
            &format!("res/field/maps/{folder}/header.json"),
            &format!("headers/{folder}.json"),
        )?;
        Ok(raw.and_then(|raw| serde_json::from_slice(&raw).ok()))
    }

    fn list(
        &self,
        game: &MapGame,
        remote: &str,
        local: &str,
        pick: impl FnOnce(Value) -> Option<Value>,
    ) -> Result<Arc<Vec<Value>>, String> {
        if let Some(known) = locked(&self.memory).lists.get(local) {
            return Ok(Arc::clone(known));
        }
        let list = match self.cached(game, remote, local)? {
            None => vec![],
            Some(raw) => {
                let value = serde_json::from_slice(&raw).map_err(shown)?;
                match pick(value) {
                    Some(Value::Array(list)) => list,
                    _ => return Err(format!("donnée invalide : {local}")),
                }
            }
        };
        let list = Arc::new(list);
        let mut memory = locked(&self.memory);
        memory.lists.insert(local.into(), Arc::clone(&list));
        Ok(list)
    }

    pub fn location(&self, game: &MapGame, zone: usize) -> Result<Location, String> {
        let (section, interior) = match game.kind {
            Kind::Pt => {
                let header = self.platinum(game, zone)?.unwrap_or_default();
                let remote = "res/text/location_names.json";
                let messages = |mut value: Value| Some(value.get_mut("messages")?.take());
                let ids = self.list(game, remote, "location_names.json", messages)?;
                let name = filled(&header, "locationName");
                let mut ids = ids.iter().map(|message| filled(message, "id"));
                return Ok(Location {
                    index: name.and_then(|name| ids.position(|id| id == Some(name))),
                    interior: filled(&header, "mapType") == Some("MAP_TYPE_INDOORS"),
                    section: name.unwrap_or_default().into(),
                });
            }
            Kind::Dp => {
                let header = self.diamond(game, zone)?;
                (header.section.unwrap_or_default(), header.interior)
            }
            Kind::Hgss => {
                let header = self.johto(game, zone)?;
                let read = |key: &str| header.get(key).map_or("", |value| value.trim());
                let interior = read("mapType") == "MAP_TYPE_INTERIOR";
                (read("mapsec").to_string(), interior)
            }
        };
        let sections = self.defines(game, "map_sections.h", "MAPSEC_")?;
        let index = sections.get(&section).copied();
        Ok(Location {
            index: index.and_then(|index| index.try_into().ok()),
            interior,
            section,
        })
    }

    pub fn is_cave(&self, game: &MapGame, zone: usize) -> Result<Option<bool>, String> {
        let cave = |found: &str| found.contains("CAVE");
        Ok(match game.kind {
            Kind::Pt => {
                let header = self.platinum(game, zone)?.unwrap_or_default();
                filled(&header, "battleBackground").map(cave)
            }
            Kind::Dp => {
                let found = self.diamond(game, zone)?.background;
                (!found.is_empty()).then_some(matches!(found.as_str(), "9" | "10" | "11"))
            }
            Kind::Hgss => {
                let header = self.johto(game, zone)?;
                header.get("battleBg").map(|found| cave(found))
            }
        })
    }

    pub fn area(&self, game: &MapGame, zone: usize) -> Result<Option<usize>, String> {
        Ok(match game.kind {
            Kind::Dp => self.diamond(game, zone)?.area,
            Kind::Hgss => {
                let header = self.johto(game, zone)?;
                header.get("areaDataBank").and_then(|bank| number(bank))
            }
            Kind::Pt => {
                let header = self.platinum(game, zone)?.unwrap_or_default();
                let area = filled(&header, "areaData").and_then(|area| area.rsplit_once('_'));
                area.and_then(|(_, id)| id.parse().ok())
            }
        })
    }

    pub fn matrix(&self, game: &MapGame, zone: usize) -> Result<Option<usize>, String> {
        Ok(match game.kind {
            Kind::Dp => self.diamond(game, zone)?.matrix,
            Kind::Hgss => {
                let header = self.johto(game, zone)?;
                let id = header.get("matrixId").map_or("", String::as_str);
                first(r"map_matrix_([0-9]{4})", id).and_then(|found| found.first().copied())
            }
            Kind::Pt => {
                let header = self.platinum(game, zone)?.unwrap_or_default();
                let Some(group) = header.get("mapGroup") else {
                    return Ok(None);
                };
                let groups = self.list(game, "res/field/maps/groups.json", "groups.json", Some)?;
                groups.iter().rposition(|row| row.get("id") == Some(group))
            }
        })
    }

    pub fn wild(&self, game: &MapGame, zone: usize) -> Result<Option<usize>, String> {
        let [diamond, pearl] = match self.diamond(game, zone)?.wild {
            Some(wild) => wild,
            None => return Ok(None),
        };
        Ok(Some(if game.version == "dia" {
            diamond
        } else {
            pearl
        }))
    }

    pub fn bank(&self, game: &MapGame, zone: usize) -> Result<Option<Bank>, String> {
        let header = self.johto(game, zone)?;
        let bank = header.get("wildEncounterBank").map_or("", String::as_str);
        let Some(bank) = bank.strip_prefix("ENCDATA_").filter(|bank| *bank != "NA") else {
            return Ok(None);
        };
        let remote = "files/fielddata/encountdata/gs_enc_data.json";
        let pick = |mut value: Value| Some(value.get_mut("encounters")?.take());
        let rows = self.list(game, remote, "gs_enc_data.json", pick)?;
        let found = rows
            .iter()
            .rposition(|row| filled(row, "map") == Some(bank));
        let row = found.and_then(|i| Some((i, rows.get(i)?.as_object()?.clone())));
        Ok(row)
    }

    pub fn species(&self, game: &MapGame, name: &str) -> Result<i64, String> {
        if game.kind == Kind::Pt {
            let names = self.lines(game, "generated/species.txt", "species.txt")?;
            let found = names.iter().position(|known| known == name);
            return Ok(found.unwrap_or(0) as i64);
        }
        let ids = self.defines(game, "species.h", "SPECIES_")?;
        Ok(ids.get(name).copied().unwrap_or(0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files(folder: &Path) -> Vec<String> {
        let files = fs::read_dir(folder)
            .unwrap()
            .map(|file| file.unwrap().file_name());
        files.map(|name| name.into_string().unwrap()).collect()
    }

    #[test]
    fn an_interrupted_download_leaves_no_partial_cache_file() {
        let folder = tempfile::tempdir().unwrap();
        let game = MapGame::of("POKEMON D").unwrap();
        let place = folder.path().join(game.repo);
        let target = place.join("groups.json");
        let blocked = target.clone();
        let failing: Fetch = Box::new(move |_| {
            fs::create_dir(&blocked).unwrap();
            Ok(Some(b"whole".to_vec()))
        });
        let sources = Sources::new(folder.path().into(), failing);
        assert!(sources
            .cached(game, "x/groups.json", "groups.json")
            .is_err());
        fs::remove_dir(&target).unwrap();
        assert_eq!(files(&place), Vec::<String>::new());
        let fetch: Fetch = Box::new(|_| Ok(Some(b"whole".to_vec())));
        let sources = Sources::new(folder.path().into(), fetch);
        let found = sources.cached(game, "x/groups.json", "groups.json");
        assert_eq!(found, Ok(Some(b"whole".to_vec())));
        assert_eq!(fs::read(&target).unwrap(), b"whole");
        assert_eq!(files(&place), ["groups.json"]);
    }

    #[test]
    fn a_missing_file_is_remembered() {
        let folder = tempfile::tempdir().unwrap();
        let game = MapGame::of("POKEMON D").unwrap();
        let sources = Sources::new(folder.path().into(), Box::new(|_| Ok(None)));
        assert_eq!(sources.cached(game, "x/a.json", "a.json"), Ok(None));
        assert_eq!(files(&folder.path().join(game.repo)), ["a.json.none"]);
    }

    #[test]
    fn nothing_is_read_or_written_outside_the_cache() {
        let folder = tempfile::tempdir().unwrap();
        let game = MapGame::of("POKEMON D").unwrap();
        let fetch: Fetch = Box::new(|_| Ok(Some(vec![1])));
        let sources = Sources::new(folder.path().join("cache"), fetch);
        for outside in ["../secret", "a/../../../new", "/new", "C:/new", "C:new"] {
            assert!(sources.cached(game, "x", outside).is_err(), "{outside}");
        }
        assert_eq!(files(folder.path()), Vec::<String>::new());
    }
}
