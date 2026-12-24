mod common;

use chrono::{Local, TimeZone};
use common::repair::load;
use pklab_save::convert::{check_file, convert_file, Verdict};
use pklab_save::copies::{
    find_copies, list_copies, restore_copy, restore_original, Choice, Restored,
};
use pklab_save::repair::{diagnose_file, repair_file, sha256};
use pklab_save::report::State;
use pklab_save::{file, Context, Error, Kind, Result, Save};
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use tempfile::TempDir;

const KEY: Context<'static> = Context {
    key: Some("POKEMON B"),
    table: None,
    pockets: None,
};
const NOW: Option<i64> = Some(1_700_000_000);

struct Folder {
    dir: TempDir,
    path: PathBuf,
}

impl Folder {
    fn new(name: &str, raw: &[u8]) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(name);
        fs::write(&path, raw).unwrap();
        Self { dir, path }
    }

    fn put(&self, name: &str, raw: &[u8]) {
        fs::write(self.dir.path().join(name), raw).unwrap();
    }

    fn files(&self) -> BTreeMap<String, Vec<u8>> {
        fs::read_dir(self.dir.path())
            .unwrap()
            .map(|entry| entry.unwrap())
            .filter(|entry| entry.path().is_file())
            .map(|entry| {
                let name = entry.file_name().into_string().unwrap();
                (name, fs::read(entry.path()).unwrap())
            })
            .collect()
    }

    fn save(&self) -> Vec<u8> {
        fs::read(&self.path).unwrap()
    }

    fn has_leftovers(&self) -> bool {
        self.files().keys().any(|name| name.starts_with(".pklab-"))
    }
}

struct Pair {
    folder: Folder,
    current: Vec<u8>,
    old: Vec<u8>,
}

impl Pair {
    fn new() -> Self {
        let raws = load();
        let current = raws.fixture("gen5_other_box").to_vec();
        Self {
            folder: Folder::new("Noire.sav", &current),
            old: raws.fixture("gen5_ash").to_vec(),
            current,
        }
    }

    fn with_bak() -> Self {
        let pair = Self::new();
        pair.folder.put("Noire.sav.bak", &pair.old);
        pair
    }

    fn restore(&self, name: &str, check: Option<&dyn Fn() -> Result<()>>) -> Result<Restored> {
        let choice = Choice {
            name,
            sha256: &sha256(&self.current),
            copy_sha256: &sha256(&self.old),
        };
        restore_copy(&self.folder.path, &choice, &KEY, NOW, check)
    }
}

fn file_name(path: &std::path::Path) -> &str {
    path.file_name().unwrap().to_str().unwrap()
}

fn stamp(seconds: i64) -> String {
    Local
        .timestamp_opt(seconds, 0)
        .unwrap()
        .format("%Y%m%d-%H%M%S")
        .to_string()
}

#[cfg(windows)]
fn set_read_only(path: &std::path::Path, on: bool) {
    let mut rights = fs::metadata(path).unwrap().permissions();
    rights.set_readonly(on);
    fs::set_permissions(path, rights).unwrap();
}

#[test]
fn success_keeps_the_first_backup_only() {
    let raws = load();
    let raw = raws.fixture("gen5_BW_party");
    let folder = Folder::new("test.sav", raw);
    for money in [1111, 2222] {
        let mut save = file::open_save(&folder.path, None).unwrap();
        save.set_money(money).unwrap();
        file::write_save(&mut save, &folder.path).unwrap();
        let again = Save::open(&folder.save(), None).unwrap();
        assert_eq!(i64::from(again.trainer().unwrap().money), money);
    }
    let files = folder.files();
    assert_eq!(files.len(), 2);
    assert_eq!(files["test.sav.bak"], raw);
}

#[test]
fn failed_replace_cleans_the_temporary_file() {
    let folder = Folder::new("x/../test.sav".trim_start_matches("x/../"), b"original");
    let target = folder.dir.path().join("dossier");
    fs::create_dir(&target).unwrap();
    fs::write(target.join("contenu"), b"garde").unwrap();
    let error = file::atomic_write(&target, b"modifie").unwrap_err();
    assert_eq!(error.kind, Kind::System);
    assert_eq!(fs::read(target.join("contenu")).unwrap(), b"garde");
    assert!(!folder.has_leftovers());
}

#[cfg(windows)]
#[test]
fn read_only_save_is_never_replaced() {
    let pair = Pair::with_bak();
    set_read_only(&pair.folder.path, true);
    let mut save = file::open_save(&pair.folder.path, None).unwrap();
    save.set_money(5).unwrap();
    let written = file::write_save(&mut save, &pair.folder.path);
    let restored = pair.restore("Noire.sav.bak", None);
    let after = pair.folder.files();
    set_read_only(&pair.folder.path, false);
    assert_eq!(written.unwrap_err().kind, Kind::System);
    assert_eq!(restored.unwrap_err().kind, Kind::System);
    assert_eq!(after["Noire.sav"], pair.current);
    assert_eq!(after["Noire.sav.bak"], pair.old);
    assert!(!pair.folder.has_leftovers());
}

