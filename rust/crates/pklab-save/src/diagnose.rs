use crate::bytes::View;
use crate::check::{check_mon, move_max, unknown_species};
use crate::ctr::{gen6_family, gen7_family, Ctr};
use crate::data::{exp_for_level, level_for_exp, move_pp, GROWTH};
use crate::error::{Kind, Result};
use crate::family::{dex_max, gen5_key, key_family, Family, GEN3_UNSURE, ROM_MISMATCH};
use crate::gen2::{self, Gen2};
use crate::gen3::{self, slot_report, Gen3, SlotReport, SlotStatus};
use crate::gen4::{self, Block, Gen4, Selection, Status};
use crate::gen5::{self, Gen5};
use crate::mon::{Decoded, Mon};
use crate::pk::{decode_pk3, decode_pk45, pk3_pack, pk3_unpack, pk45_pack, pk45_unpack};
use crate::report::{Action, Context, Level, MonFix, MonReport, Note, Report, Risk, State};
use crate::save::{
    counter_cmp, gen3_identity_problem, nds_identify, nds_key, Body, Save, Where, GEN3_SIZES,
    NDS_SIZE,
};
use std::cmp::Ordering;
use std::collections::BTreeSet;

const BLANK_TEXT: &str = "Sauvegarde vierge : jamais enregistrée en jeu. Rien à réparer.";
const GEN2_UNKNOWN: &str =
    "Aucune sauvegarde 2G reconnue : partie jamais enregistrée, ou version japonaise ou coréenne \
     (non prises en charge). Rien n'est modifié.";
const REMOVE: &str = "Retirer ce Pokémon (il reste dans la copie faite avant réparation)";
const UNREADABLE: &str = "Données illisibles (somme de contrôle fausse).";

pub fn is_blank(raw: &[u8]) -> bool {
    raw.iter().all(|byte| *byte == 0xFF) || raw.iter().all(|byte| *byte == 0)
}

fn set_blank(rep: &mut Report) {
    rep.state = State::Blank;
    rep.issue("vierge", Level::Info, BLANK_TEXT);
}

pub fn diagnose_bytes(raw: &[u8], context: &Context) -> Report {
    let mut rep = Report::new(None);
    if let Err(error) = dispatch(&mut rep, raw, context) {
        rep.refuse(format!("Analyse impossible : {error}"));
    }
    let mismatch = key_family(context.key).is_some_and(|(gen, family)| {
        rep.gen.is_some_and(|found| found != gen)
            || rep.gen.is_some() && rep.family.is_some_and(|found| found != family)
    });
    if mismatch && rep.state != State::Unsupported {
        rep = Report::new(rep.gen);
        rep.refuse(ROM_MISMATCH);
    }
    if rep.fixes.iter().any(|fix| !fix.action.is_individual()) {
        for fix in &mut rep.fixes {
            fix.default &= !fix.action.is_individual();
        }
    }
    if rep.state == State::Ok && rep.has_error() {
        rep.state = if rep.fixes.is_empty() {
            State::Lost
        } else {
            State::Repairable
        };
    }
    rep
}

fn dispatch(rep: &mut Report, raw: &[u8], context: &Context) -> Result<()> {
    let len = raw.len();
    if GEN3_SIZES.contains(&len) {
        diagnose_gen3(rep, raw.part(0, gen3::SIZE), context)
    } else if len == NDS_SIZE {
        diagnose_nds(rep, raw, context)
    } else if gen6_family(len).is_some() || gen7_family(len).is_some() {
        diagnose_ctr(rep, raw, context)
    } else if (gen2::SIZE..=gen2::SIZE + 0x40).contains(&len) {
        diagnose_gen2(rep, raw.part(0, gen2::SIZE), context)
    } else {
        rep.refuse(format!("Format de sauvegarde inconnu ({len} octets)."));
        Ok(())
    }
}

pub(crate) fn gen2_list_len(raw: &[u8], base: usize, cap: usize) -> usize {
    raw.part(base + 1, base + 1 + cap)
        .iter()
        .position(|species| *species == 0xFF)
        .unwrap_or(cap)
}

