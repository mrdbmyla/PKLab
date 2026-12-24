use pklab_live::paths::normal_case;
use serde_json::Value;
use std::fs::Metadata;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub use pklab_rom::py::{int, truthy};

#[derive(Debug)]
pub struct Broken(pub String);

impl Broken {
    pub fn kind(expected: &str) -> Self {
        Self(format!("valeur inattendue, {expected} attendu"))
    }
}

pub type Outcome<T> = Result<T, Broken>;

fn separator(c: char) -> bool {
    c == '/' || cfg!(windows) && c == '\\'
}

fn name_start(path: &str) -> usize {
    let drive = if cfg!(windows) && path.as_bytes().get(1) == Some(&b':') {
        2
    } else {
        0
    };
    path.rfind(separator).map_or(0, |at| at + 1).max(drive)
}

pub fn base_name(path: &str) -> &str {
    path.get(name_start(path)..).unwrap_or(path)
}

pub fn folder(path: &str) -> &str {
    let head = path.get(..name_start(path)).unwrap_or("");
    let short = head.trim_end_matches(separator);
    if short.is_empty() || short.ends_with(':') {
        head
    } else {
        short
    }
}

pub fn split_ext(path: &str) -> (&str, &str) {
    let start = name_start(path);
    let name = path.get(start..).unwrap_or("");
    let lead = name.len() - name.trim_start_matches('.').len();
    let dot = name
        .rfind('.')
        .filter(|dot| *dot >= lead && lead < name.len());
    path.split_at(dot.map_or(path.len(), |dot| start + dot))
}

pub fn stem(path: &str) -> &str {
    split_ext(path).0
}

pub fn ends_with(path: &str, endings: &[&str]) -> bool {
    let low = path.to_lowercase();
    endings.iter().any(|end| low.ends_with(end))
}

pub fn absolute(path: &str) -> String {
    let full = if path.is_empty() {
        std::env::current_dir()
    } else {
        std::path::absolute(path)
    };
    full.map_or_else(|_| path.to_string(), |full| text(&full))
}

pub fn same_file_key(path: &str) -> String {
    normal_case(&absolute(path))
}

pub fn real(path: &str) -> String {
    let Ok(found) = std::fs::canonicalize(path) else {
        return absolute(path);
    };
    let found = text(&found);
    match found.strip_prefix(r"\\?\UNC\") {
        Some(share) => format!(r"\\{share}"),
        None => found.strip_prefix(r"\\?\").unwrap_or(&found).to_string(),
    }
}

pub fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

pub fn with(path: &str, suffix: &str) -> PathBuf {
    PathBuf::from(format!("{path}{suffix}"))
}

pub fn seconds(time: SystemTime) -> f64 {
    let since = time.duration_since(UNIX_EPOCH).unwrap_or_default();
    since.as_secs() as f64 + 1e-9 * f64::from(since.subsec_nanos())
}

pub fn modified(info: &Metadata) -> std::io::Result<f64> {
    info.modified().map(seconds)
}

pub fn now() -> f64 {
    seconds(SystemTime::now())
}

pub fn field<'a>(data: &'a Value, key: &str) -> &'a Value {
    data.get(key).unwrap_or(&Value::Null)
}

pub fn given<'a>(data: &'a Value, key: &str) -> Option<&'a Value> {
    data.get(key).filter(|value| truthy(value))
}

pub fn shown(value: &Value) -> String {
    match value {
        Value::Null => "None".into(),
        Value::Bool(true) => "True".into(),
        Value::Bool(false) => "False".into(),
        Value::String(text) => text.clone(),
        other => pklab_data::pyjson::dumps(other),
    }
}

pub fn words(data: &Value, key: &str) -> String {
    given(data, key).map_or_else(String::new, shown)
}

pub fn path_field(data: &Value) -> Outcome<&str> {
    match given(data, "path") {
        None => Ok(""),
        Some(Value::String(path)) => Ok(path),
        Some(_) => Err(Broken::kind("chemin")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_are_cut_like_python() {
        assert_eq!(split_ext("C:/a.b/c"), ("C:/a.b/c", ""));
        assert_eq!(split_ext("C:/a/c.tar.gz"), ("C:/a/c.tar", ".gz"));
        assert_eq!(split_ext("/x/.nds"), ("/x/.nds", ""));
        assert_eq!(split_ext("/x/..a.nds"), ("/x/..a", ".nds"));
        assert_eq!(split_ext("a."), ("a", "."));
        assert_eq!(base_name("C:/a/b.nds"), "b.nds");
        assert_eq!(folder("/a/b.nds"), "/a");
        assert_eq!(folder("b.nds"), "");
    }

    #[cfg(windows)]
    #[test]
    fn windows_drives_are_kept() {
        assert_eq!(folder(r"C:\a"), r"C:\");
        assert_eq!(folder(r"C:/x\roms\a.nds"), r"C:/x\roms");
        assert_eq!(base_name("C:a.nds"), "a.nds");
        assert_eq!(folder("C:a.nds"), "C:");
    }
}
