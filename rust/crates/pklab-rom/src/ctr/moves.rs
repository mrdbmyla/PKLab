use super::code::Record;
use super::data::CtrData;
use super::family::Family;
use crate::base::Labels;
use crate::bytes::{bits_at, find, pack16, put_bits, u16_at, words_at};
use crate::common::{breaking, joined, move_kinds, tutor_bits, tutors_wanted, when};
use crate::error::Res;
use crate::game::Game;
use crate::pick::Set;
use crate::run::Run;
use crate::tables::common::METRONOME;
use crate::tables::ctr::{HM_MOVES, TUTOR_HEAD};
use std::collections::HashMap;

fn banned(d: &CtrData, run: &Run) -> Set {
    let mut out = breaking(&run.opts);
    out.extend(HM_MOVES);
    out.extend(d.banned_moves());
    out
}

pub fn randomize_tms(
    d: &CtrData,
    code: &[u8],
    run: &mut Run,
    ips: &mut Vec<Record>,
) -> Res<Option<Labels>> {
    let known = run.base.labels_first();
    let order = d.shared.tm_order;
    let table: Option<Vec<u16>> = order.iter().map(|l| known.get(*l).copied()).collect();
    let place = table.as_ref().and_then(|t| find(code, &pack16(t)));
    let (Some(table), Some(at)) = (table, place) else {
        run.note("CT : NON modifiées (table introuvable dans ce jeu)");
        return Ok(None);
    };
    let names = order.iter().map(|l| l.to_string());
    let mut labels: Labels = names.zip(table).collect();
    let mut banned = banned(d, run);
    if run.opts.is("learnsets", "metronome") {
        banned.insert(METRONOME);
    }
    let field = run.opts.on("keepFieldTMs");
    let kept = |l: &str| l.starts_with("CS") || field && d.shared.field_tms.contains(&l);
    let used = labels.iter().filter(|(l, _)| kept(l)).map(|(_, m)| *m);
    let used = used.collect();
    let mut draw = run.move_draw(d, &banned, used)?;
    for (label, m) in &mut labels {
        if !kept(label) {
            *m = draw.next(&mut run.picker)?;
        }
    }
    let table: Vec<u16> = labels.values().copied().collect();
    ips.push((at, pack16(&table)));
    let kept = if d.hm_count() > 0 {
        format!(" (CS gardées{})", when(field, ", Flash/Éclate-Roc gardées"))
    } else {
        String::new()
    };
    run.note(format!(
        "Attaques des CT : aléatoires{kept} ; programme du jeu modifié (correctif code.ips)"
    ));
    Ok(Some(labels))
}

type Group = (usize, usize);

#[derive(Default)]
struct Tutors {
    tables: Vec<Group>,
    bits: Vec<usize>,
    mirror: Vec<Group>,
}

fn groups(code: &[u8], mut at: usize, stop: u16) -> Res<Vec<Group>> {
    let mut out = Vec::new();
    for _ in 0..4 {
        let mut count = 0;
        while count < 40 && u16_at(code, at + 2 * count)? != stop {
            count += 1;
        }
        if count == 40 {
            return Ok(Vec::new());
        }
        out.push((at, count));
        at += 2 * count + 2;
    }
    Ok(out)
}

fn tutor_tables(code: &[u8], family: Family, stop: u16) -> Res<Option<Tutors>> {
    let head = |end: u16| pack16(&[TUTOR_HEAD, &[end]].concat());
    let old = match find(code, &head(stop)) {
        Some(at) => groups(code, at, stop)?,
        None => Vec::new(),
    };
    Ok(match family {
        Family::Oras if !old.is_empty() => Some(Tutors {
            bits: (0..old.len()).map(|i| 0x40 + 4 * i).collect(),
            tables: old,
            mirror: Vec::new(),
        }),
        Family::Usum => find(code, &head(277)).map(|at| Tutors {
            tables: vec![(at, 67)],
            bits: vec![0x3C],
            mirror: old,
        }),
        _ => None,
    })
}

pub fn randomize_tutors(
    d: &mut CtrData,
    code: &[u8],
    run: &mut Run,
    labels: Option<&Labels>,
    ips: &mut Vec<Record>,
) -> Res<()> {
    if !tutors_wanted(&run.opts) {
        return Ok(());
    }
    let Some(tutors) = tutor_tables(code, d.family, d.limits().moves + 1)? else {
        run.note(if matches!(d.family, Family::Xy | Family::Sm) {
            "Tuteurs : aucun tuteur modifiable dans ce jeu"
        } else {
            "Tuteurs : NON modifiés (table introuvable)"
        });
        return Ok(());
    };
    let mut moves = Vec::new();
    for (at, count) in &tutors.tables {
        moves.push(words_at(code, *at, *count)?);
    }
    if run.opts.is("tutorMoves", "random") {
        let mut banned = banned(d, run);
        banned.extend(labels.into_iter().flat_map(|l| l.values()));
        let mut draw = run.move_draw(d, &banned, Set::new())?;
        let mut swapped = HashMap::new();
        for m in moves.iter_mut().flatten() {
            let old = std::mem::replace(m, draw.next(&mut run.picker)?);
            swapped.insert(old, *m);
        }
        for ((at, _), group) in tutors.tables.iter().zip(&moves) {
            ips.push((*at, pack16(group)));
        }
        for (at, count) in &tutors.mirror {
            let mut group = words_at(code, *at, *count)?;
            for m in &mut group {
                *m = swapped.get(m).copied().unwrap_or(*m);
            }
            ips.push((*at, pack16(&group)));
        }
    }
    let every: Vec<u16> = moves.iter().flatten().copied().collect();
    let kinds = move_kinds(d, &every)?;
    let sanity = run.opts.on("tutorSanity");
    for s in 1..=d.max {
        for (at, group) in tutors.bits.iter().zip(&moves) {
            let size = group.len().div_ceil(8);
            let raw = bits_at(d.personal(s)?, *at, size)?;
            let mask = (1_u128 << group.len()) - 1;
            let mut bits = tutor_bits(d, run, s, raw & mask, group, &kinds)?;
            if sanity {
                let learned = d.learnset(s)?;
                for (i, m) in group.iter().enumerate() {
                    if learned.iter().any(|(x, _)| x == m) {
                        bits |= 1 << i;
                    }
                }
            }
            put_bits(d.personal_mut(s)?, *at, size, raw & !mask | bits)?;
        }
    }
    let compat = match run.opts.text("tutorCompat").as_str() {
        "random" => "compatibilité aléatoire (même nombre)",
        "type" => "compatibilité aléatoire, types du Pokémon privilégiés",
        "all" => "tous compatibles",
        _ => "",
    };
    let what = joined(&[
        (
            "attaques aléatoires (programme du jeu modifié, correctif code.ips)",
            run.opts.is("tutorMoves", "random"),
        ),
        (compat, run.opts.active("tutorCompat")),
        ("attaques apprises par niveau compatibles", sanity),
    ]);
    run.note(format!("Tuteurs ({}) : {what}", every.len()));
    Ok(())
}
