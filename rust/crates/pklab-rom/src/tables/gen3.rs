use crate::rx::Pattern;
pub const CHARS: &[(u8, &str)] = &[
    (0, " "),
    (171, "!"),
    (172, "?"),
    (173, "."),
    (174, "-"),
    (184, ","),
    (180, "'"),
    (27, "é"),
    (26, "è"),
    (22, "à"),
    (25, "ç"),
    (28, "ê"),
    (32, "î"),
    (36, "ô"),
    (6, "É"),
    (181, "♂"),
    (182, "♀"),
    (83, "PK"),
    (84, "MN"),
    (187, "A"),
    (213, "a"),
    (188, "B"),
    (214, "b"),
    (189, "C"),
    (215, "c"),
    (190, "D"),
    (216, "d"),
    (191, "E"),
    (217, "e"),
    (192, "F"),
    (218, "f"),
    (193, "G"),
    (219, "g"),
    (194, "H"),
    (220, "h"),
    (195, "I"),
    (221, "i"),
    (196, "J"),
    (222, "j"),
    (197, "K"),
    (223, "k"),
    (198, "L"),
    (224, "l"),
    (199, "M"),
    (225, "m"),
    (200, "N"),
    (226, "n"),
    (201, "O"),
    (227, "o"),
    (202, "P"),
    (228, "p"),
    (203, "Q"),
    (229, "q"),
    (204, "R"),
    (230, "r"),
    (205, "S"),
    (231, "s"),
    (206, "T"),
    (232, "t"),
    (207, "U"),
    (233, "u"),
    (208, "V"),
    (234, "v"),
    (209, "W"),
    (235, "w"),
    (210, "X"),
    (236, "x"),
    (211, "Y"),
    (237, "y"),
    (212, "Z"),
    (238, "z"),
    (161, "0"),
    (162, "1"),
    (163, "2"),
    (164, "3"),
    (165, "4"),
    (166, "5"),
    (167, "6"),
    (168, "7"),
    (169, "8"),
    (170, "9"),
];
pub const BOSS_MARKERS3: &[&str] = &[
    "ELITE FOUR",
    "CONSEIL 4",
    "TOP 4",
    "ELITE VIER",
    "ALTO MANDO",
    "CONSIGLIO 4",
];
pub const BOSS_CLASSES3: &[&str] = &["CHAMPION", "CONSEIL 4", "ELITE FOUR", "LEADER", "MAITRE"];
pub const TYPE_WORDS3: &[&str] = &[
    "NORMAL", "COMBAT", "VOL", "POISON", "SOL", "ROCHE", "INSECTE", "SPECTRE", "ACIER", "???",
    "FEU", "EAU", "PLANTE", "ELECTRIK", "PSY", "GLACE", "DRAGON", "TENEBRES",
];
pub const TM_ORDER3: &[&str] = &[
    "CT01", "CT02", "CT03", "CT04", "CT05", "CT06", "CT07", "CT08", "CT09", "CT10", "CT11", "CT12",
    "CT13", "CT14", "CT15", "CT16", "CT17", "CT18", "CT19", "CT20", "CT21", "CT22", "CT23", "CT24",
    "CT25", "CT26", "CT27", "CT28", "CT29", "CT30", "CT31", "CT32", "CT33", "CT34", "CT35", "CT36",
    "CT37", "CT38", "CT39", "CT40", "CT41", "CT42", "CT43", "CT44", "CT45", "CT46", "CT47", "CT48",
    "CT49", "CT50", "CS01", "CS02", "CS03", "CS04", "CS05", "CS06", "CS07", "CS08",
];
pub const FOSSILS3: &[u16] = &[138, 140, 142, 345, 347];
pub const FIXED_DAMAGE3: &[u16] = &[49, 69, 82, 101, 149, 162];
pub const STARTERS3_RS: &[u16] = &[252, 255, 258];
pub const STARTERS3_E: &[u16] = &[252, 255, 258];
pub const STARTERS3_FRLG: &[u16] = &[1, 7, 4];
pub const EGGS3_RS: &[u16] = &[360];
pub const EGGS3_E: &[u16] = &[360];
pub const EGGS3_FRLG: &[u16] = &[175];
pub const GIFTS3_RS: &[(u16, u8)] = &[(345, 20), (347, 20), (351, 25), (374, 5)];
pub const GIFTS3_E: &[(u16, u8)] = &[
    (152, 5),
    (155, 5),
    (158, 5),
    (345, 20),
    (347, 20),
    (351, 25),
    (374, 5),
];
pub const GIFTS3_FRLG: &[(u16, u8)] =
    &[(129, 5), (131, 25), (133, 25), (138, 5), (140, 5), (142, 5)];
