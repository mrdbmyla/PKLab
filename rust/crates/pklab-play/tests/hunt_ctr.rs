use pklab_emu::{key, Emulator, Error, Frame};
use pklab_play::{Cartridge, Core, Game, Hunt, Link, Model, Speed};
use pklab_save::pk::{pk6_decrypt, pk6_encrypt, PK6_BOX};
use std::collections::BTreeMap;
use std::fs::{create_dir_all, read, read_dir, write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use tempfile::TempDir;
use zakuro_fs::testing::ncch;

const TITLE: u64 = 0x0004_0000_0FF3_DE01;
const LOOP: u32 = 0xEAFF_FFFE;
const FORMAT: [u8; 16] = [0, 16, 0, 0, 10, 0, 0, 0, 10, 0, 0, 0, 1, 0, 0, 0];
const TABLE: usize = 624 * 4;
const X: (u64, u32, u32) = (0x0004_0000_0005_5D00, 0x08C5_284C, 0x08C5_2848);
const TINY: u32 = 0x08C5_2808;
const US: (u64, u32, u32) = (0x0004_0000_001B_5000, 0x330D_35CC, 0x330D_3F8C);

#[derive(Clone)]
struct Toy {
    title: u64,
    ram: BTreeMap<u32, Vec<u8>>,
    index: u32,
    moving: bool,
}

impl Toy {
    fn new((title, table, index): (u64, u32, u32), old: Vec<u8>, at: u32) -> Self {
        let cells = [
            (table, old),
            (index, at.to_le_bytes().into()),
            (TINY, vec![5; 16]),
        ];
        Self {
            title,
            ram: cells.into(),
            index,
            moving: true,
        }
    }

    fn cartridge(self) -> Cartridge {
        Cartridge::with_core(Model::Nintendo3Ds, move || Ok(Box::new(self.clone())))
    }
}

impl Emulator for Toy {
    fn run_frame(&mut self, _: u32) {
        if let Some(cell) = self.ram.get_mut(&self.index).filter(|_| self.moving) {
            let at = u32::from_le_bytes(cell.as_slice().try_into().unwrap());
            let at = if at < 624 { at + 1 } else { 1 };
            *cell = at.to_le_bytes().into();
        }
    }

    fn frame(&self) -> Frame<'_> {
        Frame {
            width: 1,
            height: 1,
            pixels: &[0],
        }
    }

    fn audio_rate(&self) -> u32 {
        32_728
    }

    fn take_audio(&mut self, _: &mut Vec<i16>) {}

    fn read(&mut self, address: u32, out: &mut [u8]) {
        match self.ram.get(&address) {
            Some(cell) if cell.len() == out.len() => out.copy_from_slice(cell),
            _ => out.fill(0),
        }
    }

    fn write(&mut self, address: u32, data: &[u8]) {
        if let Some(cell) = self.ram.get_mut(&address) {
            *cell = data.to_vec();
        }
    }

    fn save_data(&mut self) -> Option<Vec<u8>> {
        None
    }

    fn load_save_data(&mut self, _: &[u8]) -> Result<(), Error> {
        Ok(())
    }

    fn save_state(&mut self) -> Result<Vec<u8>, Error> {
        Ok(self.ram.values().flatten().copied().collect())
    }

    fn load_state(&mut self, data: &[u8]) -> Result<(), Error> {
        let mut rest = data;
        for cell in self.ram.values_mut() {
            let (here, next) = rest.split_at(cell.len());
            cell.copy_from_slice(here);
            rest = next;
        }
        Ok(())
    }
}

impl Core for Toy {
    fn title(&self) -> Option<u64> {
        Some(self.title)
    }

    fn is_mapped(&self, address: u32, size: usize) -> bool {
        self.ram
            .get(&address)
            .is_some_and(|cell| cell.len() == size)
    }
}

