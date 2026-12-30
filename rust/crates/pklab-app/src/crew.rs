use crate::app::{held, App};
use crate::lens::{Darkroom, Lens};
use crate::parley::{Around, Ask, Herald, Parley};
use crate::soul::Diary;
use crate::stage::Stage;
use crate::trades::Tale;
use crate::{gate, social, spectate, trades};
use pklab_coop::bw2::story::Story;
use pklab_coop::ctr::mail::{self, Friend};
use pklab_coop::ctr::Walker;
use pklab_coop::dialogue::{Request, BATTLE_GROUP};
use pklab_coop::ds::frame::Zones;
use pklab_coop::ds::local::Local;
use pklab_coop::ds::sheet::Sheet;
use pklab_coop::ds::touch;
use pklab_coop::links::{map_links, offsets, Links};
use pklab_coop::partner::{Partner, Screen, Sprite};
use pklab_coop::place::{partners, Place, Player};
use pklab_coop::plate::{
    battle_icon_frame, render_plate, small_color, small_name, trade_icon_frame, trade_sprite, Look,
    Shape,
};
use pklab_coop::talk::Edge;
use pklab_coop::text::Font;
use pklab_coop::toast::Message;
use pklab_coop::{ds, gb};
use pklab_live::ctr::Spot;
use pklab_live::nds::{self, BASE, SIZE};
use pklab_net::client::{CoopRequest, SocialClient};
use pklab_net::direct::{sequence_now, AutomaticMovement, Options, Relay};
use pklab_net::pose::Pose;
use pklab_net::soul_link::SoulLink;
use pklab_net::spectator::{BattleSpectator, Link as Share};
use pklab_net::trade_any::gen_of;
use pklab_play::live::Glance;
use pklab_play::{Cartridge, Core, Guest, Link, Sight};
use pklab_rom::bw2_coop_patch::Prepared;
use pklab_wire::clock::monotonic;
use pklab_wire::error::{refuse, Error, Result};
use pklab_wire::value::{Dict, Value as Wire};
use std::collections::{HashMap, VecDeque};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use white2::{is_sequel, Crossing, Kit, Meeting};

const TURN: Duration = Duration::from_millis(64);
const STATE_EVERY: Duration = Duration::from_millis(1500);
const HOST_WITHIN: Duration = Duration::from_secs(3);
const LONGEST_REST: Duration = Duration::from_secs(5);
const ALONE_EVERY: u32 = 4;
const REACH: f64 = 1.6;
const CLOSE: f64 = 1.05;
const TALKS: usize = 8;
const NOTES: usize = 12;
const BATTLE_ICON: i32 = 13;
const BATTLE_ICON_GAP: i32 = 2;
const KEY_A: u32 = 1;
const SIDES: [(u32, (f64, f64)); 4] = [
    (1 << 4, (1.0, 0.0)),
    (1 << 5, (-1.0, 0.0)),
    (1 << 6, (0.0, -1.0)),
    (1 << 7, (0.0, 1.0)),
];
const MAIL_AGE: f64 = 1.0;
const CUT: &str = "La connexion coop a été interrompue";
const OFF_MAP: &str = "Reviens sur la carte avant de lancer le ×4 en coop";
pub const SOUL_ONLY: &str = "coop_3ds_soul_only";
const STILL_THERE: &str = "Impossible de retirer les avatars avant la chasse";
const OVER: [&str; 3] = [
    "coop_session_inactive",
    "unknown_coop_session",
    "coop_session_closed",
];

mod white2;

pub type Log = Arc<dyn Fn(&str) + Send + Sync>;

pub struct Deck {
    pub session: String,
    players: Mutex<Vec<Player>>,
    here: Mutex<Option<Place>>,
    shown: Mutex<Vec<Partner>>,
    far: Mutex<Vec<(String, Pose)>>,
    mail: Mutex<(Vec<Friend>, f64)>,
    stand: Mutex<Option<(Option<Spot>, f64)>>,
    unseen: Mutex<Option<String>>,
    party_at: Mutex<Option<u32>>,
    talks: Mutex<VecDeque<String>>,
    links: Mutex<Vec<Share>>,
    members: Mutex<Dict>,
    battles: Mutex<Vec<(String, String)>>,
    watch: Mutex<Option<String>>,
    notes: Mutex<VecDeque<Message>>,
    pub lens: Lens,
    pub spectator: OnceLock<Arc<BattleSpectator>>,
    pub soul: OnceLock<Arc<SoulLink>>,
    pub apart: bool,
    resting: AtomicBool,
    collide: AtomicBool,
    closed: AtomicBool,
}

