use pklab_live::console::Console;
use pklab_live::live::Settings;
use pklab_live::preview::{game_of, Preview};
use pklab_live::{ctr, engine, gen2, gen3, nds};
use proptest::prelude::*;

const MARK: [u8; 4] = [0xCE, 0xED, 0x66, 0x66];

struct Rom(Vec<u8>);

impl Console for Rom {
    fn frame_count(&self) -> u32 {
        0
    }

    fn read(&mut self, _: u32, out: &mut [u8]) {
        out.fill(0);
    }

    fn write(&mut self, _: u32, _: &[u8]) {}

    fn read_rom(&mut self, offset: usize, out: &mut [u8]) {
        for (i, byte) in out.iter_mut().enumerate() {
            *byte = self.0.get(offset + i).copied().unwrap_or_default();
        }
    }

    fn write_rom(&mut self, _: usize, _: &[u8]) {}
}

fn head(parts: &[(usize, &[u8])]) -> Vec<u8> {
    let mut head = vec![0; 0x160];
    for (at, data) in parts {
        head[*at..at + data.len()].copy_from_slice(data);
    }
    head
}

#[test]
fn the_rom_names_the_game_exactly_like_the_memory_does() {
    for (title, key) in [
        ("PM_CRYSTAL", "CRYSTAL"),
        ("POKEMON_GLD", "GOLD"),
        ("POKEMON_SLV", "SILVER"),
    ] {
        let rom = head(&[(0x104, &MARK), (0x134, title.as_bytes())]);
        assert_eq!(game_of(&rom), Some(key));
        let live = gen2::Game::detect(&mut Rom(rom)).unwrap();
        assert_eq!(live.key(), key);
    }
    for (title, code, key) in [
        ("POKEMON EMER", "BPEF", "EMERALD"),
        ("POKEMON FIRE", "BPRF", "FIRERED"),
        ("POKEMON LEAF", "BPGE", "LEAFGREEN"),
        ("POKEMON RUBY", "AXVF", "RUBY"),
        ("POKEMON SAPP", "AXPE", "SAPPHIRE"),
        ("HACK", "BPEF", "EMERALD"),
        ("POKEMON RUBY", "BPEE", "EMERALD"),
    ] {
        let rom = [
            (0xA0, title.as_bytes()),
            (0xAC, code.as_bytes()),
            (0xB2, &[0x96]),
        ];
        let rom = head(&rom);
        assert_eq!(game_of(&rom), Some(key));
        let live = gen3::Reader::default().snapshot(&mut Rom(rom), 0.0);
        assert_eq!(gen3::Game::from_code(&live.code).unwrap().key(), key);
    }
    for game in nds::Game::all() {
        let rom = head(&[(0, game.key.as_bytes()), (0x15C, &[0x56, 0xCF])]);
        assert_eq!(game_of(&rom), Some(game.key));
        let mut ram = vec![0; nds::SIZE];
        ram[0x3F_FE00..0x3F_FE0C].copy_from_slice(&rom[..12]);
        assert_eq!(nds::Game::detect(&ram).unwrap().key, game.key);
    }
    for game in ctr::Game::all() {
        for title in [game.title, game.title | 0x8000_0000] {
            let rom = head(&[(0x100, b"NCSD"), (0x108, &title.to_le_bytes())]);
            assert_eq!(game_of(&rom), Some(game.key));
            assert_eq!(ctr::Game::of_title(title).unwrap().key, game.key);
        }
    }
}

#[test]
fn a_rom_the_memory_reader_would_not_know_stays_unknown() {
    let renamed = head(&[(0, b"HACK"), (0x0C, b"CPUF"), (0x15C, &[0x56, 0xCF])]);
    let other = head(&[(0xA0, b"POKEMON EMER"), (0xAC, b"ZZZZ"), (0xB2, &[0x96])]);
    for rom in [renamed, other, vec![], vec![0; 0x160]] {
        assert_eq!(game_of(&rom), None);
    }
}

fn settings(types: &engine::TypeOverrides) -> Settings<'_> {
    Settings {
        rom: None,
        rom_card: None,
        chart: engine::Chart::Classic,
        shiny_threshold: 8,
        types,
        season: None,
        ratio: None,
    }
}

const SIZES: [(usize, &str); 8] = [
    (0x8000, "GOLD"),
    (0x8030, "CRYSTAL"),
    (0x20000, "EMERALD"),
    (0x80000, "POKEMON PL"),
    (0x80000, "POKEMON B"),
    (0x65600, "POKEMON Y"),
    (0x6BE00, "POKEMON S"),
    (0x6CC00, "POKEMON US"),
];

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]
    #[test]
    fn a_hostile_save_never_breaks_nor_shows_anything(
        which in 0..SIZES.len(),
        cut in 0..3_usize,
        noise in proptest::collection::vec(any::<u8>(), 1..200),
    ) {
        let (size, game) = SIZES[which];
        let raw: Vec<u8> = noise.iter().copied().cycle().take(size - cut).collect();
        let types = engine::TypeOverrides::new();
        prop_assert_eq!(Preview::read(&raw, game, &settings(&types)), None);
    }
}
