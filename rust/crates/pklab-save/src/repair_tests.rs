use super::*;
use crate::report::{Issue, MonReport, Note};

fn placed(place: Where, times: usize) -> Report {
    let mut rep = Report::new(Some(3));
    let note = Note {
        level: Level::Error,
        text: "Données illisibles (somme de contrôle fausse).".into(),
    };
    rep.mons.push(MonReport {
        place,
        species: Some(1),
        name: String::new(),
        issues: vec![note; times],
    });
    rep
}

#[test]
fn new_errors_count_by_place_and_occurrence() {
    let none = BTreeSet::new();
    let before = placed(Where::Box(0, 1), 1);
    assert!(has_new_errors(&before, &placed(Where::Box(0, 2), 1), &none));
    assert!(has_new_errors(&before, &placed(Where::Box(0, 1), 2), &none));
    assert!(!has_new_errors(&before, &before, &none));
    let mut structure = Report::new(Some(3));
    structure.structure.push(Issue {
        id: "x".into(),
        level: Level::Error,
        text: "x".into(),
    });
    assert!(has_new_errors(&before, &structure, &none));
}

#[test]
fn removed_party_members_shift_the_following_places() {
    let removed = BTreeSet::from([0]);
    let before = placed(Where::Party(2), 1);
    assert!(!has_new_errors(
        &before,
        &placed(Where::Party(1), 1),
        &removed
    ));
    assert!(has_new_errors(
        &before,
        &placed(Where::Party(2), 1),
        &removed
    ));
}

fn blank_gen5() -> Vec<u8> {
    let family = Family::Bw;
    let mut raw = vec![0; 0x80000];
    let backup = gen5::backup_at(family);
    for (slot, item) in [(0, 999), (1, 0)] {
        let mut pk = pk45_unpack(&[0; 220]).unwrap();
        pk.head.put32(0, 0x1234_5678 + slot as u32).unwrap();
        let [a, b, c, d] = &mut pk.parts;
        a.put16(0, 1).unwrap();
        a.put16(2, item).unwrap();
        b.put16(0, 33).unwrap();
        c.fill(0xFF);
        d.fill(0xFF);
        let raw_mon = pk45_pack(&pk).unwrap();
        raw.store(gen5::PARTY_AT + 4 + 220 * slot, &raw_mon)
            .unwrap();
    }
    raw.put32(gen5::PARTY_AT, 2).unwrap();
    seal(&mut raw);
    let main = raw[..backup].to_vec();
    raw.store(backup, &main).unwrap();
    raw
}

fn seal(raw: &mut [u8]) {
    for block in gen5::data_blocks(Family::Bw) {
        let sum = gen5::block_sum(raw, 0, &block);
        raw.put16(block.check, sum).unwrap();
        raw.put16(block.mirror, sum).unwrap();
    }
    let table = gen5::table_block(Family::Bw);
    let sum = gen5::block_sum(raw, 0, &table);
    raw.put16(table.check, sum).unwrap();
}

#[test]
fn bytes_outside_fixed_zones_must_stay_identical() {
    let raw = blank_gen5();
    let pockets = [(1, 1)].into_iter().collect();
    let context = Context {
        key: Some("POKEMON B"),
        table: None,
        pockets: Some(&pockets),
    };
    let ids = ["mon:party.0:item"];
    let outside = |raw: &[u8], gen, family, chosen: &[Action], table: Option<&SpeciesTable>| {
        let mut out = apply(raw, gen, family, chosen, table)?;
        out[0x19410] ^= 1;
        seal(&mut out);
        Ok(out)
    };
    let other_mon = |raw: &[u8], gen, family, chosen: &[Action], table: Option<&SpeciesTable>| {
        let mut out = apply(raw, gen, family, chosen, table)?;
        let at = gen5::PARTY_AT + 4 + 220;
        let mut pk = pk45_unpack(&out[at..at + 220])?;
        pk.parts[0].put32(8, 1234)?;
        out.store(at, &pk45_pack(&pk)?)?;
        seal(&mut out);
        Ok(out)
    };
    let tries: [Apply<'_>; 2] = [&outside, &other_mon];
    for bad in tries {
        let error = repair_with(&raw, &ids, &context, bad).unwrap_err();
        assert_eq!(error.message, INTACT);
    }
    let (_, after) = repair_with(&raw, &ids, &context, &apply).unwrap();
    assert!(after
        .mons
        .iter()
        .all(|mon| mon.issues.iter().all(|note| note.level != Level::Error)));
}

#[test]
fn save_written_after_the_backup_is_never_overwritten() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Noire.sav");
    fs::write(&path, b"avant").unwrap();
    write_backup(&path, b"avant", Some(0), "avant_reparation").unwrap();
    fs::write(&path, b"emulateur").unwrap();
    let error =
        replace_if_unchanged(&path, b"apres", &sha256(b"avant"), None, CHANGED).unwrap_err();
    assert_eq!(error.message, CHANGED);
    assert_eq!(fs::read(&path).unwrap(), b"emulateur");
    assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 2);
}
