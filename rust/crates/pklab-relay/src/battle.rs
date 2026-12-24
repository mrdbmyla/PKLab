use std::cell::{Cell, RefCell};
use std::collections::{BTreeSet, HashMap, VecDeque};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use tokio::sync::{Notify, Semaphore};
use tokio::time::timeout;

use crate::clock;
use crate::error::{refuse, Error, Result};
use crate::spectate::jpeg_size_ok;
use crate::text::{is_lower_hex, pokemon, text, token_link};
use crate::value::{loads, Dict, Value};

pub const VIDEO_LIMIT: usize = 96 * 1024;
const VIDEO_WIDTH: usize = 2560;
const VIDEO_HEIGHT: usize = 1440;
const REAUTH_GRACE: f64 = 10.0;
const BLOCK_READS: usize = 4;
const MOST: usize = 128;
const SEND: Duration = Duration::from_millis(900);
const TYPES: [&str; 18] = [
    "Normal", "Combat", "Vol", "Poison", "Sol", "Roche", "Insecte", "Spectre", "Acier", "Feu",
    "Eau", "Plante", "Electrik", "Psy", "Glace", "Dragon", "Tenebres", "Fee",
];
const STATUSES: [&str; 6] = ["slp", "frz", "tox", "psn", "brn", "par"];

#[derive(Clone, Debug, PartialEq)]
pub enum Message {
    Text(String),
    Binary(Vec<u8>),
}

#[derive(Debug)]
pub struct Closed;

#[allow(async_fn_in_trait)]
pub trait Socket {
    fn header(&self, name: &str) -> Vec<String>;
    async fn recv(&self) -> std::result::Result<Message, Closed>;
    async fn send(&self, message: Message) -> std::result::Result<(), Closed>;
    async fn close(&self, code: u16, reason: &str);
}

pub trait Access: Send + Sync + 'static {
    fn pair(&self, token: &str, link: &str) -> Result<(String, String)>;
    fn blocked_peers(&self, me: &str) -> Result<BTreeSet<String>>;
    fn chat_author(&self, player: &str) -> Result<Dict>;
    fn notice(&self, me: &str, peer: &str, identifier: i64) -> Result<Option<Dict>>;
}

pub enum End {
    Quiet,
    Crash,
}

impl From<Error> for End {
    fn from(error: Error) -> Self {
        match error {
            Error::Refused(_) | Error::Invalid => End::Quiet,
            Error::Storage(_) | Error::Crash(_) => End::Crash,
        }
    }
}

impl From<Closed> for End {
    fn from(_: Closed) -> Self {
        End::Quiet
    }
}

pub async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T> + Send + 'static,
) -> Result<T> {
    tokio::task::spawn_blocking(work)
        .await
        .unwrap_or(Err(Error::Crash("worker")))
}

fn battle_mon(value: &Value) -> Result<Dict> {
    let mut result = pokemon(value)?;
    let Some(value) = value.as_dict() else {
        return refuse("invalid");
    };
    if let (Some(hp), Some(most)) = (
        value.get("hpCur").int_in(0, 999),
        value.get("hpMax").int_in(1, 999),
    ) {
        if hp <= most {
            result.set("hpCur", hp);
            result.set("hpMax", most);
        }
    }
    for (key, allowed) in [
        ("type1", &TYPES[..]),
        ("type2", &TYPES[..]),
        ("status", &STATUSES[..]),
    ] {
        if let Some(detail) = value.get(key).as_str().filter(|d| allowed.contains(d)) {
            result.set(key, detail);
        }
    }
    if let Some(ability) = value.get("abilityId").int_in(1, 255) {
        result.set("abilityId", ability);
    }
    let nature = value.get("nature");
    let length = match nature {
        Value::Str(text) => text.chars().count(),
        Value::Odd(points) => points.len(),
        _ => 0,
    };
    if (1..=24).contains(&length) {
        result.set("nature", nature.clone());
    }
    for (key, limit) in [("moves", 1000), ("pp", 64), ("ppMaxMoves", 64)] {
        let list = value.get(key);
        let valid = list.as_list().is_some_and(|items| {
            items.len() <= 4 && items.iter().all(|item| item.int_in(0, limit).is_some())
        });
        if valid {
            result.set(key, list.clone());
        }
    }
    Ok(result)
}