pub fn is_apart(game: &str) -> bool {
    gen_of(game).is_some_and(|gen| gen > 5)
}

pub fn is_soul_only(game: &str) -> bool {
    is_apart(game) && mail::address(game).is_none()
}

pub fn message(note: &Dict) -> Message {
    let text = |key: &str| note.get(key).as_str().unwrap_or_default().to_string();
    Message {
        peer: text("peer"),
        nickname: text("nickname"),
        body: text("body"),
    }
}

impl Deck {
    pub(crate) fn new(session: &str, collide: bool) -> Self {
        Self {
            session: session.into(),
            players: Mutex::default(),
            here: Mutex::default(),
            shown: Mutex::default(),
            far: Mutex::default(),
            mail: Mutex::default(),
            stand: Mutex::default(),
            unseen: Mutex::default(),
            party_at: Mutex::default(),
            talks: Mutex::default(),
            links: Mutex::default(),
            members: Mutex::default(),
            battles: Mutex::default(),
            watch: Mutex::default(),
            notes: Mutex::default(),
            lens: Lens::default(),
            spectator: OnceLock::new(),
            soul: OnceLock::new(),
            apart: false,
            resting: AtomicBool::new(false),
            collide: AtomicBool::new(collide),
            closed: AtomicBool::new(false),
        }
    }

    pub fn is_closed(&self) -> bool {
        self.closed.load(Ordering::Relaxed)
    }

    fn is_resting(&self) -> bool {
        self.resting.load(Ordering::Relaxed)
    }

    pub fn partners(&self) -> Vec<Partner> {
        held(&self.shown).clone()
    }

    pub fn far(&self) -> Vec<(String, Pose)> {
        held(&self.far).clone()
    }

    pub(crate) fn ctr_name(&self, id: u32) -> Option<String> {
        let far = self.far();
        let (peer, _) = far
            .iter()
            .find(|(peer, _)| pklab_coop::place::map_code("friend", peer) == id)?;
        let members = held(&self.members);
        let member = members.get(peer).as_dict()?;
        let nickname = member.get("nickname").as_str()?;
        (member.get("joined").truthy() && !nickname.is_empty()).then(|| nickname.to_owned())
    }

    pub(crate) fn set_stand(&self, spot: Option<Spot>) {
        *held(&self.stand) = Some((spot, monotonic()));
    }

    pub(crate) fn tell_unseen(&self) {
        if let Some(body) = held(&self.unseen).take() {
            let note = Dict::new().with("peer", "coop").with("nickname", "Coop");
            self.note(&[note.with("body", body)]);
        }
    }

    fn stand(&self, glance: &Glance) -> Option<Spot> {
        let seen = held(&self.stand).filter(|(_, at)| monotonic() - at < MAIL_AGE);
        seen.map_or_else(|| glance.spot(), |(spot, _)| spot)
    }

    pub(crate) fn mail(&self) -> Vec<Friend> {
        let (friends, written) = &*held(&self.mail);
        let is_fresh = !self.is_closed() && monotonic() - written < MAIL_AGE;
        if is_fresh {
            friends.clone()
        } else {
            Vec::new()
        }
    }

    pub fn take_call(&self) -> Dict {
        if let Some(peer) = held(&self.watch).take() {
            let members = held(&self.members);
            let member = members.get(&peer).as_dict();
            let nickname = member.and_then(|member| member.get("nickname").as_str());
            return Dict::new()
                .with("peer", peer.as_str())
                .with("watch", self.session.as_str())
                .with("nickname", nickname);
        }
        let peer = held(&self.talks).pop_front();
        peer.map_or_else(Dict::new, |peer| Dict::new().with("peer", peer))
    }

