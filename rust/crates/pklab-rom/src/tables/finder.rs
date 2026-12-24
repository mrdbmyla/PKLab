pub const CTR_TITLES: &[(u64, &str)] = &[
    (0x0004000000055e00, "POKEMON Y"),
    (0x000400000011c400, "POKEMON OR"),
    (0x00040000001b5000, "POKEMON US"),
    (0x0004000000164800, "POKEMON S"),
    (0x0004000000175e00, "POKEMON M"),
    (0x0004000000055d00, "POKEMON X"),
    (0x000400000011c500, "POKEMON AS"),
    (0x00040000001b5100, "POKEMON UM"),
];
pub const NDS_TITLES: &[&str] = &[
    "POKEMON B",
    "POKEMON B2",
    "POKEMON D",
    "POKEMON HG",
    "POKEMON P",
    "POKEMON PL",
    "POKEMON SS",
    "POKEMON W",
    "POKEMON W2",
];
pub const NDS_CODES: &[(&str, &str)] = &[
    ("ADA", "POKEMON D"),
    ("APA", "POKEMON P"),
    ("CPU", "POKEMON PL"),
    ("IPK", "POKEMON HG"),
    ("IPG", "POKEMON SS"),
    ("IRB", "POKEMON B"),
    ("IRA", "POKEMON W"),
    ("IRE", "POKEMON B2"),
    ("IRD", "POKEMON W2"),
];
pub const GBA_TITLES: &[(&str, &str)] = &[
    ("POKEMON EMER", "EMERALD"),
    ("POKEMON FIRE", "FIRERED"),
    ("POKEMON LEAF", "LEAFGREEN"),
    ("POKEMON RUBY", "RUBY"),
    ("POKEMON SAPP", "SAPPHIRE"),
];
pub const GBC_TITLES: &[(&str, &str)] = &[
    ("PM_CRYSTAL", "CRYSTAL"),
    ("POKEMON_GLD", "GOLD"),
    ("POKEMON_SLV", "SILVER"),
];
pub const GBA_CODES: &[(&str, &str)] = &[
    ("BPE", "EMERALD"),
    ("BPR", "FIRERED"),
    ("BPG", "LEAFGREEN"),
    ("AXV", "RUBY"),
    ("AXP", "SAPPHIRE"),
];
pub const CTR_EXTS: &[&str] = &[".3ds", ".cci", ".cxi"];
pub const ROM_EXTS: &[&str] = &[
    ".3ds", ".agb", ".bin", ".cci", ".cxi", ".dsi", ".gb", ".gba", ".gbc", ".nds", ".rom", ".srl",
];
pub const SKIP_DIRS: &[&str] = &[
    "$recycle.bin",
    "$windows.~bt",
    "$windows.~ws",
    "$winreagent",
    ".git",
    "__pycache__",
    "appdata",
    "config.msi",
    "msocache",
    "node_modules",
    "perflogs",
    "program files",
    "program files (x86)",
    "programdata",
    "recovery",
    "site-packages",
    "system volume information",
    "windows",
    "windows.old",
];
pub const MIN_SIZE: u64 = 262144;
pub const MAX_SIZE: u64 = 1073741824;
pub const MAX_SIZE_CTR: u64 = 8589934592;
pub const FULL_SCAN_MAX_AGE: u64 = 21600;
