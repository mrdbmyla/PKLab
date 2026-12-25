use super::*;
use crate::parley::Around;
use pklab_coop::bw2::field::Field;
use pklab_coop::bw2::party::{Member, Party as Avatars};
use pklab_coop::bw2::story::{story, Orders, Story};
use pklab_coop::plate::{Placed, Plates};
use pklab_coop::talk;
use pklab_live::nds::MainRam;
use pklab_net::client::expected_rom;
use pklab_net::pose::LocalCoopPose;
use pklab_play::{Cartridge, Speed};
use pklab_rom::bw2_coop_patch::{static_hook, Prepared};
use pklab_rom::bw2_coop_rom::verified_bw2_rom;
use pklab_save::bw2_coop_state::for_launch;
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver};

const IMAGE: f64 = 560_190.0 / 33_513_982.0;
const STORY_WITHIN: Duration = Duration::from_secs(5);
const LEAVE_WITHIN: Duration = Duration::from_secs(1);
const PACKET: Duration = Duration::from_millis(75);
const FAST_PACKET: Duration = Duration::from_millis(60);
const NEWS_EVERY: Duration = Duration::from_millis(500);
const REST_NEWS_EVERY: Duration = Duration::from_secs(1);
const REST_PACKET: Duration = Duration::from_millis(80);
const REST_ENDINGS: [&str; 4] = [
    "coop_session_inactive",
    "unknown_coop_session",
    "coop_session_closed",
    "identity",
];
const TOP: (f64, f64) = (256.0, 192.0);
const ENDINGS: [&str; 7] = [
    "coop_session_inactive",
    "unknown_coop_session",
    "coop_incompatible_rom",
    "coop_3ds_paused",
    "identity",
    "coop_session_closed",
    "coop_guest_pending",
];

pub fn is_sequel(game: &str) -> bool {
    matches!(game, "POKEMON B2" | "POKEMON W2")
}

#[derive(Clone)]
struct Person {
    peer: String,
    nickname: String,
    color: Option<String>,
    pose: Option<Pose>,
}

#[derive(Default)]
pub struct Meeting {
    samples: Mutex<LocalCoopPose>,
    news: Mutex<Option<Vec<Member>>>,
    people: Mutex<Vec<Person>>,
    me: Mutex<(String, Option<String>)>,
    in_field: AtomicBool,
    on_map: AtomicBool,
    released: AtomicBool,
    cleared: AtomicBool,
}

impl Meeting {
    pub fn is_on_map(&self) -> bool {
        self.on_map.load(Ordering::Relaxed)
    }

    pub fn wait_for_the_way_out(&self, link: &Link) -> bool {
        let limit = Instant::now() + LEAVE_WITHIN;
        while !self.released.load(Ordering::Relaxed)
            && !link.is_stopped()
            && !link.is_paused()
            && Instant::now() < limit
        {
            std::thread::sleep(Duration::from_millis(5));
        }
        self.cleared.load(Ordering::Relaxed)
    }
}

pub struct Kit {
    field: Field,
    orders: Orders,
    pub rom: PathBuf,
    prepared: Option<Prepared>,
    fixed: bool,
    pub story: Arc<Story>,
    pub meeting: Arc<Meeting>,
}

impl Kit {
    pub fn open(rom: &Path) -> Result<Self> {
        let found = verified_bw2_rom(rom).ok().flatten();
        let Some(field) = found.and_then(Field::new) else {
            return refuse("coop_incompatible_rom");
        };
        let (story, orders) = story(STORY_WITHIN);
        Ok(Self {
            field,
            orders,
            rom: rom.to_path_buf(),
            prepared: None,
            fixed: false,
            story: Arc::new(story),
            meeting: Arc::default(),
        })
    }

    pub fn again(&self) -> Self {
        let (story, orders) = story(STORY_WITHIN);
        Self {
            field: self.field.clone(),
            orders,
            rom: self.rom.clone(),
            prepared: None,
            fixed: self.fixed,
            story: Arc::new(story),
            meeting: Arc::default(),
        }
    }

    pub fn prepare(&mut self, base: &Path, log: &dyn Fn(&str)) {
        self.prepared = for_launch(&self.rom, base, true, None, true).ok().flatten();
        self.fixed = self.prepared.is_some();
        if !self.fixed {
            log("[Coop] ROM ou état sans crochet statique : JIT désactivé.");
        }
    }

