use std::collections::HashMap;
use std::sync::Mutex;

use rusqlite::Connection;

use crate::clock;
use crate::coop;
use crate::error::{refuse, Result};
use crate::text::{b64decode, is_lower_hex};
use crate::transport::lock;
use crate::value::Dict;

const MAX_FRAME: usize = 24 * 1024;
pub const MAX_SPECTATE_BODY: usize = MAX_FRAME * 4 / 3 + 512;
const LEASE: f64 = 2.5;

pub fn jpeg_size_ok(jpeg: &[u8], max_width: usize, max_height: usize) -> bool {
    if !jpeg.starts_with(&[0xff, 0xd8]) || !jpeg.ends_with(&[0xff, 0xd9]) {
        return false;
    }
    let mut rest = &jpeg[2..];
    while let [0xff, marker, high, low, ..] = *rest {
        let size = usize::from(high) << 8 | usize::from(low);
        if size < 2 || size + 2 > rest.len() {
            return false;
        }
        if matches!(marker, 0xc0 | 0xc2) && size >= 8 {
            let height = usize::from(rest[5]) << 8 | usize::from(rest[6]);
            let width = usize::from(rest[7]) << 8 | usize::from(rest[8]);
            return (16..=max_width).contains(&width) && (16..=max_height).contains(&height);
        }
        if marker == 0xda {
            return false;
        }
        rest = &rest[size + 2..];
    }
    false
}

type Key = (String, String);

#[derive(Clone)]
struct Share {
    until: f64,
    ticket: String,
    seq: i64,
    frame: Option<String>,
    at: f64,
}

#[derive(Default)]
struct Shares {
    sharing: HashMap<Key, Share>,
    viewing: HashMap<Key, f64>,
}

#[derive(Default)]
pub struct BattleStreams {
    shares: Mutex<Shares>,
}

fn image(data: &Dict) -> Result<(String, i64)> {
    let Some(frame) = data
        .get("frame")
        .as_str()
        .filter(|frame| (1..=MAX_FRAME * 4 / 3).contains(&frame.chars().count()))
    else {
        return refuse("invalid");
    };
    let sized = b64decode(frame.as_bytes())
        .is_ok_and(|jpeg| jpeg.len() <= MAX_FRAME && jpeg_size_ok(&jpeg, 384, 384));
    match data.get("seq").int_in(0, (1 << 31) - 1) {
        Some(seq) if sized => Ok((frame.to_string(), seq)),
        _ => refuse("invalid"),
    }
}

impl BattleStreams {
    pub fn request(&self, db: &Connection, me: &str, data: &Dict) -> Result<Dict> {
        let link = data.get("session");
        let peer = coop::pair(db, me, link)?;
        let link = link.as_str().unwrap_or("").to_string();
        let op = match data.get("op").as_str() {
            Some(op @ ("offer" | "frame" | "stop" | "watch")) => op,
            _ => return refuse("invalid"),
        };
        let ticket = data
            .get("ticket")
            .as_str()
            .filter(|ticket| is_lower_hex(ticket, 32));
        if op != "watch" && ticket.is_none() {
            return refuse("invalid");
        }
        let ticket = ticket.unwrap_or("");
        let sent = if op == "frame" {
            Some(image(data)?)
        } else {
            None
        };
        let mut shares = lock(&self.shares);
        let now = clock::monotonic();
        shares.sharing.retain(|_, share| share.until > now);
        shares.viewing.retain(|_, until| *until > now);
        if op == "watch" {
            let key = (link, peer);
            if shares.viewing.len() >= 128 && !shares.viewing.contains_key(&key) {
                return refuse("spectate_busy");
            }
            shares.viewing.insert(key.clone(), now + LEASE);
            let Some(source) = shares.sharing.get(&key) else {
                return Ok(Dict::new().with("sharing", false));
            };
            let result = Dict::new()
                .with("sharing", true)
                .with("ticket", source.ticket.as_str())
                .with("seq", source.seq);
            return Ok(match &source.frame {
                Some(frame)
                    if !data.get("ticket").equals_str(&source.ticket)
                        || !data.get("seq").equals_int(source.seq) =>
                {
                    result.with("frame", frame.as_str())
                }
                _ => result,
            });
        }
        let key = (link, me.to_string());
        let current = shares.sharing.get(&key).cloned();
        let watching = shares.viewing.contains_key(&key);
        let mine = current.clone().filter(|share| share.ticket == ticket);
        match (op, mine) {
            ("offer", mine) => {
                if current.is_none() && shares.sharing.len() >= 128 {
                    return refuse("spectate_busy");
                }
                let share = mine.unwrap_or(Share {
                    until: 0.0,
                    ticket: ticket.to_string(),
                    seq: -1,
                    frame: None,
                    at: 0.0,
                });
                shares.sharing.insert(
                    key,
                    Share {
                        until: now + LEASE,
                        frame: share.frame.clone().filter(|_| watching),
                        ..share
                    },
                );
            }
            ("stop", mine) => {
                if mine.is_some() {
                    shares.sharing.remove(&key);
                }
            }
            (_, None) => return refuse("spectate_expired"),
            (_, Some(share)) => {
                if let Some((frame, seq)) = sent {
                    if watching && seq > share.seq && now - share.at >= 0.155 {
                        shares.sharing.insert(
                            key,
                            Share {
                                until: now + LEASE,
                                ticket: ticket.to_string(),
                                seq,
                                frame: Some(frame),
                                at: now,
                            },
                        );
                    }
                }
            }
        }
        Ok(Dict::new().with("watching", watching))
    }
}
