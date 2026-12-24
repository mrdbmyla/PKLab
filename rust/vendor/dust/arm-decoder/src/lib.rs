#![forbid(unsafe_code)]

pub mod arm;
pub mod thumb;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Processor {
    Arm7Tdmi,
    Arm9Es,
}

impl Processor {
    const fn is_v5te(self) -> bool {
        matches!(self, Processor::Arm9Es)
    }
}