#[cfg(windows)]
#[test]
fn save_held_open_by_an_emulator_is_never_replaced() {
    use std::os::windows::fs::OpenOptionsExt;
    let pair = Pair::with_bak();
    let held = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .share_mode(3)
        .open(&pair.folder.path)
        .unwrap();
    assert!(pair.restore("Noire.sav.bak", None).is_err());
    drop(held);
    assert_eq!(pair.folder.save(), pair.current);
    assert!(!pair.folder.has_leftovers());
}

fn damaged() -> Folder {
    let raws = load();
    let mut raw = raws.fixture("gen5_BW").to_vec();
    raw[0x3400 + 0x20] ^= 0xFF;
    Folder::new("Noire.sav", &raw)
}

#[test]
fn stale_or_empty_repair_writes_nothing() {
    let folder = damaged();
    let before = folder.files();
    let rep = diagnose_file(&folder.path, &KEY).unwrap();
    assert_eq!(rep.state, State::Repairable);
    let sha = rep.sha256.unwrap();
    assert_eq!(sha, sha256(&folder.save()));
    let ids = ["g5_restore_4"];
    assert!(repair_file(&folder.path, &"0".repeat(64), &ids, &KEY, None).is_err());
    assert!(repair_file(&folder.path, &sha, &[], &KEY, None).is_err());
    assert!(repair_file(&folder.path, &sha, &["inconnue"], &KEY, None).is_err());
    assert_eq!(folder.files(), before);
}

#[test]
fn repair_writes_unique_backup_and_keeps_bak() {
    let folder = damaged();
    let before = folder.save();
    folder.put("Noire.sav.bak", b"original-bak");
    let sha = sha256(&before);
    let ids = ["g5_restore_4"];
    let first = repair_file(&folder.path, &sha, &ids, &KEY, NOW).unwrap();
    assert!(first.changed);
    assert_eq!(first.report.state, State::Ok);
    assert_eq!(first.sha256, sha256(&folder.save()));
    let backup = first.backup.unwrap();
    let wanted = format!("Noire.sav.avant_reparation-{}", stamp(1_700_000_000));
    assert_eq!(file_name(&backup), wanted);
    assert_eq!(fs::read(&backup).unwrap(), before);
    assert_eq!(folder.files()["Noire.sav.bak"], b"original-bak");
    fs::write(&folder.path, &before).unwrap();
    let second = repair_file(&folder.path, &sha, &ids, &KEY, NOW).unwrap();
    assert_eq!(file_name(&second.backup.unwrap()), format!("{wanted}-2"));
    assert_eq!(fs::read(&backup).unwrap(), before);
}

#[test]
fn missing_bak_is_created_from_original() {
    let folder = damaged();
    let before = folder.save();
    repair_file(
        &folder.path,
        &sha256(&before),
        &["g5_restore_4"],
        &KEY,
        None,
    )
    .unwrap();
    assert_eq!(folder.files()["Noire.sav.bak"], before);
}

fn desmume(raw: &[u8]) -> Vec<u8> {
    let mut out = raw.to_vec();
    out.extend(
        b"|<--Snip above here to create a raw sav by excluding this DeSmuME savedata footer:",
    );
    for value in [raw.len() as u32, raw.len() as u32, 6, 3, 0, 0] {
        out.extend(value.to_le_bytes());
    }
    out.extend(b"|-DESMUME SAVE-|");
    out
}

#[test]
fn conversion_creates_a_new_file_beside_the_original() {
    let raws = load();
    let raw = raws.fixture("gen5_BW");
    let source = desmume(raw);
    let folder = Folder::new("Noire.dsv", &source);
    let context = Context::default();
    let checked = check_file(&folder.path, &context).unwrap();
    assert_eq!(checked.analysis.status, Verdict::Convertible);
    let told = checked.to_json();
    assert_eq!(told["size"], source.len());
    assert_eq!(told["newSize"], 0x80000);
    assert_eq!(folder.files().len(), 1);
    folder.put("Noire.sav", b"partie du jeu");
    let base = format!("Noire.converti-{}", stamp(1_700_000_000));
    for wanted in [format!("{base}.sav"), format!("{base}-2.sav")] {
        let made = convert_file(&folder.path, &checked.sha256, &context, NOW).unwrap();
        assert_eq!(file_name(&made.path), wanted);
        assert_eq!(fs::read(&made.path).unwrap(), raw);
        assert_eq!((made.size, made.sha256), (raw.len(), sha256(raw)));
    }
    let files = folder.files();
    assert_eq!(files.len(), 4);
    assert_eq!(files["Noire.dsv"], source);
    assert_eq!(files["Noire.sav"], b"partie du jeu");
}

