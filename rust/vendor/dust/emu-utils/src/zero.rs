use crate::Bytes;
use core::mem::MaybeUninit;

/// # Safety
/// Une valeur dont tous les octets sont nuls doit etre valide pour le type.
pub unsafe trait Zero: Sized {}

macro_rules! impl_zero {
    ($($ty:ty),*) => {
        $(unsafe impl Zero for $ty {})*
    };
}

impl_zero!(u8, u16, u32, u64, usize, i8, i16, i32, i64, bool);

unsafe impl<T: Zero, const N: usize> Zero for [T; N] {}
unsafe impl<const N: usize> Zero for Bytes<N> {}

#[inline]
#[must_use]
pub fn zero<T: Zero>() -> T {
    unsafe { MaybeUninit::zeroed().assume_init() }
}

#[inline]
#[must_use]
pub fn zeroed_box<T: Zero>() -> Box<T> {
    unsafe { Box::new_zeroed().assume_init() }
}

#[inline]
pub fn make_zero<T: Zero>(slice: &mut [T]) {
    for value in slice {
        *value = zero();
    }
}
