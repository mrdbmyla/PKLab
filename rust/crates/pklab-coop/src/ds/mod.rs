pub mod depth;
pub mod frame;
pub mod local;
pub mod motion;
mod nitro;
mod render;
pub mod sheet;
pub mod tables;
pub mod tint;
pub mod touch;

pub use depth::Depth;
pub use sheet::{Sheet, Steps};

use crate::partner::{Partner, Screen, Sprite};
use depth::{hide_covered, Field, Ground, Spot, Steady, HEIGHT, WIDTH};
use motion::{Camera, FineTracker, Walker};
use sheet::PAD;
use std::collections::HashMap;
use tables::View;
use tint::Tint;

const LONGEST_GAP: f64 = 0.1;
const LEAST: f64 = 4.0;
const NAME_GAP: f64 = 11.0;
const BATTLE_GAP: f64 = 2.0;
const HEAD: (f64, f64) = (16.0, 7.0);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Facing {
    Down,
    Up,
    Left,
    Right,
}

impl Facing {
    pub const ALL: [Self; 4] = [Self::Down, Self::Up, Self::Left, Self::Right];

    fn of(face: u8) -> Option<Self> {
        Self::ALL.get(usize::from(face).checked_sub(1)?).copied()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Head {
    pub peer: String,
    pub x: f64,
    pub y: f64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Zone {
    pub peer: String,
    pub left: i32,
    pub top: i32,
    pub width: i32,
    pub height: i32,
}

#[derive(Default, PartialEq)]
struct Tag {
    nickname: String,
    color: Option<String>,
    invited: Option<u8>,
}

struct Scene<'a> {
    now: f64,
    dt: f64,
    zone: u16,
    camera: (f64, f64),
    depth: Option<&'a Depth<'a>>,
    ground: Option<Ground>,
    cover: Option<Vec<bool>>,
}

pub struct Overlay {
    sheet: Sheet,
    view: &'static View,
    camera: Camera,
    fine: FineTracker,
    tint: Tint,
    steady: Steady,
    walkers: HashMap<String, Walker>,
    labels: HashMap<String, (Tag, Sprite)>,
    clock: Option<f64>,
    pub heads: Vec<Head>,
    pub zones: Vec<Zone>,
}

impl Overlay {
    pub fn new(sheet: Sheet) -> Self {
        Self {
            view: View::of(sheet.gen),
            tint: Tint::new(&sheet.walk),
            sheet,
            camera: Camera::default(),
            fine: FineTracker::default(),
            steady: Steady::default(),
            walkers: HashMap::new(),
            labels: HashMap::new(),
            clock: None,
            heads: vec![],
            zones: vec![],
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn frame(
        &mut self,
        now: f64,
        ram: &[u8],
        screen: &mut Screen,
        partners: &[Partner],
        place: Option<(i32, i32, u16)>,
        visible: bool,
        depth: Option<&Depth>,
        label: &mut dyn FnMut(&Partner) -> Sprite,
    ) {
        let last = self.clock.replace(now).unwrap_or(now);
        let dt = (now - last).clamp(0.0, LONGEST_GAP);
        self.heads.clear();
        self.zones.clear();
        let is_whole = screen.width >= WIDTH && screen.height >= HEIGHT;
        let Some((x, y, zone)) = place.filter(|_| visible && is_whole) else {
            return;
        };
        let depth = depth.filter(|_| partners.iter().any(|partner| partner.here));
        let cover = match depth.map(|depth| depth.field(screen)) {
            Some(Field::Hidden) => return self.name(screen, partners, (x, y), label),
            Some(Field::Shown(cover)) => cover,
            None => None,
        };
        let followed = self.camera.follow(now, (x, y), zone);
        let scene = Scene {
            now,
            dt,
            zone,
            camera: self.fine.read(now, ram, (x, y)).unwrap_or(followed),
            depth,
            ground: depth.and_then(Depth::ground),
            cover,
        };
        self.walk(screen, partners, &scene);
        self.name(screen, partners, (x, y), label);
    }

    fn walk(&mut self, screen: &mut Screen, partners: &[Partner], scene: &Scene) {
        if partners.iter().any(|partner| partner.here) {
            let (x, y, _) = self.view.place(scene.camera, scene.camera);
            self.tint.measure(scene.now, screen, (x, y));
        }
        for partner in partners.iter().filter(|partner| partner.here) {
            self.show(screen, partner, scene);
        }
        let is_here = |peer: &String| partners.iter().any(|p| p.here && p.peer == *peer);
        self.walkers.retain(|peer, _| is_here(peer));
        self.labels.retain(|peer, _| is_here(peer));
        self.steady
            .keep(|peer| partners.iter().any(|partner| partner.peer == peer));
    }

    fn show(&mut self, screen: &mut Screen, partner: &Partner, scene: &Scene) -> Option<()> {
        let at = partner.at?;
        let walkers = self.walkers.entry(partner.peer.clone());
        let walker = walkers.or_insert_with(|| Walker::new(at));
        let gait = if partner.gait <= 2 { partner.gait } else { 0 };
        let moving = walker.step(scene.dt, at, gait, scene.now);
        if let Some(facing) = Facing::of(partner.face).filter(|_| !moving) {
            walker.facing = facing;
        }
        let facing = walker.facing;
        let (x, y, size) = self.view.place((walker.x, walker.y), scene.camera);
        let is_surfing = self.sheet.is_water(scene.zone, at);
        let (sprite, pad) = if is_surfing {
            (self.sheet.swimmer(partner, facing)?, PAD as f64 * size)
        } else {
            let frame = walker.frame(moving);
            (self.sheet.step(partner, facing, frame)?, 0.0)
        };
        let spot = Spot {
            x: x - pad,
            y: y - pad,
            size,
            foot: (x + self.view.foot.0 * size, y + self.view.foot.1 * size),
        };
        let mut hidden = vec![];
        if let (Some(depth), Some(ground)) = (scene.depth, &scene.ground) {
            let key = (partner.peer.clone(), facing as usize, is_surfing);
            let mask = depth.hidden(ground, sprite, &spot);
            hidden = self.steady.settle(key, mask, sprite);
        }
        if let Some(cover) = &scene.cover {
            hidden.resize(sprite.pixels.len(), false);
            hide_covered(&mut hidden, cover, sprite, &spot);
        }
        let zone = draw(screen, sprite, &hidden, &spot, &self.tint)?;
        self.zones.push(Zone {
            peer: partner.peer.clone(),
            ..zone
        });
        self.heads.push(Head {
            peer: partner.peer.clone(),
            x: x + HEAD.0 * size,
            y: y + HEAD.1 * size,
        });
        Some(())
    }

    fn name(
        &mut self,
        screen: &mut Screen,
        partners: &[Partner],
        local: (i32, i32),
        label: &mut dyn FnMut(&Partner) -> Sprite,
    ) {
        for partner in partners.iter().filter(|partner| partner.here) {
            let Some(at) = partner.at else {
                continue;
            };
            let mut heads = self.heads.iter();
            let known = heads.find(|head| head.peer == partner.peer);
            let head = match known {
                Some(head) => Some((head.x, head.y)),
                None if partner.battle => self.view.project(at, local),
                None => None,
            };
            let Some(head) = head else {
                continue;
            };
            let zone = if partner.battle {
                title(screen, &label(partner), head, partner)
            } else {
                let tag = Tag {
                    nickname: partner.nickname.clone(),
                    color: partner.color.clone(),
                    invited: partner.invited,
                };
                let held = self.labels.entry(partner.peer.clone()).or_default();
                if held.0 != tag {
                    *held = (tag, label(partner));
                }
                title(screen, &held.1, head, partner)
            };
            self.zones.extend(zone);
        }
    }

    pub fn peer_at(&self, x: i32, y: i32) -> Option<&str> {
        let is_inside = |zone: &&Zone| {
            let (right, bottom) = (zone.left + zone.width, zone.top + zone.height);
            (zone.left..right).contains(&x) && (zone.top..bottom).contains(&y)
        };
        let zone = self.zones.iter().rev().find(is_inside)?;
        Some(&zone.peer)
    }
}

fn whole(value: f64) -> i32 {
    value.round_ties_even() as i32
}

struct Side {
    start: i32,
    picks: Vec<usize>,
}

impl Side {
    fn cut(start: f64, length: usize, size: f64, limit: usize) -> Option<Self> {
        let from = start.max(0.0);
        let to = (start + length as f64 * size).min(limit as f64);
        if to - from < LEAST {
            return None;
        }
        let count = whole(to - from).max(1);
        let [first, last] = [from, to].map(|edge| whole((edge - start) / size));
        let step = f64::from(last - first) / f64::from(count);
        let places = std::iter::successors(Some(step * 0.5), |place| Some(place + step));
        let picks = places.take(count as usize);
        Some(Self {
            start: whole(from),
            picks: picks.map(|place| first as usize + place as usize).collect(),
        })
    }
}

pub fn draw(
    screen: &mut Screen,
    sprite: &Sprite,
    hidden: &[bool],
    spot: &Spot,
    tint: &Tint,
) -> Option<Zone> {
    let columns = Side::cut(spot.x, sprite.width, spot.size, WIDTH)?;
    let lines = Side::cut(spot.y, sprite.height, spot.size, HEIGHT)?;
    for (y, v) in (lines.start..).zip(&lines.picks) {
        for (x, u) in (columns.start..).zip(&columns.picks) {
            let is_inside = *u < sprite.width;
            if is_inside && hidden.get(v * sprite.width + u) != Some(&true) {
                screen.blend(x, y, tint.apply(sprite.get(*u, *v)));
            }
        }
    }
    Some(Zone {
        peer: String::new(),
        left: columns.start,
        top: lines.start,
        width: columns.picks.len() as i32,
        height: lines.picks.len() as i32,
    })
}

fn title(
    screen: &mut Screen,
    image: &Sprite,
    (x, y): (f64, f64),
    partner: &Partner,
) -> Option<Zone> {
    let (width, height) = (image.width as f64, image.height as f64);
    let gap = if partner.battle { BATTLE_GAP } else { NAME_GAP };
    let (mut left, mut top) = (x - width / 2.0, y - height - gap);
    if partner.invited.is_some() && !partner.battle {
        left = left.min(WIDTH as f64 - width).max(0.0);
        top = top.min(HEIGHT as f64 - height).max(0.0);
    } else if left < 0.0 || left + width > WIDTH as f64 || top < 0.0 {
        return None;
    }
    let zone = Zone {
        peer: partner.peer.clone(),
        left: whole(left),
        top: whole(top),
        width: whole(width),
        height: whole(height),
    };
    screen.draw(image, zone.left, zone.top);
    Some(zone)
}
