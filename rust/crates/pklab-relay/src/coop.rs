use rusqlite::{params, Connection};

use crate::clock;
use crate::db::{bind, count, exec, exists, has_column, row, rows};
use crate::error::{refuse, Error, Result};
use crate::messages::{is_blocked, is_friend};
use crate::progress::valid_game;
use crate::text::{is_code, is_lower_hex, token_link};
use crate::value::{Dict, Value};
use crate::{soul, trade};

const ACTIONS: [&str; 11] = [
    "coop_create",
    "coop_list",
    "coop_join",
    "coop_state",
    "coop_checkpoint",
    "coop_saved",
    "coop_close",
    "coop_move",
    "coop_live_win",
    "coop_invite",
    "coop_kick",
];
const LIVE_GAMES: [&str; 2] = ["POKEMON B2", "POKEMON W2"];
const LIVE_WINS: [&str; 3] = [
    "aspertia.gym.pedro",
    "aspertia.gym.serena",
    "aspertia.gym.cheren",
];

struct Member {
    player: String,
    seat: i64,
    joined: bool,
    saved: i64,
}

pub fn is_action(action: &str) -> bool {
    ACTIONS.contains(&action) || trade::ACTIONS.contains(&action) || soul::ACTIONS.contains(&action)
}

pub fn install(db: &Connection) -> Result<()> {
    db.execute_batch(include_str!("sql/coop.sql"))?;
    if !has_column(db, "coop_sessions", "closed_at")? {
        db.execute_batch("ALTER TABLE coop_sessions ADD COLUMN closed_at REAL NOT NULL DEFAULT 0")?;
    }
    for session in rows(
        db,
        "SELECT id, host, guest FROM coop_sessions s WHERE joined = 1 AND closed = 0
         AND NOT EXISTS (SELECT 1 FROM coop_links WHERE session = s.id AND left_player = s.host AND right_player = s.guest)",
        [],
    )? {
        exec(
            db,
            "INSERT INTO coop_links VALUES (?, ?, ?, ?)",
            [
                &token_link()?,
                session.str("id")?,
                session.str("host")?,
                session.str("guest")?,
            ],
        )?;
    }
    trade::install(db)?;
    soul::install(db)
}

fn session_id(value: &Value) -> Result<&str> {
    match value.as_str().filter(|text| is_lower_hex(text, 32)) {
        Some(text) => Ok(text),
        None => refuse("unknown_coop_session"),
    }
}

fn player_code(value: &Value) -> Result<&str> {
    match value.as_str().filter(|text| is_code(text)) {
        Some(text) => Ok(text),
        None => refuse("invalid_code"),
    }
}

fn revision(value: &Value) -> Result<i64> {
    match value.int_in(1, 1_000_000) {
        Some(value) => Ok(value),
        None => refuse("invalid"),
    }
}

fn members(db: &Connection, row: &Dict) -> Result<Vec<Member>> {
    let host = row.str("host")?;
    let mut members = vec![Member {
        player: host.to_string(),
        seat: 0,
        joined: true,
        saved: row.int("host_saved")?,
    }];
    for guest in rows(
        db,
        "SELECT player, seat, joined, saved FROM coop_members WHERE session = ?
         UNION ALL SELECT ?, 1, ?, ?
         ORDER BY seat",
        params![
            row.str("id")?,
            row.str("guest")?,
            row.int("joined")?,
            row.int("guest_saved")?
        ],
    )? {
        let (player, joined) = (guest.str("player")?, guest.int("joined")?);
        if joined >= 0 && is_friend(db, host, player)? {
            members.push(Member {
                player: player.to_string(),
                seat: guest.int("seat")?,
                joined: joined != 0,
                saved: guest.int("saved")?,
            });
        }
    }
    Ok(members)
}

