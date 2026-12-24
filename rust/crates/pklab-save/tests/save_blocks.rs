mod common;

use common::repair::{load, Raws};
use pklab_save::data::item_pockets_default;
use pklab_save::family::{GEN3_UNSURE, ROM_MISMATCH};
use pklab_save::gen3::Gen3;
use pklab_save::gen4::{self, Block, Gen4, Status};
use pklab_save::gen5::{self, Gen5};
use pklab_save::save::counter_cmp;
use pklab_save::{file, Body, Family, Save, Where};
use std::cmp::Ordering;

const PT: &str = "gen4_PT_((1, 3), (1, 2))_((1, 1), None)";

fn active(raw: &[u8], family: Family) -> [usize; 2] {
    let (save, _) = Gen4::new(raw, family).unwrap();
    [save.general_at, save.storage_at]
}

fn put(raw: &mut [u8], at: usize, bytes: &[u8]) {
    raw[at..at + bytes.len()].copy_from_slice(bytes);
}

fn word(raw: &[u8], at: usize) -> [u8; 2] {
    [raw[at], raw[at + 1]]
}

#[test]
fn gen4_counters_choose_the_active_copy() {
    let raws = load();
    let general = |name, family| active(raws.fixture(name), family)[0];
    assert_eq!(general(PT, Family::Pt), 0);
    let newer_second = "gen4_DP_((1, 2), (1, 3))_((1, 1), None)";
    assert_eq!(general(newer_second, Family::Dp), 0x40000);
    let major = "gen4_PT_((2, 0), (1, 9))_((2, 1), None)";
    assert_eq!(general(major, Family::Pt), 0);
    let mut raw = raws.fixture(PT).to_vec();
    raw[0x20] ^= 0xFF;
    assert_eq!(active(&raw, Family::Pt)[0], 0x40000);
}

#[test]
fn hgss_counter_is_the_footer_word_not_data() {
    let raws = load();
    let mut raw = raws.fixture("gen4_HGSS_((0,), (1,))_((0,), (1,))").to_vec();
    let (start, size) = gen4::block_span(Family::Hgss, Block::General);
    put(&mut raw, start + size - 0x14, &5u32.to_le_bytes());
    gen4::fix_block(&mut raw, Family::Hgss, Block::General, start).unwrap();
    let storage = gen4::block_span(Family::Hgss, Block::Storage).0;
    assert_eq!(active(&raw, Family::Hgss), [0x40000, 0x40000 + storage]);
}

#[test]
fn altered_footer_signature_or_block_id_is_not_valid() {
    let raws = load();
    for family in [Family::Pt, Family::Dp, Family::Hgss] {
        let name = format!("gen4_{}_((1, 3), (1, 2))_((1, 1), (1, 1))", family.as_str());
        let mut raw = raws.fixture(&name).to_vec();
        let (start, size) = gen4::block_span(family, Block::General);
        let end = start + size;
        put(&mut raw, end - gen4::footer_size(family), &[2, 0, 0, 0]);
        put(&mut raw, end - 8, &0x1234_5678u32.to_le_bytes());
        gen4::fix_block(&mut raw, family, Block::General, start).unwrap();
        assert!(!gen4::block_ok(&raw, family, Block::General, start).unwrap());
        assert_eq!(active(&raw, family)[0], 0x40000, "{family:?}");
    }
    let mut raw = raws.fixture(PT).to_vec();
    let (start, size) = gen4::block_span(Family::Pt, Block::General);
    raw[start + size - 4] = 1;
    gen4::fix_block(&mut raw, Family::Pt, Block::General, start).unwrap();
    assert!(!gen4::block_ok(&raw, Family::Pt, Block::General, start).unwrap());
}

#[test]
fn counter_wrap_is_only_ffffffff_to_zero() {
    assert_eq!(counter_cmp(u32::MAX, 4), Ordering::Greater);
    assert_eq!(counter_cmp(0, u32::MAX), Ordering::Greater);
    assert_eq!(counter_cmp(u32::MAX, 0), Ordering::Less);
    let raws = load();
    let name = "gen4_PT_((4294967295, 1), (4, 1))_((4294967295, 1), (4, 1))";
    assert_eq!(active(raws.fixture(name), Family::Pt)[0], 0);
}

