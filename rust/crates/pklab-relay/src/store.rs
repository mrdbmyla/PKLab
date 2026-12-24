use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, Mutex};

use rusqlite::{params, Connection};

use crate::battle::Access;
use crate::clock;
use crate::db::{connect, count, exec, exists, row, rows};
use crate::error::{refuse, Error, Result};
use crate::messages::{self, is_blocked, is_friend, sorted};
use crate::spectate::BattleStreams;
use crate::text::{
    code, is_lower_hex, pokemon, random_short, sha256, short_code, text, token_code,
};
use crate::transport::{lock, Cut, StreamPeer, TransportPackets};
use crate::value::{loads, Dict, Value};
use crate::{coop, crash, progress};

const SIGNUP_LIMIT: usize = 5;
const SIGNUP_WINDOW: f64 = 3600.0;
const LOOKUP_LIMIT: usize = 30;
const LOOKUP_WINDOW: f64 = 3600.0;
const RETENTION: f64 = 180.0 * 86400.0;
const REPORT_REASONS: [&str; 4] = ["spam", "harassment", "inappropriate", "other"];

type BlockListener = Box<dyn Fn(&str, &str, bool) + Send + Sync>;
type Stamps = HashMap<String, Vec<f64>>;

pub struct SocialStore {
    path: String,
    pub coop_packets: TransportPackets,
    battle_streams: BattleStreams,
    watch_requests: Mutex<Vec<(String, String, f64)>>,
    signups: Mutex<Stamps>,
    lookups: Mutex<Stamps>,
    purged: Mutex<f64>,
    block_listener: Mutex<Option<BlockListener>>,
}

pub fn watch_link(first: &str, second: &str) -> String {
    let (first, second) = sorted(first, second);
    let mut link = sha256(&format!("pklab-watch:{first}:{second}"));
    link.truncate(32);
    link
}

pub fn credential(token: &str) -> Result<String> {
    let valid = token.len() == 43
        && token
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'));
    if valid {
        Ok(sha256(token))
    } else {
        refuse("identity")
    }
}

fn allowed(stamps: &Mutex<Stamps>, key: &str, limit: usize, window: f64) -> bool {
    let now = clock::monotonic();
    let mut stamps = lock(stamps);
    stamps.retain(|_, found| found.last().is_some_and(|last| *last >= now - window));
    let found = stamps.entry(key.to_string()).or_default();
    let recent = found.iter().filter(|stamp| **stamp >= now - window);
    if recent.count() >= limit {
        return false;
    }
    found.retain(|stamp| *stamp >= now - window);
    found.push(now);
    true
}

fn transaction<T>(db: &Connection, work: impl FnOnce() -> Result<T>) -> Result<T> {
    db.execute_batch("BEGIN IMMEDIATE")?;
    let result = work()?;
    commit(db)?;
    Ok(result)
}

fn commit(db: &Connection) -> Result<()> {
    if !db.is_autocommit() {
        db.execute_batch("COMMIT")?;
    }
    Ok(())
}

impl SocialStore {
    pub fn open(path: &str) -> Result<Self> {
        let db = connect(path)?;
        db.execute_batch(include_str!("sql/relay.sql"))?;
        db.query_row("PRAGMA journal_mode = WAL", [], |_| Ok(()))?;
        progress::install(&db)?;
        messages::install(&db)?;
        coop::install(&db)?;
        crash::install(&db)?;
        Ok(Self {
            path: path.to_string(),
            coop_packets: TransportPackets::default(),
            battle_streams: BattleStreams::default(),
            watch_requests: Mutex::default(),
            signups: Mutex::default(),
            lookups: Mutex::default(),
            purged: Mutex::new(0.0),
            block_listener: Mutex::new(None),
        })
    }

    pub fn connect(&self) -> Result<Connection> {
        connect(&self.path)
    }

    pub fn on_block(&self, listener: impl Fn(&str, &str, bool) + Send + Sync + 'static) {
        *lock(&self.block_listener) = Some(Box::new(listener));
    }