pub fn video_frame_valid(frame: &[u8]) -> bool {
    if !frame.starts_with(b"RIFF") {
        return jpeg_size_ok(frame, VIDEO_WIDTH, VIDEO_HEIGHT);
    }
    let word = |at: usize| {
        frame
            .get(at..at + 4)
            .and_then(|bytes| bytes.try_into().ok())
            .map_or(0, u32::from_le_bytes)
    };
    if frame.len() < 25
        || &frame[8..16] != b"WEBPVP8L"
        || frame[20] != 0x2f
        || word(4) as usize + 8 != frame.len()
    {
        return false;
    }
    let size = word(21) as usize;
    let (width, height) = ((size & 16383) + 1, (size >> 14 & 16383) + 1);
    (16..=VIDEO_WIDTH).contains(&width) && (16..=VIDEO_HEIGHT).contains(&height)
}

pub struct Room {
    pub identifier: String,
    publishers: RefCell<Vec<Rc<VideoPeer>>>,
    viewers: RefCell<Vec<Rc<VideoPeer>>>,
    messages: RefCell<VecDeque<Dict>>,
    sent_at: RefCell<HashMap<String, f64>>,
    sequence: Cell<i64>,
}

fn join(list: &RefCell<Vec<Rc<VideoPeer>>>, stream: &Rc<VideoPeer>) {
    let mut list = list.borrow_mut();
    if !list.iter().any(|known| Rc::ptr_eq(known, stream)) {
        list.push(stream.clone());
    }
}

fn leave(list: &RefCell<Vec<Rc<VideoPeer>>>, stream: &Rc<VideoPeer>) {
    list.borrow_mut().retain(|known| !Rc::ptr_eq(known, stream));
}

fn same_room(a: &Option<Rc<Room>>, b: &Option<Rc<Room>>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => Rc::ptr_eq(a, b),
        (None, None) => true,
        _ => false,
    }
}

impl Room {
    pub fn new(identifier: &str) -> Rc<Self> {
        Rc::new(Self {
            identifier: identifier.to_string(),
            publishers: RefCell::default(),
            viewers: RefCell::default(),
            messages: RefCell::default(),
            sent_at: RefCell::default(),
            sequence: Cell::new(0),
        })
    }

    pub fn post(self: &Rc<Self>, me: &str, author: &Dict, body: &str, now: f64) -> Result<Dict> {
        {
            let mut sent = self.sent_at.borrow_mut();
            if now - sent.get(me).copied().unwrap_or(-10.0) < 0.65 {
                return refuse("slow_down");
            }
            sent.retain(|_, at| now - *at < 1.0);
            sent.insert(me.to_string(), now);
        }
        self.sequence.set(self.sequence.get() + 1);
        let message = author
            .clone()
            .with("sender", me)
            .with("body", body)
            .with("id", self.sequence.get())
            .with("at", clock::time());
        {
            let mut messages = self.messages.borrow_mut();
            if messages.len() >= 30 {
                messages.pop_front();
            }
            messages.push_back(message.clone());
        }
        let viewers = self.viewers.borrow();
        let publishers = self.publishers.borrow();
        for stream in viewers.iter().chain(publishers.iter()) {
            let concerned = {
                let state = stream.state.borrow();
                state.group_chat && !state.blocked.contains(me)
            };
            if concerned {
                stream.offer_chat(Some(self));
            }
        }
        Ok(message)
    }
}

