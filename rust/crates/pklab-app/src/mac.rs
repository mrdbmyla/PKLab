use crate::stage::Area;
use tao::keyboard::KeyCode;

#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
mod cocoa;

fn binding(physical: KeyCode, logical: tao::keyboard::Key<'_>) -> Option<u16> {
    if let tao::keyboard::Key::Character(letter) = logical {
        if let [ch] = letter.as_bytes() {
            if ch.is_ascii_alphabetic() {
                return Some(u16::from(ch.to_ascii_uppercase()));
            }
        }
    }
    code(physical)
}

fn typed<'a>(committed: Option<&'a str>, key: Option<&'a str>) -> &'a str {
    committed.or(key).unwrap_or_default()
}

#[derive(Default)]
struct PanelFocus {
    blocked: bool,
    restore: bool,
}

impl PanelFocus {
    fn update(&mut self, blocked: bool, focused: bool) -> bool {
        if blocked && !self.blocked {
            self.restore = focused;
        }
        self.blocked = blocked;
        !blocked && std::mem::take(&mut self.restore)
    }
}

fn asks_to_leave(id: &str) -> bool {
    matches!(id, "close" | "quit")
}

fn changed_picture(previous: &mut Vec<u32>, frame: &[u32]) -> bool {
    if !frame.windows(2).any(|p| p.first() != p.last()) {
        return false;
    }
    if previous.len() != frame.len() {
        previous.clear();
        previous.extend_from_slice(frame);
        return false;
    }
    previous.as_slice() != frame
}

#[cfg(any(test, target_os = "macos"))]
const MENU: [&str; 11] = [
    "Masquer PKLab",
    "Quitter PKLab",
    "Fichier",
    "Fermer",
    "Édition",
    "Annuler la saisie",
    "Rétablir",
    "Couper",
    "Copier",
    "Coller",
    "Tout sélectionner",
];

#[cfg(target_os = "macos")]
pub struct Bar {
    _menu: muda::Menu,
    labels: [Box<dyn Fn(&str)>; 11],
    spoken: [String; 11],
}

#[cfg(target_os = "macos")]
impl Bar {
    pub fn new(
        proxy: tao::event_loop::EventLoopProxy<crate::window::Wish>,
        say: impl Fn(&str) -> String,
    ) -> muda::Result<Self> {
        use muda::accelerator::{Accelerator, Code, CMD_OR_CTRL};
        use muda::{Menu, MenuEvent, MenuItem, PredefinedMenuItem as Item, Submenu};
        let action = |id: &str, key| {
            MenuItem::with_id(id, id, true, Some(Accelerator::new(CMD_OR_CTRL, key)))
        };
        let (hide, quit) = (Item::hide(None), action("quit", Code::KeyQ));
        let app = Submenu::with_items("PKLab", true, &[&hide, &Item::separator(), &quit])?;
        let close = action("close", Code::KeyW);
        let file = Submenu::with_items("Fichier", true, &[&close])?;
        let (undo, redo) = (Item::undo(None), Item::redo(None));
        let (cut, copy) = (Item::cut(None), Item::copy(None));
        let (paste, all) = (Item::paste(None), Item::select_all(None));
        let line = Item::separator();
        let edit = Submenu::with_items(
            "Édition",
            true,
            &[&undo, &redo, &line, &cut, &copy, &paste, &all],
        )?;
        let menu = Menu::with_items(&[&app, &file, &edit])?;
        MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |event| {
            if asks_to_leave(event.id.as_ref()) {
                let _ = proxy.send_event(crate::window::Wish::AskToClose);
            }
        })));
        menu.init_for_nsapp();
        let mut bar = Self {
            _menu: menu,
            labels: [
                Box::new(move |text| hide.set_text(text)),
                Box::new(move |text| quit.set_text(text)),
                Box::new(move |text| file.set_text(text)),
                Box::new(move |text| close.set_text(text)),
                Box::new(move |text| edit.set_text(text)),
                Box::new(move |text| undo.set_text(text)),
                Box::new(move |text| redo.set_text(text)),
                Box::new(move |text| cut.set_text(text)),
                Box::new(move |text| copy.set_text(text)),
                Box::new(move |text| paste.set_text(text)),
                Box::new(move |text| all.set_text(text)),
            ],
            spoken: Default::default(),
        };
        bar.speak(say);
        Ok(bar)
    }

    pub fn speak(&mut self, say: impl Fn(&str) -> String) {
        let words = MENU.map(say);
        if self.spoken != words {
            for (label, word) in self.labels.iter().zip(&words) {
                label(word);
            }
            self.spoken = words;
        }
    }
}

