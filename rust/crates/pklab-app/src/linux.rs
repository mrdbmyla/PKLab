use crate::app::App;
use crate::stage::{cut, grid, pieces, turned, Area, Stage, Wanted};
use gtk::gdk::{self, EventMask, ModifierType};
use gtk::gio;
use gtk::glib::{markup_escape_text, ControlFlow, Propagation, Variant};
use gtk::prelude::*;
use pklab_play::Image;
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tao::platform::unix::WindowExtUnix;
use tao::window::Window;
use wry::{WebView, WebViewExtUnix};

pub const NO_MENU: &str = "addEventListener('contextmenu', event => event.preventDefault());";
const SHIFT: u16 = 0x10;
const F1: u16 = 0x70;
const NOTICE_LASTS: i32 = 15_000;
const NOTICE_WAIT: i32 = 2_000;
const SETTLING: Duration = Duration::from_secs(1);

pub fn message(text: &str) {
    eprintln!("{text}");
    if gtk::init().is_ok() {
        dialogs::tell(None, text);
    }
}

fn notice(title: &str, body: &str) -> Variant {
    let hints: HashMap<String, Variant> = HashMap::new();
    let body = markup_escape_text(body);
    let actions: Vec<String> = vec![];
    let body = body.as_str();
    (
        "PKLab",
        0_u32,
        "pklab",
        title,
        body,
        actions,
        hints,
        NOTICE_LASTS,
    )
        .to_variant()
}

pub fn notify(title: &str, body: &str) -> bool {
    let bus = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE);
    let shown = bus.and_then(|bus| {
        bus.call_sync(
            Some("org.freedesktop.Notifications"),
            "/org/freedesktop/Notifications",
            "org.freedesktop.Notifications",
            "Notify",
            Some(&notice(title, body)),
            None,
            gio::DBusCallFlags::NONE,
            NOTICE_WAIT,
            gio::Cancellable::NONE,
        )
    });
    shown.is_ok()
}

pub mod dialogs {
    use super::{App, Window, WindowExtUnix};
    use crate::desktop::Ask;
    use gtk::prelude::*;
    use gtk::{ButtonsType, DialogFlags, FileChooserAction, MessageType, ResponseType};
    use std::path::PathBuf;

    fn ended(dialog: &gtk::MessageDialog) -> ResponseType {
        dialog.set_title("PKLab");
        let answer = dialog.run();
        dialog.hide();
        dialog.close();
        answer
    }

    pub fn tell(parent: Option<&gtk::ApplicationWindow>, text: &str) {
        ended(&gtk::MessageDialog::new(
            parent,
            DialogFlags::MODAL,
            MessageType::Info,
            ButtonsType::Ok,
            text,
        ));
    }

    pub fn say(window: &Window, text: &str) {
        tell(Some(window.gtk_window()), text);
    }

    pub fn choose(window: &Window, app: &App, text: &str) -> Option<bool> {
        let dialog = gtk::MessageDialog::new(
            Some(window.gtk_window()),
            DialogFlags::MODAL,
            MessageType::Question,
            ButtonsType::None,
            text,
        );
        dialog.add_buttons(&[
            (&app.say("Annuler"), ResponseType::Cancel),
            (&app.say("Non"), ResponseType::No),
            (&app.say("Oui"), ResponseType::Yes),
        ]);
        dialog.set_default_response(ResponseType::Yes);
        match ended(&dialog) {
            ResponseType::Yes => Some(true),
            ResponseType::No => Some(false),
            _ => None,
        }
    }

    fn pattern(ext: &str) -> String {
        if ext == "*" {
            return "*".into();
        }
        let mut glob = String::from("*.");
        for ch in ext.chars() {
            if ch.is_ascii_alphabetic() {
                glob.extend(['[', ch.to_ascii_lowercase(), ch.to_ascii_uppercase(), ']']);
            } else {
                glob.push(ch);
            }
        }
        glob
    }

    #[test]
    fn filters_accept_mixed_case_roms_and_extensionless_saves() {
        assert_eq!(pattern("nds"), "*.[nN][dD][sS]");
        assert_eq!(pattern("3DS"), "*.3[dD][sS]");
        assert_eq!(pattern("*"), "*");
    }

