use crate::app::{held, App};
use crate::desktop::{Ask, Desktop};
use crate::py;
use crate::stage::{Stage, Wanted};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use tao::dpi::LogicalSize;
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoop, EventLoopBuilder, EventLoopProxy};
use tao::window::{Window, WindowBuilder};
use wry::{NewWindowResponse, WebContext, WebView, WebViewBuilder};

#[cfg(target_os = "macos")]
use crate::desktop::system::notify;
#[cfg(target_os = "linux")]
use crate::linux::dialogs;
#[cfg(target_os = "linux")]
use crate::linux::notify;

const QUIET: &str = include_str!("window.js");
const PANEL: &str = include_str!("panel.js");
#[cfg(not(windows))]
const ZOOM: &str = include_str!("zoom.js");

pub enum Wish {
    Open(Ask, Sender<Option<String>>),
    Save(Ask, Sender<Option<String>>),
    Say(String),
    Zoom(f64),
    Choose(String, Sender<Option<bool>>),
    Arrange,
    #[cfg(not(windows))]
    Attract,
    Reload,
    #[cfg(target_os = "macos")]
    AskToClose,
    #[cfg(target_os = "macos")]
    Speak,
    Close,
}

#[derive(Default)]
pub struct Shell {
    proxy: Mutex<Option<EventLoopProxy<Wish>>>,
    handle: OnceLock<isize>,
    #[cfg(windows)]
    tray: Arc<crate::win::Tray>,
}

impl Shell {
    fn ask<T>(&self, wish: impl FnOnce(Sender<Option<T>>) -> Wish) -> Option<T> {
        let (send, receive) = channel();
        let proxy = held(&self.proxy).clone()?;
        proxy.send_event(wish(send)).ok()?;
        receive.recv().ok().flatten()
    }
}

impl Shell {
    fn wish(&self, wish: Wish) {
        if let Some(proxy) = held(&self.proxy).as_ref() {
            let _ = proxy.send_event(wish);
        }
    }

    pub fn reload(&self) {
        self.wish(Wish::Reload);
    }

    pub fn close(&self) {
        self.wish(Wish::Close);
    }
}

impl Desktop for Arc<Shell> {
    fn has_window(&self) -> bool {
        self.handle.get().is_some()
    }

    fn open_file(&self, ask: Ask) -> Option<String> {
        self.ask(|to| Wish::Open(ask, to))
    }

    fn save_file(&self, ask: Ask) -> Option<String> {
        self.ask(|to| Wish::Save(ask, to))
    }

    fn warn(&self, text: &str) {
        self.wish(Wish::Say(text.into()));
    }

    #[cfg(target_os = "macos")]
    fn language_changed(&self) {
        self.wish(Wish::Speak);
    }

    fn choose(&self, text: &str) -> Option<bool> {
        self.ask(|to| Wish::Choose(text.into(), to))
    }

    #[cfg(windows)]
    fn attract(&self) {
        if let Some(own) = self.handle.get() {
            crate::win::flash(*own);
        }
    }

    #[cfg(windows)]
    fn notify(&self, title: &str, body: &str) -> bool {
        let Some(own) = self.handle.get().copied() else {
            return false;
        };
        crate::win::flash(own);
        let Some(shown) = self.tray.show(own, title, body) else {
            return false;
        };
        let tray = Arc::clone(&self.tray);
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_secs(15));
            tray.hide(own, shown);
        });
        true
    }

    #[cfg(not(windows))]
    fn attract(&self) {
        self.wish(Wish::Attract);
    }

    #[cfg(not(windows))]
    fn notify(&self, title: &str, body: &str) -> bool {
        self.attract();
        notify(title, body)
    }
}

#[cfg(any(windows, target_os = "macos"))]
mod dialogs {
    use super::{Ask, Window};
    use crate::app::App;
    use std::path::PathBuf;