fn diagnose_gen2(rep: &mut Report, raw: &[u8], context: &Context) -> Result<()> {
    rep.gen = Some(2);
    if is_blank(raw) {
        set_blank(rep);
        return Ok(());
    }
    let mut families: Vec<Family> = [(Family::C, 0x2D0F), (Family::Gs, 0x2D6B)]
        .into_iter()
        .filter(|(_, check)| raw.peek8(0x2008) == 99 && raw.peek8(*check) == 0x7F)
        .map(|(family, _)| family)
        .collect();
    if families.len() > 1 {
        families.retain(|family| {
            let save = Gen2::shell(raw, *family);
            save.main_ok() || save.backup_ok()
        });
    }
    let family = match families.as_slice() {
        [family] => *family,
        [] => {
            rep.state = State::Blank;
            rep.issue("g2_inconnu", Level::Info, GEN2_UNKNOWN);
            return Ok(());
        }
        _ => {
            rep.refuse("Sauvegarde 2G ambiguë : rien n'est modifié.");
            return Ok(());
        }
    };
    rep.family = Some(family);
    let mut save = Gen2::shell(raw, family);
    let (main_ok, backup_ok) = (save.main_ok(), save.backup_ok());
    if main_ok {
        rep.issue("g2_principal", Level::Info, "Copie principale valide.");
        if !backup_ok {
            rep.issue(
                "g2_secours",
                Level::Info,
                "Copie de secours abîmée : le jeu la réécrit au prochain chargement.",
            );
        }
    } else if backup_ok {
        rep.state = State::Backup;
        rep.issue(
            "g2_principal",
            Level::Warning,
            "Copie principale abîmée : le jeu chargera la copie de secours et la recopiera.",
        );
        rep.offer_safe(
            Action::Gen2Restore,
            "Recopier la copie de secours sur la copie principale (ce que fait le jeu)",
        );
        save.restore_from_backup();
    } else {
        rep.issue(
            "g2_copies",
            Level::Error,
            "Les deux copies sont abîmées : le jeu annoncera une sauvegarde corrompue.",
        );
        rep.offer(
            Action::Gen2Recalc,
            "Recalculer les sommes de contrôle (données acceptées telles quelles)",
        );
        return Ok(());
    }
    let base = save.party_base();
    let count = save.raw.peek8(base);
    if count > 6 {
        rep.issue(
            "g2_equipe",
            Level::Error,
            format!("Équipe : {count} Pokémon annoncés (6 au maximum)."),
        );
        let keep = gen2_list_len(&save.raw, base, 6);
        rep.offer(
            Action::Gen2PartyCount,
            format!("Équipe : ramener le nombre à {keep}"),
        );
    }
    for b in 0..14 {
        let base = save.box_base(b);
        let count = save.raw.peek8(base);
        if usize::from(count) > gen2::BOX_SLOTS {
            let shown = b + 1;
            rep.issue(
                format!("g2_boite_{b}"),
                Level::Error,
                format!("Boîte {shown} : {count} Pokémon annoncés (20 au maximum)."),
            );
            let keep = gen2_list_len(&save.raw, base, gen2::BOX_SLOTS);
            rep.offer(
                Action::Gen2BoxCount(b),
                format!("Boîte {shown} : ramener le nombre à {keep}"),
            );
        }
    }
    scan_checked(rep, &Save::from_body(Body::Gen2(save)), context)?;
    if !main_ok {
        rep.fixes.retain(|fix| fix.action == Action::Gen2Restore);
    }
    Ok(())
}

pub(crate) fn box_count(gen: u8) -> u32 {
    match gen {
        3 => 14,
        4 => 18,
        _ => 24,
    }
}

fn decode(gen: u8, raw: &[u8]) -> Option<Decoded> {
    if gen == 3 {
        decode_pk3(raw)
    } else {
        decode_pk45(raw, gen)
    }
}

pub(crate) fn repack(gen: u8, raw: &[u8]) -> Result<Vec<u8>> {
    if gen == 3 {
        pk3_pack(&pk3_unpack(raw)?)
    } else {
        pk45_pack(&pk45_unpack(raw)?)
    }
}

fn bad_egg_flag(gen: u8, raw: &[u8]) -> Result<bool> {
    if gen == 3 {
        Ok(raw.byte(0x13)? & 1 != 0)
    } else {
        Ok(raw.le16(4)? & 4 != 0)
    }
}