    fn pick(
        window: &Window,
        ask: &Ask,
        action: FileChooserAction,
        labels: [&str; 2],
    ) -> Option<PathBuf> {
        let [accept, cancel] = labels;
        let parent = Some(window.gtk_window());
        let dialog =
            gtk::FileChooserNative::new(Some("PKLab"), parent, action, Some(accept), Some(cancel));
        dialog.set_do_overwrite_confirmation(true);
        if let Some(folder) = ask.folder.as_ref().filter(|folder| folder.is_dir()) {
            dialog.set_current_folder(folder);
        }
        if let Some(name) = ask
            .name
            .as_ref()
            .filter(|_| action == FileChooserAction::Save)
        {
            dialog.set_current_name(name);
        }
        for (label, exts) in &ask.kinds {
            let filter = gtk::FileFilter::new();
            filter.set_name(Some(label));
            for ext in exts {
                filter.add_pattern(&pattern(ext));
            }
            dialog.add_filter(filter);
        }
        let answer = dialog.run();
        let chosen = dialog.filename();
        dialog.destroy();
        chosen.filter(|_| answer == ResponseType::Accept)
    }

    pub fn open(window: &Window, app: &App, ask: &Ask) -> Option<PathBuf> {
        let labels = [&*app.say("Ouvrir"), &*app.say("Annuler")];
        pick(window, ask, FileChooserAction::Open, labels)
    }

    pub fn save(window: &Window, app: &App, ask: &Ask) -> Option<PathBuf> {
        let labels = [&*app.say("Enregistrer"), &*app.say("Annuler")];
        pick(window, ask, FileChooserAction::Save, labels)
    }
}

fn code(key: gdk::keys::Key, hardware: u16) -> Option<u16> {
    use gdk::keys::constants as k;
    const XKB_DIGIT_1: u16 = 10;
    const XKB_DIGIT_0: u16 = 19;
    if (XKB_DIGIT_1..=XKB_DIGIT_0).contains(&hardware) {
        return Some(0x30 + (hardware - XKB_DIGIT_1 + 1) % 10);
    }
    let rows = [
        (k::a, k::z, 0x41),
        (k::A, k::Z, 0x41),
        (k::KP_0, k::KP_9, 0x60),
        (k::F1, k::F24, F1),
    ];
    let row = rows
        .into_iter()
        .find(|(first, last, _)| (**first..=**last).contains(&*key));
    if let Some((first, _, number)) = row {
        return Some(number + u16::try_from(*key - *first).ok()?);
    }
    Some(match key {
        k::BackSpace => 0x08,
        k::Tab | k::ISO_Left_Tab => 0x09,
        k::Return | k::KP_Enter | k::ISO_Enter => 0x0D,
        k::Shift_L | k::Shift_R => SHIFT,
        k::Control_L | k::Control_R => 0x11,
        k::Alt_L | k::Alt_R => 0x12,
        k::Pause => 0x13,
        k::Caps_Lock => 0x14,
        k::Escape => 0x1B,
        k::space => 0x20,
        k::Page_Up | k::KP_Page_Up => 0x21,
        k::Page_Down | k::KP_Page_Down => 0x22,
        k::End | k::KP_End => 0x23,
        k::Home | k::KP_Home => 0x24,
        k::Left | k::KP_Left => 0x25,
        k::Up | k::KP_Up => 0x26,
        k::Right | k::KP_Right => 0x27,
        k::Down | k::KP_Down => 0x28,
        k::Insert | k::KP_Insert => 0x2D,
        k::Delete | k::KP_Delete => 0x2E,
        k::_0 | k::parenright => 0x30,
        k::_1 | k::exclam => 0x31,
        k::_2 | k::at => 0x32,
        k::_3 | k::numbersign => 0x33,
        k::_4 | k::dollar => 0x34,
        k::_5 | k::percent => 0x35,
        k::_6 | k::asciicircum => 0x36,
        k::_7 | k::ampersand => 0x37,
        k::_8 | k::asterisk => 0x38,
        k::_9 | k::parenleft => 0x39,
        k::KP_Multiply => 0x6A,
        k::KP_Add => 0x6B,
        k::KP_Subtract => 0x6D,
        k::KP_Decimal => 0x6E,
        k::KP_Divide => 0x6F,
        k::semicolon | k::colon => 0xBA,
        k::plus | k::equal => 0xBB,
        k::comma | k::less => 0xBC,
        k::minus | k::underscore => 0xBD,
        k::period | k::greater => 0xBE,
        k::slash | k::question => 0xBF,
        k::grave | k::asciitilde => 0xC0,
        k::bracketleft | k::braceleft => 0xDB,
        k::backslash | k::bar => 0xDC,
        k::bracketright | k::braceright => 0xDD,
        k::apostrophe | k::quotedbl => 0xDE,
        _ => return None,
    })
}

