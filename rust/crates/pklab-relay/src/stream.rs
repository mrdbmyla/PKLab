use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc, Semaphore};
use tokio::time::timeout;

use crate::battle::{blocking, BattleRelay, End};
use crate::clock;
use crate::error::{Error, Result};
use crate::store::SocialStore;
use crate::transport::{Event, Status, StreamPeer};
use crate::value::{loads, Dict, Value};
use crate::ws::{accept, Closed, Message, Socket, WebSocket};

const STREAM_PATH: &str = "/v1/coop-stream";
const PACKET_BYTES: usize = 53;
const SEND: Duration = Duration::from_millis(1500);

type Ended = std::result::Result<(), End>;

struct Hub {
    store: Arc<SocialStore>,
    admissions: Semaphore,
    battles: BattleRelay,
}

async fn send(socket: &WebSocket, message: Message) -> std::result::Result<(), Closed> {
    timeout(SEND, socket.send(message))
        .await
        .unwrap_or(Err(Closed))
}

async fn write(socket: &WebSocket, stream: &StreamPeer) -> Ended {
    loop {
        let (status, frame) = match stream.next().await {
            Event::Ended => {
                socket.close(1008, "Session ended").await;
                return Ok(());
            }
            Event::Update(status, frame) => (status, frame),
        };
        if let Some(status) = status {
            let text = Value::Dict(status.fill(Dict::new())).dumps();
            send(socket, Message::Text(text)).await?;
        }
        if let Some(frame) = frame {
            send(socket, Message::Binary(frame)).await?;
        }
    }
}

async fn read(
    socket: &WebSocket,
    store: &SocialStore,
    stream: &Arc<StreamPeer>,
    session: &str,
    me: &str,
    peer: &str,
) -> Ended {
    let mut status = Status::default();
    let mut credits = 24.0f64;
    let mut previous = clock::monotonic();
    loop {
        let message = socket.recv().await?;
        let now = clock::monotonic();
        credits = 24f64.min(credits + (now - previous) * 28.0) - 1.0;
        previous = now;
        if credits < 0.0 {
            socket.close(1008, "Rate limit").await;
            return Ok(());
        }
        let published = (|| -> Result<()> {
            let frame = match message {
                Message::Binary(frame) if frame.len() == PACKET_BYTES => Some(frame),
                Message::Binary(_) => return Err(Error::Invalid),
                Message::Text(text) => {
                    status = Status::parse(&loads(&text)?)?;
                    None
                }
            };
            store
                .coop_packets
                .publish(session, me, peer, frame, status.clone(), Some(stream))?;
            Ok(())
        })();
        match published {
            Ok(()) => {}
            Err(Error::Refused(_) | Error::Invalid) => {
                socket.close(1008, "Invalid frame").await;
                return Ok(());
            }
            Err(_) => return Err(End::Crash),
        }
    }
}

async fn stream_connection(path: &str, socket: &WebSocket, hub: &Hub) -> Ended {
    if path != STREAM_PATH {
        socket.close(1008, "Unknown path").await;
        return Ok(());
    }
    let tokens = socket.headers.all("Authorization");
    let sessions = socket.headers.all("X-PKLab-Coop");
    let (Some(token), [_], [session]) = (
        tokens
            .first()
            .and_then(|token| token.strip_prefix("Bearer ")),
        &tokens[..],
        &sessions[..],
    ) else {
        socket.close(1008, "Session required").await;
        return Ok(());
    };
    match &socket.headers.all("X-PKLab-Battle")[..] {
        [] => {}
        [role] => {
            return hub
                .battles
                .handle(socket, &hub.store, &hub.admissions, token, session, role)
                .await;
        }
        _ => {
            socket.close(1008, "Invalid battle role").await;
            return Ok(());
        }
    }
    let Ok(permit) = hub.admissions.try_acquire() else {
        socket.close(1013, "Relay busy").await;
        return Ok(());
    };
    let stream = Arc::new(StreamPeer::default());
    let subscribed = {
        let (store, stream) = (hub.store.clone(), stream.clone());
        let (token, session) = (token.to_string(), session.clone());
        blocking(move || store.subscribe_coop(&token, &session, &stream)).await
    };
    drop(permit);
    let (me, peer) = match subscribed {
        Ok(pair) => pair,
        Err(Error::Refused(_) | Error::Invalid) => {
            socket.close(1008, "Session unavailable").await;
            return Ok(());
        }
        Err(_) => return Err(End::Crash),
    };
    let ended = match send(socket, Message::Text("{\"ready\":true}".to_string())).await {
        Ok(()) => tokio::select! {
            biased;
            ended = read(socket, &hub.store, &stream, session, &me, &peer) => ended,
            ended = write(socket, &stream) => ended,
        },
        Err(Closed) => Ok(()),
    };
    hub.store.coop_packets.unsubscribe(session, &me, &stream);
    match ended {
        Err(End::Crash) => Err(End::Crash),
        _ => Ok(()),
    }
}

async fn serve(stream: TcpStream, hub: Rc<Hub>) {
    let _ = stream.set_nodelay(true);
    let Some((path, socket)) = accept(stream).await else {
        return;
    };
    let code = match stream_connection(&path, &socket, &hub).await {
        Ok(()) => 1000,
        Err(_) => 1011,
    };
    socket.close(code, "").await;
}

pub async fn stream_server(
    store: Arc<SocialStore>,
    port: u16,
    started: impl FnOnce(),
) -> std::io::Result<()> {
    let listener = TcpListener::bind(("127.0.0.1", port)).await?;
    let (sender, mut changes) = mpsc::unbounded_channel();
    store.on_block(move |me, other, blocked| {
        let _ = sender.send((me.to_string(), other.to_string(), blocked));
    });
    let hub = Rc::new(Hub {
        store,
        admissions: Semaphore::new(32),
        battles: BattleRelay::default(),
    });
    started();
    loop {
        tokio::select! {
            biased;
            Some((me, other, blocked)) = changes.recv() => {
                hub.battles.blocks_changed(&me, &other, blocked);
            }
            accepted = listener.accept() => match accepted {
                Ok((stream, _)) => {
                    tokio::task::spawn_local(serve(stream, hub.clone()));
                }
                Err(_) => tokio::time::sleep(Duration::from_millis(50)).await,
            },
        }
    }
}