#[derive(Default)]
pub struct PeerState {
    me: String,
    peer: String,
    publisher: bool,
    group_chat: bool,
    accepts_notices: bool,
    accepts_lossless: bool,
    active: Option<bool>,
    lossless: bool,
    closed: bool,
    team: Option<Value>,
    pending_team: Option<Value>,
    frame: Option<Vec<u8>>,
    notices: VecDeque<(String, Dict)>,
    acks: VecDeque<Dict>,
    pending_chat: Option<Dict>,
    chat_room: Option<Rc<Room>>,
    offered_room: Option<Rc<Room>>,
    offered_last: i64,
    room_alias: Option<String>,
    blocked: BTreeSet<String>,
    refresh_blocks: bool,
}

#[derive(Default)]
pub struct VideoPeer {
    state: RefCell<PeerState>,
    wake: Notify,
}

fn push_bounded<T>(queue: &mut VecDeque<T>, item: T, most: usize) {
    if queue.len() >= most {
        queue.pop_front();
    }
    queue.push_back(item);
}

fn masked(message: &Dict, me: &str) -> Dict {
    let sender = message.get("sender");
    let shown = if sender.equals_str(me) {
        sender.clone()
    } else {
        Value::Null
    };
    message.clone().with("sender", shown)
}

impl VideoPeer {
    pub fn new(state: PeerState) -> Rc<Self> {
        Rc::new(Self {
            state: RefCell::new(state),
            wake: Notify::new(),
        })
    }

    fn offer_group_notice(&self, message: &Dict) {
        let sender = message.get("sender").as_str().unwrap_or("");
        let shown = {
            let state = self.state.borrow();
            if state.blocked.contains(sender) {
                return;
            }
            masked(message, &state.me)
        };
        self.offer_notice(shown, sender);
    }

    fn apply_blocks(&self, blocked: BTreeSet<String>) {
        let room = {
            let mut state = self.state.borrow_mut();
            if blocked == state.blocked {
                return;
            }
            state.blocked = blocked;
            let PeerState {
                notices, blocked, ..
            } = &mut *state;
            notices.retain(|(origin, _)| !blocked.contains(origin));
            state.chat_room.clone().filter(|_| state.group_chat)
        };
        if let Some(room) = room {
            self.offer_chat(Some(&room));
        }
    }

    fn offer_chat(&self, room: Option<&Rc<Room>>) {
        let mut state = self.state.borrow_mut();
        let room = room.cloned();
        if !same_room(&room, &state.offered_room) {
            state.offered_room = room.clone();
            state.offered_last = 0;
            state.room_alias = None;
        }
        let mut messages: Vec<Dict> = match &room {
            Some(room) => room
                .messages
                .borrow()
                .iter()
                .filter(|message| {
                    !state
                        .blocked
                        .contains(message.get("sender").as_str().unwrap_or(""))
                })
                .map(|message| masked(message, &state.me))
                .collect(),
            None => Vec::new(),
        };
        let sequence = room.as_ref().map_or(0, |room| room.sequence.get());
        if let Some(last) = messages.last_mut() {
            let id = last.get("id").as_int().unwrap_or(0);
            state.offered_last = id.max(state.offered_last).max(sequence);
            last.set("id", state.offered_last);
        } else if sequence != 0
            && !state.publisher
            && (state.offered_last != 0 || state.room_alias.is_none())
        {
            state.offered_last = 0;
            state.room_alias = token_link().ok();
        }
        let name = room.map(|room| {
            state
                .room_alias
                .clone()
                .unwrap_or_else(|| room.identifier.clone())
        });
        state.pending_chat = Some(Dict::new().with("battle_chat", messages).with("room", name));
        self.wake.notify_one();
    }

    fn chat_room_matches(&self, identifier: &Value) -> bool {
        let state = self.state.borrow();
        let (Some(room), Some(identifier)) = (&state.chat_room, identifier.as_str()) else {
            return false;
        };
        identifier == room.identifier || state.room_alias.as_deref() == Some(identifier)
    }