fn mixed() -> Vec<u8> {
    let next = |word: &u32| Some(word.wrapping_mul(0x5D58_8B65).wrapping_add(0x26_9EC3));
    let words = std::iter::successors(Some(1_u32), next).skip(9);
    let mixed = words.map(|word| word ^ word >> 16);
    mixed.take(624).flat_map(u32::to_le_bytes).collect()
}

fn loaded(hunt: &Hunt) {
    let end = Instant::now() + Duration::from_secs(120);
    while hunt.status().loading {
        assert!(Instant::now() < end, "trop long");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn reloaded(hunt: &Hunt) {
    hunt.reload();
    std::thread::sleep(Duration::from_millis(400));
    loaded(hunt);
}

fn hunt(cartridge: &Cartridge, save: Option<&Path>) -> Hunt {
    let game = Game::start(cartridge, save).unwrap();
    let hunt = Hunt::start(game, cartridge, 8, None);
    let hunt = hunt.map_err(|(_, error)| error).unwrap();
    loaded(&hunt);
    hunt
}

fn cells(hunt: &Hunt, at: u32, size: usize) -> Vec<Vec<u8>> {
    let links = hunt.links().iter();
    links.map(|link| link.read(at, size).unwrap()).collect()
}

fn all_differ(cells: &[Vec<u8>]) -> bool {
    let twin = |(i, cell)| cells.iter().skip(i + 1).any(|other| other == cell);
    !cells.iter().enumerate().any(twin)
}

#[test]
fn four_3ds_games_never_share_their_luck_even_after_a_reload() {
    for game in [X, US] {
        let hunt = hunt(&Toy::new(game, mixed(), 17).cartridge(), None);
        let mut seen = vec![mixed()];
        seen.extend(cells(&hunt, game.1, TABLE));
        reloaded(&hunt);
        seen.extend(cells(&hunt, game.1, TABLE));
        assert_eq!(seen.len(), 9);
        assert!(all_differ(&seen));
        let mut tiny = cells(&hunt, TINY, 16);
        tiny.push(vec![5; 16]);
        assert_eq!(all_differ(&tiny), game == X);
        assert_eq!(hunt.notes(), Vec::<String>::new());
    }
}

#[test]
fn luck_is_written_only_where_a_generator_is() {
    let mut frozen = Toy::new(US, mixed(), 17);
    frozen.moving = false;
    let mut far = Toy::new(X, mixed(), 5000);
    far.moving = false;
    let empty = Toy::new(X, vec![0; TABLE], 17);
    let mut other = Toy::new(X, mixed(), 17);
    other.title = TITLE;
    for (toy, at) in [(frozen, US.1), (far, X.1), (empty, X.1), (other, X.1)] {
        let old = toy.ram[&at].clone();
        let hunt = hunt(&toy.cartridge(), None);
        assert_eq!(cells(&hunt, at, TABLE), vec![old; 4]);
        assert_eq!(cells(&hunt, TINY, 16), vec![vec![5; 16]; 4]);
        let told: Vec<String> = (1..=4)
            .map(|i| format!("[Shiny x4] hasard Azahar introuvable dans la fenêtre {i}"))
            .collect();
        assert_eq!(hunt.notes(), told);
    }
}

const OR: u64 = 0x0004_0000_0011_C400;
const OR_FIRST: [u32; 5] = around(0x08C5_9E44);
const OR_SECOND: [u32; 5] = around(0x08C5_5E64);

const fn around(index: u32) -> [u32; 5] {
    [index + 4, index, index - 64, index - 48, index + 2500]
}

fn words(words: [u32; 3]) -> Vec<u8> {
    words.into_iter().flat_map(u32::to_le_bytes).collect()
}

#[test]
fn omega_ruby_uses_the_first_sound_place_even_when_nothing_moves() {
    let good = |place: [u32; 5]| {
        [
            mixed(),
            17_u32.to_le_bytes().into(),
            vec![5; 16],
            words([0x5544, 0x9E4, place[1] - 0x70]),
            words([0x5544, 0xA8, place[3]]),
        ]
    };
    let second = || good(OR_SECOND);
    let bad = |at: usize, cell: Vec<u8>| {
        let mut cells = good(OR_FIRST);
        cells[at] = cell;
        cells
    };
    let far = 625_u32.to_le_bytes().to_vec();
    let counter = (0..624_u32).flat_map(u32::to_le_bytes).collect();
    let cases = [
        (good(OR_FIRST), second(), Some(0)),
        (bad(0, vec![0; TABLE]), second(), Some(1)),
        (bad(0, counter), second(), Some(1)),
        (bad(1, far.clone()), second(), Some(1)),
        (bad(2, vec![0; 16]), second(), Some(1)),
        (bad(3, words([0x5544, 0xA8, 0])), second(), Some(1)),
        (bad(4, words([0x5544, 0xA8, 0])), second(), Some(1)),
        (bad(1, far), good(OR_FIRST), None),
    ];
    for title in [OR, OR + 0x100] {
        for (first, second, wanted) in cases.clone() {
            let places = [OR_FIRST, OR_SECOND];
            let pairs = places.iter().flatten().copied();
            let toy = Toy {
                title,
                ram: pairs.zip(first.into_iter().chain(second)).collect(),
                index: OR_FIRST[1],
                moving: false,
            };
            let hunt = hunt(&toy.clone().cartridge(), None);
            for (i, place) in places.iter().enumerate() {
                if wanted == Some(i) {
                    assert!(all_differ(&cells(&hunt, place[0], TABLE)));
                    let index = 624_u32.to_le_bytes().to_vec();
                    assert_eq!(cells(&hunt, place[1], 4), vec![index; 4]);
                    assert!(all_differ(&cells(&hunt, place[2], 16)));
                    continue;
                }
                for at in place {
                    let old = &toy.ram[at];
                    assert_eq!(cells(&hunt, *at, old.len()), vec![old.clone(); 4]);
                }
            }
            assert_eq!(hunt.notes().is_empty(), wanted.is_some());
        }
    }
}

fn tree(folder: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut out = BTreeMap::new();
    for entry in read_dir(folder).into_iter().flatten() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            out.extend(tree(&path));
        } else if path.extension().is_none_or(|kind| kind != "lock") {
            out.insert(path.clone(), read(&path).unwrap());
        }
    }
    out
}

