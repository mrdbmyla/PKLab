use super::{all, x86};
use crate::cpu::{interpreter::Regs, psr::Psr};

const VALUES: [u32; 14] = [
    0,
    1,
    2,
    3,
    0x7F,
    0x8000,
    0x1234_5678,
    0x5555_5555,
    0xAAAA_AAAA,
    0x7FFF_FFFF,
    0x8000_0000,
    0x8000_0001,
    0xFFFF_FFFE,
    0xFFFF_FFFF,
];

fn same<T: PartialEq + std::fmt::Debug>(
    name: &str,
    inputs: (u32, u32),
    ours: impl Fn(&mut Regs) -> T,
    theirs: impl Fn(&mut Regs) -> T,
) {
    for flags in 0..16 {
        let mut regs = [Regs::STARTUP, Regs::STARTUP];
        for regs in &mut regs {
            regs.cpsr = Psr::from_raw(flags << 28 | 0x13);
        }
        let [a, b] = &mut regs;
        assert_eq!(ours(a), theirs(b), "{name} {inputs:X?} {flags:X}");
        assert_eq!(a.cpsr, b.cpsr, "{name} {inputs:X?} {flags:X}");
    }
}

macro_rules! check {
    ($module: ident, $a: expr, $b: expr, $($name: ident)*) => {
        $(same(
            stringify!($name),
            ($a, $b as u32),
            |regs| all::$module::$name(regs, $a, $b),
            |regs| x86::$module::$name(regs, $a, $b),
        );)*
    };
}

#[test]
fn portable_arithmetic_does_what_the_x86_one_does() {
    for a in VALUES {
        for b in VALUES {
            check!(arithmetic, a, b, add_s cmn adc adc_s sub_s cmp);
            check!(bit_ops, a, b, and_s tst eor_s teq orr_s bic_s);
            let wide = (a as u64) << 32 | b as u64;
            same(
                "set_nz_64",
                (a, b),
                |regs| all::bit_ops::set_nz_64(regs, wide),
                |regs| x86::bit_ops::set_nz_64(regs, wide),
            );
        }
        same(
            "set_nz",
            (a, 0),
            |regs| all::bit_ops::set_nz(regs, a),
            |regs| x86::bit_ops::set_nz(regs, a),
        );
    }
}

#[test]
fn portable_shifts_do_what_the_x86_ones_do() {
    for value in VALUES {
        for shift in 0..=u8::MAX {
            check!(shifts, value, shift, lsl_reg_s lsr_reg_s asr_reg_s ror_reg_s);
            if shift < 32 {
                check!(shifts, value, shift, lsl_imm_s lsr_imm_s asr_imm_s ror_imm_s ror_imm_s_no_rrx);
            }
            let inputs = (value, shift as u32);
            same(
                "lsl_reg",
                inputs,
                |_| all::shifts::lsl_reg(value, shift),
                |_| x86::shifts::lsl_reg(value, shift),
            );
            same(
                "lsr_reg",
                inputs,
                |_| all::shifts::lsr_reg(value, shift),
                |_| x86::shifts::lsr_reg(value, shift),
            );
        }
        same(
            "rrx",
            (value, 0),
            |regs| all::shifts::rrx(regs, value),
            |regs| x86::shifts::rrx(regs, value),
        );
    }
}
