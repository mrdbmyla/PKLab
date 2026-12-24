use crate::{Loadable, LoadableInPlace, ReadSavestate, Storable, WriteSavestate};
use core::ops::{
    Add, AddAssign, BitAnd, BitOr, BitXor, Index, IndexMut, Mul, Shl, Shr, ShrAssign, Sub,
};

pub trait Element: Copy + PartialEq + PartialOrd + sealed::Sealed {
    const ZERO: Self;
    const ONES: Self;

    fn to_hub(self) -> i64;
    fn from_hub(value: i64) -> Self;
    fn add(self, rhs: Self) -> Self;
    fn sub(self, rhs: Self) -> Self;
    fn mul(self, rhs: Self) -> Self;
    fn div(self, rhs: Self) -> Self;
    fn shl(self, rhs: Self) -> Self;
    fn shr(self, rhs: Self) -> Self;
    fn and(self, rhs: Self) -> Self;
    fn or(self, rhs: Self) -> Self;
    fn xor(self, rhs: Self) -> Self;
    fn not(self) -> Self;
}

mod sealed {
    pub trait Sealed {}
}

macro_rules! impl_element {
    ($($ty:ty),*) => {
        $(
            impl sealed::Sealed for $ty {}

            impl Element for $ty {
                const ZERO: Self = 0;
                const ONES: Self = !0;

                #[inline(always)]
                fn to_hub(self) -> i64 {
                    self as i64
                }

                #[inline(always)]
                fn from_hub(value: i64) -> Self {
                    value as $ty
                }

                #[inline(always)]
                fn add(self, rhs: Self) -> Self {
                    self.wrapping_add(rhs)
                }

                #[inline(always)]
                fn sub(self, rhs: Self) -> Self {
                    self.wrapping_sub(rhs)
                }

                #[inline(always)]
                fn mul(self, rhs: Self) -> Self {
                    self.wrapping_mul(rhs)
                }

                #[inline(always)]
                fn div(self, rhs: Self) -> Self {
                    self.checked_div(rhs).unwrap_or(0)
                }

                #[inline(always)]
                fn shl(self, rhs: Self) -> Self {
                    self.wrapping_shl(rhs as u32)
                }

                #[inline(always)]
                fn shr(self, rhs: Self) -> Self {
                    self.wrapping_shr(rhs as u32)
                }

                #[inline(always)]
                fn and(self, rhs: Self) -> Self {
                    self & rhs
                }

                #[inline(always)]
                fn or(self, rhs: Self) -> Self {
                    self | rhs
                }

                #[inline(always)]
                fn xor(self, rhs: Self) -> Self {
                    self ^ rhs
                }

                #[inline(always)]
                fn not(self) -> Self {
                    !self
                }
            }
        )*
    };
}

impl_element!(u8, u16, u32, u64, i8, i16, i32, i64);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(transparent)]
pub struct Simd<T, const N: usize>([T; N]);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(transparent)]
pub struct Mask<T, const N: usize>([T; N]);

#[allow(non_camel_case_types)]
mod names {
    use super::{Mask, Simd};
    pub type u8x4 = Simd<u8, 4>;
    pub type u16x2 = Simd<u16, 2>;
    pub type u16x4 = Simd<u16, 4>;
    pub type u32x2 = Simd<u32, 2>;
    pub type u32x4 = Simd<u32, 4>;
    pub type u64x2 = Simd<u64, 2>;
    pub type u64x4 = Simd<u64, 4>;
    pub type i16x2 = Simd<i16, 2>;
    pub type i32x2 = Simd<i32, 2>;
    pub type i32x4 = Simd<i32, 4>;
    pub type i64x2 = Simd<i64, 2>;
    pub type i64x4 = Simd<i64, 4>;
    pub type mask64x4 = Mask<i64, 4>;
}
pub use names::*;

impl<T: Element, const N: usize> Simd<T, N> {
    #[inline(always)]
    pub const fn splat(value: T) -> Self {
        Simd([value; N])
    }

    #[inline(always)]
    pub const fn from_array(values: [T; N]) -> Self {
        Simd(values)
    }

    #[inline(always)]
    pub fn from_slice(values: &[T]) -> Self {
        Simd(core::array::from_fn(|i| values[i]))
    }

    #[inline(always)]
    pub const fn to_array(self) -> [T; N] {
        self.0
    }

    #[inline(always)]
    pub fn cast<U: Element>(self) -> Simd<U, N> {
        Simd(self.0.map(|v| U::from_hub(v.to_hub())))
    }

    #[inline(always)]
    fn zip(self, rhs: Self, f: impl Fn(T, T) -> T) -> Self {
        Simd(core::array::from_fn(|i| f(self.0[i], rhs.0[i])))
    }

