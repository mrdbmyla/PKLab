use pklab_emu::save_file::{SaveFile, Saved};
use pklab_emu::{Emulator, Error, Frame};
use std::fs;

struct Fake(Vec<u8>, bool, bool);

impl Emulator for Fake {
    fn run_frame(&mut self, _: u32) {}
    fn frame(&self) -> Frame<'_> {
        Frame {
            width: 0,
            height: 0,
            pixels: &[],
        }
    }
    fn audio_rate(&self) -> u32 {
        1
    }
    fn take_audio(&mut self, _: &mut Vec<i16>) {}
    fn read(&mut self, _: u32, _: &mut [u8]) {}
    fn write(&mut self, _: u32, _: &[u8]) {}
    fn save_data(&mut self) -> Option<Vec<u8>> {
        self.1.then(|| self.0.clone())
    }
    fn load_save_data(&mut self, data: &[u8]) -> Result<(), Error> {
        if data.len() != self.0.len() {
            return Err(Error::BadSaveSize {
                expected: self.0.len(),
                got: data.len(),
            });
        }
        self.0.copy_from_slice(data);
        Ok(())
    }
    fn saves_at_once(&self) -> bool {
        self.2
    }
    fn save_state(&mut self) -> Result<Vec<u8>, Error> {
        Ok(vec![])
    }
    fn load_state(&mut self, _: &[u8]) -> Result<(), Error> {
        Ok(())
    }
}

fn run(file: &mut SaveFile, core: &mut Fake, frames: u32) -> usize {
    (0..frames)
        .filter(|_| file.after_frame(core).unwrap() == Saved::Written)
        .count()
}

#[test]
fn writes_once_the_game_has_finished() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("jeu.sav");
    fs::write(&path, [1; 64]).unwrap();
    let mut core = Fake(vec![0; 64], true, false);
    let mut file = SaveFile::open(&path, &mut core).unwrap();
    assert_eq!(core.0, [1; 64]);
    assert_eq!(run(&mut file, &mut core, 300), 0);
    for i in 0..40 {
        core.0[i] = 2;
        assert_eq!(run(&mut file, &mut core, 3), 0);
    }
    assert_eq!(fs::read(&path).unwrap(), [1; 64]);
    assert_eq!(run(&mut file, &mut core, 90), 1);
    assert_eq!(fs::read(&path).unwrap(), core.0);
    assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 1);
}

#[test]
fn a_save_made_at_once_is_written_at_the_first_look() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("jeu.sav");
    let mut core = Fake(vec![0; 64], true, true);
    let mut file = SaveFile::open(&path, &mut core).unwrap();
    core.0[0] = 2;
    assert_eq!(run(&mut file, &mut core, 30), 1);
    assert_eq!(fs::read(&path).unwrap(), core.0);
    assert_eq!(run(&mut file, &mut core, 90), 0);
}

#[test]
fn writes_even_if_the_data_never_settles() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("jeu.sav");
    let mut core = Fake(vec![0; 64], true, false);
    let mut file = SaveFile::open(&path, &mut core).unwrap();
    let writes = (0..700)
        .filter(|i: &u32| {
            core.0[..4].copy_from_slice(&i.to_le_bytes());
            file.after_frame(&mut core).unwrap() == Saved::Written
        })
        .count();
    assert_eq!(writes, 1);
    assert_eq!(file.flush(&mut core), Ok(Saved::Written));
    assert_eq!(file.flush(&mut core), Ok(Saved::Unchanged));
    assert_eq!(fs::read(&path).unwrap(), core.0);
}

#[test]
fn the_asked_backup_is_made_before_the_first_write_only() {
    let folder = tempfile::tempdir().unwrap();
    let (path, backup) = (folder.path().join("jeu.sav"), folder.path().join("garde"));
    fs::write(&path, [1; 64]).unwrap();
    let mut core = Fake(vec![0; 64], true, false);
    let mut file = SaveFile::open(&path, &mut core).unwrap();
    file.back_up_first(backup.clone());
    assert_eq!(file.flush(&mut core), Ok(Saved::Unchanged));
    assert!(!backup.exists());
    fs::create_dir(&backup).unwrap();
    core.0[0] = 2;
    assert!(file.flush(&mut core).is_err());
    assert_eq!(fs::read(&path).unwrap(), [1; 64]);
    fs::remove_dir(&backup).unwrap();
    for byte in [2, 3] {
        core.0[0] = byte;
        assert_eq!(file.flush(&mut core), Ok(Saved::Written));
        assert_eq!(fs::read(&path).unwrap(), core.0);
    }
    assert_eq!(fs::read(&backup).unwrap(), [1; 64]);
}

#[test]
fn a_bad_file_is_never_overwritten() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("jeu.sav");
    for size in [0, 63, 65] {
        fs::write(&path, vec![3; size]).unwrap();
        assert!(SaveFile::open(&path, &mut Fake(vec![0; 64], true, false)).is_err());
        assert_eq!(fs::read(&path).unwrap(), vec![3; size]);
    }
}