fn saved_revisions(members: &[Member]) -> Vec<(String, i64)> {
    let mut saved: Vec<(String, i64)> = Vec::new();
    for member in members.iter().filter(|member| member.joined) {
        match saved
            .iter_mut()
            .find(|(player, _)| *player == member.player)
        {
            Some(entry) => entry.1 = member.saved,
            None => saved.push((member.player.clone(), member.saved)),
        }
    }
    saved
}

fn saved_of(saved: &[(String, i64)], me: &str) -> Option<i64> {
    saved
        .iter()
        .find(|(player, _)| player == me)
        .map(|(_, revision)| *revision)
}

fn confirmed(saved: &[(String, i64)]) -> i64 {
    saved
        .iter()
        .map(|(_, revision)| *revision)
        .min()
        .unwrap_or(0)
}

fn anyone_joined(members: &[Member]) -> bool {
    members
        .iter()
        .any(|member| member.seat != 0 && member.joined)
}

fn host_away(db: &Connection, row: &Dict) -> Result<bool> {
    Ok(
        match crate::db::row(
            db,
            "SELECT seen FROM profiles WHERE id = ?",
            [row.str("host")?],
        )? {
            Some(seen) => seen.int("seen")? < clock::time() as i64 - 20,
            None => true,
        },
    )
}

fn steers(db: &Connection, row: &Dict, members: &[Member], me: &str) -> Result<bool> {
    if row.get("host").equals_str(me) {
        return Ok(true);
    }
    Ok(members
        .iter()
        .any(|member| member.player == me && member.joined)
        && host_away(db, row)?)
}

struct Link {
    id: String,
    peer: String,
    offer: bool,
}

fn links(db: &Connection, row: &Dict, members: &[Member], me: &str) -> Result<Vec<Link>> {
    let seat = |player: &str| {
        members
            .iter()
            .rfind(|member| member.joined && member.player == player)
            .map(|member| member.seat)
    };
    let mut found = Vec::new();
    if seat(me).is_none() {
        return Ok(found);
    }
    for link in rows(
        db,
        "SELECT * FROM coop_links WHERE session = ? AND (left_player = ? OR right_player = ?)",
        [row.str("id")?, me, me],
    )? {
        let (left, right) = (link.str("left_player")?, link.str("right_player")?);
        let other = if me == left { right } else { left };
        if let (Some(first), Some(second)) = (seat(left), seat(right)) {
            if first < second && !is_blocked(db, me, other)? {
                found.push(Link {
                    id: link.str("id")?.to_string(),
                    peer: other.to_string(),
                    offer: me == left,
                });
            }
        }
    }
    Ok(found)
}

fn connect_member(db: &Connection, row: &Dict, me: &str) -> Result<()> {
    let members = members(db, row)?;
    let seat = members
        .iter()
        .find(|member| member.player == me)
        .map(|member| member.seat)
        .ok_or(Error::Crash("member seat"))?;
    for member in &members {
        if member.player == me || !member.joined || is_blocked(db, me, &member.player)? {
            continue;
        }
        let (left, right) = if seat < member.seat {
            (me, member.player.as_str())
        } else {
            (member.player.as_str(), me)
        };
        exec(
            db,
            "INSERT INTO coop_links VALUES (?, ?, ?, ?)
             ON CONFLICT(session, left_player, right_player) DO NOTHING",
            [&token_link()?, row.str("id")?, left, right],
        )?;
    }
    Ok(())
}