    pub fn watch(&self, peer: &str) {
        *held(&self.watch) = Some(peer.into());
    }

    pub fn shares(&self) -> Vec<Share> {
        held(&self.links).clone()
    }

    pub fn on_air(&self) -> (Wire, Wire) {
        let row =
            |peer: &str, nickname: &str| Dict::new().with("peer", peer).with("nickname", nickname);
        let battles = held(&self.battles);
        let battles = battles.iter().map(|(peer, name)| row(peer, name).into());
        let players = held(&self.players);
        let players = players.iter();
        let players =
            players.map(|it| row(&it.peer, &it.nickname).with("battle", it.battle).into());
        (Wire::List(battles.collect()), Wire::List(players.collect()))
    }

    pub fn take_notes(&self) -> VecDeque<Message> {
        std::mem::take(&mut held(&self.notes))
    }

    pub(crate) fn note(&self, found: &[Dict]) {
        let mut notes = held(&self.notes);
        notes.extend(found.iter().map(message));
        let extra = notes.len().saturating_sub(NOTES);
        notes.drain(..extra);
    }

    fn end(&self, glance: &Glance) {
        self.closed.store(true, Ordering::Relaxed);
        if let Some(soul) = self.soul.get() {
            let _ = soul.close();
        }
        if let Some(spectator) = self.spectator.get() {
            spectator.close();
        }
        glance.with_state(|state| state.in_field = false);
        held(&self.shown).clear();
        held(&self.far).clear();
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
        Self(crate::parley::name_font())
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
        let name = small_name(name.unwrap_or("?"), color, font);
        if partner.battle {
            fighter(&name)
        } else {
            name
        }
    }
}

fn fighter(name: &Sprite) -> Sprite {
    let badge = BATTLE_ICON + BATTLE_ICON_GAP + name.height as i32;
    let look = Look {
        battle: Some(battle_icon_frame(monotonic())),
        ..Look::default()
    };
    let shape = Shape {
        width: BATTLE_ICON.max(name.width as i32),
        height: badge,
        unit: 1,
        badge,
        gap: 0,
    };
    render_plate(&look, shape, Some(name))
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
        self.deck.lens.film(screen);
        let overlay = &self.overlay;
        let peer_at = |x, y| overlay.peer_at(x, y).map(str::to_string);
        self.parley.paint(
            screen,
            &shown,
            Around::at(is_placed, sight.fighting),
            peer_at,
        );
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
        self.deck.lens.film(screen);
        self.walk(core, screen);
        let overlay = &self.overlay;
        let peer_at = |x, y| overlay.as_ref()?.peer_at(x, y).map(str::to_string);
        let state = Around::at(self.spot.is_some(), self.glance.in_battle());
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
    apart: bool,
    host: String,
    is_host: bool,
    links: Vec<(String, String, AutomaticMovement)>,
    members: Dict,
    me: String,
    walker: Walker,
    last: Option<Pose>,
}

fn dict<'a>(data: &'a Dict, key: &str) -> Result<&'a Dict> {
    data.get(key).as_dict().ok_or(Error::Invalid)
}

impl Party {
    fn new(social: &Arc<SocialClient>, me: &str, state: &Dict, apart: bool) -> Result<Self> {
        let host = state.str("host")?.to_string();
        let mut party = Self {
            social: Arc::clone(social),
            apart,
            is_host: host == me,
            host,
            links: vec![],
            members: Dict::new(),
            me: me.into(),
            walker: Walker::default(),
            last: None,
        };
        party.configure(state)?;
        Ok(party)
    }

