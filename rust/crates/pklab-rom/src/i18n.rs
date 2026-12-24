use crate::error::{refuse, Res};
use regex::{Captures, Regex};
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

struct Dict {
    exact: Map<String, Value>,
    frag: HashMap<char, Vec<(String, String)>>,
    rules: Map<String, Value>,
    machine: Regex,
    level: Regex,
    percent: Regex,
}

#[derive(Clone, Default)]
pub struct Lang {
    code: String,
    dict: Option<Arc<Dict>>,
}

fn wordy(c: char) -> bool {
    c.is_ascii_alphanumeric() || ('À'..='ÿ').contains(&c) || matches!(c, 'Œ' | 'œ')
}

fn letter(c: char) -> bool {
    c.is_ascii_alphabetic() || ('À'..='ÿ').contains(&c)
}

impl Dict {
    fn load(path: &Path) -> Res<Self> {
        let text = std::fs::read_to_string(path)?;
        let body = match (text.find('{'), text.rfind('}')) {
            (Some(start), Some(end)) if start < end => &text[start..=end],
            _ => return refuse("dictionnaire illisible"),
        };
        let Ok(Value::Object(mut data)) = serde_json::from_str(body) else {
            return refuse("dictionnaire illisible");
        };
        let mut section = |key: &str| match data.remove(key) {
            Some(Value::Object(map)) => map,
            _ => Map::new(),
        };
        let mut pairs: Vec<(String, String)> = section("frag")
            .into_iter()
            .filter_map(|(k, v)| Some((k, v.as_str()?.to_string())))
            .collect();
        pairs.sort_by_key(|(k, _)| std::cmp::Reverse(k.chars().count()));
        let mut frag = HashMap::<char, Vec<_>>::new();
        for pair in pairs {
            if let Some(first) = pair.0.chars().next() {
                frag.entry(first).or_default().push(pair);
            }
        }
        let regexes = (
            Regex::new(r"\bC([TS])(\d\d)\b"),
            Regex::new(r"\bNv(\d)"),
            Regex::new(r"(\d) %"),
        );
        let (Ok(machine), Ok(level), Ok(percent)) = regexes else {
            return refuse("motif invalide");
        };
        Ok(Self {
            exact: section("exact"),
            rules: section("rules"),
            frag,
            machine,
            level,
            percent,
        })
    }

    fn rule<'a>(&'a self, key: &str, other: &'a str) -> &'a str {
        self.rules.get(key).and_then(Value::as_str).unwrap_or(other)
    }

    fn fragments(&self, core: &str) -> String {
        let (mut out, mut rest) = (String::with_capacity(core.len()), core);
        let mut before = None;
        while let Some(first) = rest.chars().next() {
            let fits = |(k, _): &&(String, String)| {
                rest.starts_with(k.as_str())
                    && !(wordy(first) && before.is_some_and(wordy))
                    && !(k.ends_with(wordy) && rest[k.len()..].starts_with(wordy))
            };
            let (size, shown) = match self.frag.get(&first).and_then(|l| l.iter().find(fits)) {
                Some((k, v)) => (k.len(), v.as_str()),
                None => (first.len_utf8(), &rest[..first.len_utf8()]),
            };
            out += shown;
            before = rest[..size].chars().next_back();
            rest = &rest[size..];
        }
        out
    }

    fn line(&self, text: &str, english: bool) -> String {
        let core = text.trim();
        if !core.contains(letter) {
            return text.to_string();
        }
        let start = text.len() - text.trim_start().len();
        let shown = match self.exact.get(core).and_then(Value::as_str) {
            Some(shown) => shown.to_string(),
            None => self.compose(core, english),
        };
        let end = start + core.len();
        [&text[..start], &shown, &text[end..]].concat()
    }

    fn compose(&self, core: &str, english: bool) -> String {
        let text = self.fragments(core);
        let machine = |c: &Captures| {
            let kind = if &c[1] == "T" {
                self.rule("tm", "CT")
            } else {
                self.rule("hm", "CS")
            };
            format!("{kind}{}", &c[2])
        };
        let text = self.machine.replace_all(&text, machine);
        let level = |c: &Captures| format!("{}{}", self.rule("lv", "Nv"), &c[1]);
        let text = self.level.replace_all(&text, level).into_owned();
        if text == core {
            return text;
        }
        let text = tight(&text);
        if english {
            let text = text.replace("« ", "\"").replace('«', "\"");
            let text = text.replace(" »", "\"").replace('»', "\"");
            self.percent.replace_all(&text, "$1%").into_owned()
        } else {
            text.replace("« ", "«").replace(" »", "»")
        }
    }
}

fn tight(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let closes = |c: Option<&char>| match c {
        None => true,
        Some(c) => c.is_whitespace() || matches!(c, ')' | '"' | '»'),
    };
    let (mut out, mut i) = (String::with_capacity(text.len()), 0);
    while let Some(c) = chars.get(i) {
        let mark = chars
            .get(i + 1)
            .filter(|m| matches!(m, ':' | ';' | '!' | '?'));
        match mark.filter(|_| *c == ' ' && closes(chars.get(i + 2))) {
            Some(mark) => {
                out.push(*mark);
                i += 2;
            }
            None => {
                out.push(*c);
                i += 1;
            }
        }
    }
    out
}

impl Lang {
    pub fn load(data: &Path, code: &str) -> Res<Self> {
        let dict = match code {
            "en" | "es" => Some(Arc::new(Dict::load(&data.join(format!("i18n_{code}.js")))?)),
            _ => None,
        };
        Ok(Self {
            code: code.into(),
            dict,
        })
    }

    pub fn random_label(&self) -> &'static str {
        match self.code.as_str() {
            "en" => "Random",
            "es" => "Aleatorio",
            _ => "Aleatoire",
        }
    }

    pub fn lines(&self, text: &str) -> String {
        let Some(dict) = &self.dict else {
            return text.to_string();
        };
        let english = self.code == "en";
        let lines: Vec<String> = text.split('\n').map(|l| dict.line(l, english)).collect();
        lines.join("\n")
    }
}