#[cfg(target_os = "macos")]
pub fn ask_before_quitting(asks: impl Fn() -> bool + Send + Sync + 'static) -> bool {
    cocoa::ask_before_quitting(Box::new(asks))
}

fn code(key: KeyCode) -> Option<u16> {
    use KeyCode::*;
    let rows: &[(u16, &[KeyCode])] = &[
        (
            0x30,
            &[
                Digit0, Digit1, Digit2, Digit3, Digit4, Digit5, Digit6, Digit7, Digit8, Digit9,
            ],
        ),
        (
            0x41,
            &[
                KeyA, KeyB, KeyC, KeyD, KeyE, KeyF, KeyG, KeyH, KeyI, KeyJ, KeyK, KeyL, KeyM, KeyN,
                KeyO, KeyP, KeyQ, KeyR, KeyS, KeyT, KeyU, KeyV, KeyW, KeyX, KeyY, KeyZ,
            ],
        ),
        (
            0x60,
            &[
                Numpad0, Numpad1, Numpad2, Numpad3, Numpad4, Numpad5, Numpad6, Numpad7, Numpad8,
                Numpad9,
            ],
        ),
        (
            0x70,
            &[
                F1, F2, F3, F4, F5, F6, F7, F8, F9, F10, F11, F12, F13, F14, F15, F16, F17, F18,
                F19, F20, F21, F22, F23, F24,
            ],
        ),
    ];
    for (first, row) in rows {
        if let Some(i) = row.iter().position(|k| *k == key) {
            return Some(first + i as u16);
        }
    }
    Some(match key {
        Backspace => 8,
        Tab => 9,
        Enter | NumpadEnter => 13,
        ShiftLeft | ShiftRight => 16,
        ControlLeft | ControlRight => 17,
        AltLeft | AltRight => 18,
        Pause => 19,
        CapsLock => 20,
        Escape => 27,
        Space => 32,
        PageUp => 33,
        PageDown => 34,
        End => 35,
        Home => 36,
        ArrowLeft => 37,
        ArrowUp => 38,
        ArrowRight => 39,
        ArrowDown => 40,
        Insert => 45,
        Delete => 46,
        NumpadMultiply => 106,
        NumpadAdd => 107,
        NumpadSubtract => 109,
        NumpadDecimal => 110,
        NumpadDivide => 111,
        Semicolon => 186,
        Equal | Plus => 187,
        Comma => 188,
        Minus => 189,
        Period => 190,
        Slash => 191,
        Backquote => 192,
        BracketLeft => 219,
        Backslash => 220,
        BracketRight => 221,
        Quote => 222,
        _ => return None,
    })
}

fn blit(out: &mut [u32], stride: usize, area: Area, bytes: &[u8], width: usize) {
    if width == 0 || stride == 0 || area.width <= 0 || area.height <= 0 {
        return;
    }
    let height = bytes.len() / 4 / width;
    let left = area.x.max(0) as usize;
    let right = area.x.saturating_add(area.width).clamp(0, stride as i32) as usize;
    let top = area.y.max(0) as usize;
    let bottom = area.y.saturating_add(area.height).max(0) as usize;
    if height == 0 || left >= right {
        return;
    }
    let columns: Vec<_> = (left..right)
        .map(|x| (x as i64 - i64::from(area.x)) as usize * width / area.width as usize * 4)
        .collect();
    let mut previous = None;
    for y in top..bottom.min(out.len() / stride) {
        let sy = (y as i64 - i64::from(area.y)) as usize * height / area.height as usize;
        let start = y * stride + left;
        let end = y * stride + right;
        if previous == Some(sy) {
            out.copy_within(start - stride..end - stride, start);
            continue;
        }
        previous = Some(sy);
        let row = &bytes[sy * width * 4..];
        for (pixel, &x) in out[start..end].iter_mut().zip(&columns) {
            *pixel = u32::from_le_bytes([row[x], row[x + 1], row[x + 2], 0]);
        }
    }
}

