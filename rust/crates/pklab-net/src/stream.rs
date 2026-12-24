use std::sync::{Arc, Mutex};
use std::time::Duration;

use pklab_wire::error::{Error, Result};
use pklab_wire::value::{loads, loads_bytes, Dict, Value};
use pklab_wire::ws::{Limits, Message, Socket, WebSocket};
use rustls::ClientConfig;
use tokio::sync::{watch, Notify};
use tokio::time::{sleep, timeout};

use crate::client::lock;
use crate::net::Target;
use crate::ws::{run_local, Connection};

pub const PACKET_BYTES: usize = 53;
const SEND: Duration = Duration::from_millis(1500);
const FIRST_DELAY: Duration = Duration::from_millis(400);
const LAST_DELAY: Duration = Duration::from_secs(4);

pub type Packet = [u8; PACKET_BYTES];

#[derive(Clone, Debug, PartialEq)]
pub struct Status {
    pub candidates: Vec<(String, u16)>,
    pub direct: bool,
}

impl Status {
    pub fn values(&self) -> Vec<Value> {
        self.candidates
            .iter()
            .map(|(address, port)| {
                Value::List(vec![address.as_str().into(), i64::from(*port).into()])
            })
            .collect()
    }
}

#[derive(Default)]
struct Shared {
    ready: bool,
    incoming: Option<Packet>,
    remote: Option<Dict>,
    latest: Option<(Option<Packet>, Status)>,
    generation: u64,
}

#[derive(Default)]
struct Common {
    shared: Mutex<Shared>,
    wake: Notify,
}

pub struct CoopStream {
    common: Arc<Common>,
    closed: watch::Sender<bool>,
    connection: Connection,
}

pub struct Exchanged {
    pub ready: bool,
    pub packet: Option<Packet>,
    pub status: Option<Dict>,
}

type Closed = watch::Receiver<bool>;

struct Ended(u16);

const NORMAL: u16 = 1000;
const FAILED: u16 = 1011;

fn status_ok(message: &str) -> std::result::Result<Option<Dict>, Ended> {
    let Value::Dict(status) = loads(message).map_err(|_| Ended(FAILED))? else {
        return Ok(None);
    };
    let sound = status
        .get("candidates")
        .as_list()
        .is_some_and(|candidates| candidates.len() <= 3)
        && matches!(status.get("direct"), Value::Bool(_));
    Ok(sound.then_some(status))
}

pub(crate) fn ending(outcome: Option<()>) -> u16 {
    outcome.map_or(FAILED, |()| NORMAL)
}

impl Common {
    async fn read(&self, socket: &WebSocket) -> Ended {
        loop {
            match socket.recv().await {
                Ok(Message::Binary(message)) => {
                    if let Ok(packet) = Packet::try_from(message) {
                        lock(&self.shared).incoming = Some(packet);
                    }
                }
                Ok(Message::Text(message)) => match status_ok(&message) {
                    Ok(None) => {}
                    Ok(status) => lock(&self.shared).remote = status,
                    Err(ended) => return ended,
                },
                Err(_) => return Ended(FAILED),
            }
        }
    }

    async fn send(socket: &WebSocket, message: Message) -> std::result::Result<(), Ended> {
        match timeout(SEND, socket.send(message)).await {
            Ok(Ok(())) => Ok(()),
            _ => Err(Ended(FAILED)),
        }
    }

    async fn write(&self, socket: &WebSocket) -> Ended {
        let mut previous = 0;
        let mut known = None;
        loop {
            let sample = {
                let shared = lock(&self.shared);
                (shared.generation != previous).then(|| {
                    previous = shared.generation;
                    shared.latest.clone()
                })
            };
            let Some(Some((packet, status))) = sample else {
                self.wake.notified().await;
                continue;
            };
            if known.as_ref() != Some(&status) {
                let text = Value::from(
                    Dict::new()
                        .with("candidates", status.values())
                        .with("direct", status.direct),
                );
                if let Err(ended) = Self::send(socket, Message::Text(text.dumps())).await {
                    return ended;
                }
                known = Some(status);
            }
            if let Some(packet) = packet {
                if let Err(ended) = Self::send(socket, Message::Binary(packet.to_vec())).await {
                    return ended;
                }
            }
        }
    }

