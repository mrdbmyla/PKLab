use super::field::{Active, Mem};
use super::hook::{Fault, Hook, Scene};
use pklab_live::nds::MainRam;
use pklab_net::trade::LiveStory;
use pklab_net::trade_files::Word;
use pklab_save::file::random_word;
use pklab_save::{gen5, Family};
use pklab_wire::error::{refuse, Error, Result};
use std::sync::mpsc::{channel, sync_channel, Receiver, RecvTimeoutError, Sender, SyncSender};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

const FIELD: &str = "coop_trade_live_field";
const CHANGED: &str = "coop_trade_changed";
const SAVE_SIZE: usize = 0x80000;
const BAG: u32 = 0x18400;
const EVENTS: u32 = 0x1FF00;

type Guards = Vec<(u32, u32)>;
type Claim = Arc<Mutex<Option<Vec<Word>>>>;

pub struct View {
    pub scene: Scene,
    pub base: u32,
    guards: Guards,
}

impl View {
    pub fn records(&self, writes: impl IntoIterator<Item = [u32; 3]>) -> Vec<[u32; 3]> {
        let guards = self.guards.iter().map(|(at, value)| [*at, *value, *value]);
        guards.chain(writes).collect()
    }
}

fn view(mem: Mem, system_at: u32, active: &Active) -> Option<View> {
    let field = active.field;
    let (system, game) = (mem.past(field, 4)?, mem.past(field, 8)?);
    let still = mem.u32(system_at)? == system
        && mem.past(system, 0x1C)? == game
        && mem.past(system, 0x18)? == 0;
    let saving = mem.past(game, 0x1C0)?;
    let event = mem.past(game, 0x1AC)?;
    let base = event.wrapping_sub(EVENTS);
    let control = mem.u32(game)?;
    let sound = still
        && saving & 0xFF == 0
        && mem.past(control, 0xCC)? == base
        && mem.past(game, 0x190)? == base.wrapping_add(BAG)
        && mem.past(field, 0xD4)? == 3;
    sound.then(|| View {
        scene: active.scene(),
        base,
        guards: vec![
            (field + 8, game),
            (field + 0xD4, 3),
            (system + 0x18, 0),
            (game + 0x1C0, saving),
            (game + 0x1AC, event),
            (control + 0xCC, base),
        ],
    })
}

pub fn story_view(mem: Mem, hook: &Hook, active: Option<&Active>) -> Option<View> {
    view(mem, hook.field.system?, active?)
}

fn trade_view(mem: Mem, hook: &Hook, active: Option<&Active>) -> Option<View> {
    let mut view = story_view(mem, hook, active)?;
    let game = mem.past(view.scene.0, 8)?;
    let party = mem.past(game, 0x194)?;
    view.guards.push((game + 0x194, party));
    (party == view.base.wrapping_add(gen5::PARTY_BLOCK.0 as u32)).then_some(view)
}

pub struct Apply {
    words: Claim,
    reply: SyncSender<Result<()>>,
}

enum Message {
    Snapshot(SyncSender<Result<Vec<u8>>>),
    Apply(Apply),
}

pub type Order = Apply;

impl Apply {
    pub fn close(self, answer: std::result::Result<u32, Fault>) {
        self.reply(match answer {
            Ok(1) => Ok(()),
            Ok(_) => refuse(CHANGED),
            Err(fault) => Err(Error::Storage(fault.into())),
        });
    }

    fn reply(self, answer: Result<()>) {
        let _ = self.reply.send(answer);
    }
}

pub struct Orders {
    waiting: Receiver<Message>,
    held: Option<Apply>,
}

pub struct Story {
    orders: Mutex<Sender<Message>>,
    token: String,
    patience: Duration,
}

pub fn story(patience: Duration) -> (Story, Orders) {
    let (orders, waiting) = channel();
    let story = Story {
        orders: Mutex::new(orders),
        token: format!("{:016x}{:016x}", random_word(), random_word()),
        patience,
    };
    let held = None;
    (story, Orders { waiting, held })
}

