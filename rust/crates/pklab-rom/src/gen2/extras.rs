use super::data::{in_bank, pointer, BANK, END, LAST};
use super::rom::Rom2;
use super::trainers::{category, titled};
use crate::bytes::{fill, find, find_from, only, part, put, u8_at};
use crate::error::{Res, RomError};
use crate::game::Game;
use crate::hardcore::{apply_cap, class_dvs, level_caps, Hardcore};
use crate::level_cap_gb;
use crate::py::round;
use crate::run::Run;
use crate::rx::{Hit, Pattern};
use crate::tables::gen2::*;
use crate::teams::{enlarged_note, extras_wanted, Cat, Extras, Mon};

const STUB: usize = 10;

#[derive(Clone)]
struct Trainer {
    class: usize,
    name: Vec<u8>,
    kind: u8,
    mons: Vec<Mon>,
}

impl Trainer {
    fn size(&self) -> usize {
        let mon = 2 + usize::from(self.kind >> 1 & 1) + 4 * usize::from(self.kind & 1);
        self.name.len() + 2 + mon * self.mons.len()
    }

    fn pack(&self, out: &mut Vec<u8>) {
        out.extend(&self.name);
        out.push(self.kind);
        for mon in &self.mons {
            out.extend([mon.level, mon.s as u8]);
            if self.kind & 2 != 0 {
                out.push(mon.item as u8);
            }
            if self.kind & 1 != 0 {
                out.extend(mon.four().map(|m| m as u8));
            }
        }
        out.push(0xFF);
    }
}

fn read_trainers(rom: &[u8], class: usize, start: usize, end: usize) -> Res<Vec<Trainer>> {
    let (mut out, mut at) = (Vec::new(), start);
    while at < end {
        let stop = find_from(rom, &[END], at).ok_or(RomError::Truncated)?;
        let name = part(rom, at, stop + 1 - at)?.to_vec();
        let kind = u8_at(rom, stop + 1)?;
        at = stop + 2;
        let mut mons = Vec::new();
        while u8_at(rom, at)? != 0xFF {
            let mut mon = Mon {
                level: u8_at(rom, at)?,
                s: u16::from(u8_at(rom, at + 1)?),
                ..Default::default()
            };
            at += 2;
            if kind & 2 != 0 {
                mon.item = u16::from(u8_at(rom, at)?);
                at += 1;
            }
            if kind & 1 != 0 {
                let raw = part(rom, at, 4)?;
                mon.moves = Some(std::array::from_fn(|i| u16::from(raw[i])));
                at += 4;
            }
            mons.push(mon);
        }
        at += 1;
        out.push(Trainer {
            class,
            name,
            kind,
            mons,
        });
    }
    Ok(out)
}

fn all_trainers(g: &Rom2) -> Res<Vec<Trainer>> {
    let mut out = Vec::new();
    let starts = &g.trainers.starts;
    for (c, start) in starts.iter().enumerate() {
        let end = starts.get(c + 1).copied().unwrap_or(g.trainers.end);
        out.extend(read_trainers(&g.rom, c + 1, *start, end)?);
    }
    Ok(out)
}

fn shuffle_names<'a>(run: &mut Run, trainers: impl Iterator<Item = &'a mut Trainer>) -> usize {
    let plain = |name: &[u8]| {
        name.len() > 1
            && name.split_last().is_some_and(|(end, text)| {
                *end == END && text.iter().all(|c| NAME_CHARS.contains(c))
            })
    };
    let mut mine: Vec<&mut Trainer> = trainers.filter(|t| plain(&t.name)).collect();
    let mut names: Vec<Vec<u8>> = mine.iter().map(|t| t.name.clone()).collect();
    run.picker.rng.shuffle(&mut names);
    for (trainer, name) in mine.iter_mut().zip(names) {
        trainer.name = name;
    }
    mine.len()
}

fn write_pointers<'a>(g: &mut Rom2, trainers: impl Iterator<Item = &'a Trainer>) -> Res<()> {
    let mut sizes = vec![0; g.trainers.starts.len()];
    for trainer in trainers {
        *sizes
            .get_mut(trainer.class - 1)
            .ok_or(RomError::Truncated)? += trainer.size();
    }
    let mut at = *g.trainers.starts.first().ok_or(RomError::Truncated)?;
    for (i, size) in sizes.into_iter().enumerate() {
        put(&mut g.rom, g.trainers.table + 2 * i, &in_bank(at))?;
        at += size;
    }
    Ok(())
}

