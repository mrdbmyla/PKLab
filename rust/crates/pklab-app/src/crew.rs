use crate::app::{held, App};
use crate::parley::{Ask, Parley};
use crate::stage::Stage;
use crate::{gate, social, trades};
use pklab_coop::dialogue::Request;
use pklab_coop::ds::frame::Zones;
use pklab_coop::ds::local::Local;
use pklab_coop::ds::sheet::Sheet;
use pklab_coop::ds::touch;
use pklab_coop::links::{map_links, offsets, Links};
use pklab_coop::partner::{Partner, Screen, Sprite};
use pklab_coop::place::{partners, Place, Player};
use pklab_coop::plate::{small_color, small_name, trade_sprite};
use pklab_coop::talk::Edge;
use pklab_coop::text::Font;
use pklab_coop::{ds, gb};
use pklab_live::nds::{self, BASE, SIZE};
use pklab_net::client::{CoopRequest, SocialClient};
use pklab_net::direct::{sequence_now, AutomaticMovement, Options, Relay};
use pklab_net::pose::Pose;
use pklab_net::trade_any::gen_of;
use pklab_play::live::Glance;
use pklab_play::{Core, Guest, Link, Sight};
use pklab_wire::error::{refuse, Error, Result};
use pklab_wire::value::{Dict, Value as Wire};
use std::collections::{HashMap, VecDeque};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

const TURN: Duration = Duration::from_millis(64);
const STATE_EVERY: Duration = Duration::from_millis(1500);
const HOST_WITHIN: Duration = Duration::from_secs(3);
const LONGEST_REST: Duration = Duration::from_secs(5);
const ALONE_EVERY: u32 = 4;
const REACH: f64 = 1.6;
const CLOSE: f64 = 1.05;
const TALKS: usize = 8;
const KEY_A: u32 = 1;
const SIDES: [(u32, (f64, f64)); 4] = [
    (1 << 4, (1.0, 0.0)),
    (1 << 5, (-1.0, 0.0)),
    (1 << 6, (0.0, -1.0)),
    (1 << 7, (0.0, 1.0)),
];
const OVER: [&str; 3] = [
    "coop_session_inactive",
    "unknown_coop_session",
    "coop_session_closed",
];

type Log = Arc<dyn Fn(&str) + Send + Sync>;

pub struct Deck {
    pub session: String,
    players: Mutex<Vec<Player>>,
    here: Mutex<Option<Place>>,
    shown: Mutex<Vec<Partner>>,
    party_at: Mutex<Option<u32>>,
    talks: Mutex<VecDeque<String>>,
    links: Mutex<HashMap<String, String>>,
    collide: AtomicBool,
    closed: AtomicBool,
}

impl Deck {
    fn new(session: &str, collide: bool) -> Self {
        Self {
            session: session.into(),
            players: Mutex::default(),
            here: Mutex::default(),
            shown: Mutex::default(),
            party_at: Mutex::default(),
            talks: Mutex::default(),
            links: Mutex::default(),
            collide: AtomicBool::new(collide),
            closed: AtomicBool::new(false),
        }
    }

    pub fn is_closed(&self) -> bool {
        self.closed.load(Ordering::Relaxed)
    }

    pub fn partners(&self) -> Vec<Partner> {
        held(&self.shown).clone()
    }

    pub fn take_talk(&self) -> Option<String> {
        held(&self.talks).pop_front()
    }

    pub fn set_collide(&self, collide: bool) {
        self.collide.store(collide, Ordering::Relaxed);
    }

    fn collides(&self) -> bool {
        self.collide.load(Ordering::Relaxed)
    }

    fn talk(&self, peer: &str) {
        let mut talks = held(&self.talks);
        if talks.len() < TALKS {
            talks.push_back(peer.into());
        }
    }

    fn meet(&self, here: Option<Place>, links: &HashMap<(i32, i32), (i32, i32)>) -> Vec<Partner> {
        let shown = partners(held(&self.players).clone(), here.as_ref(), links);
        *held(&self.here) = here;
        held(&self.shown).clone_from(&shown);
        shown
    }
}

struct Names(Option<Font>);

impl Names {
    fn open() -> Self {
        let folder = std::env::var_os("WINDIR").unwrap_or_else(|| "C:\\Windows".into());
        let file = Path::new(&folder).join("Fonts").join("tahoma.ttf");
        let file = std::fs::read(file).ok();
        Self(file.and_then(|file| Font::new(&[&file], 11)))
    }

