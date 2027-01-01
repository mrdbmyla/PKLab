use crate::order::Wish;
use std::collections::BTreeMap;

pub type Answer = Result<String, String>;

pub(crate) const UNKNOWN: &str = "triche inconnue";
pub(crate) const IN_BATTLE: &str = "combat";
pub(crate) const OUTSIDE: &str = "hors mémoire";
pub(crate) const CHANGED: &str = "changé";

pub const PC_BUSY: &str =
    "Le jeu est occupé : finis ton pas, ferme le menu ou le dialogue, puis réessaie";
pub const PC_MISSING: &str = "Le PC de ce jeu n'a pas été trouvé";
pub const PC_CHALLENGE: &str = "Pas de PC pendant un défi ou un concours";
pub const PC_NO_TEAM: &str = "Il te faut au moins un Pokémon dans l'équipe";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    Layout,
    Peek { at: u32, len: u32 },
    Swap { at: u32, old: String, new: String },
    Order(Wish),
    ExpAll(bool),
    Heal(String),
    Repel(Option<u32>),
    MasterBall,
    RareCandy,
    Money,
    Pc,
}

fn is_hex(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn number(text: &str) -> Option<u32> {
    is_hex(text).then(|| u32::from_str_radix(text, 16).unwrap_or(u32::MAX))
}

impl Request {
    pub fn parse(text: &str) -> Option<Self> {
        let text: String = text.split_whitespace().collect();
        let simple = match text.as_str() {
            "livelayout" => Request::Layout,
            "expall:0" => Request::ExpAll(false),
            "expall:1" => Request::ExpAll(true),
            "master_ball" => Request::MasterBall,
            "rare_candy" => Request::RareCandy,
            "money" => Request::Money,
            "pc" => Request::Pc,
            _ => return Self::with_values(&text),
        };
        Some(simple)
    }

    fn with_values(text: &str) -> Option<Self> {
        if let Some(list) = text.strip_prefix("heal") {
            return Some(Request::Heal(list.strip_prefix(':').unwrap_or(list).into()));
        }
        if let Some(wish) = text.strip_prefix("order:") {
            return Wish::parse(wish).map(Request::Order);
        }
        if let Some(steps) = text.strip_prefix("repel") {
            let steps = steps.strip_prefix(':').unwrap_or(steps);
            if steps.is_empty() {
                return Some(Request::Repel(None));
            }
            let digits = steps.bytes().all(|byte| byte.is_ascii_digit());
            return digits.then(|| Request::Repel(Some(steps.parse().unwrap_or(u32::MAX))));
        }
        let parts: Vec<&str> = text.split(':').collect();
        match parts.as_slice() {
            ["peek", at, len] => Some(Request::Peek {
                at: number(at)?,
                len: number(len)?,
            }),
            ["swap", at, old, new] if is_hex(old) && is_hex(new) => Some(Request::Swap {
                at: number(at)?,
                old: (*old).into(),
                new: (*new).into(),
            }),
            _ => None,
        }
    }
}

pub(crate) fn pp_table(list: &str) -> BTreeMap<u32, u32> {
    let pairs = list.split(',').filter_map(|pair| pair.split_once('='));
    pairs
        .filter_map(|(id, pp)| Some((id.parse().ok()?, pp.parse().ok()?)))
        .collect()
}

pub fn heal_request(gen: u8, moves: impl IntoIterator<Item = u16>) -> String {
    let moves: std::collections::BTreeSet<u16> = moves.into_iter().filter(|id| *id != 0).collect();
    let known = moves.into_iter().filter_map(|id| {
        let pp = pklab_save::data::move_pp(gen, id);
        (pp != 0).then(|| format!("{id}={pp}"))
    });
    format!("heal:{}", known.collect::<Vec<_>>().join(","))
}