struct Hard {
    species_ok: bool,
    notes: Vec<Note>,
}

fn known_move(gen: u8, number: u16) -> bool {
    number <= move_max(gen, Family::Usum)
}

fn unknown_item(mon: &Mon, context: &Context) -> bool {
    mon.item != 0
        && context
            .pockets
            .is_some_and(|pockets| !pockets.contains_key(&u32::from(mon.item)))
}

fn hard_errors(gen: u8, mon: &Mon, context: &Context) -> Result<Hard> {
    let table = context.known_table();
    let proof = if table.is_some() {
        Level::Error
    } else {
        Level::Warning
    };
    let species_ok = match (table, mon.species) {
        (Some(table), species) => species.is_some_and(|species| table.contains_key(&species)),
        (None, Some(species)) => (1..=dex_max(gen)).contains(&species),
        (None, None) => return Err(unknown_species()),
    };
    let mut notes = Vec::new();
    if !species_ok {
        let species = mon
            .species
            .map_or("None".to_string(), |species| species.to_string());
        notes.push(Note {
            level: proof,
            text: format!("Espèce n° {species} inexistante dans ce jeu."),
        });
    }
    let unknown: Vec<String> = mon
        .moves
        .iter()
        .filter(|mv| !known_move(gen, **mv))
        .map(u16::to_string)
        .collect();
    if !unknown.is_empty() {
        notes.push(Note {
            level: proof,
            text: format!("Attaque inconnue (n° {}).", unknown.join(", ")),
        });
    }
    if unknown_item(mon, context) {
        notes.push(Note {
            level: Level::Error,
            text: format!("Objet tenu inconnu (n° {}).", mon.item),
        });
    }
    Ok(Hard { species_ok, notes })
}

pub(crate) fn max_pp(gen: u8, mon: &Mon, slot: usize) -> Option<u32> {
    let number = mon.moves.get(slot).copied().filter(|number| *number != 0)?;
    let base = u32::from(move_pp(gen, number));
    (base != 0).then(|| base + base * u32::from(mon.pp_ups.of(slot)) / 5)
}

struct MonScan<'a> {
    rep: &'a mut Report,
    place: Where,
    notes: Vec<Note>,
}

impl MonScan<'_> {
    fn add(&mut self, level: Level, text: impl Into<String>) {
        self.notes.push(Note {
            level,
            text: text.into(),
        });
    }

    fn offer(&mut self, fix: MonFix, label: &str) {
        self.rep.offer(Action::Mon(self.place, fix), label);
    }

    fn offer_safe(&mut self, fix: MonFix, label: &str) {
        self.rep.offer_safe(Action::Mon(self.place, fix), label);
    }

    fn offer_removal(&mut self) {
        let action = Action::Mon(self.place, MonFix::Remove);
        self.rep.push_fix(action, REMOVE, false, Risk::Destructive);
    }

    fn check_moves(&mut self, gen: u8, mon: &Mon) {
        let good: Vec<u16> = mon
            .moves
            .iter()
            .copied()
            .filter(|mv| *mv != 0 && known_move(gen, *mv))
            .collect();
        if mon.moves.iter().any(|mv| !known_move(gen, *mv)) {
            if !good.is_empty() {
                self.offer(MonFix::Moves, "Retirer les attaques inconnues");
            }
        } else {
            if good.is_empty() && !mon.egg {
                self.add(Level::Warning, "Aucune attaque.");
            }
            let over = (0..4).any(|slot| {
                mon.moves.get(slot).is_some_and(|mv| *mv != 0)
                    && u32::from(mon.pp.peek8(slot)) > max_pp(gen, mon, slot).unwrap_or(255)
            });
            if over {
                self.add(Level::Warning, "PP au-delà du maximum.");
                self.offer(MonFix::Pp, "Ramener les PP au maximum");
            }
        }
        if good.iter().collect::<BTreeSet<_>>().len() != good.len() {
            self.add(Level::Warning, "La même attaque deux fois.");
        }
    }

    fn check_level(&mut self, growth: u8, mon: &Mon) {
        let level = level_for_exp(growth, mon.exp);
        if mon.exp > exp_for_level(growth, 100) {
            self.add(Level::Warning, "Expérience au-delà du niveau 100.");
            self.offer_safe(MonFix::Exp, "Ramener l'expérience au maximum du niveau 100");
        } else if let Some(shown) = mon
            .level
            .filter(|shown| self.place.is_party() && *shown != 0)
        {
            if u32::from(shown) != level {
                self.add(
                    Level::Warning,
                    format!("Niveau {shown} mais expérience du niveau {level}."),
                );
                self.offer_safe(
                    MonFix::Level,
                    "Recalculer niveau et stats depuis l'expérience",
                );
            }
        }
    }

    fn check(&mut self, gen: u8, mon: &Mon, context: &Context) -> Result<()> {
        let hard = hard_errors(gen, mon, context)?;
        self.notes.extend(hard.notes);
        if !hard.species_ok {
            self.offer_removal();
            return Ok(());
        }
        self.check_moves(gen, mon);
        if unknown_item(mon, context) {
            self.offer(MonFix::Item, "Retirer l'objet tenu inconnu");
        }
        let effort: u32 = mon.evs.iter().map(|ev| u32::from(*ev)).sum();
        if effort > 510 {
            self.add(
                Level::Warning,
                format!("EV : {effort} au total (510 maximum)."),
            );
        }
        let stats = mon
            .species
            .and_then(|species| context.known_table()?.get(&species));
        if let Some(stats) = stats.filter(|_| !mon.egg) {
            self.check_level(stats[GROWTH], mon);
        }
        Ok(())
    }
}