fn claim(words: &Claim) -> Option<Vec<Word>> {
    words.lock().unwrap_or_else(PoisonError::into_inner).take()
}

impl Story {
    fn send(&self, message: Message) -> Result<()> {
        let orders = self.orders.lock().unwrap_or_else(PoisonError::into_inner);
        orders.send(message).or_else(|_| refuse(FIELD))
    }
}

impl LiveStory for Story {
    fn token(&self) -> String {
        self.token.clone()
    }

    fn snapshot(&self) -> Result<Vec<u8>> {
        let (reply, answer) = sync_channel(1);
        self.send(Message::Snapshot(reply))?;
        let answer = answer.recv_timeout(self.patience);
        answer.unwrap_or_else(|_| refuse(FIELD))
    }

    fn apply(&self, words: &[Word]) -> Result<()> {
        let (reply, answer) = sync_channel(1);
        let words = Arc::new(Mutex::new(Some(words.to_vec())));
        let order = Apply {
            words: words.clone(),
            reply,
        };
        self.send(Message::Apply(order))?;
        match answer.recv_timeout(self.patience) {
            Ok(answer) => answer,
            Err(RecvTimeoutError::Timeout) if claim(&words).is_none() => {
                answer.recv().unwrap_or_else(|_| refuse(FIELD))
            }
            Err(_) => refuse(FIELD),
        }
    }
}

fn copy(mem: Mem, view: Option<View>) -> Result<Vec<u8>> {
    let len = gen5::backup_at(Family::B2w2);
    let raw = view.and_then(|view| mem.bytes(view.base, len));
    let Some(raw) = raw else {
        return refuse(FIELD);
    };
    let mut raw = raw.to_vec();
    raw.resize(SAVE_SIZE, 0);
    Ok(raw)
}

enum Plan {
    Refused(&'static str),
    Done,
    Write(Scene, Vec<[u32; 3]>),
}

fn plan(mem: Mem, view: Option<View>, words: &[Word]) -> Plan {
    let Some(view) = view else {
        return Plan::Refused(FIELD);
    };
    let writes: Option<Vec<[u32; 3]>> = words
        .iter()
        .map(|(offset, old, new)| {
            let at = view.base.checked_add(u32::try_from(*offset).ok()?)?;
            Some([at, *old, *new])
        })
        .collect();
    match writes {
        None => Plan::Refused(CHANGED),
        Some(writes) if writes.iter().all(|[at, _, new]| mem.u32(*at) == Some(*new)) => Plan::Done,
        Some(writes) => Plan::Write(view.scene, view.records(writes)),
    }
}

impl Orders {
    fn take(&mut self, mem: Mem, hook: &Hook, active: Option<&Active>) -> Option<Apply> {
        if self.held.is_some() {
            return self.held.take();
        }
        loop {
            match self.waiting.try_recv().ok()? {
                Message::Apply(order) => return Some(order),
                Message::Snapshot(reply) => {
                    let _ = reply.send(copy(mem, trade_view(mem, hook, active)));
                }
            }
        }
    }

    pub fn next(
        &mut self,
        ram: &mut dyn MainRam,
        hook: &mut Hook,
        active: Option<&Active>,
    ) -> Option<Order> {
        loop {
            let order = self.take(Mem(ram.bytes()), hook, active)?;
            let Some(words) = claim(&order.words) else {
                continue;
            };
            let mem = Mem(ram.bytes());
            let (scene, records) = match plan(mem, trade_view(mem, hook, active), &words) {
                Plan::Refused(reason) => {
                    order.reply(refuse(reason));
                    continue;
                }
                Plan::Done => {
                    order.reply(Ok(()));
                    continue;
                }
                Plan::Write(scene, records) => (scene, records),
            };
            match hook.store(ram, scene, &records) {
                Ok(true) => return Some(order),
                Ok(false) => {
                    let mut held = order.words.lock().unwrap_or_else(PoisonError::into_inner);
                    *held = Some(words);
                    drop(held);
                    self.held = Some(order);
                    return None;
                }
                Err(fault) => order.close(Err(fault)),
            }
        }
    }
}