    #[inline(always)]
    fn compare(self, rhs: Self, f: impl Fn(&T, &T) -> bool) -> Mask<T, N> {
        Mask(core::array::from_fn(|i| {
            if f(&self.0[i], &rhs.0[i]) {
                T::ONES
            } else {
                T::ZERO
            }
        }))
    }

    /// Division entiere ; une division impossible donne 0.
    #[inline(always)]
    #[must_use]
    pub fn div_or_zero(self, rhs: Self) -> Self {
        self.zip(rhs, T::div)
    }

    #[inline(always)]
    #[must_use]
    pub fn simd_min(self, rhs: Self) -> Self {
        self.zip(rhs, |a, b| if b < a { b } else { a })
    }

    #[inline(always)]
    pub fn simd_lt(self, rhs: Self) -> Mask<T, N> {
        self.compare(rhs, T::lt)
    }

    #[inline(always)]
    pub fn simd_ne(self, rhs: Self) -> Mask<T, N> {
        self.compare(rhs, T::ne)
    }

    #[inline(always)]
    pub fn reduce_sum(self) -> T {
        self.0.into_iter().fold(T::ZERO, T::add)
    }
}

impl<T: Element, const N: usize> Mask<T, N> {
    #[inline(always)]
    pub fn from_array(values: [bool; N]) -> Self {
        Mask(values.map(|v| if v { T::ONES } else { T::ZERO }))
    }

    #[inline(always)]
    pub fn select(self, set: Simd<T, N>, unset: Simd<T, N>) -> Simd<T, N> {
        Simd(core::array::from_fn(|i| {
            self.0[i].and(set.0[i]).or(self.0[i].not().and(unset.0[i]))
        }))
    }

    #[inline(always)]
    pub fn any(self) -> bool {
        self.0.into_iter().fold(T::ZERO, T::or) != T::ZERO
    }
}

impl<T: Element, const N: usize> BitAnd for Mask<T, N> {
    type Output = Self;

    #[inline(always)]
    fn bitand(self, rhs: Self) -> Self {
        Mask(core::array::from_fn(|i| self.0[i].and(rhs.0[i])))
    }
}

macro_rules! impl_ops {
    ($($op:ident $method:ident $element:ident),*) => {
        $(
            impl<T: Element, const N: usize> $op for Simd<T, N> {
                type Output = Self;

                #[inline(always)]
                fn $method(self, rhs: Self) -> Self {
                    self.zip(rhs, T::$element)
                }
            }
        )*
    };
}

impl_ops!(
    Add add add, Sub sub sub, Mul mul mul, BitAnd bitand and, BitOr bitor or, BitXor bitxor xor,
    Shl shl shl, Shr shr shr
);

macro_rules! impl_scalar_shifts {
    ($($op:ident $method:ident),*) => {
        $(
            impl<T: Element, const N: usize> $op<T> for Simd<T, N> {
                type Output = Self;

                #[inline(always)]
                fn $method(self, rhs: T) -> Self {
                    Simd(self.0.map(|v| Element::$method(v, rhs)))
                }
            }
        )*
    };
}

impl_scalar_shifts!(Shl shl, Shr shr);

impl<T: Element, const N: usize> ShrAssign<T> for Simd<T, N> {
    #[inline(always)]
    fn shr_assign(&mut self, rhs: T) {
        *self = *self >> rhs;
    }
}

impl<T: Element, const N: usize> AddAssign for Simd<T, N> {
    #[inline(always)]
    fn add_assign(&mut self, rhs: Self) {
        *self = *self + rhs;
    }
}

impl<T, const N: usize> Index<usize> for Simd<T, N> {
    type Output = T;

    #[inline(always)]
    fn index(&self, index: usize) -> &T {
        &self.0[index]
    }
}

impl<T, const N: usize> IndexMut<usize> for Simd<T, N> {
    #[inline(always)]
    fn index_mut(&mut self, index: usize) -> &mut T {
        &mut self.0[index]
    }
}

impl<T: Loadable, const N: usize> Loadable for Simd<T, N> {
    fn load<S: ReadSavestate>(save: &mut S) -> Result<Self, S::Error> {
        Loadable::load(save).map(Simd)
    }
}

impl<T: Loadable, const N: usize> LoadableInPlace for Simd<T, N> {
    fn load_in_place<S: ReadSavestate>(&mut self, save: &mut S) -> Result<(), S::Error> {
        *self = Loadable::load(save)?;
        Ok(())
    }
}

impl<T: Storable, const N: usize> Storable for Simd<T, N> {
    fn store<S: WriteSavestate>(&mut self, save: &mut S) -> Result<(), S::Error> {
        self.0.store(save)
    }
}

#[macro_export]
macro_rules! simd_swizzle {
    ($value:expr, [$($index:expr),* $(,)?]) => {{
        let value = $value;
        $crate::simd::Simd::from_array([$(value[$index]),*])
    }};
}
pub use crate::simd_swizzle;
