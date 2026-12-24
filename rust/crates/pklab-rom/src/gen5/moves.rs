use super::rom::Rom5;
use crate::base::Labels;
use crate::bytes::{find, put32, put_words, u32_at, words_at};
use crate::common::{breaking, move_kinds, tm_table, tutor_bits, tutor_note, tutors_wanted, when};
use crate::error::Res;
use crate::game::Game;
use crate::nds::code::{self, Place};
use crate::pick::Set;
use crate::run::Run;
use crate::tables::common::METRONOME;
use crate::tables::gen5::{FIELD_TMS, HM_MOVES, TM_TABLE_ORDER, TUTOR_GROUPS5};

const TUTORS: usize = 60;
const TUTOR_OVERLAY: Place = Place::Overlay(36);

pub fn randomize_tms(g: &mut Rom5, run: &mut Run) -> Res<Option<Labels>> {
    if !run.opts.active("tmMoves") || !run.base.present() {
        return Ok(None);
    }
    let (old, module) = code::arm9_read(&g.rom)?;
    let Some(at) = tm_table(&old, run.base)? else {
        run.note("CT : NON modifiées (table introuvable dans ce jeu)");
        return Ok(None);
    };
    let table = words_at(&old, at, TM_TABLE_ORDER.len())?;
    let names = TM_TABLE_ORDER.iter().map(|l| l.to_string());
    let mut labels: Labels = names.zip(table).collect();
    let mut banned = breaking(&run.opts);
    banned.extend(HM_MOVES);
    if run.opts.is("learnsets", "metronome") {
        banned.insert(METRONOME);
    }
    let field = run.opts.on("keepFieldTMs");
    let kept = |l: &str| l.starts_with("CS") || field && FIELD_TMS.contains(&l);
    let used: Set = labels
        .iter()
        .filter(|(l, _)| kept(l))
        .map(|(_, m)| *m)
        .collect();
    let mut draw = run.move_draw(g, &banned, used)?;
    for (label, m) in &mut labels {
        if !kept(label) {
            *m = draw.next(&mut run.picker)?;
        }
    }
    let mut code = old;
    let table: Vec<u16> = labels.values().copied().collect();
    put_words(&mut code, at, &table)?;
    code::arm9_write(&mut g.rom, &code, module)?;
    let kept = when(field, ", Tunnel/Flash/Éclate-Roc gardées");
    run.note(format!(
        "Attaques des CT : aléatoires (CS gardées{kept}) ; programme du jeu (ARM9) recompressé"
    ));
    Ok(Some(labels))
}

fn tutor_table(g: &Rom5) -> Res<Option<(usize, Vec<u8>)>> {
    if !g.is_sequel() {
        return Ok(None);
    }
    let code = code::read(&g.rom, TUTOR_OVERLAY)?;
    let mark = crate::bytes::pack32(&[450, 2, 1]);
    let at = find(&code, &mark).and_then(|o| o.checked_sub(156));
    match at {
        Some(at) if u32_at(&code, at)? == 20 => Ok(Some((at, code))),
        _ => Ok(None),
    }
}

pub fn randomize_tutors(g: &mut Rom5, run: &mut Run, labels: Option<&Labels>) -> Res<()> {
    if !tutors_wanted(&run.opts) {
        return Ok(());
    }
    let Some((at, old)) = tutor_table(g)? else {
        run.note(if g.is_sequel() {
            "Tuteurs : NON modifiés (table introuvable)"
        } else {
            "Tuteurs : aucun dans ce jeu"
        });
        return Ok(());
    };
    let mut moves = (0..TUTORS)
        .map(|i| Ok(u32_at(&old, at + 12 * i)? as u16))
        .collect::<Res<Vec<u16>>>()?;
    if run.opts.is("tutorMoves", "random") {
        let mut banned = breaking(&run.opts);
        banned.extend(labels.into_iter().flat_map(|l| l.values()));
        let mut draw = run.move_draw(g, &banned, Set::new())?;
        let mut code = old.clone();
        for (i, m) in moves.iter_mut().enumerate() {
            *m = draw.next(&mut run.picker)?;
            put32(&mut code, at + 12 * i, u32::from(*m))?;
        }
        code::set_changed(&mut g.rom, TUTOR_OVERLAY, &old, &code)?;
    }
    let kinds = move_kinds(g, &moves)?;
    let sanity = run.opts.on("tutorSanity");
    for s in 1..=g.limits().species {
        let place = g.personal_at(s)? + 60;
        for (w, (a, b)) in TUTOR_GROUPS5.iter().enumerate() {
            let group = &moves[*a..*b];
            let old = u128::from(u32_at(&g.rom, place + 4 * w)?);
            let mut bits = tutor_bits(g, run, s, old, group, &kinds)?;
            if sanity {
                for (m, _) in g.learnset(s)? {
                    if let Some(i) = group.iter().position(|x| *x == m) {
                        bits |= 1 << i;
                    }
                }
            }
            put32(&mut g.rom, place + 4 * w, bits as u32)?;
        }
    }
    tutor_note(run, TUTORS);
    Ok(())
}