    pub fn cartridge(
        &self,
        open: impl Fn(&Path) -> std::result::Result<Cartridge, String>,
    ) -> std::result::Result<Cartridge, String> {
        match &self.prepared {
            Some(prepared) => open(prepared.rom())?.standing_for(&self.rom),
            None => open(&self.rom),
        }
    }

    pub fn take_prepared(&mut self) -> Option<Prepared> {
        self.prepared.take()
    }

    pub fn guest(self, deck: &Arc<Deck>, parley: Parley, glance: &Glance, log: &Log) -> Walker {
        Walker {
            fixed: self.fixed,
            avatars: Avatars::new(self.field, self.fixed, self.orders),
            copy: Copy {
                ram: vec![0; SIZE],
                writes: vec![],
            },
            plates: Names::open().0.map(|font| Plates::small(font, 1)),
            labels: vec![],
            fights: vec![],
            now: 0.0,
            turn: 0,
            is_met: false,
            is_gone: false,
            presses_a: false,
            told: None,
            meeting: self.meeting,
            deck: Arc::clone(deck),
            glance: glance.clone(),
            log: Arc::clone(log),
            parley,
        }
    }
}

struct Copy {
    ram: Vec<u8>,
    writes: Vec<(u32, Vec<u8>)>,
}

impl MainRam for Copy {
    fn bytes(&self) -> &[u8] {
        &self.ram
    }

    fn write(&mut self, offset: usize, data: &[u8]) {
        self.ram.write(offset, data);
        self.writes.push((BASE + offset as u32, data.to_vec()));
    }
}

pub struct Walker {
    avatars: Avatars,
    fixed: bool,
    copy: Copy,
    plates: Option<Plates>,
    labels: Vec<(String, [i32; 4])>,
    fights: Vec<(String, (f64, f64))>,
    now: f64,
    turn: u32,
    is_met: bool,
    is_gone: bool,
    presses_a: bool,
    told: Option<&'static str>,
    meeting: Arc<Meeting>,
    deck: Arc<Deck>,
    glance: Glance,
    log: Log,
    parley: Parley,
}

fn told_pose(pose: &Pose) -> talk::Pose {
    talk::Pose {
        zone: pose.zone.into(),
        x: pose.x.into(),
        z: pose.z.into(),
        height: pose.height.into(),
        facing: pose.facing,
        battle: pose.battle,
    }
}

impl Walker {
    fn walk(&mut self, core: &mut dyn Core) {
        self.turn = self.turn.wrapping_add(1);
        self.now += IMAGE;
        let is_closed = self.deck.is_closed();
        if is_closed {
            self.is_met = false;
            self.avatars.leave(self.now);
        } else if let Some(news) = held(&self.meeting.news).take() {
            self.is_met = news.iter().any(|member| member.pose.is_some());
            self.avatars.receive(news, self.now);
        }
        let is_idle = !self.is_met && self.avatars.is_gone(&self.copy);
        if !is_closed && is_idle && !self.turn.is_multiple_of(ALONE_EVERY) {
            return;
        }
        core.read(BASE, &mut self.copy.ram);
        for (at, code) in static_hook(&self.copy.ram)
            .filter(|_| self.fixed)
            .into_iter()
            .flatten()
        {
            self.copy.write(at, &code);
        }
        let fault = self.avatars.frame(&mut self.copy, self.now).err();
        if let Some(fault) = fault.filter(|_| fault != self.told) {
            (self.log)(&format!("[Coop] {fault}"));
        }
        self.told = fault;
        for (at, data) in self.copy.writes.drain(..) {
            core.write(at, &data);
        }
        if is_closed {
            self.is_gone = self.avatars.is_gone(&self.copy);
            self.meeting.cleared.store(self.is_gone, Ordering::Relaxed);
            let is_free = self.is_gone || self.avatars.local().is_none();
            self.meeting.released.store(is_free, Ordering::Relaxed);
        }
    }

    fn local(&self) -> Option<&Pose> {
        self.avatars.local().filter(|_| !self.glance.in_battle())
    }

    fn sample(&self, cap: Option<u8>) {
        let local = self.local().map(|pose| Pose {
            cap,
            ..pose.clone()
        });
        self.meeting
            .in_field
            .store(local.is_some(), Ordering::Relaxed);
        held(&self.meeting.samples).observe(local.as_ref(), monotonic());
    }