#[cfg(target_os = "macos")]
pub use canvas::Canvas;

#[cfg(target_os = "macos")]
pub fn benchmark() {
    use std::hint::black_box;
    use std::time::Instant;
    const WIDE: usize = 3024;
    const TALL: usize = 1964;
    let area = Area {
        x: 0,
        y: 0,
        width: WIDE as i32,
        height: TALL as i32,
    };
    let screen = crate::stage::Piece {
        rows: 480,
        shown: crate::stage::fit((400, 480), area.width, area.height),
        ..Default::default()
    };
    let image = vec![127; 400 * 240 * 4];
    let pixels = vec![127; 400 * 480];
    let mut kept = vec![0; WIDE * TALL];
    let mut bytes = vec![];
    let mut times = [const { vec![] }; 5];
    for _ in 0..61 {
        let mut mark = Instant::now();
        let mut lap = |stage: usize| {
            times[stage].push(mark.elapsed().as_micros());
            mark = Instant::now();
        };
        blit(&mut kept, WIDE, area, black_box(&image), 400);
        lap(0);
        let mut fresh = vec![0; WIDE * TALL];
        blit(&mut fresh, WIDE, area, black_box(&image), 400);
        lap(1);
        black_box(&mut fresh).fill(0);
        lap(2);
        let (cut, width) = crate::stage::cut(black_box(&pixels), 400, &screen, false);
        let (wide, _) = crate::stage::turned(&cut, width, 0, &mut bytes);
        lap(3);
        blit(&mut fresh, WIDE, screen.shown, &bytes, wide);
        lap(4);
        black_box((&kept, &fresh));
    }
    let names = [
        "same buffer",
        "new buffer",
        "clear",
        "3DS prepare",
        "3DS blit",
    ];
    for (name, mut times) in names.into_iter().zip(times) {
        let first = times[0];
        times.sort_unstable();
        eprintln!(
            "PKLab: Retina {WIDE}x{TALL} {name} first={first}us median={}us p95={}us max={}us n=61",
            times[30], times[57], times[60]
        );
    }
}

#[cfg(target_os = "macos")]
mod canvas {
    use super::{binding, blit, cocoa, typed, PanelFocus};
    use crate::stage::{cut, grid, pieces, turned, Stage, Wanted};
    use crate::window::Wish;
    use softbuffer::{Context, Surface};
    use std::num::NonZeroU32;
    use std::rc::Rc;
    use std::sync::Arc;
    use std::time::{Duration, Instant};
    use tao::dpi::{LogicalPosition, LogicalSize, PhysicalSize};
    use tao::event::{ElementState, Event, MouseButton, WindowEvent};
    use tao::event_loop::{ControlFlow, EventLoop};
    use tao::keyboard::ModifiersState;
    use tao::platform::macos::{WindowBuilderExtMacOS, WindowExtMacOS};
    use tao::window::{Window, WindowBuilder};

    pub struct Canvas {
        surface: Surface<Rc<Window>, Rc<Window>>,
        window: Rc<Window>,
        stage: Arc<Stage>,
        cursor: (i32, i32),
        modifiers: ModifiersState,
        visible: bool,
        next: Instant,
        drawn: Vec<u64>,
        probe: Option<Vec<u32>>,
        parent_size: PhysicalSize<u32>,
        panel: PanelFocus,
        committed: String,
        activity: Option<cocoa::Activity>,
        geometry: Option<(usize, Instant, PhysicalSize<u32>)>,
        minimized: bool,
        testing: bool,
    }

    impl Canvas {
        pub fn new(
            parent: &Window,
            events: &EventLoop<Wish>,
            stage: &Arc<Stage>,
            probe: bool,
            parent_size: PhysicalSize<u32>,
        ) -> Result<Self, String> {
            let window = Rc::new(
                WindowBuilder::new()
                    .with_parent_window(parent.ns_window())
                    .with_decorations(false)
                    .with_visible(false)
                    .with_resizable(false)
                    .with_title("PKLab")
                    .build(events)
                    .map_err(|e| e.to_string())?,
            );
            window.set_visible(false);
            let context = Context::new(window.clone()).map_err(|e| e.to_string())?;
            let surface = Surface::new(&context, window.clone()).map_err(|e| e.to_string())?;
            Ok(Self {
                surface,
                window,
                stage: stage.clone(),
                cursor: (0, 0),
                modifiers: ModifiersState::empty(),
                visible: false,
                next: Instant::now(),
                drawn: Vec::new(),
                probe: probe.then(Vec::new),
                parent_size,
                panel: PanelFocus::default(),
                committed: String::new(),
                activity: None,
                geometry: None,
                minimized: false,
                testing: probe,
            })
        }