    fn announce_block(&self, me: &str, other: &str, blocked: bool) {
        if let Some(listener) = lock(&self.block_listener).as_ref() {
            listener(me, other, blocked);
        }
    }

    pub fn coop_pair(&self, token: &str, session: &str) -> Result<(String, String)> {
        let credential = credential(token)?;
        let db = self.connect()?;
        let Some(profile) = row(
            &db,
            "SELECT id FROM profiles WHERE credential = ?",
            [&credential],
        )?
        else {
            return refuse("identity");
        };
        let me = profile.str("id")?.to_string();
        let peer = self.link_peer(&db, &me, &session.into())?;
        Ok((me, peer))
    }

    fn link_peer(&self, db: &Connection, me: &str, link: &Value) -> Result<String> {
        let refused = match coop::pair(db, me, link) {
            Err(error @ Error::Refused(_)) => error,
            result => return result,
        };
        if let Some(link) = link.as_str().filter(|link| is_lower_hex(link, 32)) {
            for row in rows(
                db,
                "SELECT CASE WHEN sender = ? THEN recipient ELSE sender END AS peer
                 FROM friends WHERE accepted = 1 AND (sender = ? OR recipient = ?)",
                [me, me, me],
            )? {
                let peer = row.str("peer")?;
                if watch_link(me, peer) == link && !is_blocked(db, me, peer)? {
                    return Ok(peer.to_string());
                }
            }
        }
        Err(refused)
    }

    fn watchers(&self, db: &Connection, me: &str) -> Result<Vec<String>> {
        let now = clock::monotonic();
        let viewers: Vec<String> = {
            let mut requests = lock(&self.watch_requests);
            requests.retain(|(_, _, until)| *until >= now);
            requests
                .iter()
                .filter(|(_, target, _)| target == me)
                .map(|(viewer, _, _)| viewer.clone())
                .collect()
        };
        let mut friends = Vec::new();
        for viewer in viewers {
            if is_friend(db, me, &viewer)? {
                friends.push(viewer);
            }
        }
        Ok(friends)
    }

    pub fn subscribe_coop(
        &self,
        token: &str,
        session: &str,
        stream: &Arc<StreamPeer>,
    ) -> Result<(String, String)> {
        self.subscribe_with(session, stream, || self.coop_pair(token, session))
    }

    pub fn subscribe_with(
        &self,
        session: &str,
        stream: &Arc<StreamPeer>,
        mut pair: impl FnMut() -> Result<(String, String)>,
    ) -> Result<(String, String)> {
        let (me, peer) = pair()?;
        self.coop_packets.subscribe(session, &me, &peer, stream)?;
        let still = match pair() {
            Ok(found) if found == (me.clone(), peer.clone()) => return Ok((me, peer)),
            Ok(_) => refuse("coop_session_inactive"),
            Err(error) => Err(error),
        };
        self.coop_packets.unsubscribe(session, &me, stream);
        still
    }

    fn short_of(&self, db: &Connection, me: &str) -> Result<String> {
        if let Some(row) = row(db, "SELECT code FROM short_codes WHERE profile = ?", [me])? {
            return Ok(row.str("code")?.to_string());
        }
        loop {
            let value = random_short()?;
            if exec(
                db,
                "INSERT OR IGNORE INTO short_codes(profile, code) VALUES (?, ?)",
                [me, &value],
            )? > 0
            {
                return Ok(value);
            }
        }
    }

    fn resolve(&self, db: &Connection, me: &str, value: &Value) -> Result<String> {
        let Some(short) = short_code(value) else {
            return code(value);
        };
        if !allowed(&self.lookups, me, LOOKUP_LIMIT, LOOKUP_WINDOW) {
            return refuse("code_attempts");
        }
        match row(
            db,
            "SELECT profile FROM short_codes WHERE code = ?",
            [&short],
        )? {
            Some(row) => Ok(row.str("profile")?.to_string()),
            None => refuse("unknown_friend"),
        }
    }

