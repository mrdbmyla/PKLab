use super::rom::{Family3, Rom3};
use crate::base::Labels;
use crate::bytes::{bits_at, put_bits, put_words, words_at};
use crate::common::{breaking, move_kinds, tutor_bits, tutor_note, tutors_wanted};
use crate::error::{Res, RomError};
use crate::game::Game;
use crate::pick::Set;
use crate::run::Run;
use crate::tables::gen3::TM_ORDER3;

fn machines(g: &Rom3) -> Res<Vec<u16>> {
    let at = g.tm_lists.first().ok_or(RomError::Truncated)?;
    words_at(&g.rom, *at, TM_ORDER3.len())
}

pub fn randomize_tms(g: &mut Rom3, run: &mut Run) -> Res<Option<Labels>> {
    if !run.opts.active("tmMoves") {
        return Ok(None);
    }
    let names = TM_ORDER3.iter().map(|l| l.to_string());
    let mut labels: Labels = names.zip(machines(g)?).collect();
    let fire = g.family == Family3::FireLeaf;
    let field = run.opts.on("keepFieldTMs");
    let hidden = |l: &str| l.starts_with("CS");
    let kept = |l: &str| hidden(l) || field && (l == "CT28" || l == "CT43" && !fire);
    let of = |keep: &dyn Fn(&str) -> bool| -> Set {
        let mine = labels.iter().filter(|(l, _)| keep(l));
        mine.map(|(_, m)| *m).collect()
    };
    let mut banned = breaking(&run.opts);
    banned.extend(of(&hidden));
    let used = of(&kept);
    let mut draw = run.move_draw(g, &banned, used)?;
    for (label, m) in &mut labels {
        if !kept(label) {
            *m = draw.next(&mut run.picker)?;
        }
    }
    let table: Vec<u16> = labels.values().copied().collect();
    for at in g.tm_lists.clone() {
        put_words(&mut g.rom, at, &table)?;
    }
    let kept = match (field, fire) {
        (false, _) => "",
        (true, true) => ", Tunnel gardées",
        (true, false) => ", Tunnel/Force Cachée gardées",
    };
    run.note(format!("Attaques des CT : aléatoires (CS gardées{kept})"));
    Ok(Some(labels))
}

pub fn randomize_tutors(g: &mut Rom3, run: &mut Run) -> Res<()> {
    if !tutors_wanted(&run.opts) {
        return Ok(());
    }
    let Some(tutors) = &g.tutors else {
        run.note("Tuteurs : aucun dans ce jeu");
        return Ok(());
    };
    let (at, count, compat, width) = (tutors.at, tutors.count, tutors.compat, tutors.width);
    let mut moves = words_at(&g.rom, at, count)?;
    if run.opts.is("tutorMoves", "random") {
        let mut banned = breaking(&run.opts);
        banned.extend(machines(g)?);
        let mut draw = run.move_draw(g, &banned, Set::new())?;
        for m in &mut moves {
            *m = draw.next(&mut run.picker)?;
        }
        put_words(&mut g.rom, at, &moves)?;
    }
    let kinds = move_kinds(g, &moves)?;
    let sanity = run.opts.on("tutorSanity");
    for s in 1..=g.limits().species {
        let at = compat + width * usize::from(g.dex.internal(s)?);
        let old = bits_at(&g.rom, at, width)?;
        let mut bits = tutor_bits(g, run, s, old, &moves, &kinds)?;
        if sanity {
            for (m, _) in g.learnset(s)? {
                if let Some(i) = moves.iter().rposition(|x| *x == m) {
                    bits |= 1 << i;
                }
            }
        }
        put_bits(&mut g.rom, at, width, bits)?;
    }
    tutor_note(run, count);
    Ok(())
}
