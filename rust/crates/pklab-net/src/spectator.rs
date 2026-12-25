use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use pklab_wire::error::{refuse, Error, Result};
use pklab_wire::text::{hex, random, text};
use pklab_wire::value::{loads, Dict, Value};
use pklab_wire::ws::{Message, Socket, WebSocket};
use tokio::sync::watch;
use tokio::time::timeout;

use crate::battle::{json, nonce, wait_while, BattleViewer, Frame};
use crate::client::{lock, SocialClient};
use crate::ws::run_local;

const VIDEO_INTERVAL: Duration = Duration::from_nanos(1_000_000_000 / 30);
const TEAM_INTERVAL: Duration = Duration::from_millis(550);
const NOTICES: usize = 8;

#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    pub peer: String,
    pub id: String,
    pub watched: bool,
}

pub trait Stage: Send + Sync {
    fn links(&self) -> Vec<Link>;
    fn battle(&self) -> Option<u64>;
    fn team(&self) -> Vec<Dict>;
    fn frame(&self, lossless: bool, restarted: bool) -> Option<Vec<u8>>;
}

#[derive(Default)]
struct Shared {
    closed: bool,
    marker: Option<u64>,
    room: Option<String>,
    messages: Value,
    channels: HashSet<String>,
    outbox: VecDeque<(String, String)>,
    results: HashMap<String, Value>,
    receivers: HashSet<String>,
    lossless: HashSet<String>,
    notices: VecDeque<Dict>,
    latest: Option<(u64, u64, Frame)>,
    sequence: u64,
}

struct Common {
    client: Arc<SocialClient>,
    stage: Arc<dyn Stage>,
    shared: Mutex<Shared>,
    frames: Condvar,
    changed: watch::Sender<u64>,
}

#[derive(Default)]
struct Watching {
    viewer: Option<Arc<BattleViewer>>,
    order: i64,
    pending: HashMap<String, VecDeque<(Instant, Value)>>,
}

#[derive(Default)]
struct Workers {
    publishers: HashMap<String, JoinHandle<()>>,
    capture: Option<JoinHandle<()>>,
    next_sync: Option<Instant>,
}

pub struct BattleSpectator {
    common: Arc<Common>,
    watching: Mutex<Watching>,
    workers: Mutex<Workers>,
}

struct Share {
    peer: String,
    link: String,
    marker: u64,
    room: String,
}

fn last_id(messages: &Value) -> i64 {
    let last = messages.as_list().and_then(<[Value]>::last);
    last.and_then(Value::as_dict)
        .and_then(|message| message.get("id").as_int())
        .unwrap_or(0)
}

impl Common {
    fn notify(&self) {
        self.frames.notify_all();
        self.changed.send_modify(|version| *version += 1);
    }

    fn capture(&self, marker: u64) {
        let mut deadline = Instant::now();
        let mut previous: Option<Vec<u8>> = None;
        let mut restarted = true;
        loop {
            if self.stage.battle() != Some(marker) {
                return;
            }
            let lossless = {
                let mut shared = lock(&self.shared);
                if shared.closed {
                    return;
                }
                if shared.receivers.is_empty() {
                    shared.latest = None;
                    previous = None;
                    restarted = true;
                    let pause = Duration::from_millis(200);
                    drop(wait_while(&self.frames, shared, pause, |shared| {
                        !shared.closed && shared.receivers.is_empty()
                    }));
                    continue;
                }
                shared.receivers == shared.lossless
            };
            std::thread::sleep(deadline.saturating_duration_since(Instant::now()));
            if lock(&self.shared).closed || self.stage.battle() != Some(marker) {
                return;
            }
            deadline = Instant::now() + VIDEO_INTERVAL;
            let frame = self.stage.frame(lossless, restarted);
            restarted = false;
            if let Some(frame) = frame.filter(|frame| Some(frame) != previous.as_ref()) {
                let mut shared = lock(&self.shared);
                if !shared.receivers.is_empty() {
                    shared.sequence += 1;
                    shared.latest = Some((marker, shared.sequence, frame.as_slice().into()));
                    previous = Some(frame);
                    self.notify();
                }
            }
        }
    }

