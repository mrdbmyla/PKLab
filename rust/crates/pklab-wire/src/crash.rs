use crate::text::sha256;
use crate::unicode::{is_digit, is_space, is_word};

pub fn is_control(c: char) -> bool {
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

fn sub(text: &str, find: impl Fn(&[char], usize) -> Option<(usize, &'static str)>) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut at = 0;
    while at < chars.len() {
        match find(&chars, at) {
            Some((end, marker)) => {
                out.push_str(marker);
                at = end;
            }
            None => {
                out.push(chars[at]);
                at += 1;
            }
        }
    }
    out
}

fn run(chars: &[char], from: usize, keep: impl Fn(char) -> bool) -> usize {
    chars
        .get(from..)
        .map_or(0, |rest| rest.iter().take_while(|&&c| keep(c)).count())
}

fn short(chars: &[char], from: usize, keep: impl Fn(char) -> bool) -> usize {
    run(&chars[..chars.len().min(from + 300)], from, keep)
}

fn starts(chars: &[char], at: usize, wanted: &str) -> bool {
    let mut found = chars.get(at..).unwrap_or(&[]).iter();
    wanted.chars().all(|wanted| {
        found.next().is_some_and(|&c| {
            c.eq_ignore_ascii_case(&wanted) || wanted == 'i' && matches!(c, '\u{130}' | '\u{131}')
        })
    })
}

fn path_at(chars: &[char], at: usize) -> Option<(usize, &'static str)> {
    let drive = |c: char| is_token(c) && !c.is_ascii_digit() && c != '_' && c != '-';
    let prefix = if drive(chars[at]) && chars.get(at + 1) == Some(&':') {
        2
    } else {
        ["file:", "<home>", "<path>"]
            .iter()
            .find(|name| starts(chars, at, name))
            .map_or(0, |name| name.len())
    };
    let slash = [at + prefix, at]
        .into_iter()
        .find(|&slash| chars.get(slash) == Some(&'/'))?;
    let end = slash
        + run(chars, slash, |c| {
            !matches!(c, '\n' | '"' | '\'' | '<' | '>')
        });
    let home = chars[at..end].iter().take(6).copied().eq("<home>".chars());
    Some((end, if home { "<home>" } else { "<path>" }))
}

fn email_at(chars: &[char], at: usize) -> Option<(usize, &'static str)> {
    let plain = |c: char| !is_space(c) && !matches!(c, '<' | '>' | '@' | '"' | '\'');
    let name = short(chars, at, plain);
    let host = at + name;
    if !(1..=254).contains(&name) || chars.get(host) != Some(&'@') {
        return None;
    }
    let size = run(chars, host + 1, plain);
    (size > 0).then_some((host + 1 + size, "<email>"))
}

fn ipv4_at(chars: &[char], start: usize) -> Option<(usize, &'static str)> {
    if start > 0 && is_digit(chars[start - 1]) {
        return None;
    }
    let mut at = start;
    for _ in 0..3 {
        let digits = short(chars, at, is_digit);
        if !(1..=3).contains(&digits) || chars.get(at + digits) != Some(&'.') {
            return None;
        }
        at += digits + 1;
    }
    let digits = short(chars, at, is_digit);
    (1..=3).contains(&digits).then_some((at + digits, "<ip>"))
}

fn ipv6_at(chars: &[char], start: usize) -> Option<(usize, &'static str)> {
    let mut at = start;
    for _ in 0..2 {
        at += short(chars, at, |c| c.is_ascii_hexdigit());
        if chars.get(at) != Some(&':') {
            return None;
        }
        at += 1;
    }
    let first = short(chars, start, |c| c.is_ascii_hexdigit());
    let second = short(chars, start + first + 1, |c| c.is_ascii_hexdigit());
    if first > 4 || second > 4 {
        return None;
    }
    let rest = run(chars, at, |c| c.is_ascii_hexdigit() || c == ':');
    Some((at + rest, "<ip>"))
}

fn secret_at(chars: &[char], at: usize) -> Option<(usize, &'static str)> {
    let before = at.checked_sub(1).map(|index| chars[index]);
    if starts(chars, at, "bearer") && !before.is_some_and(is_word) {
        let spaces = run(chars, at + 6, is_space);
        let word = run(chars, at + 6 + spaces, |c| !is_space(c));
        if spaces > 0 && word > 0 {
            return Some((at + 6 + spaces + word, "<redacted>"));
        }
    }
    let inside = |c: char| is_word(c) || c == '-';
    let end = at + 43;
    (!before.is_some_and(inside)
        && run(chars, at, is_token) == 43
        && !chars.get(end).copied().is_some_and(inside))
    .then_some((end, "<redacted>"))
}

pub fn redact(text: &str) -> String {
    let text = sub(&text.replace('\\', "/"), path_at);
    let text = sub(&text, email_at);
    let text = sub(&text, ipv4_at);
    let text = sub(&text, ipv6_at);
    sub(&text, secret_at)
}