    fn draw(&self, partner: &Partner) -> Sprite {
        if let Some(frame) = partner.invited.filter(|_| !partner.battle) {
            return trade_sprite(frame);
        }
        let Some(font) = &self.0 else {
            return Sprite::new(1, 1);
        };
        let name = Some(partner.nickname.as_str()).filter(|name| !name.is_empty());
        let color = small_color(partner.color.as_deref());
        small_name(name.unwrap_or("?"), color, font)
    }
}

struct Handheld {
    game: &'static str,
    overlay: gb::Overlay,
    links: Links,
    names: Names,
    parley: Parley,
    deck: Arc<Deck>,
}

impl Guest for Handheld {
    fn keys(&mut self, core: &mut dyn Core, keys: u32) -> u32 {
        let Some(device) = core.device().filter(|_| !self.deck.is_closed()) else {
            return keys;
        };
        let keys = self.parley.keys(keys);
        let press = self.overlay.keys(device, keys, self.deck.collides(), false);
        if let Some(peer) = press.talk.filter(|peer| !self.parley.talk(peer)) {
            self.deck.talk(&peer);
        }
        keys & !press.blocked
    }

    fn paint(&mut self, core: &mut dyn Core, sight: Sight, screen: &mut Screen) {
        if self.deck.is_closed() {
            return self.parley.close();
        }
        let Some(device) = core.device() else {
            return;
        };
        let spot = self.overlay.place();
        let here = spot.zip(self.overlay.look());
        let here = here.map(|(spot, look)| spot.place(self.game, look));
        let near = spot.and_then(|spot| self.links.get(&spot.map));
        let near = near.map(|near| offsets(self.game, near));
        let is_placed = here.is_some();
        let mut shown = self.deck.meet(here, &near.unwrap_or_default());
        self.parley.mark(&mut shown);
        let names = &self.names;
        let mut label = |partner: &Partner| names.draw(partner);
        let visible = !sight.fighting;
        self.overlay
            .frame(device, screen, &shown, sight.map, visible, &mut label);
        let overlay = &self.overlay;
        let peer_at = |x, y| overlay.peer_at(x, y).map(str::to_string);
        self.parley
            .paint(screen, &shown, (is_placed, sight.fighting), peer_at);
    }
}

struct Dual {
    reader: nds::Reader,
    zones: Option<Zones>,
    overlay: Option<ds::Overlay>,
    local: Local,
    names: Names,
    glance: Glance,
    ram: Vec<u8>,
    started: Instant,
    turn: u32,
    spot: Option<(i32, i32)>,
    shown: Vec<Partner>,
    face: Option<(f64, f64)>,
    button: Edge,
    parley: Parley,
    deck: Arc<Deck>,
}

impl Dual {
    fn talk(&mut self, keys: u32) {
        for (key, face) in SIDES {
            if keys & key != 0 {
                self.face = Some(face);
            }
        }
        let is_new = self.button.press(keys & KEY_A != 0);
        let Some(spot) = self.spot.filter(|_| is_new) else {
            return;
        };
        let peer = touch::facing_partner(spot, self.face, &self.shown, REACH, CLOSE);
        if let Some(peer) = peer.filter(|peer| !self.parley.talk(peer)) {
            self.deck.talk(peer);
        }
    }
}

impl Guest for Dual {
    fn keys(&mut self, _: &mut dyn Core, keys: u32) -> u32 {
        if self.deck.is_closed() {
            return keys;
        }
        let keys = self.parley.keys(keys);
        if self.glance.in_battle() {
            self.button.press(false);
            return keys;
        }
        self.talk(keys);
        let spot = self.spot.filter(|_| self.deck.collides());
        keys & !spot.map_or(0, |spot| touch::blocked(spot, &self.shown))
    }

    fn paint(&mut self, core: &mut dyn Core, _: Sight, screen: &mut Screen) {
        if self.deck.is_closed() {
            return self.parley.close();
        }
        self.walk(core, screen);
        let overlay = &self.overlay;
        let peer_at = |x, y| overlay.as_ref()?.peer_at(x, y).map(str::to_string);
        let state = (self.spot.is_some(), self.glance.in_battle());
        self.parley.paint(screen, &self.shown, state, peer_at);
    }
}