    fn ack_chat(&self, nonce: &str, result: &str) {
        let ack = Dict::new().with("battle_ack", nonce).with("result", result);
        push_bounded(&mut self.state.borrow_mut().acks, ack, 16);
        self.wake.notify_one();
    }

    fn offer_notice(&self, message: Dict, origin: &str) {
        push_bounded(
            &mut self.state.borrow_mut().notices,
            (origin.to_string(), message),
            8,
        );
        self.wake.notify_one();
    }

    fn notify(&self, active: bool, lossless: bool) {
        let mut state = self.state.borrow_mut();
        if (state.active, state.lossless) != (Some(active), lossless) {
            state.active = Some(active);
            state.lossless = lossless;
            if !active {
                state.frame = None;
            }
            self.wake.notify_one();
        }
    }

    fn offer_team(&self, team: Value) {
        self.state.borrow_mut().pending_team = Some(team);
        self.wake.notify_one();
    }

    fn close(&self) {
        self.state.borrow_mut().closed = true;
        self.wake.notify_one();
    }

    fn take<T>(&self, pick: impl FnOnce(&mut PeerState) -> T) -> T {
        pick(&mut self.state.borrow_mut())
    }

    async fn write(&self, socket: &impl Socket, key: &str) -> std::result::Result<(), Closed> {
        let send = |message: Message| async {
            timeout(SEND, socket.send(message))
                .await
                .unwrap_or(Err(Closed))
        };
        let json = |dict: Dict| Message::Text(Value::Dict(dict).dumps());
        let mut last = None;
        loop {
            self.wake.notified().await;
            let (closed, active, lossless, frame) = self.take(|state| {
                (
                    state.closed,
                    state.active,
                    state.lossless,
                    state.frame.take(),
                )
            });
            if closed {
                return Ok(());
            }
            if last != Some((active, lossless)) {
                let mut status = Dict::new().with(key, active);
                if lossless {
                    status.set("lossless", true);
                }
                send(json(status)).await?;
                last = Some((active, lossless));
            }
            while let Some((_, message)) = self.take(|state| state.notices.pop_front()) {
                send(json(Dict::new().with("message", message))).await?;
            }
            if let Some(team) = self.take(|state| state.pending_team.take()) {
                send(json(Dict::new().with("team", team))).await?;
            }
            if let Some(chat) = self.take(|state| state.pending_chat.take()) {
                send(Message::Text(Value::Dict(chat).dumps_raw())).await?;
            }
            while let Some(ack) = self.take(|state| state.acks.pop_front()) {
                send(json(ack)).await?;
            }
            if let Some(frame) = frame {
                send(Message::Binary(frame)).await?;
            }
        }
    }
}

type Key = (String, String);
type Peers = RefCell<HashMap<Key, Rc<VideoPeer>>>;

pub struct BattleRelay {
    publishers: Peers,
    viewers: Peers,
    rooms: RefCell<HashMap<Key, Rc<Room>>>,
    block_version: Cell<u64>,
    clock: Box<dyn Fn() -> f64>,
}

impl Default for BattleRelay {
    fn default() -> Self {
        Self::with_clock(clock::monotonic)
    }
}

struct Call<'a, S, A> {
    socket: &'a S,
    store: &'a Arc<A>,
    admissions: &'a Semaphore,
    token: &'a str,
    key: Key,
    link: &'a str,
    needs_blocks: bool,
    stream: Rc<VideoPeer>,
    me: String,
    peer: String,
    publisher: bool,
}

impl BattleRelay {
    pub fn with_clock(clock: impl Fn() -> f64 + 'static) -> Self {
        Self {
            publishers: Peers::default(),
            viewers: Peers::default(),
            rooms: RefCell::default(),
            block_version: Cell::new(0),
            clock: Box::new(clock),
        }
    }

