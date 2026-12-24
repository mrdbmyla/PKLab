use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::net::Ipv4Addr;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use rusqlite::Connection;
use tokio::sync::Notify;

use crate::clock;
use crate::coop;
use crate::error::{refuse, Result};
use crate::text::{hex, is_lower_hex, unhex};
use crate::value::{Dict, Value};

const MOST: usize = 2048;

type Key = (String, String);

pub fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Status {
    pub candidates: Vec<(String, i64)>,
    pub direct: bool,
}

impl Status {
    pub fn parse(data: &Value) -> Result<Status> {
        let Some(data) = data.as_dict() else {
            return refuse("invalid");
        };
        let Value::Bool(direct) = *data.get("direct") else {
            return refuse("invalid");
        };
        let Some(list) = data.get("candidates").as_list().filter(|l| l.len() <= 3) else {
            return refuse("invalid");
        };
        let mut candidates = Vec::new();
        for value in list {
            let Some([address, port]) = value.as_list() else {
                return refuse("invalid");
            };
            let address = address
                .as_str()
                .and_then(|text| text.parse::<Ipv4Addr>().ok())
                .filter(|ip| {
                    !(ip.is_unspecified()
                        || ip.is_multicast()
                        || ip.is_link_local()
                        || ip.octets()[0] >= 240)
                });
            let (Some(address), Some(port)) = (address, port.int_in(1024, 65535)) else {
                return refuse("invalid");
            };
            candidates.push((address.to_string(), port));
        }
        Ok(Status { candidates, direct })
    }

    pub fn fill(&self, dict: Dict) -> Dict {
        let candidates: Vec<Value> = self
            .candidates
            .iter()
            .map(|(address, port)| Value::List(vec![address.as_str().into(), (*port).into()]))
            .collect();
        dict.with("candidates", candidates)
            .with("direct", self.direct)
    }
}

#[derive(Default)]
struct Outbox {
    frame: Option<Vec<u8>>,
    status: Option<Status>,
    last: Option<Status>,
    invalid: bool,
}

pub enum Event {
    Ended,
    Update(Option<Status>, Option<Vec<u8>>),
}

#[derive(Default)]
pub struct StreamPeer {
    outbox: Mutex<Outbox>,
    wake: Notify,
}

impl StreamPeer {
    pub fn offer(&self, frame: Option<&[u8]>, status: &Status) {
        let mut outbox = lock(&self.outbox);
        if let Some(frame) = frame {
            outbox.frame = Some(frame.to_vec());
        }
        if outbox.last.as_ref() != Some(status) {
            outbox.last = Some(status.clone());
            outbox.status = Some(status.clone());
        }
        if outbox.frame.is_some() || outbox.status.is_some() {
            self.wake.notify_one();
        }
    }

    pub fn disconnect(&self) {
        lock(&self.outbox).invalid = true;
        self.wake.notify_one();
    }

    pub fn is_disconnected(&self) -> bool {
        lock(&self.outbox).invalid
    }

    pub async fn next(&self) -> Event {
        self.wake.notified().await;
        let mut outbox = lock(&self.outbox);
        if outbox.invalid {
            return Event::Ended;
        }
        Event::Update(outbox.status.take(), outbox.frame.take())
    }
}

struct Slot {
    order: u64,
    at: f64,
    frame: Option<Vec<u8>>,
    status: Status,
}

#[derive(Default)]
struct Board {
    slots: HashMap<Key, Slot>,
    order: BTreeMap<u64, Key>,
    counter: u64,
    streams: HashMap<Key, (String, Arc<StreamPeer>)>,
    pairs: HashMap<Key, (f64, String)>,
}

impl Board {
    fn drop_slot(&mut self, key: &Key) {
        if let Some(slot) = self.slots.remove(key) {
            self.order.remove(&slot.order);
        }
    }

    fn expire(&mut self, now: f64) {
        while let Some(key) = self.order.values().next().cloned() {
            if self
                .slots
                .get(&key)
                .is_some_and(|slot| slot.at >= now - 1.5)
            {
                break;
            }
            self.drop_slot(&key);
        }
    }
}

