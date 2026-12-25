use pklab_play::{Cartridge, Game};
use std::fs::{create_dir_all, read, read_dir, write};
use std::path::PathBuf;
use tempfile::TempDir;
use zakuro_fs::testing::ncch;

const TITLE: u64 = 0x0004_0000_0FF3_DE01;
const LOOP: u32 = 0xEAFF_FFFE;
const FORMAT: [u8; 16] = [0, 16, 0, 0, 10, 0, 0, 0, 10, 0, 0, 0, 1, 0, 0, 0];

struct Bench {
    folder: TempDir,
    cartridge: Cartridge,
}

impl Bench {
    fn new() -> Self {
        let folder = TempDir::new().unwrap();
        let rom = folder.path().join("jeu.3ds");
        write(&rom, ncch(TITLE, Some(&LOOP.to_le_bytes()), &[])).unwrap();
        let cartridge = Cartridge::open(&rom, &folder.path().join("consoles")).unwrap();
        Self { folder, cartridge }
    }

    fn save(&self) -> PathBuf {
        self.folder
            .path()
            .join("data")
            .join("00000001")
            .join("main")
    }

    fn give(&self, save: &[u8]) {
        create_dir_all(self.save().parent().unwrap()).unwrap();
        write(self.save(), save).unwrap();
        write(
            self.save().parent().unwrap().with_extension("metadata"),
            FORMAT,
        )
        .unwrap();
    }

    fn saves(&self, console: u8, folder: &str) -> PathBuf {
        let console = self
            .folder
            .path()
            .join("consoles")
            .join(console.to_string());
        console
            .join("user")
            .join(folder)
            .join(format!("{TITLE:016X}"))
    }

    fn inside(&self, console: u8) -> Option<Vec<u8>> {
        read(self.saves(console, "savedata").join("main")).ok()
    }

    fn start(&self) -> Game {
        Game::start(&self.cartridge, Some(&self.save())).unwrap()
    }
}

#[test]
fn the_save_of_azahar_enters_the_console_and_its_file_stays_the_same() {
    let bench = Bench::new();
    bench.give(&[1; 4096]);
    let game = bench.start();
    assert_eq!(game.title(), Some(TITLE));
    assert_eq!(bench.inside(1), Some(vec![1; 4096]));
    let format = bench.saves(1, "savedata").with_extension("format");
    assert_eq!(read(format).unwrap(), FORMAT);
    game.close().unwrap();
    assert_eq!(read(bench.save()).unwrap(), [1; 4096]);
    assert_eq!(read_dir(bench.save().parent().unwrap()).unwrap().count(), 1);
}

#[test]
fn a_save_changed_outside_wins_over_the_one_left_in_the_console() {
    let bench = Bench::new();
    bench.give(&[1; 4096]);
    bench.start().close().unwrap();
    bench.give(&[2; 4096]);
    bench.start().close().unwrap();
    assert_eq!(bench.inside(1), Some(vec![2; 4096]));
    assert_eq!(read(bench.save()).unwrap(), [2; 4096]);
    assert_eq!(copies(&bench), [vec![1; 4096]]);
}

#[test]
fn a_deleted_save_starts_a_new_game_and_the_old_one_is_kept() {
    let bench = Bench::new();
    bench.give(&[1; 4096]);
    bench.start().close().unwrap();
    std::fs::remove_file(bench.save()).unwrap();
    bench.start().close().unwrap();
    assert_eq!(bench.inside(1), None);
    assert!(!bench.save().exists());
    assert_eq!(copies(&bench), [vec![1; 4096]]);
}

#[test]
fn a_second_console_never_shares_the_folder_of_the_first() {
    let bench = Bench::new();
    bench.give(&[1; 4096]);
    let first = bench.start();
    let second = bench.start();
    assert_eq!(bench.inside(2), Some(vec![1; 4096]));
    second.close().unwrap();
    first.close().unwrap();
}

fn copies(bench: &Bench) -> Vec<Vec<u8>> {
    let kept = read_dir(bench.saves(1, "savedata-secours")).unwrap();
    let kept = kept.filter_map(|copy| read(copy.unwrap().path().join("main")).ok());
    kept.collect()
}

#[test]
fn the_extra_data_of_azahar_enters_the_console_without_replacing_anything() {
    let bench = Bench::new();
    let card = bench.folder.path().join("card");
    let save = card.join("title/00040000/0ff3de01/data/00000001/main");
    create_dir_all(save.parent().unwrap()).unwrap();
    write(&save, [1; 4096]).unwrap();
    write(save.parent().unwrap().with_extension("metadata"), FORMAT).unwrap();
    let azahar = card.join("extdata/00000000/0000055D");
    let videos = azahar.join("user/btvideo");
    create_dir_all(azahar.join("user/reg")).unwrap();
    create_dir_all(&videos).unwrap();
    write(azahar.join("icon"), b"icon").unwrap();
    write(azahar.join("metadata"), FORMAT).unwrap();
    write(videos.join("000"), b"first").unwrap();
    write(videos.join("001"), b"second").unwrap();
    let user = bench.folder.path().join("consoles/1/user/extdata");
    let inside = user.join("000000000000055D");
    let game = || Game::start(&bench.cartridge, Some(&save)).unwrap();
    let names = |folder: &PathBuf| {
        let entries = read_dir(folder).unwrap();
        let names = entries.map(|entry| entry.unwrap().file_name().into_string().unwrap());
        let mut names: Vec<String> = names.collect();
        names.sort();
        names
    };
    game().close().unwrap();
    assert_eq!(names(&inside), ["btvideo", "reg"]);
    assert_eq!(read(inside.with_extension("format")).unwrap(), FORMAT);
    assert_eq!(read(inside.join("btvideo/000")).unwrap(), b"first");

    write(inside.join("btvideo/000"), b"played here").unwrap();
    std::fs::remove_file(inside.join("btvideo/001")).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(50));
    write(videos.join("000"), b"played there").unwrap();
    write(videos.join("002"), b"third").unwrap();
    game().close().unwrap();
    assert_eq!(names(&inside.join("btvideo")), ["000", "002"]);
    assert_eq!(read(inside.join("btvideo/000")).unwrap(), b"played here");
    assert_eq!(read(inside.join("btvideo/002")).unwrap(), b"third");
    assert_eq!(names(&videos), ["000", "001", "002"]);
}