#[test]
fn a_failed_write_is_reported_and_tried_again() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("jeu.sav");
    let mut core = Fake(vec![0; 64], true, false);
    let mut file = SaveFile::open(&path, &mut core).unwrap();
    core.0.fill(9);
    fs::create_dir(&path).unwrap();
    assert!(file.flush(&mut core).is_err());
    fs::remove_dir(&path).unwrap();
    assert_eq!(file.flush(&mut core), Ok(Saved::Written));
    assert_eq!(fs::read(&path).unwrap(), [9; 64]);
}

fn conflict(saved: Result<Saved, String>) -> Vec<Vec<u8>> {
    let Ok(Saved::Conflict(backups)) = saved else {
        panic!("{saved:?}");
    };
    backups.iter().map(|path| fs::read(path).unwrap()).collect()
}

#[test]
fn a_file_changed_by_another_program_is_kept_aside() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("jeu.v1.sav");
    fs::write(&path, [1; 64]).unwrap();
    let mut core = Fake(vec![0; 64], true, false);
    let mut file = SaveFile::open(&path, &mut core).unwrap();
    for (other, game) in [(vec![5; 64], 2), (vec![6; 10], 3), (vec![], 4)] {
        fs::write(&path, &other).unwrap();
        assert_eq!(run(&mut file, &mut core, 90), 0);
        assert_eq!(file.flush(&mut core), Ok(Saved::Unchanged));
        assert_eq!(fs::read(&path).unwrap(), other);
        core.0.fill(game);
        assert_eq!(conflict(file.flush(&mut core)), [other]);
        assert_eq!(fs::read(&path).unwrap(), [game; 64]);
        core.0.fill(game + 100);
        assert_eq!(file.flush(&mut core), Ok(Saved::Written));
    }
    let names: Vec<_> = fs::read_dir(folder.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .filter(|name| name != "jeu.v1.sav")
        .collect();
    assert_eq!(names.len(), 3);
    assert!(names
        .iter()
        .all(|name| name.starts_with("jeu.v1.secours-20") && name.ends_with(".sav")));
}

#[test]
fn a_file_created_by_another_program_is_kept_aside() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("jeu.sav");
    let mut core = Fake(vec![0; 64], true, false);
    let mut file = SaveFile::open(&path, &mut core).unwrap();
    assert_eq!(file.flush(&mut core), Ok(Saved::Unchanged));
    assert!(!path.exists());
    fs::write(&path, [7; 64]).unwrap();
    core.0.fill(8);
    assert_eq!(conflict(file.flush(&mut core)), [[7; 64]]);
    assert_eq!(fs::read(&path).unwrap(), [8; 64]);
}

#[test]
fn the_same_data_written_by_another_program_is_not_a_conflict() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("jeu.sav");
    let mut core = Fake(vec![0; 64], true, false);
    let mut file = SaveFile::open(&path, &mut core).unwrap();
    core.0.fill(8);
    fs::write(&path, [8; 64]).unwrap();
    assert_eq!(file.flush(&mut core), Ok(Saved::Written));
    assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 1);
}

#[test]
fn a_missing_file_is_written_again() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("jeu.sav");
    fs::write(&path, [1; 64]).unwrap();
    let mut core = Fake(vec![0; 64], true, false);
    let mut file = SaveFile::open(&path, &mut core).unwrap();
    fs::remove_file(&path).unwrap();
    assert_eq!(file.flush(&mut core), Ok(Saved::Recreated));
    assert_eq!(fs::read(&path).unwrap(), [1; 64]);
    fs::remove_file(&path).unwrap();
    core.0.fill(2);
    assert_eq!(file.flush(&mut core), Ok(Saved::Recreated));
    assert_eq!(fs::read(&path).unwrap(), [2; 64]);
}

#[test]
fn a_backup_made_before_a_failed_write_is_still_reported() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("jeu.sav");
    fs::write(&path, [1; 64]).unwrap();
    let mut core = Fake(vec![0; 64], true, false);
    let mut file = SaveFile::open(&path, &mut core).unwrap();
    fs::write(&path, [5; 64]).unwrap();
    core.0.fill(2);
    let mut rights = fs::metadata(&path).unwrap().permissions();
    rights.set_readonly(true);
    fs::set_permissions(&path, rights.clone()).unwrap();
    let first = file.flush(&mut core);
    #[allow(clippy::permissions_set_readonly_false)]
    rights.set_readonly(false);
    let saved = if first.is_err() {
        assert_eq!(fs::read(&path).unwrap(), [5; 64]);
        fs::set_permissions(&path, rights).unwrap();
        file.flush(&mut core)
    } else {
        first
    };
    assert_eq!(conflict(saved), [[5; 64]]);
    assert_eq!(fs::read(&path).unwrap(), [2; 64]);
    assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 2);
}

#[test]
fn a_core_without_save_never_empties_the_file() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("jeu.sav");
    fs::write(&path, [1; 64]).unwrap();
    let mut core = Fake(vec![0; 64], true, false);
    let mut file = SaveFile::open(&path, &mut core).unwrap();
    core.1 = false;
    assert_eq!(run(&mut file, &mut core, 900), 0);
    assert_eq!(file.flush(&mut core), Ok(Saved::Unchanged));
    assert_eq!(fs::read(&path).unwrap(), [1; 64]);
}
