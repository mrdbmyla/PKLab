use crate::app::{held, App};
use crate::desktop::{Ask, Desktop};
use crate::py;
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use tao::dpi::LogicalSize;
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoop, EventLoopBuilder, EventLoopProxy};
use tao::window::{Window, WindowBuilder};
use wry::{NewWindowResponse, WebContext, WebView, WebViewBuilder};

const QUIET: &str = include_str!("window.js");

pub enum Wish {
    Open(Ask, Sender<Option<String>>),
    Save(Ask, Sender<Option<String>>),
    Say(String),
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
    fn ask(&self, wish: impl FnOnce(Sender<Option<String>>) -> Wish) -> Option<String> {
        let (send, receive) = channel();
        let proxy = held(&self.proxy).clone()?;
        proxy.send_event(wish(send)).ok()?;
        receive.recv().ok().flatten()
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
    fn notify(&self, _title: &str, _body: &str) -> bool {
        false
    }
}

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

fn grant(window: &Window, wish: Wish) -> bool {
    match wish {
        Wish::Open(ask, to) => {
            let path = dialog(window, &ask).pick_file();
            let _ = to.send(path.map(|path| py::text(&path)));
        }
        Wish::Save(ask, to) => {
            let path = dialog(window, &ask).save_file();
            let _ = to.send(path.map(|path| py::text(&path)));
        }
        Wish::Say(text) => {
            rfd::MessageDialog::new()
                .set_parent(window)
                .set_title("PKLab")
                .set_description(text)
                .show();
        }
        Wish::Close => return true,
    }
    false
}

fn page(app: &App) -> String {
    let info = std::fs::metadata(app.paths.resource("pklab.html"));
    let version = info
        .and_then(|info| py::modified(&info))
        .unwrap_or_else(|_| py::now());
    let port = app.paths.port;
    format!("http://localhost:{port}/pklab.html?v={}", version as i64)
}

fn view(
    window: &Window,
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
        .with_navigation_handler(move |url| url.starts_with(&home) || url == "about:blank")
        .with_download_started_handler(|_, _| false)
        .with_new_window_req_handler(move |url, _| {
            if url.starts_with("https://") || url.starts_with("http://") {
                outside.desktop.browse(&url);
            }
            NewWindowResponse::Deny
        })
        .with_ipc_handler(move |request| {
            let _ = proxy.send_event(Wish::Say(request.body().clone()));
        });
    #[cfg(windows)]
    {
        use wry::WebViewBuilderExtWindows;
        builder
            .with_browser_accelerator_keys(false)
            .with_default_context_menus(false)
            .build(window)
    }
    #[cfg(not(windows))]
    {
        use tao::platform::unix::WindowExtUnix;
        use wry::WebViewBuilderExtUnix;
        match window.default_vbox() {
            Some(place) => builder.build_gtk(place),
            None => builder.build(window),
        }
    }
}

fn frame(events: &EventLoop<Wish>, app: &App) -> Result<Window, String> {
    let title = if app.paths.test_roms.is_some() {
        "PKLab test 8732"
    } else {
        "PKLab"
    };
    let builder = WindowBuilder::new()
        .with_title(title)
        .with_inner_size(LogicalSize::new(1180.0, 820.0))
        .with_min_inner_size(LogicalSize::new(760.0, 560.0))
        .with_maximized(cfg!(windows));
    #[cfg(windows)]
    let builder = {
        use tao::platform::windows::IconExtWindows;
        builder.with_window_icon(tao::window::Icon::from_resource(1, None).ok())
    };
    builder.build(events).map_err(|error| error.to_string())
}

pub fn run(app: &Arc<App>, shell: &Arc<Shell>, ended: impl Fn() + 'static) -> Result<(), String> {
    let events = EventLoopBuilder::<Wish>::with_user_event().build();
    let window = frame(&events, app)?;
    #[cfg(windows)]
    let handle = tao::platform::windows::WindowExtWindows::hwnd(&window);
    #[cfg(not(windows))]
    let handle = 0;
    let folder = app.paths.file("webview_data");
    let mut context = WebContext::new(Some(folder));
    let view = view(&window, &mut context, app, events.create_proxy())
        .map_err(|error| error.to_string())?;
    let _ = shell.handle.set(handle);
    *held(&shell.proxy) = Some(events.create_proxy());
    let app = Arc::clone(app);
    let mut shown = Some((view, context));
    events.run(move |event, _, flow| {
        *flow = ControlFlow::Wait;
        let leave = match event {
            Event::UserEvent(wish) => grant(&window, wish),
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => app.live.may_close(&app),
            _ => false,
        };
        if leave {
            window.set_visible(false);
            drop(shown.take());
            app.live.stop();
            ended();
            *flow = ControlFlow::Exit;
        }
    })
}