        fn release(&mut self) {
            self.committed.clear();
            self.modifiers = ModifiersState::empty();
            self.stage.set_shortcut_focus(false);
            self.stage.leave();
        }

        fn arrange(&mut self, parent: &Window, view: &wry::WebView) {
            let layout = self.stage.layout();
            let playing = self.stage.link().is_some();
            if self.probe.is_some() {
                eprintln!(
                    "PKLab: probe playing={playing} shown={} parent={:?}",
                    layout.shown(),
                    self.parent_size
                );
            }
            if playing {
                self.activity.get_or_insert_with(cocoa::Activity::start);
            } else {
                self.activity = None;
            }
            if !layout.shown() || !playing || matches!(self.geometry, Some((2, ..))) {
                if self.visible {
                    let focused = self.window.is_focused();
                    self.release();
                    self.window.set_visible(false);
                    self.visible = false;
                    if focused {
                        parent.set_focus();
                        let _ = view.focus();
                    }
                    self.report(parent);
                }
                return;
            }
            let Ok(origin) = parent.inner_position() else {
                return;
            };
            let size = self.parent_size;
            let scale = parent.scale_factor();
            let area = layout.area(size.width as i32, size.height as i32, scale);
            self.window.set_inner_size(LogicalSize::new(
                f64::from(area.width) / scale,
                f64::from(area.height) / scale,
            ));
            self.window.set_outer_position(LogicalPosition::new(
                f64::from(origin.x + area.x) / scale,
                f64::from(origin.y + area.y) / scale,
            ));
            if !self.visible {
                cocoa::attach(parent, &self.window);
                self.window.set_visible(true);
                self.visible = true;
                self.report(parent);
            }
            if self
                .panel
                .update(layout.blocked(), self.window.is_focused())
                && parent.is_focused()
            {
                self.window.set_focus();
            }
            if layout.blocked() && self.window.is_focused() {
                parent.set_focus();
                let _ = view.focus();
            }
            self.drawn.clear();
        }

        fn paint(&mut self) -> Result<(), softbuffer::SoftBufferError> {
            let size = self.window.inner_size();
            let (Some(w), Some(h)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height))
            else {
                return Ok(());
            };
            let links = self.stage.links();
            let Some(first) = links.first() else {
                return Ok(());
            };
            let images: Vec<_> = links.iter().map(|link| link.image()).collect();
            let numbers: Vec<_> = images.iter().map(|image| image.number).collect();
            if self.drawn == numbers {
                return Ok(());
            }
            let (cells, screens) = grid(
                links.len(),
                first.model(),
                (size.width as i32, size.height as i32),
                self.stage.screens(),
            );
            self.surface.resize(w, h)?;
            let mut buffer = self.surface.buffer_mut()?;
            buffer.fill(0);
            let mut bytes = vec![];
            for (image, cell) in images.iter().zip(cells) {
                for piece in pieces(
                    (image.width, image.height),
                    (cell.width, cell.height),
                    &screens,
                ) {
                    let (pixels, width) =
                        cut(&image.pixels, image.width as usize, &piece, screens.integer);
                    let (wide, _) = turned(&pixels, width, piece.rotation, &mut bytes);
                    let mut area = piece.shown;
                    area.x += cell.x;
                    area.y += cell.y;
                    blit(&mut buffer, size.width as usize, area, &bytes, wide);
                }
            }
            if let Some(last) = &self.probe {
                eprintln!(
                    "PKLab: probe frame={numbers:?} size={size:?} previous={} nonuniform={}",
                    last.len(),
                    buffer.windows(2).any(|p| p[0] != p[1])
                );
            }
            let changed = self
                .probe
                .as_mut()
                .is_some_and(|last| super::changed_picture(last, &buffer));
            buffer.present()?;
            if changed {
                self.probe = None;
                self.geometry =
                    Some((0, Instant::now() + Duration::from_secs(1), self.parent_size));
                eprintln!("PKLab: presented two distinct nonuniform game frames");
            }
            self.drawn = numbers;
            Ok(())
        }