#[test]
fn gen4_general_and_boxes_must_agree() {
    let raws = load();
    let platinum = raws.fixture("gen4_PT_((2, 2), (3, 3))_((2, 2), None)");
    let found = gen4::select(platinum, Family::Pt).unwrap();
    let chosen = (found.status, found.general, found.storage);
    assert_eq!(chosen, (Status::Backup, Some(0), Some(0)));
    assert_eq!(active(platinum, Family::Pt)[0], 0);
    let hgss = raws.fixture("gen4_HGSS_((5,), (4,))_(None, (4,))");
    let found = gen4::select(hgss, Family::Hgss).unwrap();
    let chosen = (found.status, found.general, found.storage);
    assert_eq!(chosen, (Status::Backup, Some(1), Some(1)));
    assert_eq!(active(hgss, Family::Hgss)[0], 0x40000);
    let torn = raws.fixture("gen4_HGSS_((5,), None)_(None, (5,))");
    let found = gen4::select(torn, Family::Hgss).unwrap();
    assert_eq!(found.status, Status::Error);
    assert!(!Gen4::new(torn, Family::Hgss).unwrap().1.is_empty());
}

#[test]
fn gen3_slot_is_the_newest_valid_one() {
    let raws = load();
    let (save, problems) = Gen3::new(raws.fixture("gen3_1_2")).unwrap();
    assert_eq!((save.slot, save.family), (1, Family::Frlg));
    assert!(problems.is_empty());
    assert_eq!(save.party()[0].as_ref().unwrap().species(), Some(1));
    let mut raw = raws.fixture("gen3_5_6").to_vec();
    raw[0xE000 + 0x1000 + 0x500] ^= 0xFF;
    let (save, problems) = Gen3::new(&raw).unwrap();
    assert_eq!((save.slot, problems.len()), (0, 0));
    let slot = |name| Gen3::new(raws.fixture(name)).unwrap().0.slot;
    assert_eq!(slot("gen3_4294967295_0"), 1);
    assert_eq!(slot("gen3_4294967295_4"), 0);
}

const GEN5: [(Family, &str); 2] = [(Family::Bw, "gen5_BW"), (Family::B2w2, "gen5_B2W2")];

fn finished(raw: &[u8], family: Family, edit: impl FnOnce(&mut Gen5)) -> Vec<u8> {
    let (mut save, _) = Gen5::new(raw, family).unwrap();
    edit(&mut save);
    save.finish().unwrap()
}

fn backup_blocks_ok(out: &[u8], family: Family) -> bool {
    let backup = gen5::backup_at(family);
    gen5::data_blocks(family)
        .iter()
        .chain([&gen5::table_block(family)])
        .all(|block| gen5::block_ok(out, backup, block).unwrap())
}

#[test]
fn corrupt_main_block_does_not_overwrite_sane_backup() {
    let raws = load();
    for (family, name) in GEN5 {
        let mut raw = raws.fixture(name).to_vec();
        let d = gen5::backup_at(family);
        let good = raw[d + 0x3400..d + 0x4400].to_vec();
        raw[0x3400 + 0x20] ^= 0xFF;
        let out = finished(&raw, family, |_| {});
        assert_eq!(out[d + 0x3400..d + 0x4400], good);
        assert!(backup_blocks_ok(&out, family));
        let table = d + gen5::table_span(family).0;
        assert_eq!(word(&out, table + 8), word(&out, d + 0x43F2));
    }
}

#[test]
fn editing_an_initially_corrupt_block_is_refused_and_backup_kept() {
    let raws = load();
    let mut raw = raws.fixture("gen5_BW").to_vec();
    let d = gen5::backup_at(Family::Bw);
    let good = raw[d + 0x400..d + 0x1400].to_vec();
    raw[0x400 + 0x900] ^= 0xFF;
    let (mut save, _) = Gen5::new(&raw, Family::Bw).unwrap();
    save.write(Where::Box(0, 1), &[1; 136]).unwrap();
    assert!(gen5::block_ok(&save.raw, 0, &gen5::data_blocks(Family::Bw)[1]).unwrap());
    assert!(save.finish().is_err());
    let out = finished(&raw, Family::Bw, |save| {
        save.write(Where::Box(2, 0), &[2; 136]).unwrap();
    });
    assert_eq!(out[d + 0x400..d + 0x1400], good);
    assert_eq!(out[0x400..0x1400], raw[0x400..0x1400]);
}

