use crate::data::RawName;
use crate::error::{Error, Result};
use crate::save::type_error;
use serde_json::Value;

#[derive(Debug, Clone, Default)]
pub struct Changes {
    pub species: Option<i64>,
    pub item: Option<i64>,
    pub friendship: Option<i64>,
    pub moves: Option<Vec<i64>>,
    pub ivs: Option<Vec<i64>>,
    pub evs: Option<Vec<i64>>,
    pub level: Option<i64>,
    pub nature: Option<i64>,
    pub shiny: Option<bool>,
    pub nickname: Option<String>,
    pub recalc: bool,
    pub trade_evolution: bool,
    pub trade_names: Option<(RawName, RawName)>,
    pub trade_names_text: Option<(String, String)>,
}

fn integer(value: &Value) -> Result<i64> {
    value
        .as_i64()
        .ok_or_else(|| type_error("nombre entier attendu"))
}

fn integers(value: &Value) -> Result<Vec<i64>> {
    value
        .as_array()
        .ok_or_else(|| type_error("liste de nombres attendue"))?
        .iter()
        .map(integer)
        .collect()
}

impl Changes {
    pub fn recalculated() -> Self {
        Self {
            recalc: true,
            ..Self::default()
        }
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let fields = value
            .as_object()
            .ok_or_else(|| type_error("modifications attendues"))?;
        let number = |name: &str| fields.get(name).map(integer).transpose();
        let list = |name: &str| fields.get(name).map(integers).transpose();
        Ok(Self {
            shiny: match fields.get("shiny") {
                None => None,
                Some(Value::Bool(shiny)) => Some(*shiny),
                Some(_) => return Err(Error::value("Valeur chromatique invalide")),
            },
            nickname: match fields.get("nickname") {
                None => None,
                Some(Value::String(name)) => Some(name.clone()),
                Some(_) => return Err(Error::value("Surnom invalide")),
            },
            species: number("species")?,
            item: number("item")?,
            friendship: number("friendship")?,
            moves: list("moves")?,
            ivs: list("ivs")?,
            evs: list("evs")?,
            level: number("level")?,
            nature: number("nature")?,
            ..Self::default()
        })
    }

    pub(crate) fn wanted_level(&self) -> Option<u32> {
        self.level.map(|level| level.clamp(1, 100) as u32)
    }

    pub(crate) fn touches_stats(&self) -> bool {
        self.species.is_some()
            || self.ivs.is_some()
            || self.evs.is_some()
            || self.level.is_some()
            || self.recalc
    }
}
