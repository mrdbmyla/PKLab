use crate::mon::{mon_key, Mon};
use std::collections::BTreeMap;
use std::hash::{DefaultHasher, Hash, Hasher};

pub const PLACES: usize = 6;
const KEY: usize = 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    NoPlayer,
    InBattle,
    Busy,
    Unknown,
    Challenge,
    Changed,
    Invalid,
    Write,
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Refusal::NoPlayer => "Partie du joueur non localisée (es-tu bien en jeu ?)",
            Refusal::InBattle => "Pas pendant un combat",
            Refusal::Busy => {
                "Le jeu est occupé : ferme le menu ou finis le dialogue, puis réessaie"
            }
            Refusal::Unknown => "Changement d'ordre indisponible ici : état du jeu non reconnu",
            Refusal::Challenge => "Pas pendant un défi de la Zone de Combat",
            Refusal::Changed => "L'équipe vient de changer, réessaie",
            Refusal::Invalid => "Ordre d'équipe invalide",
            Refusal::Write => "Écriture mémoire impossible",
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wish {
    seen: Vec<String>,
    wanted: Vec<String>,
}

fn is_key(text: &str) -> bool {
    text.len() == KEY && text.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn sorted(keys: &[String]) -> Vec<&String> {
    let mut keys: Vec<_> = keys.iter().collect();
    keys.sort_unstable();
    keys
}

impl Wish {
    pub fn new(seen: Vec<String>, wanted: Vec<String>) -> Result<Self, Refusal> {
        let known = (2..=PLACES).contains(&seen.len()) && seen.iter().all(|key| is_key(key));
        let known = known && seen.len() == wanted.len() && sorted(&seen) == sorted(&wanted);
        let twice = sorted(&seen).windows(2).any(|pair| match pair {
            [a, b] => a == b,
            _ => false,
        });
        if !known || twice {
            return Err(Refusal::Invalid);
        }
        Ok(Self { seen, wanted })
    }

    pub fn parse(text: &str) -> Option<Self> {
        let (seen, wanted) = text.split_once(':')?;
        let list = |text: &str| text.split(',').map(String::from).collect();
        Self::new(list(seen), list(wanted)).ok()
    }

    pub(crate) fn plan(&self, party: &[Mon]) -> Result<Vec<usize>, Refusal> {
        if keys(party) != self.seen {
            return Err(Refusal::Changed);
        }
        let place = |key: &String| self.seen.iter().position(|seen| seen == key);
        let plan: Option<Vec<usize>> = self.wanted.iter().map(place).collect();
        plan.ok_or(Refusal::Invalid)
    }
}

impl std::fmt::Display for Wish {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}:{}", self.seen.join(","), self.wanted.join(","))
    }
}

pub fn keys<'a>(party: impl IntoIterator<Item = &'a Mon>) -> Vec<String> {
    let mut known: BTreeMap<(String, Option<(u16, u16)>), u32> = BTreeMap::new();
    let mut out = vec![];
    for mon in party {
        let who = (mon_key(mon), mon.trainer);
        let mut hash = DefaultHasher::new();
        who.hash(&mut hash);
        let twin = known.entry(who).or_default();
        twin.hash(&mut hash);
        *twin += 1;
        out.push(format!("{:016x}", hash.finish()));
    }
    out
}

pub(crate) fn is_moved(plan: &[usize]) -> bool {
    plan.iter().enumerate().any(|(to, from)| to != *from)
}

pub(crate) fn shuffled(raw: &[u8], size: usize, plan: &[usize]) -> Option<Vec<u8>> {
    let mut out = raw.to_vec();
    for (to, from) in plan.iter().enumerate() {
        let cell = out.get_mut(to * size..(to + 1) * size)?;
        cell.copy_from_slice(raw.get(from * size..(from + 1) * size)?);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mon(pid: u32) -> Mon {
        Mon {
            species: 25,
            pid: Some(pid),
            trainer: Some((1, 2)),
            ..Mon::default()
        }
    }

    #[test]
    fn a_wish_becomes_a_plan() {
        let party = [mon(1), mon(2), mon(3)];
        let seen = keys(&party);
        let wanted = vec![seen[2].clone(), seen[0].clone(), seen[1].clone()];
        let wish = Wish::new(seen, wanted).unwrap();
        assert_eq!(wish.plan(&party), Ok(vec![2, 0, 1]));
        assert_eq!(Wish::parse(&wish.to_string()), Some(wish.clone()));
        assert_eq!(wish.plan(&party[..2]), Err(Refusal::Changed));
        let moved = [mon(2), mon(1), mon(3)];
        assert_eq!(wish.plan(&moved), Err(Refusal::Changed));
    }

    #[test]
    fn the_key_ignores_what_a_battle_changes() {
        let mut hurt = mon(1);
        (hurt.hp, hurt.level, hurt.status) = (3, Some(40), 8);
        assert_eq!(keys(&[mon(1)]), keys(&[hurt]));
        let other = Mon {
            trainer: Some((9, 9)),
            ..mon(1)
        };
        assert_ne!(keys(&[mon(1)]), keys(&[other]));
    }

    #[test]
    fn twins_have_their_own_keys() {
        let keys = keys(&[mon(1), mon(1)]);
        assert_ne!(keys[0], keys[1]);
    }

    #[test]
    fn hostile_wishes_are_refused() {
        let k = keys(&[mon(1), mon(2), mon(3)]);
        let pick = |places: &[usize]| places.iter().map(|i| k[*i].clone()).collect::<Vec<_>>();
        for (seen, wanted) in [
            (pick(&[0, 1]), pick(&[0, 0])),
            (pick(&[0, 1]), pick(&[0, 2])),
            (pick(&[0, 1]), pick(&[0])),
            (pick(&[0, 0]), pick(&[0, 0])),
            (pick(&[0]), pick(&[0])),
            (pick(&[]), pick(&[])),
            (
                vec!["zz".into(), "yy".into()],
                vec!["yy".into(), "zz".into()],
            ),
        ] {
            assert_eq!(Wish::new(seen, wanted), Err(Refusal::Invalid));
        }
        let seven: Vec<String> = (0..7).map(|i| format!("{i:016x}")).collect();
        assert_eq!(Wish::new(seven.clone(), seven), Err(Refusal::Invalid));
        assert_eq!(Wish::parse("a,b"), None);
    }
}
