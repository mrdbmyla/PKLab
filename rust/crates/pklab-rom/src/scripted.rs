use crate::common::when;
use crate::error::Res;
use crate::pick::Set;
use crate::py::or_first;
use crate::run::Run;
use indexmap::IndexMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gift {
    Given,
    Fossil,
    Egg,
}

impl Gift {
    fn key(self) -> &'static str {
        match self {
            Self::Given => "gifts",
            Self::Fossil => "fossils",
            Self::Egg => "eggs",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Given => "",
            Self::Fossil => "Fossile : ",
            Self::Egg => "Œuf : ",
        }
    }
}

pub fn gifts(
    run: &mut Run,
    entries: &[(Gift, u16, u16)],
    lines: &mut Vec<String>,
) -> Res<Vec<Option<u16>>> {
    let basics = run.basics();
    let (mut count, mut used, mut out) = ([0; 3], Set::new(), Vec::new());
    for (kind, old, level) in entries {
        if !run.opts.active(kind.key()) {
            out.push(None);
            continue;
        }
        let new = match kind {
            Gift::Egg => {
                let others = basics.iter().copied().filter(|x| x != old).collect();
                run.picker.one(&or_first(others, || run.pool.clone()))?
            }
            Gift::Fossil => {
                let similar = run.opts.on("fossilSimilar");
                let new = run.picker.staged(&run.pool, *old, similar, &used);
                used.insert(new);
                new
            }
            Gift::Given => {
                let similar = run.opts.on("giftSimilar");
                run.picker.staged(&run.pool, *old, similar, &Set::new())
            }
        };
        out.push(Some(new));
        count[*kind as usize] += 1;
        let change = run.change(*old, new);
        lines.push(format!("  {}{change} Nv{level}", kind.label()));
    }
    let similar = |key: &str| when(run.opts.on(key), ", force similaire");
    let notes = [
        format!(
            "Pokémon offerts : {} changés{} (fossiles et œufs à part)",
            count[0],
            similar("giftSimilar")
        ),
        format!(
            "Fossiles : {} remplacés{}",
            count[1],
            similar("fossilSimilar")
        ),
        format!("Œufs offerts : {} remplacés (Pokémon de base)", count[2]),
    ];
    for (kind, note) in [Gift::Given, Gift::Fossil, Gift::Egg]
        .into_iter()
        .zip(notes)
    {
        if run.opts.active(kind.key()) {
            run.note(note);
        }
    }
    Ok(out)
}

pub fn statics(run: &mut Run, entries: &[(u16, u16)], lines: &mut Vec<String>) -> Vec<u16> {
    let swap = run.opts.is("statics", "swap");
    let legendaries = run.legendaries.clone();
    let rare = |s: &u16| legendaries.contains(s);
    let mut legends: Vec<u16> = run.picker.bst.keys().copied().filter(rare).collect();
    legends.sort_unstable();
    let mut mapping = IndexMap::<u16, u16>::new();
    let mut out = Vec::new();
    for (old, level) in entries {
        if !mapping.contains_key(old) {
            let mut used: Set = mapping.values().copied().collect();
            let new = if swap && rare(old) {
                used.insert(*old);
                run.picker.plain(&legends, *old, true, &used)
            } else {
                let mut source = run.pool.clone();
                if swap {
                    source.retain(|s| !rare(s));
                }
                let source = or_first(source, || run.pool.clone());
                run.picker.plain(&source, *old, true, &used)
            };
            mapping.insert(*old, new);
            lines.push(format!(
                "  {} Nv{level} -> {}",
                run.name(*old),
                run.name(new)
            ));
        }
        out.push(mapping[old]);
    }
    let how = if swap {
        "légendaires ↔ légendaires"
    } else {
        "force similaire"
    };
    run.note(format!(
        "Pokémon fixes (légendaires, rencontres scriptées) : {} rencontres, {} espèces remplacées ({how})",
        entries.len(),
        mapping.len()
    ));
    out
}

pub fn trades(run: &mut Run, entries: &[(u16, u16)], lines: &mut Vec<String>) -> Vec<(u16, u16)> {
    let both = run.opts.is("trades", "both");
    let mut out = Vec::new();
    for (i, (got, asked)) in entries.iter().enumerate() {
        let new_got = run.picker.plain(&run.pool, *got, false, &Set::new());
        let mut new_asked = *asked;
        if both && *asked > 0 {
            let avoid = Set::from([new_got]);
            new_asked = run.picker.plain(&run.pool, *asked, false, &avoid);
        }
        let given = if *asked == 0 {
            "un Pokémon au choix".to_string()
        } else {
            format!("{}→{}", run.name(*asked), run.name(new_asked))
        };
        lines.push(format!(
            "  Échange {i} : donne {given}, reçoit {}→{}",
            run.name(*got),
            run.name(new_got)
        ));
        out.push((new_got, new_asked));
    }
    let how = if both {
        "Pokémon reçus et demandés"
    } else {
        "Pokémon reçus"
    };
    run.note(format!(
        "Échanges en jeu : {} échanges ({how})",
        entries.len()
    ));
    out
}
