use super::field::{Active, Field, Mem};
use super::hook::{word, Call, Fault, Hook, Move, Scene, ACTOR_SCRATCH, REQUEST};
use super::story::{story_view, Order, Orders};
use pklab_live::nds::MainRam;
use pklab_net::pose::{PartnerPosition, Pose};
use std::collections::BTreeMap;

const PARTNER: u16 = 0xFD;
const SEATS: u8 = 4;
const SLOT: usize = 0x100;
const TEMPLATE: usize = 36;
const TEMPLATE_HEAD: [u8; 4] = [0xFF, 0x00, 0xE7, 0x00];
const REFRESH: f64 = 0.25;
const CLEANUP: f64 = 0.3;
const LIMIT: i32 = 0x2000 << 16;
const TALK_HEIGHT: i64 = 32768;
const TALK_REACH: i64 = 131_072;
const UNIT: f64 = 4096.0;
const BAD_ADDRESS: Fault = "Invalid DS address";

#[derive(Debug, Clone, PartialEq)]
pub struct Member {
    pub peer: String,
    pub seat: u8,
    pub pose: Option<Pose>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Head {
    pub peer: String,
    pub at: (f64, f64),
    pub pose: Pose,
    pub near: bool,
}

#[derive(Default)]
struct Avatar {
    track: PartnerPosition,
    known: bool,
    cap: Option<u8>,
    peer: Option<String>,
    actor: Option<u32>,
    scene: Option<Scene>,
    queued: Option<Move>,
    last: Option<Pose>,
    refresh: f64,
    shown: Option<Pose>,
}

struct Birth {
    seat: u8,
    first: u32,
    count: u32,
    to: Move,
}

enum Task {
    Spawn(Birth),
    Remove(u8),
    Clean,
    Store(Order),
}

struct Slots<'a> {
    manager: u32,
    first: u32,
    count: u32,
    entries: &'a [u8],
}

pub struct Party {
    hook: Hook,
    avatars: BTreeMap<u8, Avatar>,
    task: Option<Task>,
    order: usize,
    next_cleanup: f64,
    orders: Orders,
    local: Option<Active>,
}

fn half(raw: &[u8], at: usize) -> u16 {
    let bytes = raw.get(at..at + 2).and_then(|raw| raw.try_into().ok());
    bytes.map_or(0, u16::from_le_bytes)
}

fn long(raw: &[u8], at: usize) -> u32 {
    u32::from(half(raw, at)) | u32::from(half(raw, at + 2)) << 16
}

fn put(raw: &mut [u8], at: usize, data: &[u8]) {
    if let Some(cells) = raw.get_mut(at..at + data.len()) {
        cells.copy_from_slice(data);
    }
}

fn partner_id(seat: u8) -> u16 {
    PARTNER.wrapping_sub(seat.into())
}

fn slots<'a>(mem: Mem<'a>, active: &Active) -> Result<Slots<'a>, Fault> {
    let manager = mem.past(active.actor, 0x88).ok_or(BAD_ADDRESS)?;
    if manager != mem.past(active.field, 0x40).ok_or(BAD_ADDRESS)? {
        return Err("The White 2 actor manager changed");
    }
    let count = u32::from(mem.u16(manager.wrapping_add(4)).ok_or(BAD_ADDRESS)?);
    let first = mem.past(manager, 0x1C).ok_or(BAD_ADDRESS)?;
    let end = u64::from(first) + SLOT as u64 * u64::from(count);
    if !(1..=64).contains(&count) || active.actor < first || u64::from(active.actor) >= end {
        return Err("Invalid White 2 actor slots");
    }
    let entries = mem.bytes(first, SLOT * count as usize);
    Ok(Slots {
        manager,
        first,
        count,
        entries: entries.ok_or(BAD_ADDRESS)?,
    })
}

fn template(mem: Mem, hook: &Hook) -> Result<[u8; TEMPLATE], Fault> {
    let found = mem.bytes(hook.field.rom.actor_template as u32, TEMPLATE);
    let found: Option<[u8; TEMPLATE]> = found.and_then(|raw| raw.try_into().ok());
    found
        .filter(|raw| raw.starts_with(&TEMPLATE_HEAD))
        .ok_or("The White 2 actor template changed")
}

