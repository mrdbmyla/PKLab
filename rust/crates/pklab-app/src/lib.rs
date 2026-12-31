#![deny(unsafe_code)]
#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing
    )
)]

pub mod app;
#[cfg(any(test, target_os = "linux"))]
mod bin;
pub mod coop;
pub mod crew;
pub mod desktop;
pub mod discord;
pub mod dual;
pub mod files;
pub mod gate;
pub mod http;
pub mod hunt;
pub mod lang;
pub mod lens;
pub mod library;
#[cfg(target_os = "linux")]
mod linux;
pub mod live;
pub mod log;
#[cfg(any(test, target_os = "macos"))]
mod mac;
pub mod pads;
pub mod parley;
pub mod paths;
pub mod play;
pub mod prefs;
pub mod py;
pub mod renew;
pub mod routes;
pub mod saves;
pub mod screens;
pub mod server;
pub mod settings;
mod shortage;
pub mod social;
pub mod soul;
pub mod spectate;
pub mod stage;
pub mod states;
pub mod statics;
pub mod tools;
pub mod trades;
#[cfg(windows)]
mod win;
pub mod window;

pub use app::App;