    pub fn purge(&self, db: &Connection, now: f64) -> Result<()> {
        {
            let mut purged = lock(&self.purged);
            if now - *purged < 3600.0 {
                return Ok(());
            }
            *purged = now;
        }
        crash::purge(db, now)?;
        exec(db, "DELETE FROM messages WHERE at < ?", [now - RETENTION])?;
        exec(
            db,
            "DELETE FROM direct_messages WHERE at < ?",
            [now - RETENTION],
        )?;
        messages::purge_forgotten(db, now)?;
        exec(db, "DELETE FROM reports WHERE at < ?", [now - RETENTION])?;
        exec(
            db,
            "DELETE FROM coop_sessions WHERE closed = 1 AND closed_at < ?",
            [now - 30.0 * 86400.0],
        )?;
        exec(
            db,
            "DELETE FROM coop_positions WHERE received < ?",
            [now - 86400.0],
        )?;
        exec(
            db,
            "UPDATE profiles SET game = NULL, team = NULL WHERE seen < ? AND (game IS NOT NULL OR team IS NOT NULL)",
            [now - 86400.0],
        )?;
        Ok(())
    }

    pub fn request(
        &self,
        token: &str,
        action: &Value,
        data: &Dict,
        address: Option<&str>,
    ) -> Result<Dict> {
        let credential = credential(token)?;
        let action = action.as_str().unwrap_or("");
        let db = self.connect()?;
        let find = || {
            row(
                &db,
                "SELECT id FROM profiles WHERE credential = ?",
                [&credential],
            )
        };
        if matches!(action, "coop_transport" | "coop_spectate") {
            db.execute_batch("BEGIN")?;
            let Some(profile) = find()? else {
                return refuse("identity");
            };
            let me = profile.str("id")?;
            return if action == "coop_spectate" {
                self.battle_streams.request(&db, me, data)
            } else {
                self.coop_packets.exchange(&db, me, data)
            };
        }
        transaction(&db, || {
            let profile = find()?;
            if action == "register" {
                if profile.is_none() {
                    if let Some(address) = address {
                        if !allowed(&self.signups, address, SIGNUP_LIMIT, SIGNUP_WINDOW) {
                            return refuse("slow_down");
                        }
                    }
                    exec(
                        &db,
                        "INSERT INTO profiles(id, credential, nickname) VALUES (?, ?, ?)",
                        [
                            &token_code()?,
                            &credential,
                            &text(data.get("nickname"), 24)?,
                        ],
                    )?;
                }
                return Ok(Dict::new());
            }
            match profile {
                Some(profile) => self.act(&db, profile.str("id")?, action, data),
                None => refuse("identity"),
            }
        })
    }