        pub fn cover(&mut self) {
            if self.visible {
                self.release();
                self.window.set_visible(false);
                self.visible = false;
            }
        }

        pub fn resume(&mut self, parent: &Window, view: &wry::WebView) {
            self.arrange(parent, view);
        }

        fn report(&self, parent: &Window) {
            if self.testing && self.geometry.is_none() {
                eprintln!(
                    "PKLab: game visible={} children={} keyboard={}",
                    self.window.is_visible(),
                    cocoa::children(parent),
                    self.window.is_focused()
                );
            }
        }

        fn measure(&mut self, parent: &Window, view: &wry::WebView) {
            let Some((phase, due, original)) = self.geometry else {
                return;
            };
            if Instant::now() < due {
                return;
            }
            let label = [
                "initial",
                "resized",
                "hidden",
                "visible",
                "minimized",
                "restored",
                "asking",
                "answered",
            ][phase];
            let origin = parent.inner_position().unwrap();
            let size = self.parent_size;
            let area = self.stage.layout().area(
                size.width as i32,
                size.height as i32,
                parent.scale_factor(),
            );
            let pos = self.window.outer_position().unwrap();
            let game = self.window.inner_size();
            let children = cocoa::children(parent);
            let visible = self.window.is_visible();
            let minimized = parent.is_minimized();
            let aligned = (pos.x - origin.x - area.x).abs() <= 1
                && (pos.y - origin.y - area.y).abs() <= 1
                && (game.width as i32 - area.width).abs() <= 1
                && (game.height as i32 - area.height).abs() <= 1;
            let keyboard = self.window.is_focused();
            let ok = self.activity.is_some()
                && match phase {
                    2 | 6 => !visible,
                    4 => minimized && !visible,
                    _ => {
                        visible
                            && !minimized
                            && children == 1
                            && aligned
                            && (phase == 0 || size != original)
                    }
                };
            let late = Instant::now() >= due + Duration::from_secs(20);
            if !ok && matches!(phase, 4 | 5) && !late {
                return;
            }
            eprintln!("PKLab: geometry {label} shown={} waited={:?} parent={origin:?}/{size:?} game={pos:?}/{game:?} children={children} visible={visible} minimized={minimized} activity={} keyboard={keyboard} ok={ok}",parent.is_visible(),due.elapsed(),self.activity.is_some());
            self.geometry = (phase < 7).then(|| {
                let pause = Duration::from_secs(if phase < 3 { 1 } else { 4 });
                (phase + 1, Instant::now() + pause, original)
            });
            match phase {
                0 => {
                    let width = if size.to_logical::<f64>(parent.scale_factor()).width > 950.0 {
                        900.0
                    } else {
                        800.0
                    };
                    parent.set_inner_size(LogicalSize::new(width, 600.0));
                }
                1 | 2 => self.arrange(parent, view),
                3 => parent.set_minimized(true),
                4 => parent.set_minimized(false),
                5 => {
                    cocoa::press_x_and_click(&self.window);
                    let _ = view.evaluate_script("testAsk()");
                }
                6 => {
                    let _ = view.evaluate_script("testRefuse()");
                }
                7 => cocoa::press_x_and_click(&self.window),
                _ => {}
            }
        }