    fn label(&mut self, screen: &mut Screen, name: &str, look: &Look, at: (f64, f64)) -> [i32; 4] {
        let plates = self.plates.as_mut();
        let placed = plates.and_then(|plates| plates.place(name, look, at, TOP, false));
        let Some(Placed {
            x,
            y,
            badge,
            sprite,
        }) = placed
        else {
            return [0; 4];
        };
        screen.draw(&sprite, x, y);
        [x, y, x + sprite.width as i32, y + badge]
    }

    fn name(&mut self, screen: &mut Screen, people: &[Person], cap: Option<u8>) {
        self.labels.clear();
        self.fights.clear();
        let Some(local) = self.local().cloned() else {
            return;
        };
        if !self.parley.is_shown() {
            return;
        }
        let is_quiet = !self.parley.is_talking();
        let (name, color) = held(&self.meeting.me).clone();
        let head = self.avatars.local_head(&self.copy.ram);
        if let Some(at) = head.filter(|_| is_quiet) {
            let look = Look {
                color: small_color(color.as_deref()),
                cap: cap.unwrap_or(0),
                facing: local.facing,
                ..Look::default()
            };
            self.label(screen, &name, &look, at);
        }
        for head in self.avatars.heads(&self.copy.ram) {
            let Some(person) = people.iter().find(|person| person.peer == head.peer) else {
                continue;
            };
            let is_fighting = head.pose.battle;
            let is_invited = !is_fighting && self.parley.is_invited(&head.peer);
            if is_fighting {
                self.fights.push((head.peer.clone(), head.at));
            }
            if !is_quiet && !is_invited {
                continue;
            }
            let now = monotonic();
            let look = Look {
                color: small_color(person.color.as_deref()),
                cap: head.pose.cap.unwrap_or(0),
                facing: head.pose.facing,
                trade: is_invited.then(|| trade_icon_frame(now)),
                battle: is_fighting.then(|| battle_icon_frame(now)),
                ..Look::default()
            };
            let area = self.label(screen, &person.nickname, &look, head.at);
            if head.near || is_invited || is_fighting {
                self.labels.push((head.peer, area));
            }
        }
    }
}

fn touched(
    labels: &[(String, [i32; 4])],
    fights: &[(String, (f64, f64))],
    (x, y): (i32, i32),
) -> Option<String> {
    let label = labels.iter().rev().find(|(_, [left, top, right, bottom])| {
        (*left..*right).contains(&x) && (*top..*bottom).contains(&y)
    });
    if let Some((peer, _)) = label {
        return Some(peer.clone());
    }
    let (x, y) = (f64::from(x), f64::from(y));
    let near = fights.iter().filter_map(|(peer, (across, down))| {
        let (dx, dy) = (x - across * TOP.0, y - down * TOP.1);
        let is_on = dx.abs() <= 11.0 && (-3.0..=30.0).contains(&dy) && y < TOP.1;
        is_on.then_some((dx * dx + (dy - 12.0) * (dy - 12.0), peer))
    });
    let nearest = near.min_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(b.1)));
    nearest.map(|(_, peer)| peer.clone())
}

impl Guest for Walker {
    fn keys(&mut self, _: &mut dyn Core, keys: u32) -> u32 {
        if self.deck.is_closed() {
            return keys;
        }
        let keys = self.parley.keys(keys);
        self.presses_a = keys & KEY_A != 0;
        keys
    }

    fn paint(&mut self, core: &mut dyn Core, _: Sight, screen: &mut Screen) {
        if self.is_gone {
            return;
        }
        if self.deck.is_closed() {
            self.parley.close();
            return self.walk(core);
        }
        self.deck.lens.film(screen);
        self.walk(core);
        let cap = self.parley.cap();
        self.sample(cap);
        let people = held(&self.meeting.people).clone();
        self.name(screen, &people, cap);
        let shown = people.iter().map(|person| Partner {
            peer: person.peer.clone(),
            nickname: person.nickname.clone(),
            battle: person.pose.as_ref().is_some_and(|pose| pose.battle),
            ..Partner::default()
        });
        let shown: Vec<_> = shown.collect();
        let peers = people
            .iter()
            .map(|person| (person.peer.clone(), person.pose.as_ref().map(told_pose)));
        let peers: Vec<_> = peers.collect();
        let local = self.local().map(told_pose);
        let may_lock = self.avatars.can_talk(&self.copy.ram);
        self.meeting.on_map.store(may_lock, Ordering::Relaxed);
        let around = Around {
            in_field: local.is_some(),
            in_battle: self.glance.in_battle(),
            may_lock,
            local: local.as_ref(),
            peers: &peers,
            presses_a: self.presses_a,
        };
        let (labels, fights) = (&self.labels, &self.fights);
        self.parley.paint(screen, &shown, around, |x, y| {
            touched(labels, fights, (x, y))
        });
    }
}