    fn act(&self, db: &Connection, me: &str, action: &str, data: &Dict) -> Result<Dict> {
        match action {
            "crash_report" => return crash::request(db, me, data),
            "sync" => {
                self.purge(db, clock::time())?;
                let synced = self.sync(db, me, data)?;
                return Ok(synced.with("watchers", self.watchers(db, me)?));
            }
            "watch" => {
                let peer = code(data.get("peer"))?;
                if !is_friend(db, me, &peer)? {
                    return refuse("spectate_unavailable");
                }
                let until = clock::monotonic() + 12.0;
                let link = watch_link(me, &peer);
                let mut requests = lock(&self.watch_requests);
                let known = requests
                    .iter()
                    .position(|(viewer, target, _)| viewer == me && *target == peer);
                match known {
                    Some(index) => requests[index].2 = until,
                    None if requests.len() >= 4096 => return refuse("slow_down"),
                    None => requests.push((me.to_string(), peer, until)),
                }
                return Ok(Dict::new().with("link", link));
            }
            "delete_account" => {
                self.delete_account(db, me)?;
                commit(db)?;
                self.coop_packets.disconnect(Cut::Player(me));
                lock(&self.watch_requests)
                    .retain(|(viewer, target, _)| viewer != me && target != me);
            }
            "block" | "unblock" => {
                let other = code(data.get("code"))?;
                if other == me || !profile_exists(db, &other)? {
                    return refuse("unknown_friend");
                }
                if action == "unblock" {
                    exec(
                        db,
                        "DELETE FROM blocks WHERE blocker = ? AND blocked = ?",
                        [me, &other],
                    )?;
                    commit(db)?;
                    self.announce_block(me, &other, false);
                    return Ok(Dict::new());
                }
                exec(
                    db,
                    "INSERT OR IGNORE INTO blocks VALUES (?, ?)",
                    [me, &other],
                )?;
                friend(db, me, "remove_friend", &other)?;
                commit(db)?;
                self.coop_packets.disconnect(Cut::Friends(me, &other));
                self.announce_block(me, &other, true);
            }
            "report" => report(db, me, data)?,
            _ if coop::is_action(action) => return self.coop_action(db, me, action, data),
            "add_friend" | "accept_friend" | "remove_friend" => {
                let other = if action == "add_friend" {
                    self.resolve(db, me, data.get("code"))?
                } else {
                    code(data.get("code"))?
                };
                friend(db, me, action, &other)?;
                if action == "remove_friend" {
                    let links = rows(
                        db,
                        "SELECT l.id FROM coop_links l JOIN coop_sessions s ON s.id = l.session
                         WHERE (s.host = ? AND ? IN (l.left_player, l.right_player))
                            OR (s.host = ? AND ? IN (l.left_player, l.right_player))",
                        [me, &other, &other, me],
                    )?;
                    commit(db)?;
                    self.coop_packets.disconnect(Cut::Friends(me, &other));
                    for link in &links {
                        self.coop_packets.disconnect(Cut::Session(link.str("id")?));
                    }
                }
            }
            "create_room" | "join_room" => return join(db, me, action, data),
            "coop_name_color" => {
                let color = data.get("color").as_str().filter(|color| {
                    color.len() == 7
                        && color.starts_with('#')
                        && color.bytes().skip(1).all(|b| b.is_ascii_hexdigit())
                });
                let Some(color) = color else {
                    return refuse("invalid");
                };
                exec(
                    db,
                    "INSERT INTO coop_name_colors(player, color) VALUES (?, ?)
                     ON CONFLICT(player) DO UPDATE SET color = excluded.color",
                    [me, &color.to_lowercase()],
                )?;
            }
            "set_avatar" => {
                let species = match data.get("species") {
                    Value::Null => None,
                    Value::Int(species) if messages::AVATARS.contains(species) => Some(*species),
                    _ => return refuse("invalid_avatar"),
                };
                messages::set_avatar(db, me, species)?;
            }
            "battle_chat" => return self.battle_chat(db, me, data),
            "send_dm" => {
                let peer = code(data.get("peer"))?;
                if !is_friend(db, me, &peer)? {
                    return refuse("private_friend_required");
                }
                let body = text(data.get("body"), 500)?;
                let nonce = text(data.get("nonce"), 40)?;
                if !messages::send(db, me, &peer, &body, &nonce, clock::time() as i64)? {
                    return refuse("slow_down");
                }
            }
            "create_challenge" | "join_challenge" | "close_challenge" => {
                let room = member_room(db, me, &code(data.get("room"))?)?;
                if let Some(error) = progress::challenge_action(db, me, &room, action, data)? {
                    return refuse(error);
                }
            }
            "leave_room" | "rotate_invite" | "send" | "share_shiny" => {
                room_action(db, me, action, data)?;
            }
            _ => return refuse("invalid"),
        }
        Ok(Dict::new())
    }

    fn coop_action(&self, db: &Connection, me: &str, action: &str, data: &Dict) -> Result<Dict> {
        let kicked = if action == "coop_kick" {
            coop::kicked_links(db, data.get("session"), data)?
        } else {
            Vec::new()
        };
        let result = coop::request(db, me, action, data)?;
        if !kicked.is_empty() {
            commit(db)?;
            for link in &kicked {
                self.coop_packets.disconnect(Cut::Session(link));
            }
        }
        if action == "coop_close" {
            let session = data.str("session")?;
            let links = coop::session_links(db, session)?;
            commit(db)?;
            self.coop_packets.disconnect(Cut::Session(session));
            for link in &links {
                self.coop_packets.disconnect(Cut::Session(link));
            }
        }
        Ok(result)
    }

