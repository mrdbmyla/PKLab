use std::collections::HashMap;

use pklab_wire::value::Dict;

use crate::dialogue::{Answer, Content, Dialogue, Request, View, BATTLE_GROUP, BATTLE_GROUP_LABEL};
use crate::talk::{name_of, nearby_partners, Friend, Pose};

pub type Keys = u8;
pub const A: Keys = 1;
pub const B: Keys = 2;
pub const UP: Keys = 4;
pub const DOWN: Keys = 8;
pub const LEFT: Keys = 16;
pub const RIGHT: Keys = 32;
pub const PAGE_UP: Keys = 64;
pub const PAGE_DOWN: Keys = 128;
const MOVES: [(Keys, isize); 4] = [(UP, -1), (DOWN, 1), (PAGE_UP, -4), (PAGE_DOWN, 4)];
const REPEATED: [Keys; 6] = [UP, DOWN, LEFT, RIGHT, PAGE_UP, PAGE_DOWN];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Press {
    Choose(usize),
    Previous,
    Next,
    Inert,
    Partner(String),
    Message(String),
    Reply(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Zone {
    pub area: [i32; 4],
    pub press: Press,
}

impl Zone {
    pub fn holds(&self, x: i32, y: i32) -> bool {
        let [x0, y0, x1, y1] = self.area;
        (x0..x1).contains(&x) && (y0..y1).contains(&y)
    }
}

#[derive(Clone, Debug, Default)]
pub struct Input<'a> {
    pub now: f64,
    pub visible: bool,
    pub focused: bool,
    pub in_battle: bool,
    pub may_lock: bool,
    pub may_chat: bool,
    pub keyboard: Keys,
    pub pad: Keys,
    pub game_a: bool,
    pub click: Option<(i32, i32)>,
    pub typed: &'a [char],
    pub local: Option<&'a Pose>,
    pub peers: &'a [(String, Option<Pose>)],
    pub friends: &'a [Friend],
    pub inbox_at: f64,
    pub unread: &'a [(String, i64)],
}

#[derive(Debug, Default)]
pub struct Output<'a> {
    pub screen: Option<&'a Content>,
    pub writing: bool,
    pub locked: bool,
    pub watch: Option<String>,
    pub notice: Option<(String, String)>,
}

#[derive(Default)]
pub struct Runtime {
    pub menu: Dialogue,
    pub zones: Vec<Zone>,
    anywhere: bool,
    click_peer: Option<String>,
    chat_peer: Option<String>,
    battle_peer: Option<String>,
    battle_reply: bool,
    battle_drafts: HashMap<String, String>,
    inbox: Option<u64>,
    next_inbox: f64,
    last: Keys,
    was_active: bool,
    focused: bool,
    writing: bool,
    repeats: [Option<f64>; REPEATED.len()],
}

impl Runtime {
    pub fn new(anywhere: bool) -> Self {
        Self {
            menu: Dialogue::new(),
            anywhere,
            ..Self::default()
        }
    }

    pub fn click(&mut self, peer: &str) {
        self.click_peer = Some(peer.to_string());
    }

    pub fn take_request(&mut self) -> Option<Request> {
        self.menu.take_request()
    }

    pub fn answer(&mut self, id: u64, result: Answer) {
        if self.inbox == Some(id) {
            self.inbox = None;
        } else {
            self.menu.answer(id, result);
        }
    }

    pub fn press_at(&mut self, x: i32, y: i32) {
        let found = self.zones.iter().rev().find(|zone| zone.holds(x, y));
        if let Some(press) = found.map(|zone| zone.press.clone()) {
            self.press(press);
        }
    }

    pub fn press(&mut self, press: Press) {
        match press {
            Press::Choose(row) => self.menu.choose(Some(row)),
            Press::Previous => self.menu.scroll(-4),
            Press::Next => self.menu.scroll(4),
            Press::Inert => {}
            Press::Partner(peer) => self.click_peer = Some(peer),
            Press::Message(peer) => self.chat_peer = Some(peer),
            Press::Reply(peer) => self.battle_peer = Some(peer),
        }
    }

    fn poll_inbox(&mut self, input: &Input) {
        if !input.friends.is_empty()
            && self.inbox.is_none()
            && input.now - input.inbox_at >= 6.0
            && input.now >= self.next_inbox
        {
            self.next_inbox = input.now + 5.0;
            self.inbox = Some(self.menu.ask("chat_inbox", None, Dict::new()));
        }
    }

    fn commands(&self, input: &Input, active: bool) -> Keys {
        let typing = self.menu.view() == View::Compose;
        let hidden = if typing { A | B } else { 0 };
        let keyboard = if active { input.keyboard & !hidden } else { 0 };
        let game = if input.game_a && !active { A } else { 0 };
        input.pad | keyboard | game
    }

    fn pressed(&mut self, now: f64, current: Keys, active: bool, focused: bool) -> Keys {
        let stable = active == self.was_active && self.focused && focused;
        let mut pressed = if stable { current & !self.last } else { 0 };
        for (key, repeat) in REPEATED.iter().zip(&mut self.repeats) {
            if !active || current & key == 0 {
                *repeat = None;
            } else if !stable || pressed & key != 0 {
                *repeat = Some(now + 0.32);
            } else if repeat.is_some_and(|at| now >= at) {
                pressed |= key;
                *repeat = Some(now + 0.095);
            }
        }
        self.last = current;
        self.was_active = active;
        self.focused = focused;
        pressed
    }