fn invite(db: &Connection, row: &Dict, me: &str, data: &Dict) -> Result<()> {
    if !row.get("host").equals_str(me) {
        return refuse("forbidden");
    }
    let peer = player_code(data.get("peer"))?;
    if !valid_game(row.str("game")?) || !is_friend(db, me, peer)? {
        return refuse("private_friend_required");
    }
    let (session, guest, joined) = (row.str("id")?, row.str("guest")?, row.int("joined")?);
    if peer == guest && joined >= 0 {
        return Ok(());
    }
    let occupied = rows(
        db,
        "SELECT seat, player FROM coop_members WHERE session = ?",
        [session],
    )?;
    if occupied
        .iter()
        .any(|member| member.get("player").equals_str(peer))
    {
        return Ok(());
    }
    if joined < 0 || !is_friend(db, me, guest)? {
        exec(
            db,
            "UPDATE coop_sessions SET guest = ?, joined = 0, guest_saved = 0 WHERE id = ?",
            [peer, session],
        )?;
        return Ok(());
    }
    let free = [2, 3].into_iter().find(|&seat| {
        !occupied
            .iter()
            .any(|member| member.get("seat").equals_int(seat))
    });
    let Some(seat) = free else {
        return refuse("coop_party_full");
    };
    exec(
        db,
        "INSERT INTO coop_members(session, player, seat) VALUES (?, ?, ?)",
        params![session, peer, seat],
    )?;
    Ok(())
}

pub fn kicked_links(db: &Connection, session: &Value, data: &Dict) -> Result<Vec<String>> {
    let (session, peer) = (bind(session)?, bind(data.get("peer"))?);
    rows(
        db,
        "SELECT id FROM coop_links WHERE session = ? AND ? IN (left_player, right_player)",
        params![session, peer],
    )?
    .iter()
    .map(|row| Ok(row.str("id")?.to_string()))
    .collect()
}

pub fn session_links(db: &Connection, session: &str) -> Result<Vec<String>> {
    rows(db, "SELECT id FROM coop_links WHERE session = ?", [session])?
        .iter()
        .map(|row| Ok(row.str("id")?.to_string()))
        .collect()
}

fn kick(db: &Connection, row: &Dict, me: &str, data: &Dict) -> Result<()> {
    let peer = player_code(data.get("peer"))?;
    if !row.get("host").equals_str(me) || peer == me {
        return refuse("forbidden");
    }
    let session = row.str("id")?;
    if row.get("guest").equals_str(peer) && row.int("joined")? >= 0 {
        exec(
            db,
            "UPDATE coop_sessions SET joined = -1, guest_saved = 0 WHERE id = ?",
            [session],
        )?;
    } else if exec(
        db,
        "DELETE FROM coop_members WHERE session = ? AND player = ?",
        [session, peer],
    )? == 0
    {
        return refuse("invalid");
    }
    exec(
        db,
        "DELETE FROM coop_soul_ready WHERE session = ? AND player = ?",
        [session, peer],
    )?;
    Ok(())
}

fn view(db: &Connection, row: &Dict, me: &str) -> Result<Dict> {
    let session = row.str("id")?;
    let latest = crate::db::row(
        db,
        "SELECT event FROM coop_checkpoints WHERE session = ? AND revision = ?",
        params![session, row.int("revision")?],
    )?;
    let members = members(db, row)?;
    let saved = saved_revisions(&members);
    let mut party = Dict::new();
    for member in &members {
        let profile = crate::db::row(
            db,
            "SELECT p.nickname, appearance.color
             FROM profiles p LEFT JOIN coop_name_colors appearance ON appearance.player = p.id
             WHERE p.id = ?",
            [&member.player],
        )?
        .ok_or(Error::Crash("member profile"))?;
        party.set(
            &member.player,
            Dict::new()
                .with("seat", member.seat)
                .with("joined", member.joined)
                .with("nickname", profile.get("nickname").clone())
                .with("nameColor", profile.get("color").clone()),
        );
    }
    let links: Vec<Dict> = links(db, row, &members, me)?
        .into_iter()
        .map(|link| {
            Dict::new()
                .with("id", link.id)
                .with("peer", link.peer)
                .with("offer", link.offer)
        })
        .collect();
    let ready = if valid_game(row.str("game")?) && (2..=soul::MAX_PLAYERS).contains(&party.len()) {
        soul::readiness(db, session)?
    } else {
        Vec::new()
    };
    let (planned, started) = soul::flags(db, session)?;
    let confirmed = confirmed(&saved);
    let saved = saved
        .into_iter()
        .fold(Dict::new(), |found, (player, revision)| {
            found.with(&player, revision)
        });
    Ok(Dict::new()
        .with("id", session)
        .with("host", row.get("host").clone())
        .with("guest", row.get("guest").clone())
        .with("members", party)
        .with("links", links)
        .with("game", row.get("game").clone())
        .with("rom", row.get("rom").clone())
        .with("joined", anyone_joined(&members))
        .with("closed", row.get("closed").truthy())
        .with("revision", row.get("revision").clone())
        .with("automatic_transport", true)
        .with("transport_version", 2)
        .with(
            "checkpoint",
            latest.map_or(Value::Null, |latest| latest.get("event").clone()),
        )
        .with("live_wins", live_wins(db, row)?)
        .with("saved", saved)
        .with("confirmed", confirmed)
        .with("soulReady", ready)
        .with("soulPlanned", planned)
        .with("soulStarted", started)
        .with("soulRules", soul::rules(db, session)?)
        .with("hostAway", host_away(db, row)?))
}