    fn battle_chat(&self, db: &Connection, me: &str, data: &Dict) -> Result<Dict> {
        let peer = self.link_peer(db, me, data.get("session"))?;
        let Some(body) = data.find("body") else {
            return Ok(Dict::new().with("messages", messages::thread(db, me, &peer)?));
        };
        let nonce = text(data.get("nonce"), 40)?;
        let body = text(body, 500)?;
        if !messages::send(db, me, &peer, &body, &nonce, clock::time() as i64)? {
            return refuse("slow_down");
        }
        let result = Dict::new().with("messages", messages::thread(db, me, &peer)?);
        let (first, second) = sorted(me, &peer);
        let sent = row(
            db,
            "SELECT id FROM direct_messages
             WHERE peer_a = ? AND peer_b = ? AND sender = ? AND nonce = ?",
            [first, second, me, &nonce],
        )?;
        Ok(match sent {
            Some(sent) => result.with("sent", sent.get("id").clone()),
            None => result,
        })
    }

    fn delete_account(&self, db: &Connection, me: &str) -> Result<()> {
        exec(
            db,
            "DELETE FROM friends WHERE sender = ? OR recipient = ?",
            [me, me],
        )?;
        exec(db, "DELETE FROM messages WHERE sender = ?", [me])?;
        for room in rows(db, "SELECT id FROM rooms WHERE owner = ?", [me])? {
            let room = room.str("id")?;
            let successor = row(
                db,
                "SELECT profile FROM members WHERE room = ? AND profile <> ? ORDER BY rowid LIMIT 1",
                [room, me],
            )?;
            hand_over(db, room, successor)?;
        }
        exec(db, "DELETE FROM members WHERE profile = ?", [me])?;
        exec(db, "DELETE FROM reports WHERE target = ?", [me])?;
        exec(db, "DELETE FROM profiles WHERE id = ?", [me])?;
        Ok(())
    }