#[derive(Default)]
pub struct TransportPackets {
    board: Mutex<Board>,
}

pub enum Cut<'a> {
    Session(&'a str),
    Friends(&'a str, &'a str),
    Player(&'a str),
}

impl Cut<'_> {
    fn touches(&self, session: &str, me: &str, peer: &str) -> bool {
        match *self {
            Cut::Session(cut) => session == cut,
            Cut::Friends(a, b) => (me == a && peer == b) || (me == b && peer == a),
            Cut::Player(player) => me == player || peer == player,
        }
    }
}

impl TransportPackets {
    pub fn pair_cached(
        &self,
        me: &str,
        session: &Value,
        find: impl FnOnce() -> Result<String>,
    ) -> Result<String> {
        let Some(session) = session.as_str().filter(|text| is_lower_hex(text, 32)) else {
            return refuse("unknown_coop_session");
        };
        let key = (session.to_string(), me.to_string());
        {
            let mut board = lock(&self.board);
            match board.pairs.get(&key) {
                Some((until, peer)) if *until > clock::monotonic() => return Ok(peer.clone()),
                _ => board.pairs.remove(&key),
            };
        }
        let peer = find()?;
        lock(&self.board)
            .pairs
            .insert(key, (clock::monotonic() + 1.0, peer.clone()));
        Ok(peer)
    }

    pub fn subscribe(
        &self,
        session: &str,
        me: &str,
        peer: &str,
        stream: &Arc<StreamPeer>,
    ) -> Result<()> {
        let mut board = lock(&self.board);
        let key = (session.to_string(), me.to_string());
        match board.streams.get(&key) {
            Some((_, previous)) => previous.disconnect(),
            None if board.streams.len() >= MOST => return refuse("limit"),
            None => {}
        }
        board
            .streams
            .insert(key, (peer.to_string(), stream.clone()));
        board.expire(clock::monotonic());
        let status = board
            .slots
            .get(&(session.to_string(), peer.to_string()))
            .map(|slot| slot.status.clone())
            .unwrap_or_default();
        stream.offer(None, &status);
        Ok(())
    }

    pub fn unsubscribe(&self, session: &str, me: &str, stream: &Arc<StreamPeer>) {
        let mut board = lock(&self.board);
        let key = (session.to_string(), me.to_string());
        if board
            .streams
            .get(&key)
            .is_some_and(|(_, current)| Arc::ptr_eq(current, stream))
        {
            board.streams.remove(&key);
            board.drop_slot(&key);
        }
    }

    pub fn disconnect(&self, cut: Cut) {
        let mut board = lock(&self.board);
        board
            .pairs
            .retain(|(session, me), (_, peer)| !cut.touches(session, me, peer));
        let ended: Vec<Key> = board
            .streams
            .iter()
            .filter(|((session, me), (peer, _))| cut.touches(session, me, peer))
            .map(|(key, _)| key.clone())
            .collect();
        let mut sessions = BTreeSet::new();
        for key in ended {
            if let Some((_, stream)) = board.streams.remove(&key) {
                stream.disconnect();
            }
            board.drop_slot(&key);
            sessions.insert(key.0);
        }
        let stale: Vec<Key> = board
            .slots
            .keys()
            .filter(|(session, me)| {
                sessions.contains(session)
                    || match cut {
                        Cut::Session(cut) => session == cut,
                        Cut::Friends(a, b) => me == a || me == b,
                        Cut::Player(player) => me == player,
                    }
            })
            .cloned()
            .collect();
        for key in stale {
            board.drop_slot(&key);
        }
    }

