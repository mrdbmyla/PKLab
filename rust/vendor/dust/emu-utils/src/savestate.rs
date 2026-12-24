use crate::{ByteMutSlice, ByteSlice, MemValue};
use core::{cell::Cell, convert::Infallible, fmt, mem::size_of};

const MAGIC: [u8; 8] = *b"PKLABDS\x01";
const MAX_RAW_SIZE: usize = 8;

pub trait ReadSavestate: Sized {
    type Error;

    fn invalid_enum() -> Self::Error;
    fn load_bytes(&mut self, output: &mut [u8]) -> Result<(), Self::Error>;
    fn start_field(&mut self, name: &[u8]) -> Result<(), Self::Error>;

    #[inline]
    fn load_raw<T: MemValue>(&mut self) -> Result<T, Self::Error> {
        let mut buffer = [0; MAX_RAW_SIZE];
        self.load_bytes(&mut buffer[..size_of::<T>()])?;
        Ok(buffer.read_le(0))
    }

    #[inline]
    fn load<T: Loadable>(&mut self) -> Result<T, Self::Error> {
        T::load(self)
    }

    #[inline]
    fn load_into<T: LoadableInPlace + ?Sized>(&mut self, value: &mut T) -> Result<(), Self::Error> {
        value.load_in_place(self)
    }
}

pub trait WriteSavestate: Sized {
    type Error;

    fn store_bytes(&mut self, bytes: &[u8]);
    fn start_field(&mut self, name: &[u8]) -> Result<(), Self::Error>;

    #[inline]
    fn store_raw<T: MemValue>(&mut self, value: T) {
        let mut buffer = [0; MAX_RAW_SIZE];
        buffer.write_le(0, value);
        self.store_bytes(&buffer[..size_of::<T>()]);
    }

    #[inline]
    fn store<T: Storable + ?Sized>(&mut self, value: &mut T) -> Result<(), Self::Error> {
        value.store(self)
    }
}

pub trait Loadable: Sized {
    fn load<S: ReadSavestate>(save: &mut S) -> Result<Self, S::Error>;
}

pub trait LoadableInPlace {
    fn load_in_place<S: ReadSavestate>(&mut self, save: &mut S) -> Result<(), S::Error>;
}

pub trait Storable {
    fn store<S: WriteSavestate>(&mut self, save: &mut S) -> Result<(), S::Error>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadError {
    UnexpectedEnd,
    InvalidValue,
    FieldMismatch,
}

impl fmt::Display for ReadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            ReadError::UnexpectedEnd => "etat tronque",
            ReadError::InvalidValue => "valeur invalide dans l'etat",
            ReadError::FieldMismatch => "champ inattendu dans l'etat",
        })
    }
}

impl std::error::Error for ReadError {}

fn field_tag(name: &[u8]) -> u32 {
    name.iter().fold(0x811C_9DC5, |hash, byte| {
        (hash ^ u32::from(*byte)).wrapping_mul(0x0100_0193)
    })
}

pub struct PersistentReadSavestate<'a> {
    remaining: &'a [u8],
}

impl<'a> PersistentReadSavestate<'a> {
    #[allow(clippy::result_unit_err)]
    pub fn new(data: &'a [u8]) -> Result<Self, ()> {
        let remaining = data.strip_prefix(&MAGIC).ok_or(())?;
        Ok(PersistentReadSavestate { remaining })
    }
}

impl ReadSavestate for PersistentReadSavestate<'_> {
    type Error = ReadError;

    #[inline]
    fn invalid_enum() -> ReadError {
        ReadError::InvalidValue
    }

    #[inline]
    fn load_bytes(&mut self, output: &mut [u8]) -> Result<(), ReadError> {
        let (bytes, remaining) = self
            .remaining
            .split_at_checked(output.len())
            .ok_or(ReadError::UnexpectedEnd)?;
        output.copy_from_slice(bytes);
        self.remaining = remaining;
        Ok(())
    }

    fn start_field(&mut self, name: &[u8]) -> Result<(), ReadError> {
        if self.load_raw::<u32>()? == field_tag(name) {
            Ok(())
        } else {
            Err(ReadError::FieldMismatch)
        }
    }
}

pub struct PersistentWriteSavestate<'a> {
    output: &'a mut Vec<u8>,
}

impl<'a> PersistentWriteSavestate<'a> {
    pub fn new(output: &'a mut Vec<u8>) -> Self {
        output.extend_from_slice(&MAGIC);
        PersistentWriteSavestate { output }
    }
}

impl WriteSavestate for PersistentWriteSavestate<'_> {
    type Error = Infallible;

    #[inline]
    fn store_bytes(&mut self, bytes: &[u8]) {
        self.output.extend_from_slice(bytes);
    }

    fn start_field(&mut self, name: &[u8]) -> Result<(), Infallible> {
        self.store_raw(field_tag(name));
        Ok(())
    }
}

pub fn load_slice_in_place<T: LoadableInPlace, S: ReadSavestate>(
    slice: &mut [T],
    save: &mut S,
) -> Result<(), S::Error> {
    slice.iter_mut().try_for_each(|v| v.load_in_place(save))
}

pub fn store_slice<T: Storable, S: WriteSavestate>(
    slice: &mut [T],
    save: &mut S,
) -> Result<(), S::Error> {
    slice.iter_mut().try_for_each(|v| v.store(save))
}