fn only_names(g: &mut Rom2, run: &mut Run, start: usize) -> Res<()> {
    let mut trainers = all_trainers(g)?;
    let count = shuffle_names(run, trainers.iter_mut());
    let mut blob = Vec::new();
    trainers.iter().for_each(|t| t.pack(&mut blob));
    if blob.len() == g.trainers.end - start {
        put(&mut g.rom, start, &blob)?;
        run.note(format!("Noms mélangés : dresseurs ({count} noms)"));
        write_pointers(g, trainers.iter())?;
    }
    Ok(())
}

struct Plan {
    trainer: Trainer,
    base: Trainer,
    cat: Cat,
    added: usize,
    items: usize,
}

fn plan(
    g: &Rom2,
    run: &mut Run,
    hc: Option<&mut Hardcore>,
    base: Trainer,
    label: &str,
) -> Res<Plan> {
    let cat = category(base.class);
    let (mut t, mut extras) = (base.clone(), Extras::default());
    let count = base.mons.len();
    let more = run.opts.int(&cat.key("extra"));
    extras.enlarge(run, &mut t.mons, more, Ok)?;
    if t.kind & 1 != 0 {
        for mon in t.mons.iter_mut().skip(count) {
            mon.moves = Some(g.moves_at(mon.s, mon.level)?);
        }
    }
    if run.opts.on(&cat.key("items")) {
        t.kind |= 2;
        let berries = run.opts.on("itemsConsumable");
        extras.held = HELD2.to_vec();
        extras.berries = BERRIES2.to_vec();
        extras.give_items(run, &mut t.mons, berries)?;
    }
    if let Some(hc) = hc {
        if cat != Cat::Regular {
            hc.grow(g, run, cat, &mut t.mons, Ok)?;
            t.kind |= 3;
            extras.added = t.mons.len() - count;
        }
        if t.kind != 0 {
            t.kind = 3;
            hc.equip(g, run, cat, &mut t.mons, label)?;
            extras.items += 1;
        } else {
            hc.trainers += 1;
            hc.mons += t.mons.len();
            hc.items += t.mons.len();
        }
    }
    Ok(Plan {
        trainer: t,
        base,
        cat,
        added: extras.added,
        items: extras.items,
    })
}

fn shrink(run: &mut Run, plans: &mut [Plan], room: usize) -> Option<usize> {
    let mut size: usize = plans.iter().map(|p| p.trainer.size()).sum();
    let mut order: Vec<(u8, f64, usize)> = Vec::new();
    for (i, plan) in plans.iter().enumerate() {
        order.push((plan.cat as u8, run.picker.rng.random(), i));
    }
    order.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
    let mut skipped = 0;
    for (_, _, i) in order {
        if size <= room {
            break;
        }
        let plan = &mut plans[i];
        if plan.added == 0 && plan.items == 0 {
            continue;
        }
        size -= plan.trainer.size();
        plan.trainer.kind = plan.base.kind;
        plan.trainer.mons = plan.base.mons.clone();
        size += plan.trainer.size();
        (plan.added, plan.items) = (0, 0);
        skipped += 1;
    }
    (size <= room).then_some(skipped)
}

struct MoveCode<'a> {
    one: Hit<'a>,
    two: Hit<'a>,
    bank: usize,
}

fn move_code(rom: &[u8], bank: usize) -> Res<Option<MoveCode<'_>>> {
    let single = |pattern: &Pattern| -> Res<Option<Hit<'_>>> {
        let mut hits = pattern.all(rom)?;
        hits.retain(|h| h.start / BANK == bank);
        Ok(hits.pop().filter(|_| hits.is_empty()))
    };
    let mut empty = (1..rom.len() / BANK).rev();
    let empty =
        empty.find(|b| part(rom, b * BANK, BANK).is_ok_and(|zone| zone.iter().all(|v| *v == 0)));
    Ok(match (single(&TYPE1_RE)?, single(&TYPE2_RE)?, empty) {
        (Some(one), Some(two), Some(bank)) => Some(MoveCode { one, two, bank }),
        _ => None,
    })
}

