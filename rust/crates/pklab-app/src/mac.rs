use crate::stage::Area;
use tao::keyboard::KeyCode;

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
    for (y, row) in out
        .chunks_exact_mut(stride)
        .enumerate()
        .take(bottom)
        .skip(top)
    {
        let sy = (y as i64 - i64::from(area.y)) as usize * height / area.height as usize;
        for (x, pixel) in row.iter_mut().enumerate().take(right).skip(left) {
            let sx = (x as i64 - i64::from(area.x)) as usize * width / area.width as usize;
            let start = (sy * width + sx) * 4;
            if let Some([b, g, r, _]) = bytes.get(start..start + 4) {
                *pixel = u32::from_le_bytes([*b, *g, *r, 0]);
            }
        }
    }
}

#[cfg(target_os = "macos")]
pub use canvas::Canvas;

#[cfg(target_os = "macos")]
mod canvas {
    use super::{blit, code};
    use crate::stage::{cut, grid, pieces, turned, Stage, Wanted};
    use crate::window::Wish;
    use softbuffer::{Context, Surface};
    use std::num::NonZeroU32;
    use std::rc::Rc;
    use std::sync::Arc;
    use std::time::{Duration, Instant};
    use tao::dpi::{LogicalPosition, LogicalSize};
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
    }

    impl Canvas {
        pub fn new(
            parent: &Window,
            events: &EventLoop<Wish>,
            stage: &Arc<Stage>,
            probe: bool,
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
            })
        }

        fn release(&mut self) {
            self.modifiers = ModifiersState::empty();
            self.stage.set_shortcut_focus(false);
            self.stage.leave();
        }

        fn arrange(&mut self, parent: &Window, view: &wry::WebView) {
            let layout = self.stage.layout();
            if !layout.shown() || self.stage.link().is_none() {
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
            let size = parent.inner_size();
            let scale = parent.scale_factor();
            let area = layout.area(size.width as i32, size.height as i32, scale);
            self.window.set_outer_position(LogicalPosition::new(
                f64::from(origin.x + area.x) / scale,
                f64::from(origin.y + area.y) / scale,
            ));
            self.window.set_inner_size(LogicalSize::new(
                f64::from(area.width) / scale,
                f64::from(area.height) / scale,
            ));
            if !self.visible {
                self.window.set_visible(true);
                self.visible = true;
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
                eprintln!("PKLab: presented two distinct nonuniform game frames");
            }
            self.drawn = numbers;
            Ok(())
        }

        fn input(&mut self, event: &WindowEvent<'_>) {
            let size = self.window.inner_size();
            let size = (size.width as i32, size.height as i32);
            match event {
                WindowEvent::Focused(false) => self.release(),
                WindowEvent::Focused(true) => self.stage.set_shortcut_focus(true),
                WindowEvent::ModifiersChanged(state) => self.modifiers = *state,
                WindowEvent::KeyboardInput { event, .. } => {
                    let down = event.state == ElementState::Pressed;
                    if down && self.modifiers.super_key() {
                        return;
                    }
                    if let Some(key) = code(event.physical_key) {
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
                        for ch in event
                            .text
                            .unwrap_or_default()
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
                Event::UserEvent(Wish::Arrange)
                | Event::WindowEvent {
                    event:
                        WindowEvent::Moved(_)
                        | WindowEvent::Resized(_)
                        | WindowEvent::ScaleFactorChanged { .. },
                    ..
                } => self.arrange(parent, view),
                _ => {}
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
            if self.visible && !parent.is_minimized() {
                if matches!(event, Event::MainEventsCleared) && Instant::now() >= self.next {
                    self.next = Instant::now() + Duration::from_millis(16);
                    self.paint()?;
                }
                *flow = ControlFlow::WaitUntil(self.next);
            }
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tao::keyboard::KeyCode::*;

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
