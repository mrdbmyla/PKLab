use pklab_rom::bw2_coop_patch::{patched_state, static_arm9};
use pklab_save::bw2_coop_state::{for_launch, launch, recover_state};
use pklab_save::melonds_states::{matches, seal};
use pklab_save::repair::sha256;
use pklab_save::{Error, Result};
use std::cell::Cell;
use std::fs::{self, FileTimes, OpenOptions};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tempfile::TempDir;

const BASE: usize = 0x40;
const CALL: usize = BASE + 0x5342;
const HOOK: usize = BASE + 0x3000;
const AREA: usize = 0x160;
const ORIGINAL: [u8; 4] = [0x0E, 0xF0, 0x6F, 0xF8];
const PARTNER: [u8; 4] = [0xFD, 0xF7, 0x5D, 0xFE];

struct Ready(PathBuf);

impl Drop for Ready {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

struct Game {
    dir: TempDir,
    rom: PathBuf,
    state: PathBuf,
    data: Vec<u8>,
    prepared: Cell<u32>,
}

fn old() -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(1_000_000_000)
}

fn stamp(path: &Path) {
    let file = OpenOptions::new().write(true).open(path).unwrap();
    file.set_times(FileTimes::new().set_accessed(old()).set_modified(old()))
        .unwrap();
}

fn live_hook() -> Vec<u8> {
    let golden = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../pklab-rom/tests/golden/coop_patch.json"
    );
    let golden: serde_json::Value = serde_json::from_slice(&fs::read(golden).unwrap()).unwrap();
    let text = golden["hooks"]["other"].as_str().unwrap();
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
        .collect()
}

impl Game {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let rom = dir.path().join("test.nds");
        fs::write(&rom, b"POKEMON B2\0\0IREF").unwrap();
        let folder = dir.path().join("states").join("romsha");
        fs::create_dir_all(&folder).unwrap();
        let mut data = vec![0; BASE + 0x40_0100];
        let size = data.len() as u32;
        data[..4].copy_from_slice(b"MELN");
        data[4] = 13;
        data[8..12].copy_from_slice(&size.to_le_bytes());
        data[BASE + 0x3F_FE00..][..11].copy_from_slice(b"POKEMON B2\0");
        data[CALL..CALL + 4].copy_from_slice(&ORIGINAL);
        Self {
            rom,
            state: folder.join("test.ml1"),
            data,
            prepared: Cell::new(0),
            dir,
        }
    }

    fn write(&self) -> Vec<u8> {
        fs::write(&self.state, &self.data).unwrap();
        stamp(&self.state);
        seal(&self.state).unwrap();
        self.data.clone()
    }

    fn marker(&self) -> PathBuf {
        self.dir.path().join("ready")
    }

    fn launch(&self, coop: bool, jit: bool) -> Option<Ready> {
        self.launch_with(coop, jit, true).unwrap()
    }

    fn launch_with(&self, coop: bool, jit: bool, works: bool) -> Result<Option<Ready>> {
        launch(&self.rom, coop, Some(&self.state), jit, || {
            self.prepared.set(self.prepared.get() + 1);
            if !works {
                return Err(Error::system("disk full"));
            }
            fs::write(self.marker(), b"x").unwrap();
            Ok(Ready(self.marker()))
        })
    }

    fn backup(&self) -> PathBuf {
        self.state.with_file_name("test.ml1.avant_jit")
    }

    fn assert_untouched(&self, before: &[u8]) {
        assert!(fs::read(&self.state).unwrap() == before);
        assert!(matches(Some(&self.state)));
        assert!(!self.state.with_file_name("test.ml1.jit_tmp").exists());
    }

    fn assert_upgraded(&self, before: &[u8]) {
        let ready = self.launch(true, true);
        assert!(ready.is_some() && self.marker().exists());
        assert!(patched_state(&self.rom, &self.state).unwrap());
        assert!(matches(Some(&self.state)));
        let sealed = fs::read_to_string(self.state.with_extension("ml1.pklab.json")).unwrap();
        let after = fs::read(&self.state).unwrap();
        assert!(sealed.contains(&sha256(&after)));
        for path in [&self.state, &self.backup()] {
            assert_eq!(fs::metadata(path).unwrap().modified().unwrap(), old());
        }
        assert!(fs::read(self.backup()).unwrap() == before);
        assert_eq!(after.len(), before.len());
        let changed = (0..before.len()).filter(|i| before[*i] != after[*i]);
        for at in changed {
            assert!((HOOK..HOOK + AREA).contains(&at) || (CALL..CALL + 4).contains(&at));
        }
        assert!(self.launch(false, false).is_some());
        assert_eq!(self.prepared.get(), 2);
    }
}

#[test]
fn old_coop_state_gets_the_static_hook() {
    let game = Game::new();
    game.assert_upgraded(&game.write());
}

