use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use pklab_live::engine::{species_data, Chart, TypeOverrides};
use pklab_rom::i18n::Lang;
use pklab_rom::legendary::is_legendary;
use pklab_wire::error::{refuse, Error, Result};
use pklab_wire::value::{Dict, Value};

use crate::client::{lock, CoopRequest, SocialClient};

const SYNC: Duration = Duration::from_millis(1500);
const BATCH: usize = 24;
const NOTICES: usize = 12;
const TYPES: [&str; 18] = [
    "Normal", "Combat", "Vol", "Poison", "Sol", "Roche", "Insecte", "Spectre", "Acier", "Feu",
    "Eau", "Plante", "Electrik", "Psy", "Glace", "Dragon", "Tenebres", "Fee",
];

pub trait Broker: Send + Sync {
    fn me(&self) -> String;
    fn soul(
        &self,
        action: &str,
        session: &str,
        encounters: Value,
        fix: Option<Dict>,
    ) -> Result<Dict>;
}

impl Broker for SocialClient {
    fn me(&self) -> String {
        self.seen().me.as_str().unwrap_or("").into()
    }

    fn soul(
        &self,
        action: &str,
        session: &str,
        encounters: Value,
        fix: Option<Dict>,
    ) -> Result<Dict> {
        let request = CoopRequest {
            session: Some(session),
            encounters,
            fix,
            ..CoopRequest::default()
        };
        let result = self.coop_request(&format!("coop_soul_{action}"), request)?;
        let state = result.get("soul").as_dict().cloned();
        state.ok_or(Error::Crash("soul"))
    }
}

#[derive(Default)]
pub struct Report<'a> {
    pub active: bool,
    pub lost: Vec<&'a str>,
    pub kept: Vec<&'a str>,
    pub buried: Vec<&'a str>,
    pub starter: Option<&'a str>,
    pub team: Option<&'a Value>,
}

pub struct Edit<'a> {
    pub area: &'a str,
    pub kind: &'a Value,
    pub identity: &'a Value,
    pub label: Option<&'a str>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Own {
    pub species: i64,
    pub form: u8,
}

pub trait Tracker: Send + Sync {
    fn set_rules(&self, rules: Dict);
    fn status(&self, session: &str, report: Report) -> Result<Dict>;
    fn edit(&self, session: &str, edit: Edit) -> Result<Option<Dict>>;
    fn party(&self) -> Vec<Own>;
    fn chart(&self) -> Chart;
    fn name(&self, species: i64) -> Option<String>;
    fn faint(&self, identities: BTreeSet<String>);
}

#[derive(Default)]
struct Run {
    state: Dict,
    sent: HashMap<String, Dict>,
    next_sync: Option<Instant>,
    closed: bool,
    auto_joined: bool,
    notices: VecDeque<Dict>,
    lost_seen: Option<HashSet<String>>,
    names: HashMap<String, String>,
    warned: HashSet<String>,
    warnings: Vec<String>,
}

pub struct SoulLink {
    broker: Arc<dyn Broker>,
    tracker: Arc<dyn Tracker>,
    session: String,
    lang: Lang,
    run: Mutex<Run>,
}

fn list<'a>(data: &'a Dict, key: &str) -> &'a [Value] {
    data.get(key).as_list().unwrap_or(&[])
}

fn dicts<'a>(data: &'a Dict, key: &str) -> impl Iterator<Item = &'a Dict> {
    list(data, key).iter().filter_map(Value::as_dict)
}

fn text<'a>(data: &'a Dict, key: &str) -> &'a str {
    data.get(key).as_str().unwrap_or("")
}

fn holds(value: &Value, player: &str) -> bool {
    match value {
        Value::List(players) => players.iter().any(|known| known.equals_str(player)),
        Value::Dict(players) => players.has(player),
        _ => false,
    }
}

fn plays(pair: &Dict, me: &str) -> bool {
    holds(pair.find("roster").unwrap_or(pair.get("players")), me)
}

fn team_area(area: &str) -> bool {
    area == "starter" || matches!(area.as_bytes(), [b't', b'1'..=b'6'])
}

fn known_area(area: &str) -> bool {
    let numbered = |mark: char, most: usize| {
        area.strip_prefix(mark).is_some_and(|digits| {
            (1..=most).contains(&digits.len()) && digits.bytes().all(|b| b.is_ascii_digit())
        })
    };
    team_area(area) || numbered('z', 3) || numbered('m', 4)
}

fn main_type(mon: Own, chart: Chart) -> Option<(u8, &'static str)> {
    let species = u16::try_from(mon.species).ok()?;
    let kind = species_data(species, mon.form, chart, &TypeOverrides::default())?;
    let name = TYPES.get(usize::from(kind.first).checked_sub(1)?)?;
    Some((kind.first, name))
}

