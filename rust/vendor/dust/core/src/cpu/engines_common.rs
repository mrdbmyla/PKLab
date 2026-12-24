/// Passe une enumeration sans donnees en parametre generique constant, sous forme d'octet.
macro_rules! const_param {
    ($ty:ident: $($variant:ident),+ $(,)?) => {
        impl $ty {
            #[inline(always)]
            pub const fn code(self) -> u8 {
                self as u8
            }

            #[inline(always)]
            pub const fn from_code(code: u8) -> Self {
                $(if code == Self::$variant as u8 {
                    return Self::$variant;
                })+
                panic!("invalid const parameter")
            }
        }
    };
}
pub(crate) use const_param;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ShiftTy {
    Lsl,
    Lsr,
    Asr,
    Ror,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ShiftImmTy {
    Lsl,
    Lsr,
    Asr,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DpOpImm8Ty {
    Mov,
    Cmp,
    Add,
    Sub,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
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

impl DpOpRegTy {
    pub const fn is_unary(self) -> bool {
        matches!(self, Self::Neg | Self::Mvn)
    }

    pub const fn is_shift(self) -> bool {
        matches!(self, Self::Lsl | Self::Lsr | Self::Asr | Self::Ror)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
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

impl DpOpTy {
    pub const fn is_test(self) -> bool {
        matches!(self, Self::Tst | Self::Teq | Self::Cmp | Self::Cmn)
    }

    pub const fn is_unary(self) -> bool {
        matches!(self, Self::Mov | Self::Mvn)
    }

    pub const fn sets_carry(self) -> bool {
        match self {
            Self::And
            | Self::Eor
            | Self::Tst
            | Self::Teq
            | Self::Orr
            | Self::Mov
            | Self::Bic
            | Self::Mvn => false,
            Self::Sub
            | Self::Rsb
            | Self::Add
            | Self::Adc
            | Self::Sbc
            | Self::Rsc
            | Self::Cmp
            | Self::Cmn => true,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DpOperand {
    Imm,
    Reg { shift_ty: ShiftTy, shift_imm: bool },
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum WbAddressing {
    Post,
    PostUser,
    PreNoWb,
    Pre,
}

impl WbAddressing {
    pub const fn preincrement(self) -> bool {
        matches!(self, WbAddressing::PreNoWb | WbAddressing::Pre)
    }

    pub const fn writeback(self) -> bool {
        !matches!(self, WbAddressing::PreNoWb)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum WbOffTy {
    Imm,
    Reg(ShiftTy),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MiscAddressing {
    Post,
    PreNoWb,
    Pre,
}

impl MiscAddressing {
    pub const fn preincrement(self) -> bool {
        !matches!(self, MiscAddressing::Post)
    }

    pub const fn writeback(self) -> bool {
        !matches!(self, MiscAddressing::PreNoWb)
    }
}

const_param!(ShiftTy: Lsl, Lsr, Asr, Ror);

const_param!(ShiftImmTy: Lsl, Lsr, Asr);

const_param!(DpOpImm8Ty: Mov, Cmp, Add, Sub);

const_param!(DpOpRegTy: And, Eor, Lsl, Lsr, Asr, Adc, Sbc, Ror, Tst, Neg, Cmp, Cmn, Orr, Mul, Bic, Mvn);

const_param!(DpOpTy: And, Eor, Sub, Rsb, Add, Adc, Sbc, Rsc, Tst, Teq, Cmp, Cmn, Orr, Mov, Bic, Mvn);

const_param!(WbAddressing: Post, PostUser, PreNoWb, Pre);

const_param!(MiscAddressing: Post, PreNoWb, Pre);

impl DpOperand {
    #[inline(always)]
    pub const fn code(self) -> u8 {
        match self {
            Self::Imm => 0,
            Self::Reg {
                shift_ty,
                shift_imm,
            } => 1 | (shift_imm as u8) << 1 | shift_ty.code() << 2,
        }
    }

    #[inline(always)]
    pub const fn from_code(code: u8) -> Self {
        if code == 0 {
            Self::Imm
        } else {
            Self::Reg {
                shift_ty: ShiftTy::from_code(code >> 2),
                shift_imm: code & 2 != 0,
            }
        }
    }
}

impl WbOffTy {
    #[inline(always)]
    pub const fn code(self) -> u8 {
        match self {
            Self::Imm => 0,
            Self::Reg(shift_ty) => 1 + shift_ty.code(),
        }
    }

    #[inline(always)]
    pub const fn from_code(code: u8) -> Self {
        if code == 0 {
            Self::Imm
        } else {
            Self::Reg(ShiftTy::from_code(code - 1))
        }
    }
}