impl MoveCode<'_> {
    fn code(&self) -> Res<Vec<u8>> {
        let (one, two) = (&self.one, &self.two);
        let [lo, hi] = (16 * LAST).to_le_bytes();
        let mut code = vec![0x21, 0, 0, 0x11, lo, hi, 0xFA];
        code.extend(one.bytes("g1")?);
        let mut jumps = Vec::new();
        for level in &MOVE_TIERS[1..] {
            code.extend([0xFE, *level, 0x38, 0, 0x19]);
            jumps.push(code.len() - 2);
        }
        for at in jumps {
            code[at] = (code.len() - at - 1) as u8;
        }
        code.push(0xFA);
        code.extend(one.bytes("g2")?);
        code.extend([
            0x3D, 0xE5, 0x6F, 0x26, 0x00, 0x29, 0x29, 0x29, 0x29, 0xD1, 0x19, 0xE5, 0xFA,
        ]);
        code.extend(two.bytes("g1")?);
        code.extend([0x3D, 0x21]);
        code.extend(two.bytes("g2")?);
        code.extend([0x01, 0x30, 0x00, 0xCD]);
        code.extend(two.bytes("g3")?);
        code.extend([
            0x54, 0x5D, 0xE1, 0x1B, 0x06, 0x05, 0x2A, 0x12, 0x13, 0x05, 0x20, 0xFA, 0xE5,
        ]);
        code.extend([
            0x21, 0x11, 0x00, 0x19, 0x54, 0x5D, 0xE1, 0x06, 0x04, 0x2A, 0x12, 0x13, 0x05,
        ]);
        code.extend([0x20, 0xFA, 0xC9]);
        let start = in_bank(code.len());
        code[1..3].copy_from_slice(&start);
        Ok(code)
    }
}

fn write_moves(g: &mut Rom2, run: &mut Run, hc: &mut Hardcore, stub: usize) -> Res<bool> {
    let first = g.trainers.starts.first().copied().unwrap_or(0);
    let Some(found) = move_code(&g.rom, first / BANK)? else {
        return Ok(false);
    };
    let (mut body, bank) = (found.code()?, found.bank);
    let (call, target) = (found.one.at("g3")?, found.one.bytes("g3")?.to_vec());
    for _ in MOVE_TIERS {
        for s in 1..=LAST {
            let mon = Mon {
                s,
                ..Default::default()
            };
            let built = hc
                .brain
                .build(g, run, &mon, Some(&mut Default::default()))?;
            body.push(built.item as u8);
            body.extend(built.moves.map(|m| m as u8));
            for m in built.moves {
                body.push(if m == 0 { 0 } else { g.move_data(m)?.pp });
            }
            body.extend([0; 7]);
        }
    }
    put(&mut g.rom, bank * BANK, &body)?;
    let code = [
        &[0xCD],
        &target[..],
        &[0x3E, bank as u8, 0x21, 0x00, 0x40, 0xCF, 0xC9],
    ]
    .concat();
    put(&mut g.rom, stub, &code)?;
    put(&mut g.rom, call, &in_bank(stub))?;
    Ok(true)
}

fn smart_classes(g: &mut Rom2, levels: &[u8]) -> Res<bool> {
    let (Some(dvs), Some(rows)) = (only(&g.rom, DV_SIG), find(&g.rom, ATTR_SIG)) else {
        return Ok(false);
    };
    for c in 0..levels.len() {
        let row = part(&g.rom, rows + 7 * c, 7)?;
        if row[6] != 0 || row[4] > 3 {
            return Ok(false);
        }
    }
    for (c, level) in levels.iter().enumerate() {
        let at = dvs + 2 * c;
        let old = [u8_at(&g.rom, at)?, u8_at(&g.rom, at + 1)?];
        put(&mut g.rom, at, &class_dvs(old, *level))?;
        let at = rows + 7 * c + 3;
        let ai = [u8_at(&g.rom, at)? | 0x75, u8_at(&g.rom, at + 1)? | 1];
        put(&mut g.rom, at, &ai)?;
    }
    Ok(true)
}

fn class_levels(plans: &[Plan], classes: usize) -> Vec<u8> {
    let mean = |class: usize| {
        let mine = plans.iter().filter(|p| p.trainer.class == class);
        let levels: Vec<u32> = mine
            .flat_map(|p| p.trainer.mons.iter().map(|m| u32::from(m.level)))
            .collect();
        if levels.is_empty() {
            return 0;
        }
        round(f64::from(levels.iter().sum::<u32>()) / levels.len() as f64) as u8
    };
    (1..=classes).map(mean).collect()
}