impl SoulLink {
    pub fn new(
        broker: Arc<dyn Broker>,
        tracker: Arc<dyn Tracker>,
        session: &str,
        lang: Lang,
    ) -> Self {
        let none = Vec::<Value>::new();
        let state = Dict::new().with("ready", none.clone()).with("pairs", none);
        Self {
            broker,
            tracker,
            session: session.into(),
            lang,
            run: Mutex::new(Run {
                state,
                ..Run::default()
            }),
        }
    }

    fn tr(&self, text: &str) -> String {
        self.lang.lines(text)
    }

    fn mon(&self, member: &Dict) -> String {
        let species = member.get("species").as_int().unwrap_or(0);
        self.tr(&self.tracker.name(species).unwrap_or_default())
    }

    fn active(&self, run: &Run) -> bool {
        run.state.get("started").truthy() && holds(run.state.get("ready"), &self.broker.me())
    }

    fn local(&self, run: &Run, starter: Option<&str>, team: Option<&Value>) -> Result<Dict> {
        let rules = run.state.get("rules").as_dict().cloned();
        self.tracker.set_rules(rules.unwrap_or_default());
        let me = self.broker.me();
        let mut report = Report {
            active: self.active(run),
            starter,
            team,
            ..Report::default()
        };
        for pair in dicts(&run.state, "pairs").filter(|pair| plays(pair, &me)) {
            if pair.get("status").equals_str("lost") {
                report.lost.push(text(pair, "area"));
            } else {
                report.kept.push(text(pair, "area"));
            }
        }
        let buried = list(&run.state, "buried").iter();
        report.buried = buried.filter_map(Value::as_str).collect();
        let found = self.tracker.status(&self.session, report)?;
        let faint: BTreeSet<String> = list(&found, "faint")
            .iter()
            .filter_map(|id| id.as_str().map(String::from))
            .collect();
        if !faint.is_empty() {
            self.tracker.faint(faint);
        }
        Ok(found)
    }

    fn request(&self, run: &mut Run, action: &str, encounters: Value) -> Result<()> {
        run.state = self.broker.soul(action, &self.session, encounters, None)?;
        Ok(())
    }

    fn sync(&self, run: &mut Run, starter: Option<&str>, team: Option<&Value>) -> Result<()> {
        let report = self.local(run, starter, team)?;
        let mut changed: Vec<Dict> = dicts(&report, "encounters")
            .filter(|entry| {
                let sent = run.sent.get(text(entry, "area"));
                sent.is_none_or(|sent| {
                    !Value::from(sent.clone()).same(&Value::from((*entry).clone()))
                })
            })
            .cloned()
            .collect();
        if starter.is_some() || team.is_some() {
            changed.sort_by_key(|entry| !team_area(text(entry, "area")));
        }
        changed.truncate(BATCH);
        if changed.is_empty() {
            self.request(run, "state", Value::Null)?;
        } else {
            self.request(run, "sync", changed.clone().into())?;
            for entry in changed {
                run.sent.insert(text(&entry, "area").into(), entry);
            }
        }
        run.next_sync = Some(Instant::now() + SYNC);
        Ok(())
    }

    fn notice(run: &mut Run, peer: String, nickname: String, body: String) {
        if run.notices.len() == NOTICES {
            run.notices.pop_front();
        }
        run.notices.push_back(
            Dict::new()
                .with("peer", peer)
                .with("nickname", nickname)
                .with("body", body),
        );
    }

    fn loss(&self, run: &Run, pair: &Dict, me: &str) -> String {
        let none = Dict::new();
        let players = pair.get("players").as_dict().unwrap_or(&none);
        let mut parts = Vec::new();
        for (peer, member) in players.iter() {
            let Some(member) = member.as_dict() else {
                continue;
            };
            let text = match (text(member, "status"), peer == me) {
                ("dead", true) => "Tu as perdu {mon}",
                ("dead", false) => "{who} a perdu {mon}",
                ("miss", true) => "Tu as raté ta capture",
                ("miss", false) => "{who} a raté sa capture",
                _ => continue,
            };
            let who = run.names.get(peer).filter(|name| !name.is_empty());
            let who = who.map_or_else(|| self.tr("Un joueur"), String::clone);
            parts.push(fill(
                &self.tr(text),
                &[("{who}", &who), ("{mon}", &self.mon(member))],
            ));
        }
        let mut body = if parts.is_empty() {
            self.tr("Groupe perdu")
        } else {
            parts.join(", ")
        };
        let mine = players.get(me).as_dict();
        if let Some(mine) = mine.filter(|mine| mine.get("status").equals_str("alive")) {
            body += " : ";
            body += &fill(
                &self.tr("ton {mon} est K.O."),
                &[("{mon}", &self.mon(mine))],
            );
        }
        body
    }

