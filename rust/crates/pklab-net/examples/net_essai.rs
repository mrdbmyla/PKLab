mod ame;
mod echange;

use std::collections::HashMap;
use std::io::{BufRead, Write};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use pklab_net::battle::{battle_team_snapshot, BattleViewer};
use pklab_net::client::{lock, CoopRequest, SocialClient};
use pklab_net::crash::{prepare, Place, Reporter};
use pklab_net::direct::{direct_address, AutomaticMovement, Options, Relay};
use pklab_net::pose::{LocalCoopPose, PartnerPosition, Pose};
use pklab_net::spectator::{BattleSpectator, Link, Stage};
use pklab_net::stream::{CoopStream, Packet, Status};
use pklab_wire::error::{Error, Result};
use pklab_wire::text::{b64encode, hex, unhex};
use pklab_wire::value::{loads, Dict, Value};

#[derive(Default)]
struct Bench {
    clients: HashMap<i64, Arc<SocialClient>>,
    reporters: HashMap<i64, Arc<Reporter>>,
    streams: HashMap<i64, CoopStream>,
    moves: HashMap<i64, AutomaticMovement>,
    viewers: HashMap<i64, Arc<BattleViewer>>,
    spectators: HashMap<i64, (BattleSpectator, Arc<Scene>)>,
    trades: HashMap<i64, echange::Trading>,
    souls: HashMap<i64, ame::Soul>,
    local: LocalCoopPose,
    partner: PartnerPosition,
}

#[derive(Default)]
struct Scene {
    state: Mutex<Dict>,
    count: Mutex<u32>,
}

impl Stage for Scene {
    fn links(&self) -> Vec<Link> {
        let state = lock(&self.state);
        let links = state.get("links").as_list().unwrap_or(&[]).iter();
        links
            .filter_map(Value::as_dict)
            .map(|link| Link {
                peer: text(link, "peer").into(),
                id: text(link, "link").into(),
                watched: link.get("watched").is_true(),
            })
            .collect()
    }

    fn battle(&self) -> Option<u64> {
        let marker = lock(&self.state).get("battle").as_int();
        marker.map(|marker| marker as u64)
    }

    fn team(&self) -> Vec<Dict> {
        let state = lock(&self.state);
        let team = state.get("team").as_list().unwrap_or(&[]).iter();
        team.filter_map(Value::as_dict).cloned().collect()
    }

    fn frame(&self, lossless: bool, _restarted: bool) -> Option<Vec<u8>> {
        let mut count = lock(&self.count);
        *count += 1;
        let body = [
            b"\x2f\x3f\xc0\x0f\x00".as_slice(),
            &count.to_be_bytes(),
            &[7; 20_000],
        ]
        .concat();
        if lossless {
            let size = (body.len() + 12) as u32;
            let part = (body.len() as u32).to_le_bytes();
            Some(
                [
                    b"RIFF".as_slice(),
                    &size.to_le_bytes(),
                    b"WEBPVP8L",
                    &part,
                    &body,
                ]
                .concat(),
            )
        } else {
            let mut frame = unhex(text(&lock(&self.state), "jpeg"));
            frame.extend(count.to_be_bytes());
            Some(frame)
        }
    }
}

fn pose_of(value: &Value) -> Option<Pose> {
    let pose = value.as_dict()?;
    let number = |key: &str| pose.get(key).as_int().unwrap_or(0) as i32;
    let small = |key: &str| pose.get(key).as_int().map(|value| value as u8);
    Some(Pose {
        zone: number("zone"),
        x: number("x"),
        height: number("height"),
        z: number("z"),
        facing: number("facing") as u8,
        gait: small("gait"),
        cap: small("cap"),
        battle: pose.get("battle").is_true(),
    })
}

fn pose_value(pose: Option<Pose>) -> Value {
    let Some(pose) = pose else {
        return Value::Null;
    };
    let mut out = Dict::new()
        .with("zone", i64::from(pose.zone))
        .with("x", i64::from(pose.x))
        .with("height", i64::from(pose.height))
        .with("z", i64::from(pose.z))
        .with("facing", i64::from(pose.facing));
    if let Some(gait) = pose.gait {
        out.set("gait", i64::from(gait));
    }
    if let Some(cap) = pose.cap {
        out.set("cap", i64::from(cap));
    }
    if pose.battle {
        out.set("battle", true);
    }
    out.into()
}