struct Bench {
    folder: TempDir,
    cartridge: Cartridge,
}

impl Bench {
    fn new(save: Option<u8>) -> Self {
        let folder = TempDir::new().unwrap();
        let rom = folder.path().join("jeu.3ds");
        write(&rom, ncch(TITLE, Some(&LOOP.to_le_bytes()), &[])).unwrap();
        let cartridge = Cartridge::open(&rom, &folder.path().join("consoles")).unwrap();
        let bench = Self { folder, cartridge };
        create_dir_all(bench.save().parent().unwrap()).unwrap();
        if let Some(save) = save {
            write(bench.save(), [save; 4096]).unwrap();
            write(bench.player().join("00000001.metadata"), FORMAT).unwrap();
        }
        bench
    }

    fn player(&self) -> PathBuf {
        self.folder.path().join("data")
    }

    fn save(&self) -> PathBuf {
        self.player().join("00000001").join("main")
    }

    fn user(&self, console: usize) -> PathBuf {
        let consoles = self.folder.path().join("consoles");
        consoles.join(console.to_string()).join("user")
    }

    fn inside(&self, console: usize) -> PathBuf {
        let saves = self.user(console).join("savedata");
        saves.join(format!("{TITLE:016X}")).join("main")
    }

    fn saves_in_the_four(&self) {
        for console in 2..=5 {
            create_dir_all(self.inside(console).parent().unwrap()).unwrap();
            write(self.inside(console), [9; 4096]).unwrap();
        }
    }

