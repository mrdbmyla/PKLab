use std::collections::VecDeque;

use pklab_wire::unicode::is_space;

use crate::canvas::{fill, overlay, round, stamp, Rgb};
use crate::dialogue::{BATTLE_GROUP, BATTLE_GROUP_LABEL};
use crate::partner::{Screen, Sprite};
use crate::plate::dot;
use crate::runtime::{Press, Zone};
use crate::text::{trim, wrap, Lettering, Mode};

const EDGE: Rgb = [41, 49, 49];
const TRIM: Rgb = [106, 139, 189];
const RIM: Rgb = [222, 213, 222];
const PAPER: Rgb = [251, 251, 251];
const INK: Rgb = [89, 81, 81];
const NAME: Rgb = [56, 104, 200];
const ACCENT: Rgb = [247, 185, 87];
const MOST: usize = 3;
const LONGEST: usize = 512;
const REPLY: [(i32, i32); 13] = [
    (6, 0),
    (6, 1),
    (6, 2),
    (6, 3),
    (5, 4),
    (4, 4),
    (3, 4),
    (2, 4),
    (1, 4),
    (0, 4),
    (1, 3),
    (2, 2),
    (1, 5),
];

const MARGIN: i32 = 3;
const ROW: i32 = 46;
const GAP: i32 = 2;
const GROUP: i32 = 20;
const INSET: i32 = 8;
const NAME_LINE: i32 = 15;
const BODY_LINES: [i32; 2] = [26, 38];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Message {
    pub peer: String,
    pub nickname: String,
    pub body: String,
}

pub struct Toasts<T> {
    font: T,
    duration: f64,
    messages: Vec<(f64, Message)>,
    shown: Option<(Key, Bubbles)>,
}

#[derive(PartialEq)]
struct Key {
    messages: Vec<Message>,
    size: (i32, i32),
    reply: bool,
    group: bool,
}

#[derive(Default)]
pub struct Bubbles {
    pub x: i32,
    pub y: i32,
    pub sprite: Sprite,
    pub zones: Vec<Zone>,
}

pub fn bubble(sprite: &mut Sprite, [x0, y0, x1, y1]: [i32; 4]) {
    let outer: &[i32] = if y1 - y0 < 40 {
        &[4, 1, 1]
    } else {
        &[4, 1, 1, 1]
    };
    let layers: [(i32, &[i32], Rgb); 4] = [
        (0, outer, EDGE),
        (1, &[3, 1, 1], TRIM),
        (3, &[2, 1], RIM),
        (4, &[2, 1], PAPER),
    ];
    for (inset, corner, color) in layers {
        let area = [x0 + inset, y0 + inset, x1 - inset - 1, y1 - inset - 1];
        round(sprite, area, corner, color);
    }
}

pub fn badge(sprite: &mut Sprite, [x0, y0, x1, y1]: [i32; 4]) {
    let layers: [(i32, &[i32], Rgb); 3] = [
        (0, &[3, 1, 1], EDGE),
        (1, &[3, 1], TRIM),
        (2, &[2, 1], PAPER),
    ];
    for (inset, corner, color) in layers {
        let area = [x0 + inset, y0 + inset, x1 - inset - 1, y1 - inset - 1];
        round(sprite, area, corner, color);
    }
    fill(sprite, [x0 + 8, y0 + 8, x0 + 12, y0 + 12], ACCENT);
}

pub fn notice(label: &str, width: i32, font: &impl Lettering) -> Bubbles {
    let label = trim(label, f64::from((width - 32).max(1)), font);
    let mask = font.mask(&label, Mode::Mono, 0);
    let wide = mask.width as i32 + 26;
    let mut sprite = Sprite::new(wide as usize, 20);
    badge(&mut sprite, [0, 0, wide, 20]);
    stamp(&mut sprite, &mask, 17, 14 - mask.top, NAME);
    Bubbles {
        x: (width - wide) / 2,
        sprite,
        ..Bubbles::default()
    }
}

fn on_line(
    sprite: &mut Sprite,
    (x, line): (i32, i32),
    text: &str,
    font: &impl Lettering,
    color: Rgb,
) {
    let mask = font.mask(text, Mode::Mono, 0);
    stamp(sprite, &mask, x, line - mask.top, color);
}