fn moment(call: &Dict) -> f64 {
    call.float("now").unwrap_or(0.0)
}

fn number(call: &Dict, key: &str) -> i64 {
    call.get(key).as_int().unwrap_or(0)
}

fn dict(call: &Dict, key: &str) -> Dict {
    call.get(key).as_dict().cloned().unwrap_or_default()
}

fn text<'a>(call: &'a Dict, key: &str) -> &'a str {
    call.get(key).as_str().unwrap_or("")
}

impl Bench {
    fn client(&self, call: &Dict) -> Result<Arc<SocialClient>> {
        let found = self.clients.get(&number(call, "id")).cloned();
        found.ok_or(Error::Crash("client"))
    }

    fn call(&mut self, call: &Dict) -> Result<Value> {
        let id = number(call, "id");
        match text(call, "op") {
            "new" => {
                let client = SocialClient::new(Path::new(text(call, "res")));
                self.clients.insert(id, Arc::new(client));
                Ok(Value::Null)
            }
            "request" => {
                let (snapshot, journal) = (call.get("snapshot"), call.get("journal"));
                self.client(call)?
                    .request(&dict(call, "data"), snapshot.as_dict(), journal.as_dict())
                    .map(Value::from)
            }
            "coop" => {
                let args = dict(call, "args");
                let request = CoopRequest {
                    rom_path: args.get("rom_path").as_str().map(Path::new),
                    game: args.get("game").as_str(),
                    session: args.get("session").as_str(),
                    peer: args.get("peer").as_str(),
                    nonce: args.get("nonce").as_str(),
                    revision: args.get("revision").clone(),
                    event: args.get("event").clone(),
                    expected_rom: args.get("expected_rom").as_str(),
                    encounters: args.get("encounters").clone(),
                    fix: args.get("fix").as_dict().cloned(),
                };
                self.client(call)?
                    .coop_request(text(call, "action"), request)
                    .map(Value::from)
            }
            "spectate" => self
                .client(call)?
                .coop_spectate(
                    text(call, "session"),
                    text(call, "what"),
                    dict(call, "data"),
                )
                .map(Value::from),
            "watch" => self
                .client(call)?
                .watch_friend(text(call, "peer"))
                .map(Value::from),
            "battle_chat" => self
                .client(call)?
                .coop_battle_chat(text(call, "session"), dict(call, "data"))
                .map(Value::from),
            "trade" => self.client(call)?.coop_trade(
                text(call, "what"),
                text(call, "session"),
                text(call, "peer"),
                dict(call, "data"),
            ),
            "badge" => self
                .client(call)?
                .confirm_saved_gen5_badge(
                    text(call, "session"),
                    number(call, "revision"),
                    Path::new(text(call, "save")),
                    text(call, "game"),
                )
                .map(Value::from),
            "transport" => self
                .client(call)?
                .coop_transport(text(call, "session"))?
                .call(dict(call, "data"))
                .map(Value::from),
            "seen" => {
                let client = self.client(call)?;
                let seen = client.seen();
                Ok(Dict::new()
                    .with("me", seen.me.clone())
                    .with("friends", seen.friend_names.clone())
                    .with("inbox", seen.chat_inbox.1.clone())
                    .with("watchers", seen.watchers.1.clone())
                    .with("cap", seen.coop_cap)
                    .into())
            }
            "prepare" => {
                let place = Place {
                    home: text(call, "home"),
                    username: text(call, "username"),
                    base: text(call, "base"),
                };
                Ok(prepare(
                    text(call, "kind"),
                    text(call, "message"),
                    text(call, "stack"),
                    "1.2.3",
                    "windows",
                    place,
                    &[text(call, "secret")],
                )
                .into())
            }
            "reporter" => {
                let base = Path::new(text(call, "base"));
                let reporter = Reporter::new(base, self.client(call)?, || "1.2.3".into());
                let enabled = reporter.enabled();
                self.reporters.insert(id, Arc::new(reporter));
                Ok(enabled.into())
            }
            "crash_enable" => {
                let reporter = self.reporters.get(&id).ok_or(Error::Crash("reporter"))?;
                reporter
                    .set_enabled(call.get("value"))
                    .map(|()| Value::Null)
            }
            "crash" => {
                let reporter = self.reporters.get(&id).ok_or(Error::Crash("reporter"))?;
                let worker = reporter.submit(
                    text(call, "kind"),
                    text(call, "message"),
                    text(call, "stack"),
                );
                let started = worker.is_some();
                if worker.is_some_and(|worker| worker.join().is_err()) {
                    return Err(Error::Crash("worker"));
                }
                Ok(started.into())
            }
            "stream_new" => {
                let stream = self
                    .client(call)?
                    .coop_transport(text(call, "session"))?
                    .stream()?;
                stream.start()?;
                self.streams.insert(id, stream);
                Ok(Value::Null)
            }
            "stream" => {
                let stream = self.streams.get(&id).ok_or(Error::Crash("stream"))?;
                let packet = call.get("packet").as_str().map(unhex);
                let candidates = call.get("candidates").as_list().unwrap_or(&[]).iter();
                let status = Status {
                    candidates: candidates
                        .filter_map(|pair| match pair.as_list()? {
                            [address, port] => {
                                Some((address.as_str()?.into(), port.as_int()? as u16))
                            }
                            _ => None,
                        })
                        .collect(),
                    direct: call.get("direct").is_true(),
                };
                let packet = packet.and_then(|packet| Packet::try_from(packet).ok());
                let found = stream.exchange(packet, status);
                Ok(Dict::new()
                    .with("ready", found.ready)
                    .with("packet", found.packet.map(|packet| hex(&packet)))
                    .with("status", found.status)
                    .into())
            }
            "stream_close" => {
                self.streams.remove(&id);
                Ok(Value::Null)
            }
            "move_new" => {
                let exchange = self.client(call)?.coop_transport(text(call, "session"))?;
                let stream = call.get("stream").is_true();
                let options = Options {
                    udp: call.get("udp").is_true(),
                    stream: stream.then(|| exchange.stream()).transpose()?,
                    stun: text(call, "stun"),
                };
                let relay: Relay = Arc::new(move |data| exchange.call(data));
                let host = call.get("host").is_true();
                let movement = AutomaticMovement::new(text(call, "session"), host, relay, options)?;
                self.moves.insert(id, movement);
                Ok(Value::Null)
            }
            "move" => {
                let movement = self.moves.get_mut(&id).ok_or(Error::Crash("move"))?;
                let pose = pose_of(call.get("pose"));
                let flag = |key: &str| call.get(key).is_true();
                let sequence = number(call, "sequence") as u64;
                let peer =
                    movement.exchange(sequence, pose.as_ref(), flag("battle"), flag("watching"))?;
                Ok(Dict::new()
                    .with("peer", pose_value(peer))
                    .with("route", movement.route())
                    .with("battling", movement.is_battling())
                    .with("watched", movement.is_watched())
                    .into())
            }
            "move_wait" => {
                let movement = self.moves.get_mut(&id).ok_or(Error::Crash("move"))?;
                let limit = Duration::from_millis(number(call, "ms") as u64);
                movement.wait_for_host(limit).map(Value::from)
            }
            "move_close" => {
                self.moves.remove(&id);
                Ok(Value::Null)
            }
            "address" => Ok(direct_address().to_string().into()),
            "pose_reset" => {
                self.local = LocalCoopPose::default();
                self.partner = PartnerPosition::default();
                Ok(Value::Null)
            }
            "pose_observe" => {
                let pose = pose_of(call.get("pose"));
                self.local.observe(pose.as_ref(), moment(call));
                Ok(Value::Null)
            }
            "pose_packet" => {
                let battle = call.get("battle").is_true();
                Ok(pose_value(self.local.packet(moment(call), battle)))
            }
            "pose_receive" => {
                let pose = pose_of(call.get("pose"));
                self.partner.receive(pose.as_ref(), moment(call));
                Ok(Value::Null)
            }
            "pose_at" => Ok(pose_value(self.partner.at(moment(call)))),
            "team" => battle_team_snapshot(call.get("snapshot").as_dict()).map(Value::from),
            "view_new" => {
                let (client, link) = (self.client(call)?, text(call, "link").to_string());
                let target = link.clone();
                let viewer = BattleViewer::new(
                    move || client.coop_battle_connection(&target, "watch"),
                    &link,
                );
                self.viewers.insert(id, Arc::new(viewer));
                Ok(Value::Null)
            }
            "view_open" => {
                let (spectator, _) = self.spectators.get(&id).ok_or(Error::Crash("stage"))?;
                let viewer =
                    spectator.open_viewer(text(call, "peer"), call.get("order").as_int())?;
                self.viewers.insert(id, viewer);
                Ok(Value::Null)
            }
            "view_pull" => {
                let viewer = self.viewers.get(&id).ok_or(Error::Crash("viewer"))?;
                let found = viewer.pull(number(call, "seq"))?;
                Ok(Dict::new()
                    .with("seq", found.seq)
                    .with("frame", found.frame.map(|frame| b64encode(&frame)))
                    .with("ended", found.ended)
                    .into())
            }
            "view_state" => {
                let viewer = self.viewers.get(&id).ok_or(Error::Crash("viewer"))?;
                let (room, messages) = viewer.room();
                Ok(Dict::new()
                    .with("team", viewer.team())
                    .with("room", room)
                    .with("messages", messages)
                    .with("sharing", viewer.sharing())
                    .with("closed", viewer.closed())
                    .into())
            }
            "view_group" => {
                let viewer = self.viewers.get(&id).ok_or(Error::Crash("viewer"))?;
                viewer.send_group(call.get("body")).map(|()| Value::Null)
            }
            "view_notify" => {
                let viewer = self.viewers.get(&id).ok_or(Error::Crash("viewer"))?;
                viewer.notify_chat(call.get("message").clone());
                Ok(Value::Null)
            }
            "view_close" => {
                if let Some(viewer) = self.viewers.remove(&id) {
                    viewer.close();
                }
                Ok(Value::Null)
            }
            "stage_new" => {
                let scene = Arc::new(Scene::default());
                *lock(&scene.state) = dict(call, "scene");
                let spectator = BattleSpectator::new(self.client(call)?, scene.clone());
                self.spectators.insert(id, (spectator, scene));
                Ok(Value::Null)
            }
            "stage" => {
                let (spectator, scene) = self.spectators.get(&id).ok_or(Error::Crash("stage"))?;
                if let Some(scenery) = call.get("scene").as_dict() {
                    *lock(&scene.state) = scenery.clone();
                }
                spectator.sync()?;
                Ok(Dict::new()
                    .with("notices", spectator.take_notices())
                    .with("room", spectator.room_chat_available())
                    .with("watched", spectator.watched_peer())
                    .into())
            }
            "stage_chat" => {
                let (spectator, _) = self.spectators.get(&id).ok_or(Error::Crash("stage"))?;
                let body = call.find("body");
                spectator.room_chat(body).map(Value::from)
            }
            "stage_close" => {
                self.spectators.remove(&id);
                Ok(Value::Null)
            }
            "cut" => {
                pklab_net::trade_files::cut(number(call, "after"));
                Ok(Value::Null)
            }
            "trades" => {
                let trading = echange::Trading::new(self.client(call)?, call);
                self.trades.insert(id, trading);
                Ok(Value::Null)
            }
            "soul_new" => {
                let alone = call.get("alone").is_true();
                let client = (!alone).then(|| self.client(call)).transpose()?;
                self.souls.insert(id, ame::Soul::new(client, call)?);
                Ok(Value::Null)
            }
            op if op.starts_with("soul_") => {
                let soul = self.souls.get(&id).ok_or(Error::Crash("soul"))?;
                soul.call(op.trim_start_matches("soul_"), call)
            }
            op => match op.strip_prefix("trade_") {
                Some(op) => {
                    let trading = self.trades.get(&id).ok_or(Error::Crash("trades"))?;
                    trading.call(op, call)
                }
                None => Err(Error::Crash("op")),
            },
        }
    }
}

fn main() -> std::io::Result<()> {
    let mut bench = Bench::default();
    for line in std::io::stdin().lock().lines() {
        let answer = match loads(&line?) {
            Ok(Value::Dict(call)) => match bench.call(&call) {
                Ok(value) => Dict::new().with("ok", value),
                Err(Error::Refused(reason)) => Dict::new().with("refused", reason.into_owned()),
                Err(error) => Dict::new().with("error", error.to_string()),
            },
            _ => Dict::new().with("error", "json"),
        };
        let mut out = std::io::stdout().lock();
        writeln!(out, "{}", Value::from(answer).dumps())?;
        out.flush()?;
    }
    Ok(())
}
