use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{mpsc, Mutex};

use super::*;

const LINK: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const ROOM: &str = "cccccccccccccccccccccccccccccccc";
const GROUP: &[(&str, &str)] = &[("X-PKLab-Battle-Chat", "group")];

fn set(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|name| name.to_string()).collect()
}

fn peer(me: &str, blocked: &[&str]) -> Rc<VideoPeer> {
    VideoPeer::new(PeerState {
        me: me.to_string(),
        group_chat: true,
        blocked: set(blocked),
        ..PeerState::default()
    })
}

fn author(name: &str) -> Dict {
    Dict::new()
        .with("nickname", name)
        .with("avatar", Value::Null)
}

fn message(sender: &str, body: &str) -> Dict {
    Dict::new().with("sender", sender).with("body", body)
}

fn key(link: &str, player: &str) -> Key {
    (link.to_string(), player.to_string())
}

fn chat(stream: &VideoPeer) -> Dict {
    stream
        .state
        .borrow()
        .pending_chat
        .clone()
        .unwrap_or_default()
}

fn shown(stream: &VideoPeer) -> Vec<Dict> {
    let chat = chat(stream);
    let messages = chat.get("battle_chat").as_list().unwrap_or(&[]);
    messages
        .iter()
        .filter_map(|message| message.as_dict().cloned())
        .collect()
}

fn senders(stream: &VideoPeer) -> Vec<(Option<String>, String)> {
    let word = |message: &Dict, key: &str| message.get(key).as_str().map(str::to_string);
    shown(stream)
        .iter()
        .map(|message| {
            (
                word(message, "sender"),
                word(message, "body").unwrap_or_default(),
            )
        })
        .collect()
}

fn bodies(stream: &VideoPeer) -> Vec<String> {
    senders(stream).into_iter().map(|(_, body)| body).collect()
}

fn last_id(stream: &VideoPeer) -> i64 {
    shown(stream)
        .last()
        .and_then(|message| message.get("id").as_int())
        .unwrap_or(0)
}

fn room_name(stream: &VideoPeer) -> String {
    chat(stream).get("room").as_str().unwrap_or("").to_string()
}

fn notice_bodies(stream: &VideoPeer) -> Vec<String> {
    let state = stream.state.borrow();
    state
        .notices
        .iter()
        .filter_map(|(_, message)| message.get("body").as_str().map(str::to_string))
        .collect()
}

#[test]
fn blocked_spectators_never_receive_each_other_and_codes_stay_private() -> Result<()> {
    let room = Room::new(LINK);
    let (fighter, first, second) = (peer("P", &[]), peer("A", &["B"]), peer("B", &["A"]));
    join(&room.publishers, &fighter);
    join(&room.viewers, &first);
    join(&room.viewers, &second);
    room.post("B", &author("b"), "salut", 0.0)?;
    assert!(first.state.borrow().pending_chat.is_none());
    assert_eq!(senders(&second), [(Some("B".into()), "salut".into())]);
    assert_eq!(senders(&fighter), [(None, "salut".into())]);
    room.post("P", &author("b"), "combat", 0.0)?;
    assert_eq!(senders(&first), [(None, "combat".into())]);
    Ok(())
}

#[test]
fn block_change_updates_live_streams_and_closes_the_blocked_pair() -> Result<()> {
    let relay = BattleRelay::default();
    let room = Room::new(LINK);
    let (fighter, first, second) = (peer("P", &[]), peer("A", &[]), peer("B", &[]));
    for (stream, other) in [(&fighter, "A"), (&first, "P"), (&second, "P")] {
        stream.take(|state| {
            state.peer = other.to_string();
            state.chat_room = Some(room.clone());
        });
    }
    relay
        .publishers
        .borrow_mut()
        .insert(key("l1", "P"), fighter.clone());
    relay
        .viewers
        .borrow_mut()
        .insert(key("l2", "P"), first.clone());
    relay
        .viewers
        .borrow_mut()
        .insert(key("l3", "P"), second.clone());
    join(&room.publishers, &fighter);
    join(&room.viewers, &first);
    join(&room.viewers, &second);
    room.post("B", &author("b"), "salut", 0.0)?;
    first.take(|state| state.pending_chat = None);
    relay.blocks_changed("A", "B", true);
    assert_eq!(first.state.borrow().blocked, set(&["B"]));
    assert_eq!(second.state.borrow().blocked, set(&["A"]));
    assert!(first.state.borrow().pending_chat.is_some());
    assert!(senders(&first).is_empty());
    assert!(first.state.borrow().refresh_blocks && second.state.borrow().refresh_blocks);
    assert!(!fighter.state.borrow().closed);
    relay.blocks_changed("P", "A", true);
    assert!(fighter.state.borrow().closed && first.state.borrow().closed);
    assert!(!second.state.borrow().closed);
    Ok(())
}

