use crate::Processor;

pub const TABLE_LEN: usize = 1 << 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ShiftImmTy {
    Lsl,
    Lsr,
    Asr,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DpOpImm8Ty {
    Mov,
    Cmp,
    Add,
    Sub,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DpOpRegTy {
    And,
    Eor,
    Lsl,
    Lsr,
    Asr,
    Adc,
    Sbc,
    Ror,
    Tst,
    Neg,
    Cmp,
    Cmn,
    Orr,
    Mul,
    Bic,
    Mvn,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DpOpSpecialTy {
    Add,
    Cmp,
    Mov,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LoadStoreTy {
    Str,
    Strh,
    Strb,
    Ldrsb,
    Ldr,
    Ldrh,
    Ldrb,
    Ldrsh,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Instr {
    ShiftImm { ty: ShiftImmTy, shift: u8 },
    AddSubRegImm3 { sub: bool, imm3: bool, op: u8 },
    DpOpImm8 { ty: DpOpImm8Ty, reg: u8 },
    DpOpReg(DpOpRegTy),
    DpOpSpecial { ty: DpOpSpecialTy, h1: bool, h2: bool },
    Bx { link: bool, addr_high_reg: bool },
    LoadPcRel { reg: u8 },
    LoadStoreReg { ty: LoadStoreTy, offset_reg: u8 },
    LoadStoreWbImm { byte: bool, load: bool, offset: u8 },
    LoadStoreHalfImm { load: bool, offset: u8 },
    LoadStoreStack { load: bool, reg: u8 },
    AddSpPcImm { sp: bool, dst_reg: u8 },
    AddSubSpImm7 { sub: bool },
    PushPop { pop: bool, push_r14_pop_r15: bool },
    Bkpt,
    LoadStoreMultiple { load: bool, base_reg: u8 },
    CondBranch { cond: u8 },
    Swi,
    Branch,
    BlPrefix,
    BlSuffix { exchange: bool },
    Undefined,
}

const DP_OPS: [DpOpRegTy; 16] = [
    DpOpRegTy::And,
    DpOpRegTy::Eor,
    DpOpRegTy::Lsl,
    DpOpRegTy::Lsr,
    DpOpRegTy::Asr,
    DpOpRegTy::Adc,
    DpOpRegTy::Sbc,
    DpOpRegTy::Ror,
    DpOpRegTy::Tst,
    DpOpRegTy::Neg,
    DpOpRegTy::Cmp,
    DpOpRegTy::Cmn,
    DpOpRegTy::Orr,
    DpOpRegTy::Mul,
    DpOpRegTy::Bic,
    DpOpRegTy::Mvn,
];

const LOAD_STORES: [LoadStoreTy; 8] = [
    LoadStoreTy::Str,
    LoadStoreTy::Strh,
    LoadStoreTy::Strb,
    LoadStoreTy::Ldrsb,
    LoadStoreTy::Ldr,
    LoadStoreTy::Ldrh,
    LoadStoreTy::Ldrb,
    LoadStoreTy::Ldrsh,
];

fn decode(index: usize, processor: Processor) -> Instr {
    let instr = (index << 6) as u16;
    let v5te = processor.is_v5te();
    let bit = |i: u32| instr >> i & 1 != 0;
    let mid_reg = (instr >> 6 & 7) as u8;
    let high_reg = (instr >> 8 & 7) as u8;
    let imm5 = (instr >> 6 & 0x1F) as u8;
    match instr >> 11 {
        0x00 => Instr::ShiftImm {
            ty: ShiftImmTy::Lsl,
            shift: imm5,
        },
        0x01 => Instr::ShiftImm {
            ty: ShiftImmTy::Lsr,
            shift: imm5,
        },
        0x02 => Instr::ShiftImm {
            ty: ShiftImmTy::Asr,
            shift: imm5,
        },
        0x03 => Instr::AddSubRegImm3 {
            sub: bit(9),
            imm3: bit(10),
            op: mid_reg,
        },
        0x04 => Instr::DpOpImm8 {
            ty: DpOpImm8Ty::Mov,
            reg: high_reg,
        },
        0x05 => Instr::DpOpImm8 {
            ty: DpOpImm8Ty::Cmp,
            reg: high_reg,
        },
        0x06 => Instr::DpOpImm8 {
            ty: DpOpImm8Ty::Add,
            reg: high_reg,
        },
        0x07 => Instr::DpOpImm8 {
            ty: DpOpImm8Ty::Sub,
            reg: high_reg,
        },
        0x08 if !bit(10) => Instr::DpOpReg(DP_OPS[(instr >> 6 & 0xF) as usize]),
        0x08 => {
            let ty = match instr >> 8 & 3 {
                0 => DpOpSpecialTy::Add,
                1 => DpOpSpecialTy::Cmp,
                2 => DpOpSpecialTy::Mov,
                _ if bit(7) && !v5te => return Instr::Undefined,
                _ => {
                    return Instr::Bx {
                        link: bit(7),
                        addr_high_reg: bit(6),
                    }
                }
            };
            Instr::DpOpSpecial {
                ty,
                h1: bit(7),
                h2: bit(6),
            }
        }
        0x09 => Instr::LoadPcRel { reg: high_reg },
        0x0A | 0x0B => Instr::LoadStoreReg {
            ty: LOAD_STORES[(instr >> 9 & 7) as usize],
            offset_reg: mid_reg,
        },
        0x0C..=0x0F => Instr::LoadStoreWbImm {
            byte: bit(12),
            load: bit(11),
            offset: imm5,
        },
        0x10 | 0x11 => Instr::LoadStoreHalfImm {
            load: bit(11),
            offset: imm5,
        },
        0x12 | 0x13 => Instr::LoadStoreStack {
            load: bit(11),
            reg: high_reg,
        },
        0x14 | 0x15 => Instr::AddSpPcImm {
            sp: bit(11),
            dst_reg: high_reg,
        },
        0x16 | 0x17 => match instr >> 8 & 0xF {
            0x0 => Instr::AddSubSpImm7 { sub: bit(7) },
            0x4 | 0x5 | 0xC | 0xD => Instr::PushPop {
                pop: bit(11),
                push_r14_pop_r15: bit(8),
            },
            0xE if v5te => Instr::Bkpt,
            _ => Instr::Undefined,
        },
        0x18 | 0x19 => Instr::LoadStoreMultiple {
            load: bit(11),
            base_reg: high_reg,
        },
        0x1A | 0x1B => match instr >> 8 & 0xF {
            0xE => Instr::Undefined,
            0xF => Instr::Swi,
            cond => Instr::CondBranch { cond: cond as u8 },
        },
        0x1C => Instr::Branch,
        0x1D if v5te => Instr::BlSuffix { exchange: true },
        0x1D => Instr::Undefined,
        0x1E => Instr::BlPrefix,
        _ => Instr::BlSuffix { exchange: false },
    }
}

#[must_use]
pub fn thumb(processor: Processor) -> Vec<Instr> {
    (0..TABLE_LEN).map(|i| decode(i, processor)).collect()
}
