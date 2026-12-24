use crate::Processor;

pub const TABLE_LEN: usize = 1 << 12;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ShiftTy {
    Lsl,
    Lsr,
    Asr,
    Ror,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MsrTy {
    Reg,
    Imm,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DspMulTy {
    Smulxy { acc: bool },
    Smulwy { acc: bool },
    Smlalxy,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DpOpTy {
    And,
    Eor,
    Sub,
    Rsb,
    Add,
    Adc,
    Sbc,
    Rsc,
    Tst,
    Teq,
    Cmp,
    Cmn,
    Orr,
    Mov,
    Bic,
    Mvn,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DpOperand {
    Imm,
    Reg { shift_ty: ShiftTy, shift_imm: bool },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MiscTransferTy {
    Ldrh,
    Strh,
    Ldrd,
    Strd,
    Ldrsb,
    Ldrsh,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MiscAddressing {
    Post,
    PreNoWb,
    Pre,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WbAddressing {
    Post,
    PostUser,
    PreNoWb,
    Pre,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WbOff {
    Imm,
    Reg(ShiftTy),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Instr {
    Mrs {
        spsr: bool,
    },
    Msr {
        ty: MsrTy,
        spsr: bool,
    },
    Bx {
        link: bool,
    },
    Clz,
    SatAddSub {
        sub: bool,
        doubled: bool,
    },
    Bkpt,
    DspMul(DspMulTy),
    DpOp {
        ty: DpOpTy,
        set_flags: bool,
        op: DpOperand,
    },
    Mul {
        acc: bool,
        set_flags: bool,
    },
    MulLong {
        acc: bool,
        set_flags: bool,
        signed: bool,
    },
    Swp {
        byte: bool,
    },
    MiscTransfer {
        ty: MiscTransferTy,
        addressing: MiscAddressing,
        offset_upwards: bool,
        offset_imm: bool,
    },
    WbTransfer {
        load: bool,
        byte: bool,
        addressing: WbAddressing,
        offset_upwards: bool,
        offset: WbOff,
    },
    TransferMultiple {
        load: bool,
        increment: bool,
        base_excluded: bool,
        writeback: bool,
        s_bit: bool,
    },
    Branch {
        link: bool,
    },
    Mcrr,
    Mrrc,
    Stc,
    Ldc,
    Cdp,
    Mcr,
    Mrc,
    Swi,
    Undefined,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum UncondInstr {
    Pld,
    BlxImm,
    Mcrr,
    Mrrc,
    Stc,
    Ldc,
    Cdp,
    Mcr,
    Mrc,
    Undefined,
}

const SHIFTS: [ShiftTy; 4] = [ShiftTy::Lsl, ShiftTy::Lsr, ShiftTy::Asr, ShiftTy::Ror];

const DP_OPS: [DpOpTy; 16] = [
    DpOpTy::And,
    DpOpTy::Eor,
    DpOpTy::Sub,
    DpOpTy::Rsb,
    DpOpTy::Add,
    DpOpTy::Adc,
    DpOpTy::Sbc,
    DpOpTy::Rsc,
    DpOpTy::Tst,
    DpOpTy::Teq,
    DpOpTy::Cmp,
    DpOpTy::Cmn,
    DpOpTy::Orr,
    DpOpTy::Mov,
    DpOpTy::Bic,
    DpOpTy::Mvn,
];

#[derive(Clone, Copy)]
struct Key {
    high: u16,
    low: u16,
}

impl Key {
    const fn new(index: usize) -> Self {
        Key {
            high: (index >> 4) as u16,
            low: (index & 0xF) as u16,
        }
    }

    const fn bit(self, instr_bit: u32) -> bool {
        if instr_bit >= 20 {
            self.high >> (instr_bit - 20) & 1 != 0
        } else {
            self.low >> (instr_bit - 4) & 1 != 0
        }
    }

    const fn shift_ty(self) -> ShiftTy {
        SHIFTS[(self.low >> 1 & 3) as usize]
    }
}

fn multiply_or_swap(key: Key) -> Instr {
    match key.high {
        0x00..=0x03 => Instr::Mul {
            acc: key.bit(21),
            set_flags: key.bit(20),
        },
        0x08..=0x0F => Instr::MulLong {
            acc: key.bit(21),
            set_flags: key.bit(20),
            signed: key.bit(22),
        },
        0x10 | 0x14 => Instr::Swp { byte: key.bit(22) },
        _ => Instr::Undefined,
    }
}

fn misc_transfer(key: Key) -> Instr {
    let ty = match (key.bit(20), key.low >> 1 & 3) {
        (false, 1) => MiscTransferTy::Strh,
        (true, 1) => MiscTransferTy::Ldrh,
        (true, 2) => MiscTransferTy::Ldrsb,
        (true, 3) => MiscTransferTy::Ldrsh,
        (false, 2) => MiscTransferTy::Ldrd,
        (false, 3) => MiscTransferTy::Strd,
        _ => return Instr::Undefined,
    };
    Instr::MiscTransfer {
        ty,
        addressing: match (key.bit(24), key.bit(21)) {
            (false, _) => MiscAddressing::Post,
            (true, false) => MiscAddressing::PreNoWb,
            (true, true) => MiscAddressing::Pre,
        },
        offset_upwards: key.bit(23),
        offset_imm: key.bit(22),
    }
}

fn control_or_dsp(key: Key, processor: Processor) -> Instr {
    let op = key.high >> 1 & 3;
    let v5te = processor.is_v5te();
    match (key.low, op) {
        (0x0, 0 | 2) => Instr::Mrs { spsr: key.bit(22) },
        (0x0, _) => Instr::Msr {
            ty: MsrTy::Reg,
            spsr: key.bit(22),
        },
        (0x1, 1) => Instr::Bx { link: false },
        (0x1, 3) if v5te => Instr::Clz,
        (0x3, 1) if v5te => Instr::Bx { link: true },
        (0x5, _) if v5te => Instr::SatAddSub {
            sub: op & 1 != 0,
            doubled: op & 2 != 0,
        },
        (0x7, 1) if v5te => Instr::Bkpt,
        (0x8 | 0xA | 0xC | 0xE, _) => Instr::DspMul(match op {
            0 => DspMulTy::Smulxy { acc: true },
            1 => DspMulTy::Smulwy { acc: !key.bit(5) },
            2 => DspMulTy::Smlalxy,
            _ => DspMulTy::Smulxy { acc: false },
        }),
        _ => Instr::Undefined,
    }
}

fn data_processing(key: Key, op: DpOperand) -> Instr {
    Instr::DpOp {
        ty: DP_OPS[(key.high >> 1 & 0xF) as usize],
        set_flags: key.bit(20),
        op,
    }
}

fn single_transfer(key: Key, offset: WbOff) -> Instr {
    Instr::WbTransfer {
        load: key.bit(20),
        byte: key.bit(22),
        addressing: match (key.bit(24), key.bit(21)) {
            (false, false) => WbAddressing::Post,
            (false, true) => WbAddressing::PostUser,
            (true, false) => WbAddressing::PreNoWb,
            (true, true) => WbAddressing::Pre,
        },
        offset_upwards: key.bit(23),
        offset,
    }
}

fn decode_cond(index: usize, processor: Processor) -> Instr {
    let key = Key::new(index);
    let is_compare_without_flags = key.high & 0x19 == 0x10;
    match key.high >> 5 {
        0 if key.low & 9 == 9 => {
            if key.low == 9 {
                multiply_or_swap(key)
            } else {
                misc_transfer(key)
            }
        }
        0 if is_compare_without_flags => control_or_dsp(key, processor),
        0 => data_processing(
            key,
            DpOperand::Reg {
                shift_ty: key.shift_ty(),
                shift_imm: !key.bit(4),
            },
        ),
        1 if is_compare_without_flags => {
            if key.bit(21) {
                Instr::Msr {
                    ty: MsrTy::Imm,
                    spsr: key.bit(22),
                }
            } else {
                Instr::Undefined
            }
        }
        1 => data_processing(key, DpOperand::Imm),
        2 => single_transfer(key, WbOff::Imm),
        3 if key.bit(4) => Instr::Undefined,
        3 => single_transfer(key, WbOff::Reg(key.shift_ty())),
        4 => Instr::TransferMultiple {
            load: key.bit(20),
            increment: key.bit(23),
            base_excluded: key.bit(24),
            writeback: key.bit(21),
            s_bit: key.bit(22),
        },
        5 => Instr::Branch { link: key.bit(24) },
        6 => match key.high {
            0xC4 if processor.is_v5te() => Instr::Mcrr,
            0xC5 if processor.is_v5te() => Instr::Mrrc,
            0xC0 | 0xC1 | 0xC4 | 0xC5 => Instr::Undefined,
            _ if key.bit(20) => Instr::Ldc,
            _ => Instr::Stc,
        },
        _ if key.bit(24) => Instr::Swi,
        _ if !key.bit(4) => Instr::Cdp,
        _ if key.bit(20) => Instr::Mrc,
        _ => Instr::Mcr,
    }
}

fn decode_uncond(index: usize, processor: Processor) -> UncondInstr {
    let key = Key::new(index);
    if !processor.is_v5te() {
        return UncondInstr::Undefined;
    }
    match key.high >> 5 {
        2 if key.high & 0x17 == 0x15 => UncondInstr::Pld,
        3 if key.high & 0x17 == 0x15 && !key.bit(4) => UncondInstr::Pld,
        5 => UncondInstr::BlxImm,
        6 if key.high & 0x1A == 0 => UncondInstr::Undefined,
        6 if key.bit(20) => UncondInstr::Ldc,
        6 => UncondInstr::Stc,
        7 if key.bit(24) => UncondInstr::Undefined,
        7 if !key.bit(4) => UncondInstr::Cdp,
        7 if key.bit(20) => UncondInstr::Mrc,
        7 => UncondInstr::Mcr,
        _ => UncondInstr::Undefined,
    }
}

#[must_use]
pub fn cond(processor: Processor) -> Vec<Instr> {
    (0..TABLE_LEN).map(|i| decode_cond(i, processor)).collect()
}

#[must_use]
pub fn uncond(processor: Processor) -> Vec<UncondInstr> {
    (0..TABLE_LEN)
        .map(|i| decode_uncond(i, processor))
        .collect()
}
