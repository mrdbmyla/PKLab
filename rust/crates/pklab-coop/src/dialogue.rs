use std::collections::{HashMap, VecDeque};

use pklab_net::text::py_str;
use pklab_wire::text::strip;
use pklab_wire::unicode::is_space;
use pklab_wire::value::{Dict, Value};

use crate::talk::Friend;
use crate::textwrap::wrap;

pub const BATTLE_GROUP: &str = "battle_group";
pub const BATTLE_GROUP_LABEL: &str = "Tchat du combat";
pub const MAX_MONEY: i64 = 9_999_999;
pub const MAX_DRAFT: usize = 160;
const MAX_COUNT: i64 = 99;
const MAX_STEP: i64 = 1_000_000;
const ROWS: usize = 4;
const LOST_CHAT: &str = "Discussion indisponible.";
const LOST_TRADE: &str = "L’échange n’a pas pu être traité.";

pub const QUICK_MESSAGES: [&str; 6] = [
    "Salut !",
    "On fait un échange ?",
    "Suis-moi !",
    "Attends-moi ici.",
    "Merci !",
    "À bientôt !",
];

pub const CHARACTER_SETS: [&str; 7] = [
    "abcdef",
    "ghijkl",
    "mnopqr",
    "stuvwxyz",
    "àâçéèêëîïôùûü",
    "0123456789",
    "!?,.’-♥",
];

const HIDDEN: [(u32, u32); 22] = [
    (0xad, 0xad),
    (0x600, 0x605),
    (0x61c, 0x61c),
    (0x6dd, 0x6dd),
    (0x70f, 0x70f),
    (0x890, 0x891),
    (0x8e2, 0x8e2),
    (0x180e, 0x180e),
    (0x200b, 0x200f),
    (0x2028, 0x202e),
    (0x2060, 0x206f),
    (0xe000, 0xf8ff),
    (0xfeff, 0xfeff),
    (0xfff9, 0xfffb),
    (0x110bd, 0x110bd),
    (0x110cd, 0x110cd),
    (0x13430, 0x1343f),
    (0x1bca0, 0x1bca3),
    (0x1d173, 0x1d17a),
    (0xe0001, 0xe0001),
    (0xe0020, 0xe007f),
    (0xf0000, 0x10ffff),
];

fn known_error(code: &str) -> Option<&'static str> {
    Some(match code {
        "slow_down" => "Attends un instant avant de renvoyer un message.",
        "private_friend_required" => "Cette discussion est réservée aux amis.",
        "coop_trade_busy" => "Reviens sur la carte pour poursuivre.",
        "coop_trade_live_field" => "Reviens sur la carte, hors combat et hors sauvegarde.",
        "coop_trade_live_save" => "Sauvegarde dans le jeu, puis confirme à nouveau.",
        "coop_trade_changed" => "L’offre a changé. Vérifie les deux propositions.",
        "coop_trade_empty" => "Un joueur doit faire une offre.",
        "coop_trade_bad_money" => "Vérifie le solde de départ ou la place dans le portefeuille.",
        "coop_trade_last_pokemon" => "Garde au moins un Pokémon valide et en état de combattre.",
        "coop_trade_no_space" => "Ton équipe et tes boîtes sont pleines.",
        "coop_trade_bad_item" => "Vérifie la quantité et la place dans le sac.",
        "coop_trade_bad_save" => "Sauvegarde dans le jeu avant de confirmer l’échange.",
        "coop_trade_save_changed" => "La sauvegarde a changé. L’échange préparé est conservé.",
        "coop_trade_unavailable" => "Cet échange est indisponible.",
        "unavailable" => "Connexion coupée. Réessaie.",
        "battle_group_unavailable" => "Le tchat du combat est indisponible.",
        _ => return None,
    })
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum View {
    #[default]
    Talk,
    Chat,
    Phrases,
    Compose,
    Letters,
    History,
    Message,
    Trade,
    Inventory,
    Party,
    Box,
    Items,
    Quantity,
    Money,
}

