use super::rom::Rom4;
use crate::base::Labels;
use crate::bytes::{bits_at, pack16, put16, put_bits, u16_at, words_at};
use crate::common::{breaking, move_kinds, tm_table, tutor_bits, tutor_note, tutors_wanted, when};
use crate::error::Res;
use crate::game::Game;
use crate::nds::code::{self, Place};
use crate::nds::file_span;
use crate::pick::Set;
use crate::run::Run;
use crate::tables::gen4::{TM_ORDER4, TUTOR_FILE_HGSS};

pub fn randomize_tms(g: &mut Rom4, run: &mut Run) -> Res<Option<Labels>> {
    if !run.opts.active("tmMoves") || !run.base.present() {
        return Ok(None);
    }
    let code = code::read(&g.rom, Place::Arm9)?;
    let Some(at) = tm_table(&code, run.base)? else {
        run.note("CT : NON modifiées (table introuvable)");
        return Ok(None);
    };
    let names = TM_ORDER4.iter().map(|l| l.to_string());
    let mut labels: Labels = names.zip(words_at(&code, at, TM_ORDER4.len())?).collect();
    let field = run.opts.on("keepFieldTMs");
    let hidden = |l: &str| l.starts_with("CS");
    let kept = |l: &str| hidden(l) || field && matches!(l, "CT28" | "CT70");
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
    code::set_bytes(&mut g.rom, Place::Arm9, at, &pack16(&table))?;
    let kept = when(field, ", Tunnel/Flash gardées");
    run.note(format!("Attaques des CT : aléatoires (CS gardées{kept})"));
    Ok(Some(labels))
}

struct Tutors {
    overlay: Place,
    code: Vec<u8>,
    at: usize,
    count: usize,
    step: usize,
    width: usize,
}

fn tutors(g: &Rom4) -> Res<Option<Tutors>> {
    let (overlay, tail, count, step, width) = match g.key.as_str() {
        "POKEMON PL" => (Place::Overlay(5), 40, 38, 12, 5),
        _ if g.is_johto() => (Place::Overlay(1), 16, 52, 4, 8),
        _ => return Ok(None),
    };
    let code = code::read(&g.rom, overlay)?;
    let fits = |o: &usize| {
        let is = |at: usize, id: u16| u16_at(&code, o + at).is_ok_and(|v| v == id);
        if step == 12 {
            is(0, 291) && is(12, 189) && is(24, 210)
        } else {
            is(0, 291) && code[o + 2] == 40 && is(4, 189) && code[o + 6] == 32
        }
    };
    let found = (0..code.len().saturating_sub(tail)).step_by(2).find(fits);
    Ok(found.map(|at| Tutors {
        overlay,
        at,
        count,
        step,
        width,
        code,
    }))
}

pub fn randomize_tutors(g: &mut Rom4, run: &mut Run, labels: Option<&Labels>) -> Res<()> {
    if !tutors_wanted(&run.opts) {
        return Ok(());
    }
    let Some(t) = tutors(g)? else {
        run.note(if matches!(g.key.as_str(), "POKEMON D" | "POKEMON P") {
            "Tuteurs : aucun dans ce jeu"
        } else {
            "Tuteurs : NON modifiés (table introuvable)"
        });
        return Ok(());
    };
    let mut code = t.code.clone();
    let places = (0..t.count).map(|i| t.at + t.step * i);
    let moves = places.clone().map(|at| u16_at(&code, at));
    let mut moves = moves.collect::<Res<Vec<u16>>>()?;
    if run.opts.is("tutorMoves", "random") {
        let mut banned = breaking(&run.opts);
        banned.extend(labels.into_iter().flat_map(|l| l.values()));
        let mut draw = run.move_draw(g, &banned, Set::new())?;
        for (at, m) in places.zip(&mut moves) {
            *m = draw.next(&mut run.picker)?;
            put16(&mut code, at, *m)?;
        }
    }
    let johto = g.is_johto();
    let first = if johto {
        file_span(&g.rom, TUTOR_FILE_HGSS)?.0
    } else {
        t.at + t.count * t.step
    };
    let kinds = move_kinds(g, &moves)?;
    let sanity = run.opts.on("tutorSanity");
    for s in 1..=g.limits().species {
        let at = first + t.width * (usize::from(s) - 1);
        let old = bits_at(if johto { &g.rom } else { &code }, at, t.width)?;
        let mut bits = tutor_bits(g, run, s, old, &moves, &kinds)?;
        if sanity {
            for (m, _) in g.learnset(s)? {
                if let Some(i) = moves.iter().rposition(|x| *x == m) {
                    bits |= 1 << i;
                }
            }
        }
        let target = if johto { &mut g.rom } else { &mut code };
        put_bits(target, at, t.width, bits)?;
    }
    code::set_changed(&mut g.rom, t.overlay, &t.code, &code)?;
    tutor_note(run, t.count);
    Ok(())
}