pub fn state(social: &SocialClient, session: &str, game: &str) -> Result<Dict> {
    let state = super::state(social, session)?;
    let rom = expected_rom(game).unwrap_or_default();
    if !state.get("game").equals_str(game) || !state.get("rom").equals_str(&rom) {
        return refuse("coop_incompatible_rom");
    }
    if state.get("closed").truthy() || !state.get("joined").truthy() {
        return refuse("coop_session_inactive");
    }
    Ok(state)
}

pub fn may_board(state: &Dict) -> Result<()> {
    let has_wins = state.get("live_wins").as_list().is_some();
    let is_known = state.get("automatic_transport").truthy() && has_wins;
    if !is_known || !state.has("members") || !state.has("links") {
        return refuse("coop_transport_unsupported");
    }
    Ok(())
}

struct Told<'a> {
    log: &'a Log,
    last: HashMap<&'static str, String>,
}

impl Told<'_> {
    fn is_over(&mut self, subject: &'static str, found: Result<()>) -> bool {
        let Err(error) = found else {
            self.last.remove(subject);
            return false;
        };
        let error = error.to_string();
        let is_over = subject != "soul" && ENDINGS.contains(&error.as_str());
        if self.last.get(subject) != Some(&error) {
            (self.log)(&format!("[Coop] {error}"));
            self.last.insert(subject, error);
        }
        is_over
    }
}

type News = (Result<Dict>, Result<()>);

fn herald(
    social: &Arc<SocialClient>,
    deck: &Arc<Deck>,
    game: &'static str,
    every: Duration,
) -> Receiver<News> {
    let (tell, news) = channel();
    let (social, deck) = (Arc::clone(social), Arc::downgrade(deck));
    let work = move || loop {
        let started = Instant::now();
        let Some(deck) = deck.upgrade().filter(|deck| !deck.is_closed()) else {
            return;
        };
        let state = state(&social, &deck.session, game);
        let pulse = match (deck.soul.get(), &state) {
            (Some(soul), Ok(state)) => {
                let done = soul.pulse(state);
                deck.note(&soul.take_notices());
                done.map(drop)
            }
            _ => Ok(()),
        };
        drop(deck);
        if tell.send((state, pulse)).is_err() {
            return;
        }
        std::thread::sleep(every.saturating_sub(started.elapsed()));
    };
    let _ = std::thread::Builder::new()
        .name("pklab-coop-story".into())
        .spawn(work);
    news
}

impl Party {
    fn route(&self) -> Option<String> {
        let routes = self.links.iter().filter_map(|(_, _, link)| link.route());
        let routes: Vec<_> = routes.collect::<BTreeSet<_>>().into_iter().collect();
        (!routes.is_empty()).then(|| routes.join("/"))
    }

    fn meet(&self, met: Vec<(String, Option<Pose>)>, meeting: &Meeting) -> bool {
        let is_met = met.iter().any(|(_, pose)| pose.is_some());
        let member = |peer: &str| self.members.get(peer).as_dict();
        let people = met.iter().filter_map(|(peer, pose)| {
            let (member, nickname) = self.named(peer)?;
            Some(Person {
                peer: peer.clone(),
                nickname: nickname.into(),
                color: member.get("nameColor").as_str().map(Into::into),
                pose: pose.clone(),
            })
        });
        *held(&meeting.people) = people.collect();
        let mine = member(&self.me);
        let text = |key: &str| mine.and_then(|mine| mine.get(key).as_str());
        let name = text("nickname").unwrap_or_default().to_string();
        *held(&meeting.me) = (name, text("nameColor").map(Into::into));
        let members = met.into_iter().filter_map(|(peer, pose)| {
            let data = member(&peer).filter(|data| data.get("joined").truthy())?;
            let seat = u8::try_from(data.get("seat").as_int()?).ok()?;
            Some(Member { peer, seat, pose })
        });
        *held(&meeting.news) = Some(members.collect());
        is_met
    }
}

