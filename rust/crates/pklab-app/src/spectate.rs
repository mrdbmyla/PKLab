use crate::app::{held, App};
use crate::crew::Deck;
use crate::lens::Darkroom;
use crate::social::wire;
use pklab_live::live::map_species_name;
use pklab_net::battle::{battle_team_snapshot, nonce, BattleViewer};
use pklab_net::client::{watch_link, SocialClient};
use pklab_net::spectator::{BattleSpectator, Link as Share, Stage};
use pklab_play::live::Glance;
use pklab_play::Link;
use pklab_wire::clock::monotonic;
use pklab_wire::error::{refuse, Error, Result};
use pklab_wire::value::{loads_bytes, Dict, Value as Wire};
use serde_json::Value;
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

const PLAYING: u64 = 1;
const WATCHERS_LAST: f64 = 12.0;
const LOOK_AROUND: Duration = Duration::from_millis(500);
const ASK_AGAIN: Duration = Duration::from_secs(4);
const ENDED: [u8; 4] = [0xFF; 4];
const UNAVAILABLE: &str = "spectate_unavailable";

pub struct Party {
    pub deck: Weak<Deck>,
    pub glance: Glance,
    pub link: Link,
    pub darkroom: Darkroom,
}

impl Stage for Party {
    fn links(&self) -> Vec<Share> {
        self.deck
            .upgrade()
            .map(|deck| deck.shares())
            .unwrap_or_default()
    }

    fn battle(&self) -> Option<u64> {
        let deck = self.deck.upgrade()?;
        (!deck.is_closed() && !self.link.is_stopped()).then_some(PLAYING)
    }

    fn team(&self) -> Vec<Dict> {
        let shown = self.glance.output().filter(|_| self.glance.in_battle());
        let shown = shown.and_then(|raw| loads_bytes(&raw).ok());
        battle_team_snapshot(shown.as_ref().and_then(Wire::as_dict)).unwrap_or_default()
    }

    fn frame(&self, lossless: bool, restarted: bool) -> Option<Vec<u8>> {
        let image = self.deck.upgrade()?.lens.look();
        self.darkroom.develop(&image, lossless, restarted)
    }
}

struct Alone {
    social: Arc<SocialClient>,
    link: Link,
    darkroom: Darkroom,
}

impl Stage for Alone {
    fn links(&self) -> Vec<Share> {
        let Some(me) = me(&self.social) else {
            return vec![];
        };
        let watchers = watchers(&self.social).into_iter();
        let shares = watchers.map(|peer| Share {
            id: watch_link(&me, &peer),
            peer,
            watched: true,
        });
        shares.collect()
    }

    fn battle(&self) -> Option<u64> {
        (!self.link.is_stopped()).then_some(PLAYING)
    }

    fn team(&self) -> Vec<Dict> {
        vec![]
    }

    fn frame(&self, lossless: bool, restarted: bool) -> Option<Vec<u8>> {
        self.darkroom
            .develop(&self.link.image(), lossless, restarted)
    }
}

fn me(social: &SocialClient) -> Option<String> {
    let me = social.seen().me.as_str().map(str::to_string);
    me.filter(|me| !me.is_empty())
}

fn watchers(social: &SocialClient) -> Vec<String> {
    let seen = social.seen();
    let (at, watchers) = &seen.watchers;
    if monotonic() - at <= WATCHERS_LAST {
        watchers.clone()
    } else {
        vec![]
    }
}

pub fn share_with_friends(app: Weak<App>) -> std::io::Result<()> {
    let work = move || {
        let mut shared: Option<(Link, BattleSpectator)> = None;
        loop {
            std::thread::sleep(LOOK_AROUND);
            let Some(app) = app.upgrade() else {
                return;
            };
            let game = app
                .live
                .alone()
                .filter(|_| !watchers(&app.social).is_empty());
            shared = shared.filter(|(link, spectator)| {
                !spectator.closed() && game.as_ref().is_some_and(|game| game.is(link))
            });
            if let (None, Some(link)) = (&shared, game) {
                let stage = Alone {
                    social: Arc::clone(&app.social),
                    link: link.clone(),
                    darkroom: Darkroom::default(),
                };
                let spectator = BattleSpectator::new(Arc::clone(&app.social), Arc::new(stage));
                shared = Some((link, spectator));
            }
            if let Some((_, spectator)) = &shared {
                if let Err(error) = spectator.sync() {
                    app.log.ignored(&error);
                }
            }
        }
    };
    let thread = std::thread::Builder::new().name("pklab-solo-watch".into());
    thread.spawn(work).map(drop)
}

#[derive(Default)]
pub struct Friend(Mutex<Option<Arc<BattleViewer>>>);

fn friend<'a>(app: &App, peer: Option<&'a str>) -> Result<&'a str> {
    let known = peer.filter(|peer| app.social.seen().friend_names.has(peer));
    known.ok_or(Error::Refused(UNAVAILABLE.into()))
}

