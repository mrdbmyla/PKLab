use crate::crew::{Deck, Log};
use crate::social::wire;
use pklab_live::engine::{species_name, Chart};
use pklab_live::live::State;
use pklab_live::tracker::{SoulAsk, SoulEdit, SoulError, Team};
use pklab_net::soul_link::{Edit, Own, Report, Tracker};
use pklab_play::live::Glance;
use pklab_wire::error::{refuse, Error, Result};
use pklab_wire::value::{Dict, Value as Wire};
use serde_json::Value;
use std::collections::BTreeSet;
use std::sync::Weak;
use std::time::{SystemTime, UNIX_EPOCH};

pub struct Diary {
    pub deck: Weak<Deck>,
    pub glance: Glance,
    pub rom: String,
    pub log: Log,
}

fn now() -> f64 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    now.unwrap_or_default().as_secs_f64()
}

fn told(error: SoulError) -> Error {
    match error {
        SoulError::Refused(reason) => Error::Refused(reason.into()),
        SoulError::Journal(error) => Error::Storage(error.to_string()),
    }
}

fn entry(value: &Value) -> Result<Dict> {
    wire(value).map_err(|_| Error::Invalid)
}

fn team(asked: &Wire) -> Team {
    if asked.equals_str("auto") {
        return Team::Auto;
    }
    let ids = asked.as_list().unwrap_or(&[]).iter();
    let ids = ids.map(|id| id.as_str().map(Into::into));
    Team::Chosen(ids.collect::<Option<_>>().unwrap_or_default())
}

impl Diary {
    fn write<T>(&self, work: impl FnOnce(&mut State) -> Result<T>) -> Result<T> {
        self.glance.with_state(|state| {
            let is_open = self.deck.upgrade().is_some_and(|deck| !deck.is_closed());
            if is_open {
                work(state)
            } else {
                refuse("coop_soul_duo")
            }
        })
    }
}

impl Tracker for Diary {
    fn set_rules(&self, rules: Dict) {
        let no_duplicates = rules.get("dupes").truthy();
        let _ = self.write(|state| {
            state.tracker.set_soul_rules(no_duplicates);
            Ok(())
        });
    }

    fn status(&self, session: &str, report: Report) -> Result<Dict> {
        let ask = SoulAsk {
            active: report.active,
            lost: report.lost,
            kept: report.kept,
            buried: report.buried,
            starter: report.starter,
            team: report.team.map(team),
        };
        let work = |state: &mut State| {
            let found = state.tracker.soul_status(&self.rom, session, ask, now());
            entry(&found.map_err(told)?)
        };
        if report.active {
            self.write(work)
        } else {
            self.glance.with_state(work)
        }
    }

    fn edit(&self, session: &str, edit: Edit) -> Result<Option<Dict>> {
        let edit = SoulEdit {
            area: edit.area,
            kind: edit.kind.as_str(),
            identity: edit.identity.as_str(),
            label: edit.label,
        };
        self.write(|state| {
            let row = state.tracker.soul_edit(&self.rom, session, &edit, now());
            row.map_err(told)?.as_ref().map(entry).transpose()
        })
    }

    fn party(&self) -> Vec<Own> {
        let party = self
            .glance
            .with_state(|state| state.tracker.soul_party())
            .into_iter();
        let own = |(species, form)| Own {
            species: i64::from(species),
            form,
        };
        party.map(own).collect()
    }

    fn chart(&self) -> Chart {
        match self.deck.upgrade() {
            Some(deck) if deck.apart => Chart::Gen6,
            _ => Chart::Classic,
        }
    }

    fn name(&self, species: i64) -> Option<String> {
        species_name(u16::try_from(species).ok()?).map(Into::into)
    }

    fn faint(&self, identities: BTreeSet<String>) {
        let done = self.glance.faint(&identities);
        if done > 0 {
            (self.log)(&format!(
                "[Soul Link] {done} Pokémon d'un groupe perdu mis K.O."
            ));
        }
    }
}