    fn dialog(window: &Window, ask: &Ask) -> rfd::FileDialog {
        let mut dialog = rfd::FileDialog::new().set_parent(window);
        if let Some(folder) = ask.folder.as_ref().filter(|folder| folder.is_dir()) {
            dialog = dialog.set_directory(folder);
        }
        if let Some(name) = &ask.name {
            dialog = dialog.set_file_name(name);
        }
        for (label, exts) in &ask.kinds {
            dialog = dialog.add_filter(label, exts);
        }
        dialog
    }

    pub fn say(window: &Window, text: &str) {
        rfd::MessageDialog::new()
            .set_parent(window)
            .set_title("PKLab")
            .set_description(text)
            .show();
    }

    pub fn choose(window: &Window, app: &App, text: &str) -> Option<bool> {
        let yes = app.say("Oui");
        let no = app.say("Non");
        let answer = rfd::MessageDialog::new()
            .set_parent(window)
            .set_title("PKLab")
            .set_description(text)
            .set_buttons(rfd::MessageButtons::YesNoCancelCustom(
                yes.clone(),
                no.clone(),
                app.say("Annuler"),
            ))
            .show();
        match answer {
            rfd::MessageDialogResult::Yes => Some(true),
            rfd::MessageDialogResult::No => Some(false),
            rfd::MessageDialogResult::Custom(text) if text == yes => Some(true),
            rfd::MessageDialogResult::Custom(text) if text == no => Some(false),
            _ => None,
        }
    }

    pub fn open(window: &Window, _: &App, ask: &Ask) -> Option<PathBuf> {
        dialog(window, ask).pick_file()
    }

    pub fn save(window: &Window, _: &App, ask: &Ask) -> Option<PathBuf> {
        dialog(window, ask).save_file()
    }
}

#[cfg(target_os = "macos")]
fn leaving(window: &Window, app: &App, question: &str) -> Option<bool> {
    let answer = std::fs::read_to_string(app.paths.file("quit-answer"));
    match answer {
        Ok(answer) if app.paths.test_roms.is_some() => {
            let answer = answer.trim();
            eprintln!("PKLab: asked before leaving the game, {answer}");
            (answer != "cancel").then_some(answer == "yes")
        }
        _ => dialogs::choose(window, app, question),
    }
}

#[cfg(not(target_os = "macos"))]
use dialogs::choose as leaving;

fn may_leave(window: &Window, app: &App) -> bool {
    if !app.live.in_game() {
        return true;
    }
    let question = app.say("Sauvegarder en Save State 1 avant de quitter ?");
    match leaving(window, app, &question) {
        None => false,
        Some(false) => true,
        Some(true) => match app.live.save_state(app) {
            Ok(()) => true,
            Err(error) => {
                dialogs::say(window, &error);
                false
            }
        },
    }
}

fn zoom_scale(message: &str) -> Option<f64> {
    let scale = message.strip_prefix("pklab:zoom:")?.parse::<f64>().ok()?;
    (scale.is_finite() && (0.5..=2.0).contains(&scale)).then_some(scale)
}

fn ipc_wish(message: String) -> Wish {
    zoom_scale(&message).map_or_else(|| Wish::Say(message), Wish::Zoom)
}

fn grant(window: &Window, app: &App, wish: Wish) -> bool {
    match wish {
        Wish::Open(ask, to) => {
            let path = dialogs::open(window, app, &ask);
            let _ = to.send(path.map(|path| py::text(&path)));
        }
        Wish::Save(ask, to) => {
            let path = dialogs::save(window, app, &ask);
            let _ = to.send(path.map(|path| py::text(&path)));
        }
        Wish::Say(text) => dialogs::say(window, &text),
        Wish::Choose(text, to) => {
            let _ = to.send(dialogs::choose(window, app, &text));
        }
        #[cfg(not(windows))]
        Wish::Attract => {
            window.request_user_attention(Some(tao::window::UserAttentionType::Informational));
        }
        Wish::Zoom(_) => {}
        Wish::Arrange | Wish::Reload => {}
        #[cfg(target_os = "macos")]
        Wish::AskToClose => return may_leave(window, app),
        #[cfg(target_os = "macos")]
        Wish::Speak => {}
        Wish::Close => return true,
    }
    false
}

