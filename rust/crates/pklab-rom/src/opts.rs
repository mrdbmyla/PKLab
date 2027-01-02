use crate::error::{refuse, Res};
use crate::py::{int, truthy};
use crate::tables::common::{DEFAULTS_JSON, STRING_DEFAULTS};
use pklab_data::pyjson::dumps_sorted;
use serde_json::{Map, Value};
use std::hash::{BuildHasher, Hasher};

pub const GEN2: &[(&str, i128)] = &[("minCatchRate", 255), ("fullyEvolvedAt", 100)];
pub const FULL: &[(&str, i128)] = &[
    ("minCatchRate", 255),
    ("goodDamaging", 100),
    ("fullyEvolvedAt", 100),
    ("extraBoss", 5),
    ("extraImportant", 5),
    ("extraRegular", 5),
];

#[derive(Clone, Debug)]
pub struct Opts(Map<String, Value>);

impl Opts {
    pub fn new(options: &Value, tops: &[(&str, i128)]) -> Res<Self> {
        let Ok(Value::Object(mut map)) = serde_json::from_str(DEFAULTS_JSON) else {
            return refuse("options par défaut illisibles");
        };
        for (key, value) in options.as_object().into_iter().flatten() {
            if let Some(slot) = map.get_mut(key) {
                *slot = value.clone();
            }
        }
        let mut opts = Self(map);
        for key in ["wildLevels", "trainerLevels"] {
            opts.clamp(key, -50, 200)?;
        }
        for (key, top) in tops {
            opts.clamp(key, 0, *top)?;
        }
        Ok(opts)
    }

    fn clamp(&mut self, key: &str, low: i128, high: i128) -> Res<()> {
        let value = self.get(key);
        let number = if truthy(value) { int(value) } else { Some(0) };
        let Some(number) = number else {
            return refuse(format!("option invalide : {key}"));
        };
        self.set(key, Value::from(number.clamp(low, high) as i64));
        Ok(())
    }

    pub fn get(&self, key: &str) -> &Value {
        self.0.get(key).unwrap_or(&Value::Null)
    }

    pub fn entries(&self) -> impl Iterator<Item = (&String, &Value)> {
        self.0.iter()
    }

    pub fn set(&mut self, key: &str, value: Value) {
        self.0.insert(key.to_string(), value);
    }

    pub fn with(&self, key: &str, value: Value) -> Self {
        let mut out = self.clone();
        out.set(key, value);
        out
    }

    pub fn on(&self, key: &str) -> bool {
        truthy(self.get(key))
    }

    pub fn is(&self, key: &str, wanted: &str) -> bool {
        self.get(key).as_str() == Some(wanted)
    }

    pub fn active(&self, key: &str) -> bool {
        !self.is(key, "off")
    }

    pub fn wanted(&self, key: &str) -> bool {
        self.on(key) && self.active(key)
    }

    pub fn int(&self, key: &str) -> i64 {
        int(self.get(key)).unwrap_or(0) as i64
    }

    pub fn text(&self, key: &str) -> String {
        match self.get(key) {
            Value::String(text) => text.clone(),
            Value::Null => "None".into(),
            Value::Bool(flag) => if *flag { "True" } else { "False" }.into(),
            other => other.to_string(),
        }
    }

    pub fn good_percent(&self) -> i64 {
        self.int("goodDamaging").clamp(0, 100)
    }

    pub fn starter_list(&self) -> Vec<Option<i128>> {
        let items = self.get("starterList").as_array();
        items
            .into_iter()
            .flatten()
            .take(3)
            .filter(|v| !matches!(v, Value::String(s) if s.trim().is_empty()))
            .map(int)
            .collect()
    }

    pub fn only_hardcore(&self) -> bool {
        self.on("hardcore") && STRING_DEFAULTS.iter().all(|key| self.is(key, "off"))
    }

    pub fn seed(&self) -> Res<i128> {
        let value = self.get("seed");
        if value.is_null() || value.as_str() == Some("") {
            return Ok(i128::from(fresh_seed()));
        }
        match int(value) {
            Some(seed) => Ok(seed),
            None => refuse("graine invalide"),
        }
    }

    pub fn seed_text(&self, game: &str, seed: i128) -> String {
        let mut map = self.0.clone();
        map.shift_remove("seed");
        format!("{game}:{seed}:{}", dumps_sorted(&Value::Object(map)))
    }
}

fn fresh_seed() -> u64 {
    let hasher = std::collections::hash_map::RandomState::new().build_hasher();
    hasher.finish() % 999_999_999 + 1
}
