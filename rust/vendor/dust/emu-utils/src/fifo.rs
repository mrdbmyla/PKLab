use crate::{Loadable, LoadableInPlace, ReadSavestate, Storable, WriteSavestate};
use core::mem::MaybeUninit;

pub struct Fifo<T: Copy, const CAPACITY: usize> {
    items: [MaybeUninit<T>; CAPACITY],
    head: usize,
    len: usize,
}

impl<T: Copy, const CAPACITY: usize> Fifo<T, CAPACITY> {
    #[inline]
    #[must_use]
    pub const fn new() -> Self {
        Fifo {
            items: [const { MaybeUninit::uninit() }; CAPACITY],
            head: 0,
            len: 0,
        }
    }

    #[inline]
    #[must_use]
    pub const fn len(&self) -> usize {
        self.len
    }

    #[inline]
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    #[inline]
    #[must_use]
    pub const fn is_full(&self) -> bool {
        self.len == CAPACITY
    }

    #[inline]
    pub fn clear(&mut self) {
        self.head = 0;
        self.len = 0;
    }

    #[inline]
    fn wrap(position: usize) -> usize {
        if position >= CAPACITY {
            position - CAPACITY
        } else {
            position
        }
    }

    #[inline]
    #[must_use]
    pub fn write(&mut self, value: T) -> Option<()> {
        if self.is_full() {
            return None;
        }
        unsafe { self.write_unchecked(value) };
        Some(())
    }

    /// # Safety
    /// La file ne doit pas etre pleine.
    #[inline]
    pub unsafe fn write_unchecked(&mut self, value: T) {
        debug_assert!(!self.is_full());
        let tail = Self::wrap(self.head + self.len);
        unsafe { self.items.get_unchecked_mut(tail) }.write(value);
        self.len += 1;
    }

    #[inline]
    #[must_use]
    pub fn peek(&self) -> Option<T> {
        if self.is_empty() {
            None
        } else {
            Some(unsafe { self.peek_unchecked() })
        }
    }

    /// # Safety
    /// La file ne doit pas etre vide.
    #[inline]
    #[must_use]
    pub unsafe fn peek_unchecked(&self) -> T {
        debug_assert!(!self.is_empty());
        unsafe { self.items.get_unchecked(self.head).assume_init() }
    }

    #[inline]
    pub fn read(&mut self) -> Option<T> {
        if self.is_empty() {
            None
        } else {
            Some(unsafe { self.read_unchecked() })
        }
    }

    /// # Safety
    /// La file ne doit pas etre vide.
    #[inline]
    pub unsafe fn read_unchecked(&mut self) -> T {
        let value = unsafe { self.peek_unchecked() };
        self.head = Self::wrap(self.head + 1);
        self.len -= 1;
        value
    }
}

impl<T: Copy, const CAPACITY: usize> Default for Fifo<T, CAPACITY> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T: Copy, const CAPACITY: usize> Clone for Fifo<T, CAPACITY> {
    fn clone(&self) -> Self {
        Fifo {
            items: self.items,
            head: self.head,
            len: self.len,
        }
    }
}

impl<T: Copy + Loadable, const CAPACITY: usize> LoadableInPlace for Fifo<T, CAPACITY> {
    fn load_in_place<S: ReadSavestate>(&mut self, save: &mut S) -> Result<(), S::Error> {
        self.clear();
        for _ in 0..save.load_raw::<u32>()? {
            let value = T::load(save)?;
            self.write(value).ok_or_else(S::invalid_enum)?;
        }
        Ok(())
    }
}

impl<T: Copy + Loadable, const CAPACITY: usize> Loadable for Fifo<T, CAPACITY> {
    fn load<S: ReadSavestate>(save: &mut S) -> Result<Self, S::Error> {
        let mut fifo = Self::new();
        fifo.load_in_place(save)?;
        Ok(fifo)
    }
}

impl<T: Copy + Storable, const CAPACITY: usize> Storable for Fifo<T, CAPACITY> {
    fn store<S: WriteSavestate>(&mut self, save: &mut S) -> Result<(), S::Error> {
        save.store_raw(self.len as u32);
        let mut pending = self.clone();
        while let Some(mut value) = pending.read() {
            value.store(save)?;
        }
        Ok(())
    }
}