fn page(app: &App) -> String {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut version = DefaultHasher::new();
    match std::fs::read(app.paths.resource("pklab.html")) {
        Ok(page) => page.hash(&mut version),
        Err(_) => py::now().to_bits().hash(&mut version),
    }
    let port = app.paths.port;
    format!(
        "http://localhost:{port}/pklab.html?v={:016x}",
        version.finish()
    )
}

fn view(
    #[cfg(any(windows, target_os = "macos"))] place: &Window,
    #[cfg(target_os = "linux")] place: &gtk::Overlay,
    context: &mut WebContext,
    app: &Arc<App>,
    proxy: EventLoopProxy<Wish>,
) -> wry::Result<WebView> {
    let home = format!("http://localhost:{}/", app.paths.port);
    let outside = Arc::clone(app);
    let builder = WebViewBuilder::new_with_web_context(context)
        .with_url(page(app))
        .with_devtools(false)
        .with_hotkeys_zoom(true)
        .with_focused(true)
        .with_initialization_script_for_main_only(QUIET, true)
        .with_initialization_script_for_main_only(PANEL, true)
        .with_navigation_handler(move |url| url.starts_with(&home) || url == "about:blank")
        .with_download_started_handler(|_, _| false)
        .with_new_window_req_handler(move |url, _| {
            if url.starts_with("https://") || url.starts_with("http://") {
                outside.desktop.browse(&url);
            }
            NewWindowResponse::Deny
        })
        .with_ipc_handler(move |request| {
            let _ = proxy.send_event(ipc_wish(request.body().clone()));
        });
    #[cfg(not(windows))]
    let builder = builder.with_initialization_script_for_main_only(ZOOM, true);
    #[cfg(windows)]
    {
        use wry::WebViewBuilderExtWindows;
        builder
            .with_browser_accelerator_keys(false)
            .with_default_context_menus(false)
            .build(place)
    }
    #[cfg(target_os = "macos")]
    {
        let expected = format!("http://localhost:{}/pklab.html?", app.paths.port);
        let testing = app.paths.test_roms.is_some();
        let script = std::env::var_os("PKLAB_TEST_SCRIPT").filter(|_| testing);
        let builder = match script.and_then(|path| std::fs::read_to_string(path).ok()) {
            Some(script) => builder.with_initialization_script_for_main_only(script, true),
            None => builder,
        };
        let builder = builder.with_on_page_load_handler(move |event, url| {
            if testing
                && matches!(event, wry::PageLoadEvent::Finished)
                && url.starts_with(&expected)
            {
                eprintln!("PKLab: WKWebView finished loading pklab.html");
            }
        });
        builder.with_accept_first_mouse(true).build(place)
    }
    #[cfg(target_os = "linux")]
    {
        use wry::WebViewBuilderExtUnix;
        builder
            .with_initialization_script_for_main_only(crate::linux::NO_MENU, true)
            .build_gtk(place)
    }
}

fn frame_builder(title: String) -> WindowBuilder {
    WindowBuilder::new()
        .with_title(title)
        .with_inner_size(LogicalSize::new(1180.0, 820.0))
        .with_min_inner_size(LogicalSize::new(760.0, 560.0))
        .with_maximized(true)
}

fn frame(events: &EventLoop<Wish>, app: &App) -> Result<Window, String> {
    let title = if app.paths.test_roms.is_some() {
        format!("PKLab test {}", app.paths.port)
    } else {
        "PKLab".into()
    };
    let builder = frame_builder(title);
    #[cfg(windows)]
    let builder = {
        use tao::platform::windows::IconExtWindows;
        builder.with_window_icon(tao::window::Icon::from_resource(1, None).ok())
    };
    builder.build(events).map_err(|error| error.to_string())
}

