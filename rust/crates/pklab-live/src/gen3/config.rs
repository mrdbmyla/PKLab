#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Game {
    Emerald,
    FireRed,
    LeafGreen,
    Ruby,
    Sapphire,
}

impl Game {
    pub fn key(self) -> &'static str {
        match self {
            Game::Emerald => "EMERALD",
            Game::FireRed => "FIRERED",
            Game::LeafGreen => "LEAFGREEN",
            Game::Ruby => "RUBY",
            Game::Sapphire => "SAPPHIRE",
        }
    }

    pub fn from_code(code: &str) -> Option<Self> {
        let code = code.replace("AGB-", "");
        let known = CONFIGS.iter().find(|config| code.starts_with(config.code));
        known.map(|config| config.game)
    }
}

pub(super) enum Place {
    Pointers { first: u32, second: u32, key: u32 },
    Candidates { first: [u32; 3], key: u32 },
    Fixed { first: u32, second: u32 },
}

pub(super) struct Pocket {
    pub at: u32,
    pub slots: u32,
}

pub(super) struct Config {
    pub game: Game,
    code: &'static str,
    pub place: Place,
    pub battle_flags: u32,
    pub battle_outcome: u32,
    pub battle_text: u32,
    pub english_text: bool,
    pub battle_flag: u32,
    pub party: u32,
    pub enemy: u32,
    pub enemy_from_party: Option<i32>,
    pub money: u32,
    pub repel: u32,
    pub safari: (u32, u8),
    pub items: Pocket,
    pub balls: Pocket,
    pub count_from_party: i32,
}

const KANTO: Config = Config {
    game: Game::FireRed,
    code: "BPR",
    place: Place::Candidates {
        first: [0x0300_378C, 0x0300_4F58, 0x0300_5308],
        key: 0xF20,
    },
    battle_flags: 0x0202_2B4C,
    battle_outcome: 0x0202_3E8A,
    battle_text: 0x0202_298C,
    english_text: true,
    battle_flag: 0x439,
    party: 0x38,
    enemy: 0x0202_402C,
    enemy_from_party: Some(-0x258),
    money: 0x290,
    repel: 0x1040,
    safari: (0xFE0, 1),
    items: Pocket {
        at: 0x310,
        slots: 42,
    },
    balls: Pocket {
        at: 0x430,
        slots: 13,
    },
    count_from_party: -0x25B,
};

const HOENN: Config = Config {
    game: Game::Ruby,
    code: "AXV",
    place: Place::Fixed {
        first: 0x0202_5734,
        second: 0x0202_4EA4,
    },
    battle_flags: 0x0202_39F8,
    battle_outcome: 0x0202_4D26,
    battle_text: 0x0202_38CC,
    english_text: false,
    battle_flag: 0x43D,
    party: 0x238,
    enemy: 0x0300_45C0,
    enemy_from_party: Some(0x260),
    money: 0x490,
    repel: 0x1382,
    safari: (0x1325, 1 << 4),
    items: Pocket {
        at: 0x560,
        slots: 20,
    },
    balls: Pocket {
        at: 0x600,
        slots: 16,
    },
    count_from_party: -0x10,
};

static CONFIGS: [Config; 5] = [
    Config {
        game: Game::Emerald,
        code: "BPE",
        place: Place::Pointers {
            first: 0x0300_5D8C,
            second: 0x0300_5D90,
            key: 0xAC,
        },
        battle_flags: 0x0202_2FEC,
        battle_outcome: 0x0202_433A,
        battle_text: 0x0202_2E2C,
        english_text: true,
        battle_flag: 0x439,
        party: 0x238,
        enemy: 0x0202_4744,
        enemy_from_party: None,
        money: 0x490,
        repel: 0x13DE,
        safari: (0x1381, 1 << 4),
        items: Pocket {
            at: 0x560,
            slots: 30,
        },
        balls: Pocket {
            at: 0x650,
            slots: 16,
        },
        count_from_party: -3,
    },
    KANTO,
    Config {
        game: Game::LeafGreen,
        code: "BPG",
        ..KANTO
    },
    HOENN,
    Config {
        game: Game::Sapphire,
        code: "AXP",
        ..HOENN
    },
];

impl Config {
    pub fn fixed_party(&self) -> Option<u32> {
        let gap = self.enemy_from_party?;
        Some(self.enemy.wrapping_add_signed(-gap))
    }
}

pub(super) fn find(code: &[u8]) -> Option<&'static Config> {
    CONFIGS.iter().find(|config| {
        let wanted = config.code.as_bytes();
        code.windows(wanted.len()).any(|part| part == wanted)
    })
}