        fn input(&mut self, event: &WindowEvent<'_>) {
            let size = self.window.inner_size();
            let size = (size.width as i32, size.height as i32);
            match event {
                WindowEvent::Focused(false) => self.release(),
                WindowEvent::Focused(true) => self.stage.set_shortcut_focus(true),
                WindowEvent::ModifiersChanged(state) => self.modifiers = *state,
                WindowEvent::ReceivedImeText(text) => self.committed.push_str(text),
                WindowEvent::KeyboardInput { event, .. } => {
                    let down = event.state == ElementState::Pressed;
                    let committed = std::mem::take(&mut self.committed);
                    if down && self.modifiers.super_key() {
                        return;
                    }
                    if let Some(key) = binding(event.physical_key, event.key_without_modifiers()) {
                        if self.testing {
                            eprintln!("PKLab: key {key} down={down}");
                        }
                        self.stage.ear.key(key, down);
                        if key == 112 {
                            if down && !event.repeat {
                                self.stage.wish(if self.modifiers.shift_key() {
                                    Wanted::SaveState
                                } else {
                                    Wanted::LoadState
                                });
                            }
                        } else if !self.stage.shortcut_key(key, down) {
                            self.stage.controls.key(key, down);
                        }
                    }
                    if down {
                        for ch in typed(
                            (!committed.is_empty()).then_some(committed.as_str()),
                            event.text,
                        )
                        .chars()
                        .filter(|ch| !ch.is_control())
                        {
                            self.stage.ear.letter(ch);
                        }
                    }
                }
                WindowEvent::CursorMoved { position, .. } => {
                    self.cursor = (position.x.floor() as i32, position.y.floor() as i32);
                    self.stage.slide(self.cursor, size);
                }
                WindowEvent::MouseInput {
                    button: MouseButton::Left,
                    state,
                    ..
                } => {
                    if self.testing {
                        eprintln!("PKLab: click {state:?} at {:?} in {size:?}", self.cursor);
                    }
                    if *state == ElementState::Pressed {
                        self.stage.press(self.cursor, size);
                    } else {
                        self.stage.lift();
                    }
                }
                WindowEvent::Resized(_) => self.drawn.clear(),
                _ => {}
            }
        }