fn scan_one(rep: &mut Report, gen: u8, place: Where, raw: &[u8], context: &Context) -> Result<()> {
    let Some(decoded) = decode(gen, raw) else {
        return Ok(());
    };
    let mut scan = MonScan {
        rep,
        place,
        notes: Vec::new(),
    };
    if bad_egg_flag(gen, raw)? {
        scan.add(
            Level::Error,
            "Marqué « Mauvais Œuf » par le jeu : ses données ont été altérées.",
        );
        scan.offer_removal();
    } else if let Decoded::Good(mon) = &decoded {
        scan.check(gen, mon, context)?;
    } else {
        scan.add(
            Level::Error,
            "Somme de contrôle fausse : le jeu l'affichera comme « Mauvais Œuf ».",
        );
        if let Some(Decoded::Good(fixed)) = decode(gen, &repack(gen, raw)?) {
            if hard_errors(gen, &fixed, context)?.notes.is_empty() {
                scan.offer(
                    MonFix::Checksum,
                    "Recalculer sa somme de contrôle (données plausibles, mais non garanties)",
                );
            }
        }
        scan.offer_removal();
    }
    let issues = scan.notes;
    push_mon(rep, place, &decoded, issues);
    Ok(())
}

fn push_mon(rep: &mut Report, place: Where, mon: &Decoded, issues: Vec<Note>) {
    if !issues.is_empty() {
        rep.mons.push(MonReport {
            place,
            species: mon.species(),
            name: mon.nickname().to_string(),
            issues,
        });
    }
}

pub(crate) fn real_party_len(save: &Save) -> u32 {
    (0..6)
        .find(|slot| save.read_mon(Where::Party(*slot)).part(0, 4) == [0; 4])
        .unwrap_or(6)
}

fn scan_345(rep: &mut Report, save: &Save, context: &Context) -> Result<()> {
    let gen = save.gen();
    let count = save.party_count()?;
    if count > 6 {
        let keep = real_party_len(save);
        rep.issue(
            "equipe",
            Level::Error,
            format!("Équipe : {count} Pokémon annoncés (6 au maximum)."),
        );
        rep.offer(
            Action::PartyCount,
            format!("Équipe : ramener le nombre à {keep}"),
        );
    }
    for slot in 0..count.min(6) {
        let place = Where::Party(slot);
        scan_one(rep, gen, place, &save.read_mon(place), context)?;
    }
    for b in 0..box_count(gen) {
        for slot in 0..30 {
            let place = Where::Box(b, slot);
            scan_one(rep, gen, place, &save.read_mon(place), context)?;
        }
    }
    Ok(())
}

