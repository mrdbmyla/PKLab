use rusqlite::{params, Connection};

use crate::clock;
use crate::db::{exec, rows};
use crate::error::{refuse, Error, Result};
use crate::text::{is_lower_hex, sha256, strip};
use crate::unicode::{is_digit, is_space, is_word};
use crate::value::{loads, Dict, Value};

const DAY: f64 = 86400.0;
const FIELDS: [&str; 6] = [
    "kind",
    "message",
    "stack",
    "version",
    "platform",
    "signature",
];

fn is_control(c: char) -> bool {
    matches!(c as u32,
        0x00..=0x08 | 0x0b..=0x1f | 0x7f..=0x9f | 0x202a..=0x202e | 0x2066..=0x2069)
}

fn is_token(c: char) -> bool {
    c.is_ascii_alphanumeric()
        || matches!(
            c,
            '_' | '-' | '\u{130}' | '\u{131}' | '\u{17f}' | '\u{212a}'
        )
}

fn has_email(chars: &[char]) -> bool {
    let plain = |c: char| !is_space(c) && !matches!(c, '<' | '>' | '@' | '"' | '\'');
    chars
        .windows(3)
        .any(|window| window[1] == '@' && plain(window[0]) && plain(window[2]))
}

fn has_ipv4(chars: &[char]) -> bool {
    let run = |start: usize| chars[start..].iter().take_while(|&&c| is_digit(c)).count();
    (0..chars.len()).any(|start| {
        if start > 0 && is_digit(chars[start - 1]) {
            return false;
        }
        let mut at = start;
        for _ in 0..3 {
            let digits = run(at);
            if !(1..=3).contains(&digits) || chars.get(at + digits) != Some(&'.') {
                return false;
            }
            at += digits + 1;
        }
        (1..=3).contains(&run(at))
    })
}

fn has_ipv6(chars: &[char]) -> bool {
    let mut digits = None;
    for &c in chars {
        digits = match (c, digits) {
            (':', Some(0..=4)) => return true,
            (':', _) => Some(0),
            (_, Some(count)) if c.is_ascii_hexdigit() => Some(count + 1),
            _ => None,
        };
    }
    false
}

fn has_secret(chars: &[char]) -> bool {
    let word = |index: Option<usize>| {
        index
            .and_then(|index| chars.get(index))
            .is_some_and(|&c| is_word(c))
    };
    for start in 0..chars.len() {
        let before = start.checked_sub(1);
        let named = chars[start..]
            .iter()
            .zip("bearer".chars())
            .filter(|(c, wanted)| c.eq_ignore_ascii_case(wanted))
            .count()
            == 6;
        if named && !word(before) {
            let rest = &chars[start + 6..];
            let spaces = rest.iter().take_while(|&&c| is_space(c)).count();
            if spaces > 0 && spaces < rest.len() {
                return true;
            }
        }
        let inside = |c: char| is_word(c) || c == '-';
        if is_token(chars[start]) && !before.is_some_and(|index| inside(chars[index])) {
            let length = chars[start..].iter().take_while(|&&c| is_token(c)).count();
            if length == 43 && !chars.get(start + length).is_some_and(|&c| inside(c)) {
                return true;
            }
        }
    }
    false
}

pub fn needs_redaction(text: &str) -> bool {
    let chars: Vec<char> = text.chars().collect();
    text.contains(['/', '\\'])
        || has_email(&chars)
        || has_ipv4(&chars)
        || has_ipv6(&chars)
        || has_secret(&chars)
}

fn lines(text: &str) -> Vec<&str> {
    let mut found = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        let is_break = |c: char| {
            matches!(
                c,
                '\n' | '\r' | '\u{b}' | '\u{c}' | '\u{1c}'
                    ..='\u{1e}' | '\u{85}' | '\u{2028}' | '\u{2029}'
            )
        };
        let Some(end) = rest.find(is_break) else {
            found.push(rest);
            break;
        };
        found.push(&rest[..end]);
        let tail = &rest[end..];
        let width = tail.chars().next().map_or(0, char::len_utf8);
        rest = tail.strip_prefix("\r\n").unwrap_or(&tail[width..]);
    }
    found
}