#[test]
fn refused_conversions_create_nothing() {
    let raws = load();
    let raw = raws.fixture("gen5_BW");
    let folder = Folder::new("Noire.dsv", &desmume(raw));
    let context = Context::default();
    assert!(convert_file(&folder.path, &"0".repeat(64), &context, None).is_err());
    fs::write(&folder.path, raw).unwrap();
    assert!(convert_file(&folder.path, &sha256(raw), &context, None).is_err());
    fs::write(&folder.path, vec![0; (8 << 20) + 1]).unwrap();
    let error = check_file(&folder.path, &context).unwrap_err();
    assert_eq!(
        error.message,
        "Ce fichier est trop gros pour être une sauvegarde."
    );
    assert_eq!(folder.files().len(), 1);
}

#[test]
fn copies_are_listed_newest_first_with_their_local_date() {
    let pair = Pair::new();
    let summer = format!("Noire.sav.avant_retour-{}", stamp(1_784_000_000));
    let winter = format!("Noire.sav.avant_reparation-{}-2", stamp(1_767_000_000));
    for name in [&summer, &winter, "Noire.sav.1600000000.bak"] {
        pair.folder.put(name, &pair.old);
    }
    fs::create_dir(pair.folder.dir.path().join("Noire.sav.12345.bak")).unwrap();
    let copies = find_copies(&pair.folder.path).unwrap();
    let found: Vec<_> = copies.iter().map(|c| (c.name.as_str(), c.date)).collect();
    assert_eq!(
        found,
        [
            (summer.as_str(), 1_784_000_000_000),
            (winter.as_str(), 1_767_000_000_000),
            ("Noire.sav.1600000000.bak", 1_600_000_000_000),
        ]
    );
}

#[test]
fn impossible_stamps_fall_back_to_the_file_date() {
    let pair = Pair::new();
    let name = "Noire.sav.avant_retour-20260230-000000";
    pair.folder.put(name, &pair.old);
    let modified = fs::metadata(pair.folder.dir.path().join(name))
        .unwrap()
        .modified()
        .unwrap();
    let wanted = modified
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64;
    let [copy] = &find_copies(&pair.folder.path).unwrap()[..] else {
        panic!("une copie attendue");
    };
    assert!((copy.date - wanted).abs() <= 1);
}

#[test]
fn playtime_is_known_for_each_generation() {
    let raws = load();
    for name in [
        "gen2_C",
        "gen3",
        "gen4_PT",
        "gen5_BW",
        "gen6",
        "gen7_SM",
        "gen7_USUM",
    ] {
        let folder = Folder::new("jeu.sav", raws.fixture(name));
        let copies = list_copies(&folder.path, &Context::default()).unwrap();
        let player = copies.player.expect(name);
        if name != "gen6" {
            assert_eq!(player.playtime, Some([0, 0]), "{name}");
        }
    }
}

#[test]
fn restore_keeps_every_copy_and_the_current_state() {
    let mut pair = Pair::with_bak();
    let name = "Noire.sav.avant_restauration";
    pair.folder.put(name, &pair.old);
    pair.folder.put("Noire.sav.bak", b"original-bak");
    let before = pair.folder.files();
    let first = pair.restore(name, None).unwrap();
    assert_eq!(pair.folder.save(), pair.old);
    assert_eq!(fs::read(&first.backup).unwrap(), pair.current);
    let wanted = format!("Noire.sav.avant_retour-{}", stamp(1_700_000_000));
    assert_eq!(file_name(&first.backup), wanted);
    let after = pair.folder.files();
    assert_eq!(after.len(), before.len() + 1);
    for (name, raw) in before.iter().filter(|(name, _)| *name != "Noire.sav") {
        assert_eq!(&after[name], raw);
    }
    std::mem::swap(&mut pair.current, &mut pair.old);
    let second = pair.restore(&wanted, None).unwrap();
    assert_ne!(second.backup, first.backup);
    assert_eq!(pair.folder.save(), before["Noire.sav"]);
}

#[test]
fn no_bak_is_created_by_a_return() {
    let pair = Pair::new();
    pair.folder.put("Noire.sav.avant_restauration", &pair.old);
    pair.restore("Noire.sav.avant_restauration", None).unwrap();
    assert!(!pair.folder.files().contains_key("Noire.sav.bak"));
}