impl Dual {
    fn walk(&mut self, core: &mut dyn Core, screen: &mut Screen) {
        self.turn = self.turn.wrapping_add(1);
        let is_met = self.shown.iter().any(|partner| partner.here);
        if !is_met && !self.turn.is_multiple_of(ALONE_EVERY) {
            return;
        }
        core.read(BASE, &mut self.ram);
        let now = self.started.elapsed().as_secs_f64();
        let party = *held(&self.deck.party_at);
        let found = party.and_then(|party| {
            let at = self.reader.location(&self.ram, party)?;
            Some((party, at.zone, i32::from(at.x), i32::from(at.y)))
        });
        let (reader, ram) = (&self.reader, &self.ram);
        let here = found
            .zip(self.zones.as_mut())
            .map(|((party, zone, x, y), zones)| {
                let look = self
                    .local
                    .look(now, (zone, x, y), || reader.player_gender(ram, party));
                let code = zones.frame(zone, x, y).code(reader.game.key);
                Place { code, x, y, look }
            });
        self.spot = here.map(|here| (here.x, here.y));
        self.shown = self.deck.meet(here, &HashMap::new());
        self.parley.mark(&mut self.shown);
        let Some(overlay) = &mut self.overlay else {
            return;
        };
        let names = &self.names;
        let mut label = |partner: &Partner| names.draw(partner);
        let place = found.map(|(_, zone, x, y)| (x, y, zone));
        let visible = !self.glance.in_battle();
        core.with_depth(&mut |depth| {
            overlay.frame(
                now,
                &self.ram,
                screen,
                &self.shown,
                place,
                visible,
                depth.as_ref(),
                &mut label,
            );
        });
    }
}

struct Party {
    social: Arc<SocialClient>,
    host: String,
    is_host: bool,
    links: Vec<(String, String, AutomaticMovement)>,
    members: Dict,
}

fn dict<'a>(data: &'a Dict, key: &str) -> Result<&'a Dict> {
    data.get(key).as_dict().ok_or(Error::Invalid)
}

impl Party {
    fn new(social: &Arc<SocialClient>, me: &str, state: &Dict) -> Result<Self> {
        let host = state.str("host")?.to_string();
        let mut party = Self {
            social: Arc::clone(social),
            is_host: host == me,
            host,
            links: vec![],
            members: Dict::new(),
        };
        party.configure(state)?;
        Ok(party)
    }

    fn configure(&mut self, state: &Dict) -> Result<()> {
        self.members = dict(state, "members")?.clone();
        let rows = state.get("links").as_list().ok_or(Error::Invalid)?;
        let rows = rows.iter().map(|row| {
            let row = row.as_dict().ok_or(Error::Invalid)?;
            Ok((row.str("peer")?, row.str("id")?, row.get("offer").truthy()))
        });
        let rows = rows.collect::<Result<Vec<_>>>()?;
        self.links
            .retain(|(peer, id, _)| rows.iter().any(|row| row.0 == peer && row.1 == id));
        for (peer, id, offers) in rows {
            if self.links.iter().any(|(known, ..)| known == peer) {
                continue;
            }
            let exchange = self.social.coop_transport(id)?;
            let options = Options {
                stream: Some(exchange.stream()?),
                ..Options::default()
            };
            let relay: Relay = Arc::new(move |data| exchange.call(data));
            let link = AutomaticMovement::new(id, offers, relay, options)?;
            self.links.push((peer.into(), id.into(), link));
        }
        Ok(())
    }

    fn wait_for_host(&mut self) -> Result<()> {
        let host = self.links.iter_mut().find(|(peer, ..)| *peer == self.host);
        match host.filter(|_| !self.is_host) {
            Some((_, _, link)) => link.wait_for_host(HOST_WITHIN).map(drop),
            None => Ok(()),
        }
    }

    fn is_linked(&self) -> bool {
        let to_host = self.links.iter().find(|(peer, ..)| *peer == self.host);
        self.is_host
            || !to_host.is_some_and(|(_, _, link)| link.connected())
            || self.links.iter().any(|(_, _, link)| link.connected())
    }