#[test]
fn state_saved_with_the_live_hook_is_converted() {
    let mut game = Game::new();
    let hook = live_hook();
    game.data[CALL..CALL + 4].copy_from_slice(&PARTNER);
    game.data[HOOK..HOOK + hook.len()].copy_from_slice(&hook);
    game.data[HOOK + 0x100] = 2;
    game.assert_upgraded(&game.write());
}

#[test]
fn state_is_untouched_when_not_coop_disabled_unknown_or_unsealed() {
    let mut game = Game::new();
    let before = game.write();
    assert!(game.launch(false, true).is_none());
    assert!(game.launch(true, false).is_none());
    game.assert_untouched(&before);
    game.data[HOOK + 0x10] = 1;
    let changed = game.write();
    assert!(game.launch(true, true).is_none());
    game.assert_untouched(&changed);
    game.data[HOOK + 0x10] = 0;
    game.write();
    fs::remove_file(game.state.with_extension("ml1.pklab.json")).unwrap();
    assert!(game.launch(true, true).is_none());
    assert!(fs::read(&game.state).unwrap() == before);
    assert!(!game.backup().exists());
    assert_eq!(game.prepared.get(), 0);
}

#[test]
fn truncated_state_is_not_converted() {
    let mut game = Game::new();
    game.data[8] = game.data[8].wrapping_add(16);
    let before = game.write();
    assert!(game.launch(true, true).is_none());
    game.assert_untouched(&before);
    assert_eq!(game.prepared.get(), 0);
}

#[test]
fn failed_preparation_leaves_the_state_alone() {
    let game = Game::new();
    let before = game.write();
    assert!(game.launch_with(true, true, false).unwrap().is_none());
    game.assert_untouched(&before);
    assert!(!game.backup().exists());
}

#[cfg(windows)]
#[test]
fn failed_seal_restores_the_original_state() {
    use std::os::windows::fs::OpenOptionsExt;
    let game = Game::new();
    let before = game.write();
    let held = OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(game.state.with_extension("ml1.pklab.json"))
        .unwrap();
    assert!(game.launch(true, true).is_none());
    drop(held);
    assert_eq!(game.prepared.get(), 1);
    assert!(!game.marker().exists());
    game.assert_untouched(&before);
}

fn interrupted(now: &[u8], stamped: bool) -> (Game, Vec<u8>) {
    let game = Game::new();
    let before = game.write();
    fs::rename(&game.state, game.backup()).unwrap();
    fs::write(&game.state, now).unwrap();
    if stamped {
        stamp(&game.state);
    }
    (game, before)
}

#[test]
fn interrupted_upgrade_is_rolled_back_on_next_resume() {
    let size = Game::new().data.len();
    let (game, before) = interrupted(&vec![b'X'; size - 1], true);
    recover_state(Some(&game.state));
    assert!(fs::read(&game.state).unwrap() != before);
    let (game, before) = interrupted(&vec![b'X'; size], true);
    let folder = game.state.parent().unwrap();
    let moved = folder.with_file_name("copie");
    fs::rename(folder, &moved).unwrap();
    let state = moved.join("test.ml1");
    recover_state(Some(&state));
    assert!(fs::read(&state).unwrap() == before);
    recover_state(None);
    recover_state(Some(Path::new("")));
}

#[test]
fn newer_unsealed_state_is_never_replaced_by_the_backup() {
    let size = Game::new().data.len();
    let (game, _) = interrupted(&vec![b'Y'; size], false);
    recover_state(Some(&game.state));
    assert!(fs::read(&game.state).unwrap() == vec![b'Y'; size]);
}

#[test]
fn cold_launch_only_prepares_for_coop() {
    let calls = Cell::new(0);
    let play = |coop, state: Option<&Path>, jit, works| {
        launch(Path::new("absent.nds"), coop, state, jit, || {
            calls.set(calls.get() + 1);
            if works {
                Ok(())
            } else {
                Err(Error::system("disk full"))
            }
        })
    };
    assert_eq!(play(true, None, false, true), Ok(None));
    assert_eq!(play(false, None, true, true), Ok(None));
    assert_eq!(calls.get(), 0);
    assert_eq!(play(true, None, true, true), Ok(Some(())));
    assert_eq!(play(true, Some(Path::new("")), true, true), Ok(Some(())));
    assert_eq!(play(true, None, true, false), Ok(None));
    assert!(play(true, Some(Path::new("etat")), true, true).is_err());
}

#[test]
fn patched_state_reports_a_failed_preparation() {
    let game = Game::new();
    game.write();
    assert!(game.launch(true, true).is_some());
    assert!(game.launch_with(false, false, false).is_err());
    let made = for_launch(&game.rom, game.dir.path(), true, Some(&game.state), true);
    assert_eq!(made.unwrap_err().message, "Unsupported BW2 revision");
    assert!(static_arm9(&[], 0).is_err());
}
