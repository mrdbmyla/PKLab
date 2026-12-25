use crate::rx::Pattern;
pub const CHARS2: &[(u8, &str)] = &[
    (127, " "),
    (224, "'"),
    (227, "-"),
    (230, "?"),
    (231, "!"),
    (232, "."),
    (244, ","),
    (239, "♂"),
    (245, "♀"),
    (243, "/"),
    (154, "("),
    (155, ")"),
    (156, ":"),
    (157, ";"),
    (225, "PK"),
    (226, "MN"),
    (128, "A"),
    (160, "a"),
    (129, "B"),
    (161, "b"),
    (130, "C"),
    (162, "c"),
    (131, "D"),
    (163, "d"),
    (132, "E"),
    (164, "e"),
    (133, "F"),
    (165, "f"),
    (134, "G"),
    (166, "g"),
    (135, "H"),
    (167, "h"),
    (136, "I"),
    (168, "i"),
    (137, "J"),
    (169, "j"),
    (138, "K"),
    (170, "k"),
    (139, "L"),
    (171, "l"),
    (140, "M"),
    (172, "m"),
    (141, "N"),
    (173, "n"),
    (142, "O"),
    (174, "o"),
    (143, "P"),
    (175, "p"),
    (144, "Q"),
    (176, "q"),
    (145, "R"),
    (177, "r"),
    (146, "S"),
    (178, "s"),
    (147, "T"),
    (179, "t"),
    (148, "U"),
    (180, "u"),
    (149, "V"),
    (181, "v"),
    (150, "W"),
    (182, "w"),
    (151, "X"),
    (183, "x"),
    (152, "Y"),
    (184, "y"),
    (153, "Z"),
    (185, "z"),
    (246, "0"),
    (247, "1"),
    (248, "2"),
    (249, "3"),
    (250, "4"),
    (251, "5"),
    (252, "6"),
    (253, "7"),
    (254, "8"),
    (255, "9"),
];
pub const TYPE_MAP: &[(u8, u8)] = &[
    (0, 0),
    (1, 1),
    (2, 2),
    (3, 3),
    (4, 4),
    (5, 5),
    (7, 6),
    (8, 7),
    (9, 8),
    (20, 9),
    (21, 10),
    (22, 11),
    (23, 12),
    (24, 13),
    (25, 14),
    (26, 15),
    (27, 16),
];
pub const STARTERS2: &[u16] = &[152, 155, 158];
pub const BOSS_CLASSES: &[usize] = &[
    1, 2, 3, 4, 5, 6, 7, 8, 11, 13, 14, 15, 16, 17, 18, 19, 21, 26, 35, 46, 63, 64,
];
pub const RIVAL_CLASSES: &[usize] = &[9, 42];
pub const UNSUPPORTED: &[(&str, &str)] = &[
    ("abilities", "talents (n'existent pas en 2G)"),
    ("tutorMoves", "tuteurs d'attaques"),
    ("tutorCompat", "tuteurs d'attaques"),
    (
        "moveCategory",
        "catégorie des attaques (fixée par le type en 2G)",
    ),
    ("fossils", "fossiles (pas de fossiles à ranimer en 2G)"),
    ("doubleBattles", "combats doubles (n'existent pas en 2G)"),
    ("runIndoors", "course (n'existe pas en 2G)"),
    ("startShoes", "course (n'existe pas en 2G)"),
];
pub const STONES: &[u16] = &[8, 22, 23, 24, 34, 169];
pub const HELD2: &[u16] = &[
    3, 73, 74, 76, 77, 78, 79, 80, 81, 82, 83, 84, 88, 95, 96, 98, 102, 104, 106, 107, 108, 109,
    113, 117, 119, 125, 138, 139, 140, 143, 144, 146, 150, 173, 174,
];
pub const BERRIES2: &[u16] = &[74, 78, 79, 80, 83, 84, 109, 139, 150, 173, 174];
pub const HM_MOVES2: &[u16] = &[15, 19, 57, 70, 127, 148, 250];
pub const FIELD_TMS2: &[&str] = &["CT02", "CT08"];
pub const ELM_TAIL: &[u8] = b"\xf4\x7f\xab\xa4\x55\x54\x8c\x8e\x8d";
pub const TYPE_WORDS2: &[&[u8]] = &[
    b"\xad\xae\xb1\xac\xa0\xab",
    b"\xa2\xae\xac\xa1\xa0\xb3",
    b"\xb5\xae\xab",
    b"\xaf\xae\xa8\xb2\xae\xad",
    b"\xb2\xae\xab",
    b"\xb1\xae\xa2\xa7\xa4",
    b"\xa8\xad\xb2\xa4\xa2\xb3\xa4",
    b"\xb2\xaf\xa4\xa2\xb3\xb1\xa4",
    b"\xa0\xa2\xa8\xa4\xb1",
    b"\xa3\xa4\x7f\xa5\xa4\xb4",
    b"\xd5\xa4\xa0\xb4",
    b"\xaf\xab\xa0\xad\xb3\xa4",
    b"\xea\xab\xa4\xa2\xb3\xb1\xa8\xaa",
    b"\xaf\xb2\xb8",
    b"\xa6\xab\xa0\xa2\xa4",
    b"\xa3\xb1\xa0\xa6\xae\xad",
    b"\xb3\xea\xad\xbb\xa1\xb1\xa4\xb2",
];
pub const TM_SIG: &[u8] = b"\xdf\x1d\xae\xcd\x2e\x5c\xc0\xf9";
pub const MART_SIG: &[u8] = b"\x04\x12\x09\x0d\x0c\xff";
pub const DV_SIG: &[u8] = b"\x9a\x77\x88\x88\x98\x88\x98\x88\x98\x88\x98\x88";
pub const ATTR_SIG: &[u8] = b"\x00\x00\x19\xd3\x03\x44\x00\x00\x00\x19\xd3\x03\x44\x00";
pub const CLASS_CHARS: &[u8] = &[
    74, 84, 127, 128, 129, 130, 131, 132, 133, 134, 135, 136, 137, 138, 139, 140, 141, 142, 143,
    144, 145, 146, 147, 148, 149, 150, 151, 152, 153, 160, 161, 162, 163, 164, 165, 166, 167, 168,
    169, 170, 171, 172, 173, 174, 175, 176, 177, 178, 179, 180, 181, 182, 183, 184, 185, 224, 225,
    226, 227, 230, 231, 232, 239, 243, 244, 245, 246, 247, 248, 249, 250, 251, 252, 253, 254, 255,
];
pub const NAME_CHARS: &[u8] = &[
    127, 128, 129, 130, 131, 132, 133, 134, 135, 136, 137, 138, 139, 140, 141, 142, 143, 144, 145,
    146, 147, 148, 149, 150, 151, 152, 153, 160, 161, 162, 163, 164, 165, 166, 167, 168, 169, 170,
    171, 172, 173, 174, 175, 176, 177, 178, 179, 180, 181, 182, 183, 184, 185, 224, 227, 232,
];
pub const CLASS_FIRST: &[&[u8]] = &[
    b"\x82\x87\x80\x8c\x8f\x88\x8e\x8d\x50",
    b"\x8b\x84\x80\x83\x84\x91\x50",
    b"\x80\x91\x84\x8d\x80\x8b\x84\x88\x93\x84\x91\x50",
    b"\x82\x80\x8f\x8e\x8f\x80\x8b\x84\x92\x93\x91\x80\x50",
    b"\x8b\x88\x83\x84\x91\x50",
];
pub const OPS_GOLD: crate::gen2::rom::Ops = crate::gen2::rom::Ops {
    load: 92,
    start: 94,
    cry: 131,
    pic: 85,
    sound: 132,
    wait: 133,
    give: 157,
};
pub const OPS_CRYSTAL: crate::gen2::rom::Ops = crate::gen2::rom::Ops {
    load: 93,
    start: 95,
    cry: 132,
    pic: 86,
    sound: 133,
    wait: 134,
    give: 158,
};
pub const TYPE1_RE: Pattern = Pattern { text: "(?s-u)\\x62\\x6b\\x2a\\xfe\\xff\\xc8\\xea(?P<g1>..)\\x2a\\xea(?P<g2>..)\\x3e\\x01\\xea..\\xe5\\x3e.\\xcd(?P<g3>..)\\xe1\\x18", backs: &[] };
pub const TYPE2_RE: Pattern = Pattern { text: "(?s-u)\\xcd..\\xfa(?P<g1>..)\\x3d\\x21(?P<g2>..)\\x01\\x30\\x00\\xcd(?P<g3>..)\\x54\\x5d\\xe1\\x06\\x04\\x2a\\x12\\x13\\x05", backs: &[] };
pub const MOVE_TIERS: &[u8] = &[1, 14, 24, 38];
