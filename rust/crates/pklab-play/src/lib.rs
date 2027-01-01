#![forbid(unsafe_code)]
#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing
    )
)]

pub mod cartridge;
pub mod controls;
pub mod game;
pub mod guest;
pub mod host;
pub mod hunt;
pub mod keymap;
pub mod live;
mod luck;
mod pace;
pub mod sound;

pub use cartridge::{Cartridge, Core, Model};
pub use controls::{Controls, Keys};
pub use game::{Edit, Event, Game, Image, Link, Scene, Speed, Stats};
pub use guest::{Guest, Sight};
pub use host::Station;
pub use hunt::Hunt;
pub use keymap::{Button, Keymap};
pub use live::{Cheat, Live, Setup};
pub use pklab_emu::ctr::graphics;
pub use sound::{Speakers, Track};

use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

fn locked<T: ?Sized>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn unix_now() -> f64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.map_or(0.0, |time| time.as_secs_f64())
}
