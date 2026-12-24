#![cfg_attr(windows, windows_subsystem = "windows")]

use pklab_app::live::NoGame;
use pklab_app::paths::Paths;
use pklab_app::window::{self, Shell};
use pklab_app::{desktop, discord, server, App};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Notify;

fn main() -> std::process::ExitCode {
    if std::env::args().any(|arg| arg == "--update-guard") {
        return std::process::ExitCode::SUCCESS;
    }
    match run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            desktop::say(&error);
            std::process::ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), String> {
    let paths = Paths::from_environment().map_err(|error| error.to_string())?;
    let shell = Arc::new(Shell::default());
    let app = App::new(paths, Box::new(NoGame), Box::new(Arc::clone(&shell)));
    let app = Arc::new(app);
    let Ok(listener) = server::bind(app.paths.port) else {
        return Err(app.say("PKLab est déjà ouvert."));
    };
    app.crashes.install();
    let runtime = tokio::runtime::Runtime::new().map_err(|error| error.to_string())?;
    let serving = Arc::clone(&app);
    runtime.spawn(async move {
        if let Err(error) = server::serve(Arc::clone(&serving), listener).await {
            serving.log.ignored(&error);
        }
    });
    app.live.start(&app);
    app.index.start(false);
    let stop = Arc::new(Notify::new());
    let presence = app
        .paths
        .test_roms
        .is_none()
        .then(|| runtime.spawn(discord::run(Arc::clone(&stop))));
    let presence = std::cell::RefCell::new(presence);
    let handle = runtime.handle().clone();
    let shown = window::run(&app, &shell, move || {
        stop.notify_one();
        if let Some(presence) = presence.take() {
            let last = async { tokio::time::timeout(Duration::from_millis(400), presence).await };
            let _ = handle.block_on(last);
        }
    });
    drop(runtime);
    shown
}
