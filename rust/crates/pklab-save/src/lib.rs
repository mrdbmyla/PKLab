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

pub mod bag;
pub mod bw2_coop_state;
mod bytes;
pub mod changes;
pub mod check;
pub mod convert;
pub mod copies;
pub mod ctr;
pub mod data;
pub mod dex;
pub mod diagnose;
pub mod edit;
pub mod error;
pub mod family;
pub mod file;
pub mod gen2;
pub mod gen3;
pub mod gen4;
pub mod gen5;
pub mod melonds_states;
pub mod memecrypto;
pub mod mon;
pub mod pid;
pub mod pk;
pub mod place;
pub mod repair;
pub mod report;
pub mod rom;
pub mod save;
mod tables;
pub mod text;

pub use changes::Changes;
pub use error::{Error, Kind, Result};
pub use family::Family;
pub use report::Context;
pub use save::{Body, Save, Where};