    fn active(&self, share: &Share) -> bool {
        !lock(&self.shared).closed
            && self.stage.battle() == Some(share.marker)
            && self
                .stage
                .links()
                .iter()
                .any(|link| link.peer == share.peer && link.id == share.link && link.watched)
    }

    fn status(&self, share: &Share, text: &str) -> Option<Option<(bool, bool)>> {
        let status = loads(text).ok()?;
        let status = status.as_dict()?;
        let mut shared = lock(&self.shared);
        if status.get("message").truthy() {
            let message = status.get("message").as_dict()?.clone();
            if shared.notices.len() == NOTICES {
                shared.notices.pop_front();
            }
            let peer = share.peer.as_str();
            shared.notices.push_back(message.with("peer", peer));
        } else if let Some(messages) = status.find("battle_chat") {
            let room = status.get("room").as_str();
            if room == Some(&share.room) && shared.room.as_deref() == room {
                shared.channels.insert(share.link.clone());
                if last_id(messages) >= last_id(&shared.messages) {
                    shared.messages = messages.clone();
                }
            }
        } else if let Some(mark) = status.find("battle_ack") {
            if shared.room.as_deref() == Some(&share.room) {
                if let Some(result) = mark.as_str().and_then(|mark| shared.results.get_mut(mark)) {
                    *result = status.find("result")?.clone();
                    self.notify();
                }
            }
        } else if let Some(watching) = status.find("watching") {
            let (watching, lossless) = (watching.truthy(), status.get("lossless").is_true());
            let put = |set: &mut HashSet<String>, wanted: bool| {
                if wanted {
                    set.insert(share.link.clone());
                } else {
                    set.remove(&share.link);
                }
            };
            put(&mut shared.receivers, watching);
            put(&mut shared.lossless, watching && lossless);
            self.notify();
            return Some(Some((watching, lossless)));
        }
        Some(None)
    }

    fn outgoing(&self, share: &Share) -> Vec<(String, String)> {
        let mut shared = lock(&self.shared);
        if shared.room.as_deref() != Some(&share.room) || !shared.channels.contains(&share.link) {
            return Vec::new();
        }
        let mut waiting = std::mem::take(&mut shared.outbox);
        waiting.retain(|(nonce, _)| shared.results.contains_key(nonce));
        waiting.into()
    }

    fn fresh(&self, share: &Share, sequence: Option<u64>) -> Option<(u64, Frame)> {
        let shared = lock(&self.shared);
        let (marker, number, frame) = shared.latest.as_ref()?;
        (*marker == share.marker && Some(*number) != sequence).then(|| (*number, frame.clone()))
    }