impl View {
    fn is_chat(self) -> bool {
        matches!(
            self,
            Self::Chat
                | Self::Phrases
                | Self::Compose
                | Self::Letters
                | Self::History
                | Self::Message
        )
    }

    fn previous(self) -> Option<Self> {
        Some(match self {
            Self::Party | Self::Box | Self::Items | Self::Money => Self::Inventory,
            Self::Quantity => Self::Items,
            Self::Inventory => Self::Trade,
            Self::Chat => Self::Talk,
            Self::Phrases | Self::Compose | Self::History => Self::Chat,
            Self::Letters => Self::Compose,
            Self::Message => Self::History,
            Self::Talk | Self::Trade => return None,
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Action {
    Go(View),
    Close,
    Invitation,
    Begin,
    Cancel,
    Prepare,
    Load,
    Money,
    MoneyStep,
    MaxMoney,
    Pay(i64),
    OfferMoney,
    Count(i64),
    OfferItem,
    Erase,
    Send(String),
    Letters(&'static str),
    Letter(char),
    Message(usize),
    Page(bool),
    Select(usize),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Content {
    pub title: String,
    pub subtitle: String,
    pub lines: Vec<String>,
    pub rows: Vec<String>,
    pub selected: usize,
    pub pages: (bool, bool),
}

#[derive(Clone, Debug)]
pub struct Request {
    pub id: u64,
    pub kind: &'static str,
    pub peer: Option<String>,
    pub data: Dict,
}

pub type Answer = Result<Value, String>;

struct Job {
    id: u64,
    kind: &'static str,
    friend: Friend,
    answer: Option<Answer>,
}

#[derive(Default)]
struct Pages {
    author: String,
    pages: Vec<Vec<String>>,
    at: usize,
}

type Rows = Vec<(String, Action)>;

#[derive(Default)]
pub struct Dialogue {
    pub may_lock: bool,
    pub may_chat: bool,
    requests: VecDeque<Request>,
    next_id: u64,
    direct_chat: bool,
    job: Option<Job>,
    queued: Option<(&'static str, Dict)>,
    active: Option<Friend>,
    trade: Option<Dict>,
    view: View,
    actions: Vec<Action>,
    inventory: Dict,
    messages: Vec<(String, String)>,
    draft: String,
    letters: &'static str,
    message: Pages,
    item: Dict,
    quantity: i64,
    money_step: i64,
    index: usize,
    offset: usize,
    error: String,
    evolution: String,
    next_poll: f64,
    invitations: HashMap<String, (Dict, f64)>,
    probe_index: usize,
    next_probe: f64,
    shown: Option<Content>,
    fresh: bool,
}

fn text(value: Option<&Value>) -> String {
    match value {
        None => String::new(),
        Some(Value::Odd(points)) => points
            .iter()
            .map(|&point| char::from_u32(point).unwrap_or(char::REPLACEMENT_CHARACTER))
            .collect(),
        Some(value) => py_str(value),
    }
}

fn list(value: &Value) -> &[Value] {
    value.as_list().unwrap_or_default()
}

fn whole(value: &Value) -> i64 {
    match value {
        Value::Int(value) => *value,
        Value::Bool(value) => i64::from(*value),
        Value::Float(value) => *value as i64,
        Value::Big(digits) if digits.starts_with('-') => i64::MIN,
        Value::Big(_) => i64::MAX,
        _ => 0,
    }
}

fn grouped(digits: &str) -> String {
    let (sign, digits) = match digits.strip_prefix('-') {
        Some(digits) => ("-", digits),
        None => ("", digits),
    };
    let mut out = String::from(sign);
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            out.push(' ');
        }
        out.push(digit);
    }
    out
}

fn amount(value: &Value) -> String {
    match value {
        Value::Big(digits) => grouped(digits),
        _ => grouped(&whole(value).to_string()),
    }
}

fn contains(value: &Value, key: &Value) -> bool {
    match (value, key) {
        (Value::Dict(dict), Value::Str(key)) => dict.has(key),
        (Value::List(items), _) => items.iter().any(|item| item.same(key)),
        (Value::Str(text), Value::Str(key)) => text.contains(key.as_str()),
        _ => false,
    }
}

fn offer<'a>(trade: &'a Dict, who: Option<&str>) -> Option<&'a Dict> {
    let found = trade.get("offers").as_dict()?.get(who?).as_dict()?;
    (!found.is_empty()).then_some(found)
}

fn label(offer: Option<&Dict>, kind: Option<&str>) -> String {
    let Some(offer) = offer else {
        return "—".into();
    };
    let mut label = text(offer.find("name"));
    if kind.or(offer.get("kind").as_str()) == Some("item") {
        label += &format!(" ×{}", text(offer.find("count")));
    } else if offer.get("shiny").truthy() {
        label += " ✦";
    }
    label
}

fn notifies(trade: &Dict, peer: &str) -> bool {
    let inviter = trade.get("inviter");
    let offers = trade.get("offers");
    trade.get("phase").equals_str("open")
        && (inviter.equals_str(peer)
            || inviter.is_null()
                && contains(offers, &Value::from(peer))
                && !contains(offers, trade.get("me")))
}

pub fn is_printable(c: char) -> bool {
    let point = c as u32;
    c == ' '
        || !(c.is_control()
            || is_space(c)
            || HIDDEN
                .iter()
                .any(|(low, high)| (low..=high).contains(&&point)))
}

fn is_state(kind: &str) -> bool {
    kind.ends_with("state")
}

fn row(label: &str, action: Action) -> (String, Action) {
    (label.to_string(), action)
}

impl Dialogue {
    pub fn new() -> Self {
        Self {
            quantity: 1,
            money_step: 1,
            ..Self::default()
        }
    }

    pub fn active(&self) -> Option<&Friend> {
        self.active.as_ref()
    }

    pub fn view(&self) -> View {
        self.view
    }

    pub fn draft(&self) -> &str {
        &self.draft
    }

    pub fn invitation(&self, peer: &str) -> Option<&Dict> {
        self.invitations.get(peer).map(|(trade, _)| trade)
    }

    pub fn open(&mut self, friend: Friend, trade: Option<Dict>, chat: bool) -> bool {
        if self.active.is_none() {
            if !(if chat { self.may_chat } else { self.may_lock }) {
                return false;
            }
        } else if chat && self.direct_chat {
            self.job = None;
            self.queued = None;
        } else if trade.is_none() || self.view != View::Talk && !self.view.is_chat() {
            return false;
        } else if self.direct_chat {
            self.close();
            if !self.may_lock {
                return false;
            }
        } else {
            self.queued = None;
        }
        self.view = match (chat, &trade) {
            (true, _) => View::Chat,
            (false, None) => View::Talk,
            (false, Some(_)) => View::Trade,
        };
        self.active = Some(friend);
        self.trade = trade;
        self.direct_chat = chat;
        self.messages.clear();
        self.draft.clear();
        self.error.clear();
        self.evolution.clear();
        self.next_poll = 0.0;
        self.top();
        true
    }

    pub fn resume(&mut self, draft: String) {
        self.draft = draft;
        self.fresh = false;
    }

    pub fn compose(&mut self) {
        self.go(View::Compose);
    }

    pub fn close(&mut self) {
        self.active = None;
        self.job = None;
        self.queued = None;
        self.fresh = false;
    }

    fn top(&mut self) {
        self.index = 0;
        self.offset = 0;
        self.fresh = false;
    }

    fn go(&mut self, view: View) {
        self.view = view;
        self.top();
    }

    pub fn ask(&mut self, kind: &'static str, peer: Option<String>, data: Dict) -> u64 {
        self.next_id += 1;
        self.requests.push_back(Request {
            id: self.next_id,
            kind,
            peer,
            data,
        });
        self.next_id
    }

    pub fn take_request(&mut self) -> Option<Request> {
        self.requests.pop_front()
    }

    pub fn answer(&mut self, id: u64, result: Answer) {
        if let Some(job) = self.job.as_mut().filter(|job| job.id == id) {
            job.answer = Some(result);
        }
    }

    fn submit(&mut self, kind: &'static str, data: Dict) {
        if let Some(friend) = self.active.clone() {
            self.submit_to(kind, friend, data);
        }
    }

    fn submit_to(&mut self, kind: &'static str, friend: Friend, data: Dict) {
        self.fresh = false;
        if let Some(job) = &self.job {
            if is_state(job.kind) && kind != job.kind {
                self.queued = Some((kind, data));
            }
            return;
        }
        let asked = kind.strip_prefix("probe_").unwrap_or(kind);
        let id = self.ask(asked, Some(friend.0.clone()), data);
        self.job = Some(Job {
            id,
            kind,
            friend,
            answer: None,
        });
    }

    pub fn tick(&mut self, now: f64, participants: &[Friend]) {
        let present = |peer: &str| participants.iter().any(|(found, _)| found == peer);
        let known = self.invitations.len();
        self.invitations
            .retain(|peer, (_, deadline)| present(peer) && now < *deadline);
        self.fresh &= known == self.invitations.len();
        if let Some(job) = self.job.take_if(|job| job.answer.is_some()) {
            self.fresh = false;
            let probe = job.kind == "probe_state";
            let chat = job.kind.starts_with("chat_");
            let here = present(&job.friend.0);
            self.receive(job, now, here);
            if probe {
                self.next_probe = now + 0.9;
            } else {
                self.next_poll = now + if chat { 1.7 } else { 0.65 };
            }
        }
        if self.job.is_none() {
            if let Some((kind, data)) = self.queued.take() {
                self.submit(kind, data);
            }
        }
        if self.job.is_some() {
            return;
        }
        let polling = self.active.is_some() && now >= self.next_poll;
        if polling && self.view == View::Trade {
            self.submit("state", Dict::new());
        } else if !participants.is_empty() && now >= self.next_probe {
            let asked = participants.get(self.probe_index % participants.len());
            if let Some(friend) = asked.cloned() {
                self.submit_to("probe_state", friend, Dict::new());
            }
            self.probe_index = self.probe_index.wrapping_add(1);
        } else if polling && self.view == View::Chat {
            self.submit("chat_state", Dict::new());
        }
    }

    fn receive(&mut self, job: Job, now: f64, here: bool) {
        let chat = job.kind.starts_with("chat_");
        let result = match job.answer {
            Some(Ok(Value::Dict(result))) => result,
            _ if job.kind == "probe_state" => return,
            answer => {
                let known = match &answer {
                    Some(Err(code)) => known_error(code),
                    _ => None,
                };
                let lost = if chat { LOST_CHAT } else { LOST_TRADE };
                self.error = known.unwrap_or(lost).to_string();
                return;
            }
        };
        let peer = &job.friend.0;
        let trade = result.get("trade").as_dict().filter(|t| !t.is_empty());
        if job.kind == "probe_state" {
            match trade.filter(|trade| here && notifies(trade, peer)) {
                Some(trade) => {
                    let kept = (trade.clone(), now + 15.0);
                    self.invitations.insert(peer.clone(), kept);
                }
                None => {
                    self.invitations.remove(peer);
                }
            }
            return;
        }
        if self.active.as_ref() != Some(&job.friend) {
            return;
        }
        if !is_state(job.kind) || chat && self.error == LOST_CHAT {
            self.error.clear();
        }
        if chat {
            self.messages = list(result.get("messages"))
                .iter()
                .filter_map(Value::as_dict)
                .map(|found| (text(found.find("nickname")), text(found.find("body"))))
                .collect();
            if job.kind == "chat_send" && self.view.is_chat() {
                self.draft.clear();
                self.view = View::Chat;
            }
        } else if job.kind == "inventory" {
            self.inventory = result;
            self.view = View::Inventory;
        } else {
            if !trade.is_some_and(|trade| trade.get("phase").equals_str("open")) {
                self.invitations.remove(peer);
            }
            let evolution = trade.map(|trade| trade.get("evolution"));
            if let Some(evolution) = evolution.filter(|found| found.truthy()) {
                let name = evolution.as_dict().and_then(|found| found.find("name"));
                self.evolution = text(name.filter(|name| name.truthy()));
            }
            self.trade = trade.cloned();
            if job.kind != "state" {
                self.view = View::Trade;
            }
        }
        if !is_state(job.kind) {
            self.top();
        }
    }

    pub fn screen(&mut self) -> Option<&Content> {
        if !self.fresh {
            self.shown = self.active.clone().map(|friend| self.build(&friend));
            self.fresh = true;
        }
        self.shown.as_ref()
    }

    fn build(&mut self, (peer, title): &Friend) -> Content {
        let (subtitle, mut lines, mut rows) = self.page(peer, title);
        if matches!(self.view, View::Talk | View::Chat) && self.invitations.contains_key(peer) {
            rows.insert(0, row("Voir la demande d’échange", Action::Invitation));
        }
        let waiting = self.job.as_ref().is_some_and(|job| !is_state(job.kind));
        if !self.error.is_empty() {
            lines.push(self.error.clone());
        } else if self.queued.is_some() || waiting {
            lines.push("Un instant…".into());
        }
        self.index = self.index.min(rows.len().saturating_sub(1));
        self.offset = self
            .offset
            .max(self.index.saturating_sub(ROWS - 1))
            .min(self.index);
        let pages = (self.offset > 0, self.offset + ROWS < rows.len());
        let (labels, actions): (Vec<_>, Vec<_>) = rows.into_iter().unzip();
        self.actions = actions;
        Content {
            title: title.clone(),
            subtitle,
            lines,
            rows: labels.into_iter().skip(self.offset).take(ROWS).collect(),
            selected: self.index - self.offset,
            pages,
        }
    }

    fn page(&self, peer: &str, title: &str) -> (String, Vec<String>, Rows) {
        use Action::{Close, Count, Go, Letter, Pay};
        let back = |view| row("Retour", Go(view));
        let drafted = || {
            let count = self.draft.chars().count();
            let shown: String = self.draft.chars().skip(count.saturating_sub(38)).collect();
            vec![shown + "▏"]
        };
        let said = |(author, body): &(String, String)| format!("{author} · {body}");
        let mut lines = Vec::new();
        let (subtitle, rows) = match self.view {
            View::Talk => {
                lines.push("Qu’est-ce qu’on fait ?".into());
                let rows = vec![
                    row("Proposer un échange", Action::Begin),
                    row("Discuter", Go(View::Chat)),
                    row("À plus tard", Close),
                ];
                (format!("Tu t’approches de {title}."), rows)
            }
            View::Chat => {
                let skipped = self.messages.len().saturating_sub(2);
                lines.extend(self.messages.iter().skip(skipped).map(said));
                let rows = vec![
                    row("Phrase rapide", Go(View::Phrases)),
                    row("Écrire un message", Go(View::Compose)),
                    row("Lire les messages", Go(View::History)),
                    if self.direct_chat {
                        row("Fermer", Close)
                    } else {
                        back(View::Talk)
                    },
                ];
                let subtitle = if peer == BATTLE_GROUP {
                    "Tous les spectateurs".into()
                } else {
                    format!("Discussion avec {title}")
                };
                (subtitle, rows)
            }
            View::Phrases => {
                let sent = |phrase: &&str| row(phrase, Action::Send(phrase.to_string()));
                let mut rows: Rows = QUICK_MESSAGES.iter().map(sent).collect();
                rows.push(back(View::Chat));
                ("Choisis une phrase".into(), rows)
            }
            View::Compose => {
                lines = drafted();
                let mut rows = Vec::new();
                if !strip(&self.draft).is_empty() {
                    rows.push(row("Envoyer", Action::Send(self.draft.clone())));
                }
                for letters in CHARACTER_SETS {
                    let ends = letters.chars().next().zip(letters.chars().next_back());
                    if let Some((first, last)) = ends {
                        rows.push((format!("{first} – {last}"), Action::Letters(letters)));
                    }
                }
                rows.push(row("Espace", Letter(' ')));
                rows.push(row("Effacer", Action::Erase));
                rows.push(back(View::Chat));
                ("Écris ton message · Entrée pour envoyer".into(), rows)
            }
            View::Letters => {
                lines = drafted();
                let typed = |letter: char| (letter.to_string(), Letter(letter));
                let mut rows: Rows = self.letters.chars().map(typed).collect();
                rows.push(back(View::Compose));
                ("Choisis un caractère".into(), rows)
            }
            View::History => {
                let read = |(index, found)| (said(found), Action::Message(index));
                let mut rows: Rows = self.messages.iter().enumerate().rev().map(read).collect();
                rows.push(back(View::Chat));
                ("Messages reçus et envoyés".into(), rows)
            }
            View::Message => {
                let Pages { author, pages, at } = &self.message;
                lines.extend(pages.get(*at).into_iter().flatten().cloned());
                let mut rows = Vec::new();
                if at + 1 < pages.len() {
                    rows.push(row("Suite", Action::Page(true)));
                }
                if *at > 0 {
                    rows.push(row("Page précédente", Action::Page(false)));
                }
                rows.push(back(View::History));
                (author.clone(), rows)
            }
            View::Inventory => {
                let mut rows = vec![
                    row("Un Pokémon de l’équipe", Go(View::Party)),
                    row("Un Pokémon du PC", Go(View::Box)),
                    row("Des objets du sac", Go(View::Items)),
                    back(View::Trade),
                ];
                if whole(self.inventory.get("money")) > 0 {
                    rows.insert(3, row("Des Pokédollars", Action::Money));
                }
                ("Que veux-tu offrir ?".into(), rows)
            }
            View::Money => {
                let chosen = grouped(&self.quantity.to_string());
                let step = grouped(&self.money_step.to_string());
                lines.push(format!("Montant : {chosen} ₽"));
                lines.push(format!(
                    "Disponible : {} ₽",
                    amount(self.inventory.get("money"))
                ));
                let rows = vec![
                    row("Offrir", Action::OfferMoney),
                    (format!("Pas de {step} ₽"), Action::MoneyStep),
                    row("Diminuer", Pay(-1)),
                    row("Augmenter", Pay(1)),
                    row("Montant maximal", Action::MaxMoney),
                    back(View::Inventory),
                ];
                ("Proposer des Pokédollars".into(), rows)
            }
            View::Party | View::Box | View::Items => {
                let (subtitle, kind) = match self.view {
                    View::Party => ("Ton équipe", "pokemon"),
                    View::Box => ("Ton PC", "pokemon"),
                    _ => ("Ton sac", "item"),
                };
                let named = |(at, found)| (label(Some(found), Some(kind)), Action::Select(at));
                let mut rows: Rows = self.goods().enumerate().map(named).collect();
                rows.push(back(View::Inventory));
                (subtitle.into(), rows)
            }
            View::Quantity => {
                lines.push(format!("Quantité : {}", self.quantity));
                let rows = vec![
                    row("Diminuer", Count(-1)),
                    row("Augmenter", Count(1)),
                    row("Proposer", Action::OfferItem),
                    back(View::Items),
                ];
                (text(self.item.find("name")), rows)
            }
            View::Trade => match self.trade.as_ref().filter(|trade| !trade.is_empty()) {
                Some(trade) => return self.trade_page(trade, peer, title),
                None => {
                    let rows = vec![
                        row("Proposer un échange", Action::Begin),
                        row("Fermer", Close),
                    ];
                    ("Que veux-tu faire ?".into(), rows)
                }
            },
        };
        (subtitle, lines, rows)
    }

    fn trade_page(&self, trade: &Dict, peer: &str, title: &str) -> (String, Vec<String>, Rows) {
        let me = trade.get("me");
        let mine = offer(trade, me.as_str());
        let theirs = offer(trade, Some(peer));
        let phase = trade.get("phase").as_str().unwrap_or_default();
        let ready = trade.get("ready");
        let is_ready = contains(ready, me);
        let mut subtitle = String::from("Échange");
        let mut lines = vec![
            format!("Toi : {}", label(mine, None)),
            format!("{title} : {}", label(theirs, None)),
        ];
        if phase == "open" && mine.is_none() && trade.get("inviter").equals_str(peer) {
            if let Some(theirs) = theirs {
                let offered = if theirs.get("kind").equals_str("money") {
                    text(theirs.find("name")).replace(" ₽", " Pokédollars")
                } else {
                    label(Some(theirs), None)
                };
                subtitle = format!("{title} t’offre {offered}.");
                lines = vec!["Tu veux accepter son don ?".into()];
            } else {
                subtitle = format!("{title} veut faire un échange.");
                lines = vec!["Tu veux regarder son offre ?".into()];
            }
        }
        if !self.evolution.is_empty() {
            lines.push(format!("Évolution : {}", self.evolution));
        }
        if trade.get("liveApplied").truthy() {
            lines.push("Échange reçu. Sauvegarde dans le jeu.".into());
        } else if phase == "done" {
            lines.push("Échange terminé !".into());
        } else if phase == "cancelled" {
            lines.push("Échange annulé.".into());
        } else if is_ready {
            lines.push("En attente de ton ami…".into());
        }
        let mut rows = Vec::new();
        if phase == "open" {
            if !ready.truthy() {
                rows.push(row("Choisir mon offre", Action::Load));
            }
            let confirm = match (mine, theirs) {
                (Some(_), Some(_)) => Some("Confirmer l’échange"),
                (None, Some(_)) => Some("Accepter le don"),
                (Some(_), None) => Some("Confirmer le don"),
                (None, None) => None,
            };
            if let Some(confirm) = confirm.filter(|_| !is_ready) {
                rows.push(row(confirm, Action::Prepare));
            }
            rows.push(row("Annuler l’échange", Action::Cancel));
        } else if matches!(phase, "done" | "cancelled") {
            rows.push(row("Nouvel échange", Action::Begin));
        }
        rows.push(row("Fermer", Action::Close));
        (subtitle, lines, rows)
    }

    fn goods(&self) -> impl Iterator<Item = &Dict> {
        let (key, prefix) = match self.view {
            View::Items => ("items", None),
            View::Party => ("pokemon", Some("p:")),
            _ => ("pokemon", Some("b:")),
        };
        list(self.inventory.get(key))
            .iter()
            .filter_map(Value::as_dict)
            .filter(move |found| {
                prefix.is_none_or(|prefix| {
                    let slot = found.get("slot").as_str();
                    slot.is_some_and(|slot| slot.starts_with(prefix))
                })
            })
    }

    pub fn type_character(&mut self, letter: char) {
        if self.view != View::Compose || self.active.is_none() {
            return;
        }
        match letter {
            '\r' => {
                if !strip(&self.draft).is_empty() {
                    self.send(&self.draft.clone());
                }
            }
            '\x1b' => self.back(),
            '\x08' => self.erase(),
            _ if is_printable(letter) => self.write(letter),
            _ => {}
        }
    }

    fn write(&mut self, letter: char) {
        if self.draft.chars().count() < MAX_DRAFT {
            self.draft.push(letter);
            self.fresh = false;
        }
    }

    fn erase(&mut self) {
        self.draft.pop();
        self.fresh = false;
    }

    fn send(&mut self, body: &str) {
        self.submit("chat_send", Dict::new().with("body", strip(body)));
    }

    pub fn nudge(&mut self, step: i64) -> bool {
        match self.view {
            View::Money => self.adjust_money(step),
            View::Quantity => self.adjust_count(step),
            _ => return false,
        }
        true
    }

    pub fn adjust_money(&mut self, step: i64) {
        let most = whole(self.inventory.get("money")).min(MAX_MONEY);
        let wanted = self.quantity.saturating_add(step * self.money_step);
        self.quantity = wanted.max(1).min(most);
        self.fresh = false;
    }

    fn adjust_count(&mut self, step: i64) {
        let most = whole(self.item.get("count")).min(MAX_COUNT);
        self.quantity = self.quantity.saturating_add(step).max(1).min(most);
        self.fresh = false;
    }

    pub fn scroll(&mut self, step: isize) {
        self.screen();
        if let Some(last) = self.actions.len().checked_sub(1) {
            self.index = self.index.saturating_add_signed(step).min(last);
            self.fresh = false;
        }
    }

    pub fn back(&mut self) {
        match self.view.previous() {
            Some(_) if self.direct_chat && self.view == View::Chat => self.close(),
            Some(view) => self.go(view),
            None => self.close(),
        }
    }

    pub fn choose(&mut self, row: Option<usize>) {
        if self.active.is_none() {
            return;
        }
        self.screen();
        if let Some(row) = row {
            self.index = row.saturating_add(self.offset);
            self.fresh = false;
        }
        if let Some(action) = self.actions.get(self.index).cloned() {
            self.act(action);
        }
    }

    fn act(&mut self, action: Action) {
        self.fresh = false;
        match action {
            Action::Close => self.close(),
            Action::Invitation => {
                if let Some(friend) = self.active.clone() {
                    if let Some(trade) = self.invitation(&friend.0).cloned() {
                        self.open(friend, Some(trade), false);
                    }
                }
            }
            Action::Go(view) => {
                self.go(view);
                if view == View::Chat {
                    self.next_poll = 0.0;
                    self.error.clear();
                }
            }
            Action::Prepare => {
                let revision = self.trade.as_ref().map(|t| t.get("revision").clone());
                self.submit("prepare", Dict::new().with("revision", revision));
            }
            Action::Begin => self.submit("begin", Dict::new()),
            Action::Cancel => self.submit("cancel", Dict::new()),
            Action::Load => self.submit("inventory", Dict::new()),
            Action::Money => {
                self.quantity = 1;
                self.money_step = 1;
                self.go(View::Money);
            }
            Action::MoneyStep => {
                self.money_step = if self.money_step < MAX_STEP {
                    self.money_step * 10
                } else {
                    1
                };
            }
            Action::MaxMoney => {
                self.quantity = whole(self.inventory.get("money")).min(MAX_MONEY);
            }
            Action::Pay(step) => self.adjust_money(step),
            Action::Count(step) => self.adjust_count(step),
            Action::OfferMoney => {
                let chosen = Dict::new().with("kind", "money");
                self.propose(chosen.with("count", self.quantity));
            }
            Action::OfferItem => {
                let item = self.item.get("item").clone();
                let chosen = Dict::new().with("kind", "item").with("item", item);
                self.propose(chosen.with("count", self.quantity));
            }
            Action::Erase => self.erase(),
            Action::Send(body) => self.send(&body),
            Action::Letters(letters) => {
                self.letters = letters;
                self.go(View::Letters);
            }
            Action::Letter(letter) => {
                let first = letter
                    .to_uppercase()
                    .next()
                    .filter(|_| self.draft.is_empty());
                self.write(first.unwrap_or(letter));
                if self.view == View::Letters {
                    self.go(View::Compose);
                }
            }
            Action::Message(index) => {
                let (author, body) = self.messages.get(index).cloned().unwrap_or_default();
                let lines = wrap(&body, 36);
                self.message = Pages {
                    author,
                    pages: lines.chunks(3).map(<[String]>::to_vec).collect(),
                    at: 0,
                };
                if self.message.pages.is_empty() {
                    self.message.pages.push(vec![String::new()]);
                }
                self.go(View::Message);
            }
            Action::Page(forward) => {
                let at = self.message.at;
                self.message.at = if forward {
                    at + 1
                } else {
                    at.saturating_sub(1)
                };
                self.top();
            }
            Action::Select(index) => {
                let chosen = self.goods().nth(index).cloned().unwrap_or_default();
                if self.view == View::Items {
                    self.item = chosen;
                    self.quantity = 1;
                    self.go(View::Quantity);
                } else {
                    let slot = chosen.get("slot").clone();
                    self.propose(Dict::new().with("kind", "pokemon").with("slot", slot));
                }
            }
        }
    }

    fn propose(&mut self, selection: Dict) {
        self.submit("offer", Dict::new().with("selection", selection));
    }
}
