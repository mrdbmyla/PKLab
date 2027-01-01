pub fn palette_rom() -> Vec<u8> {
    let mut rom = vec![0; 0x20000];
    rom[..7].copy_from_slice(b"PALETTE");
    rom[12..16].copy_from_slice(b"TEST");
    let mut put = |at: usize, n: u32| rom[at..at + 4].copy_from_slice(&n.to_le_bytes());
    let load = |reg: u32, n| [0xE59F_0000 | (reg << 12), 0xEA00_0000, n];
    let mut video = vec![];
    for (address, value) in [
        (0x0400_0304, 0x820F),
        (0x0400_0000, 0x10000),
        (0x0400_1000, 0x10000),
    ] {
        video.extend(load(0, value));
        video.extend(load(4, address));
        video.push(0xE584_0000);
    }
    video.extend(load(5, 0));
    video.extend(load(6, 0x0500_0000));
    video.extend(load(7, 0x0500_0400));
    video.extend([0xE285_5001, 0xE1C6_50B0, 0xE1C7_50B0, 0xEAFF_FFFB]);
    let mut input = load(0, 0x0400_0130).to_vec();
    input.extend(load(1, 0x0220_0000));
    input.extend([
        0xE590_2000,
        0xE590_3004,
        0xE581_2000,
        0xE581_3004,
        0xEAFF_FFFA,
    ]);
    for (field, offset, target, code) in [
        (0x20, 0x8000, 0x0200_0000, video),
        (0x30, 0x9000, 0x0238_0000, input),
    ] {
        put(field, offset);
        put(field + 4, target);
        put(field + 8, target);
        put(field + 12, 0x1000);
        for (i, word) in code.into_iter().enumerate() {
            put(offset as usize + i * 4, word);
        }
    }
    rom
}