    async fn share(&self, socket: &WebSocket, share: &Share) -> Option<()> {
        let hello = Dict::new()
            .with("team", self.stage.team())
            .with("room", share.room.as_str());
        socket.send(json(hello)).await.ok()?;
        let mut changed = self.changed.subscribe();
        let (mut watching, mut lossless) = (false, false);
        let mut sequence = None;
        let mut previous_team = None;
        let mut next_team = Instant::now();
        while self.active(share) {
            let wait = if !watching {
                Duration::from_millis(200)
            } else if self.fresh(share, sequence).is_some() {
                Duration::ZERO
            } else {
                Duration::from_millis(50)
            };
            let received = tokio::select! {
                biased;
                received = timeout(wait, socket.recv()) => received.ok(),
                _ = changed.changed(), if watching => None,
            };
            if let Some(received) = received {
                let Message::Text(status) = received.ok()? else {
                    return None;
                };
                if let Some(state) = self.status(share, &status)? {
                    (watching, lossless) = state;
                    if watching {
                        sequence = None;
                    }
                }
            }
            for (nonce, body) in self.outgoing(share) {
                let group = Dict::new()
                    .with("group", body)
                    .with("room", share.room.as_str())
                    .with("nonce", nonce);
                socket.send(json(group)).await.ok()?;
            }
            if !watching {
                continue;
            }
            if Instant::now() >= next_team {
                let team = Value::from(self.stage.team()).dumps();
                if previous_team.as_ref() != Some(&team) {
                    let text = format!("{{\"team\": {team}}}");
                    socket.send(Message::Text(text)).await.ok()?;
                    previous_team = Some(team);
                }
                next_team = Instant::now() + TEAM_INTERVAL;
            }
            if let Some((number, frame)) = self.fresh(share, sequence) {
                if self.active(share) {
                    sequence = Some(number);
                    if lossless || !frame.starts_with(b"RIFF") {
                        socket.send(Message::Binary(frame.to_vec())).await.ok()?;
                    }
                }
            }
        }
        Some(())
    }

    fn publish(&self, share: &Share) {
        let connection = self.client.coop_battle_connection(&share.link, "publish");
        if let Ok(connection) = connection {
            let _ = run_local(async {
                if let Ok(socket) = connection.open().await {
                    let shared = self.share(&socket, share).await;
                    socket.close(crate::stream::ending(shared), "").await;
                }
            });
        }
        let mut shared = lock(&self.shared);
        shared.receivers.remove(&share.link);
        shared.lossless.remove(&share.link);
        if shared.room.as_deref() == Some(&share.room) {
            shared.channels.remove(&share.link);
        }
        self.notify();
    }
}

fn spawn(name: &str, work: impl FnOnce() + Send + 'static) -> Option<JoinHandle<()>> {
    std::thread::Builder::new()
        .name(name.into())
        .spawn(work)
        .ok()
}

impl BattleSpectator {
    pub fn new(client: Arc<SocialClient>, stage: Arc<dyn Stage>) -> Self {
        Self {
            common: Arc::new(Common {
                client,
                stage,
                shared: Mutex::default(),
                frames: Condvar::new(),
                changed: watch::Sender::new(0),
            }),
            watching: Mutex::default(),
            workers: Mutex::default(),
        }
    }

    pub fn sync(&self) -> Result<()> {
        let mut workers = lock(&self.workers);
        let now = Instant::now();
        if self.closed() || workers.next_sync.is_some_and(|next| now < next) {
            return Ok(());
        }
        workers.next_sync = Some(now + Duration::from_millis(500));
        workers.publishers.retain(|_, worker| !worker.is_finished());
        let Some(marker) = self.common.stage.battle() else {
            return Ok(());
        };
        if workers.capture.as_ref().is_none_or(JoinHandle::is_finished) {
            let common = self.common.clone();
            workers.capture = spawn("pklab-battle-capture", move || {
                common.capture(marker);
                lock(&common.shared).latest = None;
                common.notify();
            });
        }
        let room = {
            let mut shared = lock(&self.common.shared);
            if shared.marker != Some(marker) {
                shared.marker = Some(marker);
                shared.room = Some(hex(&random::<16>()?));
                shared.messages = Value::List(Vec::new());
                shared.channels.clear();
                shared.outbox.clear();
                self.common.notify();
            }
            shared.room.clone().unwrap_or_default()
        };
        for link in self.common.stage.links() {
            if !link.watched || workers.publishers.contains_key(&link.id) {
                continue;
            }
            let share = Share {
                peer: link.peer,
                link: link.id.clone(),
                marker,
                room: room.clone(),
            };
            let common = self.common.clone();
            let worker = spawn("pklab-battle-share", move || common.publish(&share));
            if let Some(worker) = worker {
                workers.publishers.insert(link.id, worker);
            }
        }
        Ok(())
    }

    pub fn closed(&self) -> bool {
        lock(&self.common.shared).closed
    }

