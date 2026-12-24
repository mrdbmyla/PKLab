use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use pklab_wire::clock;
use pklab_wire::error::{refuse, Error, Result};
use pklab_wire::text::{hex, random, text};
use pklab_wire::value::{loads, Dict, Value};
use pklab_wire::video::{battle_mon, VIDEO_LIMIT};
use pklab_wire::ws::{Limits, Message, Socket, WebSocket};
use rustls::ClientConfig;
use tokio::time::timeout;

use crate::client::lock;
use crate::net::Target;
use crate::ws::{run_local, Connection};

const WATCH: Duration = Duration::from_millis(2500);

pub fn battle_team_snapshot(snapshot: Option<&Dict>) -> Result<Vec<Dict>> {
    let Some(snapshot) = snapshot.filter(|snapshot| snapshot.get("game").truthy()) else {
        return Ok(Vec::new());
    };
    let updated = snapshot
        .find("updated")
        .map_or(Ok(0.0), |_| snapshot.float("updated"))?;
    if clock::time() - updated > 10.0 {
        return Ok(Vec::new());
    }
    let mons = snapshot.get("playerMons").as_list().unwrap_or(&[]).iter();
    Ok(mons
        .take(6)
        .filter_map(|mon| battle_mon(mon).ok())
        .collect())
}

pub fn battle_connection(
    endpoint: &str,
    token: &str,
    link: &str,
    role: &str,
    tls: Option<Arc<ClientConfig>>,
) -> Result<Connection> {
    let target = Target::parse(endpoint)
        .filter(|target| target.secure || target.loopback())
        .ok_or(Error::Crash("Insecure battle relay"))?;
    let extra = if role == "watch" {
        ("X-PKLab-Battle-Format", "webp".to_string())
    } else {
        ("X-PKLab-Battle-Notifications", "chat".to_string())
    };
    Ok(Connection {
        target,
        headers: vec![
            ("Authorization", format!("Bearer {token}")),
            ("X-PKLab-Coop", link.to_string()),
            ("X-PKLab-Battle", role.to_string()),
            ("X-PKLab-Battle-Chat", "group".to_string()),
            extra,
        ],
        limits: Limits {
            client: true,
            max_size: VIDEO_LIMIT,
            queue: (2, 0),
            write: (0, 0),
            ping_timeout: Duration::from_secs(20),
            close_timeout: Duration::from_millis(350),
        },
        open_timeout: Duration::from_secs(3),
        proxied: false,
        tls,
    })
}

pub fn nonce() -> Result<String> {
    Ok(hex(&random::<8>()?))
}

pub type Frame = Arc<[u8]>;

struct View {
    deadline: Instant,
    closed: bool,
    failed: bool,
    sharing: bool,
    seq: i64,
    team: Value,
    frame: Option<Frame>,
    notices: VecDeque<Value>,
    room: Value,
    messages: Value,
    outbox: VecDeque<(String, Value, String)>,
    results: HashMap<String, Value>,
}

struct Common {
    view: Mutex<View>,
    ready: Condvar,
}

pub struct BattleViewer {
    pub link: String,
    common: Arc<Common>,
}

#[derive(Debug)]
pub struct Pulled {
    pub seq: i64,
    pub frame: Option<Frame>,
    pub ended: bool,
}

pub fn wait_while<'a, T>(
    ready: &Condvar,
    guard: MutexGuard<'a, T>,
    limit: Duration,
    condition: impl FnMut(&mut T) -> bool,
) -> MutexGuard<'a, T> {
    ready
        .wait_timeout_while(guard, limit, condition)
        .unwrap_or_else(PoisonError::into_inner)
        .0
}

pub fn json(fields: Dict) -> Message {
    Message::Text(Value::from(fields).dumps())
}

impl View {
    fn take(&mut self, message: Message) -> Option<()> {
        let status = match message {
            Message::Binary(frame) => {
                if self.sharing {
                    self.seq += 1;
                    self.frame = Some(frame.into());
                }
                return Some(());
            }
            Message::Text(status) => loads(&status).ok()?,
        };
        let status = status.as_dict()?;
        if let Some(team) = status.find("team") {
            self.team = team.clone();
        } else if let Some(messages) = status.find("battle_chat") {
            self.room = status.get("room").clone();
            self.messages = messages.clone();
        } else if let Some(result) = status
            .get("battle_ack")
            .as_str()
            .and_then(|nonce| self.results.get_mut(nonce))
        {
            *result = status.find("result")?.clone();
        } else if let Some(sharing) = status.find("sharing") {
            self.sharing = sharing.truthy();
            if !self.sharing {
                self.frame = None;
                self.team = Value::List(Vec::new());
            }
        }
        Some(())
    }
}

impl Common {
    fn close(&self) {
        let mut view = lock(&self.view);
        view.closed = true;
        view.frame = None;
        view.sharing = false;
        self.ready.notify_all();
    }