pub fn signature(kind: &str, message: &str, stack: &str) -> String {
    let stack = lines(stack);
    let last = &stack[stack.len().saturating_sub(3)..];
    let normalized: Vec<String> = [kind, message]
        .iter()
        .chain(last)
        .map(|line| {
            let kept: String = line.chars().filter(|&c| !is_digit(c)).collect();
            kept.split(is_space)
                .filter(|word| !word.is_empty())
                .collect::<Vec<_>>()
                .join(" ")
        })
        .collect();
    sha256(&normalized.join("\n"))
}

pub fn install(db: &Connection) -> Result<()> {
    Ok(db.execute_batch(include_str!("sql/crash.sql"))?)
}

fn expire(db: &Connection, now: f64) -> Result<()> {
    exec(
        db,
        "DELETE FROM crash_seen WHERE last_at <= ?",
        [now - 30.0 * DAY],
    )?;
    exec(
        db,
        "DELETE FROM crashes WHERE last_at <= ?",
        [now - 30.0 * DAY],
    )?;
    exec(
        db,
        "DELETE FROM crash_seen WHERE signature IS NULL AND last_at <= ?",
        [now - DAY],
    )?;
    Ok(())
}

pub fn purge(db: &Connection, now: f64) -> Result<()> {
    expire(db, now)?;
    exec(
        db,
        "UPDATE crash_seen SET recent = '[]' WHERE last_at <= ? AND recent != '[]'",
        [now - DAY],
    )?;
    Ok(())
}

fn valid_version(version: &str) -> bool {
    version.chars().count() <= 32
        && version.contains('.')
        && version
            .split('.')
            .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
}

pub fn request(db: &Connection, player: &str, data: &Dict) -> Result<Dict> {
    let names = data.iter().filter(|(key, _)| *key != "action").count();
    let mut fields = [""; 6];
    for (field, name) in fields.iter_mut().zip(FIELDS) {
        match data.get(name).as_str() {
            Some(text) if names == FIELDS.len() => *field = text,
            _ => return refuse("invalid"),
        }
    }
    let [kind, message, stack, version, platform, key] = fields;
    if !matches!(kind, "js" | "python")
        || !matches!(platform, "windows" | "linux")
        || strip(message).is_empty()
        || message.chars().count() > 300
        || stack.chars().count() > 4000
        || message.chars().chain(stack.chars()).any(is_control)
        || message.contains(['\n', '\t'])
        || !valid_version(version)
        || !is_lower_hex(key, 64)
        || key != signature(kind, message, stack)
        || needs_redaction(message)
        || needs_redaction(stack)
    {
        return refuse("invalid");
    }
    let now = clock::time();
    let mut recent = Vec::new();
    let mut total = 0;
    for row in rows(
        db,
        "SELECT signature, recent FROM crash_seen WHERE player=? AND last_at>?",
        params![player, now - DAY],
    )? {
        let hits: Vec<Value> = match loads(row.str("recent")?)? {
            Value::List(times) => times
                .into_iter()
                .filter(|time| match time {
                    Value::Float(time) => *time > now - DAY,
                    Value::Int(time) => *time as f64 > now - DAY,
                    _ => false,
                })
                .collect(),
            _ => return Err(Error::Crash("stored document")),
        };
        total += hits.len();
        if row.get("signature").equals_str(key) {
            recent = hits;
        }
    }
    if total >= 20 {
        return refuse("slow_down");
    }
    expire(db, now)?;
    exec(
        db,
        "INSERT INTO crashes(signature, kind, message, stack, version, platform, count, first_at, last_at)
         VALUES(?,?,?,?,?,?,1,?,?)
         ON CONFLICT(signature) DO UPDATE SET count=count+1, last_at=excluded.last_at,
             version=excluded.version, platform=excluded.platform, message=excluded.message, stack=excluded.stack",
        params![key, kind, message, stack, version, platform, now, now],
    )?;
    recent.push(now.into());
    exec(
        db,
        "INSERT INTO crash_seen(signature, player, last_at, recent) VALUES(?,?,?,?)
         ON CONFLICT(signature, player) DO UPDATE SET last_at=excluded.last_at, recent=excluded.recent",
        params![key, player, now, Value::List(recent).dumps()],
    )?;
    exec(
        db,
        "DELETE FROM crashes WHERE rowid IN
         (SELECT rowid FROM crashes ORDER BY last_at DESC, rowid DESC LIMIT -1 OFFSET 5000)",
        [],
    )?;
    Ok(Dict::new())
}