fn live_wins(db: &Connection, row: &Dict) -> Result<Vec<String>> {
    rows(
        db,
        "SELECT event FROM coop_checkpoints WHERE session = ? AND event GLOB 'live.*' ORDER BY revision",
        [row.str("id")?],
    )?
    .iter()
    .map(|entry| {
        let event = entry.str("event")?;
        Ok(event.strip_prefix("live.").unwrap_or(event).to_string())
    })
    .collect()
}

fn find(db: &Connection, session: &str, me: &str) -> Result<Dict> {
    if let Some(found) = row(db, "SELECT * FROM coop_sessions WHERE id = ?", [session])? {
        if members(db, &found)?
            .iter()
            .any(|member| member.player == me)
        {
            return Ok(found);
        }
    }
    refuse("unknown_coop_session")
}

fn create(db: &Connection, me: &str, data: &Dict) -> Result<Dict> {
    let guest = player_code(data.get("peer"))?;
    let Some(nonce) = data
        .get("nonce")
        .as_str()
        .filter(|nonce| is_lower_hex(nonce, 32))
    else {
        return refuse("invalid");
    };
    let (Some(rom), Some(game)) = (
        data.get("rom").as_str().filter(|rom| is_lower_hex(rom, 64)),
        data.get("game").as_str().filter(|game| valid_game(game)),
    ) else {
        return refuse("coop_rom_required");
    };
    if !is_friend(db, me, guest)? {
        return refuse("private_friend_required");
    }
    if let Some(existing) = row(
        db,
        "SELECT * FROM coop_sessions WHERE host = ? AND nonce = ?",
        [me, nonce],
    )? {
        if existing.str("guest")? != guest
            || existing.str("game")? != game
            || existing.str("rom")? != rom
        {
            return refuse("coop_request_conflict");
        }
        return view(db, &existing, me);
    }
    if count(
        db,
        "SELECT COUNT(*) FROM coop_sessions WHERE host = ? AND closed = 0",
        [me],
    )? >= 20
    {
        return refuse("coop_limit");
    }
    let session = token_link()?;
    exec(
        db,
        "INSERT INTO coop_sessions(id, host, guest, game, rom, nonce) VALUES (?, ?, ?, ?, ?, ?)",
        [&session, me, guest, game, rom, nonce],
    )?;
    view(db, &find(db, &session, me)?, me)
}

fn is_event(event: &str) -> bool {
    let plain = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit();
    (1..=80).contains(&event.len())
        && event.bytes().next().is_some_and(plain)
        && event
            .bytes()
            .all(|b| plain(b) || matches!(b, b'_' | b'.' | b'-'))
}

fn save_pending(db: &Connection, row: &Dict) -> Result<bool> {
    Ok(confirmed(&saved_revisions(&members(db, row)?)) != row.int("revision")?)
}