    pub fn blocks_changed(&self, me: &str, other: &str, blocked: bool) {
        self.block_version.set(self.block_version.get() + 1);
        let streams: Vec<Rc<VideoPeer>> = self
            .publishers
            .borrow()
            .values()
            .chain(self.viewers.borrow().values())
            .cloned()
            .collect();
        for stream in streams {
            let (owner, peer, mut known) =
                stream.take(|state| (state.me.clone(), state.peer.clone(), state.blocked.clone()));
            let target = if owner == me {
                other
            } else if owner == other {
                me
            } else {
                continue;
            };
            if blocked && peer == target {
                stream.close();
                continue;
            }
            if blocked {
                known.insert(target.to_string());
                stream.apply_blocks(known);
            }
            stream.take(|state| state.refresh_blocks = true);
        }
    }

    async fn read_access<A: Access>(
        &self,
        store: &Arc<A>,
        token: &str,
        link: &str,
        needs_blocks: bool,
    ) -> Result<(Key, Option<BTreeSet<String>>)> {
        let mut pair = Key::default();
        for _ in 0..BLOCK_READS {
            let version = self.block_version.get();
            let access = (store.clone(), token.to_string(), link.to_string());
            pair = blocking(move || access.0.pair(&access.1, &access.2)).await?;
            let blocked = if needs_blocks {
                let (store, me) = (store.clone(), pair.0.clone());
                blocking(move || store.blocked_peers(&me)).await?
            } else {
                BTreeSet::new()
            };
            if version == self.block_version.get() {
                return Ok((pair, Some(blocked)));
            }
        }
        Ok((pair, None))
    }

    fn attach_viewer(viewer: &Rc<VideoPeer>, room: Option<Rc<Room>>) {
        let previous = {
            let mut state = viewer.state.borrow_mut();
            if !state.group_chat || same_room(&state.chat_room, &room) {
                return;
            }
            std::mem::replace(&mut state.chat_room, room.clone())
        };
        if let Some(previous) = previous {
            leave(&previous.viewers, viewer);
        }
        if let Some(room) = &room {
            join(&room.viewers, viewer);
        }
        viewer.offer_chat(room.as_ref());
    }

    fn announce_room(
        &self,
        player: &str,
        stream: &Rc<VideoPeer>,
        viewer: Option<&Rc<VideoPeer>>,
        identifier: &Value,
    ) {
        let identifier = identifier.as_str().filter(|text| is_lower_hex(text, 32));
        let (Some(identifier), None) = (identifier, stream.take(|state| state.chat_room.clone()))
        else {
            return;
        };
        let room = self
            .rooms
            .borrow_mut()
            .entry((player.to_string(), identifier.to_string()))
            .or_insert_with(|| Room::new(identifier))
            .clone();
        join(&room.publishers, stream);
        stream.take(|state| state.chat_room = Some(room.clone()));
        if stream.state.borrow().group_chat {
            stream.offer_chat(Some(&room));
        }
        if let Some(viewer) = viewer {
            Self::attach_viewer(viewer, Some(room));
        }
    }

    fn sides(&self, publisher: bool) -> (&Peers, &Peers) {
        if publisher {
            (&self.publishers, &self.viewers)
        } else {
            (&self.viewers, &self.publishers)
        }
    }