    fn sync(&self, db: &Connection, me: &str, data: &Dict) -> Result<Dict> {
        let game = if data.get("game").truthy() {
            Some(text(data.get("game"), 40)?)
        } else {
            None
        };
        let team = match data.get("team") {
            Value::List(mons) if game.is_some() && mons.len() <= 6 => {
                Some(mons.iter().map(pokemon).collect::<Result<Vec<_>>>()?)
            }
            _ => None,
        };
        let now = clock::time() as i64;
        exec(
            db,
            "UPDATE profiles SET seen = ?, game = ?, team = ? WHERE id = ?",
            params![now, game, team.map(|team| Value::from(team).dumps()), me],
        )?;
        progress::record(db, me, game.as_deref(), data.get("progress"), now)?;
        let peer = match data.get("peer") {
            Value::Str(peer) if is_friend(db, me, peer)? => Some(peer.as_str()),
            Value::Odd(_) => return Err(Error::Invalid),
            _ => None,
        };
        let mut messages = match peer {
            Some(peer) => messages::thread(db, me, peer)?,
            None => Vec::new(),
        };
        let unread = if data.get("inbox").is_true() {
            messages::unread(db, me)?
        } else {
            Dict::new()
        };
        let mut friends = Vec::new();
        for row in rows(
            db,
            "SELECT p.id, p.nickname, p.seen, p.game, p.team, f.accepted, f.recipient, a.species AS avatar
             FROM friends f JOIN profiles p ON p.id = CASE WHEN f.sender = ? THEN f.recipient ELSE f.sender END
             LEFT JOIN profile_avatars a ON a.profile = p.id
             WHERE f.sender = ? OR f.recipient = ? ORDER BY p.nickname COLLATE NOCASE",
            [me, me, me],
        )? {
            let id = row.str("id")?;
            let accepted = row.get("accepted").truthy();
            let online = accepted && row.int("seen")? >= now - 20;
            let state = if accepted {
                "friend"
            } else if row.get("recipient").equals_str(me) {
                "incoming"
            } else {
                "outgoing"
            };
            let shown = |key: &str| {
                if online {
                    row.get(key).clone()
                } else {
                    Value::Null
                }
            };
            let team = match shown("team") {
                Value::Str(team) if !team.is_empty() => loads(&team)?,
                _ => Value::Null,
            };
            let waiting = match unread.find(id) {
                Some(count) if accepted => count.clone(),
                _ => 0.into(),
            };
            let compared = if accepted && data.get("compare").is_true() {
                progress::shared(db, id)?
            } else {
                Value::Null
            };
            friends.push(
                Dict::new()
                    .with("id", id)
                    .with("nickname", row.get("nickname").clone())
                    .with("online", online)
                    .with("state", state)
                    .with("game", shown("game"))
                    .with("team", team)
                    .with("avatar", row.get("avatar").clone())
                    .with("unread", waiting)
                    .with("progress", compared),
            );
        }
        let rooms = rows(
            db,
            "SELECT r.id, r.name, r.owner = m.profile AS owner,
                 CASE WHEN r.owner = m.profile THEN r.invite END AS invite
             FROM rooms r JOIN members m ON r.id = m.room WHERE m.profile = ? ORDER BY r.name COLLATE NOCASE",
            [me],
        )?;
        let mut challenge = Value::Null;
        let selected = rooms
            .iter()
            .find(|room| room.get("id").same(data.get("room")));
        if let (None, Some(room)) = (peer, selected) {
            let room = room.str("id")?;
            challenge = progress::active(db, room)?;
            messages = rows(
                db,
                "SELECT m.id, m.at, m.body, m.shiny, m.sender, p.nickname, a.species AS avatar FROM messages m
                 JOIN profiles p ON p.id = m.sender LEFT JOIN profile_avatars a ON a.profile = p.id
                 WHERE m.room = ? AND m.sender NOT IN (SELECT blocked FROM blocks WHERE blocker = ?)
                 AND m.sender NOT IN (SELECT blocker FROM blocks WHERE blocked = ?)
                 ORDER BY m.id DESC LIMIT 100",
                [room, me, me],
            )?;
            messages.reverse();
            for message in &mut messages {
                let shiny = match message.get("shiny").as_str() {
                    Some(shiny) if !shiny.is_empty() => loads(shiny)?,
                    _ => continue,
                };
                message.set("shiny", shiny);
            }
        }
        let trophies: Vec<Value> = rows(
            db,
            "SELECT trophy FROM challenge_trophies WHERE profile = ?",
            [me],
        )?
        .iter()
        .map(|row| row.get("trophy").clone())
        .collect();
        let leaders = progress::ranking(db, data.get("rankGame"), data.get("rankMetric"))?;
        let blocked = rows(
            db,
            "SELECT p.id, p.nickname FROM blocks b JOIN profiles p ON p.id = b.blocked
             WHERE b.blocker = ? ORDER BY p.nickname COLLATE NOCASE",
            [me],
        )?;
        let color = row(
            db,
            "SELECT color FROM coop_name_colors WHERE player = ?",
            [me],
        )?;
        Ok(Dict::new()
            .with("me", me)
            .with("short", self.short_of(db, me)?)
            .with(
                "nameColor",
                color.map_or(Value::Null, |row| row.get("color").clone()),
            )
            .with("friends", friends)
            .with("rooms", rooms)
            .with("messages", messages)
            .with("peer", peer)
            .with("unread", unread)
            .with("avatar", messages::avatar(db, me)?)
            .with("avatarChoices", messages::AVATARS.to_vec())
            .with("challenge", challenge)
            .with("trophies", trophies)
            .with("ranking", leaders)
            .with("blocked", blocked))
    }
}

impl Access for SocialStore {
    fn pair(&self, token: &str, link: &str) -> Result<(String, String)> {
        self.coop_pair(token, link)
    }

    fn blocked_peers(&self, me: &str) -> Result<BTreeSet<String>> {
        rows(
            &self.connect()?,
            "SELECT blocked FROM blocks WHERE blocker = ? UNION SELECT blocker FROM blocks WHERE blocked = ?",
            [me, me],
        )?
        .iter()
        .map(|row| Ok(row.str("blocked")?.to_string()))
        .collect()
    }

