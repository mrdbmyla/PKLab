use std::collections::BTreeSet;
use std::path::Path;
use std::sync::{Arc, Mutex};

use pklab_live::engine::{species_name, Chart};
use pklab_net::client::{lock, SocialClient};
use pklab_net::soul_link::{Broker, Edit, Own, Report, SoulLink, Tracker};
use pklab_rom::i18n::Lang;
use pklab_wire::error::{Error, Result};
use pklab_wire::value::{Dict, Value};

#[derive(Default)]
struct Script {
    state: Mutex<Dict>,
    log: Mutex<Vec<Value>>,
}

impl Script {
    fn note(&self, name: &str, data: Dict) {
        lock(&self.log).push(data.with("call", name).into());
    }

    fn part(&self, key: &str) -> Value {
        lock(&self.state).get(key).clone()
    }
}

fn refusal(value: &Value) -> Option<Error> {
    let reason = value.as_dict()?.find("refused")?.as_str()?.to_string();
    Some(Error::Refused(reason.into()))
}

impl Tracker for Script {
    fn set_rules(&self, rules: Dict) {
        self.note("rules", rules);
    }

    fn status(&self, session: &str, report: Report) -> Result<Dict> {
        let names = |list: Vec<&str>| Value::from(list);
        self.note(
            "status",
            Dict::new()
                .with("session", session)
                .with("active", report.active)
                .with("lost", names(report.lost))
                .with("kept", names(report.kept))
                .with("buried", names(report.buried))
                .with("starter", report.starter)
                .with("team", report.team.cloned()),
        );
        if report.starter.is_some() || report.team.is_some() {
            if let Some(error) = refusal(&self.part("choice")) {
                return Err(error);
            }
        }
        Ok(self.part("report").as_dict().cloned().unwrap_or_default())
    }

    fn edit(&self, session: &str, edit: Edit) -> Result<Option<Dict>> {
        self.note(
            "edit",
            Dict::new()
                .with("session", session)
                .with("area", edit.area)
                .with("kind", edit.kind.clone())
                .with("identity", edit.identity.clone())
                .with("label", edit.label),
        );
        let found = self.part("edit");
        refusal(&found).map_or(Ok(found.as_dict().cloned()), Err)
    }

    fn party(&self) -> Vec<Own> {
        let party = self.part("party");
        let party = party.as_list().unwrap_or(&[]).iter();
        let party = party.filter_map(Value::as_int);
        party.map(|species| Own { species, form: 0 }).collect()
    }

    fn chart(&self) -> Chart {
        Chart::Classic
    }

    fn name(&self, species: i64) -> Option<String> {
        let species = u16::try_from(species).ok()?;
        species_name(species).map(String::from)
    }

    fn faint(&self, identities: BTreeSet<String>) {
        let list: Vec<String> = identities.into_iter().collect();
        self.note("faint", Dict::new().with("list", list));
    }
}

impl Broker for Script {
    fn me(&self) -> String {
        self.part("me").as_str().unwrap_or("").into()
    }

    fn soul(
        &self,
        action: &str,
        session: &str,
        encounters: Value,
        fix: Option<Dict>,
    ) -> Result<Dict> {
        self.note(
            "request",
            Dict::new()
                .with("action", action)
                .with("session", session)
                .with("encounters", encounters)
                .with("fix", fix),
        );
        let answer = self.part("answer");
        match refusal(&answer) {
            Some(error) => Err(error),
            None => answer.as_dict().cloned().ok_or(Error::Crash("soul")),
        }
    }
}

pub struct Soul {
    link: SoulLink,
    script: Arc<Script>,
}

impl Soul {
    pub fn new(client: Option<Arc<SocialClient>>, call: &Dict) -> Result<Self> {
        let script = Arc::new(Script::default());
        let broker: Arc<dyn Broker> = match client {
            Some(client) => client,
            None => script.clone(),
        };
        let text = |key: &str| call.get(key).as_str().unwrap_or("");
        let lang = Lang::load(Path::new(text("data")), text("lang"))
            .map_err(|error| Error::Storage(error.to_string()))?;
        Ok(Self {
            link: SoulLink::new(broker, script.clone(), text("session"), lang),
            script,
        })
    }

    pub fn call(&self, op: &str, call: &Dict) -> Result<Value> {
        if let Some(state) = call.get("script").as_dict() {
            *lock(&self.script.state) = state.clone();
        }
        let result = match op {
            "pulse" => {
                if call.get("rush").is_true() {
                    self.link.rush();
                }
                let coop = call.get("coop").as_dict().cloned().unwrap_or_default();
                self.link.pulse(&coop).map(|()| Value::Null)
            }
            "menu" => {
                let action = call.get("action").as_str().unwrap_or("");
                self.link
                    .menu(action, call.get("starter"), call.get("data"))
                    .map(Value::from)
            }
            "close" => self.link.close().map(|()| Value::Null),
            _ => Err(Error::Crash("op")),
        };
        let out = match result {
            Ok(value) => Dict::new().with("ok", value),
            Err(Error::Refused(reason)) => Dict::new().with("refused", reason.into_owned()),
            Err(_) => Dict::new().with("error", true),
        };
        let log: Vec<Value> = lock(&self.script.log).drain(..).collect();
        Ok(out
            .with("log", log)
            .with("notices", self.link.take_notices())
            .into())
    }
}
