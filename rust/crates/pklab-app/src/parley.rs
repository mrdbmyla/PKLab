use crate::app::held;
use crate::crew::{message, Deck};
use crate::stage::Stage;
use pklab_coop::canvas::overlay;
use pklab_coop::ctr::mail::{self, Postman};
use pklab_coop::dialogue::{Answer, Request};
use pklab_coop::dialogue_draw::{DialogueView, Fonts};
use pklab_coop::partner::{Partner, Screen};
use pklab_coop::plate::{small_name, trade_icon_frame, NAME_COLOR};
use pklab_coop::runtime::{self, Input, Keys, Press, Runtime, Zone};
use pklab_coop::talk::Pose;
use pklab_coop::text::Font;
use pklab_coop::toast::{notice, Bubbles, Toasts};
use pklab_live::ctr::camera::View;
use pklab_live::ctr::{Game, Memory, Reader, Span};
use pklab_net::client::SocialClient;
use pklab_play::live::Glance;
use pklab_play::{Core, Guest, Sight};
use pklab_wire::clock::monotonic;
use std::collections::{BTreeSet, VecDeque};
#[cfg(windows)]
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};

const LETTERS: usize = 256;
const NAME_LIFT: f32 = 145.0;
const UPPER: usize = 192;
const NOTICE_AT: f64 = 0.14;
const CHAT_LASTS: f64 = 4.0;
const SOUL_LASTS: f64 = 9.0;
const KEYBOARD: [(u16, Keys); 12] = [
    (0x41, runtime::A),
    (0x58, runtime::A),
    (0x0D, runtime::A),
    (0x42, runtime::B),
    (0x5A, runtime::B),
    (0x1B, runtime::B),
    (0x26, runtime::UP),
    (0x28, runtime::DOWN),
    (0x25, runtime::LEFT),
    (0x27, runtime::RIGHT),
    (0x21, runtime::PAGE_UP),
    (0x22, runtime::PAGE_DOWN),
];
const PAD: [(u32, Keys); 8] = [
    (1, runtime::A),
    (1 << 1, runtime::B),
    (1 << 4, runtime::RIGHT),
    (1 << 5, runtime::LEFT),
    (1 << 6, runtime::UP),
    (1 << 7, runtime::DOWN),
    (1 << 8, runtime::PAGE_DOWN),
    (1 << 9, runtime::PAGE_UP),
];

pub type Ask = Box<dyn Fn(&Request) -> Answer + Send>;

#[derive(Default)]
struct Heard {
    codes: BTreeSet<u16>,
    typed: Vec<char>,
    is_text: bool,
    click: Option<(i32, i32)>,
}

#[derive(Default)]
pub struct Ear {
    heard: Mutex<Heard>,
    open: AtomicBool,
    writing: AtomicBool,
}

impl Ear {
    pub fn key(&self, code: u16, down: bool) {
        let mut heard = held(&self.heard);
        if down {
            heard.is_text = self.writing.load(Ordering::Relaxed);
            heard.codes.insert(code);
        } else {
            heard.codes.remove(&code);
        }
    }

    pub fn letter(&self, letter: char) {
        let mut heard = held(&self.heard);
        if heard.is_text && heard.typed.len() < LETTERS {
            heard.typed.push(letter);
        }
    }

    pub fn click(&self, at: (i32, i32)) {
        held(&self.heard).click = Some(at);
    }

    pub fn leave(&self) {
        held(&self.heard).codes.clear();
    }

    pub fn is_open(&self) -> bool {
        self.open.load(Ordering::Relaxed)
    }

    fn take(&self) -> Heard {
        let mut heard = held(&self.heard);
        Heard {
            codes: heard.codes.clone(),
            typed: std::mem::take(&mut heard.typed),
            is_text: heard.is_text,
            click: heard.click.take(),
        }
    }
}

struct Tools {
    view: DialogueView<Font>,
    label: Font,
    chats: Toasts<Font>,
    souls: Toasts<Font>,
}