    pub async fn handle<S: Socket, A: Access>(
        &self,
        socket: &S,
        store: &Arc<A>,
        admissions: &Semaphore,
        token: &str,
        link: &str,
        role: &str,
    ) -> std::result::Result<(), End> {
        let publisher = role == "publish";
        let permit = match admissions.try_acquire() {
            Ok(permit) if publisher || role == "watch" => permit,
            _ => {
                socket.close(1008, "Invalid battle role").await;
                return Ok(());
            }
        };
        let says = |name: &str, value: &str| socket.header(name) == [value];
        let group_chat = says("X-PKLab-Battle-Chat", "group");
        let accepts_notices = publisher && says("X-PKLab-Battle-Notifications", "chat");
        let needs_blocks = group_chat || accepts_notices;
        let access = self.read_access(store, token, link, needs_blocks).await;
        drop(permit);
        let ((me, peer), blocked) = match access {
            Ok((pair, Some(blocked))) => (pair, blocked),
            Ok((_, None)) => {
                socket.close(1013, "Battle relay busy").await;
                return Ok(());
            }
            Err(Error::Refused(_) | Error::Invalid) => {
                socket.close(1008, "Session unavailable").await;
                return Ok(());
            }
            Err(Error::Storage(error)) => {
                eprintln!("battle stream entry storage error: {error}");
                socket.close(1011, "Relay storage error").await;
                return Ok(());
            }
            Err(Error::Crash(_)) => return Err(End::Crash),
        };
        let fighter = if publisher { &me } else { &peer };
        let key = (link.to_string(), fighter.clone());
        let (own, other) = self.sides(publisher);
        if own.borrow().len() >= MOST && !own.borrow().contains_key(&key) {
            socket.close(1013, "Battle relay busy").await;
            return Ok(());
        }
        let accepts_lossless = !publisher && says("X-PKLab-Battle-Format", "webp");
        let stream = VideoPeer::new(PeerState {
            me: me.clone(),
            peer: peer.clone(),
            blocked,
            publisher,
            group_chat,
            accepts_notices,
            accepts_lossless,
            ..PeerState::default()
        });
        if let Some(replaced) = own.borrow_mut().insert(key.clone(), stream.clone()) {
            replaced.close();
        }
        let counterpart = other.borrow().get(&key).cloned();
        if let Some(counterpart) = &counterpart {
            if publisher {
                Self::attach_viewer(counterpart, None);
            }
            counterpart.notify(true, accepts_lossless);
            if !publisher {
                let (team, room) =
                    counterpart.take(|state| (state.team.clone(), state.chat_room.clone()));
                if let Some(team) = team {
                    stream.offer_team(team);
                }
                Self::attach_viewer(&stream, room);
            }
        }
        let lossless = publisher
            && counterpart
                .as_ref()
                .is_some_and(|viewer| viewer.state.borrow().accepts_lossless);
        stream.notify(counterpart.is_some(), lossless);
        drop(counterpart);
        let call = Call {
            socket,
            store,
            admissions,
            token,
            key,
            link,
            needs_blocks,
            stream,
            me,
            peer,
            publisher,
        };
        let word = if publisher { "watching" } else { "sharing" };
        let ended = tokio::select! {
            biased;
            ended = self.receive(&call) => ended,
            ended = call.stream.write(socket, word) => ended.map_err(End::from),
        };
        self.finish(&call);
        match ended {
            Err(End::Crash) => Err(End::Crash),
            _ => Ok(()),
        }
    }

    fn holds<S, A>(&self, call: &Call<S, A>) -> bool {
        self.sides(call.publisher)
            .0
            .borrow()
            .get(&call.key)
            .is_some_and(|current| Rc::ptr_eq(current, &call.stream))
    }

    fn counterpart<S, A>(&self, call: &Call<S, A>) -> Option<Rc<VideoPeer>> {
        self.sides(call.publisher)
            .1
            .borrow()
            .get(&call.key)
            .cloned()
    }

    fn finish<S, A>(&self, call: &Call<S, A>) {
        let stream = &call.stream;
        let room = stream.take(|state| state.chat_room.take());
        if self.holds(call) {
            self.sides(call.publisher).0.borrow_mut().remove(&call.key);
            if let Some(counterpart) = self.counterpart(call) {
                counterpart.notify(false, false);
                let shared = same_room(&counterpart.state.borrow().chat_room, &room);
                if call.publisher && shared {
                    Self::attach_viewer(&counterpart, None);
                }
            }
        }
        stream.take(|state| state.offered_room = None);
        let Some(room) = room else {
            return;
        };
        if call.publisher {
            leave(&room.publishers, stream);
            if room.publishers.borrow().is_empty() {
                self.rooms
                    .borrow_mut()
                    .remove(&(call.me.clone(), room.identifier.clone()));
            }
        } else {
            leave(&room.viewers, stream);
        }
    }

