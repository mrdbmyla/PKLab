pub const ROM_LAYOUTS: &[(&[u8], usize, usize, &str, usize)] = &[
    (
        b"\x50\x4f\x4b\x45\x4d\x4f\x4e\x20\x57\x32\x00\x00\x49\x52\x44\x46",
        576704,
        333088,
        "d7e4fe5d680752963e89201757fee2d8c0c8cf4e65230ce926bdcf0d1c6f7c51",
        101916,
    ),
    (
        b"\x50\x4f\x4b\x45\x4d\x4f\x4e\x20\x42\x32\x00\x00\x49\x52\x45\x46",
        576660,
        333100,
        "135d90bad5c20cc866e282c89e1007a4d2599d2f91cce4d4cd91c68d7405eb14",
        101872,
    ),
];
pub const RANDOMIZER_DATA: &[&str] = &[
    "a/0/0/2", "a/0/0/3", "a/0/1/6", "a/0/1/8", "a/0/1/9", "a/0/2/1", "a/0/5/6", "a/0/9/1",
    "a/0/9/2", "a/1/2/7", "a/1/6/3", "a/2/0/2", "a/2/8/2",
];
pub const GYM_SCRIPTS: &[usize] = &[978, 979];
pub const SHINY_WINDOW: usize = 36;
pub const GAME_CODES: &[(&str, &[u8])] = &[
    ("POKEMON W2", b"\x49\x52\x44"),
    ("POKEMON B2", b"\x49\x52\x45"),
];
pub const MAP_DIGESTS: &[(&str, &str)] = &[
    (
        "a/0/1/2",
        "3f94e606616c24403fc7851c482320b9f6a8417c485338fcdcd708eecf7d56fd",
    ),
    (
        "a/0/0/9",
        "dcd4150f1f65629c3ec1a7948a9267e8d43dd5fcbec41a383599a09e3a6923a5",
    ),
    (
        "a/0/0/8",
        "d3d1e73dfb092fa163a64da0b169c9df043abe5059c53f22fa404230cfee2c68",
    ),
];
pub const GYM_DIGEST: &str = "c1b30cf0d0041253ee7da7a116836fdd83478b293c5cddcda347b4cf041b5c72";
pub const LOCALIZED_CODES: &[u8] = b"\x44\x45\x46\x49\x4a\x4b\x4f\x53";
pub const FIELD_MARKER: &[u8] =
    b"\x40\x6c\x70\x47\x40\x69\x70\x47\x80\x69\x70\x47\xc0\x69\x70\x47\x00\x6a\x70\x47";
pub const ACTOR_TEMPLATE: &[u8] = b"\xff\x00\xe7\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\xff\xff\xff\xff\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00";
pub const SPAWN_CODE: &[u8] = b"\x08\xb5\x00\x23\xff\xf7\xae\xff\x08\xbd\x00\x00\xf0\xb5\x89\xb0\x07\x1c\x0d\x1c\x14\x1c\x00\xa8\x00\x21\x24\x22";
pub const MOVE_CODE: &[u8] = b"\x70\xb5\x0c\x1c\x21\x68\x16\x1c\x0a\x11\xd1\x12\x09\x0d";
pub const REMOVE_CODE: &[u8] = b"\x10\xb5\x04\x1c\x88\x30\x00\x68\x00\xf0\x34\xfd\x00\x28\x07\xd0\x20\x1c\x90\x30\x00\x68\x81\x68\x00\x29\x01\xd0";
pub const FRAME_CODE: &[u8] = b"\x0e\xf0\x6f\xf8\x08\xbd\x08\xb5";
pub const TIMER_CODE: &[u8] =
    b"\x00\x23\x10\x2b\x09\xda\x06\x4a\x99\x00\x50\x58\x01\x28\x01\xd9\x40\x1e";
