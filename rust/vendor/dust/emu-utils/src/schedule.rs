use crate::{Loadable, LoadableInPlace, ReadSavestate, Storable, WriteSavestate};

pub type RawTimestamp = u64;
pub type SignedTimestamp = i64;

pub trait Timestamp: Copy + Ord {
    const MAX: Self;
}

#[derive(Clone)]
pub struct Schedule<T, E, I, const SLOTS: usize> {
    next_time: T,
    next_slot: usize,
    times: [T; SLOTS],
    events: [E; SLOTS],
    index: core::marker::PhantomData<fn(I)>,
}

impl<T: Timestamp, E: Copy + Default, I: Into<usize>, const SLOTS: usize> Schedule<T, E, I, SLOTS> {
    #[must_use]
    pub fn new() -> Self {
        Schedule {
            next_time: T::MAX,
            next_slot: 0,
            times: [T::MAX; SLOTS],
            events: [E::default(); SLOTS],
            index: core::marker::PhantomData,
        }
    }

    #[inline]
    fn find_next(&mut self) {
        let (mut time, mut slot) = (self.times[0], 0);
        for i in 1..SLOTS {
            if self.times[i] < time {
                time = self.times[i];
                slot = i;
            }
        }
        self.next_time = time;
        self.next_slot = slot;
    }

    #[inline]
    pub fn set_event(&mut self, slot: I, event: E) {
        self.events[slot.into()] = event;
    }

    #[inline]
    #[must_use]
    pub fn is_scheduled(&self, slot: I) -> bool {
        self.times[slot.into()] != T::MAX
    }

    #[inline]
    #[must_use]
    pub fn next_event_time(&self) -> T {
        self.next_time
    }

    #[inline]
    pub fn schedule(&mut self, slot: I, time: T) {
        let slot = slot.into();
        self.times[slot] = time;
        if (time, slot) < (self.next_time, self.next_slot) {
            self.next_time = time;
            self.next_slot = slot;
        } else if slot == self.next_slot {
            self.find_next();
        }
    }

    #[inline]
    pub fn cancel(&mut self, slot: I) {
        let slot = slot.into();
        self.times[slot] = T::MAX;
        if slot == self.next_slot {
            self.find_next();
        }
    }

    #[inline]
    pub fn pop_pending_event(&mut self, cur_time: T) -> Option<(E, T)> {
        if self.next_time > cur_time || self.next_time == T::MAX {
            return None;
        }
        let (time, slot) = (self.next_time, self.next_slot);
        self.times[slot] = T::MAX;
        self.find_next();
        Some((self.events[slot], time))
    }
}

impl<T: Timestamp, E: Copy + Default, I: Into<usize>, const SLOTS: usize> Default
    for Schedule<T, E, I, SLOTS>
{
    fn default() -> Self {
        Self::new()
    }
}

impl<
        T: Timestamp + LoadableInPlace,
        E: Copy + Default + LoadableInPlace,
        I: Into<usize>,
        const SLOTS: usize,
    > LoadableInPlace for Schedule<T, E, I, SLOTS>
{
    fn load_in_place<S: ReadSavestate>(&mut self, save: &mut S) -> Result<(), S::Error> {
        self.times.load_in_place(save)?;
        self.events.load_in_place(save)?;
        self.find_next();
        Ok(())
    }
}

impl<
        T: Timestamp + LoadableInPlace,
        E: Copy + Default + LoadableInPlace,
        I: Into<usize>,
        const SLOTS: usize,
    > Loadable for Schedule<T, E, I, SLOTS>
{
    fn load<S: ReadSavestate>(save: &mut S) -> Result<Self, S::Error> {
        let mut schedule = Self::new();
        schedule.load_in_place(save)?;
        Ok(schedule)
    }
}

impl<T: Storable, E: Storable, I, const SLOTS: usize> Storable for Schedule<T, E, I, SLOTS> {
    fn store<S: WriteSavestate>(&mut self, save: &mut S) -> Result<(), S::Error> {
        self.times.store(save)?;
        self.events.store(save)
    }
}

#[macro_export]
macro_rules! def_timestamp {
    ($(#[$attr:meta])* $vis:vis struct $name:ident) => {
        $(#[$attr])*
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
        #[repr(transparent)]
        $vis struct $name(pub $crate::schedule::RawTimestamp);

        impl $crate::schedule::Timestamp for $name {
            const MAX: Self = Self($crate::schedule::RawTimestamp::MAX);
        }

        impl ::core::ops::Add for $name {
            type Output = Self;

            #[inline]
            fn add(self, other: Self) -> Self {
                Self(self.0 + other.0)
            }
        }

        impl ::core::ops::AddAssign for $name {
            #[inline]
            fn add_assign(&mut self, other: Self) {
                self.0 += other.0;
            }
        }

        impl ::core::ops::Sub for $name {
            type Output = Self;

            #[inline]
            fn sub(self, other: Self) -> Self {
                Self(self.0 - other.0)
            }
        }

        impl ::core::ops::SubAssign for $name {
            #[inline]
            fn sub_assign(&mut self, other: Self) {
                self.0 -= other.0;
            }
        }
    };
}

#[macro_export]
macro_rules! def_event_slot_index {
    ($bounded:ident, $slots:ident, $vis:vis struct $name:ident($int:ident)) => {
        mod $bounded {
            $crate::bounded_int_lit!(
                pub struct $name($int), max (super::$slots::LEN - 1) as $int
            );
            $crate::bounded_int_savestate!($name($int));

            impl ::core::convert::From<$name> for usize {
                #[inline]
                fn from(value: $name) -> usize {
                    value.get() as usize
                }
            }
        }
        $vis use $bounded::$name;
    };
}

#[macro_export]
macro_rules! def_event_slots {
    ($vis:vis mod $module:ident, $index:ident, $($slots:tt)*) => {
        $vis mod $module {
            #[allow(unused_imports)]
            use super::$index;
            $crate::def_event_slots!(@slots $index, (0), $($slots)*);
        }
    };
    (@slots $index:ident, ($next:expr), ) => {
        pub const LEN: usize = $next;
    };
    (
        @slots $index:ident, ($next:expr),
        #[cfg($($cfg:tt)*)] $slot:ident, $($rest:tt)*
    ) => {
        #[cfg($($cfg)*)]
        pub const $slot: $index = $index::new(($next) as _);
        $crate::def_event_slots!(@slots $index, ($next + cfg!($($cfg)*) as usize), $($rest)*);
    };
    (
        @slots $index:ident, ($next:expr),
        $start:ident..$end:ident $count:literal, $($rest:tt)*
    ) => {
        pub const $start: $index = $index::new(($next) as _);
        #[allow(dead_code)]
        pub const $end: $index = $index::new(($next + $count - 1) as _);
        $crate::def_event_slots!(@slots $index, ($next + $count), $($rest)*);
    };
    (@slots $index:ident, ($next:expr), $slot:ident, $($rest:tt)*) => {
        pub const $slot: $index = $index::new(($next) as _);
        $crate::def_event_slots!(@slots $index, ($next + 1), $($rest)*);
    };
}