    async fn receive<S: Socket, A: Access>(
        &self,
        call: &Call<'_, S, A>,
    ) -> std::result::Result<(), End> {
        let Call {
            socket,
            store,
            stream,
            ..
        } = call;
        let start = (self.clock)();
        let mut check_at = start + 2.0;
        let mut last_auth = start;
        let mut last_frame = start;
        let mut credits = 6.0f64;
        let mut next_team = 0.0;
        let mut last_notice = 0;
        let mut author: Option<Dict> = None;
        loop {
            let message = match timeout(Duration::from_secs(1), socket.recv()).await {
                Ok(message) => Some(message?),
                Err(_) => None,
            };
            let now = (self.clock)();
            if now >= check_at || stream.state.borrow().refresh_blocks {
                match call.admissions.try_acquire() {
                    Err(_) => {
                        if now - last_auth > REAUTH_GRACE {
                            return Ok(());
                        }
                        check_at = now + 0.5;
                    }
                    Ok(permit) => {
                        stream.take(|state| state.refresh_blocks = false);
                        let access = self
                            .read_access(store, call.token, call.link, call.needs_blocks)
                            .await;
                        drop(permit);
                        let ((me, peer), blocked) = match access {
                            Err(Error::Storage(error)) => {
                                eprintln!("battle stream refresh storage error: {error}");
                                stream.close();
                                socket.close(1011, "Relay storage error").await;
                                return Ok(());
                            }
                            access => access?,
                        };
                        if me != call.me || peer != call.peer {
                            return Ok(());
                        }
                        last_auth = now;
                        match blocked {
                            None => stream.take(|state| state.refresh_blocks = true),
                            Some(blocked) if call.needs_blocks => stream.apply_blocks(blocked),
                            Some(_) => {}
                        }
                        check_at = now + 2.0;
                    }
                }
            }
            let frame = match message {
                None => continue,
                Some(Message::Text(message)) if message.chars().count() <= 6500 => {
                    let Value::Dict(payload) = loads(&message)? else {
                        return Err(End::Quiet);
                    };
                    let nonce = payload
                        .get("nonce")
                        .as_str()
                        .filter(|nonce| is_lower_hex(nonce, 16));
                    if let (true, Some(nonce)) = (
                        payload.has("group") && stream.state.borrow().group_chat,
                        nonce,
                    ) {
                        match self.group_message(call, &payload, &mut author).await {
                            Ok(()) => stream.ack_chat(nonce, "sent"),
                            Err((Error::Refused(reason), true)) => stream.ack_chat(nonce, &reason),
                            Err((error, _)) => return Err(error.into()),
                        }
                    } else if call.publisher {
                        if message.chars().count() <= 3072 && now >= next_team {
                            self.share_team(call, &payload)?;
                            next_team = now + 0.45;
                            if let (true, Some(room)) = (self.holds(call), payload.find("room")) {
                                self.announce_room(
                                    &call.me,
                                    stream,
                                    self.counterpart(call).as_ref(),
                                    room,
                                );
                            }
                            if let Some(viewer) = self.counterpart(call) {
                                if let Some(team) = stream.take(|state| state.team.clone()) {
                                    viewer.offer_team(team);
                                }
                            }
                        }
                    } else if let Some(sent) = self
                        .relay_notice(call, payload.get("chat"), last_notice)
                        .await?
                    {
                        last_notice = sent;
                    }
                    continue;
                }
                Some(Message::Binary(frame)) if call.publisher && frame.len() <= VIDEO_LIMIT => {
                    frame
                }
                Some(_) => {
                    socket.close(1008, "Invalid video frame").await;
                    return Ok(());
                }
            };
            credits = 6f64.min(credits + (now - last_frame) * 64.0);
            last_frame = now;
            if credits < 1.0 {
                continue;
            }
            credits -= 1.0;
            if !video_frame_valid(&frame) {
                socket.close(1008, "Invalid video frame").await;
                return Ok(());
            }
            if let Some(viewer) = self.counterpart(call) {
                if viewer.state.borrow().accepts_lossless || !frame.starts_with(b"RIFF") {
                    viewer.take(|state| state.frame = Some(frame));
                    viewer.wake.notify_one();
                }
            }
        }
    }

