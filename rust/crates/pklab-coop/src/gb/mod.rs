mod capture;
pub mod device;
mod local;
mod mask;
mod tables;
mod walk;

pub use device::Device;
pub use local::Spot;
pub use tables::{Facing, Frames, Tables};

use crate::partner::{Partner, Screen, Sprite};
use crate::place::Look;
use local::Local;
use mask::{color_mask, Area, Mask, Scene};
use std::collections::HashMap;
use std::sync::Arc;
use walk::{Camera, LabelKey, Walker};

const TILE: f64 = 16.0;
const READ_EVERY: i64 = 4;
const LOAD_AGAIN: i64 = 30;
const FIRST_GAP: i64 = 99;
const LABELS_KEPT: usize = 64;
const FAR: i64 = 1024;
const BATTLE_GAP: i32 = 2;
const DIRECTIONS: [(u32, i64, i64, u8); 4] = [
    (16, 1, 0, 4),
    (32, -1, 0, 3),
    (64, 0, -1, 2),
    (128, 0, 1, 1),
];

struct View {
    screen: (i32, i32),
    origin: (i32, i32),
    height: i32,
    head: i32,
    plate: (i32, i32),
    zone: (i32, i32),
}

const COLOR: View = View {
    screen: (160, 144),
    origin: (64, 60),
    height: 16,
    head: 0,
    plate: (72, 60),
    zone: (-2, 18),
};
const ADVANCE: View = View {
    screen: (240, 160),
    origin: (112, 56),
    height: 32,
    head: 10,
    plate: (120, 64),
    zone: (4, 30),
};