    fn exchange(&mut self, sequence: u64, pose: Option<&Pose>, battle: bool) -> Vec<Player> {
        let mut poses = vec![];
        for (_, _, link) in &mut self.links {
            let met = link.exchange(sequence, pose, battle, false);
            poses.push(met.unwrap_or_else(|_| link.last_pose(pose)));
        }
        if !self.is_linked() {
            return vec![];
        }
        let met = self.links.iter().zip(poses);
        let met = met.filter_map(|((peer, _, link), pose)| {
            let member = self.members.get(peer).as_dict()?;
            let nickname = member.get("nickname").as_str()?;
            if !member.get("joined").truthy() || nickname.is_empty() || !link.connected() {
                return None;
            }
            Some(Player {
                peer: peer.clone(),
                nickname: nickname.into(),
                battle: link.is_battling(),
                color: member.get("nameColor").as_str().map(Into::into),
                pose,
                raw: link.peer_pose().cloned(),
            })
        });
        met.collect()
    }
}

fn state(social: &SocialClient, session: &str) -> Result<Dict> {
    let request = CoopRequest {
        session: Some(session),
        ..CoopRequest::default()
    };
    let answer = social.coop_request("coop_state", request)?;
    dict(&answer, "session").cloned()
}

pub struct Ground {
    pub app: Weak<App>,
    pub rom: String,
    pub stage: Arc<Stage>,
}

impl Ground {
    fn errand(&self, deck: &Arc<Deck>) -> Ask {
        let (app, rom, deck) = (self.app.clone(), self.rom.clone(), Arc::clone(deck));
        Box::new(move |request| {
            let app = app.upgrade().ok_or("coop_session_inactive")?;
            let done = if request.kind.starts_with("chat_") {
                chat(&app, &deck, request)?
            } else {
                let data = Dict::new()
                    .with("action", format!("trade_{}", request.kind))
                    .with("session", deck.session.as_str())
                    .with("peer", request.peer.as_deref())
                    .with("rom", rom.as_str());
                trades::menu(&app, &data.merge(request.data.clone()))
            };
            done.map(Into::into).map_err(|error| trades::shown(&error))
        })
    }
}

fn chat(app: &App, deck: &Deck, request: &Request) -> std::result::Result<Result<Dict>, String> {
    let peer = request.peer.as_deref();
    let link = peer.and_then(|peer| held(&deck.links).get(peer).cloned());
    let Some(link) = link else {
        let data = Dict::new().with("action", "sync").with("peer", peer);
        return social::ask(app, &data).map_err(|error| error.0);
    };
    let message = if request.kind == "chat_send" {
        let nonce = gate::new_run()?;
        request.data.clone().with("nonce", nonce)
    } else {
        Dict::new()
    };
    Ok(app.social.coop_battle_chat(&link, message))
}

pub struct Boarding {
    party: Party,
    game: &'static str,
    rom: Vec<u8>,
    deck: Arc<Deck>,
}

impl Boarding {
    pub fn open(
        social: &Arc<SocialClient>,
        session: &str,
        game: &'static str,
        rom: &Path,
        collide: bool,
    ) -> Result<Self> {
        if matches!(game, "POKEMON B2" | "POKEMON W2") {
            return refuse("coop_direct_unreachable");
        }
        let state = state(social, session)?;
        let is_open = state.get("game").equals_str(game) && !state.get("closed").truthy();
        if !is_open || !state.has("links") {
            return refuse("coop_incompatible_rom");
        }
        let me = social.seen().me.as_str().map(str::to_string);
        let me = me.unwrap_or_default();
        let member = state.get("members").as_dict();
        let member = member.and_then(|members| members.get(&me).as_dict());
        if !member.is_some_and(|member| member.get("joined").truthy()) {
            return refuse("coop_session_inactive");
        }
        let mut party = Party::new(social, &me, &state)?;
        party.wait_for_host()?;
        let rom = std::fs::read(rom).map_err(|error| Error::Storage(error.to_string()))?;
        Ok(Self {
            party,
            game,
            rom,
            deck: Arc::new(Deck::new(session, collide)),
        })
    }

