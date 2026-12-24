use crate::{Loadable, LoadableInPlace, ReadSavestate, Storable, WriteSavestate};
use core::{
    fmt,
    mem::size_of,
    ops::{Deref, DerefMut},
    ptr::NonNull,
};

mod sealed {
    pub trait Sealed {}
}

pub trait MemValue: Copy + sealed::Sealed + crate::Zero + 'static {
    #[must_use]
    fn from_le(self) -> Self;
    #[must_use]
    fn from_be(self) -> Self;
    #[must_use]
    fn to_le(self) -> Self;
    #[must_use]
    fn to_be(self) -> Self;
    #[must_use]
    fn le_byte(self, index: usize) -> u8;

    /// # Safety
    /// `ptr` doit etre aligne et lisible sur la taille du type.
    #[inline]
    #[must_use]
    unsafe fn read_le_aligned(ptr: *const Self) -> Self {
        unsafe { ptr.read() }.from_le()
    }

    /// # Safety
    /// `ptr` doit etre aligne et modifiable sur la taille du type.
    #[inline]
    unsafe fn write_le_aligned(self, ptr: *mut Self) {
        unsafe { ptr.write(self.to_le()) }
    }
}

macro_rules! impl_mem_value {
    ($($ty:ident),*) => {
        $(
            impl sealed::Sealed for $ty {}

            impl MemValue for $ty {
                #[inline]
                fn from_le(self) -> Self {
                    $ty::from_le(self)
                }

                #[inline]
                fn from_be(self) -> Self {
                    $ty::from_be(self)
                }

                #[inline]
                fn to_le(self) -> Self {
                    $ty::to_le(self)
                }

                #[inline]
                fn to_be(self) -> Self {
                    $ty::to_be(self)
                }

                #[inline]
                fn le_byte(self, index: usize) -> u8 {
                    self.to_le_bytes()[index]
                }
            }
        )*
    };
}

impl_mem_value!(u8, u16, u32, u64, usize, i8, i16, i32, i64);

#[inline]
#[track_caller]
fn check_range<T>(len: usize, addr: usize) {
    assert!(
        size_of::<T>() <= len && addr <= len - size_of::<T>(),
        "acces memoire hors bornes"
    );
}

pub trait ByteSlice {
    /// # Safety
    /// `addr` doit etre dans la tranche.
    #[must_use]
    unsafe fn read_unchecked(&self, addr: usize) -> u8;

    #[must_use]
    fn read_ne<T: MemValue>(&self, addr: usize) -> T;

    /// # Safety
    /// `addr` et la taille lue doivent rester dans la tranche.
    #[must_use]
    unsafe fn read_ne_unchecked<T: MemValue>(&self, addr: usize) -> T;

    /// # Safety
    /// Comme `read_ne_unchecked`, avec une adresse alignee pour `T`.
    #[must_use]
    unsafe fn read_ne_aligned_unchecked<T: MemValue>(&self, addr: usize) -> T;

    #[inline]
    #[must_use]
    #[track_caller]
    fn read_le<T: MemValue>(&self, addr: usize) -> T {
        self.read_ne::<T>(addr).from_le()
    }

    #[inline]
    #[must_use]
    #[track_caller]
    fn read_be<T: MemValue>(&self, addr: usize) -> T {
        self.read_ne::<T>(addr).from_be()
    }

    /// # Safety
    /// Voir `read_ne_unchecked`.
    #[inline]
    #[must_use]
    unsafe fn read_le_unchecked<T: MemValue>(&self, addr: usize) -> T {
        unsafe { self.read_ne_unchecked::<T>(addr) }.from_le()
    }

    /// # Safety
    /// Voir `read_ne_aligned_unchecked`.
    #[inline]
    #[must_use]
    unsafe fn read_le_aligned_unchecked<T: MemValue>(&self, addr: usize) -> T {
        unsafe { self.read_ne_aligned_unchecked::<T>(addr) }.from_le()
    }
}

impl ByteSlice for [u8] {
    #[inline]
    unsafe fn read_unchecked(&self, addr: usize) -> u8 {
        unsafe { *self.get_unchecked(addr) }
    }

    #[inline]
    #[track_caller]
    fn read_ne<T: MemValue>(&self, addr: usize) -> T {
        check_range::<T>(self.len(), addr);
        unsafe { self.read_ne_unchecked(addr) }
    }

    #[inline]
    unsafe fn read_ne_unchecked<T: MemValue>(&self, addr: usize) -> T {
        unsafe { self.as_ptr().add(addr).cast::<T>().read_unaligned() }
    }

    #[inline]
    unsafe fn read_ne_aligned_unchecked<T: MemValue>(&self, addr: usize) -> T {
        unsafe { self.as_ptr().add(addr).cast::<T>().read() }
    }
}

pub trait ByteMutSlice: ByteSlice {
    /// # Safety
    /// `addr` doit etre dans la tranche.
    unsafe fn write_unchecked(&mut self, addr: usize, value: u8);

    fn write_ne<T: MemValue>(&mut self, addr: usize, value: T);

