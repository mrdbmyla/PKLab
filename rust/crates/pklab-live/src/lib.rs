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

pub mod budget;
mod bytes;
mod capture;
pub mod console;
pub mod ctr;
pub mod engine;
mod faint;
pub mod gen2;
pub mod gen3;
pub mod held;
pub mod json;
pub mod live;
pub mod maps;
pub mod minimap;
pub mod mon;
pub mod nds;
pub mod order;
pub mod paths;
#[cfg(test)]
mod pc_tests;
pub mod preview;
pub mod request;
mod tables;
pub mod tracker;