    fn chat_author(&self, player: &str) -> Result<Dict> {
        row(
            &self.connect()?,
            "SELECT p.nickname, a.species AS avatar
             FROM profiles p LEFT JOIN profile_avatars a ON a.profile = p.id WHERE p.id = ?",
            [player],
        )?
        .ok_or(Error::Refused("identity".into()))
    }

    fn notice(&self, me: &str, peer: &str, identifier: i64) -> Result<Option<Dict>> {
        let (first, second) = sorted(me, peer);
        row(
            &self.connect()?,
            "SELECT m.id, m.body, p.nickname
             FROM direct_messages m JOIN profiles p ON p.id = m.sender
             WHERE m.id = ? AND m.peer_a = ? AND m.peer_b = ? AND m.sender = ? AND m.at >= ?
             AND NOT EXISTS (SELECT 1 FROM blocks WHERE (blocker = ? AND blocked = ?) OR (blocker = ? AND blocked = ?))",
            params![
                identifier,
                first,
                second,
                me,
                clock::time() as i64 - 25,
                me,
                peer,
                peer,
                me
            ],
        )
    }
}

fn profile_exists(db: &Connection, id: &str) -> Result<bool> {
    exists(db, "SELECT 1 FROM profiles WHERE id = ?", [id])
}

fn friend(db: &Connection, me: &str, action: &str, other: &str) -> Result<()> {
    if other == me || !profile_exists(db, other)? {
        return refuse("unknown_friend");
    }
    if action == "remove_friend" {
        exec(
            db,
            "DELETE FROM friends WHERE (sender = ? AND recipient = ?) OR (sender = ? AND recipient = ?)",
            [me, other, other, me],
        )?;
        return messages::forget(db, me, other);
    }
    if is_blocked(db, me, other)? {
        return refuse("unknown_friend");
    }
    let incoming = exists(
        db,
        "SELECT 1 FROM friends WHERE sender = ? AND recipient = ?",
        [other, me],
    )?;
    if action == "accept_friend" || incoming {
        exec(
            db,
            "UPDATE friends SET accepted = 1 WHERE sender = ? AND recipient = ?",
            [other, me],
        )?;
        return Ok(());
    }
    if count(
        db,
        "SELECT count(*) FROM friends WHERE sender = ? OR recipient = ?",
        [me, me],
    )? >= 100
    {
        return refuse("limit");
    }
    exec(
        db,
        "INSERT OR IGNORE INTO friends VALUES (?, ?, 0)",
        [me, other],
    )?;
    Ok(())
}

fn hand_over(db: &Connection, room: &str, successor: Option<Dict>) -> Result<()> {
    match successor {
        Some(successor) => exec(
            db,
            "UPDATE rooms SET owner = ?, invite = ? WHERE id = ?",
            [successor.str("profile")?, &token_code()?, room],
        )?,
        None => exec(db, "DELETE FROM rooms WHERE id = ?", [room])?,
    };
    Ok(())
}

fn report(db: &Connection, me: &str, data: &Dict) -> Result<()> {
    let target = code(data.get("code"))?;
    let reason = data
        .get("reason")
        .as_str()
        .filter(|reason| REPORT_REASONS.contains(reason) && target != me);
    let Some(reason) = reason else {
        return refuse("invalid");
    };
    let Some(found) = row(db, "SELECT nickname FROM profiles WHERE id = ?", [&target])? else {
        return refuse("unknown_friend");
    };
    let now = clock::time() as i64;
    if count(
        db,
        "SELECT count(*) FROM reports WHERE reporter = ? AND at >= ?",
        params![me, now - 86400],
    )? >= 20
    {
        return refuse("slow_down");
    }
    let mut room = None;
    let mut excerpt = Vec::new();
    if data.get("room").truthy() {
        let found = member_room(db, me, &code(data.get("room"))?)?;
        let id = found.str("id")?.to_string();
        excerpt = rows(
            db,
            "SELECT body FROM messages WHERE room = ? AND sender = ? AND body IS NOT NULL ORDER BY id DESC LIMIT 10",
            [&id, &target],
        )?
        .iter()
        .map(|row| row.get("body").clone())
        .collect();
        room = Some(id);
    } else if is_friend(db, me, &target)? || messages::has_thread(db, me, &target)? {
        excerpt = messages::recent_from(db, me, &target, 10)?;
    }
    excerpt.reverse();
    exec(
        db,
        "INSERT INTO reports(reporter, target, nickname, at, reason, room, excerpt) VALUES (?, ?, ?, ?, ?, ?, ?)",
        params![
            me,
            target,
            found.str("nickname")?,
            now,
            reason,
            room,
            Value::List(excerpt).dumps_raw()
        ],
    )?;
    Ok(())
}