    fn guest(&self, glance: &Glance, ground: &Ground) -> Option<Box<dyn Guest>> {
        let deck = Arc::clone(&self.deck);
        let parley = Parley::new(&ground.stage, &self.party.social, ground.errand(&deck));
        let generation = gen_of(self.game)?;
        if generation <= 3 {
            return Some(Box::new(Handheld {
                game: self.game,
                overlay: gb::Overlay::new(generation, &self.rom),
                links: map_links(generation, &self.rom),
                names: Names::open(),
                parley,
                deck,
            }));
        }
        let game = nds::Game::of(self.game)?;
        Some(Box::new(Dual {
            reader: nds::Reader::new(game, 8),
            zones: Zones::read(&self.rom),
            overlay: Sheet::read(&self.rom).map(ds::Overlay::new),
            local: Local::default(),
            names: Names::open(),
            glance: glance.clone(),
            ram: vec![0; SIZE],
            started: Instant::now(),
            turn: 0,
            spot: None,
            shown: vec![],
            face: None,
            button: Edge::default(),
            parley,
            deck,
        }))
    }

    pub fn sail(
        self,
        link: &Link,
        glance: Glance,
        log: Log,
        ground: &Ground,
    ) -> std::result::Result<Crew, String> {
        let guest = self.guest(&glance, ground).ok_or("coop_incompatible_rom")?;
        link.post(move |scene| scene.board(Some(guest)));
        let crew = Crew(Arc::clone(&self.deck));
        let (party, deck) = (self.party, self.deck);
        std::thread::Builder::new()
            .name("pklab-coop".into())
            .spawn(move || {
                sail(party, &deck, &glance, &log);
                deck.closed.store(true, Ordering::Relaxed);
                held(&deck.shown).clear();
            })
            .map_err(|_| "coop_direct_unreachable")?;
        Ok(crew)
    }
}

fn turn(
    party: &mut Party,
    deck: &Deck,
    glance: &Glance,
    asked: &mut Option<Instant>,
) -> Result<()> {
    if asked.is_none_or(|asked| asked.elapsed() >= STATE_EVERY) {
        *asked = Some(Instant::now());
        let state = state(&party.social, &deck.session)?;
        if state.get("closed").truthy() {
            return refuse("coop_session_closed");
        }
        party.members = state.get("members").as_dict().cloned().unwrap_or_default();
        if state.has("links") {
            party.configure(&state)?;
        }
    }
    let links = party.links.iter();
    *held(&deck.links) = links
        .map(|(peer, id, _)| (peer.clone(), id.clone()))
        .collect();
    *held(&deck.party_at) = glance.party_at();
    let pose = held(&deck.here).as_ref().and_then(Place::pose);
    let players = party.exchange(sequence_now(), pose.as_ref(), glance.in_battle());
    *held(&deck.players) = players;
    Ok(())
}

fn sail(mut party: Party, deck: &Deck, glance: &Glance, log: &Log) {
    let (mut failures, mut asked) = (0, None);
    while !deck.is_closed() {
        let rest = match turn(&mut party, deck, glance, &mut asked) {
            Ok(()) => {
                failures = 0;
                TURN
            }
            Err(error) => {
                failures += 1;
                let error = error.to_string();
                if failures == 1 {
                    log(&format!("[Coop] {error}"));
                }
                if OVER.contains(&error.as_str()) {
                    return;
                }
                LONGEST_REST.min(TURN + Duration::from_millis(500) * failures)
            }
        };
        std::thread::sleep(rest);
    }
}

pub struct Crew(Arc<Deck>);

impl Crew {
    pub fn deck(&self) -> Arc<Deck> {
        Arc::clone(&self.0)
    }
}

impl Drop for Crew {
    fn drop(&mut self) {
        self.0.closed.store(true, Ordering::Relaxed);
    }
}

pub fn listed(partners: &[Partner]) -> Wire {
    let rows = partners.iter().map(|partner| {
        let at = |pick: fn((i32, i32)) -> i32| partner.at.map(|at| i64::from(pick(at)));
        Dict::new()
            .with("peer", partner.peer.as_str())
            .with("nickname", partner.nickname.as_str())
            .with("here", partner.here)
            .with("x", at(|(x, _)| x))
            .with("y", at(|(_, y)| y))
            .with("battle", partner.battle)
            .with("color", partner.color.as_deref())
            .with("look", i64::from(partner.look))
            .with("face", i64::from(partner.face))
            .with("gait", i64::from(partner.gait))
    });
    Wire::from(rows.map(Wire::from).collect::<Vec<_>>())
}