fn draw(
    to: &gtk::cairo::Context,
    image: &Image,
    cell: Area,
    screens: &crate::dual::Screens,
) -> Result<(), gtk::cairo::Error> {
    let width = image.width as usize;
    for piece in pieces(
        (image.width, image.height),
        (cell.width, cell.height),
        screens,
    ) {
        let (pixels, width) = cut(&image.pixels, width, &piece, screens.integer);
        let mut bytes = vec![];
        let (wide, tall) = turned(&pixels, width, piece.rotation, &mut bytes);
        if bytes.is_empty() {
            continue;
        }
        let (columns, rows) = (wide as i32, tall as i32);
        let format = gtk::cairo::Format::Rgb24;
        let picture =
            gtk::cairo::ImageSurface::create_for_data(bytes, format, columns, rows, columns * 4)?;
        let shown = piece.shown;
        to.save()?;
        to.translate(f64::from(cell.x + shown.x), f64::from(cell.y + shown.y));
        to.scale(
            f64::from(shown.width) / f64::from(columns),
            f64::from(shown.height) / f64::from(rows),
        );
        to.set_source_surface(&picture, 0.0, 0.0)?;
        to.source().set_filter(if screens.integer {
            gtk::cairo::Filter::Nearest
        } else {
            gtk::cairo::Filter::Good
        });
        to.rectangle(0.0, 0.0, f64::from(columns), f64::from(rows));
        to.fill()?;
        to.restore()?;
    }
    Ok(())
}

fn paint(to: &gtk::cairo::Context, stage: &Stage, size: (i32, i32)) {
    to.set_source_rgb(0.0, 0.0, 0.0);
    let _ = to.paint();
    let links = stage.links();
    let Some(model) = links.first().map(|link| link.model()) else {
        return;
    };
    let (cells, screens) = grid(links.len(), model, size, stage.screens());
    for (link, cell) in links.iter().zip(cells) {
        let _ = draw(to, &link.image(), cell, &screens);
    }
}

pub fn place(window: &Window, app: &App) -> Result<gtk::Overlay, String> {
    let icon = app.paths.resource("favicon.png");
    let _ = window.gtk_window().set_icon_from_file(icon);
    let inside = window.default_vbox().ok_or("GTK")?;
    let overlay = gtk::Overlay::new();
    inside.pack_start(&overlay, true, true, 0);
    overlay.show();
    Ok(overlay)
}

type Pressed = RefCell<BTreeMap<u16, u16>>;

fn quick_state(code: u16, repeated: bool, modifiers: ModifierType) -> Option<Wanted> {
    if code != F1 || repeated || modifiers.contains(ModifierType::MOD1_MASK) {
        return None;
    }
    Some(if modifiers.contains(ModifierType::SHIFT_MASK) {
        Wanted::SaveState
    } else {
        Wanted::LoadState
    })
}

fn typed(stage: &Stage, pressed: &Pressed, event: &gdk::EventKey) -> Propagation {
    let key = event.keyval();
    let Some(code) = code(key, event.hardware_keycode()) else {
        if let Some(letter) = key.to_unicode() {
            stage.ear.letter(letter);
        }
        return Propagation::Stop;
    };
    let repeated = pressed
        .borrow_mut()
        .insert(event.hardware_keycode(), code)
        .is_some();
    if let Some(wanted) = quick_state(code, repeated, event.state()) {
        stage.wish(wanted);
    }
    if event.state().contains(ModifierType::MOD1_MASK) {
        if code != F1 {
            stage.controls.key(code, true);
        }
        return Propagation::Proceed;
    }
    stage.ear.key(code, true);
    if stage.shortcut_key(code, true) {
        return Propagation::Stop;
    }
    if code != F1 {
        stage.controls.key(code, true);
    }
    if let Some(letter) = key.to_unicode() {
        stage.ear.letter(letter);
    }
    Propagation::Stop
}

fn point(at: (f64, f64), scale: i32) -> (i32, i32) {
    let pixel = |value: f64| (value * f64::from(scale)).floor() as i32;
    (pixel(at.0), pixel(at.1))
}

fn size(own: &gtk::DrawingArea) -> (i32, i32) {
    point(
        (
            f64::from(own.allocated_width()),
            f64::from(own.allocated_height()),
        ),
        own.scale_factor(),
    )
}

fn is_active(own: &gtk::DrawingArea) -> bool {
    let window = own.toplevel().and_then(|top| top.downcast().ok());
    window.is_some_and(|window: gtk::Window| window.is_active())
}

#[derive(Default)]
struct Focus {
    chosen: Cell<bool>,
    woken: Cell<Option<Instant>>,
}

impl Focus {
    fn wake(&self) {
        self.woken.set(Some(Instant::now()));
    }

