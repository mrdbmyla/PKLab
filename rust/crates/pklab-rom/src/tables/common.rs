pub const DEFAULTS_JSON: &str = "{\"seed\": null, \"noLegendaries\": true, \"wild\": \"zone\", \"wildSimilar\": true, \"wildTheme\": false, \"wildWater\": true, \"wildLevels\": 0, \"catchEmAll\": false, \"wildHeldItems\": false, \"minCatchRate\": 0, \"trainers\": \"off\", \"trainerSimilar\": true, \"sameStage\": true, \"evolveByLevel\": false, \"trainerLevels\": 0, \"bossTheme\": true, \"fullyEvolvedAt\": 0, \"betterMovesets\": false, \"rivalStarter\": true, \"types\": \"off\", \"dualTypes\": false, \"abilities\": \"off\", \"banWonderGuard\": true, \"twoAbilities\": false, \"banTrapping\": false, \"banNegative\": true, \"banUseless\": false, \"stats\": \"off\", \"expCurve\": \"off\", \"learnsets\": \"off\", \"noGameBreaking\": true, \"goodDamaging\": 0, \"reorderDamaging\": false, \"tms\": \"off\", \"tutorMoves\": \"off\", \"tutorCompat\": \"off\", \"tutorSanity\": false, \"evolutions\": \"off\", \"evoSimilar\": true, \"evoSameType\": false, \"fullHM\": false, \"tmSanity\": false, \"e4Unique\": false, \"evoImpossible\": false, \"evoEasier\": false, \"evoNoTime\": false, \"movePower\": false, \"moveTypes\": false, \"moveAccuracy\": false, \"movePP\": false, \"moveCategory\": false, \"starters\": \"off\", \"starterList\": [], \"starter3stage\": true, \"starterTypes\": true, \"starterText\": true, \"extraBoss\": 0, \"extraImportant\": 0, \"extraRegular\": 0, \"itemsBoss\": false, \"itemsImportant\": false, \"itemsRegular\": false, \"itemsConsumable\": false, \"itemsHighestOnly\": false, \"doubleBattles\": false, \"shuffleTrainerNames\": false, \"shuffleClassNames\": false, \"tmMoves\": \"off\", \"keepFieldTMs\": true, \"trades\": \"off\", \"statics\": \"off\", \"gifts\": \"off\", \"giftSimilar\": true, \"fieldItems\": \"off\", \"fossils\": \"off\", \"fossilSimilar\": false, \"eggs\": \"off\", \"shops\": \"off\", \"runIndoors\": false, \"startShoes\": false, \"fastText\": false, \"hardcore\": false, \"levelCap\": false}";
pub const STRING_DEFAULTS: &[&str] = &[
    "wild",
    "trainers",
    "types",
    "abilities",
    "stats",
    "expCurve",
    "learnsets",
    "tms",
    "tutorMoves",
    "tutorCompat",
    "evolutions",
    "starters",
    "tmMoves",
    "trades",
    "statics",
    "gifts",
    "fieldItems",
    "fossils",
    "eggs",
    "shops",
];
pub const TYPE_FR: &[&str] = &[
    "Normal",
    "Combat",
    "Vol",
    "Poison",
    "Sol",
    "Roche",
    "Insecte",
    "Spectre",
    "Acier",
    "Feu",
    "Eau",
    "Plante",
    "Électrik",
    "Psy",
    "Glace",
    "Dragon",
    "Ténèbres",
];
pub const IMPORTANT_CLASSES: &[&str] = &[
    "Arena Leader",
    "Champion",
    "Conseil 4",
    "Elite Four",
    "Gym Leader",
    "Leader",
    "Maître",
];
pub const LEGENDARIES: &[u16] = &[
    144, 145, 146, 150, 151, 243, 244, 245, 249, 250, 251, 377, 378, 379, 380, 381, 382, 383, 384,
    385, 386, 480, 481, 482, 483, 484, 485, 486, 487, 488, 489, 490, 491, 492, 493, 494, 638, 639,
    640, 641, 642, 643, 644, 645, 646, 647, 648, 649,
];
pub const GAME_BREAKING_MOVES: &[u16] = &[12, 32, 49, 82, 90, 147, 329];
pub const ALWAYS_BANNED_ABILITIES: &[u16] = &[59, 121, 122, 161];
pub const TRAPPING_ABILITIES: &[u16] = &[23, 42, 71];
pub const NEGATIVE_ABILITIES: &[u16] = &[54, 100, 103, 112, 129];
pub const USELESS_ABILITIES: &[u16] = &[35, 50, 53, 57, 58, 107, 108, 118, 119, 132, 140];
pub const HELD_ITEMS: &[u16] = &[
    149, 150, 151, 152, 153, 154, 155, 156, 157, 158, 159, 160, 161, 162, 163, 184, 185, 186, 187,
    188, 189, 190, 191, 192, 193, 194, 195, 196, 197, 198, 199, 200, 201, 202, 203, 204, 205, 206,
    207, 209, 210, 213, 214, 217, 219, 220, 221, 222, 230, 232, 233, 234, 237, 238, 239, 240, 241,
    242, 243, 244, 245, 246, 247, 248, 249, 250, 251, 253, 254, 255, 265, 266, 267, 268, 269, 270,
    271, 275, 276, 277, 280, 281, 282, 283, 284, 285, 286, 287, 295, 296, 297, 298, 299, 300, 301,
    302, 303, 304, 305, 306, 307, 308, 309, 310, 311, 312, 313, 314, 315, 317, 318, 326, 327, 538,
    539, 540, 541, 542, 543, 544, 545, 546, 547, 548, 549, 550, 551, 552, 553, 554, 555, 556, 557,
    558, 559, 560, 561, 562, 563, 564,
];
pub const BERRIES: &[u16] = &[
    149, 150, 151, 152, 153, 154, 155, 156, 157, 158, 159, 160, 161, 162, 163, 184, 185, 186, 187,
    188, 189, 190, 191, 192, 193, 194, 195, 196, 197, 198, 199, 200, 201, 202, 203, 204, 205, 206,
    207, 209, 210,
];
pub const LEVEL_METHODS: &[u16] = &[4, 9, 10, 11, 12, 13, 14, 23, 24];
pub const STRUGGLE: u16 = 165;
pub const METRONOME: u16 = 118;
pub const WONDER_GUARD: u16 = 25;
pub const WATER: u8 = 10;
pub const EXP_CURVES: &[(&str, u8)] = &[
    ("mediumfast", 0),
    ("fast", 4),
    ("mediumslow", 3),
    ("slow", 5),
];