fn is_ours(entry: &[u8], at: u32, manager: u32, local: u32, template: &[u8]) -> bool {
    at != local
        && half(entry, 0xC) == half(template, 2)
        && long(entry, 0x88) == manager
        && Mem::holds(long(entry, 0x84))
}

fn is_active(entry: &[u8]) -> bool {
    entry.first().is_some_and(|flags| flags & 1 != 0)
}

fn owned(mem: Mem, actor: u32, id: u16) -> Result<bool, Fault> {
    let flags = mem.u32(actor).ok_or(BAD_ADDRESS)?;
    Ok(flags & 1 != 0 && mem.u16(actor.wrapping_add(8)) == Some(id))
}

fn target(pose: &Pose) -> Result<Move, Fault> {
    let gait = pose.gait.unwrap_or(0);
    if gait > 2 {
        return Err("Invalid BW2 partner animation");
    }
    let inside = (0..LIMIT).contains(&pose.x)
        && (0..LIMIT).contains(&pose.z)
        && (-LIMIT..LIMIT).contains(&pose.height)
        && pose.facing <= 3;
    if !inside {
        return Err("Invalid White 2 partner position");
    }
    Ok(Move {
        x: pose.x,
        height: pose.height,
        z: pose.z,
        facing: pose.facing,
        gait,
    })
}

impl<'a> Call<'a> {
    fn on_actor(scene: Scene, function: usize, actor: u32, payload: &'a [u8]) -> Self {
        Self {
            scene,
            function: function as u32,
            actor,
            payload,
            direction: 0,
            scratch: ACTOR_SCRATCH,
        }
    }
}

impl Avatar {
    fn receive(&mut self, member: Option<Member>, now: f64) {
        let (peer, mut pose) = match member {
            Some(member) => (Some(member.peer), member.pose),
            None => (None, None),
        };
        self.peer = peer;
        if let (Some(pose), Some(cap)) = (pose.as_mut().filter(|pose| pose.battle), self.cap) {
            pose.cap = Some(cap);
        }
        self.known = pose.is_some();
        self.cap = pose.as_ref().and_then(|pose| pose.cap);
        self.track.receive(pose.as_ref(), now);
    }

    fn update(
        &mut self,
        seat: u8,
        hook: &mut Hook,
        ram: &mut dyn MainRam,
        active: &Active,
        pose: Option<&Pose>,
    ) -> Result<(bool, Option<Task>), Fault> {
        let scene = active.scene();
        if self.scene != Some(scene) {
            (self.scene, self.actor, self.queued) = (Some(scene), None, None);
            if !hook.clear(ram)? {
                return Ok((false, None));
            }
        }
        let mine = match self.actor {
            Some(actor) => owned(Mem(ram.bytes()), actor, partner_id(seat))?,
            None => false,
        };
        let actor = self.actor.filter(|_| mine);
        let Some(pose) = pose.filter(|pose| pose.zone as u32 == scene.1) else {
            if let Some(actor) = actor {
                let call = Call::on_actor(scene, hook.field.rom.remove, actor, &[]);
                let sent = hook.call(ram, &call)?;
                return Ok((false, sent.then_some(Task::Remove(seat))));
            }
            hook.clear(ram)?;
            (self.queued, self.actor) = (None, None);
            return Ok((true, None));
        };
        let to = target(pose)?;
        let actor = match actor {
            Some(actor) => Some(actor),
            None => self.adopt(seat, hook, ram, active)?,
        };
        if let Some(actor) = actor {
            let sent = hook.queue_move(ram, scene, actor, to, &mut self.queued)?;
            return Ok((sent, None));
        }
        Ok((false, spawn(seat, hook, ram, active, to)?))
    }

