mod common;

use common::repair::{load, Raws};
use common::TODAY;
use pklab_data::pyrand::PyRandom;
use pklab_save::check::check_mon;
use pklab_save::convert::analyse;
use pklab_save::data::{base_table, item_pockets_default};
use pklab_save::diagnose::diagnose_bytes;
use pklab_save::memecrypto;
use pklab_save::pk::{decode_pk3, decode_pk45, decode_pk6, pk6_decrypt};
use pklab_save::place::NewMon;
use pklab_save::repair::repair_bytes;
use pklab_save::{Changes, Context, Family, Save, Where};
use proptest::prelude::*;
use std::sync::OnceLock;

const NAMES: [&str; 22] = [
    "gen2_C",
    "gen2_GS",
    "gen3",
    "gen3_5_6",
    "rse_True_5_3000",
    "rse_False_0_3000",
    "emerald_key_one",
    "gen4_PT",
    "gen4_DP_((1, 2), (1, 3))_((1, 1), None)",
    "gen4_HGSS_((5,), (4,))_(None, (4,))",
    "gen4_HGSS_((0,), (1,))_((0,), (1,))",
    "gen5_BW",
    "gen5_BW_party",
    "gen5_B2W2",
    "gen5_B2W2_party",
    "gen5_ash",
    "gen6",
    "gen7_SM",
    "gen7_USUM",
    "sample_gen6",
    "sample_gen7",
    "sample_gen2",
];
const SIZES: [usize; 14] = [
    0, 1, 80, 0x7FFF, 0x8000, 0x8030, 0x8040, 0x20000, 0x20010, 0x65600, 0x6BE00, 0x6CC00, 0x76000,
    0x80000,
];
const KEYS: [Option<&str>; 8] = [
    None,
    Some("CRYSTAL"),
    Some("POKEMON EMER"),
    Some("POKEMON PL"),
    Some("POKEMON HG"),
    Some("POKEMON B2"),
    Some("POKEMON X"),
    Some("POKEMON US"),
];

fn raws() -> &'static Raws {
    static RAWS: OnceLock<Raws> = OnceLock::new();
    RAWS.get_or_init(load)
}

fn places(gen: u8) -> Vec<Where> {
    let mut out = vec![
        Where::Party(0),
        Where::Party(1),
        Where::Party(5),
        Where::Party(9),
        Where::Party(u32::MAX),
        Where::Box(0, 0),
        Where::Box(3, 3),
        Where::Box(13, 19),
        Where::Box(31, 29),
        Where::Box(40, 7),
    ];
    if gen > 2 {
        out.push(Where::Box(5, 5));
        out.push(Where::Box(200, 300));
    }
    out
}

fn read_everything(save: &Save) {
    let _ = save.trainer();
    let _ = save.bag();
    let _ = save.dex();
    let pockets = item_pockets_default(save.item_family());
    let table = base_table(save.gen());
    for mon in save.party().iter().chain(save.pc().0.iter().flatten()) {
        let _ = check_mon(
            save.gen(),
            mon.as_ref(),
            Some(table),
            Some(&pockets),
            save.family(),
        );
        let _ = check_mon(save.gen(), mon.as_ref(), None, None, save.family());
        let _ = mon.as_ref().map(|mon| mon.to_json());
    }
}

fn change_everything(save: &Save, seed: u64) {
    let changes = Changes {
        species: Some((seed % 900) as i64),
        level: Some((seed % 120) as i64),
        shiny: Some(seed.is_multiple_of(2)),
        nature: Some((seed % 30) as i64),
        moves: Some(vec![33, 0, (seed % 700) as i64, 1]),
        ivs: Some(vec![31; 6]),
        evs: Some(vec![1; 6]),
        nickname: Some("Zed".into()),
        ..Changes::default()
    };
    let wanted = NewMon {
        species: (seed % 830) as i64,
        level: 50,
        nature: 3,
        shiny: seed.is_multiple_of(3),
        moves: vec![33],
        ivs: None,
        today: TODAY,
    };
    for place in places(save.gen()) {
        let mut next = save.clone();
        let exported = next.export_mon(place);
        let _ = next.edit_mon(place, &changes, None);
        let _ = next.remove_mon(place);
        let mut rng = PyRandom::from_int(seed);
        let _ = next.create_mon(place, &wanted, None, None, &mut rng);
        if let Ok(Some(data)) = exported {
            let _ = next.import_mon(place, &data, None);
        }
        let _ = next.set_money(123);
        let _ = next.set_dex(&[1, 2, 700], &[1], None);
        let _ = next.to_bytes(&[]);
    }
}