    #[inline]
    #[track_caller]
    fn write_le<T: MemValue>(&mut self, addr: usize, value: T) {
        self.write_ne(addr, value.to_le());
    }

    #[inline]
    #[track_caller]
    fn write_be<T: MemValue>(&mut self, addr: usize, value: T) {
        self.write_ne(addr, value.to_be());
    }
}

impl ByteMutSlice for [u8] {
    #[inline]
    unsafe fn write_unchecked(&mut self, addr: usize, value: u8) {
        unsafe { *self.get_unchecked_mut(addr) = value }
    }

    #[inline]
    #[track_caller]
    fn write_ne<T: MemValue>(&mut self, addr: usize, value: T) {
        check_range::<T>(self.len(), addr);
        unsafe { self.as_mut_ptr().add(addr).cast::<T>().write_unaligned(value) }
    }
}

#[derive(Clone, PartialEq, Eq)]
#[repr(C, align(8))]
pub struct Bytes<const N: usize>([u8; N]);

impl<const N: usize> Bytes<N> {
    #[inline]
    #[must_use]
    pub const fn new(bytes: [u8; N]) -> Self {
        Bytes(bytes)
    }
}

impl<const N: usize> Deref for Bytes<N> {
    type Target = [u8; N];

    #[inline]
    fn deref(&self) -> &[u8; N] {
        &self.0
    }
}

impl<const N: usize> DerefMut for Bytes<N> {
    #[inline]
    fn deref_mut(&mut self) -> &mut [u8; N] {
        &mut self.0
    }
}

impl<const N: usize> fmt::Debug for Bytes<N> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Bytes<{N}>")
    }
}

impl<const N: usize> LoadableInPlace for Bytes<N> {
    fn load_in_place<S: ReadSavestate>(&mut self, save: &mut S) -> Result<(), S::Error> {
        save.load_bytes(&mut self.0)
    }
}

impl<const N: usize> Loadable for Bytes<N> {
    fn load<S: ReadSavestate>(save: &mut S) -> Result<Self, S::Error> {
        let mut bytes = Bytes([0; N]);
        bytes.load_in_place(save)?;
        Ok(bytes)
    }
}