fn checkpoint(db: &Connection, row: &Dict, data: &Dict) -> Result<()> {
    let revision = revision(data.get("revision"))?;
    let Some(event) = data.get("event").as_str().filter(|event| is_event(event)) else {
        return refuse("invalid");
    };
    if event.starts_with("live.") || !live_wins(db, row)?.is_empty() {
        return refuse("invalid");
    }
    if let Some(existing) = crate::db::row(
        db,
        "SELECT revision FROM coop_checkpoints WHERE session = ? AND event = ?",
        [row.str("id")?, event],
    )? {
        if existing.int("revision")? != revision {
            return refuse("coop_revision_conflict");
        }
        return Ok(());
    }
    if revision != row.int("revision")? + 1 {
        return refuse("coop_revision_conflict");
    }
    if save_pending(db, row)? {
        return refuse("coop_save_pending");
    }
    record_checkpoint(db, row, revision, event)
}

fn live_win(db: &Connection, row: &Dict, data: &Dict) -> Result<()> {
    let event = data
        .get("event")
        .as_str()
        .filter(|event| LIVE_WINS.contains(event));
    let (true, Some(event)) = (LIVE_GAMES.contains(&row.str("game")?), event) else {
        return refuse("coop_story_unsupported");
    };
    let wins = live_wins(db, row)?;
    let won = |trainer: &str| wins.iter().any(|win| win == trainer);
    if won(event) {
        return Ok(());
    }
    if wins.is_empty() && save_pending(db, row)? {
        return refuse("coop_save_pending");
    }
    if event == LIVE_WINS[2] && !LIVE_WINS[..2].iter().all(|trainer| won(trainer)) {
        return refuse("coop_story_prerequisite");
    }
    record_checkpoint(db, row, row.int("revision")? + 1, &format!("live.{event}"))
}

fn record_checkpoint(db: &Connection, row: &Dict, revision: i64, event: &str) -> Result<()> {
    let session = row.str("id")?;
    exec(
        db,
        "INSERT INTO coop_checkpoints(session, revision, event) VALUES (?, ?, ?)",
        params![session, revision, event],
    )?;
    exec(
        db,
        "UPDATE coop_sessions SET revision = ? WHERE id = ?",
        params![revision, session],
    )?;
    Ok(())
}

fn save(db: &Connection, row: &Dict, me: &str, data: &Dict) -> Result<()> {
    let revision = revision(data.get("revision"))?;
    let previous = saved_of(&saved_revisions(&members(db, row)?), me)
        .ok_or(Error::Crash("member revision"))?;
    if revision <= previous {
        return Ok(());
    }
    if revision != row.int("revision")? {
        return refuse("coop_revision_conflict");
    }
    let session = row.str("id")?;
    if row.get("host").equals_str(me) {
        exec(
            db,
            "UPDATE coop_sessions SET host_saved = ? WHERE id = ?",
            params![revision, session],
        )?;
    } else if row.get("guest").equals_str(me) {
        exec(
            db,
            "UPDATE coop_sessions SET guest_saved = ? WHERE id = ?",
            params![revision, session],
        )?;
    } else {
        exec(
            db,
            "UPDATE coop_members SET saved = ? WHERE session = ? AND player = ?",
            params![revision, session, me],
        )?;
    }
    Ok(())
}

