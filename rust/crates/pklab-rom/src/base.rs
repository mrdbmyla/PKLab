use indexmap::IndexMap;
use serde_json::{Map, Value};

#[derive(Default)]
pub struct Base {
    data: Option<Value>,
}

impl Base {
    pub fn new(data: Option<Value>) -> Self {
        Self {
            data: data.filter(crate::py::truthy),
        }
    }

    pub fn present(&self) -> bool {
        self.data.is_some()
    }

    pub fn map(&self) -> Option<&Map<String, Value>> {
        self.data.as_ref()?.as_object()
    }

    pub fn get(&self, section: &str) -> &Value {
        self.data
            .as_ref()
            .and_then(|d| d.get(section))
            .unwrap_or(&Value::Null)
    }

    pub fn entry(&self, section: &str, id: impl ToString) -> &Value {
        self.get(section)
            .get(id.to_string())
            .unwrap_or(&Value::Null)
    }

    pub fn species(&self, id: u16) -> String {
        match self
            .entry("species", id)
            .get("name")
            .and_then(Value::as_str)
        {
            Some(name) => name.to_string(),
            None => format!("#{id}"),
        }
    }

    pub fn item(&self, id: u16) -> String {
        match self.entry("items", id).as_str() {
            Some(name) => name.to_string(),
            None => format!("objet {id}"),
        }
    }

    pub fn move_name(&self, id: u16) -> Option<&str> {
        self.entry("moves", id).get(0).and_then(Value::as_str)
    }

    pub fn type_name(&self, id: u8) -> &str {
        self.get("typeNames")
            .get(usize::from(id))
            .and_then(Value::as_str)
            .unwrap_or("?")
    }

    fn tm_pairs(&self) -> impl Iterator<Item = (&str, u16)> {
        self.get("species")
            .as_object()
            .into_iter()
            .flat_map(|map| map.values())
            .filter_map(|sp| sp.get("tm")?.as_array())
            .flatten()
            .filter_map(|pair| Some((pair.get(0)?.as_str()?, pair.get(1)?.as_u64()? as u16)))
    }

    pub fn labels_first(&self) -> Labels {
        let mut out = Labels::new();
        for (label, id) in self.tm_pairs() {
            out.entry(label.to_string()).or_insert(id);
        }
        out
    }

    pub fn labels_last(&self) -> Labels {
        self.tm_pairs().map(|(l, m)| (l.to_string(), m)).collect()
    }
}

pub type Labels = IndexMap<String, u16>;