fn capitalized(text: &str) -> String {
    let mut glyphs = text.chars();
    let first = glyphs.next().map(char::to_uppercase);
    first.into_iter().flatten().chain(glyphs).collect()
}

fn scan_checked(rep: &mut Report, save: &Save, context: &Context) -> Result<()> {
    let party = (0..).map(Where::Party).zip(save.party());
    let boxes = (0..).zip(save.pc().0).flat_map(|(b, mons)| {
        (0..)
            .map(move |slot| Where::Box(b, slot))
            .zip(mons)
            .collect::<Vec<_>>()
    });
    for (place, mon) in party.chain(boxes) {
        let Some(mon) = mon else {
            continue;
        };
        let issues = if mon.is_bad() {
            vec![Note {
                level: Level::Error,
                text: UNREADABLE.into(),
            }]
        } else {
            check_mon(
                save.gen(),
                Some(&mon),
                context.known_table(),
                context.pockets,
                save.family(),
            )?
            .iter()
            .map(|text| Note {
                level: Level::Warning,
                text: capitalized(text) + ".",
            })
            .collect()
        };
        push_mon(rep, place, &mon, issues);
    }
    Ok(())
}

fn diagnose_ctr(rep: &mut Report, raw: &[u8], context: &Context) -> Result<()> {
    let gen = if gen6_family(raw.len()).is_some() {
        6
    } else {
        7
    };
    rep.gen = Some(gen);
    if is_blank(raw) {
        set_blank(rep);
        return Ok(());
    }
    let (ctr, problems) = match Ctr::open(raw, gen, context.key) {
        Ok(opened) => opened,
        Err(error) if error.kind != Kind::Value => return Err(error),
        Err(error) if error.message.contains("vide") => {
            set_blank(rep);
            return Ok(());
        }
        Err(error) => {
            rep.refuse(error.message);
            return Ok(());
        }
    };
    rep.family = Some(ctr.family);
    for problem in &problems {
        rep.issue(
            format!("ctr_{problem}"),
            Level::Error,
            capitalized(problem) + ".",
        );
    }
    if problems
        .iter()
        .any(|problem| problem.contains("somme") || problem.contains("signature"))
    {
        rep.offer(
            Action::CtrRecalc,
            "Recalculer les sommes de contrôle 3DS (pas de copie de secours : données acceptées \
             telles quelles)",
        );
    }
    if problems.is_empty() {
        let count = ctr.blocks.len();
        rep.issue(
            "ctr_ok",
            Level::Info,
            format!("Les {count} blocs de la sauvegarde sont valides."),
        );
    }
    if !problems.iter().any(|problem| problem == "équipe illisible") {
        scan_checked(rep, &Save::from_body(Body::Ctr(ctr)), context)?;
    }
    Ok(())
}

fn diagnose_nds(rep: &mut Report, raw: &[u8], context: &Context) -> Result<()> {
    if is_blank(raw) {
        rep.gen = Some(if gen5_key(context.key).is_some() {
            5
        } else {
            4
        });
        set_blank(rep);
        return Ok(());
    }
    let Some(found) = nds_identify(raw)? else {
        rep.refuse("Sauvegarde DS non reconnue.");
        return Ok(());
    };
    if nds_key(context.key).is_some_and(|expected| expected != found) {
        rep.refuse(ROM_MISMATCH);
        return Ok(());
    }
    rep.gen = Some(found.0);
    rep.family = Some(found.1);
    if found.0 == 4 {
        diagnose_gen4(rep, raw, found.1, context)
    } else {
        diagnose_gen5(rep, raw, found.1, context)
    }
}

fn gen5_block_name(index: usize) -> String {
    match index {
        0 => "noms des boîtes".into(),
        1..=24 => format!("boîte {index}"),
        25 => "sac".into(),
        26 => "équipe".into(),
        27 => "dresseur".into(),
        _ => format!("n° {index}"),
    }
}

