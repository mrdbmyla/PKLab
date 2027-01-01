use crate::http::{Call, Method, Reply};
use crate::paths::Paths;
use percent_encoding::percent_decode_str;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

struct Wanted {
    path: PathBuf,
    folder: bool,
}

fn kind(path: &Path) -> &'static str {
    let ext = path.extension().unwrap_or_default().to_string_lossy();
    match ext.to_lowercase().as_str() {
        "html" | "htm" => "text/html",
        "css" => "text/css",
        "js" | "mjs" => "application/javascript",
        "json" => "application/json",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "svg" => "image/svg+xml",
        "ico" => "image/x-icon",
        "txt" | "bat" | "c" | "h" | "ksh" | "pl" => "text/plain",
        "csv" => "text/csv",
        "tsv" => "text/tab-separated-values",
        "xml" => "text/xml",
        "pdf" => "application/pdf",
        "py" => "text/x-python",
        "zip" => "application/x-zip-compressed",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        "gz" => "application/gzip",
        "bz2" => "application/x-bzip2",
        "xz" => "application/x-xz",
        _ => "application/octet-stream",
    }
}

fn outside(part: &str) -> bool {
    matches!(part, "" | "." | "..")
        || cfg!(windows) && (part.contains('\\') || part.as_bytes().get(1) == Some(&b':'))
}

fn translate(paths: &Paths, target: &str) -> Option<Wanted> {
    let raw = target.split(['?', '#']).next().unwrap_or_default();
    let folder = raw.trim_end().ends_with('/');
    let clean = percent_decode_str(raw).decode_utf8_lossy();
    if clean.contains('\0') {
        return None;
    }
    let mut parts: Vec<&str> = Vec::new();
    for part in clean.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            part => parts.push(part),
        }
    }
    let inside: PathBuf = parts.into_iter().filter(|part| !outside(part)).collect();
    let own = paths.base.join(&inside);
    if own.is_dir() || !folder && own.exists() {
        return Some(Wanted { path: own, folder });
    }
    Some(Wanted {
        path: paths.res.join(&inside),
        folder: false,
    })
}

fn dated(path: &Path, modified: SystemTime) -> bool {
    const PACKED: Duration = Duration::from_secs(366 * 86400 * 11);
    kind(path).starts_with("image/") && modified > UNIX_EPOCH + PACKED
}

fn fresh(call: &Call, modified: SystemTime) -> bool {
    let since = call.since.as_deref().filter(|_| !call.none_match);
    let Some(since) = since.and_then(|since| httpdate::parse_http_date(since).ok()) else {
        return false;
    };
    let seconds = modified.duration_since(UNIX_EPOCH).unwrap_or_default();
    UNIX_EPOCH + Duration::from_secs(seconds.as_secs()) <= since
}

pub fn answer(paths: &Paths, call: &Call) -> Reply {
    let Some(mut wanted) = translate(paths, &call.target) else {
        return Reply::broken();
    };
    if wanted.path.is_dir() {
        let (path, query) = match call.target.split_once('?') {
            Some((path, query)) => (path, format!("?{query}")),
            None => (call.target.as_str(), String::new()),
        };
        if !path.ends_with('/') {
            return Reply::empty(301).header("location", format!("{path}/{query}"));
        }
        let index = ["index.html", "index.htm"].map(|name| wanted.path.join(name));
        let Some(index) = index.into_iter().find(|index| index.exists()) else {
            return Reply::error(404);
        };
        wanted = Wanted {
            path: index,
            folder: false,
        };
    }
    if wanted.folder {
        return Reply::missing_file();
    }
    let read = || {
        let info = std::fs::metadata(&wanted.path)?;
        let modified = info.modified()?;
        let dated = dated(&wanted.path, modified);
        if dated && fresh(call, modified) {
            return Ok(Reply::empty(304));
        }
        let size = info.len();
        let body = if call.method == Method::Head {
            Vec::new()
        } else {
            std::fs::read(&wanted.path)?
        };
        let mut reply = Reply::typed(kind(&wanted.path), body);
        if call.method == Method::Head {
            reply = reply.header("content-length", size.to_string());
        }
        if dated {
            reply = reply.header("last-modified", httpdate::fmt_http_date(modified));
        }
        Ok::<_, std::io::Error>(reply.header("cache-control", "no-cache"))
    };
    read().unwrap_or_else(|_| Reply::missing_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(seconds: u64) -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(seconds)
    }

    #[test]
    fn a_packed_date_never_keeps_an_old_file() {
        let packed = at(315_532_800);
        let today = at(1_798_761_600);
        for name in ["pklab.html", "social.js", "social.css", "held_items.json"] {
            assert!(!dated(Path::new(name), packed), "{name}");
            assert!(!dated(Path::new(name), today), "{name}");
        }
        assert!(!dated(Path::new("held_items.png"), packed));
        assert!(!dated(
            Path::new("held_items.png"),
            at(315_532_800 + 86_400)
        ));
        assert!(dated(Path::new("held_items.png"), today));
    }
}