    fn adopt(
        &mut self,
        seat: u8,
        hook: &Hook,
        ram: &dyn MainRam,
        active: &Active,
    ) -> Result<Option<u32>, Fault> {
        let mem = Mem(ram.bytes());
        let slots = slots(mem, active)?;
        let descriptor = template(mem, hook)?;
        let entries = (slots.first..)
            .step_by(SLOT)
            .zip(slots.entries.chunks(SLOT));
        let used: Vec<(u32, &[u8])> = entries.filter(|(_, entry)| is_active(entry)).collect();
        let mut ours = used
            .iter()
            .filter(|(_, entry)| half(entry, 8) == partner_id(seat));
        match (ours.next(), ours.next()) {
            (None, _) if used.len() as u32 == slots.count => {
                Err("The White 2 actor manager is full")
            }
            (None, _) => Ok(None),
            (_, Some(_)) => Err("The White 2 partner slot is ambiguous"),
            (Some((at, entry)), None) => {
                if !is_ours(entry, *at, slots.manager, active.actor, &descriptor) {
                    return Err("The White 2 partner slot is already occupied");
                }
                (self.actor, self.queued) = (Some(*at), None);
                Ok(self.actor)
            }
        }
    }

    fn born(
        &mut self,
        hook: &mut Hook,
        ram: &mut dyn MainRam,
        actor: u32,
        birth: &Birth,
    ) -> Result<bool, Fault> {
        let fits = actor.checked_sub(birth.first).is_some_and(|offset| {
            offset < SLOT as u32 * birth.count && offset.is_multiple_of(SLOT as u32)
        });
        if !fits {
            return Err("The White 2 actor could not be created");
        }
        if !owned(Mem(ram.bytes()), actor, partner_id(birth.seat))? {
            return Err("The White 2 partner actor was not initialized");
        }
        (self.actor, self.queued) = (Some(actor), None);
        match self.scene.filter(|_| hook.is_free()) {
            Some(scene) => hook.queue_move(ram, scene, actor, birth.to, &mut self.queued),
            None => Ok(false),
        }
    }
}

fn spawn(
    seat: u8,
    hook: &mut Hook,
    ram: &mut dyn MainRam,
    active: &Active,
    to: Move,
) -> Result<Option<Task>, Fault> {
    let mem = Mem(ram.bytes());
    let slots = slots(mem, active)?;
    let mut descriptor = template(mem, hook)?;
    let tile = |value: i32| (value >> 16) as u16;
    let halves = [partner_id(seat), to.facing.into(), tile(to.x), tile(to.z)];
    for (at, value) in [0, 0xC, 0x1C, 0x1E].into_iter().zip(halves) {
        put(&mut descriptor, at, &value.to_le_bytes());
    }
    put(&mut descriptor, 0x20, &to.height.to_le_bytes());
    let birth = Birth {
        seat,
        first: slots.first,
        count: slots.count,
        to,
    };
    let spawn = hook.field.rom.spawn;
    let call = Call::on_actor(active.scene(), spawn, slots.manager, &descriptor);
    Ok(hook.call(ram, &call)?.then_some(Task::Spawn(birth)))
}

impl Party {
    pub fn new(field: Field, fixed: bool, orders: Orders) -> Self {
        Self {
            hook: Hook::new(field, fixed),
            avatars: BTreeMap::new(),
            task: None,
            order: 0,
            next_cleanup: 0.0,
            orders,
            local: None,
        }
    }

    pub fn local(&self) -> Option<&Pose> {
        self.local.as_ref().map(|active| &active.pose)
    }

    pub fn can_talk(&self, ram: &[u8]) -> bool {
        story_view(Mem(ram), &self.hook, self.local.as_ref()).is_some()
    }

    pub fn receive(&mut self, members: Vec<Member>, now: f64) {
        let mut members: BTreeMap<u8, Member> = members
            .into_iter()
            .filter(|member| member.seat < SEATS)
            .map(|member| (member.seat, member))
            .collect();
        for (seat, member) in &members {
            if member.pose.is_some() {
                self.avatars.entry(*seat).or_default();
            }
        }
        for (seat, avatar) in &mut self.avatars {
            avatar.receive(members.remove(seat), now);
        }
    }

    pub fn frame(&mut self, ram: &mut dyn MainRam, now: f64) -> Result<(), Fault> {
        self.local = self.hook.field.read(ram.bytes(), now);
        let finished = match self.hook.step(ram) {
            Some(answer) => match self.task.take() {
                Some(task) => self.finish(ram, task, answer),
                None => answer.map(|_| ()),
            },
            None => Ok(()),
        };
        finished.and(self.start(ram, now))
    }

