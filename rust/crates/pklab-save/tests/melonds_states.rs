mod common;

use common::{golden, hex, in_parallel, unhex, unsparse};
use pklab_save::melonds_states::{adopt_relocated_save, legacy, matches, migrate, seal, slot};
use pklab_save::Result;
use proptest::prelude::*;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::cell::Cell;
use std::fs::{self, File, FileTimes, OpenOptions};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tempfile::TempDir;

fn stamp(path: &Path, time: SystemTime) {
    let file = OpenOptions::new().write(true).open(path).unwrap();
    file.set_times(FileTimes::new().set_accessed(time).set_modified(time))
        .unwrap();
}

fn touch(path: &Path, data: &[u8], age: i64) {
    fs::write(path, data).unwrap();
    let shift = Duration::from_secs(age.unsigned_abs());
    let now = SystemTime::now();
    stamp(path, if age < 0 { now + shift } else { now - shift });
}

fn modified(path: &Path) -> SystemTime {
    fs::metadata(path).unwrap().modified().unwrap()
}

fn set_read_only(path: &Path, on: bool) {
    let mut rights = fs::metadata(path).unwrap().permissions();
    rights.set_readonly(on);
    fs::set_permissions(path, rights).unwrap();
}

#[cfg(windows)]
fn hold(path: &Path) -> File {
    use std::os::windows::fs::OpenOptionsExt;
    let mut options = OpenOptions::new();
    options.read(true).share_mode(3).open(path).unwrap()
}

struct Game {
    dir: TempDir,
    save: PathBuf,
    stray: PathBuf,
}