    fn share_team<S, A>(&self, call: &Call<S, A>, payload: &Dict) -> Result<()> {
        let team = payload
            .get("team")
            .as_list()
            .filter(|team| team.len() <= 6)
            .ok_or(Error::Invalid)?
            .iter()
            .map(battle_mon)
            .collect::<Result<Vec<_>>>()?;
        call.stream.take(|state| state.team = Some(team.into()));
        Ok(())
    }

    async fn group_message<S: Socket, A: Access>(
        &self,
        call: &Call<'_, S, A>,
        payload: &Dict,
        author: &mut Option<Dict>,
    ) -> std::result::Result<(), (Error, bool)> {
        let refused = || (Error::Refused("battle_group_unavailable".into()), true);
        let stream = &call.stream;
        let room = stream.take(|state| state.chat_room.clone());
        if !stream.chat_room_matches(payload.get("room")) {
            return Err(refused());
        }
        let room = room.ok_or_else(refused)?;
        let body = text(payload.get("group"), 500).map_err(|error| (error, true))?;
        let known = match author {
            Some(known) => known,
            None => {
                let (store, me) = (call.store.clone(), call.me.clone());
                let found = blocking(move || store.chat_author(&me))
                    .await
                    .map_err(|error| match error {
                        Error::Storage(error) => {
                            eprintln!("battle chat author storage error: {error}");
                            refused()
                        }
                        error => (error, false),
                    })?;
                author.insert(found)
            }
        };
        let fighter = if call.publisher {
            Some(stream.clone())
        } else {
            self.counterpart(call)
        };
        let fighter = fighter
            .filter(|fighter| {
                let current = &fighter.state.borrow().chat_room;
                self.holds(call) && same_room(current, &Some(room.clone()))
            })
            .ok_or_else(refused)?;
        let notice = room
            .post(&call.me, known, &body, (self.clock)())
            .map_err(|error| (error, true))?;
        if !call.publisher && fighter.state.borrow().accepts_notices {
            fighter.offer_group_notice(&notice);
        }
        Ok(())
    }

    async fn relay_notice<S: Socket, A: Access>(
        &self,
        call: &Call<'_, S, A>,
        identifier: &Value,
        last: i64,
    ) -> Result<Option<i64>> {
        let listener = || {
            self.counterpart(call)
                .filter(|fighter| fighter.state.borrow().accepts_notices)
        };
        let Some(identifier) = identifier.as_int().filter(|identifier| *identifier > last) else {
            return Ok(None);
        };
        if listener().is_none() {
            return Ok(None);
        }
        let (store, me, peer) = (call.store.clone(), call.me.clone(), call.peer.clone());
        let notice = match blocking(move || store.notice(&me, &peer, identifier)).await {
            Err(Error::Storage(error)) => {
                eprintln!("battle notice storage error: {error}");
                None
            }
            notice => notice?,
        };
        if let (Some(notice), true, Some(fighter)) = (notice, self.holds(call), listener()) {
            fighter.offer_notice(notice, &call.me);
            return Ok(Some(identifier));
        }
        Ok(None)
    }
}

#[cfg(test)]
mod tests;