    fn start(&mut self, ram: &mut dyn MainRam, now: f64) -> Result<(), Fault> {
        if self.task.is_some() || !self.hook.is_free() || self.hook.is_busy(ram) {
            return Ok(());
        }
        if let Some(order) = self.orders.next(ram, &mut self.hook, self.local.as_ref()) {
            self.task = Some(Task::Store(order));
        }
        if self.task.is_some() || !self.hook.is_free() {
            return Ok(());
        }
        if now >= self.next_cleanup {
            let sent = self.clean(ram)?;
            self.task = sent.then_some(Task::Clean);
            if !sent && !self.hook.is_free() {
                return Ok(());
            }
            self.next_cleanup = now + CLEANUP;
        }
        self.show(ram, now)
    }

    fn finish(
        &mut self,
        ram: &mut dyn MainRam,
        task: Task,
        answer: Result<u32, Fault>,
    ) -> Result<(), Fault> {
        match task {
            Task::Store(order) => order.close(answer),
            Task::Clean => {
                answer?;
            }
            Task::Remove(seat) => {
                answer?;
                if let Some(avatar) = self.avatars.get_mut(&seat) {
                    (avatar.actor, avatar.queued) = (None, None);
                }
            }
            Task::Spawn(birth) => {
                let actor = answer?;
                if let Some(avatar) = self.avatars.get_mut(&birth.seat) {
                    avatar.born(&mut self.hook, ram, actor, &birth)?;
                }
            }
        }
        Ok(())
    }

    fn clean(&mut self, ram: &mut dyn MainRam) -> Result<bool, Fault> {
        let Some(active) = &self.local else {
            return Ok(false);
        };
        let mem = Mem(ram.bytes());
        let slots = slots(mem, active)?;
        let template = template(mem, &self.hook)?;
        let entries = (slots.first..)
            .step_by(SLOT)
            .zip(slots.entries.chunks(SLOT));
        let mut seen = Vec::new();
        let extra = entries
            .filter(|(at, entry)| {
                is_active(entry) && is_ours(entry, *at, slots.manager, active.actor, &template)
            })
            .find(|(_, entry)| {
                let id = half(entry, 8);
                let seat = PARTNER.checked_sub(id).filter(|seat| *seat < SEATS.into());
                let Some(seat) = seat else {
                    return false;
                };
                let known = self.avatars.get(&(seat as u8));
                if known.is_some_and(|avatar| avatar.known) && !seen.contains(&id) {
                    seen.push(id);
                    return false;
                }
                true
            });
        let Some((extra, _)) = extra else {
            return Ok(false);
        };
        let call = Call::on_actor(active.scene(), self.hook.field.rom.remove, extra, &[]);
        self.hook.call(ram, &call)
    }

    fn show(&mut self, ram: &mut dyn MainRam, now: f64) -> Result<(), Fault> {
        let start = self.order % self.avatars.len().max(1);
        let (early, late): (Vec<_>, Vec<_>) = (0..)
            .zip(&mut self.avatars)
            .partition(|(at, _)| *at < start);
        let mut result = Ok(());
        for (_, (seat, avatar)) in late.into_iter().chain(early) {
            let pose = avatar.track.at(now);
            avatar.shown.clone_from(&pose);
            let Some(active) = &self.local else {
                continue;
            };
            let needed = match &pose {
                None => avatar.actor.is_some(),
                Some(_) => now >= avatar.refresh || pose != avatar.last,
            };
            if !needed || self.task.is_some() || !self.hook.is_free() || self.hook.is_busy(ram) {
                continue;
            }
            match avatar.update(*seat, &mut self.hook, ram, active, pose.as_ref()) {
                Ok((done, task)) => {
                    self.task = task;
                    if done {
                        (avatar.last, avatar.refresh) = (pose, now + REFRESH);
                    }
                }
                Err(fault) => result = result.and(Err(fault)),
            }
        }
        if self.task.is_some() || self.hook.is_free() {
            self.order = self.order.wrapping_add(1);
        }
        result
    }