#[cfg(windows)]
fn font_file(name: &str) -> Option<Vec<u8>> {
    let folder = std::env::var_os("WINDIR").unwrap_or_else(|| "C:\\Windows".into());
    std::fs::read(Path::new(&folder).join("Fonts").join(name)).ok()
}

#[cfg(not(windows))]
const LETTERING: &[u8] = include_bytes!("../../../../data/fonts/HankenGrotesk-Variable.ttf");
#[cfg(not(windows))]
const SYMBOLS: &[u8] = include_bytes!("../fonts/DejaVuSans.ttf");

pub(crate) fn name_font() -> Option<Font> {
    #[cfg(windows)]
    return Font::new(&[&font_file("tahoma.ttf")?], 11);
    #[cfg(not(windows))]
    Font::new(&[LETTERING, SYMBOLS], 11)
}

fn tools() -> Option<Tools> {
    #[cfg(windows)]
    let (plain, bold, symbols) = (
        font_file("tahoma.ttf")?,
        font_file("tahomabd.ttf")?,
        font_file("seguisym.ttf"),
    );
    #[cfg(windows)]
    let regular: Vec<&[u8]> = [Some(plain.as_slice()), symbols.as_deref()]
        .into_iter()
        .flatten()
        .collect();
    #[cfg(not(windows))]
    let regular = [LETTERING, SYMBOLS];
    #[cfg(windows)]
    let bold = bold.as_slice();
    #[cfg(not(windows))]
    let bold = LETTERING;
    Some(Tools {
        view: DialogueView::new(Fonts::new(&regular, &[bold])?),
        label: Font::new(&regular, 11)?,
        chats: Toasts::new(Font::new(&regular, 11)?, CHAT_LASTS),
        souls: Toasts::new(Font::new(&regular, 11)?, SOUL_LASTS),
    })
}

fn pressed<T: Copy>(table: &[(T, Keys)], is_down: impl Fn(T) -> bool) -> Keys {
    let down = table.iter().filter(|(code, _)| is_down(*code));
    down.fold(0, |keys, (_, key)| keys | key)
}

#[derive(Clone, Copy, Default)]
pub struct Around<'a> {
    pub in_field: bool,
    pub in_battle: bool,
    pub may_lock: bool,
    pub local: Option<&'a Pose>,
    pub peers: &'a [(String, Option<Pose>)],
    pub presses_a: bool,
}

impl Around<'_> {
    pub fn at(in_field: bool, in_battle: bool) -> Self {
        Self {
            in_field,
            in_battle,
            may_lock: in_field && !in_battle,
            ..Self::default()
        }
    }
}

pub struct Parley {
    anywhere: bool,
    runtime: Runtime,
    stage: Arc<Stage>,
    social: Arc<SocialClient>,
    deck: Arc<Deck>,
    tools: Option<Tools>,
    ready: Receiver<Tools>,
    errands: Sender<Request>,
    answers: Receiver<(u64, Answer)>,
    waiting: Option<(String, Bubbles)>,
    waiting_zone: Option<Zone>,
    bubbles: Vec<Zone>,
    was_open: bool,
    before: u32,
}

impl Parley {
    pub fn new(
        stage: &Arc<Stage>,
        social: &Arc<SocialClient>,
        deck: &Arc<Deck>,
        ask: Ask,
        anywhere: bool,
    ) -> Self {
        let (give_tools, ready) = channel();
        let (errands, asked) = channel::<Request>();
        let (give_answer, answers) = channel();
        let work = move || {
            if let Some(tools) = tools() {
                let _ = give_tools.send(tools);
            }
            for request in asked {
                if give_answer.send((request.id, ask(&request))).is_err() {
                    return;
                }
            }
        };
        let _ = std::thread::Builder::new()
            .name("pklab-dialogue".into())
            .spawn(work);
        stage.ear.take();
        Self {
            anywhere,
            runtime: Runtime::new(anywhere),
            stage: Arc::clone(stage),
            social: Arc::clone(social),
            deck: Arc::clone(deck),
            tools: None,
            ready,
            errands,
            answers,
            waiting: None,
            waiting_zone: None,
            bubbles: vec![],
            was_open: false,
            before: 0,
        }
    }