    fn reply(&mut self, friends: &[Friend]) {
        let peer = self.battle_peer.take();
        self.click_peer = None;
        self.chat_peer = None;
        if !self.battle_reply && self.menu.active().is_some() {
            self.menu.close();
        }
        let Some(peer) = peer else {
            return;
        };
        let group = peer == BATTLE_GROUP;
        let label = group.then_some(BATTLE_GROUP_LABEL);
        let Some(name) = label.or_else(|| name_of(friends, &peer)) else {
            return;
        };
        let current = self.menu.active().map(|(peer, _)| peer.clone());
        if let Some(current) = &current {
            let draft = self.menu.draft().to_string();
            self.battle_drafts.insert(current.clone(), draft);
        }
        if current.as_ref() != Some(&peer) {
            let friend = (peer.clone(), name.to_string());
            self.battle_reply = self.menu.open(friend, None, true);
            if let Some(draft) = self.battle_drafts.get(&peer).filter(|_| self.battle_reply) {
                self.menu.resume(draft.clone());
            }
        }
        if self.battle_reply && !group {
            self.menu.compose();
        }
    }

    fn approach(&mut self, input: &Input, pressed: Keys) -> Option<String> {
        let clicked = self.click_peer.take();
        let friend = |peer: String| {
            let name = name_of(input.friends, &peer)?.to_string();
            Some((peer, name))
        };
        let chat = self.chat_peer.take().and_then(friend);
        if let Some(friend) = clicked.clone().and_then(friend) {
            if let Some(trade) = self.menu.invitation(&friend.0).cloned() {
                self.menu.open(friend, Some(trade), false);
                return None;
            }
        }
        if self.was_active {
            if input.focused {
                self.drive(pressed);
            }
        } else if let Some(friend) = chat {
            self.menu.open(friend, None, true);
        } else if !input.focused {
            return None;
        } else if let Some(clicked) = clicked {
            if let Some(friend) = self.reached(input, clicked) {
                self.menu.open(friend, None, false);
            }
        } else if pressed & A != 0 {
            let near = nearby_partners(input.local, input.peers, input.friends, true);
            let friend = near.into_iter().next()?;
            let pose = input.peers.iter().find(|(peer, _)| *peer == friend.0);
            if pose.is_some_and(|(_, pose)| pose.as_ref().is_some_and(|pose| pose.battle)) {
                return Some(friend.0);
            }
            let trade = self.menu.invitation(&friend.0).cloned();
            self.menu.open(friend, trade, false);
        }
        None
    }

    fn reached(&self, input: &Input, clicked: String) -> Option<Friend> {
        if self.anywhere {
            let name = name_of(input.friends, &clicked)?.to_string();
            return (!name.is_empty()).then_some((clicked, name));
        }
        let mut peers = input.peers.iter().filter(|(peer, _)| *peer == clicked);
        let peer = std::slice::from_ref(peers.next()?);
        nearby_partners(input.local, peer, input.friends, false)
            .into_iter()
            .next()
    }

    fn drive(&mut self, pressed: Keys) {
        let side = if pressed & RIGHT != 0 { 1 } else { -1 };
        if pressed & B != 0 {
            self.menu.back();
        } else if pressed & A != 0 {
            self.menu.choose(None);
        } else if pressed & (LEFT | RIGHT) == 0 || !self.menu.nudge(side) {
            let moved = MOVES.iter().find(|(key, _)| pressed & key != 0);
            if let Some((_, step)) = moved {
                self.menu.scroll(*step);
            }
        }
    }

    pub fn step(&mut self, input: &Input) -> Output<'_> {
        self.menu.may_lock = input.may_lock;
        self.menu.may_chat = input.may_chat;
        if let Some((x, y)) = input.click {
            self.press_at(x, y);
        }
        if std::mem::take(&mut self.writing) {
            for &letter in input.typed {
                self.menu.type_character(letter);
            }
        }
        if !input.visible {
            if self.menu.active().is_some() {
                self.menu.close();
            }
            self.last = 0;
            self.focused = false;
            self.repeats = Default::default();
            return Output::default();
        }
        if input.in_battle {
            self.reply(input.friends);
            if self.menu.active().is_none() {
                self.battle_reply = false;
                self.focused = false;
                return Output::default();
            }
        } else {
            self.battle_peer = None;
            if std::mem::take(&mut self.battle_reply) {
                self.menu.close();
            }
            self.battle_drafts.clear();
            self.poll_inbox(input);
        }
        let active = self.menu.active().is_some();
        let current = if input.focused {
            self.commands(input, active)
        } else {
            0
        };
        let pressed = self.pressed(input.now, current, active, input.focused);
        let watch = self.approach(input, pressed);
        let around = if input.in_battle { &[] } else { input.friends };
        self.menu.tick(input.now, around);
        let locked = self.menu.active().is_some();
        self.writing = locked && self.menu.view() == View::Compose;
        let unread = |peer: &str| {
            let count = input.unread.iter().find(|(found, _)| found == peer);
            count.is_some_and(|(_, count)| *count > 0)
        };
        let waiting = input.friends.iter().find(|(peer, _)| unread(peer));
        let notice = waiting
            .filter(|_| !locked && !input.in_battle)
            .map(|(peer, name)| (peer.clone(), format!("Message · {name}")));
        Output {
            screen: self.menu.screen(),
            writing: self.writing,
            locked,
            watch,
            notice,
        }
    }
}