    pub fn heads(&self, ram: &[u8]) -> Vec<Head> {
        let Some(local) = &self.local else {
            return Vec::new();
        };
        let heads = self.avatars.values().filter_map(|avatar| {
            let (pose, peer) = (avatar.shown.as_ref()?, avatar.peer.as_ref()?);
            let actor = avatar.actor.filter(|_| pose.zone == local.pose.zone)?;
            let gap = |a: i32, b: i32| (i64::from(a) - i64::from(b)).abs();
            let reach = gap(local.pose.x, pose.x) + gap(local.pose.z, pose.z);
            Some(Head {
                peer: peer.clone(),
                at: project(Mem(ram), local.field, actor, pose.battle)?,
                pose: pose.clone(),
                near: gap(local.pose.height, pose.height) <= TALK_HEIGHT && reach <= TALK_REACH,
            })
        });
        heads.collect()
    }

    pub fn local_head(&self, ram: &[u8]) -> Option<(f64, f64)> {
        let local = self.local.as_ref()?;
        project(Mem(ram), local.field, local.actor, false)
    }

    pub fn leave(&mut self, now: f64) {
        for avatar in self.avatars.values_mut() {
            avatar.receive(None, now);
        }
    }

    pub fn is_gone(&self, ram: &dyn MainRam) -> bool {
        let quiet = !matches!(word(ram, REQUEST), Ok(1 | 4));
        let empty = self.avatars.values().all(|avatar| avatar.actor.is_none());
        empty && self.task.is_none() && self.hook.is_free() && quiet
    }
}

type Vector = [f64; 3];

fn dot(a: Vector, b: Vector) -> f64 {
    let products = a.iter().zip(b).map(|(a, b)| a * b);
    products.fold(0.0, |sum, part| sum + part)
}

fn cross([ax, ay, az]: Vector, [bx, by, bz]: Vector) -> Vector {
    [ay * bz - az * by, az * bx - ax * bz, ax * by - ay * bx]
}

fn less([ax, ay, az]: Vector, [bx, by, bz]: Vector) -> Vector {
    [ax - bx, ay - by, az - bz]
}

fn unit(vector: Vector) -> Option<Vector> {
    let length = dot(vector, vector).sqrt();
    (length > 0.0).then(|| vector.map(|value| value / length))
}

pub fn project(mem: Mem, field: u32, actor: u32, battle: bool) -> Option<(f64, f64)> {
    let camera = mem.past(mem.past(field, 0x10)?, 0xC)?;
    mem.bytes(camera, 68)?;
    let value = |k: u32| mem.i32(camera + 4 * k);
    let (mode, sine, cosine, aspect) = (value(0)?, value(1)?, value(2)?, value(3)?);
    let (near, far) = (value(5)?, value(6)?);
    let sound = mode == 0
        && (1..4096).contains(&sine)
        && (1..=4096).contains(&cosine)
        && (2048..=8192).contains(&aspect)
        && 0 < near
        && near < far;
    if !sound {
        return None;
    }
    let triple = |k: u32| Some([value(k)?, value(k + 1)?, value(k + 2)?].map(f64::from));
    let (eye, up, center) = (triple(8)?, triple(11)?, triple(14)?);
    let place = |k: u32| mem.i32(actor.checked_add(0x44 + 4 * k)?).map(f64::from);
    let forward = unit(less(center, eye))?;
    let right = unit(cross(forward, up))?;
    let vertical = cross(right, forward);
    let lift = if battle { 0.0 } else { 28.0 * UNIT };
    let relative = less([place(0)?, place(1)? + lift, place(2)?], eye);
    let depth = dot(relative, forward);
    if !(f64::from(near) < depth && depth < f64::from(far)) {
        return None;
    }
    let scale = f64::from(cosine) / (f64::from(sine) * depth);
    let across = (1.0 + dot(relative, right) * scale * UNIT / f64::from(aspect)) / 2.0;
    let top = if battle { 26.0 * UNIT } else { 0.0 };
    let down = (1.0 - (dot(relative, vertical) + top) * scale) / 2.0;
    let inside = |value: f64| 0.0 < value && value < 1.0;
    (inside(across) && inside(down)).then_some((across, down))
}
