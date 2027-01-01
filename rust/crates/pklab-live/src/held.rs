use crate::mon::Mon;
use pklab_save::data::held_item_name;
use pklab_save::family::{key_family, Family};
use serde_json::{json, Value};

fn family(game: &str) -> Option<(u8, Family)> {
    match game {
        "EMERALD" => Some((3, Family::E)),
        "RUBY" | "SAPPHIRE" => Some((3, Family::Rs)),
        "FIRERED" | "LEAFGREEN" => Some((3, Family::Frlg)),
        other => key_family(Some(other)),
    }
}

pub fn held_item(game: &str, mon: &Mon) -> Option<Value> {
    if mon.egg {
        return None;
    }
    let (gen, family) = family(game)?;
    let name = held_item_name(gen, family, mon.item)?;
    Some(json!({"id": mon.item, "name": name}))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn name(game: &str, item: u16, egg: bool) -> Option<String> {
        let mon = Mon {
            item,
            egg,
            ..Mon::default()
        };
        let shown = held_item(game, &mon)?;
        assert_eq!(shown["id"], item);
        Some(shown["name"].as_str().unwrap().into())
    }

    #[test]
    fn each_game_names_its_own_numbers() {
        let games: [(&[&str], u16); 5] = [
            (&["GOLD", "SILVER", "CRYSTAL"], 146),
            (
                &["RUBY", "SAPPHIRE", "EMERALD", "FIRERED", "LEAFGREEN"],
                200,
            ),
            (
                &[
                    "POKEMON D",
                    "POKEMON P",
                    "POKEMON PL",
                    "POKEMON HG",
                    "POKEMON SS",
                ],
                234,
            ),
            (&["POKEMON B", "POKEMON W", "POKEMON B2", "POKEMON W2"], 234),
            (
                &[
                    "POKEMON X",
                    "POKEMON Y",
                    "POKEMON OR",
                    "POKEMON AS",
                    "POKEMON S",
                    "POKEMON M",
                    "POKEMON US",
                    "POKEMON UM",
                ],
                234,
            ),
        ];
        for (keys, leftovers) in games {
            for key in keys {
                assert_eq!(
                    name(key, leftovers, false).as_deref(),
                    Some("Restes"),
                    "{key}"
                );
                assert_eq!(name(key, leftovers, true), None, "{key}");
                for wrong in [0, 5000, u16::MAX] {
                    assert_eq!(name(key, wrong, false), None, "{key} {wrong}");
                }
            }
        }
        assert_eq!(name("JEU", 1, false), None);
    }

    #[test]
    fn a_number_unknown_to_one_game_stays_hidden_there() {
        for (key, item, wanted) in [
            ("GOLD", 6, None),
            ("RUBY", 271, None),
            ("RUBY", 375, None),
            ("EMERALD", 375, Some("Sceau Magma")),
            ("POKEMON D", 112, None),
            ("POKEMON PL", 112, Some("Orbe Platiné")),
            ("POKEMON B", 638, None),
            ("POKEMON Y", 776, None),
            ("POKEMON S", 776, Some("Normazélite")),
            ("POKEMON S", 921, None),
            ("POKEMON US", 921, Some("Solgazélite")),
        ] {
            assert_eq!(name(key, item, false).as_deref(), wanted, "{key} {item}");
        }
    }
}