    fn taken_by_page(&self, own: &gtk::DrawingArea) -> bool {
        let settling = self
            .woken
            .get()
            .is_some_and(|woken| woken.elapsed() < SETTLING);
        settling && !is_clicked(own)
    }
}

fn is_clicked(own: &gtk::DrawingArea) -> bool {
    let pointer = own.display().default_seat().and_then(|seat| seat.pointer());
    let held = own
        .toplevel()
        .and_then(|top| top.window())
        .zip(pointer)
        .map(|(window, pointer)| window.device_position(&pointer).3);
    held.is_some_and(|held| {
        held.intersects(
            ModifierType::BUTTON1_MASK | ModifierType::BUTTON2_MASK | ModifierType::BUTTON3_MASK,
        )
    })
}

fn listen(own: &gtk::DrawingArea, stage: &Arc<Stage>, focus: &Rc<Focus>) {
    own.set_can_focus(true);
    own.add_events(
        EventMask::KEY_PRESS_MASK
            | EventMask::KEY_RELEASE_MASK
            | EventMask::BUTTON_PRESS_MASK
            | EventMask::BUTTON_RELEASE_MASK
            | EventMask::BUTTON1_MOTION_MASK
            | EventMask::FOCUS_CHANGE_MASK,
    );
    let pressed = Rc::new(Pressed::default());
    let (scene, keys) = (Arc::clone(stage), Rc::clone(&pressed));
    own.connect_key_press_event(move |_, event| typed(&scene, &keys, event));
    let (scene, keys) = (Arc::clone(stage), Rc::clone(&pressed));
    own.connect_key_release_event(move |_, event| {
        let known = keys.borrow_mut().remove(&event.hardware_keycode());
        if let Some(code) = known.or_else(|| code(event.keyval(), event.hardware_keycode())) {
            scene.ear.key(code, false);
            if code != F1 {
                scene.shortcut_key(code, false);
                scene.controls.key(code, false);
            }
        }
        Propagation::Proceed
    });
    let (scene, kept) = (Arc::clone(stage), Rc::clone(focus));
    own.connect_focus_in_event(move |_, _| {
        kept.chosen.set(true);
        scene.set_shortcut_focus(true);
        Propagation::Proceed
    });
    let (scene, kept) = (Arc::clone(stage), Rc::clone(focus));
    own.connect_focus_out_event(move |own, _| {
        scene.set_shortcut_focus(false);
        if is_active(own) {
            if kept.taken_by_page(own) {
                scene.tell();
            } else {
                kept.chosen.set(false);
            }
        }
        pressed.borrow_mut().clear();
        scene.leave();
        Propagation::Proceed
    });
    let scene = Arc::clone(stage);
    own.connect_button_press_event(move |own, event| {
        if event.button() == 1 && event.event_type() == gdk::EventType::ButtonPress {
            own.grab_focus();
            scene.press(point(event.position(), own.scale_factor()), size(own));
        }
        Propagation::Stop
    });
    let scene = Arc::clone(stage);
    own.connect_motion_notify_event(move |own, event| {
        scene.slide(point(event.position(), own.scale_factor()), size(own));
        Propagation::Stop
    });
    let scene = Arc::clone(stage);
    own.connect_button_release_event(move |_, event| {
        if event.button() == 1 {
            scene.lift();
        }
        Propagation::Stop
    });
}

fn game_rect(stage: &Stage, width: i32, height: i32, zoom: f64) -> gdk::Rectangle {
    let area = stage.layout().area(width, height, zoom);
    gdk::Rectangle::new(area.x, area.y, area.width, area.height)
}

pub struct Canvas {
    own: gtk::DrawingArea,
    page: gtk::Widget,
    stage: Arc<Stage>,
    focus: Rc<Focus>,
}

impl Canvas {
    pub fn new(place: &gtk::Overlay, page: &WebView, stage: &Arc<Stage>) -> Self {
        let own = gtk::DrawingArea::new();
        let focus = Rc::new(Focus::default());
        listen(&own, stage, &focus);
        let scene = Arc::clone(stage);
        own.connect_draw(move |own, to| {
            let unit = 1.0 / f64::from(own.scale_factor());
            to.scale(unit, unit);
            paint(to, &scene, size(own));
            Propagation::Stop
        });
        let (scene, drawn) = (Arc::clone(stage), RefCell::new(vec![]));
        own.add_tick_callback(move |own, _| {
            let links = scene.links();
            let now: Vec<_> = links.iter().map(|link| link.image().number).collect();
            if drawn.replace(now.clone()) != now {
                own.queue_draw();
            }
            ControlFlow::Continue
        });
        let scene = Arc::clone(stage);
        let web = page.webview();
        web.connect_notify_local(Some("zoom-level"), |web, _| web.queue_resize());
        place.connect_get_child_position(move |place, _| {
            let (width, height) = (place.allocated_width(), place.allocated_height());
            Some(game_rect(&scene, width, height, web.property("zoom-level")))
        });
        place.add_overlay(&own);
        Self {
            own,
            page: page.webview().upcast(),
            stage: Arc::clone(stage),
            focus,
        }
    }

