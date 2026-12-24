use pklab_data::pyjson::float_repr;
use pklab_wire::value::Value;

pub fn url_token(value: &str) -> bool {
    value.len() == 43
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

pub fn py_str(value: &Value) -> String {
    match value {
        Value::Str(text) => text.clone(),
        Value::Null => "None".into(),
        Value::Bool(true) => "True".into(),
        Value::Bool(false) => "False".into(),
        Value::Float(value) => float_repr(*value),
        _ => value.dumps(),
    }
}

fn split_drive(path: &str) -> (&str, &str) {
    let bytes = path.as_bytes();
    if bytes.get(1) == Some(&b':') && bytes[0].is_ascii() {
        return path.split_at(2);
    }
    let Some(share) = path.strip_prefix("\\\\") else {
        return ("", path);
    };
    let mut parts = share.match_indices('\\').map(|(at, _)| at + 2);
    parts.next();
    match parts.next() {
        Some(end) => path.split_at(end),
        None => (path, ""),
    }
}

pub fn normal_path(path: &str) -> String {
    let windows = cfg!(windows);
    let slash = if windows { "\\" } else { "/" };
    let path = if windows {
        path.replace('/', "\\")
    } else {
        path.to_string()
    };
    let (drive, rest) = if windows {
        split_drive(&path)
    } else {
        ("", path.as_str())
    };
    let leading = rest.len() - rest.trim_start_matches(slash).len();
    let root = match leading {
        0 => String::new(),
        2 if !windows => "//".into(),
        _ => slash.to_string(),
    };
    let mut parts: Vec<&str> = Vec::new();
    for part in rest.split(slash) {
        match part {
            "" | "." => {}
            ".." if parts.last().is_some_and(|last| *last != "..") => {
                parts.pop();
            }
            ".." if !root.is_empty() => {}
            _ => parts.push(part),
        }
    }
    let found = format!("{drive}{root}{}", parts.join(slash));
    if found.is_empty() {
        ".".into()
    } else {
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn paths_are_normalised_like_python() {
        for (path, wanted) in [
            ("C:/Jeux/./A/../b.nds", "C:\\Jeux\\b.nds"),
            ("C:\\\\x\\..\\..\\y", "C:\\y"),
            ("a/../../b", "..\\b"),
            ("", "."),
            ("//srv/part/a/..", "\\\\srv\\part\\"),
            ("C:a/..", "C:"),
        ] {
            assert_eq!(normal_path(path), wanted, "{path}");
        }
    }
}
