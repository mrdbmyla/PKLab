use std::path::PathBuf;
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

use pklab_relay::battle::Access;
use pklab_relay::error::{refuse, Error, Result};
use pklab_relay::store::SocialStore;
use pklab_relay::transport::{Status, StreamPeer};
use pklab_relay::value::{Dict, Value};
use pklab_relay::{db, stream};

const SESSION: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const LINK: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

struct World {
    store: Arc<SocialStore>,
    tokens: Vec<String>,
    ids: Vec<String>,
}

fn pair(me: &str, peer: &str) -> (String, String) {
    (me.to_string(), peer.to_string())
}

fn refused<T>(result: Result<T>, reason: &str) -> bool {
    matches!(result, Err(Error::Refused(found)) if found == reason)
}

impl World {
    fn new(name: &str) -> Result<Self> {
        let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("{name}.db"));
        for end in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{end}", path.display()));
        }
        let store = Arc::new(SocialStore::open(&path.to_string_lossy())?);
        let tokens: Vec<String> = ["a", "b", "c"]
            .iter()
            .map(|letter| letter.repeat(43))
            .collect();
        let mut world = Self {
            store,
            tokens,
            ids: Vec::new(),
        };
        for index in 0..3 {
            world.request(index, "register", Dict::new().with("nickname", "n"))?;
            let synced = world.request(index, "sync", Dict::new())?;
            world.ids.push(synced.str("me")?.to_string());
        }
        Ok(world)
    }

    fn request(&self, index: usize, action: &str, data: Dict) -> Result<Dict> {
        self.store
            .request(&self.tokens[index], &action.into(), &data, None)
    }

    fn sql(&self, sql: &str, params: &[&str]) -> Result<()> {
        let params = rusqlite::params_from_iter(params);
        db::exec(&self.store.connect()?, sql, params)?;
        Ok(())
    }

    fn party(name: &str) -> Result<Self> {
        let world = Self::new(name)?;
        let [host, first, second] = [0, 1, 2].map(|index| world.ids[index].as_str());
        for guest in [first, second] {
            world.sql("INSERT INTO friends VALUES (?, ?, 1)", &[host, guest])?;
        }
        world.sql(
            "INSERT INTO coop_sessions(id, host, guest, game, rom, nonce, joined) VALUES (?, ?, ?, 'POKEMON B2', ?, ?, 1)",
            &[SESSION, host, first, &"c".repeat(64), &"d".repeat(32)],
        )?;
        world.sql(
            "INSERT INTO coop_members VALUES (?, ?, 2, 1, 0)",
            &[SESSION, second],
        )?;
        world.sql(
            "INSERT INTO coop_links VALUES (?, ?, ?, ?)",
            &[LINK, SESSION, first, second],
        )?;
        Ok(world)
    }

    fn guests(&self) -> Result<[Arc<StreamPeer>; 2]> {
        let streams = [
            Arc::new(StreamPeer::default()),
            Arc::new(StreamPeer::default()),
        ];
        for (token, stream) in self.tokens[1..].iter().zip(&streams) {
            self.store.subscribe_coop(token, LINK, stream)?;
        }
        Ok(streams)
    }
}

#[test]
fn publish_is_not_blocked_while_a_subscriber_waits_for_the_database() -> Result<()> {
    let world = World::new("attente")?;
    let (entered, waiting) = mpsc::channel();
    let (release, released) = mpsc::channel::<()>();
    let store = world.store.clone();
    let worker = std::thread::spawn(move || {
        let stream = Arc::new(StreamPeer::default());
        store
            .subscribe_with(SESSION, &stream, || {
                let _ = entered.send(());
                let _ = released.recv_timeout(Duration::from_secs(5));
                Ok(pair("A", "B"))
            })
            .is_ok()
    });
    assert!(waiting.recv_timeout(Duration::from_secs(2)).is_ok());
    let started = Instant::now();
    world
        .store
        .coop_packets
        .publish(SESSION, "C", "D", None, Status::default(), None)?;
    let elapsed = started.elapsed();
    drop(release);
    assert!(worker.join().unwrap_or(false));
    assert!(elapsed < Duration::from_millis(500));
    Ok(())
}

#[test]
fn access_revoked_during_subscription_leaves_no_stream() -> Result<()> {
    let world = World::new("revocation")?;
    let stream = Arc::new(StreamPeer::default());
    let mut calls = 0;
    let subscribed = world.store.subscribe_with(SESSION, &stream, || {
        calls += 1;
        if calls == 1 {
            Ok(pair("A", "B"))
        } else {
            refuse("coop_session_inactive")
        }
    });
    assert!(refused(subscribed, "coop_session_inactive"));
    assert!(world.store.coop_packets.stream(SESSION, "A").is_none());
    Ok(())
}