    fn configure(&mut self, state: &Dict) -> Result<()> {
        self.members = dict(state, "members")?.clone();
        if self.apart && self.last.is_none() {
            return Ok(());
        }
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

    fn named(&self, peer: &str) -> Option<(&Dict, &str)> {
        let member = self.members.get(peer).as_dict()?;
        let nickname = member.get("nickname").as_str()?;
        let is_here = member.get("joined").truthy() && !nickname.is_empty();
        is_here.then_some((member, nickname))
    }

    fn ordinary(&self) -> &[(String, String, AutomaticMovement)] {
        if self.apart {
            &[]
        } else {
            &self.links
        }
    }

    fn step(&mut self, spot: Option<Spot>) -> Option<Pose> {
        self.last = self.walker.pose(spot).or(self.last.take());
        self.last.clone()
    }

    fn distant(&self) -> Vec<(String, Pose)> {
        let links = self.links.iter().filter(|_| self.apart);
        let found = links.filter_map(|(peer, _, link)| {
            self.named(peer)?;
            Some((peer.clone(), link.peer_pose()?.clone()))
        });
        found.collect()
    }

    fn battles(&self) -> Vec<(String, String)> {
        let is_linked = self.is_linked();
        let links = self.ordinary().iter().filter(|_| is_linked);
        let fighting = links.filter(|(_, _, link)| link.is_battling());
        let named =
            fighting.filter_map(|(peer, ..)| Some((peer.clone(), self.named(peer)?.1.into())));
        named.collect()
    }

    fn shares(&self) -> Vec<Share> {
        let links = self.ordinary().iter().map(|(peer, id, link)| Share {
            peer: peer.clone(),
            id: id.clone(),
            watched: link.is_watched(),
        });
        links.collect()
    }

    fn poses(
        &mut self,
        sequence: u64,
        pose: Option<&Pose>,
        battle: bool,
        watched: Option<&str>,
    ) -> Vec<(String, Option<Pose>)> {
        let mut poses = vec![];
        for (peer, _, link) in &mut self.links {
            let met = link.exchange(sequence, pose, battle, watched == Some(peer));
            let met = met.unwrap_or_else(|_| link.last_pose(pose));
            poses.push((peer.clone(), met));
        }
        if self.is_linked() {
            poses
        } else {
            vec![]
        }
    }

    fn players(&self, met: &[(String, Option<Pose>)]) -> Vec<Player> {
        let met = self.ordinary().iter().zip(met);
        let met = met.filter_map(|((peer, _, link), (_, pose))| {
            let (member, nickname) = self.named(peer).filter(|_| link.connected())?;
            Some(Player {
                peer: peer.clone(),
                nickname: nickname.into(),
                battle: link.is_battling(),
                color: member.get("nameColor").as_str().map(Into::into),
                pose: pose.clone(),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coop_fonts_draw_partner_names() {
        let names = Names::open();
        let partner = Partner {
            nickname: "Éloïse".into(),
            ..Partner::default()
        };
        let sprite = names.draw(&partner);
        assert!(sprite.width > 1 && sprite.height > 1);
    }

    #[test]
    fn ctr_name_requires_a_joined_far_peer() {
        let deck = Deck::new("session", false);
        let peer = "friend";
        *held(&deck.members) = Dict::new().with(
            peer,
            Dict::new().with("joined", true).with("nickname", "Kris"),
        );
        held(&deck.far).push((peer.into(), Pose::default()));
        assert_eq!(
            deck.ctr_name(pklab_coop::place::map_code("friend", peer))
                .as_deref(),
            Some("Kris")
        );
        assert_eq!(deck.ctr_name(0), None);
        *held(&deck.members) = Dict::new().with(
            peer,
            Dict::new().with("joined", false).with("nickname", "Kris"),
        );
        assert_eq!(
            deck.ctr_name(pklab_coop::place::map_code("friend", peer)),
            None
        );
    }
}

#[derive(Clone)]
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
    if peer == Some(BATTLE_GROUP) {
        let is_sent = request.kind == "chat_send";
        let body = is_sent.then(|| request.data.get("body"));
        let spectator = deck.spectator.get().ok_or("battle_group_unavailable")?;
        return Ok(spectator.room_chat(body));
    }
    let link = deck
        .shares()
        .into_iter()
        .find(|share| Some(share.peer.as_str()) == peer);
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
    Ok(app.social.coop_battle_chat(&link.id, message))
}

pub struct Boarding {
    party: Party,
    game: &'static str,
    rom: Vec<u8>,
    deck: Arc<Deck>,
    kit: Option<Kit>,
}

impl Boarding {
    pub fn open(
        social: &Arc<SocialClient>,
        session: &str,
        game: &'static str,
        rom: &Path,
        collide: bool,
    ) -> Result<Self> {
        let kit = is_sequel(game).then(|| Kit::open(rom)).transpose()?;
        let state = if kit.is_some() {
            let state = white2::state(social, session, game)?;
            white2::may_board(&state)?;
            state
        } else {
            let state = state(social, session)?;
            let is_open = state.get("game").equals_str(game) && !state.get("closed").truthy();
            if !is_open || !state.has("links") {
                return refuse("coop_incompatible_rom");
            }
            state
        };
        let apart = is_apart(game);
        if is_soul_only(game) && !state.get("soulPlanned").truthy() {
            return refuse(SOUL_ONLY);
        }
        let me = social.seen().me.as_str().map(str::to_string);
        let me = me.unwrap_or_default();
        let member = state.get("members").as_dict();
        let member = member.and_then(|members| members.get(&me).as_dict());
        if !member.is_some_and(|member| member.get("joined").truthy()) {
            return refuse("coop_session_inactive");
        }
        let mut party = Party::new(social, &me, &state, apart)?;
        party.wait_for_host()?;
        let rom = if kit.is_some() || apart {
            vec![]
        } else {
            std::fs::read(rom).map_err(|error| Error::Storage(error.to_string()))?
        };
        let mut deck = Deck::new(session, collide);
        deck.apart = apart;
        Ok(Self {
            party,
            game,
            rom,
            deck: Arc::new(deck),
            kit,
        })
    }

    pub fn prepare(&mut self, base: &Path, log: &dyn Fn(&str)) {
        if let Some(kit) = &mut self.kit {
            kit.prepare(base, log);
        }
    }

    pub fn cartridge(
        &self,
        rom: &Path,
        open: impl Fn(&Path) -> std::result::Result<Cartridge, String>,
    ) -> std::result::Result<Cartridge, String> {
        match &self.kit {
            Some(kit) => kit.cartridge(open),
            None if mail::address(self.game).is_some() => Ok(open(rom)?.with_guests()),
            None => open(rom),
        }
    }

    pub fn take_prepared(&mut self) -> Option<Prepared> {
        self.kit.as_mut()?.take_prepared()
    }

    fn tale(&self) -> Option<Tale> {
        let kit = self.kit.as_ref()?;
        Some(Tale {
            deck: Arc::clone(&self.deck),
            rom: kit.rom.clone(),
            story: Arc::<Story>::clone(&kit.story),
        })
    }

    fn guest(&mut self, glance: &Glance, ground: &Ground, log: &Log) -> Option<Box<dyn Guest>> {
        let deck = Arc::clone(&self.deck);
        if deck.apart {
            let app = ground.app.upgrade();
            *held(&deck.unseen) = app.map(|app| {
                app.say(
                    "Cette version du jeu ne peut pas montrer tes amis. Ta partie reste jouable.",
                )
            });
            return Some(Box::new(Herald::new(&ground.stage, &deck, glance)));
        }
        let parley = Parley::new(
            &ground.stage,
            &self.party.social,
            &deck,
            ground.errand(&deck),
            self.kit.is_none(),
        );
        if let Some(kit) = self.kit.take() {
            return Some(Box::new(kit.guest(&deck, parley, glance, log)));
        }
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

    fn crew_up(&self, link: &Link, glance: &Glance, ground: &Ground, log: &Log) {
        let social = &self.party.social;
        if self.deck.apart {
            return bind_souls(social, &self.deck, glance, ground, Arc::clone(log));
        }
        let stage = spectate::Party {
            deck: Arc::downgrade(&self.deck),
            glance: glance.clone(),
            link: link.clone(),
            darkroom: Darkroom::default(),
        };
        let spectator = BattleSpectator::new(Arc::clone(social), Arc::new(stage));
        let _ = self.deck.spectator.set(Arc::new(spectator));
        bind_souls(social, &self.deck, glance, ground, Arc::clone(log));
    }

    pub fn sail(
        mut self,
        link: &Link,
        glance: Glance,
        log: Log,
        ground: &Ground,
    ) -> std::result::Result<Crew, String> {
        let meeting = self.kit.as_ref().map(|kit| Arc::clone(&kit.meeting));
        let (tale, again) = (self.tale(), self.kit.as_ref().map(Kit::again));
        let guest = self
            .guest(&glance, ground, &log)
            .ok_or("coop_incompatible_rom")?;
        self.crew_up(link, &glance, ground, &log);
        link.post(move |scene| scene.board(Some(guest)));
        let way_out = meeting.clone().zip(Some(link.clone()));
        let berth = again.map(|kit| Berth {
            kit,
            game: self.game,
            glance: glance.clone(),
            log: Arc::clone(&log),
            ground: ground.clone(),
        });
        let crew_deck = Arc::clone(&self.deck);
        let aside = crew_deck
            .apart
            .then(|| (Arc::clone(&ground.stage), glance.clone()));
        let (party, deck, game, link) = (self.party, self.deck, self.game, link.clone());
        let trip = std::thread::Builder::new()
            .name("pklab-coop".into())
            .spawn(move || {
                let party = match &meeting {
                    Some(meeting) => {
                        let crossing = Crossing {
                            deck: &deck,
                            meeting,
                            glance: &glance,
                            link: &link,
                            log: &log,
                        };
                        crossing.sail(party, game)
                    }
                    None => sail(party, &deck, &glance, &log),
                };
                deck.end(&glance);
                party
            })
            .map_err(|_| "coop_direct_unreachable")?;
        Ok(Crew {
            deck: crew_deck,
            way_out,
            tale,
            trip: Some(trip),
            berth,
            aside,
        })
    }
}

fn bind_souls(
    social: &Arc<SocialClient>,
    deck: &Arc<Deck>,
    glance: &Glance,
    ground: &Ground,
    log: Log,
) {
    let diary = Diary {
        deck: Arc::downgrade(deck),
        glance: glance.clone(),
        rom: ground.rom.clone(),
        log,
    };
    let lang = ground.app.upgrade();
    let lang = lang.map(|app| app.speech.dictionary(&app.log));
    let broker = Arc::<SocialClient>::clone(social);
    let lang = lang.unwrap_or_default();
    let soul = SoulLink::new(broker, Arc::new(diary), &deck.session, lang);
    let _ = deck.soul.set(Arc::new(soul));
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
        if state.has("links") && !deck.apart {
            party.configure(&state)?;
        }
        held(&deck.members).clone_from(&party.members);
        if let Some(soul) = deck.soul.get() {
            soul.pulse(&state)?;
            deck.note(&soul.take_notices());
        }
        if state.has("links") && deck.apart {
            party.configure(&state)?;
        }
    }
    *held(&deck.party_at) = glance.party_at();
    let here = *held(&deck.here);
    let is_fighting = glance.in_battle();
    let in_field = (here.is_some() || deck.apart) && !is_fighting;
    glance.with_state(|state| state.in_field = in_field && !deck.is_resting());
    let spot = deck.apart.then(|| deck.stand(glance)).flatten();
    let spot = spot.filter(|_| !deck.is_resting());
    let pose = if deck.apart {
        party.step(spot).filter(|_| !deck.is_resting())
    } else {
        here.as_ref().and_then(Place::pose)
    };
    let spectator = deck.spectator.get();
    let watched = spectator.and_then(|spectator| spectator.watched_peer());
    let met = party.poses(
        sequence_now(),
        pose.as_ref(),
        is_fighting,
        watched.as_deref(),
    );
    *held(&deck.players) = party.players(&met);
    let far = party.distant();
    *held(&deck.mail) = (mail::friends(spot, &far), monotonic());
    *held(&deck.far) = far;
    *held(&deck.links) = party.shares();
    if let Some(spectator) = spectator {
        spectator.sync()?;
    }
    *held(&deck.battles) = party.battles();
    Ok(())
}

fn sail(mut party: Party, deck: &Deck, glance: &Glance, log: &Log) -> Party {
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
                    return party;
                }
                LONGEST_REST.min(TURN + Duration::from_millis(500) * failures)
            }
        };
        std::thread::sleep(rest);
    }
    party
}

struct Berth {
    kit: Kit,
    game: &'static str,
    glance: Glance,
    log: Log,
    ground: Ground,
}

pub struct Crew {
    deck: Arc<Deck>,
    way_out: Option<(Arc<Meeting>, Link)>,
    tale: Option<Tale>,
    trip: Option<JoinHandle<Party>>,
    berth: Option<Berth>,
    aside: Option<(Arc<Stage>, Glance)>,
}

impl Crew {
    pub fn is_open(&self) -> bool {
        !self.deck.is_closed()
    }