    fn set_open(&self, open: bool, writing: bool) {
        self.stage.ear.open.store(open, Ordering::Relaxed);
        self.stage.ear.writing.store(writing, Ordering::Relaxed);
    }

    pub fn keys(&mut self, keys: u32) -> u32 {
        if self.stage.ear.is_open() {
            self.before = keys;
            return 0;
        }
        self.before &= keys;
        keys & !self.before
    }

    pub fn talk(&mut self, peer: &str) -> bool {
        let can_show = self.tools.is_some() && self.stage.layout().shown();
        if can_show && self.runtime.menu.active().is_none() {
            self.runtime.click(peer);
        }
        can_show
    }

    pub fn is_shown(&self) -> bool {
        self.stage.layout().shown()
    }

    pub fn is_talking(&self) -> bool {
        self.runtime.menu.active().is_some()
    }

    pub fn is_invited(&self, peer: &str) -> bool {
        self.runtime.menu.invitation(peer).is_some()
    }

    pub fn cap(&self) -> Option<u8> {
        let cap = self.social.seen().coop_cap;
        u8::try_from(cap).ok().filter(|cap| *cap != 0)
    }

    pub fn mark(&self, partners: &mut [Partner]) {
        for partner in partners.iter_mut().filter(|partner| !partner.battle) {
            if self.is_invited(&partner.peer) {
                partner.invited = Some(trade_icon_frame(monotonic()));
            }
        }
    }

    pub fn close(&mut self) {
        self.bubbles.clear();
        if self.was_open {
            self.runtime.menu.close();
            self.was_open = false;
            self.set_open(false, false);
        }
    }

    pub fn paint(
        &mut self,
        screen: &mut Screen,
        partners: &[Partner],
        around: Around,
        peer_at: impl Fn(i32, i32) -> Option<String>,
    ) {
        if self.tools.is_none() {
            self.tools = self.ready.try_recv().ok();
        }
        while let Ok((id, answer)) = self.answers.try_recv() {
            self.runtime.answer(id, answer);
        }
        let heard = self.stage.ear.take();
        let layout = self.stage.layout();
        let bubble = heard.click.and_then(|(x, y)| {
            let bubble = self.bubbles.iter().find(|zone| zone.holds(x, y))?;
            Some(bubble.press.clone())
        });
        let click = heard.click.filter(|_| bubble.is_none());
        if let Some(press) = bubble {
            self.runtime.press(press);
        }
        if let Some((x, y)) = click.filter(|_| !self.was_open) {
            let zone = self.waiting_zone.as_ref();
            match zone.filter(|zone| zone.holds(x, y)) {
                Some(zone) => self.runtime.press(zone.press.clone()),
                None => {
                    if let Some(peer) = peer_at(x, y) {
                        let mut fighters = partners.iter().filter(|partner| partner.battle);
                        if fighters.any(|partner| partner.peer == peer) {
                            self.deck.watch(&peer);
                        } else {
                            self.talk(&peer);
                        }
                    }
                }
            }
        }
        let friends = partners.iter().filter(|partner| !partner.peer.is_empty());
        let friends = friends.map(|partner| {
            let name = Some(partner.nickname.as_str()).filter(|name| !name.is_empty());
            (partner.peer.clone(), name.unwrap_or("?").to_string())
        });
        let friends: Vec<_> = friends.collect();
        let (inbox_at, unread) = self.social.seen().chat_inbox.clone();
        let count = |(peer, _): &(String, String)| Some((peer.clone(), unread.get(peer).as_int()?));
        let unread: Vec<_> = friends.iter().filter_map(count).collect();
        let pad = self.stage.controls.held_pad();
        let input = Input {
            now: monotonic(),
            visible: layout.shown() && self.tools.is_some(),
            focused: !layout.blocked(),
            in_battle: around.in_battle || !self.anywhere && !around.in_field,
            may_lock: around.may_lock,
            game_a: around.presses_a,
            local: around.local,
            peers: around.peers,
            may_chat: true,
            keyboard: pressed(&KEYBOARD, |code| heard.codes.contains(&code)),
            pad: pressed(&PAD, |button| pad & button != 0),
            click: click.filter(|_| self.was_open),
            typed: &heard.typed,
            friends: &friends,
            inbox_at,
            unread: &unread,
        };
        let output = self.runtime.step(&input);
        let (is_open, writing, waiting) = (output.locked, output.writing, output.notice);
        if let Some(peer) = &output.watch {
            self.deck.watch(peer);
        }
        let content = output.screen.filter(|_| is_open);
        let zones = match (content, &mut self.tools) {
            (Some(content), Some(tools)) => tools.view.show(screen, content).to_vec(),
            _ => vec![],
        };
        self.runtime.zones = zones;
        self.was_open = is_open;
        self.set_open(is_open, writing);
        self.announce(screen, waiting);
        self.bubble(screen, layout.shown(), around.in_battle);
        while let Some(request) = self.runtime.take_request() {
            let _ = self.errands.send(request);
        }
    }