    pub fn publish(
        &self,
        session: &str,
        me: &str,
        peer: &str,
        frame: Option<Vec<u8>>,
        status: Status,
        source: Option<&Arc<StreamPeer>>,
    ) -> Result<Option<Dict>> {
        let key = (session.to_string(), me.to_string());
        let other = (session.to_string(), peer.to_string());
        let mut board = lock(&self.board);
        if let Some(source) = source {
            let current = board
                .streams
                .get(&key)
                .is_some_and(|(known, stream)| known == peer && Arc::ptr_eq(stream, source));
            if !current {
                return refuse("coop_session_inactive");
            }
        }
        let now = clock::monotonic();
        board.expire(now);
        if board.slots.len() >= MOST && !board.slots.contains_key(&key) {
            if let Some(oldest) = board.order.values().next().cloned() {
                board.drop_slot(&oldest);
            }
        }
        if let Some((_, listener)) = board.streams.get(&other) {
            listener.offer(frame.as_deref(), &status);
        }
        board.drop_slot(&key);
        board.counter += 1;
        let order = board.counter;
        board.order.insert(order, key.clone());
        board.slots.insert(
            key,
            Slot {
                order,
                at: now,
                frame,
                status,
            },
        );
        if source.is_some() {
            return Ok(None);
        }
        let empty = Status::default();
        let (packet, status) = match board.slots.get(&other) {
            Some(slot) => (slot.frame.as_deref().map(hex), &slot.status),
            None => (None, &empty),
        };
        Ok(Some(status.fill(Dict::new().with("packet", packet))))
    }

    pub fn exchange(&self, db: &Connection, me: &str, data: &Dict) -> Result<Dict> {
        self.exchange_with(me, data, || coop::pair(db, me, data.get("session")))
    }

    fn exchange_with(
        &self,
        me: &str,
        data: &Dict,
        find: impl FnOnce() -> Result<String>,
    ) -> Result<Dict> {
        let session = data.get("session");
        let peer = self.pair_cached(me, session, find)?;
        let packet = match data.get("packet") {
            Value::Null => None,
            value => match value.as_str().filter(|text| is_lower_hex(text, 106)) {
                Some(text) => Some(unhex(text)),
                None => return refuse("invalid"),
            },
        };
        let status = Status::parse(&Value::Dict(data.clone()))?;
        let session = session.as_str().unwrap_or("");
        Ok(self
            .publish(session, me, &peer, packet, status, None)?
            .unwrap_or_default())
    }

    pub fn stream(&self, session: &str, me: &str) -> Option<(String, Arc<StreamPeer>)> {
        lock(&self.board)
            .streams
            .get(&(session.to_string(), me.to_string()))
            .cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pair_lookup_is_cached_for_one_second_and_disconnect_invalidates_it() -> Result<()> {
        let packets = TransportPackets::default();
        let session = "1".repeat(32);
        let data = Dict::new()
            .with("session", session.as_str())
            .with("packet", Value::Null)
            .with("direct", false)
            .with("candidates", Vec::<Value>::new());
        let calls = std::cell::Cell::new(0);
        let find = || {
            calls.set(calls.get() + 1);
            Ok("B".to_string())
        };
        for _ in 0..10 {
            packets.exchange_with("A", &data, find)?;
        }
        assert_eq!(calls.get(), 1);
        packets.disconnect(Cut::Session(&session));
        packets.exchange_with("A", &data, find)?;
        assert_eq!(calls.get(), 2);
        Ok(())
    }

    #[test]
    fn board_never_holds_more_than_the_limit_and_expires_in_order() -> Result<()> {
        let packets = TransportPackets::default();
        for index in 0..MOST + 5 {
            packets.publish(
                "s",
                &format!("{index}"),
                "peer",
                None,
                Status::default(),
                None,
            )?;
        }
        let mut board = lock(&packets.board);
        assert_eq!((board.slots.len(), board.order.len()), (MOST, MOST));
        assert!(!board.slots.contains_key(&("s".into(), "4".into())));
        assert!(board.slots.contains_key(&("s".into(), "5".into())));
        board.expire(clock::monotonic() + 10.0);
        assert_eq!((board.slots.len(), board.order.len()), (0, 0));
        Ok(())
    }
}