fn watch(app: &App, peer: Option<&str>) -> Result<Arc<BattleViewer>> {
    let peer = friend(app, peer)?.to_string();
    let link = app.social.watch_friend(&peer)?;
    let (social, target) = (Arc::clone(&app.social), link.clone());
    let connection = move || social.coop_battle_connection(&target, "watch");
    let viewer = Arc::new(BattleViewer::new(connection, &link));
    if let Some(old) = held(&app.friend.0).replace(Arc::clone(&viewer)) {
        old.close();
    }
    let (social, shown) = (Arc::clone(&app.social), Arc::clone(&viewer));
    let ask = move || loop {
        std::thread::sleep(ASK_AGAIN);
        if shown.closed() {
            return;
        }
        let _ = social.watch_friend(&peer);
    };
    let thread = std::thread::Builder::new().name("pklab-watch-request".into());
    if let Err(error) = thread.spawn(ask) {
        app.log.ignored(&error);
    }
    Ok(viewer)
}

pub struct Feed {
    viewer: Arc<BattleViewer>,
    spectator: Option<Arc<BattleSpectator>>,
}

impl Feed {
    pub fn open(app: &App, data: &Value) -> Result<Self> {
        let text = |key: &str| data.get(key).and_then(Value::as_str);
        let peer = text("peer");
        if data.get("session").is_none_or(Value::is_null) {
            let viewer = watch(app, peer)?;
            return Ok(Self {
                viewer,
                spectator: None,
            });
        }
        let spectator = spectator(app, text("session"))?;
        let order = data.get("order").and_then(Value::as_i64);
        let viewer = spectator.open_viewer(peer.unwrap_or_default(), order)?;
        Ok(Self {
            viewer,
            spectator: Some(spectator),
        })
    }

    pub fn run(&self, mut send: impl FnMut(Vec<u8>) -> bool) {
        let mut seq = -1;
        while !self.spectator.as_ref().is_some_and(|it| it.closed()) {
            let Ok(pulled) = self.viewer.pull(seq) else {
                break;
            };
            if pulled.ended {
                send(ENDED.to_vec());
                break;
            }
            seq = pulled.seq;
            let frame = pulled.frame.as_deref().unwrap_or_default();
            let size = (frame.len() as u32).to_be_bytes();
            if !send([&size, frame].concat()) {
                break;
            }
        }
        self.viewer.close();
    }
}

fn spectator(app: &App, session: Option<&str>) -> Result<Arc<BattleSpectator>> {
    let deck = app.live.deck();
    let deck = deck.filter(|deck| session == Some(&deck.session));
    let spectator = deck.and_then(|deck| deck.spectator.get().cloned());
    spectator.ok_or(Error::Refused(UNAVAILABLE.into()))
}

pub fn list(app: &App) -> Dict {
    let deck = app.live.deck();
    let deck = deck.filter(|deck| deck.spectator.get().is_some_and(|it| !it.closed()));
    match deck {
        Some(deck) => {
            let (battles, players) = deck.on_air();
            Dict::new()
                .with("session", deck.session.as_str())
                .with("battles", battles)
                .with("players", players)
        }
        None => Dict::new()
            .with("session", Wire::Null)
            .with("battles", Vec::<Wire>::new()),
    }
}

pub fn chat(app: &App, data: &Value) -> Result<Dict> {
    let peer = data.get("peer").and_then(Value::as_str);
    let data = wire(data).map_err(|_| Error::Invalid)?;
    let body = data.find("body");
    if data.get("session").is_null() {
        let me = me(&app.social).ok_or(Error::Refused(UNAVAILABLE.into()))?;
        let link = watch_link(&me, friend(app, peer)?);
        let message = match body {
            Some(body) => Dict::new()
                .with("body", body.clone())
                .with("nonce", nonce()?),
            None => Dict::new(),
        };
        let found = app.social.coop_battle_chat(&link, message)?;
        return Ok(group(found, None));
    }
    let spectator = spectator(app, data.get("session").as_str())?;
    let shares = app.live.deck().map(|deck| deck.shares());
    let mut shares = shares.unwrap_or_default().into_iter();
    let Some(share) = shares.find(|share| Some(share.peer.as_str()) == peer) else {
        return refuse(UNAVAILABLE);
    };
    let viewer = spectator.viewer().filter(|viewer| viewer.link == share.id);
    let found = match (body, &viewer) {
        (None, _) => app.social.coop_battle_chat(&share.id, Dict::new())?,
        (Some(body), Some(viewer)) => {
            viewer.send_group(body)?;
            Dict::new()
        }
        (Some(_), None) => return refuse("battle_group_unavailable"),
    };
    Ok(group(found, viewer.as_deref()))
}

fn group(found: Dict, viewer: Option<&BattleViewer>) -> Dict {
    let none = || Wire::from(Vec::<Wire>::new());
    let (team, room, messages) = viewer.map_or_else(
        || (none(), Wire::Null, none()),
        |viewer| {
            let (room, messages) = viewer.room();
            let is_live = viewer.sharing() && !viewer.closed();
            let room = if is_live { room } else { Wire::Null };
            (viewer.team(), room, messages)
        },
    );
    let mut names = Dict::new();
    for mon in team.as_list().unwrap_or(&[]) {
        if let Some(id) = mon.as_dict().and_then(|mon| mon.get("id").as_int()) {
            let name = u16::try_from(id).map_or_else(|_| format!("#{id}"), map_species_name);
            names.set(&id.to_string(), name);
        }
    }
    found
        .with("groupMessages", messages)
        .with("group", room)
        .with("team", team)
        .with("names", names)
}