#[test]
fn stale_main_table_entry_refuses_edit() {
    let raws = load();
    for (family, name) in GEN5 {
        let table = gen5::table_block(family);
        for reseal in [false, true] {
            let mut raw = raws.fixture(&format!("{name}_party")).to_vec();
            raw[table.at + 10] ^= 0x5A;
            if reseal {
                let sum = gen5::block_sum(&raw, 0, &table);
                put(&mut raw, table.check, &sum.to_le_bytes());
            }
            let mut save = Save::gen5(&raw, family).unwrap();
            save.set_money(4321).unwrap();
            assert!(save.to_bytes(&raw).is_err(), "{family:?} {reseal}");
        }
    }
}

#[test]
fn valid_changes_reach_the_backup_and_keep_it_coherent() {
    let raws = load();
    for (family, name) in GEN5 {
        let raw = raws.fixture(&format!("{name}_party"));
        let mut save = Save::gen5(raw, family).unwrap();
        save.set_money(4321).unwrap();
        let out = save.to_bytes(raw).unwrap();
        let d = gen5::backup_at(family);
        for block in gen5::data_blocks(family) {
            assert_eq!(word(&out, d + block.mirror), word(&out, d + block.check));
        }
        assert!(gen5::block_ok(&out, d, &gen5::table_block(family)).unwrap());
    }
    let d = gen5::backup_at(Family::Bw);
    let out = finished(raws.fixture("gen5_BW"), Family::Bw, |save| {
        save.write(Where::Box(0, 1), &[1; 136]).unwrap();
    });
    assert_eq!(out[d + 0x400 + 136..d + 0x400 + 272], [1; 136]);
    assert!(backup_blocks_ok(&out, Family::Bw));
}

fn refuses_money(raw: &[u8], key: Option<&str>) {
    let mut save = Save::open(raw, key).unwrap();
    assert!(save.read_only.is_some(), "{key:?}");
    save.set_money(1).unwrap();
    assert!(save.to_bytes(raw).is_err(), "{key:?}");
}

#[test]
fn ds_family_comes_from_the_save_not_the_rom() {
    let raws = load();
    let raw = raws.fixture("gen5_B2W2_party");
    let save = Save::open(raw, Some("POKEMON B")).unwrap();
    assert_eq!((save.gen(), save.family()), (5, Family::B2w2));
    assert!(save.problems.iter().any(|problem| problem == ROM_MISMATCH));
    refuses_money(raw, Some("POKEMON B"));
    let save = Save::open(raws.fixture(PT), Some("POKEMON B")).unwrap();
    assert_eq!((save.gen(), save.family()), (4, Family::Pt));
    assert!(save.read_only.is_some());
}

#[test]
fn matching_rom_stays_writable() {
    let raws = load();
    for (name, family, key) in [
        ("gen5_BW_party", Family::Bw, Some("POKEMON B")),
        ("gen5_B2W2_party", Family::B2w2, Some("POKEMON W2")),
        ("gen5_B2W2_party", Family::B2w2, None),
    ] {
        let raw = raws.fixture(name);
        let mut save = Save::open(raw, key).unwrap();
        assert_eq!((save.family(), save.read_only), (family, None));
        assert!(save.problems.is_empty());
        save.set_money(1234).unwrap();
        save.to_bytes(raw).unwrap();
    }
    let save = Save::open(raws.fixture(PT), Some("POKEMON PL")).unwrap();
    assert_eq!((save.family(), save.read_only), (Family::Pt, None));
}