    fn hunt(&self) -> Hunt {
        hunt(&self.cartridge, Some(&self.save()))
    }
}

#[test]
fn each_3ds_console_owns_its_save_and_a_left_hunt_changes_nothing() {
    let bench = Bench::new(Some(1));
    let extra = bench.user(1).join("extdata").join("0055D").join("a");
    create_dir_all(extra.parent().unwrap()).unwrap();
    write(&extra, b"extra").unwrap();
    let game = Game::start(&bench.cartridge, Some(&bench.save())).unwrap();
    let before = (tree(&bench.player()), tree(&bench.user(1)));
    let hunt = Hunt::start(game, &bench.cartridge, 8, None);
    let hunt = hunt.map_err(|(_, error)| error).unwrap();
    loaded(&hunt);
    for console in 2..=5 {
        let save = bench.inside(console);
        assert_eq!(read(&save).unwrap(), [1; 4096]);
        let format = save.parent().unwrap().with_extension("format");
        assert_eq!(read(format).unwrap(), FORMAT);
        let copy = bench.user(console).join("extdata").join("0055D").join("a");
        assert_eq!(read(copy).unwrap(), b"extra");
    }
    bench.saves_in_the_four();
    std::thread::sleep(Duration::from_millis(1200));
    let now = || (tree(&bench.player()), tree(&bench.user(1)));
    assert_eq!(now(), before);
    reloaded(&hunt);
    for console in 2..=5 {
        assert_eq!(read(bench.inside(console)).unwrap(), [1; 4096]);
    }
    bench.saves_in_the_four();
    let game = hunt.quit().unwrap();
    std::thread::sleep(Duration::from_millis(700));
    assert_eq!(now(), before);
    game.close().unwrap();
    assert_eq!(now(), before);
}

#[test]
fn the_save_of_the_kept_3ds_game_reaches_the_player_and_the_old_one_stays() {
    let bench = Bench::new(Some(1));
    let hunt = bench.hunt();
    hunt.keep(1).unwrap();
    hunt.take_kept().unwrap().close().unwrap();
    assert_eq!(tree(&bench.player()).len(), 2);
    let hunt = bench.hunt();
    bench.saves_in_the_four();
    hunt.keep(2).unwrap();
    hunt.take_kept().unwrap().close().unwrap();
    drop(hunt);
    assert_eq!(read(bench.save()).unwrap(), [9; 4096]);
    let backup = bench.save().with_extension("avant_shiny4_garde");
    assert_eq!(read(backup).unwrap(), [1; 4096]);
    assert_eq!(tree(&bench.player()).len(), 3);
    let game = Game::start(&bench.cartridge, Some(&bench.save())).unwrap();
    assert_eq!(read(bench.inside(1)).unwrap(), [9; 4096]);
    game.close().unwrap();
}

#[test]
fn a_new_3ds_game_restarts_without_the_save_made_in_the_hunt() {
    let bench = Bench::new(None);
    let hunt = bench.hunt();
    bench.saves_in_the_four();
    reloaded(&hunt);
    assert!((2..=5).all(|console| !bench.inside(console).exists()));
    bench.saves_in_the_four();
    hunt.quit().unwrap().close().unwrap();
    assert!(tree(&bench.player()).is_empty());
    let hunt = bench.hunt();
    bench.saves_in_the_four();
    hunt.keep(0).unwrap();
    hunt.take_kept().unwrap().close().unwrap();
    assert_eq!(read(bench.save()).unwrap(), [9; 4096]);
}

#[test]
fn a_hunt_leaves_no_copy_of_the_saves_of_its_consoles() {
    let bench = Bench::new(Some(1));
    for _ in 0..2 {
        let hunt = bench.hunt();
        for _ in 0..2 {
            bench.saves_in_the_four();
            reloaded(&hunt);
            for console in 2..=5 {
                assert_eq!(read(bench.inside(console)).unwrap(), [1; 4096]);
            }
        }
        bench.saves_in_the_four();
        hunt.quit().unwrap().close().unwrap();
    }
    let kept = |console: &usize| bench.user(*console).join("savedata-secours").exists();
    assert_eq!((2..=5).filter(kept).count(), 0);
}