    pub fn watched_peer(&self) -> Option<String> {
        let viewer = lock(&self.watching).viewer.clone()?;
        if viewer.closed() {
            return None;
        }
        let links = self.common.stage.links().into_iter();
        links
            .filter(|link| link.id == viewer.link)
            .map(|link| link.peer)
            .next()
    }

    pub fn viewer(&self) -> Option<Arc<BattleViewer>> {
        lock(&self.watching).viewer.clone()
    }

    pub fn close(&self) {
        lock(&self.common.shared).closed = true;
        self.common.notify();
        if let Some(viewer) = lock(&self.watching).viewer.take() {
            viewer.close();
        }
    }

    pub fn take_notices(&self) -> Vec<Dict> {
        std::mem::take(&mut lock(&self.common.shared).notices).into()
    }

    pub fn room_chat_available(&self) -> bool {
        !lock(&self.common.shared).channels.is_empty()
    }

    pub fn room_chat(&self, body: Option<&Value>) -> Result<Dict> {
        let body = body.map(|body| text(body, 500)).transpose()?;
        let battle = self.common.stage.battle();
        let mut shared = lock(&self.common.shared);
        if shared.closed || shared.channels.is_empty() || battle != shared.marker {
            return refuse("battle_group_unavailable");
        }
        if let Some(body) = body {
            let nonce = nonce()?;
            let room = shared.room.clone();
            shared.results.insert(nonce.clone(), Value::Null);
            shared.outbox.push_back((nonce.clone(), body));
            self.common.notify();
            let limit = Duration::from_millis(2500);
            shared = wait_while(&self.common.frames, shared, limit, |shared| {
                !shared.closed
                    && shared.room == room
                    && shared.results.get(&nonce).is_some_and(Value::is_null)
            });
            match shared.results.remove(&nonce) {
                Some(Value::Str(result)) if result == "sent" => {}
                Some(Value::Str(result)) if !result.is_empty() => {
                    return Err(Error::Refused(result.into()))
                }
                _ => return refuse("battle_group_unavailable"),
            }
        }
        Ok(Dict::new().with("messages", shared.messages.clone()))
    }

    pub fn notify_watched_player(&self, link: &str, identifier: Value) {
        let mut watching = lock(&self.watching);
        if let Some(viewer) = &watching.viewer {
            if viewer.link == link && !viewer.closed() {
                return viewer.notify_chat(identifier);
            }
        }
        let messages = watching.pending.entry(link.to_string()).or_default();
        if messages.len() == NOTICES {
            messages.pop_front();
        }
        messages.push_back((Instant::now(), identifier));
    }

    pub fn open_viewer(&self, peer: &str, order: Option<i64>) -> Result<Arc<BattleViewer>> {
        let links = self.common.stage.links().into_iter();
        let link = links
            .filter(|link| link.peer == peer)
            .map(|link| link.id)
            .next();
        let mut watching = lock(&self.watching);
        let Some(link) = link.filter(|_| !self.closed()) else {
            return refuse("spectate_unavailable");
        };
        if let Some(order) = order {
            if order <= watching.order {
                return refuse("spectate_unavailable");
            }
            watching.order = order;
        }
        if let Some(viewer) = watching.viewer.take() {
            viewer.close();
        }
        let (client, target) = (self.common.client.clone(), link.clone());
        let viewer = BattleViewer::new(
            move || client.coop_battle_connection(&target, "watch"),
            &link,
        );
        for (queued, identifier) in watching.pending.remove(&link).into_iter().flatten() {
            if queued.elapsed() < Duration::from_secs(10) {
                viewer.notify_chat(identifier);
            }
        }
        let viewer = Arc::new(viewer);
        watching.viewer = Some(viewer.clone());
        Ok(viewer)
    }
}

impl Drop for BattleSpectator {
    fn drop(&mut self) {
        self.close();
    }
}