macro_rules! in_place_from_load {
    ($({$($generics:tt)*})? $ty:ty) => {
        impl $(<$($generics)*>)? LoadableInPlace for $ty {
            #[inline]
            fn load_in_place<S: ReadSavestate>(&mut self, save: &mut S) -> Result<(), S::Error> {
                *self = Loadable::load(save)?;
                Ok(())
            }
        }
    };
}

macro_rules! impl_int {
    ($($ty:ty as $raw:ty),*) => {
        $(
            impl Loadable for $ty {
                #[inline]
                fn load<S: ReadSavestate>(save: &mut S) -> Result<Self, S::Error> {
                    <$ty>::try_from(save.load_raw::<$raw>()?).map_err(|_| S::invalid_enum())
                }
            }

            in_place_from_load!($ty);

            impl Storable for $ty {
                #[inline]
                fn store<S: WriteSavestate>(&mut self, save: &mut S) -> Result<(), S::Error> {
                    save.store_raw(*self as $raw);
                    Ok(())
                }
            }
        )*
    };
}

impl_int!(
    u8 as u8, u16 as u16, u32 as u32, u64 as u64, usize as u64, i8 as i8,
    i16 as i16, i32 as i32, i64 as i64
);

impl Loadable for bool {
    #[inline]
    fn load<S: ReadSavestate>(save: &mut S) -> Result<Self, S::Error> {
        match save.load_raw::<u8>()? {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(S::invalid_enum()),
        }
    }
}

in_place_from_load!(bool);

impl Storable for bool {
    #[inline]
    fn store<S: WriteSavestate>(&mut self, save: &mut S) -> Result<(), S::Error> {
        save.store_raw(u8::from(*self));
        Ok(())
    }
}

impl Loadable for () {
    fn load<S: ReadSavestate>(_save: &mut S) -> Result<Self, S::Error> {
        Ok(())
    }
}

in_place_from_load!(());

impl Storable for () {
    fn store<S: WriteSavestate>(&mut self, _save: &mut S) -> Result<(), S::Error> {
        Ok(())
    }
}

impl<A: Loadable, B: Loadable> Loadable for (A, B) {
    fn load<S: ReadSavestate>(save: &mut S) -> Result<Self, S::Error> {
        Ok((A::load(save)?, B::load(save)?))
    }
}

in_place_from_load!({A: Loadable, B: Loadable} (A, B));

impl<A: Storable, B: Storable> Storable for (A, B) {
    fn store<S: WriteSavestate>(&mut self, save: &mut S) -> Result<(), S::Error> {
        self.0.store(save)?;
        self.1.store(save)
    }
}

impl<T: Loadable> Loadable for Option<T> {
    fn load<S: ReadSavestate>(save: &mut S) -> Result<Self, S::Error> {
        Ok(if bool::load(save)? {
            Some(T::load(save)?)
        } else {
            None
        })
    }
}

in_place_from_load!({T: Loadable} Option<T>);

impl<T: Storable> Storable for Option<T> {
    fn store<S: WriteSavestate>(&mut self, save: &mut S) -> Result<(), S::Error> {
        self.is_some().store(save)?;
        self.as_mut().map_or(Ok(()), |value| value.store(save))
    }
}

impl<T: Loadable, const N: usize> Loadable for [T; N] {
    fn load<S: ReadSavestate>(save: &mut S) -> Result<Self, S::Error> {
        let values = (0..N)
            .map(|_| T::load(save))
            .collect::<Result<Vec<_>, _>>()?;
        values.try_into().map_err(|_| S::invalid_enum())
    }
}

impl<T: LoadableInPlace, const N: usize> LoadableInPlace for [T; N] {
    fn load_in_place<S: ReadSavestate>(&mut self, save: &mut S) -> Result<(), S::Error> {
        load_slice_in_place(self, save)
    }
}

impl<T: Storable, const N: usize> Storable for [T; N] {
    fn store<S: WriteSavestate>(&mut self, save: &mut S) -> Result<(), S::Error> {
        store_slice(self, save)
    }
}

impl<T: Loadable> Loadable for Box<T> {
    fn load<S: ReadSavestate>(save: &mut S) -> Result<Self, S::Error> {
        T::load(save).map(Box::new)
    }
}

impl<T: LoadableInPlace> LoadableInPlace for Box<T> {
    fn load_in_place<S: ReadSavestate>(&mut self, save: &mut S) -> Result<(), S::Error> {
        (**self).load_in_place(save)
    }
}

impl<T: Storable> Storable for Box<T> {
    fn store<S: WriteSavestate>(&mut self, save: &mut S) -> Result<(), S::Error> {
        (**self).store(save)
    }
}

impl<T: Loadable> Loadable for Cell<T> {
    fn load<S: ReadSavestate>(save: &mut S) -> Result<Self, S::Error> {
        T::load(save).map(Cell::new)
    }
}

impl<T: LoadableInPlace> LoadableInPlace for Cell<T> {
    fn load_in_place<S: ReadSavestate>(&mut self, save: &mut S) -> Result<(), S::Error> {
        self.get_mut().load_in_place(save)
    }
}

impl<T: Storable> Storable for Cell<T> {
    fn store<S: WriteSavestate>(&mut self, save: &mut S) -> Result<(), S::Error> {
        self.get_mut().store(save)
    }
}