#[test]
fn gen3_rom_contradiction_is_read_only() {
    let raws = load();
    let raw = raws.fixture("gen3");
    for (key, read_only) in [
        (Some("POKEMON EMER"), true),
        (Some("POKEMON RUBY"), true),
        (Some("POKEMON FIRE"), false),
        (Some("POKEMON LEAF"), false),
        (None, false),
    ] {
        let save = Save::open(raw, key).unwrap();
        assert_eq!(save.family(), Family::Frlg);
        assert_eq!(save.read_only.is_some(), read_only, "{key:?}");
    }
    refuses_money(raw, Some("POKEMON EMER"));
    let key_one = raws.fixture("emerald_key_one");
    refuses_money(key_one, None);
    refuses_money(key_one, Some("POKEMON EMER"));
}

#[test]
fn write_save_leaves_file_untouched_on_mismatch() {
    let raws = load();
    let raw = raws.fixture("gen5_B2W2");
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("s.sav");
    std::fs::write(&path, raw).unwrap();
    let mut save = file::open_save(&path, Some("POKEMON B")).unwrap();
    save.set_money(99).unwrap();
    assert!(file::write_save(&mut save, &path).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), raw);
    assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 1);
}

fn ruby_or_emerald(raws: &Raws, emerald: bool, word: u32, money: u32) -> &[u8] {
    let emerald = if emerald { "True" } else { "False" };
    raws.fixture(&format!("rse_{emerald}_{word:x}_{money}"))
}

#[test]
fn battle_tower_data_is_not_an_emerald_key() {
    let raws = load();
    for (emerald, word) in [
        (false, 0),
        (false, 0x0012_0034),
        (true, 0),
        (true, 0x89AB_CDEF),
    ] {
        let raw = ruby_or_emerald(&raws, emerald, word, 3000);
        let mut save = Save::open(raw, None).unwrap();
        assert_eq!(save.family(), Family::Rse);
        assert_eq!(save.trainer().unwrap().money, 3000);
        let wanted = if emerald { Family::E } else { Family::Rs };
        assert_eq!(save.item_family(), wanted);
        save.set_money(4321).unwrap();
        let out = save.to_bytes(raw).unwrap();
        let again = Save::open(&out, None).unwrap();
        assert_eq!(again.trainer().unwrap().money, 4321);
    }
}

#[test]
fn ruby_and_emerald_saves_follow_their_rom() {
    let raws = load();
    let read_only = |raw: &[u8], key| Save::open(raw, key).unwrap().read_only;
    for (emerald, wrong) in [
        (true, "POKEMON RUBY"),
        (true, "POKEMON SAPP"),
        (false, "POKEMON EMER"),
    ] {
        let raw = ruby_or_emerald(&raws, emerald, 5, 3000);
        assert_eq!(read_only(raw, Some(wrong)), Some(ROM_MISMATCH));
    }
    for word in [0, 5, 0x89AB_CDEF] {
        for key in [None, Some("POKEMON EMER")] {
            assert_eq!(
                read_only(ruby_or_emerald(&raws, true, word, 3000), key),
                None
            );
        }
        for key in [None, Some("POKEMON RUBY"), Some("POKEMON SAPP")] {
            assert_eq!(
                read_only(ruby_or_emerald(&raws, false, word, 3000), key),
                None
            );
        }
    }
    for emerald in [true, false] {
        for (money, wanted) in [(999_999, None), (1_000_000, Some(GEN3_UNSURE))] {
            let raw = ruby_or_emerald(&raws, emerald, 5, money);
            assert_eq!(read_only(raw, None), wanted);
        }
    }
    for key in [None, Some("POKEMON EMER")] {
        assert!(read_only(raws.fixture("rse_hack"), key).is_some());
    }
}

#[test]
fn write_mon_never_changes_the_save_length() {
    let raws = load();
    for name in ["gen5_B2W2", PT, "gen3"] {
        let mut save = Save::open(raws.fixture(name), None).unwrap();
        let before = save.read_mon(Where::Box(0, 0));
        let oversized = vec![1; before.len() + 96];
        assert!(save.write_mon(Where::Box(0, 0), &oversized).is_err());
        assert_eq!(save.read_mon(Where::Box(0, 0)), before);
    }
    assert!(!item_pockets_default(Family::B2w2).is_empty());
    assert!(matches!(
        Save::open(raws.fixture("gen2_C"), None).unwrap().body,
        Body::Gen2(_)
    ));
}