    async fn session(&self, connection: &Connection, delay: &mut Duration, closed: &mut Closed) {
        let socket = tokio::select! {
            _ = closed.wait_for(|closed| *closed) => return,
            socket = connection.open() => match socket {
                Ok(socket) => socket,
                Err(_) => return,
            },
        };
        let code = tokio::select! {
            _ = closed.wait_for(|closed| *closed) => FAILED,
            code = self.talk(&socket, delay) => code,
        };
        socket.close(code, "").await;
    }

    async fn talk(&self, socket: &WebSocket, delay: &mut Duration) -> u16 {
        let first = timeout(Duration::from_secs(3), socket.recv()).await;
        let ready = match first {
            Ok(Ok(Message::Text(text))) => loads(&text).ok(),
            Ok(Ok(Message::Binary(bytes))) => loads_bytes(&bytes).ok(),
            _ => None,
        };
        let code = if ready.is_some() { NORMAL } else { FAILED };
        let ready = ready
            .as_ref()
            .and_then(Value::as_dict)
            .is_some_and(|ready| ready.len() == 1 && ready.get("ready").equals_int(1));
        if !ready {
            return code;
        }
        *delay = FIRST_DELAY;
        lock(&self.shared).ready = true;
        let Ended(code) = tokio::select! {
            ended = self.read(socket) => ended,
            ended = self.write(socket) => ended,
        };
        code
    }

    async fn serve(&self, connection: &Connection, closed: &mut Closed) {
        let mut delay = FIRST_DELAY;
        while !*closed.borrow() {
            self.session(connection, &mut delay, closed).await;
            lock(&self.shared).ready = false;
            tokio::select! {
                _ = closed.wait_for(|closed| *closed) => return,
                _ = sleep(delay) => {}
            }
            delay = (delay * 2).min(LAST_DELAY);
        }
    }
}

impl CoopStream {
    pub fn new(
        endpoint: &str,
        credential: &str,
        session: &str,
        tls: Option<Arc<ClientConfig>>,
    ) -> Result<Self> {
        let target = Target::parse(endpoint)
            .filter(|target| target.secure || target.loopback())
            .ok_or(Error::Crash("Insecure co-op relay"))?;
        Ok(Self {
            common: Arc::default(),
            closed: watch::Sender::new(false),
            connection: Connection {
                target,
                headers: vec![
                    ("Authorization", format!("Bearer {credential}")),
                    ("X-PKLab-Coop", session.to_string()),
                ],
                limits: Limits {
                    client: true,
                    max_size: 512,
                    queue: (4, 1),
                    write: (2048, 512),
                    ping_timeout: Duration::from_secs(20),
                    close_timeout: Duration::from_secs(1),
                },
                open_timeout: Duration::from_secs(3),
                proxied: true,
                tls,
            },
        })
    }

    pub fn start(&self) -> Result<()> {
        let (common, connection) = (self.common.clone(), self.connection.clone());
        let mut closed = self.closed.subscribe();
        std::thread::Builder::new()
            .name("pklab-coop-stream".into())
            .spawn(move || {
                let _ = run_local(common.serve(&connection, &mut closed));
                lock(&common.shared).ready = false;
            })
            .map(|_| ())
            .map_err(|_| Error::Crash("thread"))
    }

    pub fn close(&self) {
        self.closed.send_replace(true);
    }

    pub fn exchange(&self, packet: Option<Packet>, status: Status) -> Exchanged {
        let found = {
            let mut shared = lock(&self.common.shared);
            shared.latest = Some((packet, status));
            shared.generation += 1;
            Exchanged {
                ready: shared.ready,
                packet: shared.incoming.take(),
                status: shared.remote.take(),
            }
        };
        self.common.wake.notify_one();
        found
    }
}

impl Drop for CoopStream {
    fn drop(&mut self) {
        self.close();
    }
}
