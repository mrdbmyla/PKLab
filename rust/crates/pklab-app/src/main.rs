#![cfg_attr(windows, windows_subsystem = "windows")]

use pklab_app::paths::Paths;
use pklab_app::play::Player;
use pklab_app::stage::Stage;
use pklab_app::window::{self, Shell};
use pklab_app::{desktop, discord, server, trades, App};
use pklab_net::client::SocialClient;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Notify;

const PORT_WAIT: Duration = Duration::from_secs(15);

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
    let stage = Arc::new(Stage::default());
    let silent = std::env::var_os("PKLAB_SILENT").is_some_and(|value| !value.is_empty());
    let player = Player::new(Arc::clone(&stage), silent);
    let social = SocialClient::new(&paths.res);
    let app = App::new(
        paths,
        Box::new(player),
        Box::new(Arc::clone(&shell)),
        social,
    );
    let app = Arc::new(app);
    let Some(listener) = server::claim(app.paths.port, PORT_WAIT) else {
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
    trades::watch(&app);
    let stop = Arc::new(Notify::new());
    let presence = app
        .paths
        .test_roms
        .is_none()
        .then(|| runtime.spawn(discord::run(Arc::clone(&stop))));
    let presence = std::cell::RefCell::new(presence);
    let handle = runtime.handle().clone();
    let shown = window::run(&app, &shell, &stage, move || {
        stop.notify_one();
        if let Some(presence) = presence.take() {
            let last = async { tokio::time::timeout(Duration::from_millis(400), presence).await };
            let _ = handle.block_on(last);
        }
    });
    drop(runtime);
    shown
}