    pub fn arrange(&self) {
        let layout = self.stage.layout();
        let shown = self.stage.link().is_some() && layout.shown();
        if !shown {
            if self.own.is_visible() {
                let focused = self.own.is_focus();
                self.own.hide();
                if focused {
                    self.page.grab_focus();
                }
            }
            return;
        }
        if !self.own.is_visible() {
            self.focus.chosen.set(true);
            self.focus.wake();
            self.own.show();
        }
        self.own.queue_resize();
        self.own.queue_draw();
        if self.focus.chosen.get() && !layout.blocked() && !self.own.is_focus() {
            self.own.grab_focus();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{code, notice};
    use gtk::gdk::keys::constants as k;

    #[test]
    fn alt_f1_never_loads_or_overwrites_a_quick_state() {
        use super::{quick_state, ModifierType, Wanted, F1};
        let alt = ModifierType::MOD1_MASK;
        let shift = ModifierType::SHIFT_MASK;
        assert_eq!(quick_state(F1, false, alt), None);
        assert_eq!(quick_state(F1, false, shift | alt), None);
        assert_eq!(quick_state(F1, true, shift), None);
        assert_eq!(quick_state(F1, false, shift), Some(Wanted::SaveState));
        assert_eq!(
            quick_state(F1, false, ModifierType::empty()),
            Some(Wanted::LoadState)
        );
    }

    #[test]
    fn hidpi_uses_device_pixels_for_integer_scaling_and_stylus() {
        let screens = crate::dual::Screens {
            integer: true,
            ..Default::default()
        };
        let size = super::point((900.0, 760.0), 2);
        let top = crate::stage::areas_3ds(size, &screens)[0].unwrap();
        assert_eq!((top.width, top.height), (1200, 720));
        assert_eq!(super::point((210.75, 380.0), 2), (421, 760));
        assert_eq!(super::point((210.75, 380.0), 1), (210, 380));
    }

    #[test]
    fn game_follows_webkit_zoom_in_logical_gtk_coordinates() {
        let stage = super::Stage::default();
        let rect = super::game_rect(&stage, 900, 600, 1.5);
        assert_eq!(
            (rect.x(), rect.y(), rect.width(), rect.height()),
            (480, 72, 420, 528)
        );
        let rect = super::game_rect(&stage, 900, 600, 0.5);
        assert_eq!(
            (rect.x(), rect.y(), rect.width(), rect.height()),
            (160, 24, 740, 576)
        );
    }

    #[test]
    fn azerty_digit_row_matches_the_settings_panel() {
        let keys = [
            k::ampersand,
            k::eacute,
            k::quotedbl,
            k::apostrophe,
            k::parenleft,
            k::minus,
            k::egrave,
            k::underscore,
            k::ccedilla,
            k::agrave,
        ];
        for (index, key) in keys.into_iter().enumerate() {
            assert_eq!(
                code(key, 10 + index as u16),
                Some(0x30 + (index as u16 + 1) % 10)
            );
        }
    }

    #[test]
    fn keys_have_the_numbers_the_settings_page_gives_them() {
        for (key, number) in [
            (k::x, 0x58),
            (k::X, 0x58),
            (k::Return, 0x0D),
            (k::BackSpace, 0x08),
            (k::Left, 0x25),
            (k::Down, 0x28),
            (k::F1, 0x70),
            (k::F12, 0x7B),
            (k::_7, 0x37),
            (k::ampersand, 0x37),
            (k::KP_5, 0x65),
        ] {
            assert_eq!(code(key, 0), Some(number));
        }
        assert_eq!(code(k::eacute, 0), None);
    }

    #[test]
    fn a_notice_follows_the_desktop_standard_and_hides_no_markup() {
        let notice = notice("Shiny !", "<b>Léa</b> & Bob");
        assert_eq!(notice.type_().as_str(), "(susssasa{sv}i)");
        assert_eq!(notice.child_value(3).str(), Some("Shiny !"));
        let body = notice.child_value(4);
        assert_eq!(body.str(), Some("&lt;b&gt;Léa&lt;/b&gt; &amp; Bob"));
    }
}