    pub fn can_rest(&self) -> bool {
        (self.berth.is_some() || self.aside.is_some()) && self.is_open()
    }

    pub fn tale(&self) -> Option<Tale> {
        self.tale.clone()
    }

    fn close(&self) -> bool {
        self.deck.closed.store(true, Ordering::Relaxed);
        if let Some(spectator) = self.deck.spectator.get() {
            spectator.close();
        }
        let way_out = self.way_out.as_ref();
        way_out.is_none_or(|(meeting, link)| meeting.wait_for_the_way_out(link))
    }

    fn land(&mut self) -> Option<(Party, Berth)> {
        let party = self.trip.take()?.join().ok()?;
        Some((party, self.berth.take()?))
    }

    pub fn rest(&mut self) -> std::result::Result<(), String> {
        if let Some((_, glance)) = self.aside.as_ref().filter(|_| self.is_open()) {
            self.deck.resting.store(true, Ordering::Relaxed);
            glance.with_state(|state| state.in_field = false);
            return Ok(());
        }
        let Some((meeting, link)) = self.way_out.clone().filter(|_| self.can_rest()) else {
            return Err(CUT.into());
        };
        if !meeting.is_on_map() {
            return Err(OFF_MAP.into());
        }
        let is_cleared = self.close();
        let (party, berth) = self.land().ok_or(CUT)?;
        if !is_cleared {
            self.depart(party, berth, &link)?;
            return Err(STILL_THERE.into());
        }
        let deck = Arc::new(Deck::new(&self.deck.session, self.deck.collides()));
        let log = Arc::clone(&berth.log);
        bind_souls(&party.social, &deck, &berth.glance, &berth.ground, log);
        let (resting, glance, game) = (Arc::clone(&deck), berth.glance.clone(), berth.game);
        let trip = std::thread::Builder::new()
            .name("pklab-coop-hunt".into())
            .spawn(move || {
                let party = white2::rest(party, &resting, game);
                resting.end(&glance);
                party
            });
        *self = Self {
            deck,
            way_out: None,
            tale: None,
            trip: Some(trip.map_err(|_| CUT)?),
            berth: Some(berth),
            aside: None,
        };
        Ok(())
    }

    pub fn wake(&mut self, link: &Link) -> std::result::Result<(), String> {
        if !self.can_rest() {
            return Err(CUT.into());
        }
        if let Some((stage, glance)) = &self.aside {
            let herald = Herald::new(stage, &self.deck, glance);
            link.post(move |scene| scene.board(Some(Box::new(herald))));
            self.deck.resting.store(false, Ordering::Relaxed);
            return Ok(());
        }
        self.close();
        let (party, berth) = self.land().ok_or(CUT)?;
        self.depart(party, berth, link)
    }

    fn depart(
        &mut self,
        party: Party,
        berth: Berth,
        link: &Link,
    ) -> std::result::Result<(), String> {
        let boarding = Boarding {
            party,
            game: berth.game,
            rom: vec![],
            deck: Arc::new(Deck::new(&self.deck.session, self.deck.collides())),
            kit: Some(berth.kit),
        };
        *self = boarding.sail(link, berth.glance, berth.log, &berth.ground)?;
        Ok(())
    }

    pub fn deck(&self) -> Arc<Deck> {
        Arc::clone(&self.deck)
    }
}

impl Drop for Crew {
    fn drop(&mut self) {
        self.close();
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