#[test]
fn normal_subscription_is_kept() -> Result<()> {
    let world = World::new("abonnement")?;
    let stream = Arc::new(StreamPeer::default());
    let subscribed = world
        .store
        .subscribe_with(SESSION, &stream, || Ok(pair("A", "B")))?;
    assert_eq!(subscribed, pair("A", "B"));
    let kept = world.store.coop_packets.stream(SESSION, "A");
    assert!(kept.is_some_and(|(peer, found)| peer == "B" && Arc::ptr_eq(&found, &stream)));
    Ok(())
}

#[test]
fn block_and_unblock_are_announced_after_commit() -> Result<()> {
    let world = World::new("annonce")?;
    let seen = Arc::new(Mutex::new(Vec::new()));
    let (store, list) = (Arc::downgrade(&world.store), seen.clone());
    world.store.on_block(move |me, other, blocked| {
        let peers = store
            .upgrade()
            .and_then(|store| store.blocked_peers(me).ok())
            .unwrap_or_default();
        let committed = peers.contains(other) == blocked;
        if let Ok(mut list) = list.lock() {
            list.push((me.to_string(), other.to_string(), blocked, committed));
        }
    });
    let data = Dict::new().with("code", world.ids[1].as_str());
    world.request(0, "block", data.clone())?;
    world.request(0, "unblock", data)?;
    let (me, other) = pair(&world.ids[0], &world.ids[1]);
    let seen = seen.lock().map(|seen| seen.clone()).unwrap_or_default();
    assert_eq!(
        seen,
        [
            (me.clone(), other.clone(), true, true),
            (me, other, false, true)
        ]
    );
    Ok(())
}

#[test]
fn battle_notice_is_refused_between_blocked_players() -> Result<()> {
    let world = World::new("avis")?;
    let (me, peer) = pair(&world.ids[0], &world.ids[1]);
    world.sql("INSERT INTO friends VALUES (?, ?, 1)", &[&me, &peer])?;
    let message = Dict::new()
        .with("peer", peer.as_str())
        .with("body", "coucou")
        .with("nonce", "n1");
    world.request(0, "send_dm", message)?;
    let identifier = db::count(
        &world.store.connect()?,
        "SELECT id FROM direct_messages",
        [],
    )?;
    assert!(world.store.notice(&me, &peer, identifier)?.is_some());
    world.sql("INSERT INTO blocks VALUES (?, ?)", &[&peer, &me])?;
    assert!(world.store.notice(&me, &peer, identifier)?.is_none());
    Ok(())
}

#[test]
fn a_block_in_either_direction_cuts_streams_authorization_and_chat() -> Result<()> {
    for blocker in [1, 2] {
        let world = World::party(&format!("blocage{blocker}"))?;
        let streams = world.guests()?;
        let other = world.ids[3 - blocker].as_str();
        world.request(blocker, "block", Dict::new().with("code", other))?;
        assert!(streams.iter().all(|stream| stream.is_disconnected()));
        for index in [1, 2] {
            let token = &world.tokens[index];
            assert!(refused(
                world.store.coop_pair(token, LINK),
                "coop_session_inactive"
            ));
            let stream = Arc::new(StreamPeer::default());
            assert!(world.store.subscribe_coop(token, LINK, &stream).is_err());
            let chat = Dict::new().with("session", LINK).with("body", "x");
            assert!(refused(
                world.request(index, "battle_chat", chat.with("nonce", "n")),
                "coop_session_inactive"
            ));
            let packet = Dict::new()
                .with("session", LINK)
                .with("direct", false)
                .with("candidates", Vec::<Value>::new());
            assert!(world.request(index, "coop_transport", packet).is_err());
        }
    }
    Ok(())
}

#[test]
fn deleting_an_identity_ends_every_stream_that_involves_it() -> Result<()> {
    let world = World::party("suppression")?;
    let streams = world.guests()?;
    world.request(1, "delete_account", Dict::new())?;
    assert!(streams.iter().all(|stream| stream.is_disconnected()));
    for id in &world.ids {
        assert!(world.store.coop_packets.stream(LINK, id).is_none());
    }
    assert!(refused(world.request(1, "sync", Dict::new()), "identity"));
    Ok(())
}

#[tokio::test]
async fn stream_server_listens_to_block_announcements() -> Result<()> {
    let world = World::new("routage")?;
    let store = world.store.clone();
    let port = std::net::TcpListener::bind(("127.0.0.1", 0))
        .and_then(|free| free.local_addr())
        .map(|address| address.port());
    let Ok(port) = port else {
        return Err(Error::Crash("port"));
    };
    let local = tokio::task::LocalSet::new();
    let (started, ready) = tokio::sync::oneshot::channel();
    local.spawn_local(async move {
        let started = move || {
            let _ = started.send(());
        };
        stream::stream_server(store, port, started).await
    });
    let reached = local
        .run_until(async {
            let started = ready.await.is_ok();
            let data = Dict::new().with("code", world.ids[1].as_str());
            started && world.request(0, "block", data).is_ok()
        })
        .await;
    assert!(reached);
    Ok(())
}