    async fn follow(&self, socket: &WebSocket) -> Option<()> {
        loop {
            let (notices, outgoing) = {
                let mut view = lock(&self.view);
                if view.closed || Instant::now() >= view.deadline {
                    return Some(());
                }
                let notices = if view.sharing {
                    std::mem::take(&mut view.notices)
                } else {
                    VecDeque::new()
                };
                let mut outgoing = std::mem::take(&mut view.outbox);
                outgoing.retain(|(nonce, _, _)| view.results.contains_key(nonce));
                (notices, outgoing)
            };
            for (nonce, room, body) in outgoing {
                let group = Dict::new()
                    .with("group", body)
                    .with("room", room)
                    .with("nonce", nonce);
                socket.send(json(group)).await.ok()?;
            }
            for identifier in notices {
                let notice = Dict::new().with("chat", identifier);
                socket.send(json(notice)).await.ok()?;
            }
            let Ok(message) = timeout(Duration::from_millis(100), socket.recv()).await else {
                continue;
            };
            let taken = lock(&self.view).take(message.ok()?);
            taken?;
            self.ready.notify_all();
        }
    }

    async fn receive(&self, connection: Result<Connection>) -> Option<()> {
        let socket = connection.ok()?.open().await.ok()?;
        let followed = self.follow(&socket).await;
        socket.close(crate::stream::ending(followed), "").await;
        followed
    }
}

impl BattleViewer {
    pub fn new(
        connection: impl FnOnce() -> Result<Connection> + Send + 'static,
        link: &str,
    ) -> Self {
        let common = Arc::new(Common {
            view: Mutex::new(View {
                deadline: Instant::now() + WATCH,
                closed: false,
                failed: false,
                sharing: false,
                seq: -1,
                team: Value::List(Vec::new()),
                frame: None,
                notices: VecDeque::new(),
                room: Value::Null,
                messages: Value::List(Vec::new()),
                outbox: VecDeque::new(),
                results: HashMap::new(),
            }),
            ready: Condvar::new(),
        });
        let worker = common.clone();
        let started = std::thread::Builder::new()
            .name("pklab-battle-viewer".into())
            .spawn(move || {
                let connection = connection();
                let done = run_local(worker.receive(connection)).ok().flatten();
                if done.is_none() {
                    lock(&worker.view).failed = true;
                }
                worker.close();
            });
        if started.is_err() {
            lock(&common.view).failed = true;
            common.close();
        }
        Self {
            link: link.to_string(),
            common,
        }
    }

    pub fn pull(&self, seq: i64) -> Result<Pulled> {
        let mut view = lock(&self.common.view);
        view.deadline = Instant::now() + WATCH;
        let limit = Duration::from_millis(350);
        let view = wait_while(&self.common.ready, view, limit, |view| {
            !(view.closed
                || view.failed
                || !view.sharing && view.seq >= 0
                || view.frame.is_some() && view.seq != seq)
        });
        if view.failed {
            return Err(Error::Crash("Battle stream disconnected"));
        }
        let ended = view.closed || !view.sharing && view.seq >= 0;
        Ok(Pulled {
            seq: view.seq,
            frame: view.frame.clone().filter(|_| view.seq != seq && !ended),
            ended,
        })
    }

    pub fn close(&self) {
        self.common.close();
    }

    pub fn closed(&self) -> bool {
        lock(&self.common.view).closed
    }

    pub fn sharing(&self) -> bool {
        lock(&self.common.view).sharing
    }

    pub fn team(&self) -> Value {
        lock(&self.common.view).team.clone()
    }

    pub fn room(&self) -> (Value, Value) {
        let view = lock(&self.common.view);
        (view.room.clone(), view.messages.clone())
    }

    pub fn notify_chat(&self, identifier: Value) {
        let mut view = lock(&self.common.view);
        if !view.closed {
            if view.notices.len() == 8 {
                view.notices.pop_front();
            }
            view.notices.push_back(identifier);
        }
    }

    pub fn send_group(&self, body: &Value) -> Result<()> {
        let body = text(body, 500)?;
        let mut view = lock(&self.common.view);
        if !view.room.truthy() || !view.sharing || view.closed || view.results.len() >= 8 {
            return refuse("battle_group_unavailable");
        }
        let nonce = nonce()?;
        let room = view.room.clone();
        view.results.insert(nonce.clone(), Value::Null);
        view.outbox.push_back((nonce.clone(), room, body));
        let mut view = wait_while(&self.common.ready, view, WATCH, |view| {
            !view.closed && view.results.get(&nonce).is_some_and(Value::is_null)
        });
        match view.results.remove(&nonce) {
            Some(Value::Str(status)) if status == "sent" => Ok(()),
            Some(Value::Str(status)) if !status.is_empty() => Err(Error::Refused(status.into())),
            _ => refuse("battle_group_unavailable"),
        }
    }
}

impl Drop for BattleViewer {
    fn drop(&mut self) {
        self.close();
    }
}
