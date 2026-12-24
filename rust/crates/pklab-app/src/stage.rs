use crate::app::held;
use pklab_play::{Controls, Link, Model};
use std::sync::Mutex;

const BAR: f64 = 48.0;
const PANEL: f64 = 320.0;
const TOUCH: (i32, i32) = (256, 192);

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Drawer {
    pub part: f64,
    pub compact: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Layout {
    pub collapsed: bool,
    pub band: f64,
    pub drawer: Option<Drawer>,
    pub spectating: bool,
    pub visible: bool,
    pub overlay: bool,
}

impl Default for Layout {
    fn default() -> Self {
        Self {
            collapsed: false,
            band: 0.0,
            drawer: None,
            spectating: false,
            visible: true,
            overlay: false,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Area {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Layout {
    pub fn shown(&self) -> bool {
        self.visible && !self.overlay && !self.spectating
    }

    pub fn blocked(&self) -> bool {
        self.drawer.is_some() || self.spectating
    }

    pub fn area(&self, width: i32, height: i32, scale: f64) -> Area {
        let real = |size: f64| (size * scale).round() as i32;
        let compact = self.drawer.is_some_and(|drawer| drawer.compact);
        let left = if compact || self.collapsed {
            0
        } else {
            real(PANEL)
        };
        let drawer = self.drawer.map_or(0.0, |drawer| drawer.part);
        let wide = (width - (f64::from(width) * drawer).round() as i32 - left).max(1);
        let band = if self.drawer.is_some() {
            0
        } else {
            real(self.band).min((wide - real(200.0)) / 2).max(0)
        };
        let bar = real(BAR);
        Area {
            x: left + band,
            y: bar,
            width: (wide - 2 * band).max(50),
            height: (height - bar).max(50),
        }
    }
}

pub fn fit(image: (u32, u32), width: i32, height: i32) -> Area {
    let (wide, tall) = (f64::from(image.0.max(1)), f64::from(image.1.max(1)));
    let scale = (f64::from(width) / wide).min(f64::from(height) / tall);
    let (wide, tall) = (
        ((wide * scale).round() as i32).clamp(1, width.max(1)),
        ((tall * scale).round() as i32).clamp(1, height.max(1)),
    );
    Area {
        x: (width - wide) / 2,
        y: (height - tall) / 2,
        width: wide,
        height: tall,
    }
}

fn touched(at: (i32, i32), size: (i32, i32), stay: bool) -> Option<(u16, u16)> {
    let shown = fit((256, 384), size.0, size.1);
    let inside = |at: i32, start: i32, length: i32, cells: i32| {
        let cell = f64::from(at - start) * f64::from(cells) / f64::from(length.max(1));
        cell.floor() as i32
    };
    let x = inside(at.0, shown.x, shown.width, TOUCH.0);
    let y = inside(at.1, shown.y, shown.height, TOUCH.1 * 2) - TOUCH.1;
    if !stay && !((0..TOUCH.0).contains(&x) && (0..TOUCH.1).contains(&y)) {
        return None;
    }
    let cell = |at: i32, cells: i32| u16::try_from(at.clamp(0, cells - 1)).ok();
    Some((cell(x, TOUCH.0)?, cell(y, TOUCH.1)?))
}

type Hook = Box<dyn Fn() + Send + Sync>;

#[derive(Default)]
pub struct Stage {
    pub controls: Controls,
    layout: Mutex<Layout>,
    link: Mutex<Option<Link>>,
    touching: Mutex<bool>,
    changed: Mutex<Option<Hook>>,
}

impl Stage {
    pub fn on_change(&self, hook: Hook) {
        *held(&self.changed) = Some(hook);
    }

    pub fn tell(&self) {
        if let Some(hook) = held(&self.changed).as_ref() {
            hook();
        }
    }

    pub fn layout(&self) -> Layout {
        *held(&self.layout)
    }

    pub fn arrange(&self, change: impl FnOnce(&mut Layout)) {
        let blocked = {
            let mut layout = held(&self.layout);
            change(&mut layout);
            layout.blocked()
        };
        self.controls.set_typing(blocked);
        self.tell();
    }

    pub fn link(&self) -> Option<Link> {
        held(&self.link).clone()
    }

    pub fn show(&self, link: Option<Link>) {
        self.controls
            .aim(link.iter().map(|link| link.keys()).collect());
        *held(&self.link) = link;
        *held(&self.touching) = false;
        self.arrange(|layout| {
            layout.visible = true;
            layout.drawer = None;
            layout.spectating = false;
        });
    }

    pub fn leave(&self) {
        self.controls.release_all();
        self.lift();
    }

    pub fn press(&self, at: (i32, i32), size: (i32, i32)) {
        self.touch(at, size, false);
    }

    pub fn slide(&self, at: (i32, i32), size: (i32, i32)) {
        if *held(&self.touching) {
            self.touch(at, size, true);
        }
    }

    pub fn lift(&self) {
        *held(&self.touching) = false;
        if let Some(link) = self.link() {
            link.set_touch(None);
        }
    }

    fn touch(&self, at: (i32, i32), size: (i32, i32), stay: bool) {
        let link = self
            .link()
            .filter(|link| link.model() == Model::NintendoDs && !self.layout().blocked());
        let point = touched(at, size, stay);
        if let Some((link, point)) = link.zip(point) {
            *held(&self.touching) = true;
            link.set_touch(Some(point));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(x: i32, y: i32, width: i32, height: i32) -> Area {
        Area {
            x,
            y,
            width,
            height,
        }
    }

    #[test]
    fn the_picture_takes_the_place_python_gives_the_emulator() {
        let layout = Layout::default();
        assert_eq!(layout.area(1536, 890, 1.0), area(320, 48, 1216, 842));
        assert_eq!(layout.area(2304, 1335, 1.5), area(480, 72, 1824, 1263));
        let folded = Layout {
            collapsed: true,
            band: 100.0,
            ..layout
        };
        assert_eq!(folded.area(1000, 600, 1.0), area(100, 48, 800, 552));
        let wide = Layout {
            band: 4000.0,
            ..layout
        };
        assert_eq!(wide.area(1000, 600, 1.0), area(560, 48, 200, 552));
        let drawer = |compact| Layout {
            band: 100.0,
            drawer: Some(Drawer { part: 0.4, compact }),
            ..layout
        };
        assert_eq!(drawer(false).area(1000, 600, 1.0), area(320, 48, 280, 552));
        assert_eq!(drawer(true).area(1000, 600, 1.0), area(0, 48, 600, 552));
        assert_eq!(layout.area(0, 0, 1.0), area(320, 48, 50, 50));
    }

    #[test]
    fn hidden_and_blocked_follow_the_page() {
        let layout = Layout::default();
        assert!(layout.shown() && !layout.blocked());
        for hidden in [
            Layout {
                visible: false,
                ..layout
            },
            Layout {
                overlay: true,
                ..layout
            },
            Layout {
                spectating: true,
                ..layout
            },
        ] {
            assert!(!hidden.shown());
        }
    }

    #[test]
    fn pictures_keep_their_shape_and_stay_centered() {
        assert_eq!(fit((240, 160), 1216, 842), area(0, 15, 1216, 811));
        assert_eq!(fit((160, 144), 1216, 842), area(140, 0, 936, 842));
        assert_eq!(fit((256, 384), 1216, 842), area(327, 0, 561, 842));
        assert_eq!(fit((0, 0), 0, 0), area(0, 0, 1, 1));
    }

    #[test]
    fn only_the_bottom_screen_is_touched() {
        let size = (256, 384);
        assert_eq!(touched((0, 192), size, false), Some((0, 0)));
        assert_eq!(touched((255, 383), size, false), Some((255, 191)));
        assert_eq!(touched((100, 100), size, false), None);
        assert_eq!(touched((-1, 200), size, false), None);
        assert_eq!(touched((-50, 900), size, true), Some((0, 191)));
        assert_eq!(
            touched((300 + 256, 384), (1112, 768), false),
            Some((128, 0))
        );
    }
}