    fn lost(run: &Run, me: &str) -> Vec<Dict> {
        dicts(&run.state, "pairs")
            .filter(|pair| pair.get("status").equals_str("lost") && plays(pair, me))
            .cloned()
            .collect()
    }

    fn announce(&self, run: &mut Run) {
        let me = self.broker.me();
        let lost = Self::lost(run, &me);
        if let Some(seen) = run.lost_seen.take() {
            for pair in &lost {
                let area = text(pair, "area");
                if seen.contains(area) {
                    continue;
                }
                let label = self.tr(if area == "starter" {
                    "Starters"
                } else {
                    text(pair, "label")
                });
                let body = self.loss(run, pair, &me);
                let nickname = format!("Soul Link · {label}");
                Self::notice(run, format!("soul:{area}"), nickname, body);
            }
        }
        run.lost_seen = Some(lost.iter().map(|pair| text(pair, "area").into()).collect());
    }

    fn check_rules(&self, run: &mut Run) {
        let party = self.tracker.party();
        let names = |mons: &[i64]| {
            let names = mons.iter().map(|species| {
                let name = self.tracker.name(*species).filter(|name| !name.is_empty());
                self.tr(&name.unwrap_or_else(|| species.to_string()))
            });
            names.collect::<Vec<_>>().join(", ")
        };
        let rule = |key| {
            run.state
                .get("rules")
                .as_dict()
                .is_some_and(|rules| rules.get(key).truthy())
        };
        let mut found = Vec::new();
        if rule("legend") {
            let legends = party.iter().map(|mon| mon.species);
            let legends = legends.filter(|species| is_legendary(*species));
            let legends: Vec<i64> = legends.collect();
            if legends.len() > 1 {
                let line = self.tr("{count} légendaires dans ton équipe ({mons}) : 1 maximum.");
                let count = legends.len().to_string();
                found.push((
                    "legend".to_string(),
                    fill(&line, &[("{count}", &count), ("{mons}", &names(&legends))]),
                ));
            }
        }
        if rule("types") {
            let mut groups: Vec<((u8, &str), Vec<i64>)> = Vec::new();
            let chart = self.tracker.chart();
            for mon in &party {
                let Some(kind) = main_type(*mon, chart) else {
                    continue;
                };
                match groups.iter_mut().find(|(known, _)| *known == kind) {
                    Some((_, group)) => group.push(mon.species),
                    None => groups.push((kind, vec![mon.species])),
                }
            }
            for ((number, kind), group) in groups.iter().filter(|(_, group)| group.len() > 1) {
                let line = self.tr("Type principal {kind} en double dans ton équipe : {mons}.");
                let names = names(group);
                found.push((
                    format!("types:{number}"),
                    fill(&line, &[("{kind}", &self.tr(kind)), ("{mons}", &names)]),
                ));
            }
        }
        let nickname = format!("Soul Link · {}", self.tr("Règle"));
        for (key, body) in &found {
            if !run.warned.contains(key) {
                Self::notice(run, format!("rule:{key}"), nickname.clone(), body.clone());
            }
        }
        run.warned = found.iter().map(|(key, _)| key.clone()).collect();
        run.warnings = found.into_iter().map(|(_, text)| text).collect();
    }

    pub fn pulse(&self, coop: &Dict) -> Result<()> {
        let mut guard = lock(&self.run);
        let run = &mut *guard;
        if run.closed {
            return Ok(());
        }
        let me = self.broker.me();
        for (peer, member) in coop
            .get("members")
            .as_dict()
            .into_iter()
            .flat_map(Dict::iter)
        {
            let member = member.as_dict();
            if let Some(name) = member.map(|member| text(member, "nickname")) {
                if !name.is_empty() {
                    run.names.insert(peer.into(), name.into());
                }
            }
        }
        if let Some(rules) = coop.get("soulRules").as_dict() {
            run.state.set("rules", rules.clone());
        }
        let mut ready = Value::from(list(coop, "soulReady").to_vec());
        let mut started = coop.get("soulStarted").truthy();
        if coop.get("soulPlanned").truthy() && !holds(&ready, &me) && !run.auto_joined {
            run.auto_joined = true;
            self.request(run, "join", Value::Null)?;
            if let Some(found) = run.state.find("ready") {
                ready = found.clone();
            }
            started = run.state.get("started").truthy();
        }
        if holds(&ready, &me) {
            if run.next_sync.is_some_and(|next| Instant::now() < next) {
                return Ok(());
            }
            run.state.set("ready", ready);
            if started || run.state.get("started").truthy() {
                self.sync(run, None, None)?;
            } else {
                self.request(run, "state", Value::Null)?;
                run.next_sync = Some(Instant::now() + SYNC);
            }
            self.local(run, None, None)?;
            if self.active(run) {
                self.announce(run);
                self.check_rules(run);
            }
        } else if self.active(run) {
            let none = Vec::<Value>::new();
            run.state = Dict::new().with("ready", ready).with("pairs", none);
            self.local(run, None, None)?;
        }
        Ok(())
    }