fn examine(raw: &[u8], key: Option<&str>, seed: u64) {
    if let Ok(save) = Save::open(raw, key) {
        read_everything(&save);
        change_everything(&save, seed);
    }
    let pockets = item_pockets_default(Family::Bw);
    let context = Context {
        key,
        table: Some(base_table(5)),
        pockets: Some(&pockets),
    };
    for context in [context, Context::default()] {
        let rep = diagnose_bytes(raw, &context);
        for fix in rep.fixes.iter().take(6) {
            let _ = repair_bytes(raw, &[&fix.action.id()], &context);
        }
    }
    let _ = analyse(raw, &context);
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 48, failure_persistence: None, ..ProptestConfig::default() })]

    #[test]
    fn random_bytes_never_panic(
        size in prop::sample::select(SIZES.to_vec()),
        key in prop::sample::select(KEYS.to_vec()),
        seed in any::<u64>(),
        density in 1u32..=8,
    ) {
        let mut rng = PyRandom::from_int(seed);
        let raw: Vec<u8> = (0..size)
            .map(|_| if rng.below(8) < u64::from(density) { rng.below(256) as u8 } else { 0 })
            .collect();
        examine(&raw, key, seed);
    }

    #[test]
    fn mutated_saves_never_panic(
        name in prop::sample::select(NAMES.to_vec()),
        key in prop::sample::select(KEYS.to_vec()),
        seed in any::<u64>(),
        count in 0usize..200,
        value in prop::sample::select(vec![0u8, 1, 0x7F, 0x80, 0xFF]),
    ) {
        let mut raw = raws().fixture(name).to_vec();
        let mut rng = PyRandom::from_int(seed);
        for _ in 0..count {
            let at = rng.index(raw.len());
            raw[at] = if rng.below(2) == 0 { value } else { rng.below(256) as u8 };
        }
        examine(&raw, key, seed);
    }

    #[test]
    fn mutated_headers_never_panic(
        name in prop::sample::select(vec!["gen6", "gen7_SM", "gen7_USUM", "sample_gen6", "sample_gen7"]),
        seed in any::<u64>(),
        count in 1usize..40,
    ) {
        let mut raw = raws().fixture(name).to_vec();
        let mut rng = PyRandom::from_int(seed);
        let table = raw.len() - 0x1F0;
        for _ in 0..count {
            let at = table + 4 + rng.index(0x1EC);
            raw[at] = rng.below(256) as u8;
        }
        examine(&raw, None, seed);
    }

    #[test]
    fn truncated_or_extended_saves_never_panic(
        name in prop::sample::select(NAMES.to_vec()),
        cut in 0.0f64..1.3,
        wrapper in prop::sample::select(vec![
            &b""[..], b"ARDS000000000001", b"\x0d\0\0\0SharkPortSave\0\0\x0f\0", b"ADVSAVEG", b"NocashGbaBackup",
        ]),
        end in prop::sample::select(vec![&b""[..], b"|-DESMUME SAVE-|"]),
    ) {
        let mut raw = wrapper.to_vec();
        raw.extend(raws().fixture(name));
        raw.resize((raw.len() as f64 * cut) as usize, 0xFF);
        raw.extend(end);
        examine(&raw, None, 7);
    }

    #[test]
    fn any_mon_bytes_never_panic(raw in prop::collection::vec(any::<u8>(), 0..300)) {
        let _ = decode_pk3(&raw);
        let _ = decode_pk45(&raw, 4);
        let _ = decode_pk45(&raw, 5);
        let _ = decode_pk6(&raw);
        let _ = pk6_decrypt(&raw);
        let _ = memecrypto::verify(&raw);
        let _ = memecrypto::check_save(&raw);
        for name in ["gen2_C", "gen3", "gen4_PT", "gen5_BW_party", "sample_gen6", "sample_gen7"] {
            let mut save = Save::open(raws().fixture(name), None).unwrap();
            for place in [Where::Party(0), Where::Box(0, 0)] {
                let _ = save.import_mon(place, &raw, None);
                let _ = save.write_mon(place, &raw);
                let _ = save.party();
            }
        }
    }
}

#[test]
fn a_place_outside_the_save_is_refused_and_changes_nothing() {
    for (name, boxes, slots) in [
        ("gen2_C", 14, 20),
        ("gen3", 14, 30),
        ("gen4_PT", 18, 30),
        ("gen5_BW", 24, 30),
        ("gen5_B2W2", 24, 30),
        ("gen6", 31, 30),
        ("gen7_USUM", 32, 30),
    ] {
        let raw = raws().fixture(name);
        let mut save = Save::open(raw, None).unwrap();
        let before = save.to_bytes(raw).unwrap();
        let mon = save.read_mon(Where::Box(0, 0));
        for place in [
            Where::Box(boxes, 0),
            Where::Box(0, slots),
            Where::Box(u32::MAX, u32::MAX),
        ] {
            assert!(save.write_mon(place, &mon).is_err(), "{name} {place:?}");
            assert!(save.remove_mon(place).is_err(), "{name} {place:?}");
        }
        let member = save.read_mon(Where::Party(0));
        assert!(save.write_mon(Where::Party(6), &member).is_err(), "{name}");
        assert!(save.to_bytes(raw).unwrap() == before, "{name}");
        save.write_mon(Where::Box(boxes - 1, slots - 1), &mon)
            .unwrap();
    }
}
