use super::rom::Rom4;
use super::trainers::{class_bank, count_doubles};
use crate::bytes::{clip, count, find, off_at, put};
use crate::error::{refuse, Res, RomError};
use crate::level_cap_ds::{bl, bl_target};
use crate::nature_ds::{place, store, Edits};
use crate::nds::code::arm9_read;
use crate::nds::narc::{spans, Narc};
use crate::nds::text::Messages;
use crate::nds::{has_title, replace_file};
use crate::run::Run;
use crate::tables::gen4::{DOUBLES_CODE, DOUBLES_MAGIC, DOUBLES_TAIL, TWO_READY};

pub fn doubles_edits(code: &[u8], load: usize) -> Res<Edits> {
    let (tails, twos) = (DOUBLES_TAIL.all(code)?, TWO_READY.all(code)?);
    let (tail, two) = match (&tails[..], &twos[..]) {
        ([tail], [two]) if tail.start % 2 == 0 && two.start % 2 == 0 => (tail, load + two.start),
        _ => {
            return refuse(format!(
                "création des combats : {} et {} trouvé(s) au lieu de 1",
                tails.len(),
                twos.len()
            ))
        }
    };
    let site = tail.at("g1")?;
    let mut called = bl_target(tail.bytes("g1")?, load + site)?;
    let mut body = [DOUBLES_CODE, DOUBLES_MAGIC].concat();
    let done = find(code, DOUBLES_MAGIC);
    let at = match done {
        None => place(code, load, body.len())?,
        Some(done) => {
            let at = done.checked_sub(DOUBLES_CODE.len());
            let mine = at.filter(|at| count(code, DOUBLES_MAGIC) == 1 && called == load + at);
            let Some(at) = mine else {
                return refuse("code déjà modifié autrement");
            };
            called = bl_target(clip(code, at + 4, at + 8), load + at + 4)?;
            at
        }
    };
    for (o, target) in [(4, called), (22, two), (32, two)] {
        put(&mut body, o, &bl(load + at + o, target)?)?;
    }
    if done.is_some() {
        if clip(code, at, at + body.len()) != body {
            return refuse("code déjà modifié autrement");
        }
        return Ok(Edits::new());
    }
    Ok(vec![
        (at, body),
        (site, bl(load + site, load + at)?.to_vec()),
    ])
}

fn try_doubles(g: &mut Rom4) -> Res<()> {
    if !has_title(&g.rom, &g.key) {
        return refuse("la ROM ne correspond pas au jeu");
    }
    let (code, module) = arm9_read(&g.rom)?;
    let edits = doubles_edits(&code, off_at(&g.rom, 0x28)?)?;
    if !edits.is_empty() {
        store(&mut g.rom, &code, module, &edits)?;
    }
    Ok(())
}

pub fn make_doubles(g: &mut Rom4, run: &mut Run) -> Res<()> {
    if !run.opts.on("doubleBattles") {
        return Ok(());
    }
    if let Err(error) = try_doubles(g) {
        run.note(format!("Combats doubles : NON appliqués ({error})"));
        return Ok(());
    }
    let count = count_doubles(g)?;
    run.note(format!(
        "Combats doubles : {count} dresseurs passés en double (ceux qui ont au moins 2 Pokémon) ; \
         le combat reste simple si le joueur n'a qu'un Pokémon valide (phase expérimentale)"
    ));
    Ok(())
}

pub fn shuffle_names(g: &mut Rom4, run: &mut Run) -> Res<()> {
    let wanted = ["shuffleTrainerNames", "shuffleClassNames"].map(|k| run.opts.on(k));
    if wanted == [false; 2] {
        return Ok(());
    }
    let mut narc = Narc::open(&g.rom, g.p.msg)?;
    let trainers = spans(&g.rom, g.p.trdata)?.len();
    let classes = class_bank(run, narc.members.iter(), false).map(|(bank, _)| bank);
    let banks = [classes.and_then(|b| b.checked_sub(1)), classes];
    let mut done = Vec::new();
    for (i, label) in ["dresseurs", "classes"].into_iter().enumerate() {
        if !wanted[i] {
            continue;
        }
        let read = |bank: usize| Some((bank, Messages::parse(narc.member(bank).ok()?).ok()?));
        let found = banks[i].and_then(read);
        let found =
            found.filter(|(_, m)| m.lines.len() >= 3 && (i == 1 || m.lines.len() == trainers));
        let Some((bank, mut names)) = found else {
            run.note(format!(
                "Noms des {label} : NON modifiés (banque introuvable)"
            ));
            continue;
        };
        let rest = names.lines.get_mut(1..).ok_or(RomError::Truncated)?;
        run.picker.rng.shuffle(rest);
        done.push(format!("noms des {label} ({})", rest.len()));
        narc.set(bank, names.pack())?;
    }
    if !done.is_empty() {
        replace_file(&mut g.rom, g.p.msg, &narc.pack())?;
        run.note(format!("Mélangés : {}", done.join(", ")));
    }
    Ok(())
}