impl Game {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        Self {
            save: dir.path().join("Pokemon Blanc 2.sav"),
            stray: dir.path().join("Pokemon Blanc 2.ml1.sav"),
            dir,
        }
    }

    fn with_both() -> Self {
        let game = Self::new();
        touch(&game.save, &[b'A'; 512], 100);
        touch(&game.stray, &[b'B'; 512], 10);
        game
    }

    fn beside(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    fn adopt(&self) -> (Result<bool>, Vec<String>) {
        self.adopt_while(|| Ok(false))
    }

    fn adopt_while(
        &self,
        busy: impl Fn() -> std::result::Result<bool, String>,
    ) -> (Result<bool>, Vec<String>) {
        let mut messages = Vec::new();
        let mut log = |text: &str| messages.push(text.to_string());
        let done = adopt_relocated_save(Some(&self.save), &mut log, Some(&busy));
        (done, messages)
    }

    fn names(&self) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(self.dir.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    fn has(&self, path: &Path, letter: u8) -> bool {
        fs::read(path).unwrap() == [letter; 512]
    }

    fn has_leftovers(&self) -> bool {
        self.names().iter().any(|name| name.ends_with(".tmp"))
    }

    fn dated_backup(&self) -> PathBuf {
        let age = modified(&self.save).duration_since(UNIX_EPOCH).unwrap();
        self.beside(&format!("Pokemon Blanc 2.sav.{}.bak", age.as_secs()))
    }
}

#[test]
fn newer_state_save_becomes_the_real_save() {
    let game = Game::with_both();
    let (kept, time) = (game.dated_backup(), modified(&game.stray));
    assert_eq!(game.adopt(), (Ok(true), vec![]));
    assert!(game.has(&game.save, b'B'));
    assert_eq!(modified(&game.save), time);
    assert!(!game.stray.exists());
    assert!(game.has(&kept, b'A'));
    assert!(game.has(&game.beside("Pokemon Blanc 2.ml1.sav.bak"), b'B'));
    assert_eq!(game.names().len(), 3);
}

#[test]
fn missing_main_save_is_restored() {
    let game = Game::new();
    touch(&game.stray, &[b'B'; 512], 10);
    assert_eq!(game.adopt(), (Ok(true), vec![]));
    assert!(game.has(&game.save, b'B'));
    assert_eq!(
        game.names(),
        ["Pokemon Blanc 2.ml1.sav.bak", "Pokemon Blanc 2.sav"]
    );
}

#[test]
fn read_only_stray_restores_writable_save_and_is_archived() {
    let game = Game::new();
    touch(&game.stray, &[b'B'; 512], 10);
    let time = modified(&game.stray);
    set_read_only(&game.stray, true);
    assert_eq!(game.adopt(), (Ok(true), vec![]));
    assert!(!game.has_leftovers());
    assert!(!fs::metadata(&game.save).unwrap().permissions().readonly());
    assert_eq!(modified(&game.save), time);
    assert!(game.has(&game.save, b'B'));
    assert!(game.has(&game.beside("Pokemon Blanc 2.ml1.sav.bak"), b'B'));
    assert!(!game.stray.exists());
}

#[cfg(windows)]
#[test]
fn failed_replace_keeps_both_files_and_cleans_the_copy() {
    let game = Game::with_both();
    set_read_only(&game.stray, true);
    let held = hold(&game.save);
    assert!(game.adopt().0.is_err());
    drop(held);
    assert!(!game.has_leftovers());
    assert!(fs::metadata(&game.stray).unwrap().permissions().readonly());
    assert!(game.has(&game.save, b'A'));
    assert!(game.has(&game.stray, b'B'));
    set_read_only(&game.stray, false);
}

#[test]
fn older_stray_is_only_set_aside() {
    let game = Game::new();
    touch(&game.save, &[b'A'; 512], 10);
    touch(&game.stray, &[b'B'; 512], 100);
    assert_eq!(game.adopt(), (Ok(false), vec![]));
    assert!(game.has(&game.save, b'A'));
    assert!(!game.stray.exists());
    assert!(game.has(&game.beside("Pokemon Blanc 2.ml1.sav.bak"), b'B'));
}

#[test]
fn size_mismatch_or_empty_is_left_untouched() {
    let game = Game::new();
    touch(&game.save, &[b'A'; 512], 100);
    touch(&game.stray, &[b'B'; 256], 10);
    let (done, messages) = game.adopt();
    assert_eq!(done, Ok(false));
    assert_eq!(
        messages,
        ["[Sauvegarde] Taille ou dates incertaines, ou plusieurs fichiers .mlN.sav : fichiers conserv\u{e9}s."]
    );
    assert!(game.has(&game.save, b'A'));
    assert!(game.stray.exists());
    touch(&game.stray, b"", 5);
    assert_eq!(game.adopt().0, Ok(false));
    assert!(game.stray.exists());
}

#[test]
fn nothing_to_do() {
    let game = Game::new();
    touch(&game.save, &[b'A'; 512], 10);
    assert_eq!(game.adopt(), (Ok(false), vec![]));
    assert_eq!(
        adopt_relocated_save(None, &mut |_| panic!(), None),
        Ok(false)
    );
}

#[test]
fn invalid_newest_does_not_hide_valid_candidate() {
    let game = Game::with_both();
    let empty = game.beside("Pokemon Blanc 2.ml2.sav");
    touch(&empty, b"", 5);
    assert_eq!(game.adopt().0, Ok(true));
    assert!(game.has(&game.save, b'B'));
    assert_eq!(fs::read(&empty).unwrap(), b"");
}

#[test]
fn concurrent_candidates_and_suspect_dates_are_preserved() {
    let game = Game::with_both();
    let second = game.beside("Pokemon Blanc 2.ml2.sav");
    touch(&second, &[b'C'; 512], 5);
    assert_eq!(game.adopt().0, Ok(false));
    assert!(game.has(&second, b'C'));
    fs::remove_file(&second).unwrap();
    touch(&game.stray, &[b'B'; 512], -100);
    assert_eq!(game.adopt().0, Ok(false));
    stamp(&game.stray, modified(&game.save));
    assert_eq!(game.adopt().0, Ok(false));
    assert!(game.has(&game.stray, b'B'));
    assert!(game.has(&game.save, b'A'));
}

#[test]
fn missing_main_rejects_truncated_file() {
    let game = Game::new();
    touch(&game.stray, &[b'B'; 511], 10);
    assert_eq!(game.adopt().0, Ok(false));
    assert!(!game.save.exists());
    assert!(game.stray.exists());
}

#[test]
fn existing_backups_survive() {
    let game = Game::with_both();
    let backups = [
        game.dated_backup(),
        game.beside("Pokemon Blanc 2.ml1.sav.bak"),
    ];
    for path in &backups {
        fs::write(path, b"old").unwrap();
    }
    assert_eq!(game.adopt().0, Ok(true));
    for path in &backups {
        assert_eq!(fs::read(path).unwrap(), b"old");
    }
    let mut kept: Vec<Vec<u8>> = game
        .names()
        .iter()
        .filter(|name| name.ends_with(".bak"))
        .map(|name| fs::read(game.beside(name)).unwrap())
        .collect();
    kept.sort();
    assert_eq!(
        kept,
        [
            vec![b'A'; 512],
            vec![b'B'; 512],
            b"old".to_vec(),
            b"old".to_vec()
        ]
    );
}

#[test]
fn change_during_copy_aborts_before_replace() {
    for change_save in [true, false] {
        let game = Game::with_both();
        let target = if change_save { &game.save } else { &game.stray };
        let calls = Cell::new(0);
        let (done, _) = game.adopt_while(|| {
            calls.set(calls.get() + 1);
            if calls.get() == 2 {
                assert!(game.has_leftovers());
                touch(target, &[b'C'; 512], 1);
            }
            Ok(false)
        });
        assert_eq!(
            done.unwrap_err().message,
            "Sauvegarde modifi\u{e9}e pendant la r\u{e9}cup\u{e9}ration"
        );
        assert!(game.has(target, b'C'));
        assert!(game.has(&game.save, if change_save { b'C' } else { b'A' }));
        assert!(game.stray.exists());
        assert!(!game.has_leftovers());
    }
}

#[test]
fn busy_emulator_keeps_both_files() {
    let game = Game::with_both();
    let (done, _) = game.adopt_while(|| Ok(true));
    assert_eq!(done.unwrap_err().message, "melonDS est encore actif");
    let (done, _) = game.adopt_while(|| Err("WTS".into()));
    assert_eq!(
        done.unwrap_err().message,
        "V\u{e9}rification de melonDS impossible : WTS"
    );
    assert!(game.has(&game.save, b'A'));
    assert!(game.has(&game.stray, b'B'));
    assert_eq!(game.names().len(), 2);
}

#[cfg(windows)]
#[test]
fn archive_failure_reports_successful_adoption() {
    let game = Game::with_both();
    let held = hold(&game.stray);
    let (done, messages) = game.adopt();
    drop(held);
    assert_eq!(done, Ok(true));
    let start = "[Sauvegarde] \u{c9}chec de l\u{2019}archivage de Pokemon Blanc 2.ml1.sav : ";
    assert!(messages.len() == 1 && messages[0].starts_with(start));
    assert!(game.has(&game.save, b'B'));
    assert!(game.stray.exists());
}

#[test]
fn process_query_failure_after_replace_does_not_hide_adoption() {
    let game = Game::with_both();
    let calls = Cell::new(0);
    let (done, messages) = game.adopt_while(|| {
        calls.set(calls.get() + 1);
        if calls.get() == 3 {
            Err("WTS".into())
        } else {
            Ok(false)
        }
    });
    assert_eq!(done, Ok(true));
    assert!(messages.join(" ").contains("WTS"));
    assert!(game.has(&game.save, b'B'));
    assert!(game.stray.exists());
}

#[test]
fn a_folder_named_like_a_save_is_refused() {
    let game = Game::new();
    touch(&game.stray, &[b'B'; 512], 10);
    fs::create_dir(&game.save).unwrap();
    let (done, _) = game.adopt();
    assert_eq!(
        done.unwrap_err().message,
        "Fichier de sauvegarde non ordinaire"
    );
    assert!(game.has(&game.stray, b'B'));
}

struct States {
    golden: Value,
    header: Vec<u8>,
}

impl States {
    fn load() -> Self {
        let golden = golden("states.json");
        let header = unhex(golden["header"].as_str().unwrap());
        Self { golden, header }
    }

    fn raw(&self, name: &str) -> Vec<u8> {
        unsparse(&self.golden["states"][name])
    }

    fn folder(&self) -> (TempDir, PathBuf, PathBuf, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("rom \u{e9}");
        fs::create_dir(&folder).unwrap();
        let rom = folder.join("Jeu.nds");
        fs::write(&rom, &self.header).unwrap();
        (dir, rom, folder.join("Jeu.ml1"), folder.join("old.ml1"))
    }
}

#[test]
fn old_states_are_recognised_like_python() {
    let states = States::load();
    let (_dir, rom, state, _) = states.folder();
    assert_eq!(legacy(Some(&rom)), None);
    assert_eq!(legacy(None), None);
    for (name, wanted) in states.golden["legacy"].as_object().unwrap() {
        fs::write(&state, states.raw(name)).unwrap();
        assert_eq!(json!(legacy(Some(&rom)).is_some()), *wanted, "{name}");
    }
    fs::write(&state, states.raw("good")).unwrap();
    fs::write(&rom, &states.header[1..]).unwrap();
    assert_eq!(json!(legacy(Some(&rom)).is_some()), states.golden["short"]);
}

#[test]
fn states_are_migrated_and_sealed_like_python() {
    let states = States::load();
    let cases = states.golden["migrate"].as_array().unwrap();
    in_parallel(cases, |_, case| {
        let (_dir, rom, witness, old) = states.folder();
        fs::write(&old, states.raw(case[0].as_str().unwrap())).unwrap();
        fs::write(&witness, states.raw(case[1].as_str().unwrap())).unwrap();
        let done = migrate(&old, &witness, &rom);
        let sealed = fs::read_to_string(witness.with_extension("ml1.pklab.json")).ok();
        let digest = hex(&Sha256::digest(fs::read(&witness).unwrap()));
        let got = json!([done, digest, sealed, matches(Some(&witness))]);
        assert_eq!(got, case[2], "{} {}", case[0], case[1]);
        let count = fs::read_dir(witness.parent().unwrap()).unwrap().count();
        assert_eq!(count, 3 + usize::from(done));
    });
}

#[test]
fn a_read_only_state_is_migrated_with_its_date() {
    let states = States::load();
    let (_dir, rom, witness, old) = states.folder();
    fs::write(&old, states.raw("major13")).unwrap();
    fs::write(&witness, states.raw("good")).unwrap();
    stamp(&old, UNIX_EPOCH + Duration::from_secs(1_700_000_000));
    set_read_only(&old, true);
    assert!(migrate(&old, &witness, &rom));
    assert_eq!(modified(&witness), modified(&old));
    assert!(matches(Some(&witness)));
    set_read_only(&old, false);
    set_read_only(&witness, false);
}

#[test]
fn a_seal_only_matches_its_own_state() {
    let dir = tempfile::tempdir().unwrap();
    let rom = dir.path().join("Jeu.v2.nds");
    fs::write(&rom, b"rom").unwrap();
    assert_eq!(slot(dir.path(), &rom, false), Ok(None));
    let state = slot(dir.path(), &rom, true).unwrap().unwrap();
    assert_eq!(slot(dir.path(), &rom, false), Ok(Some(state.clone())));
    assert_eq!(state.file_name().unwrap(), "Jeu.v2.ml1");
    assert!(!matches(None) && !matches(Some(&state)));
    fs::write(&state, b"MELM").unwrap();
    assert_eq!(seal(&state).unwrap_err().message, "Invalid melonDS state");
    fs::write(&state, b"MELN one").unwrap();
    assert!(!matches(Some(&state)));
    seal(&state).unwrap();
    assert!(matches(Some(&state)));
    fs::write(&state, b"MELN other").unwrap();
    assert!(!matches(Some(&state)));
    seal(&state).unwrap();
    assert!(matches(Some(&state)));
    fs::write(state.with_extension("ml1.pklab.json"), b"{").unwrap();
    assert!(!matches(Some(&state)));
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn hostile_states_never_panic(
        changes in prop::collection::vec((0usize..0x4100, any::<u8>()), 0..12),
        cut in prop::sample::select(vec![0usize, 3, 12, 0x3000, 0x3F_FE10, 0x40_1000, 0x40_2000]),
        true_length in any::<bool>(),
    ) {
        let states = States::load();
        let (_dir, rom, state, old) = states.folder();
        let mut raw = states.raw("good");
        for (at, value) in changes {
            raw[at] = value;
        }
        raw.truncate(cut);
        if true_length && raw.len() >= 12 {
            let length = (raw.len() as u32).to_le_bytes();
            raw[8..12].copy_from_slice(&length);
        }
        fs::write(&state, &raw).unwrap();
        fs::write(&old, &raw).unwrap();
        let known = legacy(Some(&rom)).is_some();
        prop_assert_eq!(migrate(&old, &state, &rom), known);
    }
}
