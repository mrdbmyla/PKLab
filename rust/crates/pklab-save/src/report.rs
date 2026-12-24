use crate::data::{ItemPockets, SpeciesTable};
use crate::family::Family;
use crate::gen4::Block;
use crate::save::Where;
use serde_json::{json, Map, Value};

#[derive(Debug, Clone, Copy, Default)]
pub struct Context<'a> {
    pub key: Option<&'a str>,
    pub table: Option<&'a SpeciesTable>,
    pub pockets: Option<&'a ItemPockets>,
}

impl<'a> Context<'a> {
    pub(crate) fn known_table(&self) -> Option<&'a SpeciesTable> {
        self.table.filter(|table| !table.is_empty())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Ok,
    Blank,
    Backup,
    Repairable,
    Lost,
    Unsupported,
}

impl State {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::Blank => "vierge",
            Self::Backup => "secours",
            Self::Repairable => "reparable",
            Self::Lost => "irrecuperable",
            Self::Unsupported => "non_pris_en_charge",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Info,
    Warning,
    Error,
}

impl Level {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Info => "info",
            Self::Warning => "warning",
            Self::Error => "error",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Risk {
    Safe,
    Caution,
    Destructive,
}

impl Risk {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Safe => "sûr",
            Self::Caution => "attention",
            Self::Destructive => "destructif",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MonFix {
    Remove,
    Checksum,
    Moves,
    Pp,
    Item,
    Exp,
    Level,
}

impl MonFix {
    fn as_str(self) -> &'static str {
        match self {
            Self::Remove => "remove",
            Self::Checksum => "checksum",
            Self::Moves => "moves",
            Self::Pp => "pp",
            Self::Item => "item",
            Self::Exp => "exp",
            Self::Level => "level",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Gen2Restore,
    Gen2Recalc,
    Gen2PartyCount,
    Gen2BoxCount(usize),
    Gen3Recalc(usize),
    Gen4Recalc(Block, usize),
    Gen5Checksum(usize),
    Gen5Restore(usize),
    Gen5Recalc(usize),
    Gen5Table,
    CtrRecalc,
    PartyCount,
    Mon(Where, MonFix),
}

impl Action {
    pub fn id(self) -> String {
        match self {
            Self::Gen2Restore => "g2_restore_main".into(),
            Self::Gen2Recalc => "g2_recalc".into(),
            Self::Gen2PartyCount => "g2_party_count".into(),
            Self::Gen2BoxCount(b) => format!("g2_box_count_{b}"),
            Self::Gen3Recalc(slot) => format!("g3_recalc_slot{slot}"),
            Self::Gen4Recalc(block, copy) => format!("g4_recalc_{}_{copy}", block.name()),
            Self::Gen5Checksum(i) => format!("g5_checksum_{i}"),
            Self::Gen5Restore(i) => format!("g5_restore_{i}"),
            Self::Gen5Recalc(i) => format!("g5_recalc_{i}"),
            Self::Gen5Table => "g5_table".into(),
            Self::CtrRecalc => "ctr_recalc".into(),
            Self::PartyCount => "party_count".into(),
            Self::Mon(Where::Party(slot), fix) => format!("mon:party.{slot}:{}", fix.as_str()),
            Self::Mon(Where::Box(b, slot), fix) => {
                format!("mon:box.{b}.{slot}:{}", fix.as_str())
            }
        }
    }

    pub fn is_individual(self) -> bool {
        matches!(
            self,
            Self::Mon(..) | Self::PartyCount | Self::Gen2PartyCount | Self::Gen2BoxCount(_)
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fix {
    pub action: Action,
    pub label: String,
    pub default: bool,
    pub risk: Risk,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Issue {
    pub id: String,
    pub level: Level,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Note {
    pub level: Level,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MonReport {
    pub place: Where,
    pub species: Option<u32>,
    pub name: String,
    pub issues: Vec<Note>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    pub gen: Option<u8>,
    pub family: Option<Family>,
    pub state: State,
    pub structure: Vec<Issue>,
    pub mons: Vec<MonReport>,
    pub fixes: Vec<Fix>,
    pub sha256: Option<String>,
}

impl Report {
    pub(crate) fn new(gen: Option<u8>) -> Self {
        Self {
            gen,
            family: None,
            state: State::Ok,
            structure: Vec::new(),
            mons: Vec::new(),
            fixes: Vec::new(),
            sha256: None,
        }
    }

    pub(crate) fn issue(&mut self, id: impl Into<String>, level: Level, text: impl Into<String>) {
        self.structure.push(Issue {
            id: id.into(),
            level,
            text: text.into(),
        });
    }

    pub(crate) fn offer(&mut self, action: Action, label: impl Into<String>) {
        self.push_fix(action, label, false, Risk::Caution);
    }

    pub(crate) fn offer_safe(&mut self, action: Action, label: impl Into<String>) {
        self.push_fix(action, label, true, Risk::Safe);
    }

    pub(crate) fn push_fix(
        &mut self,
        action: Action,
        label: impl Into<String>,
        default: bool,
        risk: Risk,
    ) {
        self.fixes.push(Fix {
            action,
            label: label.into(),
            default,
            risk,
        });
    }

    pub(crate) fn refuse(&mut self, text: impl Into<String>) {
        self.state = State::Unsupported;
        self.fixes.clear();
        self.mons.clear();
        self.issue("refus", Level::Error, text);
    }

    pub fn has_structure_error(&self) -> bool {
        self.structure
            .iter()
            .any(|issue| issue.level == Level::Error)
    }

    pub(crate) fn has_error(&self) -> bool {
        self.has_structure_error()
            || self
                .mons
                .iter()
                .flat_map(|mon| &mon.issues)
                .any(|note| note.level == Level::Error)
    }

    pub fn to_json(&self) -> Value {
        let structure: Vec<Value> = self
            .structure
            .iter()
            .map(|issue| json!({"id": issue.id, "level": issue.level.as_str(), "text": issue.text}))
            .collect();
        let mons: Vec<Value> = self
            .mons
            .iter()
            .map(|mon| {
                let issues: Vec<Value> = mon
                    .issues
                    .iter()
                    .map(|note| json!({"level": note.level.as_str(), "text": note.text}))
                    .collect();
                json!({
                    "where": mon.place.to_json(),
                    "species": mon.species,
                    "name": mon.name,
                    "issues": issues,
                })
            })
            .collect();
        let fixes: Vec<Value> = self.fixes.iter().map(Fix::to_json).collect();
        let mut out = Map::new();
        out.insert("gen".into(), json!(self.gen));
        out.insert("family".into(), json!(self.family.map(Family::as_str)));
        out.insert("state".into(), self.state.as_str().into());
        out.insert("structure".into(), structure.into());
        out.insert("mons".into(), mons.into());
        out.insert("fixes".into(), fixes.into());
        if let Some(sha256) = &self.sha256 {
            out.insert("sha256".into(), sha256.as_str().into());
        }
        Value::Object(out)
    }
}

impl Fix {
    pub fn to_json(&self) -> Value {
        let mut out = json!({
            "id": self.action.id(),
            "label": self.label,
            "default": self.default,
            "risk": self.risk.as_str(),
        });
        if let (Action::Mon(place, _), Some(out)) = (self.action, out.as_object_mut()) {
            out.insert("where".into(), place.to_json());
        }
        out
    }
}
