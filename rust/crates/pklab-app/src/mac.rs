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
    if previous.is_empty() {
        previous.extend_from_slice(frame);
        return false;
    }
    previous.len() == frame.len() && previous.as_slice() != frame
}

#[cfg(target_os = "macos")]
pub fn menu(
    proxy: tao::event_loop::EventLoopProxy<crate::window::Wish>,
) -> muda::Result<muda::Menu> {
    use muda::accelerator::{Accelerator, Code, CMD_OR_CTRL};
    use muda::{Menu, MenuEvent, MenuItem, PredefinedMenuItem as Item, Submenu};
    let action = |id: &str, title: &str, key| {
        MenuItem::with_id(id, title, true, Some(Accelerator::new(CMD_OR_CTRL, key)))
    };
    let app = Submenu::with_items(
        "PKLab",
        true,
        &[
            &Item::hide(None),
            &Item::separator(),
            &action("quit", "Quitter PKLab", Code::KeyQ),
        ],
    )?;
    let file = Submenu::with_items("Fichier", true, &[&action("close", "Fermer", Code::KeyW)])?;
    let edit = Submenu::with_items(
        "Édition",
        true,
        &[
            &Item::undo(None),
            &Item::redo(None),
            &Item::separator(),
            &Item::cut(None),
            &Item::copy(None),
            &Item::paste(None),
            &Item::select_all(None),
        ],
    )?;
    let menu = Menu::with_items(&[&app, &file, &edit])?;
    MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |event| {
        if asks_to_leave(event.id.as_ref()) {
            let _ = proxy.send_event(crate::window::Wish::AskToClose);
        }
    })));
    menu.init_for_nsapp();
    Ok(menu)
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
    let mut buffer = vec![0; 3024 * 1964];
    let image = vec![127; 400 * 240 * 4];
    let mut samples = Vec::new();
    for _ in 0..31 {
        let start = std::time::Instant::now();
        blit(
            &mut buffer,
            3024,
            Area {
                x: 0,
                y: 0,
                width: 3024,
                height: 1964,
            },
            black_box(&image),
            400,
        );
        black_box(&buffer);
        samples.push(start.elapsed().as_micros());
    }
    samples.sort_unstable();
    eprintln!(
        "PKLab: Retina 3024x1964 blit median={}us p95={}us n=31",
        samples[15], samples[29]
    );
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
            let ok = self.activity.is_some()
                && match phase {
                    2 => !visible,
                    4 => minimized && !visible,
                    _ => {
                        visible
                            && !minimized
                            && children == 1
                            && aligned
                            && (phase == 0 || size != original)
                    }
                };
            eprintln!("PKLab: geometry {label} parent={origin:?}/{size:?} game={pos:?}/{game:?} children={children} visible={visible} minimized={minimized} activity={} ok={ok}",self.activity.is_some());
            self.geometry =
                (phase < 5).then(|| (phase + 1, Instant::now() + Duration::from_secs(1), original));
            match phase {
                0 => {
                    parent.set_maximized(false);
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
                *flow = ControlFlow::WaitUntil(due);
            }
            let minimized = parent.is_minimized();
            if self.visible && !minimized {
                if self.minimized {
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