        pub fn event(
            &mut self,
            event: &Event<'_, Wish>,
            parent: &Window,
            view: &wry::WebView,
            flow: &mut ControlFlow,
        ) -> Result<(), softbuffer::SoftBufferError> {
            match event {
                Event::WindowEvent {
                    window_id, event, ..
                } if *window_id == self.window.id() => self.input(event),
                Event::WindowEvent {
                    event: WindowEvent::Resized(size),
                    ..
                } => {
                    self.parent_size = *size;
                    self.arrange(parent, view);
                }
                Event::WindowEvent {
                    event: WindowEvent::ScaleFactorChanged { new_inner_size, .. },
                    ..
                } => {
                    self.parent_size = **new_inner_size;
                    self.arrange(parent, view);
                }
                Event::UserEvent(Wish::Arrange)
                | Event::WindowEvent {
                    event: WindowEvent::Moved(_),
                    ..
                } => self.arrange(parent, view),
                _ => {}
            }
            if matches!(event, Event::MainEventsCleared) {
                self.measure(parent, view);
                for ch in self.committed.drain(..).filter(|ch| !ch.is_control()) {
                    self.stage.ear.letter(ch);
                }
            }
            if matches!(
                event,
                Event::WindowEvent {
                    event: WindowEvent::Focused(_),
                    ..
                }
            ) {
                self.stage
                    .set_window_focus(parent.is_focused() || self.window.is_focused());
            }
            if let Some((_, due, _)) = self.geometry {
                let soon = Instant::now() + Duration::from_millis(50);
                *flow = ControlFlow::WaitUntil(due.max(soon));
            }
            let minimized = parent.is_minimized();
            if self.visible && !minimized {
                let lost = parent.is_visible() && !self.window.is_visible();
                if self.minimized || lost {
                    cocoa::attach(parent, &self.window);
                    self.window.set_visible(true);
                    self.arrange(parent, view);
                }
                if matches!(event, Event::MainEventsCleared) && Instant::now() >= self.next {
                    self.next = Instant::now() + Duration::from_millis(16);
                    self.paint()?;
                }
                *flow = ControlFlow::WaitUntil(self.next);
            }
            self.minimized = minimized;
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tao::keyboard::KeyCode::*;

    #[test]
    fn game_letters_follow_the_keyboard_layout() {
        use tao::keyboard::Key;
        assert_eq!(binding(KeyQ, Key::Character("a")), Some(65));
        assert_eq!(binding(KeyQ, Key::Character("q")), Some(81));
        assert_eq!(binding(Semicolon, Key::Character("m")), Some(77));
        assert_eq!(binding(Digit2, Key::Character("é")), Some(50));
        assert_eq!(binding(ArrowUp, Key::ArrowUp), Some(38));
    }

    #[test]
    fn the_menu_bar_speaks_the_language_of_the_page() {
        let folder = tempfile::tempdir().unwrap();
        let log = crate::log::Log::new(folder.path().join("detection.log"));
        let data = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../data");
        let speech = crate::lang::Speech::new(data);
        for (code, words) in [
            ("fr", MENU),
            (
                "en",
                [
                    "Hide PKLab",
                    "Quit PKLab",
                    "File",
                    "Close",
                    "Edit",
                    "Undo",
                    "Redo",
                    "Cut",
                    "Copy",
                    "Paste",
                    "Select all",
                ],
            ),
        ] {
            speech.set(code);
            assert_eq!(MENU.map(|word| speech.say(word, &log)), words, "{code}");
        }
        speech.set("es");
        let spanish = MENU.map(|word| speech.say(word, &log));
        assert!(spanish
            .iter()
            .zip(MENU)
            .all(|(word, french)| word != french));
    }

    #[test]
    fn committed_text_replaces_the_uncomposed_key() {
        assert_eq!(typed(Some("ê"), Some("e")), "ê");
        assert_eq!(typed(Some("x"), Some("x")), "x");
        assert_eq!(typed(None, Some("x")), "x");
        assert_eq!(typed(Some("ëï"), None), "ëï");
    }

    #[test]
    fn panel_focus_returns_only_if_the_game_had_it() {
        let mut focus = PanelFocus::default();
        assert!(!focus.update(true, true));
        assert!(!focus.update(true, false));
        assert!(focus.update(false, false));
        assert!(!focus.update(false, false));
        assert!(!focus.update(true, false));
        assert!(!focus.update(false, false));
    }

    #[test]
    fn a_resize_restarts_the_frame_comparison() {
        let mut last = vec![];
        assert!(!changed_picture(&mut last, &[1, 2]));
        assert!(!changed_picture(&mut last, &[1, 2, 3]));
        assert!(!changed_picture(&mut last, &[1, 2, 3]));
        assert!(changed_picture(&mut last, &[1, 2, 4]));
    }

    #[test]
    fn frame_probe_requires_two_distinct_painted_frames() {
        let mut last = vec![];
        assert!(!changed_picture(&mut last, &[0, 0]));
        assert!(!changed_picture(&mut last, &[1, 2]));
        assert!(!changed_picture(&mut last, &[1, 2]));
        assert!(changed_picture(&mut last, &[3, 4]));
    }

    #[test]
    fn both_close_commands_ask_before_leaving_the_game() {
        assert!(asks_to_leave("close"));
        assert!(asks_to_leave("quit"));
        assert!(!asks_to_leave("copy"));
    }

    #[test]
    fn virtual_keys_match_the_settings_page() {
        for (key, expected) in [
            (KeyA, 65),
            (KeyZ, 90),
            (Digit7, 55),
            (Numpad5, 101),
            (F1, 112),
            (F24, 135),
            (ShiftRight, 16),
            (ArrowDown, 40),
            (Enter, 13),
            (Quote, 222),
        ] {
            assert_eq!(code(key), Some(expected));
        }
        assert_eq!(code(AudioVolumeMute), None);
    }

    #[test]
    fn retina_scaling_repeats_clipped_rows_without_copying_the_margins() {
        let mut pixels = [9; 24];
        blit(
            &mut pixels,
            6,
            Area {
                x: 1,
                y: -1,
                width: 4,
                height: 5,
            },
            &[1, 0, 0, 255, 2, 0, 0, 255, 3, 0, 0, 255, 4, 0, 0, 255],
            2,
        );
        assert_eq!(
            pixels,
            [9, 1, 1, 2, 2, 9, 9, 1, 1, 2, 2, 9, 9, 3, 3, 4, 4, 9, 9, 3, 3, 4, 4, 9]
        );
    }

    #[test]
    fn scales_and_clips_bgra_to_the_canvas() {
        let mut pixels = [0; 6];
        blit(
            &mut pixels,
            3,
            Area {
                x: -1,
                y: 1,
                width: 4,
                height: 2,
            },
            &[1, 2, 3, 0, 4, 5, 6, 0],
            2,
        );
        assert_eq!(pixels, [0, 0, 0, 0x030201, 0x060504, 0x060504]);
    }
}
