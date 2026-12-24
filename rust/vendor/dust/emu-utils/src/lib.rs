#![deny(unsafe_op_in_unsafe_fn)]

extern crate self as emu_utils;

mod bounded;
mod fifo;
pub mod hint;
mod mem;
mod savestate;
pub mod schedule;
pub mod simd;
mod zero;

#[doc(hidden)]
pub use proc_bitfield as __proc_bitfield;

pub use emu_utils_derive::Savestate;
pub use fifo::Fifo;
pub use mem::{BoxedByteSlice, ByteMutSlice, ByteSlice, Bytes, MemValue, OwnedBytesCellPtr};
pub use savestate::{
    load_slice_in_place, store_slice, Loadable, LoadableInPlace, PersistentReadSavestate,
    PersistentWriteSavestate, ReadError, ReadSavestate, Storable, WriteSavestate,
};
pub use zero::{make_zero, zero, zeroed_box, Zero};

pub mod mem_prelude {
    pub use crate::mem::{
        BoxedByteSlice, ByteMutSlice, ByteSlice, Bytes, MemValue, OwnedBytesCellPtr,
    };
}