pub fn draw_bubbles(
    messages: &[Message],
    (width, height): (i32, i32),
    (reply, group): (bool, bool),
    font: &impl Lettering,
) -> Option<Bubbles> {
    let wide = (width * 3 / 5).clamp(124, 150).min(width - 2 * MARGIN);
    let header = if group { GROUP + GAP } else { 0 };
    let room = (height - 2 * MARGIN - header + GAP) / (ROW + GAP);
    let shown = messages.len().min(room.max(0) as usize);
    let tall = header + shown as i32 * (ROW + GAP) - GAP;
    if tall <= 0 || wide < 60 {
        return None;
    }
    let mut out = Bubbles {
        x: width - wide - MARGIN,
        y: MARGIN,
        sprite: Sprite::new(wide as usize, tall as usize),
        zones: Vec::new(),
    };
    let sprite = &mut out.sprite;
    let mut zone = |top: i32, tall: i32, peer: &str| {
        let (x, y) = (width - wide - MARGIN, MARGIN + top);
        out.zones.push(Zone {
            area: [x, y, x + wide, y + tall],
            press: Press::Reply(peer.to_string()),
        });
    };
    if group {
        bubble(sprite, [0, 0, wide, GROUP]);
        on_line(
            sprite,
            (INSET, NAME_LINE - 1),
            BATTLE_GROUP_LABEL,
            font,
            NAME,
        );
        zone(0, GROUP, BATTLE_GROUP);
    }
    for (index, message) in messages.iter().take(shown).enumerate() {
        let top = header + index as i32 * (ROW + GAP);
        bubble(sprite, [0, top, wide, top + ROW]);
        let name = trim(&message.nickname, f64::from(wide - INSET - 20), font);
        on_line(sprite, (INSET, top + NAME_LINE), &name, font, NAME);
        if reply {
            dot(sprite, &REPLY, (wide - INSET - 8, top + 6), NAME);
            zone(top, ROW, &message.peer);
        }
        let across = f64::from(wide - 2 * INSET);
        let mut lines = wrap(&message.body, across, font);
        if lines.len() > BODY_LINES.len() {
            lines.truncate(BODY_LINES.len());
            if let Some(last) = lines.last_mut() {
                *last = trim(&format!("{last}…………"), across, font);
            }
        }
        for (line, text) in BODY_LINES.iter().zip(&lines) {
            on_line(sprite, (INSET, top + line), text, font, INK);
        }
    }
    Some(out)
}

fn tidy(message: Message) -> Message {
    let short = |text: &str| text.chars().take(LONGEST).collect::<String>();
    let body = short(&message.body);
    let words: Vec<_> = body
        .split(is_space)
        .filter(|word| !word.is_empty())
        .collect();
    Message {
        body: words.join(" "),
        nickname: short(&message.nickname),
        peer: message.peer,
    }
}

impl<T: Lettering> Toasts<T> {
    pub fn new(font: T, duration: f64) -> Self {
        Self {
            font,
            duration,
            messages: Vec::new(),
            shown: None,
        }
    }

    pub fn feed(&mut self, now: f64, notices: Option<&mut VecDeque<Message>>) {
        let Some(notices) = notices else {
            self.messages.clear();
            return;
        };
        self.messages.retain(|(deadline, _)| now < *deadline);
        for message in notices.drain(..) {
            self.messages.retain(|(_, kept)| kept.peer != message.peer);
            self.messages.push((now + self.duration, tidy(message)));
        }
    }

    pub fn latest(&self) -> impl Iterator<Item = &Message> {
        let newest = self.messages.iter().rev();
        newest.map(|(_, message)| message).take(MOST)
    }

    pub fn show(&mut self, screen: &mut Screen, reply: bool, group: bool) -> &[Zone] {
        let size = (screen.width as i32, (screen.height as i32).min(192));
        let same = self.shown.as_ref().is_some_and(|(key, _)| {
            key.size == size
                && (key.reply, key.group) == (reply, group)
                && self.latest().eq(&key.messages)
        });
        if !same {
            let messages: Vec<_> = self.latest().cloned().collect();
            let drawn = draw_bubbles(&messages, size, (reply, group), &self.font);
            let key = Key {
                messages,
                size,
                reply,
                group,
            };
            self.shown = Some((key, drawn.unwrap_or_default()));
        }
        let Some((_, found)) = &self.shown else {
            return &[];
        };
        overlay(screen, &found.sprite, found.x, found.y);
        &found.zones
    }
}