fn movement(db: &Connection, row: &Dict, me: &str, data: &Dict) -> Result<Dict> {
    const EDGE: i64 = 0x2000 << 16;
    const LIMITS: [(&str, i64, i64); 5] = [
        ("zone", 2, 614),
        ("x", 0, EDGE - 1),
        ("height", -EDGE, EDGE - 1),
        ("z", 0, EDGE - 1),
        ("facing", 0, 3),
    ];
    let (host, guest) = (row.str("host")?, row.str("guest")?);
    if !LIVE_GAMES.contains(&row.str("game")?)
        || (me != host && me != guest)
        || row.int("joined")? != 1
    {
        return refuse("coop_movement_unsupported");
    }
    let peer_id = if me == host { guest } else { host };
    let Some(sequence) = data.get("sequence").int_in(1, (1 << 53) - 1) else {
        return refuse("invalid");
    };
    let mut values = [None; 5];
    match data.get("pose") {
        Value::Null => {}
        Value::Dict(pose) => {
            for (slot, (key, low, high)) in values.iter_mut().zip(LIMITS) {
                *slot = pose.get(key).int_in(low, high);
                if slot.is_none() {
                    return refuse("invalid");
                }
            }
        }
        _ => return refuse("invalid"),
    }
    let session = row.str("id")?;
    let now = clock::time();
    let [zone, x, height, z, facing] = values;
    exec(
        db,
        "INSERT INTO coop_positions(session, player, sequence, received, zone, x, height, z, facing)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT(session, player) DO UPDATE SET sequence = excluded.sequence, received = excluded.received,
             zone = excluded.zone, x = excluded.x, height = excluded.height, z = excluded.z, facing = excluded.facing
         WHERE excluded.sequence > coop_positions.sequence",
        params![session, me, sequence, now, zone, x, height, z, facing],
    )?;
    let local = crate::db::row(
        db,
        "SELECT zone, sequence, received FROM coop_positions WHERE session = ? AND player = ?",
        [session, me],
    )?
    .ok_or(Error::Crash("position"))?;
    let peer = if (0.0..=3.0).contains(&(now - local.float("received")?)) {
        crate::db::row(
            db,
            "SELECT zone, x, height, z, facing, sequence FROM coop_positions
             WHERE session = ? AND player = ? AND zone = ? AND received BETWEEN ? AND ?",
            params![session, peer_id, bind(local.get("zone"))?, now - 3.0, now],
        )?
    } else {
        None
    };
    Ok(Dict::new()
        .with("sequence", local.get("sequence").clone())
        .with("peer", peer))
}

pub fn pair(db: &Connection, me: &str, session: &Value) -> Result<String> {
    let session = session_id(session)?;
    let link = row(db, "SELECT session FROM coop_links WHERE id = ?", [session])?;
    let target = match &link {
        Some(link) => link.str("session")?,
        None => session,
    };
    let row = find(db, target, me)?;
    if row.get("closed").truthy() || !valid_game(row.str("game")?) {
        return refuse("coop_session_inactive");
    }
    for entry in links(db, &row, &members(db, &row)?, me)? {
        if entry.id == session {
            return Ok(entry.peer);
        }
    }
    refuse("coop_session_inactive")
}