#[test]
fn group_notice_to_the_fighter_is_filtered_and_masked() {
    let fighter = peer("P", &["B"]);
    fighter.offer_group_notice(&message("B", "x"));
    assert!(fighter.state.borrow().notices.is_empty());
    fighter.offer_group_notice(&message("A", "y").with("nickname", "a"));
    let state = fighter.state.borrow();
    let notices: Vec<String> = state
        .notices
        .iter()
        .map(|(origin, message)| format!("{origin} {}", Value::Dict(message.clone()).dumps()))
        .collect();
    assert_eq!(
        notices,
        [r#"A {"sender": null, "body": "y", "nickname": "a"}"#]
    );
}

#[test]
fn filtered_snapshots_stay_accepted_by_the_existing_clients() -> Result<()> {
    let room = Room::new(LINK);
    let (viewer, fighter) = (peer("V", &[]), peer("P", &[]));
    fighter.take(|state| state.publisher = true);
    for sender in ["X", "Y"] {
        room.post(sender, &author("n"), sender, 0.0)?;
    }
    let mut known: HashMap<String, (String, i64)> = HashMap::new();
    let mut accepted = |stream: &VideoPeer| {
        let (group, last) = (room_name(stream), last_id(stream));
        let name = stream.state.borrow().me.clone();
        let fresh = known
            .get(&name)
            .is_none_or(|(before, id)| group != *before || last >= *id);
        if fresh {
            known.insert(name, (group, last));
        }
        (fresh, bodies(stream))
    };
    for stream in [&viewer, &fighter] {
        stream.offer_chat(Some(&room));
        assert_eq!(accepted(stream), (true, vec!["X".into(), "Y".into()]));
        stream.take(|state| state.blocked = set(&["Y"]));
        stream.offer_chat(Some(&room));
        assert_eq!(accepted(stream), (true, vec!["X".into()]));
    }
    viewer.take(|state| state.blocked = set(&["X", "Y"]));
    viewer.offer_chat(Some(&room));
    assert_eq!(accepted(&viewer), (true, vec![]));
    let alias = room_name(&viewer);
    assert_ne!(alias, room.identifier);
    viewer.take(|state| state.chat_room = Some(room.clone()));
    assert!(viewer.chat_room_matches(&alias.into()));
    assert!(viewer.chat_room_matches(&LINK.into()));
    assert!(!viewer.chat_room_matches(&"b".repeat(32).into()));
    room.post("Z", &author("n"), "Z", 0.0)?;
    viewer.offer_chat(Some(&room));
    assert_eq!(accepted(&viewer), (true, vec!["Z".into()]));
    Ok(())
}

#[derive(Default)]
struct Client {
    group: Option<String>,
    last: i64,
    bodies: Vec<String>,
}

impl Client {
    fn spectator(&mut self, stream: &VideoPeer) -> Vec<String> {
        let (group, last) = (room_name(stream), last_id(stream));
        if self.group.as_ref() != Some(&group) || last >= self.last {
            *self = Self {
                group: Some(group),
                last,
                bodies: bodies(stream),
            };
        }
        self.bodies.clone()
    }

    fn fighter(&mut self, stream: &VideoPeer) -> Vec<String> {
        let last = last_id(stream);
        if room_name(stream) == LINK && last >= self.last {
            self.last = last;
            self.bodies = bodies(stream);
        }
        self.bodies.clone()
    }
}

#[test]
fn reconnected_streams_reset_a_filtered_history_for_both_client_versions() -> Result<()> {
    let room = Room::new(LINK);
    for sender in ["X", "Y"] {
        room.post(sender, &author("n"), sender, 0.0)?;
    }
    let connect = |me: &str, blocked: &[&str], publisher: bool| {
        let stream = peer(me, blocked);
        stream.take(|state| {
            state.publisher = publisher;
            state.chat_room = Some(room.clone());
        });
        stream.offer_chat(Some(&room));
        stream
    };
    let cases: [(&[&str], &[&str]); 3] = [(&["Y"], &["X"]), (&["X", "Y"], &[]), (&[], &["X", "Y"])];
    for (blocked, expected) in cases {
        let mut client = Client::default();
        client.spectator(&connect("V", &[], false));
        let stream = connect("V", blocked, false);
        assert_eq!(client.spectator(&stream), expected);
        if !expected.is_empty() {
            stream.take(|state| state.blocked = set(&["X", "Y"]));
            stream.offer_chat(Some(&room));
            assert!(client.spectator(&stream).is_empty());
        }
        stream.offer_chat(Some(&room));
        assert_eq!(client.spectator(&stream), client.spectator(&stream));
        assert!(stream.chat_room_matches(chat(&stream).get("room")));
    }
    let mut client = Client::default();
    client.fighter(&connect("P", &[], true));
    assert_eq!(client.fighter(&connect("P", &["Y"], true)), ["X"]);
    Ok(())
}

#[test]
fn missing_or_null_room_never_matches_even_without_alias() {
    let viewer = peer("V", &[]);
    viewer.take(|state| state.chat_room = Some(Room::new(LINK)));
    assert!(viewer.state.borrow().room_alias.is_none());
    assert!(!viewer.chat_room_matches(&Value::Null));
    assert!(!viewer.chat_room_matches(&vec![LINK].into()));
    assert!(viewer.chat_room_matches(&LINK.into()));
}

type Loader = Box<dyn Fn(usize) -> Result<BTreeSet<String>> + Send + Sync>;

struct FakeAccess {
    pairs: AtomicUsize,
    loads: AtomicUsize,
    loader: Loader,
}

impl FakeAccess {
    fn new(
        loader: impl Fn(usize) -> Result<BTreeSet<String>> + Send + Sync + 'static,
    ) -> Arc<Self> {
        Arc::new(Self {
            pairs: AtomicUsize::new(0),
            loads: AtomicUsize::new(0),
            loader: Box::new(loader),
        })
    }

    fn quiet() -> Arc<Self> {
        Self::new(|_| Ok(BTreeSet::new()))
    }

    fn pairs(&self) -> usize {
        self.pairs.load(Ordering::SeqCst)
    }

    fn loads(&self) -> usize {
        self.loads.load(Ordering::SeqCst)
    }
}

fn storage<T>() -> Result<T> {
    Err(Error::Storage(rusqlite::Error::InvalidQuery))
}

impl Access for FakeAccess {
    fn pair(&self, _: &str, _: &str) -> Result<(String, String)> {
        self.pairs.fetch_add(1, Ordering::SeqCst);
        Ok(key("V", "P"))
    }

    fn blocked_peers(&self, _: &str) -> Result<BTreeSet<String>> {
        (self.loader)(self.loads.fetch_add(1, Ordering::SeqCst) + 1)
    }

    fn chat_author(&self, _: &str) -> Result<Dict> {
        storage()
    }

    fn notice(&self, _: &str, _: &str, _: i64) -> Result<Option<Dict>> {
        storage()
    }
}

type Hook = Box<dyn Fn(usize)>;

struct FakeSocket {
    headers: &'static [(&'static str, &'static str)],
    clock: Rc<Cell<f64>>,
    limit: usize,
    hook: Hook,
    messages: RefCell<VecDeque<String>>,
    received: Cell<usize>,
    closed: Cell<Option<u16>>,
    sent: RefCell<Vec<Message>>,
}

impl Socket for FakeSocket {
    fn header(&self, name: &str) -> Vec<String> {
        self.headers
            .iter()
            .filter(|(key, _)| *key == name)
            .map(|(_, value)| value.to_string())
            .collect()
    }

    async fn recv(&self) -> std::result::Result<Message, Closed> {
        self.received.set(self.received.get() + 1);
        self.clock.set(self.clock.get() + 1.0);
        (self.hook)(self.received.get());
        if self.received.get() > self.limit {
            return Err(Closed);
        }
        tokio::task::yield_now().await;
        let message = self.messages.borrow_mut().pop_front();
        Ok(Message::Text(
            message.unwrap_or_else(|| "{\"chat\": 0}".into()),
        ))
    }

    async fn send(&self, message: Message) -> std::result::Result<(), Closed> {
        self.sent.borrow_mut().push(message);
        Ok(())
    }

    async fn close(&self, code: u16, _: &str) {
        self.closed.set(Some(code));
    }
}

struct Stage {
    relay: Rc<BattleRelay>,
    admissions: Rc<Semaphore>,
    socket: FakeSocket,
}

impl Stage {
    fn new(headers: &'static [(&'static str, &'static str)], limit: usize) -> Self {
        let clock = Rc::new(Cell::new(0.0));
        let shared = clock.clone();
        Self {
            relay: Rc::new(BattleRelay::with_clock(move || shared.get())),
            admissions: Rc::new(Semaphore::new(1)),
            socket: FakeSocket {
                headers,
                clock,
                limit,
                hook: Box::new(|_| ()),
                messages: RefCell::default(),
                received: Cell::new(0),
                closed: Cell::new(None),
                sent: RefCell::default(),
            },
        }
    }

    fn says(self, message: &str) -> Self {
        self.socket
            .messages
            .borrow_mut()
            .push_back(message.to_string());
        self
    }

    fn fighter(&self, notices: bool) -> Rc<VideoPeer> {
        let fighter = peer("P", &[]);
        fighter.take(|state| {
            state.peer = "V".to_string();
            state.publisher = true;
            state.accepts_notices = notices;
        });
        self.relay
            .publishers
            .borrow_mut()
            .insert(key(LINK, "P"), fighter.clone());
        self.relay.announce_room("P", &fighter, None, &ROOM.into());
        fighter
    }

    async fn watch(&self, store: &Arc<FakeAccess>) {
        let token = "t".repeat(43);
        let ended = self
            .relay
            .handle(&self.socket, store, &self.admissions, &token, LINK, "watch")
            .await;
        assert!(ended.is_ok());
    }
}

#[tokio::test]
async fn connections_without_group_chat_or_notices_never_read_blocks() {
    let store = FakeAccess::quiet();
    Stage::new(&[], 6).watch(&store).await;
    assert_eq!(store.loads(), 0);
    assert!(store.pairs() >= 2);
    let store = FakeAccess::quiet();
    Stage::new(GROUP, 6).watch(&store).await;
    assert!(store.loads() >= 2);
}

fn hold(stage: &mut Stage, release: usize) {
    let admissions = stage.admissions.clone();
    stage.socket.hook = Box::new(move |count| {
        if count == 1 {
            if let Ok(permit) = admissions.try_acquire() {
                permit.forget();
            }
        }
        if count == release {
            admissions.add_permits(1);
        }
    });
}

#[tokio::test]
async fn full_admissions_at_reauthentication_keep_a_healthy_connection() {
    let mut stage = Stage::new(GROUP, 9);
    hold(&mut stage, 6);
    let store = FakeAccess::quiet();
    stage.watch(&store).await;
    assert_eq!(stage.socket.received.get(), 10);
    assert!(store.pairs() >= 2);
}

#[tokio::test]
async fn reauthentication_starved_too_long_closes_the_connection() {
    let mut stage = Stage::new(GROUP, 40);
    hold(&mut stage, 1000);
    stage.watch(&FakeAccess::quiet()).await;
    assert!(stage.socket.received.get() < 20);
}

#[tokio::test]
async fn storage_error_at_entry_closes_cleanly() {
    let stage = Stage::new(GROUP, 6);
    stage.watch(&FakeAccess::new(|_| storage())).await;
    assert_eq!(stage.socket.closed.get(), Some(1011));
    assert_eq!(stage.socket.received.get(), 0);
}

#[tokio::test]
async fn storage_error_at_refresh_sends_no_stale_chat() {
    let stage = Stage::new(GROUP, 6);
    let store = FakeAccess::new(|call| match call {
        1 => Ok(BTreeSet::new()),
        _ => storage(),
    });
    stage.watch(&store).await;
    assert_eq!(stage.socket.closed.get(), Some(1011));
    assert!(stage.socket.received.get() < 6);
    let sent = stage.socket.sent.borrow();
    assert!(!sent
        .iter()
        .any(|data| matches!(data, Message::Text(text) if text.contains("battle_chat"))));
}

async fn block_race(racing_call: usize) -> Vec<BTreeSet<String>> {
    let mut stage = Stage::new(GROUP, 8);
    let (changes, mut changed) = tokio::sync::mpsc::unbounded_channel();
    let store = FakeAccess::new(move |call| {
        if call == racing_call {
            let (done, applied) = mpsc::channel();
            let _ = changes.send(done);
            let _ = applied.recv();
        }
        Ok(set(if call > racing_call { &["B"] } else { &[] }))
    });
    let seen = Rc::new(RefCell::new(Vec::new()));
    let applied = Rc::new(Cell::new(false));
    let (relay, states, after) = (stage.relay.clone(), seen.clone(), applied.clone());
    stage.socket.hook = Box::new(move |_| {
        if let (true, Some(stream)) = (after.get(), relay.viewers.borrow().get(&key(LINK, "P"))) {
            states
                .borrow_mut()
                .push(stream.state.borrow().blocked.clone());
        }
    });
    let apply = async {
        while let Some(done) = changed.recv().await {
            stage.relay.blocks_changed("V", "B", true);
            applied.set(true);
            let _ = done.send(());
        }
    };
    tokio::select! {
        biased;
        _ = apply => {}
        _ = stage.watch(&store) => {}
    }
    assert!(applied.get());
    let seen = seen.borrow().clone();
    seen
}

#[tokio::test]
async fn reads_started_before_a_block_change_never_restore_the_old_list() {
    for racing_call in [1, 2] {
        let seen = block_race(racing_call).await;
        assert!(!seen.is_empty());
        assert!(seen.iter().all(|blocked| *blocked == set(&["B"])));
    }
}

#[test]
fn queued_notices_from_a_newly_blocked_player_are_dropped() {
    let stage = Stage::new(GROUP, 0);
    let fighter = stage.fighter(true);
    fighter.offer_group_notice(&message("B", "x"));
    fighter.offer_group_notice(&message("A", "y"));
    stage.relay.blocks_changed("P", "B", true);
    assert_eq!(notice_bodies(&fighter), ["y"]);
    fighter.offer_notice(Dict::new().with("body", "dm"), "V");
    fighter.apply_blocks(set(&["A", "B"]));
    assert_eq!(notice_bodies(&fighter), ["dm"]);
}

#[tokio::test]
async fn storage_error_reading_the_chat_author_is_refused() {
    let group = format!(r#"{{"group": "salut", "room": "{ROOM}", "nonce": "0123456789abcdef"}}"#);
    let stage = Stage::new(GROUP, 4).says(&group);
    let fighter = stage.fighter(false);
    stage.watch(&FakeAccess::quiet()).await;
    let ack = r#"{"battle_ack": "0123456789abcdef", "result": "battle_group_unavailable"}"#;
    let sent = stage.socket.sent.borrow();
    assert!(sent.contains(&Message::Text(ack.to_string())));
    assert_eq!(stage.socket.received.get(), 5);
    let room = fighter.state.borrow().chat_room.clone();
    assert!(room.is_some_and(|room| room.messages.borrow().is_empty()));
}

#[tokio::test]
async fn storage_error_reading_a_battle_notice_is_skipped() {
    let stage = Stage::new(GROUP, 4).says("{\"chat\": 7}");
    let fighter = stage.fighter(true);
    stage.watch(&FakeAccess::quiet()).await;
    assert_eq!(stage.socket.received.get(), 5);
    assert!(fighter.state.borrow().notices.is_empty());
}

#[tokio::test]
async fn identity_revoked_between_two_checks_closes_the_battle_stream() {
    struct Revoked(Mutex<usize>);

    impl Access for Revoked {
        fn pair(&self, _: &str, _: &str) -> Result<(String, String)> {
            let mut calls = crate::transport::lock(&self.0);
            *calls += 1;
            if *calls == 1 {
                Ok(key("V", "P"))
            } else {
                refuse("identity")
            }
        }

        fn blocked_peers(&self, _: &str) -> Result<BTreeSet<String>> {
            Ok(BTreeSet::new())
        }

        fn chat_author(&self, _: &str) -> Result<Dict> {
            storage()
        }

        fn notice(&self, _: &str, _: &str, _: i64) -> Result<Option<Dict>> {
            storage()
        }
    }

    let stage = Stage::new(GROUP, 40);
    let store = Arc::new(Revoked(Mutex::new(0)));
    let ended = stage
        .relay
        .handle(&stage.socket, &store, &stage.admissions, "t", LINK, "watch")
        .await;
    assert!(ended.is_ok());
    assert!(stage.socket.received.get() < 5);
    assert!(stage.relay.viewers.borrow().is_empty());
}