    fn bubble(&mut self, screen: &mut Screen, is_shown: bool, in_battle: bool) {
        self.bubbles.clear();
        let Some(tools) = &mut self.tools else {
            return;
        };
        let now = monotonic();
        let spectator = self.deck.spectator.get();
        let spectator = spectator.filter(|_| is_shown && in_battle);
        let mut chats = spectator.map(|spectator| {
            let notices = spectator.take_notices();
            notices.iter().map(message).collect::<VecDeque<_>>()
        });
        tools.chats.feed(now, chats.as_mut());
        let has_group = spectator.is_some_and(|spectator| spectator.room_chat_available());
        if has_group || tools.chats.latest().next().is_some() {
            self.bubbles = tools.chats.show(screen, true, has_group).to_vec();
        }
        let mut souls = (is_shown && !in_battle).then(|| self.deck.take_notes());
        tools.souls.feed(now, souls.as_mut());
        if tools.souls.latest().next().is_some() {
            tools.souls.show(screen, false, false);
        }
    }

    fn announce(&mut self, screen: &mut Screen, waiting: Option<(String, String)>) {
        self.waiting_zone = None;
        let (Some((peer, label)), Some(tools)) = (waiting, &self.tools) else {
            self.waiting = None;
            return;
        };
        let known = self.waiting.take().filter(|(shown, _)| *shown == label);
        let width = screen.width as i32;
        let (_, found) = self.waiting.insert(known.unwrap_or_else(|| {
            let drawn = notice(&label, width, &tools.label);
            (label, drawn)
        }));
        let top = (screen.height.min(UPPER) as f64 * NOTICE_AT) as i32;
        overlay(screen, &found.sprite, found.x, top);
        let (wide, tall) = (found.sprite.width as i32, found.sprite.height as i32);
        self.waiting_zone = Some(Zone {
            area: [found.x, top, found.x + wide, top + tall],
            press: Press::Message(peer),
        });
    }
}

pub struct Herald {
    stage: Arc<Stage>,
    deck: Arc<Deck>,
    glance: Glance,
    souls: Option<Toasts<Font>>,
    names: Option<Font>,
    postman: Postman,
    reader: Reader,
}

struct Port<'a>(&'a mut dyn Core);

impl Memory for Port<'_> {
    fn read(&mut self, spans: &[Span]) -> Vec<Option<Vec<u8>>> {
        let read = |&(at, size): &Span| {
            self.0.is_mapped(at, size).then(|| {
                let mut out = vec![0; size];
                self.0.read(at, &mut out);
                out
            })
        };
        spans.iter().map(read).collect()
    }

    fn write(&mut self, at: u32, raw: &[u8]) -> bool {
        let is_mapped = self.0.is_mapped(at, raw.len());
        if is_mapped {
            self.0.write(at, raw);
        }
        is_mapped
    }
}