    fn fix(&self, run: &mut Run, data: &Value) -> Result<()> {
        let none = Dict::new();
        let data = data.as_dict().unwrap_or(&none);
        let area = text(data, "area");
        if !self.active(run) || !known_area(area) {
            return refuse("coop_soul_fix");
        }
        let send = |run: &mut Run, fix: Dict| {
            run.state = self
                .broker
                .soul("fix", &self.session, Value::Null, Some(fix))?;
            Ok::<(), Error>(())
        };
        if data.get("kind").equals_str("bury") {
            send(run, Dict::new().with("area", area).with("bury", true))?;
            run.sent.remove(area);
            return Ok(());
        }
        let edit = Edit {
            area,
            kind: data.get("kind"),
            identity: data.get("identity"),
            label: data.get("label").as_str(),
        };
        match self.tracker.edit(&self.session, edit)? {
            None => {
                send(run, Dict::new().with("area", area).with("clear", true))?;
                run.sent.remove(area);
            }
            Some(entry) => {
                send(run, entry.clone())?;
                run.sent.insert(area.into(), entry);
            }
        }
        Ok(())
    }

    fn named(&self, mon: &Dict) -> Dict {
        let species = mon.get("species").as_int().unwrap_or(0);
        mon.clone().with("name", self.tracker.name(species))
    }

    pub fn menu(&self, action: &str, starter: &Value, data: &Value) -> Result<Dict> {
        let mut guard = lock(&self.run);
        let run = &mut *guard;
        if run.closed {
            return refuse("coop_soul_duo");
        }
        let start = if matches!(action, "join" | "leave") {
            action
        } else {
            "state"
        };
        self.request(run, start, Value::Null)?;
        match action {
            "starter" => {
                let starter = starter.as_str().filter(|_| self.active(run));
                if starter.is_none() {
                    return refuse("coop_soul_starter");
                }
                self.sync(run, starter, None)?;
            }
            "team" => {
                let team = data.as_dict().map(|data| data.get("team"));
                let team = team.filter(|team| {
                    self.active(run) && (team.equals_str("auto") || team.as_list().is_some())
                });
                if team.is_none() {
                    return refuse("coop_soul_team");
                }
                self.sync(run, None, team)?;
            }
            "fix" => self.fix(run, data)?,
            _ => {}
        }
        let local = self.local(run, None, None)?;
        if run.lost_seen.is_none() && self.active(run) {
            let lost = Self::lost(run, &self.broker.me());
            run.lost_seen = Some(lost.iter().map(|pair| text(pair, "area").into()).collect());
        }
        let mut pairs = Vec::new();
        for pair in dicts(&run.state, "pairs") {
            let mut players = Dict::new();
            let known = pair.get("players").as_dict();
            for (peer, member) in known.into_iter().flat_map(Dict::iter) {
                let member = member.as_dict().ok_or(Error::Crash("member"))?;
                players.set(peer, self.named(member));
            }
            pairs.push(pair.clone().with("players", players));
        }
        let mons = |key| -> Vec<Dict> { dicts(&local, key).map(|mon| self.named(mon)).collect() };
        let free = local.get("teamFree").as_int().unwrap_or(0);
        let state = run.state.clone();
        let soul = state
            .with("pairs", pairs)
            .with("starter", local.get("starter").clone())
            .with("starters", mons("starters"))
            .with("party", mons("party"))
            .with("teamFree", free)
            .with("warnings", run.warnings.clone());
        Ok(Dict::new().with("soul", soul))
    }

    pub fn take_notices(&self) -> Vec<Dict> {
        lock(&self.run).notices.drain(..).collect()
    }

    #[cfg(feature = "horloge-essai")]
    pub fn rush(&self) {
        lock(&self.run).next_sync = None;
    }

    pub fn close(&self) -> Result<()> {
        let mut run = lock(&self.run);
        run.closed = true;
        let report = Report::default();
        self.tracker.status(&self.session, report).map(|_| ())
    }
}

fn fill(line: &str, parts: &[(&str, &str)]) -> String {
    let mut out = String::new();
    let mut rest = line;
    while let Some(start) = rest.find('{') {
        let (before, tail) = rest.split_at(start);
        out += before;
        match parts.iter().find(|(key, _)| tail.starts_with(key)) {
            Some((key, value)) => {
                out += value;
                rest = &tail[key.len()..];
            }
            None => {
                out.push('{');
                rest = &tail[1..];
            }
        }
    }
    out + rest
}