pub fn run(
    app: &Arc<App>,
    shell: &Arc<Shell>,
    stage: &Arc<Stage>,
    ended: impl Fn() + 'static,
) -> Result<(), String> {
    let events = EventLoopBuilder::<Wish>::with_user_event().build();
    #[cfg(target_os = "macos")]
    if app.paths.test_roms.is_some() && std::env::var_os("PKLAB_RETINA_PROBE").is_some() {
        crate::mac::benchmark();
    }
    let window = frame(&events, app)?;
    #[cfg(target_os = "macos")]
    let parent_size = window.inner_size();
    #[cfg(target_os = "macos")]
    let mut menu = crate::mac::Bar::new(events.create_proxy(), |text| app.say(text))
        .map_err(|error| error.to_string())?;
    #[cfg(target_os = "macos")]
    {
        let (player, proxy) = (Arc::clone(app), events.create_proxy());
        let asks = move || player.live.in_game() && proxy.send_event(Wish::AskToClose).is_ok();
        if !crate::mac::ask_before_quitting(asks) {
            app.log
                .write("La question avant de quitter par le Dock est indisponible");
        }
    }
    #[cfg(not(windows))]
    stage.set_window_focus(window.is_focused());
    #[cfg(target_os = "linux")]
    let window_stage = Arc::clone(stage);
    #[cfg(windows)]
    let handle = tao::platform::windows::WindowExtWindows::hwnd(&window);
    #[cfg(not(windows))]
    let handle = 0;
    let folder = app.paths.file("webview_data");
    let mut context = WebContext::new(Some(folder));
    #[cfg(any(windows, target_os = "macos"))]
    let place = &window;
    #[cfg(target_os = "linux")]
    let place = &crate::linux::place(&window, app)?;
    let view =
        view(place, &mut context, app, events.create_proxy()).map_err(|error| error.to_string())?;
    let _ = shell.handle.set(handle);
    *held(&shell.proxy) = Some(events.create_proxy());
    let proxy = events.create_proxy();
    stage.on_change(Box::new(move || {
        let _ = proxy.send_event(Wish::Arrange);
    }));
    let worker = Arc::clone(app);
    let (wishes, requests) = channel::<Wanted>();
    std::thread::Builder::new()
        .name("pklab-raccourcis".into())
        .spawn(move || {
            for wanted in requests {
                let done = match wanted {
                    Wanted::SaveState => worker.live.save_state(&worker),
                    Wanted::LoadState => worker.live.load_state(&worker),
                    Wanted::SpeedUp => {
                        worker.live.adjust_speed(&worker, true);
                        Ok(())
                    }
                    Wanted::SpeedDown => {
                        worker.live.adjust_speed(&worker, false);
                        Ok(())
                    }
                };
                if let Err(error) = done {
                    worker.desktop.warn(&error);
                }
            }
        })
        .map_err(|error| error.to_string())?;
    stage.on_wish(Box::new(move |wanted| {
        let _ = wishes.send(wanted);
    }));
    #[cfg(windows)]
    let mut canvas = crate::win::Canvas::new(handle, stage)
        .map_err(|error| app.log.ignored(&error))
        .ok();
    #[cfg(target_os = "linux")]
    let canvas = crate::linux::Canvas::new(place, &view, stage);
    #[cfg(target_os = "macos")]
    let mut canvas = crate::mac::Canvas::new(
        &window,
        &events,
        stage,
        app.paths.test_roms.is_some() && std::env::var_os("PKLAB_FRAME_PROBE").is_some(),
        parent_size,
    )?;
    let app = Arc::clone(app);
    let mut shown = Some((view, context));
    events.run(move |event, _, flow| {
        *flow = ControlFlow::Wait;
        #[cfg(target_os = "macos")]
        if matches!(event, Event::LoopDestroyed) && shown.is_some() {
            if let Some(lost) = app.live.stop(&app) {
                app.log.write(&lost);
            }
            if app.paths.test_roms.is_some() {
                eprintln!("PKLab: game stopped before exit");
            }
            ended();
            return;
        }
        #[cfg(target_os = "macos")]
        if let Some((view, _)) = &shown {
            if let Err(error) = canvas.event(&event, &window, view, flow) {
                app.log.ignored(&error);
            }
        }
        #[cfg(target_os = "linux")]
        if let Event::WindowEvent {
            event: WindowEvent::Focused(focused),
            ..
        } = &event
        {
            window_stage.set_window_focus(*focused);
        }
        #[cfg(windows)]
        if let Some(canvas) = &mut canvas {
            match &event {
                Event::UserEvent(Wish::Arrange)
                | Event::WindowEvent {
                    event: WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. },
                    ..
                } => canvas.arrange(window.scale_factor()),
                Event::WindowEvent {
                    event: WindowEvent::Focused(true),
                    ..
                } => canvas.come_back(),
                _ => {}
            }
        }
        #[cfg(target_os = "linux")]
        if let Event::UserEvent(Wish::Arrange) = &event {
            canvas.arrange();
        }
        #[cfg(target_os = "macos")]
        let asking = matches!(
            &event,
            Event::UserEvent(
                Wish::AskToClose
                    | Wish::Choose(..)
                    | Wish::Say(_)
                    | Wish::Open(..)
                    | Wish::Save(..)
            ) | Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            }
        );
        #[cfg(target_os = "macos")]
        if asking {
            canvas.cover();
        }
        #[cfg(target_os = "macos")]
        if matches!(event, Event::UserEvent(Wish::Speak)) {
            menu.speak(|text| app.say(text));
        }
        let leave = match event {
            Event::UserEvent(Wish::Reload) => {
                if let Some((view, _)) = &shown {
                    if let Err(error) = view.load_url(&page(&app)) {
                        app.log.ignored(&error);
                    }
                }
                false
            }
            Event::UserEvent(Wish::Zoom(scale)) => {
                if let Some((view, _)) = &shown {
                    if let Err(error) = view.zoom(scale) {
                        app.log.ignored(&error);
                    }
                }
                false
            }
            Event::UserEvent(wish) => grant(&window, &app, wish),
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => may_leave(&window, &app),
            _ => false,
        };
        #[cfg(target_os = "macos")]
        if asking && !leave {
            if let Some((view, _)) = &shown {
                canvas.resume(&window, view);
            }
        }
        if leave {
            window.set_visible(false);
            drop(shown.take());
            if let Some(lost) = app.live.stop(&app) {
                dialogs::say(&window, &lost);
            }
            #[cfg(target_os = "macos")]
            if app.paths.test_roms.is_some() {
                eprintln!("PKLab: game stopped before exit");
            }
            ended();
            *flow = ControlFlow::Exit;
        }
    })
}

#[cfg(test)]
mod tests {
    use super::{frame_builder, ipc_wish, zoom_scale, Wish};

    #[test]
    fn window_starts_maximized_on_every_platform() {
        assert!(frame_builder("PKLab".into()).window.maximized);
    }

    #[test]
    fn zoom_requests_are_limited_to_supported_levels() {
        assert_eq!(zoom_scale("pklab:zoom:1.1"), Some(1.1));
        assert_eq!(zoom_scale("pklab:zoom:0.4"), None);
        assert_eq!(zoom_scale("pklab:zoom:2.1"), None);
        assert_eq!(zoom_scale("alert"), None);
        assert!(matches!(ipc_wish("pklab:zoom:1.5".into()), Wish::Zoom(1.5)));
        assert!(matches!(ipc_wish("not a zoom".into()), Wish::Say(_)));
    }
}