#[test]
fn the_extra_data_of_the_kept_3ds_game_is_there_the_next_time() {
    let bench = Bench::new(Some(1));
    let extra = |console: usize, name: &str| {
        let folder = bench.user(console).join("extdata").join("0055D");
        folder.join("btvideo").join(name)
    };
    create_dir_all(extra(1, "000").parent().unwrap()).unwrap();
    write(extra(1, "000"), b"old").unwrap();
    write(extra(1, "001"), b"stays").unwrap();
    let hunt = bench.hunt();
    for console in 2..=5 {
        write(extra(console, "000"), [8; 9]).unwrap();
        write(extra(console, "002"), [8; 7]).unwrap();
    }
    assert_eq!(read(extra(1, "000")).unwrap(), b"old");
    hunt.keep(1).unwrap();
    hunt.take_kept().unwrap().close().unwrap();
    drop(hunt);
    assert_eq!(read(extra(1, "000")).unwrap(), [8; 9]);
    assert_eq!(read(extra(1, "001")).unwrap(), b"stays");
    assert_eq!(read(extra(1, "002")).unwrap(), [8; 7]);
}

fn wanted(name: &str) -> PathBuf {
    std::env::var(name).unwrap().into()
}

fn sum(raw: &[u8]) -> u32 {
    let mix = |sum: u32, byte: &u8| (sum ^ u32::from(*byte)).wrapping_mul(0x0100_0193);
    raw.iter().fold(0x811C_9DC5, mix)
}

fn speeds(hunt: &Hunt, seconds: u64) -> Vec<f64> {
    let frames = || hunt.links().iter().map(|link| link.stats().frames);
    let (from, start) = (frames().collect::<Vec<_>>(), Instant::now());
    std::thread::sleep(Duration::from_secs(seconds));
    let time = start.elapsed().as_secs_f64();
    let done = frames().zip(from).map(|(now, from)| (now - from) as f64);
    done.map(|frames| (frames / time).round()).collect()
}

fn show(hunt: &Hunt, label: &str) {
    for (i, slot) in hunt.status().board.slots.iter().enumerate() {
        let show = slot.show.iter().map(|mon| {
            let id = mon.id.unwrap_or_default();
            format!("{} N{:?} {id:08X} {}", mon.name, mon.level, mon.shiny)
        });
        let show: Vec<String> = show.collect();
        println!(
            "{label} {} prete={} morte={} {show:?}",
            i + 1,
            slot.ready,
            slot.dead
        );
    }
}

fn wait(limit: u64, mut done: impl FnMut() -> bool) -> bool {
    let end = Instant::now() + Duration::from_secs(limit);
    while Instant::now() < end {
        if done() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    false
}

fn picture(link: &Link, name: &str) {
    let image = link.image();
    let mut raw = format!("P6 {} {} 255\n", image.width, image.height).into_bytes();
    let dots = image.pixels.iter();
    raw.extend(dots.flat_map(|dot| [*dot as u8, (dot >> 8) as u8, (dot >> 16) as u8]));
    write(wanted("PKLAB_CTR_WORK").join(format!("{name}.ppm")), raw).unwrap();
}

fn tap(hunt: &Hunt, button: u32, point: Option<(u16, u16)>, rest: u64) {
    for down in [true, false] {
        for link in hunt.links() {
            link.keys().hold(if down { button } else { 0 });
            link.set_touch(point.filter(|_| down));
        }
        std::thread::sleep(Duration::from_millis(if down { 130 } else { rest }));
    }
}

fn save_in_game(hunt: &Hunt, at: &str) {
    let (x, y) = at.split_once('x').unwrap();
    (0..12).for_each(|_| tap(hunt, key::B, None, 400));
    tap(hunt, key::STICK_DOWN | key::B, None, 500);
    tap(hunt, key::X, None, 2000);
    tap(
        hunt,
        0,
        Some((x.parse().unwrap(), y.parse().unwrap())),
        5000,
    );
    tap(hunt, key::A, None, 15_000);
}

fn luck_of(title: u64) -> (u32, u32) {
    match title & 0xFFFF_FFFF {
        0x55D00 | 0x55E00 => (X.1, X.2),
        0x11C400 | 0x11C500 => (OR_SECOND[0], OR_SECOND[1]),
        0x164800 | 0x175E00 => (0x3319_5B7C, 0x3319_653C),
        _ => (US.1, US.2),
    }
}

fn game_of(link: &Link) -> &'static pklab_live::ctr::Game {
    let game = link.title().and_then(pklab_live::ctr::Game::of_title);
    game.unwrap()
}

