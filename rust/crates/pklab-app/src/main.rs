#![cfg_attr(windows, windows_subsystem = "windows")]

use pklab_app::play::Player;
use pklab_app::renew::{self, Keeper, Ready};
use pklab_app::stage::Stage;
use pklab_app::window::{self, Shell};
use pklab_app::{desktop, discord, screens, server, trades, App};
use pklab_net::client::SocialClient;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Notify;

fn main() -> std::process::ExitCode {
    #[cfg(target_os = "macos")]
    {
        use pklab_emu::ctr::graphics;
        if std::env::args().nth(1).as_deref() == Some(graphics::TRIAL) {
            match graphics::try_card() {
                Ok(()) => println!("PKLab: Vulkan starts on this graphics card"),
                Err(reason) => println!("PKLab: no Vulkan here, {reason}"),
            }
            return std::process::ExitCode::SUCCESS;
        }
        if let Ok(program) = std::env::current_exe() {
            graphics::tried_by(program);
        }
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
    let shell = Arc::new(Shell::default());
    let keeper = Keeper::new(&shell);
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(ready) = renew::prepare(&args, keeper.clone())? else {
        return Ok(());
    };
    let Ready {
        paths,
        listener,
        updater,
    } = ready;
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
    let _ = app.updates.set(updater);
    keeper.watch(&app);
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
    screens::watch(&app);
    let stop = Arc::new(Notify::new());
    let seen = app.paths.test_roms.is_none() && !silent;
    let presence = seen.then(|| runtime.spawn(discord::run(Arc::clone(&stop))));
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