impl<const N: usize> Storable for Bytes<N> {
    fn store<S: WriteSavestate>(&mut self, save: &mut S) -> Result<(), S::Error> {
        save.store_bytes(&self.0);
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BoxedByteSlice(Box<[u8]>);

impl BoxedByteSlice {
    #[must_use]
    pub fn new_zeroed(len: usize) -> Self {
        BoxedByteSlice(vec![0; len].into_boxed_slice())
    }
}

impl From<Box<[u8]>> for BoxedByteSlice {
    fn from(bytes: Box<[u8]>) -> Self {
        BoxedByteSlice(bytes)
    }
}

impl Deref for BoxedByteSlice {
    type Target = [u8];

    #[inline]
    fn deref(&self) -> &[u8] {
        &self.0
    }
}

impl DerefMut for BoxedByteSlice {
    #[inline]
    fn deref_mut(&mut self) -> &mut [u8] {
        &mut self.0
    }
}

pub struct OwnedBytesCellPtr<const N: usize>(NonNull<Bytes<N>>);

unsafe impl<const N: usize> Send for OwnedBytesCellPtr<N> {}

impl<const N: usize> From<Box<Bytes<N>>> for OwnedBytesCellPtr<N> {
    fn from(bytes: Box<Bytes<N>>) -> Self {
        OwnedBytesCellPtr(unsafe { NonNull::new_unchecked(Box::into_raw(bytes)) })
    }
}

impl<const N: usize> OwnedBytesCellPtr<N> {
    #[must_use]
    pub fn new_zeroed() -> Self {
        crate::zeroed_box::<Bytes<N>>().into()
    }

    #[inline]
    #[must_use]
    #[allow(clippy::len_without_is_empty)]
    pub const fn len(&self) -> usize {
        N
    }

    #[inline]
    #[must_use]
    pub const fn as_ptr(&self) -> *const u8 {
        self.0.as_ptr().cast()
    }

    #[inline]
    #[must_use]
    pub const fn as_mut_ptr(&self) -> *mut u8 {
        self.0.as_ptr().cast()
    }

    #[inline]
    #[must_use]
    pub const fn as_bytes_ptr(&self) -> *const Bytes<N> {
        self.0.as_ptr()
    }

    #[inline]
    #[must_use]
    pub const fn as_bytes_mut_ptr(&self) -> *mut Bytes<N> {
        self.0.as_ptr()
    }

    /// # Safety
    /// Aucune ecriture ne doit avoir lieu tant que la reference existe.
    #[inline]
    #[must_use]
    pub unsafe fn as_bytes(&self) -> &Bytes<N> {
        unsafe { &*self.0.as_ptr() }
    }

    /// # Safety
    /// Aucune ecriture ne doit avoir lieu tant que la reference existe.
    #[inline]
    #[must_use]
    pub unsafe fn as_arr(&self) -> &[u8; N] {
        unsafe { &(*self.0.as_ptr()).0 }
    }

    /// # Safety
    /// Aucun autre acces ne doit avoir lieu tant que la reference existe.
    #[inline]
    #[must_use]
    #[allow(clippy::mut_from_ref)]
    pub unsafe fn as_mut_arr(&self) -> &mut [u8; N] {
        unsafe { &mut (*self.0.as_ptr()).0 }
    }

    #[inline]
    #[must_use]
    #[track_caller]
    pub fn read(&self, addr: usize) -> u8 {
        check_range::<u8>(N, addr);
        unsafe { self.read_unchecked(addr) }
    }

    /// # Safety
    /// `addr` doit etre inferieure a `N`.
    #[inline]
    #[must_use]
    pub unsafe fn read_unchecked(&self, addr: usize) -> u8 {
        unsafe { self.as_ptr().add(addr).read() }
    }

    #[track_caller]
    pub fn read_slice(&self, addr: usize, out: &mut [u8]) {
        assert!(addr <= N && out.len() <= N - addr);
        unsafe { self.as_ptr().add(addr).copy_to(out.as_mut_ptr(), out.len()) }
    }

    #[inline]
    #[track_caller]
    pub fn write(&self, addr: usize, value: u8) {
        check_range::<u8>(N, addr);
        unsafe { self.write_unchecked(addr, value) }
    }

    /// # Safety
    /// `addr` doit etre inferieure a `N`.
    #[inline]
    pub unsafe fn write_unchecked(&self, addr: usize, value: u8) {
        unsafe { self.as_mut_ptr().add(addr).write(value) }
    }

    #[inline]
    #[must_use]
    #[track_caller]
    pub fn read_le<T: MemValue>(&self, addr: usize) -> T {
        check_range::<T>(N, addr);
        unsafe { self.read_le_unchecked(addr) }
    }

    /// # Safety
    /// `addr` et la taille lue doivent rester sous `N`.
    #[inline]
    #[must_use]
    pub unsafe fn read_le_unchecked<T: MemValue>(&self, addr: usize) -> T {
        unsafe { self.as_ptr().add(addr).cast::<T>().read_unaligned() }.from_le()
    }

    /// # Safety
    /// Comme `read_le_unchecked`, avec une adresse alignee pour `T`.
    #[inline]
    #[must_use]
    pub unsafe fn read_le_aligned_unchecked<T: MemValue>(&self, addr: usize) -> T {
        unsafe { self.read_ne_aligned_unchecked::<T>(addr) }.from_le()
    }

    /// # Safety
    /// Comme `read_le_aligned_unchecked`.
    #[inline]
    #[must_use]
    pub unsafe fn read_ne_aligned_unchecked<T: MemValue>(&self, addr: usize) -> T {
        unsafe { self.as_ptr().add(addr).cast::<T>().read() }
    }

    #[inline]
    #[track_caller]
    pub fn write_le<T: MemValue>(&self, addr: usize, value: T) {
        check_range::<T>(N, addr);
        unsafe { self.write_le_unchecked(addr, value) }
    }

    /// # Safety
    /// `addr` et la taille ecrite doivent rester sous `N`.
    #[inline]
    pub unsafe fn write_le_unchecked<T: MemValue>(&self, addr: usize, value: T) {
        unsafe { self.as_mut_ptr().add(addr).cast::<T>().write_unaligned(value.to_le()) }
    }

    /// # Safety
    /// Comme `write_le_unchecked`, avec une adresse alignee pour `T`.
    #[inline]
    pub unsafe fn write_le_aligned_unchecked<T: MemValue>(&self, addr: usize, value: T) {
        unsafe { self.write_ne_aligned_unchecked(addr, value.to_le()) }
    }

    /// # Safety
    /// Comme `write_le_aligned_unchecked`.
    #[inline]
    pub unsafe fn write_ne_aligned_unchecked<T: MemValue>(&self, addr: usize, value: T) {
        unsafe { self.as_mut_ptr().add(addr).cast::<T>().write(value) }
    }
}

impl<const N: usize> Drop for OwnedBytesCellPtr<N> {
    fn drop(&mut self) {
        drop(unsafe { Box::from_raw(self.0.as_ptr()) });
    }
}

impl<const N: usize> LoadableInPlace for OwnedBytesCellPtr<N> {
    fn load_in_place<S: ReadSavestate>(&mut self, save: &mut S) -> Result<(), S::Error> {
        save.load_bytes(unsafe { self.as_mut_arr() })
    }
}

impl<const N: usize> Loadable for OwnedBytesCellPtr<N> {
    fn load<S: ReadSavestate>(save: &mut S) -> Result<Self, S::Error> {
        let mut bytes = Self::new_zeroed();
        bytes.load_in_place(save)?;
        Ok(bytes)
    }
}

impl<const N: usize> Storable for OwnedBytesCellPtr<N> {
    fn store<S: WriteSavestate>(&mut self, save: &mut S) -> Result<(), S::Error> {
        save.store_bytes(unsafe { self.as_arr() });
        Ok(())
    }
}