fn foe_place(link: &Link, id: u32) -> u32 {
    let (from, to) = game_of(link).battle;
    let raw = link.read(from, (to - from) as usize).unwrap();
    let words = raw
        .as_chunks()
        .0
        .iter()
        .map(|word| u32::from_le_bytes(*word));
    let words: Vec<u32> = words.collect();
    let sound = |at: &u32| (0x0800_0000..0x4000_0000).contains(at);
    let heads = words
        .windows(4)
        .filter(|head| sound(&head[0]) && head[1] == 0);
    let heads = heads.filter(|head| (1..=807).contains(&(head[3] & 0xFFFF)));
    let places = heads.filter_map(|head| {
        let place = link.read(head[0] + 4, 4).ok()?;
        Some(u32::from_le_bytes(place.try_into().ok()?)).filter(sound)
    });
    let is_foe = |place: &u32| {
        let pk = link.read(*place, PK6_BOX).map(|raw| pk6_decrypt(&raw));
        pk.is_ok_and(|pk| pk[0x18..0x1C] == id.to_le_bytes())
    };
    places.into_iter().find(is_foe).unwrap()
}

fn make_shiny(link: &Link, party: u32) {
    let raw = link.read(party, PK6_BOX).unwrap();
    let mut pk = pk6_decrypt(&raw);
    let half = |at: usize| u16::from_le_bytes([pk[at], pk[at + 1]]);
    let (low, trainer) = (half(0x18) ^ 0x1234, half(0x0C) ^ half(0x0E));
    pk[0x18..0x1A].copy_from_slice(&low.to_le_bytes());
    pk[0x1A..0x1C].copy_from_slice(&(low ^ trainer).to_le_bytes());
    let words = pk[8..PK6_BOX].as_chunks().0.iter();
    let sum = words.fold(0_u16, |sum, word| {
        sum.wrapping_add(u16::from_le_bytes(*word))
    });
    pk[6..8].copy_from_slice(&sum.to_le_bytes());
    let new = pk6_encrypt(&pk).unwrap();
    let edit = pklab_play::Edit {
        at: party,
        old: raw,
        new,
    };
    assert!(link.swap(vec![edit]).unwrap());
}