fn diagnose_gen5(rep: &mut Report, raw: &[u8], family: Family, context: &Context) -> Result<()> {
    let blocks = gen5::data_blocks(family);
    let backup = gen5::backup_at(family);
    let table_ok = gen5::block_ok(raw, 0, &gen5::table_block(family))?;
    let (mut table_bad, mut backup_bad) = (!table_ok, 0);
    for (i, block) in blocks.iter().enumerate() {
        let sum = gen5::block_sum(raw, 0, block);
        let mirrored = raw.le16(block.mirror)? == sum;
        if sum == raw.le16(block.check)? {
            table_bad |= !mirrored;
            if !gen5::block_ok(raw, backup, block)? {
                backup_bad += 1;
            }
            continue;
        }
        let name = gen5_block_name(i);
        let id = format!("g5_{i}");
        if table_ok && mirrored {
            rep.issue(
                id,
                Level::Error,
                format!(
                    "Bloc {name} : somme de contrôle abîmée, données intactes (confirmées par la \
                     table)."
                ),
            );
            rep.offer_safe(
                Action::Gen5Checksum(i),
                format!("Bloc {name} : réécrire sa somme de contrôle"),
            );
        } else if gen5::block_ok(raw, backup, block)? {
            rep.issue(
                id,
                Level::Error,
                format!("Bloc {name} abîmé ; sa copie de secours est saine."),
            );
            rep.offer(
                Action::Gen5Restore(i),
                format!(
                    "Bloc {name} : reprendre la copie de secours (la progression enregistrée \
                     depuis sera perdue)"
                ),
            );
        } else {
            rep.issue(
                id,
                Level::Error,
                format!("Bloc {name} abîmé, sans copie de secours saine."),
            );
            rep.offer(
                Action::Gen5Recalc(i),
                format!(
                    "Bloc {name} : recalculer la somme de contrôle (données acceptées telles \
                     quelles)"
                ),
            );
        }
    }
    if table_bad {
        rep.issue(
            "g5_table",
            Level::Error,
            "Table des sommes de contrôle incohérente (données des blocs intactes).",
        );
        rep.offer_safe(
            Action::Gen5Table,
            "Réécrire la table des sommes de contrôle",
        );
    }
    if backup_bad > 0 {
        rep.issue(
            "g5_secours",
            Level::Info,
            format!(
                "Copie de secours abîmée pour {backup_bad} bloc(s) : elle sera réécrite à la \
                 prochaine sauvegarde."
            ),
        );
    }
    if rep.structure.is_empty() {
        let count = blocks.len() + 1;
        rep.issue(
            "g5_ok",
            Level::Info,
            format!("Les {count} blocs de la sauvegarde sont valides."),
        );
    }
    let (save, _) = Gen5::new(raw, family)?;
    scan_345(rep, &Save::from_body(Body::Gen5(save)), context)
}

