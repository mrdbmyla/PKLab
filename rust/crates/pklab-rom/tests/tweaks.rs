use pklab_rom::gen3::tweaks::{rs_fast_text, rse_shoes};
use pklab_rom::gen4::tweaks::{quick_text, run_sites, running_shoes};

const GBA: u32 = 0x0800_0000;
const LOAD: usize = 0x0200_0000;

fn put(data: &mut [u8], at: usize, bytes: &[u8]) {
    data[at..at + bytes.len()].copy_from_slice(bytes);
}

fn shoes_code(flag: u8) -> [u8; 14] {
    [
        flag, 0x20, 0x00, 0x01, 0x12, 0xF0, 0x08, 0xFC, 0x00, 0x06, 0x00, 0x28, 0x14, 0xD0,
    ]
}

#[test]
fn rse_shoes_need_the_flag_test_exactly_once() {
    for flag in [0x86, 0x8C] {
        let mut rom = vec![0; 0x200];
        put(&mut rom, 0x40, &shoes_code(flag));
        let mut wanted = rom.clone();
        put(&mut wanted, 0x4C, &[0xC0, 0x46]);
        assert_eq!(rse_shoes(&mut rom, flag), Ok(()));
        assert_eq!(rom, wanted);
        assert_eq!(rse_shoes(&mut rom, flag), Err(0));
        assert_eq!(rom, wanted);
    }
}

#[test]
fn rse_shoes_leave_an_unknown_rom_alone() {
    let mut none = vec![0; 0x200];
    put(&mut none, 0x40, &shoes_code(0x86));
    let kept = none.clone();
    assert_eq!(rse_shoes(&mut none, 0x8C), Err(0));
    assert_eq!(none, kept);
    put(&mut none, 0x80, &shoes_code(0x86));
    let kept = none.clone();
    assert_eq!(rse_shoes(&mut none, 0x86), Err(2));
    assert_eq!(none, kept);
}

const DELAY_CODE: [u8; 18] = [
    0x08, 0x49, 0x03, 0x48, 0x00, 0x7D, 0x40, 0x07, 0x40, 0x0F, 0x40, 0x18, 0x00, 0x78, 0x04, 0xE0,
    0x00, 0x00,
];

fn ruby(sites: &[usize]) -> Vec<u8> {
    let mut rom = vec![0; 0x400];
    put(&mut rom, 0x200, &[6, 3, 1]);
    for &at in sites {
        put(&mut rom, at, &DELAY_CODE);
        put(&mut rom, at + 36, &(GBA + 0x200).to_le_bytes());
    }
    rom
}

#[test]
fn ruby_text_speeds_up_through_its_own_table() {
    let mut rom = ruby(&[0x40]);
    let mut wanted = rom.clone();
    put(&mut wanted, 0x200, &[3, 1, 1]);
    assert_eq!(rs_fast_text(&mut rom), Ok(()));
    assert_eq!(rom, wanted);
    assert_eq!(rs_fast_text(&mut rom), Err(0));
    assert_eq!(rom, wanted);
}

#[test]
fn ruby_text_needs_one_reader_of_the_table() {
    for sites in [&[][..], &[0x40, 0x80][..]] {
        let mut rom = ruby(sites);
        let kept = rom.clone();
        assert_eq!(rs_fast_text(&mut rom), Err(sites.len()));
        assert_eq!(rom, kept);
    }
}

const CHECK: [u8; 18] = [
    0x00, 0x28, 0x04, 0xD0, 0x40, 0x88, 0x01, 0x28, 0x01, 0xD1, 0x01, 0x20, 0x70, 0x47, 0x00, 0x20,
    0x70, 0x47,
];

fn call(at: usize, to: usize) -> [u8; 4] {
    let off = (to as i64 - at as i64 - 4) >> 1;
    let high = 0xF000 | ((off >> 11) & 0x7FF) as u16;
    let low = 0xF800 | (off & 0x7FF) as u16;
    let [a, b] = high.to_le_bytes();
    let [c, d] = low.to_le_bytes();
    [a, b, c, d]
}

fn arm9(checks: &[usize], movement: &[usize], scripts: &[usize]) -> Vec<u8> {
    let mut code = vec![0; 0x400];
    for &at in checks {
        put(&mut code, at, &CHECK);
    }
    for &at in movement {
        put(&mut code, at, &call(at, 0x100));
        put(
            &mut code,
            at + 4,
            &[0x01, 0x28, 0x07, 0xD1, 0x02, 0xA9, 0x09, 0x8A],
        );
    }
    for &at in scripts {
        put(&mut code, at, &call(at, 0x100));
        put(&mut code, at + 4, &[0x20, 0x80, 0x00, 0x20]);
    }
    code
}

#[test]
fn only_the_walking_code_stops_asking_for_the_shoes() {
    let mut code = arm9(&[0x100], &[0x40, 0x200, 0x300], &[0x80]);
    let mut wanted = code.clone();
    for at in [0x40, 0x200, 0x300] {
        put(&mut wanted, at, &[0x01, 0x20, 0xC0, 0x46]);
    }
    assert_eq!(run_sites(&code, LOAD, 3), Ok(vec![0x40, 0x200, 0x300]));
    assert_eq!(running_shoes(&mut code, LOAD, 3), Ok(()));
    assert_eq!(code, wanted);
    assert!(running_shoes(&mut code, LOAD, 3).is_err());
    assert_eq!(code, wanted);
}

#[test]
fn shoes_are_refused_when_the_code_is_not_the_known_one() {
    for (checks, movement) in [
        (&[][..], &[0x40][..]),
        (&[0x100, 0x140][..], &[0x40][..]),
        (&[0x100][..], &[][..]),
        (&[0x100][..], &[0x40, 0x200][..]),
    ] {
        let mut code = arm9(checks, movement, &[]);
        let kept = code.clone();
        assert!(running_shoes(&mut code, LOAD, 1).is_err());
        assert_eq!(code, kept);
    }
}

const DELAY: [u8; 20] = [
    0x00, 0x28, 0x01, 0xD1, 0x08, 0x20, 0x08, 0xBD, 0x01, 0x28, 0x01, 0xD1, 0x04, 0x20, 0x08, 0xBD,
    0x01, 0x20, 0x08, 0xBD,
];

#[test]
fn ds_text_delays_drop_without_reaching_zero() {
    let mut code = vec![0; 0x100];
    put(&mut code, 0x20, &DELAY);
    let mut wanted = code.clone();
    wanted[0x24] = 4;
    wanted[0x2C] = 1;
    assert_eq!(quick_text(&mut code), Ok(()));
    assert_eq!(code, wanted);
    assert_eq!(quick_text(&mut code), Err(0));
    assert_eq!(code, wanted);
    let mut twice = vec![0; 0x100];
    put(&mut twice, 0x20, &DELAY);
    put(&mut twice, 0x60, &DELAY);
    let kept = twice.clone();
    assert_eq!(quick_text(&mut twice), Err(2));
    assert_eq!(twice, kept);
}