pub fn rest(mut party: Party, deck: &Arc<Deck>, game: &'static str) -> Party {
    let news = herald(&party.social, deck, game, REST_NEWS_EVERY);
    while !deck.is_closed() {
        while let Ok((state, _)) = news.try_recv() {
            let done = state.and_then(|state| party.configure(&state));
            let error = done.err().map(|error| error.to_string());
            if error.is_some_and(|error| REST_ENDINGS.contains(&error.as_str())) {
                return party;
            }
        }
        party.poses(sequence_now(), None, false, None);
        std::thread::sleep(REST_PACKET);
    }
    party
}

pub(super) struct Crossing<'a> {
    pub deck: &'a Arc<Deck>,
    pub meeting: &'a Meeting,
    pub glance: &'a Glance,
    pub link: &'a Link,
    pub log: &'a Log,
}

impl Crossing<'_> {
    pub fn sail(&self, mut party: Party, game: &'static str) -> Party {
        let (deck, meeting) = (self.deck, self.meeting);
        let mut told = Told {
            log: self.log,
            last: HashMap::new(),
        };
        let news = herald(&party.social, deck, game, NEWS_EVERY);
        let (mut route, mut was_met) = (None, false);
        (self.log)("[Coop] Synchronisation des positions démarrée.");
        while !deck.is_closed() {
            let started = Instant::now();
            if self.link.is_stopped() {
                self.link.post(|scene| scene.board(None));
                return party;
            }
            while let Ok((state, pulse)) = news.try_recv() {
                let done = state.and_then(|state| party.configure(&state));
                if told.is_over("story", done) {
                    return party;
                }
                told.is_over("soul", pulse);
            }
            held(&deck.members).clone_from(&party.members);
            let in_battle = self.glance.in_battle();
            let in_field = meeting.in_field.load(Ordering::Relaxed);
            self.glance.with_state(|state| state.in_field = in_field);
            let pose = held(&meeting.samples).packet(monotonic(), in_battle);
            let spectator = deck.spectator.get();
            let watched = spectator.and_then(|spectator| spectator.watched_peer());
            let met = party.poses(sequence_now(), pose.as_ref(), in_battle, watched.as_deref());
            *held(&deck.players) = party.players(&met);
            *held(&deck.links) = party.shares();
            *held(&deck.battles) = party.battles();
            if let Some(spectator) = spectator {
                told.is_over("spectator", spectator.sync());
            }
            let is_met = party.meet(met, meeting);
            let now = party.route();
            if now != route {
                (self.log)(&match &now {
                    Some(route) => format!("[Coop] Liaison {route} établie."),
                    None => "[Coop] Liaison interrompue.".into(),
                });
                route = now;
            }
            if std::mem::replace(&mut was_met, is_met) != is_met {
                (self.log)(if is_met {
                    "[Coop] Partenaire sur la carte."
                } else {
                    "[Coop] Partenaire hors de la carte."
                });
            }
            let is_fast = !matches!(self.link.speed(), Speed::Times(1));
            let packet = if is_fast { FAST_PACKET } else { PACKET };
            std::thread::sleep(packet.saturating_sub(started.elapsed()));
        }
        party
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_click_finds_the_label_first_then_the_nearest_fighter() {
        let labels = [
            ("a".into(), [10, 10, 40, 20]),
            ("b".into(), [30, 10, 60, 20]),
        ];
        let fights = [("c".into(), (0.5, 0.5)), ("d".into(), (0.52, 0.5))];
        let at = |x, y| touched(&labels, &fights, (x, y));
        assert_eq!(at(12, 12).as_deref(), Some("a"));
        assert_eq!(at(35, 12).as_deref(), Some("b"));
        assert_eq!(at(35, 20), None);
        assert_eq!(at(128, 108).as_deref(), Some("c"));
        assert_eq!(at(133, 108).as_deref(), Some("d"));
        assert_eq!(at(128, 92), None);
        assert_eq!(at(128, 230), None);
    }

    #[test]
    fn an_unusable_session_is_refused_like_python() {
        let whole = Dict::new()
            .with("automatic_transport", true)
            .with("live_wins", Vec::<Wire>::new())
            .with("members", Dict::new())
            .with("links", Vec::<Wire>::new());
        assert!(may_board(&whole).is_ok());
        for (key, value) in [
            ("automatic_transport", Wire::from(false)),
            ("live_wins", Wire::Null),
        ] {
            let broken = may_board(&whole.clone().with(key, value));
            assert_eq!(
                broken.unwrap_err().to_string(),
                "coop_transport_unsupported"
            );
        }
    }
}