impl Herald {
    fn labels(&self, core: &mut dyn Core, screen: &mut Screen) {
        let Some(font) = self.names.as_ref() else {
            return;
        };
        if screen.width != 400 || screen.height < 240 || screen.pixels.len() < 400 * 240 {
            return;
        }
        let Some(game) = core.title().and_then(Game::of_title) else {
            return;
        };
        let Some(view) = View::read(&mut Port(core), game.key) else {
            return;
        };
        let Some(pixels) = screen.pixels.get_mut(..400 * 240) else {
            return;
        };
        let mut upper = Screen {
            width: 400,
            height: 240,
            pixels,
        };
        for (id, spot) in self.postman.shown() {
            let Some(name) = self.deck.ctr_name(id) else {
                continue;
            };
            let Some((x, y)) = label_anchor(&view, spot.point, (upper.width, upper.height)) else {
                continue;
            };
            let name: String = name.chars().take(24).collect();
            let label = small_name(&name, NAME_COLOR, font);
            if label.width > upper.width
                || x < 0.0
                || x >= upper.width as f32
                || y < 0.0
                || y >= 240.0
            {
                continue;
            }
            overlay(
                &mut upper,
                &label,
                (x - label.width as f32 * 0.5).round() as i32,
                (y - label.height as f32 - 2.0).round() as i32,
            );
        }
    }

    fn post(&mut self, core: &mut dyn Core) -> bool {
        let game = core.title().and_then(Game::of_title);
        let Some(at) = game.and_then(|game| mail::address(game.key)) else {
            return false;
        };
        let title = core.title();
        let mut port = Port(core);
        if self.reader.watch(title, monotonic()).is_some() {
            self.deck.set_stand(self.reader.spot(&mut port));
        }
        let friends = self.deck.mail();
        if !self.postman.deliver(&mut port, at, &friends) {
            self.deck.tell_unseen();
            return false;
        }
        true
    }

    pub fn new(stage: &Arc<Stage>, deck: &Arc<Deck>, glance: &Glance) -> Self {
        let names = name_font();
        let souls = name_font().map(|font| Toasts::new(font, SOUL_LASTS));
        Self {
            stage: Arc::clone(stage),
            deck: Arc::clone(deck),
            glance: glance.clone(),
            names,
            souls,
            postman: Postman::default(),
            reader: Reader::default(),
        }
    }
}

fn label_anchor(view: &View, point: [f32; 3], dimensions: (usize, usize)) -> Option<(f32, f32)> {
    let raised = [point[0], point[1] + NAME_LIFT, point[2]];
    let (raised_x, y) = view.project(raised, dimensions)?;
    let x = view
        .project(point, dimensions)
        .map_or(raised_x, |avatar| avatar.0);
    Some((x, y))
}

impl Guest for Herald {
    fn keys(&mut self, _: &mut dyn Core, keys: u32) -> u32 {
        keys
    }

    fn paint(&mut self, core: &mut dyn Core, _: Sight, screen: &mut Screen) {
        if self.post(core) {
            self.labels(core, screen);
        }
        let Some(souls) = self.souls.as_mut().filter(|_| !self.deck.is_closed()) else {
            return;
        };
        let is_shown = self.stage.layout().shown() && !self.glance.in_battle();
        let mut notes = is_shown.then(|| self.deck.take_notes());
        souls.feed(monotonic(), notes.as_mut());
        if souls.latest().next().is_some() {
            souls.show(screen, false, false);
        }
    }
}