pub fn request(db: &Connection, me: &str, action: &str, data: &Dict) -> Result<Dict> {
    if action == "coop_list" {
        let mut sessions = Vec::new();
        for row in rows(
            db,
            "SELECT * FROM coop_sessions WHERE closed = 0 AND
             (host = ? OR guest = ? OR id IN (SELECT session FROM coop_members WHERE player = ?))
             ORDER BY rowid DESC LIMIT 100",
            [me, me, me],
        )? {
            if members(db, &row)?.iter().any(|member| member.player == me) {
                sessions.push(view(db, &row, me)?);
            }
        }
        return Ok(Dict::new().with("sessions", sessions));
    }
    if action == "coop_create" {
        return Ok(Dict::new().with("session", create(db, me, data)?));
    }
    let session = session_id(data.get("session"))?;
    if trade::ACTIONS.contains(&action) {
        let peer = player_code(data.get("peer"))?;
        let row = row(db, "SELECT * FROM coop_sessions WHERE id = ?", [session])?;
        if peer == me {
            return refuse("coop_trade_unavailable");
        }
        let allowed = match row {
            Some(row) => {
                let active = saved_revisions(&members(db, &row)?);
                !row.get("closed").truthy()
                    && valid_game(row.str("game")?)
                    && saved_of(&active, me).is_some()
                    && saved_of(&active, peer).is_some()
                    && !is_blocked(db, me, peer)?
            }
            None => false,
        };
        return trade::request(db, session, me, peer, action, data, allowed);
    }
    let row = find(db, session, me)?;
    let seen = |row: &Dict| Ok(Dict::new().with("session", view(db, row, me)?));
    if action == "coop_state" {
        return seen(&row);
    }
    if row.get("closed").truthy() {
        return refuse("coop_session_closed");
    }
    let members = members(db, &row)?;
    let saved = saved_revisions(&members);
    let host = row.get("host").equals_str(me);
    let guest = row.get("guest").equals_str(me);
    if action == "coop_soul_rules" {
        if !steers(db, &row, &members, me)? || !valid_game(row.str("game")?) {
            return refuse("forbidden");
        }
        soul::set_rules(db, session, data.get("rules"))?;
        return seen(&row);
    }
    if action == "coop_soul_plan" {
        if !host || !valid_game(row.str("game")?) {
            return refuse("forbidden");
        }
        soul::plan(db, session)?;
        return seen(&row);
    }
    if soul::ACTIONS.contains(&action) {
        if !valid_game(row.str("game")?) || !(2..=soul::MAX_PLAYERS).contains(&members.len()) {
            return refuse("coop_soul_duo");
        }
        let players: Vec<String> = saved.into_iter().map(|(player, _)| player).collect();
        return soul::request(db, session, me, &players, action, data);
    }
    match action {
        "coop_close" => {
            let extra = exists(
                db,
                "SELECT 1 FROM coop_members WHERE session = ?",
                [session],
            )?;
            if !host && (extra || !guest) {
                if saved_of(&saved, me).map_or(Ok(false), |mine| {
                    Ok::<_, Error>(mine != row.int("revision")?)
                })? {
                    return refuse("coop_save_pending");
                }
                if guest {
                    exec(
                        db,
                        "UPDATE coop_sessions SET joined = -1, guest_saved = 0 WHERE id = ?",
                        [session],
                    )?;
                } else {
                    exec(
                        db,
                        "DELETE FROM coop_members WHERE session = ? AND player = ?",
                        [session, me],
                    )?;
                }
                return Ok(Dict::new().with("session", Value::Null));
            }
            if anyone_joined(&members) && confirmed(&saved) != row.int("revision")? {
                return refuse("coop_save_pending");
            }
            exec(
                db,
                "UPDATE coop_sessions SET closed = 1, closed_at = ? WHERE id = ?",
                params![clock::time(), session],
            )?;
        }
        "coop_invite" => invite(db, &row, me, data)?,
        "coop_kick" => kick(db, &row, me, data)?,
        "coop_join" => {
            if host {
                return refuse("unknown_coop_session");
            }
            if !data.get("game").equals_str(row.str("game")?)
                || !data.get("rom").equals_str(row.str("rom")?)
            {
                return refuse("coop_incompatible_rom");
            }
            if guest {
                exec(
                    db,
                    "UPDATE coop_sessions SET joined = 1 WHERE id = ?",
                    [session],
                )?;
            } else {
                exec(
                    db,
                    "UPDATE coop_members SET joined = 1 WHERE session = ? AND player = ?",
                    [session, me],
                )?;
            }
            connect_member(db, &find(db, session, me)?, me)?;
        }
        _ => {
            if saved_of(&saved, me).is_none() || !anyone_joined(&members) {
                return refuse("coop_guest_pending");
            }
            match action {
                "coop_checkpoint" => checkpoint(db, &row, data)?,
                "coop_live_win" => live_win(db, &row, data)?,
                "coop_saved" => save(db, &row, me, data)?,
                "coop_move" => return movement(db, &row, me, data),
                _ => {}
            }
        }
    }
    seen(&find(db, session, me)?)
}