pub const STATICS3_RS: &[(u16, u8)] = &[
    (100, 25),
    (101, 30),
    (352, 30),
    (377, 40),
    (378, 40),
    (379, 40),
    (380, 50),
    (381, 50),
    (382, 45),
    (383, 45),
    (384, 70),
];
pub const STATICS3_E: &[(u16, u8)] = &[
    (100, 25),
    (101, 30),
    (185, 40),
    (352, 30),
    (377, 40),
    (378, 40),
    (379, 40),
    (382, 70),
    (383, 70),
    (384, 70),
];
pub const STATICS3_FRLG: &[(u16, u8)] = &[
    (97, 30),
    (101, 34),
    (105, 30),
    (143, 30),
    (144, 50),
    (145, 50),
    (146, 50),
    (150, 70),
];
pub const EVENTMONS3_RS: &[(u16, u8)] = &[];
pub const EVENTMONS3_E: &[(u16, u8)] = &[
    (151, 30),
    (249, 70),
    (250, 70),
    (380, 50),
    (381, 50),
    (386, 30),
];
pub const EVENTMONS3_FRLG: &[(u16, u8)] = &[(249, 70), (250, 70), (386, 30)];
pub const TRADES3_RS: (u16, u16, usize) = (296, 287, 3);
pub const TRADES3_E: (u16, u16, usize) = (273, 280, 4);
pub const TRADES3_FRLG: (u16, u16, usize) = (122, 63, 9);
pub const TITLES: &[(&str, &str)] = &[
    ("GOLD", "POKEMON_GLD"),
    ("SILVER", "POKEMON_SLV"),
    ("CRYSTAL", "PM_CRYSTAL"),
    ("RUBY", "POKEMON RUBY"),
    ("SAPPHIRE", "POKEMON SAPP"),
    ("EMERALD", "POKEMON EMER"),
    ("FIRERED", "POKEMON FIRE"),
    ("LEAFGREEN", "POKEMON LEAF"),
];
pub const GEN3_UNSUPPORTED: &[(&str, &str)] = &[(
    "moveCategory",
    "catégorie des attaques (fixée par le type en 3G)",
)];
pub const G3_LOOP: &[u8] = b"\x19\x2c\x00\xd1\x01\x36\x01\x37\x05\x2f";
pub const G3_LEVEL: Pattern = Pattern {
    text: "(?s-u)\\x38\\x21(?P<g1>....)\\x64\\x28.\\xd1",
    backs: &[],
};
pub const G3_SITE: Pattern = Pattern { text: "(?s-u)(?P<reg>\\x89\\x46|\\x81\\x46)(?P<site>.\\x48\\x01\\x68\\x01\\x20\\x01\\x40\\x00\\x29).\\xd0", backs: &[] };
pub const G3_SITE_RS: Pattern = Pattern {
    text: "(?s-u)(?P<reg>\\x98\\x46)(?P<site>.\\x48\\x00\\x88\\x01\\x21\\x01\\x40\\x00\\x29).\\xd0",
    backs: &[],
};
pub const G3_FLAG: Pattern = Pattern { text: "(?s-u)\\x10\\xb5\\x00\\x04\\x04\\x0c\\x20\\x1c....\\x00\\x28\\x09\\xd0\\x00\\x78\\x07\\x21\\x21\\x40\\x08\\x41\\x01\\x21\\x08\\x40\\x00\\x28\\x01\\xd0\\x01\\x20\\x00\\xe0\\x00\\x20\\x10\\xbc\\x02\\xbc\\x08\\x47", backs: &[] };
pub const EXP_TOP: &[u32] = &[1000000, 600000, 1640000, 1059860, 800000, 1250000];
pub const FLAGS3: &[(&str, (u32, u32))] = &[
    ("RUBY", (2055, 2052)),
    ("SAPPHIRE", (2055, 2052)),
    ("EMERALD", (2151, 2148)),
    ("FIRERED", (2080, 2092)),
    ("LEAFGREEN", (2080, 2092)),
];
pub const NATURE_SITE: Pattern = Pattern { text: "(?s-u)(?P<reg>[\\x21\\x29])\\x88\\x48\\x01\\x40\\x1a\\xff\\x21(?P<div>.[\\xf0-\\xf7].[\\xf8-\\xff])\\x00\\x06\\x06\\x0e", backs: &[] };
pub const NATURE_PID: Pattern = Pattern {
    text: "(?s-u)\\x82\\x44(?:\\x2c\\x19|\\x43\\x46\\xdc\\x19|\\x2d\\x19|\\x43\\x46\\xdd\\x19)$",
    backs: &[],
};
pub const NATURE_CALL: Pattern = Pattern { text: "(?s-u)\\x00\\x47\\xc0\\x46\\x08\\x47\\xc0\\x46\\x10\\x47\\xc0\\x46(?P<g1>\\x18\\x47)\\xc0\\x46", backs: &[] };
pub const NATURE_HOOK: &[u8] = b"\x30\xb5\x04\x1c\xe5\x78\x00\x2d\x1b\xd0\x69\x09\x00\x29\x07\xd0\x02\x29\x05\xd8\x01\x39\x50\x46\x40\x08\x40\x00\x08\x43\x82\x46\x1f\x20\x05\x40\x0d\xd0\x01\x3d\x18\x2d\x0a\xd8\x50\x46\x19\x21\x06\xdf\x68\x1a\x19\x30\x15\x21\x48\x43\x19\x21\x06\xdf\x09\x02\x8a\x44\x20\x88\x41\x01\x08\x1a\xff\x21\x06\xdf\x00\x06\x06\x0e\x30\xbc\x02\xbc\x08\x47\xc0\x46";
pub const RUN_SIG3_RS: &[u8] = b"\x02\x48\xc0\x7d\x08\x28\x03\xd1\x01\x20\x02\xe0";
pub const RUN_SIG3_E: &[u8] = b"\x81\x7e\x04\x20\x08\x40\x00\x28\x06\xd0";
pub const RUN_SIG3_FRLG: &[u8] = b"\x41\x7e\x02\x20\x08\x40\x00\x28\x06\xd0";
pub const TEXT_SIG3: &[u8] = b"\x08\x04\x01\x00\x00\x02";
pub const G2_SITE: Pattern = Pattern { text: "(?s-u)\\x3e\\x01\\xcd(?P<param>..)\\x7e\\xfe\\x7e\\xcc..(?P<site>\\xf0(?P<q3>.)\\xea(?P<s1>..)\\xf0(?P<q2>.)\\xea(?P<s0>..))\\xfa..\\x21..\\xcd..\\x21..\\xcd", backs: &[] };
pub const G2_EXP: Pattern = Pattern { text: "(?s-u)\\x19\\x7e\\xea(?P<species>..)\\xcd(?P<base>..)\\xc5\\x16\\x64\\x21(?P<exp>..)\\x3e(?P<bank>.)\\xcf\\xc1", backs: &[] };
pub const G2_JOHTO: Pattern = Pattern {
    text: "(?s-u)\\xfa(?P<g1>..)\\x57\\xe6\\x04\\x87\\x87\\x47\\x7a\\xe6\\x10\\x0f\\x0f\\x4f",
    backs: &[],
};