#[test]
fn names_outside_the_list_are_refused() {
    let pair = Pair::new();
    let sub = pair.folder.dir.path().join("sub");
    fs::create_dir(&sub).unwrap();
    fs::write(sub.join("Noire.sav.bak"), &pair.old).unwrap();
    pair.folder.put("Autre.sav", &pair.old);
    let before = pair.folder.files();
    let absolute = sub.join("Noire.sav.bak");
    for name in [
        "sub/Noire.sav.bak",
        "sub\\Noire.sav.bak",
        "../Noire.sav.bak",
        "Autre.sav",
        "Noire.sav",
        "",
        absolute.to_str().unwrap(),
        "Noire.sav.bak",
        "Noire.sav.bak\0",
    ] {
        let error = pair.restore(name, None).unwrap_err();
        assert_eq!(error.kind, Kind::Value, "{name}");
    }
    assert_eq!(pair.folder.files(), before);
}

#[test]
fn symlinks_are_ignored() {
    let pair = Pair::new();
    pair.folder.put("cible.sav", &pair.old);
    let (target, link) = (
        pair.folder.dir.path().join("cible.sav"),
        pair.folder.dir.path().join("Noire.sav.bak"),
    );
    #[cfg(windows)]
    let made = std::os::windows::fs::symlink_file(target, link);
    #[cfg(unix)]
    let made = std::os::unix::fs::symlink(target, link);
    if made.is_err() {
        println!("liens symboliques indisponibles, test ignoré");
        return;
    }
    assert!(find_copies(&pair.folder.path).unwrap().is_empty());
}

#[test]
fn changed_files_are_refused() {
    let pair = Pair::with_bak();
    let before = pair.folder.files();
    let (current, old, wrong) = (sha256(&pair.current), sha256(&pair.old), "0".repeat(64));
    for (sha256, copy_sha256) in [(&wrong, &old), (&current, &wrong)] {
        let choice = Choice {
            name: "Noire.sav.bak",
            sha256,
            copy_sha256,
        };
        let error = restore_copy(&pair.folder.path, &choice, &KEY, None, None).unwrap_err();
        assert_eq!(error.kind, Kind::Value);
    }
    assert_eq!(pair.folder.files(), before);
}

#[test]
fn emulator_started_meanwhile_stops_the_write() {
    let pair = Pair::with_bak();
    let check = || Err(Error::value("émulateur ouvert"));
    let error = pair.restore("Noire.sav.bak", Some(&check)).unwrap_err();
    assert_eq!(error.message, "émulateur ouvert");
    assert_eq!(pair.folder.save(), pair.current);
    assert!(!pair.folder.has_leftovers());
}

#[test]
fn save_written_during_the_emulator_check_is_kept() {
    let game = vec![b'E'; 0x80000];
    let pair = Pair::with_bak();
    let check = || Ok(fs::write(&pair.folder.path, &game)?);
    assert!(pair.restore("Noire.sav.bak", Some(&check)).is_err());
    assert_eq!(pair.folder.save(), game);
    assert!(!pair.folder.has_leftovers());
    let pair = Pair::with_bak();
    let calls = std::cell::Cell::new(0);
    let check = || {
        calls.set(calls.get() + 1);
        if calls.get() == 2 {
            fs::write(&pair.folder.path, &game)?;
        }
        Ok(())
    };
    assert!(restore_original(&pair.folder.path, NOW, Some(&check)).is_err());
    assert_eq!(pair.folder.save(), game);
}

#[test]
fn second_click_never_loses_the_recent_game() {
    let pair = Pair::with_bak();
    pair.folder.put("Noire.sav.avant_restauration", b"ancienne");
    let kept = restore_original(&pair.folder.path, NOW, None)
        .unwrap()
        .unwrap();
    let wanted = format!("Noire.sav.avant_restauration-{}", stamp(1_700_000_000));
    assert_eq!(file_name(&kept), wanted);
    assert_eq!(fs::read(&kept).unwrap(), pair.current);
    assert_eq!(pair.folder.save(), pair.old);
    assert_eq!(
        restore_original(&pair.folder.path, NOW, None).unwrap(),
        None
    );
    let files = pair.folder.files();
    assert_eq!(files.len(), 4);
    assert_eq!(files["Noire.sav.avant_restauration"], b"ancienne");
    let kinds: BTreeMap<_, _> = find_copies(&pair.folder.path)
        .unwrap()
        .into_iter()
        .map(|copy| (copy.name, copy.kind.as_str()))
        .collect();
    assert_eq!(kinds["Noire.sav.bak"], "origine");
    assert_eq!(kinds["Noire.sav.avant_restauration"], "restauration");
    assert_eq!(kinds[&wanted], "restauration");
}

#[test]
fn empty_original_is_refused() {
    let pair = Pair::new();
    pair.folder.put("Noire.sav.bak", b"");
    assert!(restore_original(&pair.folder.path, None, None).is_err());
    assert_eq!(pair.folder.save(), pair.current);
}