fn view(generation: u8) -> &'static View {
    if generation == 2 {
        &COLOR
    } else {
        &ADVANCE
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Drawn {
    pub x: i64,
    pub y: i64,
    pub width: usize,
    pub height: usize,
    pub facing: Facing,
    pub step: usize,
    pub hidden: [u32; 32],
    pub label: Option<(i64, i64)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Zone {
    pub peer: String,
    pub left: i32,
    pub top: i32,
    pub width: i32,
    pub height: i32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Head {
    pub peer: String,
    pub x: f64,
    pub y: f64,
}

fn near(x: i64, y: i64) -> bool {
    x.abs() <= FAR && y.abs() <= FAR
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Press {
    pub blocked: u32,
    pub talk: Option<String>,
}

struct Track {
    place: (i32, i32),
    at: i64,
    gap: i64,
}

#[derive(Default)]
struct ButtonA {
    held: bool,
    swallowed: bool,
}

pub struct Overlay {
    generation: u8,
    tables: Tables,
    local: Local,
    frame: i64,
    place: Option<Spot>,
    map: Option<(u8, u8)>,
    camera: Option<Camera>,
    track: Option<Track>,
    look: Option<Look>,
    walkers: Vec<Walker>,
    base: Option<Arc<Frames>>,
    load_after: i64,
    looks: HashMap<(u16, bool), Option<Arc<Frames>>>,
    labels: HashMap<LabelKey, Arc<Sprite>>,
    button: ButtonA,
    pub heads: Vec<Head>,
    pub zones: Vec<Zone>,
}

impl Overlay {
    pub fn new(generation: u8, rom: &[u8]) -> Self {
        Self::with_tables(generation, rom, Tables::new(generation, rom))
    }

    pub fn with_tables(generation: u8, rom: &[u8], tables: Tables) -> Self {
        Self {
            generation,
            tables,
            local: Local::new(generation, rom),
            frame: 0,
            place: None,
            map: None,
            camera: None,
            track: None,
            look: None,
            walkers: vec![],
            base: None,
            load_after: 0,
            looks: HashMap::new(),
            labels: HashMap::new(),
            button: ButtonA::default(),
            heads: vec![],
            zones: vec![],
        }
    }

    pub fn look(&self) -> Option<Look> {
        self.look
    }

    pub fn place(&self) -> Option<Spot> {
        self.place
    }

    pub fn drawn(&self) -> impl Iterator<Item = (&str, &Drawn)> {
        let walkers = self.walkers.iter();
        walkers.filter_map(|walker| Some((walker.peer.as_str(), walker.drawn.as_ref()?)))
    }

    pub fn peer_at(&self, x: i32, y: i32) -> Option<&str> {
        let inside = |zone: &&Zone| {
            let (right, bottom) = (zone.left + zone.width, zone.top + zone.height);
            (zone.left..right).contains(&x) && (zone.top..bottom).contains(&y)
        };
        let zone = self.zones.iter().rev().find(inside)?;
        Some(&zone.peer)
    }

    fn mark(&mut self) {
        let view = view(self.generation);
        for walker in &self.walkers {
            let Some(drawn) = walker.drawn.as_ref().filter(|drawn| near(drawn.x, drawn.y)) else {
                continue;
            };
            let (width, height) = (drawn.width as i32, drawn.height as i32);
            let (x, y) = (drawn.x as i32, drawn.y as i32 + height - view.height);
            self.heads.push(Head {
                peer: walker.peer.clone(),
                x: f64::from(x + width / 2),
                y: f64::from(y + view.head),
            });
            self.zones.push(Zone {
                peer: walker.peer.clone(),
                left: x + (width - 16) / 2,
                top: y + view.zone.0,
                width: 16,
                height: view.zone.1,
            });
        }
    }

    fn show_fighters(
        &mut self,
        screen: &mut Screen,
        partners: &[Partner],
        place: Spot,
        label: &mut dyn FnMut(&Partner) -> Sprite,
    ) {
        for partner in partners.iter().filter(|it| it.here && it.battle) {
            let head = partner
                .at
                .and_then(|at| project(self.generation, place, at));
            let Some((x, y)) = head else {
                continue;
            };
            self.heads.push(Head {
                peer: partner.peer.clone(),
                x: x.into(),
                y: y.into(),
            });
            let image = label(partner);
            let (Ok(width), Ok(height)) = (i32::try_from(image.width), i32::try_from(image.height))
            else {
                continue;
            };
            let (left, top) = (x - width / 2, y.saturating_sub(height) - BATTLE_GAP);
            let fits = left >= 0 && top >= 0 && left.saturating_add(width) <= screen.width as i32;
            if fits {
                screen.draw(&image, left, top);
                self.zones.push(Zone {
                    peer: partner.peer.clone(),
                    left,
                    top,
                    width,
                    height,
                });
            }
        }
    }

    pub fn frame(
        &mut self,
        console: &mut dyn Device,
        screen: &mut Screen,
        partners: &[Partner],
        map: Option<(u8, u8)>,
        visible: bool,
        label: &mut dyn FnMut(&Partner) -> Sprite,
    ) {
        self.frame += 1;
        if self.frame % READ_EVERY == 1 {
            self.map = map.filter(|_| visible);
            let shown = if self.map.is_some() { partners } else { &[] };
            self.read(shown, label);
        }
        self.place = self.local.follow(console, self.frame);
        self.follow_player(console);
        for walker in &mut self.walkers {
            walker.drawn = None;
        }
        self.heads.clear();
        self.zones.clear();
        let place = self.place.filter(|place| self.map == Some(place.map));
        let anyone = self.walkers.iter().any(Walker::active);
        if let Some(place) = place.filter(|_| anyone) {
            let camera = self.move_camera(console, place);
            if self.load_base(console, screen) {
                self.draw(console, screen, camera);
                self.mark();
            }
        } else {
            self.camera = None;
        }
        if let Some(place) = place.filter(|_| visible) {
            self.show_fighters(screen, partners, place, label);
        }
    }

    fn read(&mut self, partners: &[Partner], label: &mut dyn FnMut(&Partner) -> Sprite) {
        for walker in &mut self.walkers {
            walker.gone = true;
        }
        for partner in partners.iter().filter(|partner| partner.here) {
            let Some(target) = partner.at else {
                continue;
            };
            let known = self.walkers.iter().position(|it| it.peer == partner.peer);
            let index = known.unwrap_or_else(|| {
                let walker = Walker::new(partner, target, self.frame);
                self.walkers.push(walker);
                self.walkers.len() - 1
            });
            let Some(walker) = self.walkers.get_mut(index) else {
                continue;
            };
            walker.update(partner, target, self.frame);
            if partner.battle {
                continue;
            }
            let key = LabelKey::of(partner);
            if walker
                .label
                .as_ref()
                .is_some_and(|(known, _)| *known == key)
            {
                continue;
            }
            if self.labels.len() >= LABELS_KEPT {
                self.labels.clear();
            }
            let image = self.labels.entry(key.clone());
            let image = image.or_insert_with(|| Arc::new(label(partner)));
            walker.label = Some((key, Arc::clone(image)));
        }
    }

    fn follow_player(&mut self, console: &mut dyn Device) {
        self.look = None;
        let Some(place) = self.place else {
            return;
        };
        let look = self.local.look(console, place);
        let frame = self.frame;
        let track = match self.track.take() {
            Some(track) if track.place == (place.x, place.y) => track,
            before => Track {
                place: (place.x, place.y),
                at: frame,
                gap: before.map_or(FIRST_GAP, |before| frame - before.at),
            },
        };
        let walking = frame - track.at <= 20 && track.gap <= 11;
        self.track = Some(track);
        self.look = Some(Look {
            gait: walking.into(),
            ..look
        });
    }

    fn move_camera(&mut self, console: &mut dyn Device, place: Spot) -> (f64, f64) {
        let scroll = (self.generation == 2)
            .then(|| (console.register(0x43) as u8, console.register(0x42) as u8));
        let known = self.camera.take().filter(|camera| camera.follows(place));
        let mut camera = known.unwrap_or_else(|| {
            if self.generation == 2 {
                self.base = None;
            }
            Camera::new(place, scroll, self.frame)
        });
        let at = camera.advance(place, scroll, self.frame);
        self.camera = Some(camera);
        at
    }

    fn load_base(&mut self, console: &mut dyn Device, screen: &Screen) -> bool {
        if self.base.is_none() && self.frame >= self.load_after {
            self.load_after = self.frame + LOAD_AGAIN;
            let found = match self.generation {
                2 => capture::player(console, screen),
                _ => self.tables.frames(1, false, |_| 0),
            };
            self.base = found.map(Arc::new);
        }
        self.base.is_some()
    }

    fn draw(&mut self, console: &mut dyn Device, screen: &mut Screen, camera: (f64, f64)) {
        let view = view(self.generation);
        let scene = (self.generation == 3).then(|| Scene::read(console, view.origin));
        for walker in self.walkers.iter_mut().filter(|walker| walker.active()) {
            let (facing, step) = walker.advance(self.frame);
            let running = self.generation == 3 && walker.running;
            let look = self.looks.entry((walker.look, running));
            let look = look.or_insert_with(|| {
                let color = |index| console.object_color(index);
                let found = self.tables.frames(walker.look, running, color);
                found.map(Arc::new)
            });
            let Some(frames) = look.as_ref().or(self.base.as_ref()) else {
                continue;
            };
            let place = |origin: i32, at: f64, camera: f64| {
                (f64::from(origin) + (at - camera) * TILE + 0.5).floor() as i64
            };
            let (width, height) = (frames.width as i64, frames.height as i64);
            let x = place(view.origin.0, walker.at.0, camera.0) - (width - 16) / 2;
            let y = place(view.origin.1, walker.at.1, camera.1) + i64::from(view.height) - height;
            let near = near(x, y);
            let area = Area {
                x: x as i32,
                y: y as i32,
                width: width as i32,
                height: height as i32,
            };
            let mask = match &scene {
                _ if !near => Mask::default(),
                Some(scene) => scene.mask(console, &area),
                None => color_mask(console, &area),
            };
            if let Some(image) = frames.images(facing).get(step).filter(|_| near) {
                show(screen, image, &area, &mask);
            }
            let label = walker.label.as_ref().map(|(_, label)| {
                let (wide, tall) = (label.width as i64, label.height as i64);
                (
                    x + width / 2 - wide / 2,
                    y + height - i64::from(view.height - view.head) - tall - 1,
                )
            });
            walker.drawn = Some(Drawn {
                x,
                y,
                width: frames.width,
                height: frames.height,
                facing,
                step,
                hidden: *mask.rows(),
                label,
            });
        }
        for walker in &self.walkers {
            let at = walker.drawn.as_ref().and_then(|drawn| drawn.label);
            let at = at.filter(|(x, y)| near(*x, *y));
            if let (Some((x, y)), Some((_, label))) = (at, &walker.label) {
                screen.draw(label, x as i32, y as i32);
            }
        }
    }

    pub fn keys(
        &mut self,
        console: &mut dyn Device,
        keys: u32,
        collide: bool,
        locked: bool,
    ) -> Press {
        if locked {
            self.button = ButtonA {
                held: true,
                swallowed: true,
            };
            return Press {
                blocked: keys,
                talk: None,
            };
        }
        let mut press = Press::default();
        if collide {
            for (key, across, down, face) in DIRECTIONS {
                let turned = self.face() == 0 || self.face() == face;
                if keys & key != 0 && turned && self.neighbour(across, down).is_some() {
                    press.blocked |= key;
                }
            }
        }
        if keys & 1 == 0 {
            self.button = ButtonA::default();
        } else if !self.button.held {
            press.talk = self.spoken_to(console);
            self.button = ButtonA {
                held: true,
                swallowed: press.talk.is_some(),
            };
        }
        press.blocked |= u32::from(self.button.swallowed);
        press
    }

    fn face(&self) -> u8 {
        self.look.map_or(0, |look| look.face)
    }

    fn neighbour(&self, across: i64, down: i64) -> Option<&Walker> {
        let place = self.camera.as_ref()?.place();
        let (x, y) = (i64::from(place.x) + across, i64::from(place.y) + down);
        self.walkers.iter().find(|walker| walker.stands_on(x, y))
    }

    fn spoken_to(&self, console: &mut dyn Device) -> Option<String> {
        let face = self.face();
        let mut known = DIRECTIONS.into_iter();
        let (_, across, down, _) = known.find(|(.., way)| *way == face)?;
        let walker = self.neighbour(across, down)?;
        let free = self.local.may_talk(console);
        free.then(|| walker.peer.clone())
    }
}

fn show(screen: &mut Screen, image: &Sprite, area: &Area, mask: &Mask) {
    for (row, y) in (area.y..area.y + area.height).enumerate() {
        for (column, x) in (area.x..area.x + area.width).enumerate() {
            if !mask.hides(column, row) {
                screen.blend(x, y, image.get(column, row));
            }
        }
    }
}

pub fn project(generation: u8, place: Spot, target: (i32, i32)) -> Option<(i32, i32)> {
    if !matches!(generation, 2 | 3) {
        return None;
    }
    let view = view(generation);
    let head = |start: i32, from: i32, to: i32, size: i32| {
        let at = i64::from(start) + (i64::from(to) - i64::from(from)) * 16;
        (0 < at && at < i64::from(size)).then_some(at as i32)
    };
    Some((
        head(view.plate.0, place.x, target.0, view.screen.0)?,
        head(view.plate.1, place.y, target.1, view.screen.1)?,
    ))
}