fn is_korean(raw: &[u8], family: Family) -> Result<bool> {
    let (start, size) = gen4::block_span(family, Block::General);
    for copy in [0, gen4::COPY] {
        let end = copy + start + size;
        if raw.le32(end - 0xC)? as usize == size {
            let magic = raw.le32(end - 8)?;
            if magic == gen4::MAGIC || magic == gen4::MAGIC_KOREAN {
                return Ok(magic == gen4::MAGIC_KOREAN);
            }
        }
    }
    Ok(false)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CopyState {
    Ok,
    Empty,
    Damaged,
}

fn copy_state(raw: &[u8], family: Family, block: Block, copy: usize) -> Result<CopyState> {
    let (start, size) = gen4::block_span(family, block);
    let end = copy * gen4::COPY + start + size;
    Ok(if gen4::copy_footer(raw, family, block, copy)?.valid {
        CopyState::Ok
    } else if is_blank(raw.part(end - 0x14, end)) {
        CopyState::Empty
    } else {
        CopyState::Damaged
    })
}

fn gen4_recalc(
    rep: &mut Report,
    raw: &[u8],
    family: Family,
    block: Block,
    copy: usize,
) -> Result<()> {
    let footer = gen4::copy_footer(raw, family, block, copy)?;
    if footer.signed && !footer.valid {
        let (label, shown) = (block.label(), copy + 1);
        rep.offer(
            Action::Gen4Recalc(block, copy),
            format!(
                "Bloc {label}, copie {shown} : recalculer la somme de contrôle (données acceptées \
                 telles quelles)"
            ),
        );
    }
    Ok(())
}

fn diagnose_gen4(rep: &mut Report, raw: &[u8], family: Family, context: &Context) -> Result<()> {
    if is_korean(raw, family)? {
        rep.refuse("Sauvegarde coréenne : non prise en charge par le réparateur.");
        return Ok(());
    }
    let found = gen4::select(raw, family)?;
    let states = |block| -> Result<[CopyState; 2]> {
        Ok([
            copy_state(raw, family, block, 0)?,
            copy_state(raw, family, block, 1)?,
        ])
    };
    let blocks = [
        (Block::General, states(Block::General)?),
        (Block::Storage, states(Block::Storage)?),
    ];
    if matches!(found.status, Status::Empty | Status::Error) {
        return gen4_without_copy(rep, raw, family, &blocks);
    }
    gen4_active_copies(rep, raw, family, &blocks, &found)?;
    let (save, problems) = Gen4::new(raw, family)?;
    if problems.is_empty() {
        scan_345(rep, &Save::from_body(Body::Gen4(save)), context)?;
    }
    Ok(())
}

type BlockStates = [(Block, [CopyState; 2]); 2];

fn gen4_without_copy(
    rep: &mut Report,
    raw: &[u8],
    family: Family,
    blocks: &BlockStates,
) -> Result<()> {
    let [(_, general), _] = blocks;
    if *general == [CopyState::Empty; 2] {
        set_blank(rep);
        return Ok(());
    }
    for (block, states) in blocks {
        let (id, label) = (format!("g4_{}", block.name()), block.label());
        if states.contains(&CopyState::Ok) {
            continue;
        }
        if !states.contains(&CopyState::Damaged) {
            rep.issue(id, Level::Error, format!("Bloc {label} absent."));
            continue;
        }
        rep.issue(
            id,
            Level::Error,
            format!(
                "Bloc {label} : aucune copie valide, le jeu annoncera une sauvegarde corrompue."
            ),
        );
        for copy in [0, 1] {
            gen4_recalc(rep, raw, family, *block, copy)?;
        }
    }
    if blocks
        .iter()
        .all(|(_, states)| states.contains(&CopyState::Ok))
    {
        rep.issue(
            "g4_incoherent",
            Level::Error,
            "Les blocs général et boîtes ne concordent pas : le jeu annoncera une sauvegarde \
             corrompue.",
        );
    }
    Ok(())
}

fn gen4_active_copies(
    rep: &mut Report,
    raw: &[u8],
    family: Family,
    blocks: &BlockStates,
    found: &Selection,
) -> Result<()> {
    let mut warned = false;
    for ((block, [first, second]), active) in blocks.iter().zip(found.chosen()) {
        let active = active.unwrap_or(0);
        let (other, state) = if active == 0 { (1, second) } else { (0, first) };
        let (name, label) = (block.name(), block.label());
        rep.issue(
            format!("g4_{name}_actif"),
            Level::Info,
            format!(
                "Bloc {label} : copie {} valide, c'est celle que le jeu charge.",
                active + 1
            ),
        );
        if *state != CopyState::Damaged {
            continue;
        }
        let a = gen4::copy_footer(raw, family, *block, other)?;
        let b = gen4::copy_footer(raw, family, *block, active)?;
        let order = counter_cmp(a.count, b.count).then_with(|| counter_cmp(a.block, b.block));
        let id = format!("g4_{name}_{other}");
        let shown = other + 1;
        if order == Ordering::Greater {
            warned = true;
            rep.state = State::Backup;
            rep.issue(
                id,
                Level::Warning,
                format!(
                    "Bloc {label} : la copie la plus récente ({shown}) est abîmée, le jeu chargera \
                     la précédente et la progression enregistrée depuis sera perdue."
                ),
            );
            gen4_recalc(rep, raw, family, *block, other)?;
        } else {
            rep.issue(
                id,
                Level::Info,
                format!(
                    "Bloc {label} : ancienne copie {shown} abîmée. Le jeu peut afficher « Fichier \
                     de sauvegarde corrompu » puis charger ta partie normalement ; sauvegarde en \
                     jeu pour la remplacer."
                ),
            );
        }
    }
    if !warned && found.chosen() != found.newest {
        rep.state = State::Backup;
        rep.issue(
            "g4_incoherent",
            Level::Warning,
            "Les copies les plus récentes des blocs général et boîtes ne concordent pas : le jeu \
             chargera la sauvegarde précédente.",
        );
    }
    Ok(())
}

fn gen3_detail(slot: &SlotReport) -> String {
    let listed = |ids: &[usize]| {
        ids.iter()
            .map(usize::to_string)
            .collect::<Vec<_>>()
            .join(", ")
    };
    let mut parts = Vec::new();
    if !slot.bad.is_empty() {
        parts.push(format!("sommes fausses : sections {}", listed(&slot.bad)));
    }
    if !slot.missing.is_empty() {
        parts.push(format!("sections absentes : {}", listed(&slot.missing)));
    }
    parts.join(" ; ")
}

fn gen3_recalc(rep: &mut Report, index: usize, slot: &SlotReport) {
    if slot.complete {
        rep.offer(
            Action::Gen3Recalc(index),
            format!(
                "Recalculer les sommes de contrôle de l'emplacement {} (ses données seront \
                 acceptées telles quelles)",
                index + 1
            ),
        );
    }
}

fn diagnose_gen3(rep: &mut Report, raw: &[u8], context: &Context) -> Result<()> {
    rep.gen = Some(3);
    if is_blank(raw.part(0, 0x1C000)) {
        set_blank(rep);
        return Ok(());
    }
    let slots = [slot_report(raw, 0)?, slot_report(raw, 1)?];
    let [first, second] = &slots;
    if slots.iter().all(|slot| slot.status == SlotStatus::Empty) {
        set_blank(rep);
        return Ok(());
    }
    let japanese = slots
        .iter()
        .flat_map(|slot| &slot.sectors)
        .any(|(at, id)| *id == 0 && raw.part(at + 6, at + 8) == [0, 0]);
    if japanese {
        rep.refuse("Sauvegarde japonaise : non prise en charge par le réparateur.");
        return Ok(());
    }
    let first_active = match (first.status, second.status) {
        (SlotStatus::Ok, SlotStatus::Ok) => {
            counter_cmp(first.counter, second.counter) != Ordering::Less
        }
        (SlotStatus::Ok, _) => true,
        (_, SlotStatus::Ok) => false,
        _ => {
            rep.issue(
                "g3_aucun",
                Level::Error,
                "Aucun emplacement valide : le jeu annoncera une sauvegarde corrompue.",
            );
            for (i, slot) in slots.iter().enumerate() {
                if slot.status == SlotStatus::Error {
                    rep.issue(
                        format!("g3_slot{i}"),
                        Level::Error,
                        format!("Emplacement {} : {}.", i + 1, gen3_detail(slot)),
                    );
                    gen3_recalc(rep, i, slot);
                }
            }
            return Ok(());
        }
    };
    let (active, used, other, left) = if first_active {
        (1, first, 1, second)
    } else {
        (2, second, 0, first)
    };
    rep.issue(
        "g3_actif",
        Level::Info,
        format!(
            "Emplacement {active} valide (compteur {}) : c'est celui que le jeu charge.",
            used.counter
        ),
    );
    if left.status == SlotStatus::Error {
        let (id, shown) = (format!("g3_slot{other}"), other + 1);
        if counter_cmp(left.counter, used.counter) == Ordering::Greater {
            rep.state = State::Backup;
            rep.issue(
                id,
                Level::Warning,
                format!(
                    "La dernière sauvegarde (emplacement {shown}) est abîmée ({}) : le jeu \
                     chargera la précédente et la progression enregistrée depuis sera perdue.",
                    gen3_detail(left)
                ),
            );
            gen3_recalc(rep, other, left);
        } else {
            rep.issue(
                id,
                Level::Info,
                format!(
                    "Ancien emplacement {shown} abîmé : sans conséquence, il sera remplacé à la \
                     prochaine sauvegarde."
                ),
            );
        }
    }
    let (save, _) = Gen3::new(raw)?;
    if gen3_identity_problem(&save, None) == Some(GEN3_UNSURE) {
        rep.refuse(GEN3_UNSURE);
        return Ok(());
    }
    rep.family = Some(save.family);
    scan_345(rep, &Save::from_body(Body::Gen3(save)), context)
}
