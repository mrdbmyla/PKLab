#[macro_export]
macro_rules! bounded_int_lit {
    ($(#[$attr:meta])* $vis:vis struct $name:ident($int:ty), max $max:expr) => {
        $crate::bounded_int_lit!(@def [$(#[$attr])*] [$vis] $name, $int, 0, $max, <$int>::MAX);
    };
    ($(#[$attr:meta])* $vis:vis struct $name:ident($int:ty), max $max:expr, mask $mask:expr) => {
        $crate::bounded_int_lit!(@def [$(#[$attr])*] [$vis] $name, $int, 0, $max, $mask);
    };
    ($(#[$attr:meta])* $vis:vis struct $name:ident($int:ty), min $min:expr, max $max:expr) => {
        $crate::bounded_int_lit!(@def [$(#[$attr])*] [$vis] $name, $int, $min, $max, <$int>::MAX);
    };
    (@def [$($attr:tt)*] [$vis:vis] $name:ident, $int:ty, $min:expr, $max:expr, $mask:expr) => {
        $($attr)*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
        #[repr(transparent)]
        $vis struct $name($int);

        #[allow(dead_code, unused_comparisons, clippy::pedantic, clippy::absurd_extreme_comparisons)]
        impl $name {
            pub const MIN: $int = $min;
            pub const MAX: $int = $max;
            pub const MASK: $int = $mask;

            #[inline]
            const fn accepts(value: $int) -> bool {
                value >= Self::MIN && value <= Self::MAX && value & !Self::MASK == 0
            }

            #[inline]
            #[track_caller]
            pub const fn new(value: $int) -> Self {
                assert!(Self::accepts(value), "valeur hors bornes");
                Self(value)
            }

            #[inline]
            pub const fn new_checked(value: $int) -> ::core::option::Option<Self> {
                if Self::accepts(value) {
                    ::core::option::Option::Some(Self(value))
                } else {
                    ::core::option::Option::None
                }
            }

            /// # Safety
            /// `value` doit respecter `MIN`, `MAX` et `MASK`.
            #[inline]
            pub const unsafe fn new_unchecked(value: $int) -> Self {
                debug_assert!(Self::accepts(value));
                Self(value)
            }

            #[inline]
            pub const fn get(self) -> $int {
                unsafe { ::core::hint::assert_unchecked(Self::accepts(self.0)) };
                self.0
            }
        }
    };
}

#[macro_export]
macro_rules! bounded_int_from_into {
    ($name:ident($int:ty)) => {
        impl ::core::convert::From<$int> for $name {
            #[inline]
            fn from(value: $int) -> Self {
                Self::new(value)
            }
        }

        impl ::core::convert::From<$name> for $int {
            #[inline]
            fn from(value: $name) -> Self {
                value.get()
            }
        }
    };
}

#[macro_export]
macro_rules! bounded_int_unsafe_from_into {
    ($name:ident($int:ty)) => {
        impl $crate::__proc_bitfield::UnsafeFrom<$int> for $name {
            #[inline]
            unsafe fn unsafe_from(value: $int) -> Self {
                unsafe { Self::new_unchecked(value) }
            }
        }

        impl ::core::convert::From<$name> for $int {
            #[inline]
            fn from(value: $name) -> Self {
                value.get()
            }
        }
    };
}

#[macro_export]
macro_rules! bounded_int_savestate {
    ($name:ident($int:ty)) => {
        impl $crate::Loadable for $name {
            #[inline]
            fn load<S: $crate::ReadSavestate>(
                save: &mut S,
            ) -> ::core::result::Result<Self, S::Error> {
                Self::new_checked(save.load_raw::<$int>()?).ok_or_else(S::invalid_enum)
            }
        }

        impl $crate::LoadableInPlace for $name {
            #[inline]
            fn load_in_place<S: $crate::ReadSavestate>(
                &mut self,
                save: &mut S,
            ) -> ::core::result::Result<(), S::Error> {
                *self = $crate::Loadable::load(save)?;
                ::core::result::Result::Ok(())
            }
        }

        impl $crate::Storable for $name {
            #[inline]
            fn store<S: $crate::WriteSavestate>(
                &mut self,
                save: &mut S,
            ) -> ::core::result::Result<(), S::Error> {
                save.store_raw::<$int>(self.get());
                ::core::result::Result::Ok(())
            }
        }
    };
}