fn join(db: &Connection, me: &str, action: &str, data: &Dict) -> Result<Dict> {
    if count(db, "SELECT count(*) FROM members WHERE profile = ?", [me])? >= 20 {
        return refuse("limit");
    }
    let room = if action == "join_room" {
        let Some(room) = row(
            db,
            "SELECT id FROM rooms WHERE invite = ?",
            [&code(data.get("code"))?],
        )?
        else {
            return refuse("unknown_room");
        };
        let room = room.str("id")?.to_string();
        if count(db, "SELECT count(*) FROM members WHERE room = ?", [&room])? >= 50 {
            return refuse("limit");
        }
        room
    } else {
        let room = token_code()?;
        exec(
            db,
            "INSERT INTO rooms VALUES (?, ?, ?, ?)",
            [&room, &text(data.get("name"), 40)?, me, &token_code()?],
        )?;
        room
    };
    exec(
        db,
        "INSERT OR IGNORE INTO members VALUES (?, ?)",
        [&room, me],
    )?;
    Ok(Dict::new().with("room", room))
}

fn member_room(db: &Connection, me: &str, room: &str) -> Result<Dict> {
    match row(
        db,
        "SELECT r.* FROM rooms r JOIN members m ON r.id = m.room
         WHERE r.id = ? AND m.profile = ?",
        [room, me],
    )? {
        Some(room) => Ok(room),
        None => refuse("unknown_room"),
    }
}

fn room_action(db: &Connection, me: &str, action: &str, data: &Dict) -> Result<()> {
    let room = member_room(db, me, &code(data.get("room"))?)?;
    let id = room.str("id")?;
    let owner = room.get("owner").equals_str(me);
    if action == "leave_room" {
        exec(
            db,
            "DELETE FROM members WHERE room = ? AND profile = ?",
            [id, me],
        )?;
        if owner {
            let successor = row(
                db,
                "SELECT profile FROM members WHERE room = ? ORDER BY rowid LIMIT 1",
                [id],
            )?;
            hand_over(db, id, successor)?;
        }
        return Ok(());
    }
    if action == "rotate_invite" {
        if !owner {
            return refuse("forbidden");
        }
        exec(
            db,
            "UPDATE rooms SET invite = ? WHERE id = ?",
            [&token_code()?, id],
        )?;
        return Ok(());
    }
    let nonce = text(data.get("nonce"), 40)?;
    if exists(
        db,
        "SELECT 1 FROM messages WHERE room = ? AND sender = ? AND nonce = ?",
        [id, me, &nonce],
    )? {
        return Ok(());
    }
    let now = clock::time() as i64;
    if count(
        db,
        "SELECT count(*) FROM messages WHERE room = ? AND sender = ? AND at >= ?",
        params![id, me, now - 10],
    )? >= 8
    {
        return refuse("slow_down");
    }
    let (body, shiny) = if action == "send" {
        (Some(text(data.get("body"), 500)?), None)
    } else {
        let mon = pokemon(data.get("pokemon"))?;
        if !mon.get("shiny").is_true() {
            return refuse("invalid");
        }
        (None, Some(Value::Dict(mon).dumps()))
    };
    exec(
        db,
        "INSERT INTO messages(room, sender, at, body, shiny, nonce) VALUES (?, ?, ?, ?, ?, ?)",
        params![id, me, now, body, shiny, nonce],
    )?;
    exec(
        db,
        "DELETE FROM messages WHERE room = ? AND id IN (
             SELECT id FROM messages WHERE room = ? ORDER BY id DESC LIMIT -1 OFFSET 250)",
        [id, id],
    )?;
    Ok(())
}