pub fn enlarge(
    g: &mut Rom2,
    run: &mut Run,
    mut hc: Option<&mut Hardcore>,
    notes: &mut Vec<String>,
) -> Res<()> {
    let wanted = extras_wanted(&run.opts);
    let shuffled = run.opts.on("shuffleTrainerNames");
    if !wanted && hc.is_none() && !shuffled {
        return Ok(());
    }
    let (start, end) = match g.trainers.starts.first() {
        Some(start) => (*start, g.trainers.end),
        None => return Ok(()),
    };
    if !wanted && hc.is_none() {
        return only_names(g, run, start);
    }
    let bank_end = (start / BANK + 1) * BANK;
    let after = part(&g.rom, end, bank_end.saturating_sub(end))?;
    if after.iter().any(|b| *b != 0) {
        run.note(
            "Dresseurs, équipes agrandies : NON modifiées (pas de place libre après les dresseurs)",
        );
        return Ok(());
    }
    let groups = g.trainers.groups.iter().zip(1..);
    let labels: Vec<String> = groups
        .flat_map(|(group, class)| group.iter().map(move |t| titled(&t.name, class)))
        .collect();
    let mut plans = Vec::new();
    for (trainer, label) in all_trainers(g)?.into_iter().zip(labels) {
        plans.push(plan(g, run, hc.as_deref_mut(), trainer, &label)?);
    }
    let shuffled = if shuffled {
        shuffle_names(run, plans.iter_mut().map(|p| &mut p.trainer))
    } else {
        0
    };
    let room = bank_end - start - if hc.is_some() { STUB } else { 0 };
    let Some(skipped) = shrink(run, &mut plans, room) else {
        run.note("Dresseurs, équipes agrandies : NON modifiées (pas assez de place)");
        return Ok(());
    };
    let mut blob = Vec::new();
    plans.iter().for_each(|p| p.trainer.pack(&mut blob));
    let stub = start + blob.len();
    put(&mut g.rom, start, &blob)?;
    fill(&mut g.rom, stub, end, 0);
    write_pointers(g, plans.iter().map(|p| &p.trainer))?;
    if let Some(hc) = hc {
        let mut missing = Vec::new();
        if !write_moves(g, run, hc, stub)? {
            missing.push("attaques des dresseurs ordinaires NON changées (code du jeu inattendu)");
        }
        let levels = class_levels(&plans, g.trainers.starts.len());
        if !smart_classes(g, &levels)? {
            missing.push("IV et IA NON changés (tables introuvables)");
        }
        if !missing.is_empty() {
            notes.push(missing.join(" ; "));
        }
        if !wanted {
            return Ok(());
        }
    }
    if shuffled > 0 {
        run.note(format!("Noms mélangés : dresseurs ({shuffled} noms)"));
    }
    let totals = Extras {
        added: plans.iter().map(|p| p.added).sum(),
        items: plans.iter().map(|p| p.items).sum(),
        ..Default::default()
    };
    let mut parts = totals.parts(&run.opts);
    if skipped > 0 {
        parts.push(format!(
            "{skipped} dresseurs laissés tels quels faute de place dans la ROM"
        ));
    }
    let tail = format!(
        " ; {} octets sur {room} disponibles dans la banque",
        blob.len()
    );
    run.note(enlarged_note(parts, &tail));
    Ok(())
}

pub fn level_cap(g: &mut Rom2, run: &mut Run) -> Res<()> {
    let first = g.trainers.starts.first().copied().unwrap_or(0);
    let count = g.trainers.starts.len();
    let places = (0..count).map(|k| pointer(&g.rom, first / BANK, g.trainers.table + 2 * k));
    let places = places.collect::<Res<Option<Vec<usize>>>>()?;
    let places = places.ok_or(RomError::Truncated)?;
    let steps = crate::level_cap_ds::steps(g.key).unwrap_or(&[]);
    let caps = level_caps(steps, |id| {
        let (class, k) = (id >> 8, id & 0xFF);
        let place = |i: usize| places.get(i).copied().ok_or(RomError::Truncated);
        let team = read_trainers(&g.rom, class, place(class.wrapping_sub(1))?, place(class)?)?;
        let mons = &team.get(k).ok_or(RomError::Truncated)?.mons;
        mons.iter()
            .map(|m| m.level)
            .max()
            .ok_or(RomError::Truncated)
    })?;
    let key = g.key;
    apply_cap(&mut run.log, |log| {
        level_cap_gb::patch(&mut g.rom, key, &caps, log)
    });
    Ok(())
}
