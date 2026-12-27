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

pub mod bw2;
pub mod canvas;
pub mod ctr;
pub mod dialogue;
pub mod dialogue_draw;
pub mod door;
pub mod ds;
pub mod gb;
pub mod links;
pub mod live_save;
pub mod partner;
pub mod place;
pub mod plate;
pub mod runtime;
pub mod talk;
pub mod text;
pub mod textwrap;
pub mod toast;