impl Drop for Parley {
    fn drop(&mut self) {
        self.set_open(false, false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pklab_net::client::Transport;
    use pklab_wire::value::Dict;

    #[test]
    fn coop_fonts_cover_localized_dialogue_and_chat() {
        let tools = tools().expect("dialogue, chat and Soul Link fonts");
        assert!(tools.label.covers("Échange d’œufs… ¿Qué tal? ¡Sí! × ₽"));
        #[cfg(not(windows))]
        assert!(tools.label.covers("▏✦♂♀♥"));
    }

    #[test]
    fn name_anchor_stays_over_the_avatar_when_the_camera_is_rolled() {
        let half = std::f32::consts::FRAC_1_SQRT_2;
        let view = View {
            position: [0.0; 3],
            rotation: [0.0, 0.0, half, half],
            near: 1.0,
            far: 1000.0,
            fov: 1.0,
            aspect: 400.0 / 240.0,
        };
        let point = [0.0, 0.0, -100.0];
        let expected_x = view.project(point, (400, 240)).unwrap().0;
        let expected_y = view
            .project([point[0], point[1] + NAME_LIFT, point[2]], (400, 240))
            .unwrap()
            .1;

        let (x, y) = label_anchor(&view, point, (400, 240)).unwrap();

        assert!((x - expected_x).abs() < 0.01);
        assert!((y - expected_y).abs() < 0.01);
    }

    struct Offline;

    impl Transport for Offline {
        fn post(&self, _: &str, _: &str, _: &str) -> std::io::Result<Vec<u8>> {
            Err(std::io::ErrorKind::NotConnected.into())
        }
    }

    struct Scene {
        stage: Arc<Stage>,
        deck: Arc<Deck>,
        parley: Parley,
        partners: Vec<Partner>,
    }

    impl Scene {
        fn new() -> Self {
            let folder = tempfile::tempdir().unwrap();
            let profile = folder.path().join("profil.json");
            let social = SocialClient::with(folder.path(), profile, Box::new(Offline));
            let (stage, deck) = (Arc::default(), Arc::new(Deck::new("s", false)));
            let ask = Box::new(|_: &Request| Err("unavailable".to_string()));
            let parley = Parley::new(&stage, &Arc::new(social), &deck, ask, true);
            let partner = Partner {
                peer: "p".into(),
                nickname: "Bob".into(),
                here: true,
                battle: true,
                ..Partner::default()
            };
            let mut scene = Self {
                stage,
                deck,
                parley,
                partners: vec![partner],
            };
            let start = std::time::Instant::now();
            while scene.parley.tools.is_none() {
                assert!(start.elapsed() < std::time::Duration::from_secs(10));
                scene.is_drawn(false);
            }
            scene
        }

        fn is_drawn(&mut self, in_battle: bool) -> bool {
            let mut pixels = vec![0; 240 * 160];
            let mut screen = Screen {
                width: 240,
                height: 160,
                pixels: &mut pixels,
            };
            let state = Around::at(true, in_battle);
            let peer_at = |x, _| (x < 50).then(|| "p".to_string());
            self.parley
                .paint(&mut screen, &self.partners, state, peer_at);
            pixels.iter().any(|pixel| *pixel != 0)
        }
    }

    #[test]
    fn a_soul_link_notice_waits_for_the_end_of_the_battle() {
        let mut scene = Scene::new();
        assert!(!scene.is_drawn(false));
        let note = Dict::new()
            .with("peer", "soul:z3")
            .with("nickname", "Soul Link")
            .with("body", "Bob a perdu Pikachu");
        scene.deck.note(&vec![note; 20]);
        assert!(!scene.is_drawn(true));
        assert!(scene.is_drawn(false));
        assert!(scene.is_drawn(false));
        assert!(!scene.is_drawn(true));
        assert!(!scene.is_drawn(false));
    }

    #[test]
    fn a_click_on_a_fighter_asks_to_watch_and_on_a_walker_to_talk() {
        let mut scene = Scene::new();
        scene.stage.ear.click((10, 10));
        scene.is_drawn(false);
        let call = scene.deck.take_call();
        assert!(call.get("peer").equals_str("p") && call.get("watch").equals_str("s"));
        assert!(!scene.stage.ear.is_open() && scene.deck.take_call().is_empty());
        for partner in &mut scene.partners {
            partner.battle = false;
        }
        scene.stage.ear.click((10, 10));
        scene.is_drawn(false);
        assert!(scene.stage.ear.is_open() && scene.deck.take_call().is_empty());
    }
}

#[cfg(test)]
mod ear_tests {
    use super::{Ear, Ordering};

    #[test]
    fn the_key_which_opens_the_message_is_not_written_in_it() {
        let ear = Ear::default();
        ear.key(0x58, true);
        ear.writing.store(true, Ordering::Relaxed);
        ear.letter('x');
        ear.key(0x58, false);
        ear.key(0x41, true);
        ear.letter('a');
        let heard = ear.take();
        assert_eq!(heard.typed, ['a']);
        assert!(heard.codes.contains(&0x41));
        assert!(ear.take().typed.is_empty());
    }
}