#[test]
#[ignore = "lit PKLAB_CTR_ROM, PKLAB_CTR_STATE et PKLAB_CTR_SAVE, dessine sur la carte graphique"]
fn a_real_3ds_game_is_hunted_four_times() {
    let (rom, work) = (wanted("PKLAB_CTR_ROM"), wanted("PKLAB_CTR_WORK"));
    let say = |text: &str| println!("PHASE {text}");
    let player = work.join("data");
    let save = player.join("00000001").join("main");
    create_dir_all(save.parent().unwrap()).unwrap();
    std::fs::copy(wanted("PKLAB_CTR_SAVE"), &save).unwrap();
    let note = wanted("PKLAB_CTR_SAVE")
        .parent()
        .unwrap()
        .with_extension("metadata");
    std::fs::copy(note, player.join("00000001.metadata")).unwrap();
    let cartridge = Cartridge::open(&rom, &work.join("consoles")).unwrap();
    let game = Game::start(&cartridge, Some(&save)).unwrap();
    game.load_state_file(&wanted("PKLAB_CTR_STATE")).unwrap();
    std::thread::sleep(Duration::from_secs(2));
    game.set_speed(Speed::Unlimited);
    let (from, start) = (game.stats().frames, Instant::now());
    std::thread::sleep(Duration::from_secs(6));
    let alone = (game.stats().frames - from) as f64 / start.elapsed().as_secs_f64();
    println!("seule {alone:.0} i/s");
    game.set_speed(Speed::Times(1));
    let (table, index) = luck_of(game.title().unwrap());
    println!("index {:?}", game.read(index, 4).unwrap());
    let old = game.read(table, TABLE).unwrap();
    let before = tree(&player);
    say("une");
    let start = Instant::now();
    let hunt = Hunt::start(game, &cartridge, 8, None);
    let hunt = hunt.map_err(|(_, error)| error).unwrap();
    println!("ouverture {:.1} s", start.elapsed().as_secs_f64());
    loaded(&hunt);
    println!("prete en {:.1} s", start.elapsed().as_secs_f64());
    say("quatre");
    let mut tables = vec![old];
    tables.extend(cells(&hunt, table, TABLE));
    println!(
        "tables {:08X?}",
        tables.iter().map(|raw| sum(raw)).collect::<Vec<_>>()
    );
    assert!(all_differ(&tables));
    println!("notes {:?}", hunt.notes());
    let ready = || hunt.status().board.slots.iter().all(|slot| slot.ready);
    println!("equipes lues {}", wait(10, ready));
    show(&hunt, "debut");
    println!("x1 {:?}", speeds(&hunt, 5));
    hunt.set_speed(Speed::Unlimited);
    println!("libre {:?}", speeds(&hunt, 8));
    let touch = std::env::var("PKLAB_CTR_RUN").is_ok();
    let foes = || {
        hunt.status().board.slots.map(|slot| {
            slot.show
                .iter()
                .filter_map(|mon| mon.id)
                .collect::<Vec<_>>()
        })
    };
    let first = foes();
    let met = wait(90, || {
        for (step, (stick, time)) in [(key::STICK_LEFT, 330), (key::STICK_RIGHT, 220)]
            .into_iter()
            .enumerate()
        {
            for (link, slot) in hunt.links().iter().zip(hunt.status().board.slots) {
                let fighting = !slot.show.is_empty();
                let hold = if fighting { 0 } else { stick | key::B };
                link.keys().hold(hold);
                let run = fighting
                    && touch
                    && first
                        .iter()
                        .flatten()
                        .any(|id| slot.show.iter().any(|mon| mon.id == Some(*id)));
                link.set_touch((run && step == 0).then_some((160, 225)));
            }
            std::thread::sleep(Duration::from_millis(time));
        }
        let now = foes();
        now.iter()
            .zip(&first)
            .all(|(now, first)| !now.is_empty() && now != first)
    });
    println!("rencontres {met}");
    show(&hunt, "rencontre");
    hunt.set_speed(Speed::Times(1));
    std::thread::sleep(Duration::from_millis(300));
    for (i, link) in hunt.links().iter().enumerate() {
        link.keys().release();
        link.set_touch(None);
        picture(link, &format!("vue{}", i + 1));
    }
    assert_eq!(tree(&player), before);
    if std::env::var("PKLAB_CTR_FOE").is_ok() {
        assert!(wait(5, || !hunt.status().board.slots[2].show.is_empty()));
        let foe = hunt.status().board.slots[2].show[0].id.unwrap();
        let link = &hunt.links()[2];
        make_shiny(link, foe_place(link, foe));
        let start = Instant::now();
        let stopped = wait(10, || hunt.status().kept.is_some());
        let time = start.elapsed().as_secs_f64();
        println!("arret sur adversaire {stopped} en {time:.1} s");
        show(&hunt, "adversaire");
        assert_eq!(hunt.status().kept, Some(2));
        let shown = &hunt.status().board.slots[2].show;
        assert!(shown.iter().any(|mon| mon.shiny));
        let kept = hunt.take_kept().unwrap();
        println!("notes {:?}", hunt.notes());
        let frames = kept.stats().frames;
        assert!(wait(5, || kept.stats().frames > frames + 30));
        kept.close().unwrap();
        println!("sauvegarde du joueur intacte {}", tree(&player) == before);
        say("fin");
        return;
    }
    reloaded(&hunt);
    let again = cells(&hunt, table, TABLE);
    tables.extend(again);
    println!("rechargement tables differentes {}", all_differ(&tables));
    println!("notes {:?}", hunt.notes());
    println!("equipes relues {}", wait(10, ready));
    println!("x1 encore {:?}", speeds(&hunt, 8));
    say("rechargee");
    let saving = std::env::var("PKLAB_CTR_SAVEAT");
    if let Ok(at) = &saving {
        save_in_game(&hunt, at);
        for (i, link) in hunt.links().iter().enumerate() {
            picture(link, &format!("sauve{}", i + 1));
        }
        let old = &before[&save];
        let consoles = tree(&work.join("consoles"));
        let changed = consoles.iter().filter(|(path, data)| {
            let live = path.components().any(|part| part.as_os_str() == "savedata");
            live && path.ends_with("main") && *data != old
        });
        println!("sauvegardes faites dans les consoles {}", changed.count());
        println!("sauvegarde du joueur intacte {}", tree(&player) == before);
        assert_eq!(tree(&player), before);
    }
    if std::env::var("PKLAB_CTR_KILL").is_ok() {
        println!("TUE-MOI");
        std::thread::sleep(Duration::from_secs(60));
    }
    if std::env::var("PKLAB_CTR_SHINY").is_ok() {
        let link = &hunt.links()[2];
        let shown = &hunt.status().board.slots[2].show;
        println!("combat au moment du shiny {}", !shown.is_empty());
        make_shiny(link, game_of(link).party);
        let start = Instant::now();
        let stopped = wait(10, || hunt.status().kept.is_some());
        println!(
            "arret automatique {stopped} {:?} en {:.1} s",
            hunt.status().kept,
            start.elapsed().as_secs_f64()
        );
        show(&hunt, "trouve");
        assert_eq!(hunt.status().kept, Some(2));
        let kept = hunt.take_kept().unwrap();
        println!("notes {:?}", hunt.notes());
        let frames = kept.stats().frames;
        assert!(wait(5, || kept.stats().frames > frames + 30));
        println!("evenements {:?}", kept.events());
        kept.close().unwrap();
    } else if saving.is_ok() {
        hunt.keep(1).unwrap();
        let kept = hunt.take_kept().unwrap();
        println!(
            "ecrite chez le joueur {}",
            wait(5, || tree(&player) != before)
        );
        println!("evenements {:?}", kept.events());
        kept.close().unwrap();
        let backup = save.with_extension("avant_shiny4_garde");
        println!(
            "copie de secours egale {}",
            read(backup).unwrap() == before[&save]
        );
        assert_ne!(read(&save).unwrap(), before[&save]);
        say("fin");
        return;
    } else {
        let game = hunt.quit().unwrap();
        let frames = game.stats().frames;
        assert!(wait(5, || game.stats().frames > frames + 30));
        println!("evenements {:?}", game.events());
        let start = Instant::now();
        let closed = game.close();
        println!("fermeture {:.1} s", start.elapsed().as_secs_f64());
        closed.unwrap();
    }
    let after = tree(&player);
    println!("sauvegarde du joueur intacte {}", after == before);
    assert_eq!(after, before);
    say("fin");
}
