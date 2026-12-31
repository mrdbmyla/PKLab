//! guest code that runs often gets compiled to host code while the game runs, thru Cranelift
//!
//! the interpreter stays the reference, the code leaves the core, the memory and the cycle count exactly as it would
//! and it runs whatever isn't compiled (yet)
//! a thread of its own compiles, so the game never waits for it
//!
//! the bus watches the pages code was made from, a write or a new mapping there drops that code

mod raw;
#[cfg(test)]
mod tests;
mod translate;

use std::collections::{BTreeSet, HashMap};
use std::sync::mpsc::{channel, Receiver, Sender, TryRecvError};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use cranelift_codegen::isa::{OwnedTargetIsa, TargetIsa};
use cranelift_codegen::settings::{self, Configurable};
use cranelift_frontend::FunctionBuilderContext;

use crate::{Bus, Cpu, Exit, PC};
use raw::{Executable, Helpers};
use translate::{Flow, Region, MODE_MASK};

/// a bus compiled code can run on
///
/// # Safety
///
/// both tables must have an entry per 4 KiB page of the 32 bit address space, null or a whole page only the cpu uses
/// while it runs, and stay where they are while code runs
pub unsafe trait JitBus: Bus + 'static {
    /// host ptr per page the cpu can read and write directly, in that order, null for the ones going thru the bus
    fn tables(&self) -> (*const *mut u8, *const *mut u8);
    /// can code be fetched from addr
    fn is_executable(&self, addr: u32) -> bool;
    /// has the page addr is in be watched for changes from now on, every write there has to come thru the bus
    fn watch_code(&mut self, addr: u32);
    /// did a watched page change since take_changed_code
    fn code_changed(&self) -> bool;
    /// the page numbers that changed
    fn take_changed_code(&mut self) -> Vec<u32>;
}

/// times a block's start gets reached b4 it's compiled
const HOT: usize = 24;
/// slots below this count, others name a region
const FIRST_REGION: usize = 1 << 16;
/// most instructions in a region, blocks in it and instructions in a block
const MOST_OPS: usize = 384;
const MOST_BLOCKS: usize = 64;
const LONGEST_BLOCK: usize = 48;
/// a page whose code changed this often within so many cycles (a second) is interpreted till it calms down
/// modules come and go at the same addrs for hours, that's no reason to give up on theirs
const MOST_CHANGES: u32 = 48;
const CHANGES_WITHIN: u64 = 268_111_856;
/// this many regions in a row w/o code and the JIT is no use on this host
const MOST_FAILED: u32 = 64;
/// regions put in memory together
const MOST_TOGETHER: usize = 32;
/// most host memory for code, past that the regions that ran longest ago go
const MOST_CODE: usize = 128 << 20;
/// what a host page holds, blocks of code take whole ones
const HOST_PAGE: usize = if cfg!(all(target_arch = "aarch64", target_vendor = "apple")) { 0x4000 } else { 0x1000 };
/// memory blocks may take for nothing b4 their code gets moved together, and most code moved at once
const MOST_WASTED: usize = 1 << 20;
const MOST_MOVED: usize = 1 << 20;

/// what the JIT did so far
#[derive(Debug, Clone, Default)]
pub struct Stats {
    /// regions compiled and dropped again
    pub compiled: u64,
    pub dropped: u64,
    pub failed: u64,
    /// time spent compiling, on its thread
    pub compiling: Duration,
    pub longest: Duration,
    /// guest instructions the regions cover
    pub ops: u64,
    /// cycles run by compiled code
    pub cycles: u64,
    /// times code got entered
    pub runs: u64,
}

struct Request {
    id: usize,
    region: Region,
    /// its Live's, gone once its page changed
    wanted: Weak<()>,
}

struct Compiled {
    id: usize,
    /// the memory it's in and where, or why it isn't
    code: Result<Code, String>,
    took: Duration,
}

/// a region compiled or being compiled
struct Live {
    entry: u32,
    thumb: bool,
    mode: Option<u32>,
    pages: Vec<u32>,
    /// no code came for it
    failed: bool,
    /// what tells the compiler it's still there
    _wanted: Arc<()>,
}

/// where a region's code is
struct Code {
    memory: Arc<Executable>,
    offset: usize,
    len: usize,
    /// what Stats::runs was when it last ran
    used: u64,
}

/// memory regions' code shares, gone once none has code there
struct Shared {
    ids: Vec<usize>,
    /// how much of it their code fills, and how much the host gave
    held: usize,
    taken: usize,
}

pub struct Jit {
    /// for each page of the address space, where its slots are plus one, ARM then Thumb
    index: [Vec<u32>; 2],
    slots: Vec<Box<[usize]>>,
    /// the regions ready to run by id past FIRST_REGION, what live has, for getting there fast
    ready: Vec<Option<Code>>,
    /// the memory their code is in, by its host addr
    shared: HashMap<usize, Shared>,
    /// what all of it adds up to, like in Shared
    held: usize,
    taken: usize,
    /// MOST_CODE, less in the tests
    most_code: usize,
    live: HashMap<usize, Live>,
    /// ids no region has anymore
    free: Vec<usize>,
    by_page: HashMap<u32, Vec<usize>>,
    /// how often a page's code changed and since which cycle that's counted
    changes: HashMap<u32, (u32, u64)>,
    /// regions made for another VFP mode than the one in the slot
    variants: HashMap<(u32, bool, u32), usize>,
    requests: Option<Sender<Request>>,
    results: Receiver<Compiled>,
    waiting: usize,
    /// regions in a row that got no code
    failing: u32,
    /// the compiler's thread is gone
    gone: bool,
    /// waits for each region to be compiled, for reproducible runs
    pub wait: bool,
    pub stats: Stats,
}

/// how Cranelift gets set up
const FLAGS: [(&str, &str); 5] = [
    ("opt_level", "speed"),
    ("is_pic", "false"),
    ("enable_verifier", if cfg!(any(test, debug_assertions)) { "true" } else { "false" }),
    ("enable_probestack", "true"),
    ("probestack_strategy", "inline"),
];

fn host() -> Result<OwnedTargetIsa, String> {
    let mut flags = settings::builder();
    for (name, value) in FLAGS {
        flags.set(name, value).map_err(|error| format!("{name}, {error}"))?;
    }
    let isa = cranelift_native::builder()?.finish(settings::Flags::new(flags)).map_err(|error| error.to_string())?;
    if isa.pointer_type() != cranelift_codegen::ir::types::I64 {
        return Err("the host's pointers are not 64-bit".into());
    }
    Ok(isa)
}

fn compiler(isa: &dyn TargetIsa, helpers: Helpers, requests: Receiver<Request>, results: Sender<Compiled>) {
    let mut context = cranelift_codegen::Context::new();
    let mut functions = FunctionBuilderContext::new();
    while let Ok(first) = requests.recv() {
        let mut together: Vec<u8> = Vec::new();
        let mut done = Vec::new();
        for Request { id, region, wanted } in std::iter::once(first).chain(requests.try_iter().take(MOST_TOGETHER - 1)) {
            // modules go while hundreds of their regions wait, whoever gets this knows it's not wanted
            if wanted.strong_count() == 0 {
                done.push((id, Err("its page changed".into()), Duration::ZERO));
                continue;
            }
            let at = Instant::now();
            // a region Cranelift can't take mustn't take the game down, the interpreter has it
            let code = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| translate::compile(&region, &helpers, isa, &mut context, &mut functions)))
                .unwrap_or_else(|_| {
                    context = cranelift_codegen::Context::new();
                    functions = FunctionBuilderContext::new();
                    Err("the compiler panicked".into())
                });
            let code = code.map(|code| {
                together.resize(together.len().next_multiple_of(32), 0xCC);
                let offset = together.len();
                together.extend_from_slice(&code);
                (offset, code.len())
            });
            done.push((id, code, at.elapsed()));
        }
        let memory = if together.is_empty() { Err("no code".into()) } else { Executable::new(&together).map(Arc::new).map_err(|error| error.to_string()) };
        for (id, code, took) in done {
            let code = code.and_then(|(offset, len)| memory.clone().map(|memory| Code { memory, offset, len, used: 0 }));
            if results.send(Compiled { id, code, took }).is_err() {
                return;
            }
        }
    }
}

impl Jit {
    /// a JIT for code running on B, which is the only kind of bus it may be given
    pub fn new<B: JitBus>() -> Result<Jit, String> {
        let isa = host()?;
        // a host that lets no memory made here run says so now
        Executable::new(&[0xC3]).map_err(|error| format!("no memory code can run from, {error}"))?;
        let (requests, received) = channel();
        let (sender, results) = channel();
        let helpers = Helpers::of::<B>();
        std::thread::Builder::new()
            .name("jit".into())
            .spawn(move || compiler(&*isa, helpers, received, sender))
            .map_err(|error| error.to_string())?;
        Ok(Jit {
            index: [vec![0; 1 << 20], vec![0; 1 << 20]],
            slots: Vec::new(),
            ready: Vec::new(),
            shared: HashMap::new(),
            held: 0,
            taken: 0,
            most_code: MOST_CODE,
            live: HashMap::new(),
            free: Vec::new(),
            by_page: HashMap::new(),
            changes: HashMap::new(),
            variants: HashMap::new(),
            requests: Some(requests),
            results,
            waiting: 0,
            failing: 0,
            gone: false,
            wait: false,
            stats: Stats::default(),
        })
    }

    /// forgets all code, for when all of memory changed
    pub fn clear(&mut self) {
        for index in &mut self.index {
            index.fill(0);
        }
        self.slots.clear();
        self.stats.dropped += self.live.len() as u64;
        for (id, live) in std::mem::take(&mut self.live) {
            // one still being compiled is given back when it comes
            if self.release(id) || live.failed {
                self.free.push(id);
            }
        }
        self.by_page.clear();
        self.changes.clear();
        self.variants.clear();
    }

    fn slot(&mut self, pc: u32, thumb: bool) -> &mut usize {
        let page = &mut self.index[thumb as usize][(pc >> 12) as usize];
        if *page == 0 {
            self.slots.push(vec![0; if thumb { 2048 } else { 1024 }].into_boxed_slice());
            *page = self.slots.len() as u32;
        }
        let at = (pc & 0xFFF) >> if thumb { 1 } else { 2 };
        &mut self.slots[*page as usize - 1][at as usize]
    }

    /// runs from the core's pc till its cycles reach limit, or smth ends the run
    /// comes back early where there's no code to fetch
    pub fn run<B: JitBus>(&mut self, cpu: &mut Cpu, bus: &mut B, limit: u64) -> Option<Exit> {
        if self.waiting != 0 {
            self.receive(false);
        }
        while cpu.cycles < limit {
            if let Some(exit) = self.run_region(cpu, bus, limit) {
                match exit {
                    Some(exit) => return Some(exit),
                    None => continue,
                }
            }
            // the interpreter goes on till code could start
            if !bus.is_executable(cpu.regs[PC]) {
                return None;
            }
            loop {
                let next = cpu.regs[PC].wrapping_add(if cpu.cpsr.thumb { 2 } else { 4 });
                if let Some(exit) = cpu.step(bus) {
                    return Some(exit);
                }
                if cpu.cycles >= limit {
                    return None;
                }
                if cpu.regs[PC] != next || next & 0xFFF == 0 {
                    break;
                }
            }
        }
        None
    }

    /// takes what got compiled since
    pub fn poll(&mut self) {
        if self.waiting != 0 {
            self.receive(false);
        }
    }

    /// runs the region at the core's pc once, none when there's none that can run now
    pub fn run_region<B: JitBus>(&mut self, cpu: &mut Cpu, bus: &mut B, limit: u64) -> Option<Option<Exit>> {
        if bus.code_changed() {
            let pages = bus.take_changed_code();
            self.drop_pages(&pages, cpu.cycles);
        }
        let (pc, thumb) = (cpu.regs[PC], cpu.cpsr.thumb);
        let slot = self.slot(pc, thumb);
        let mut id = *slot;
        if id < FIRST_REGION {
            *slot += 1;
            if id < HOT {
                return None;
            }
            self.request(pc, thumb, cpu.vfp.fpscr, bus, false, cpu.cycles);
            id = *self.slot(pc, thumb);
        }
        let started = cpu.cycles;
        let mut variant = false;
        loop {
            let code = self.ready.get_mut(id.wrapping_sub(FIRST_REGION))?.as_mut()?;
            code.used = self.stats.runs;
            // safe bc the offset is what the compiler gave for that code, and new only takes this kind of bus
            let (why, exit) = unsafe { code.memory.run(code.offset, cpu, bus, limit) };
            if why != raw::MODE {
                self.stats.runs += 1;
                self.stats.cycles += cpu.cycles - started;
                return (cpu.cycles != started).then_some(exit);
            }
            let mode = cpu.vfp.fpscr & MODE_MASK;
            if variant {
                return None;
            }
            variant = true;
            id = match self.variants.get(&(pc, thumb, mode)) {
                Some(&id) => id,
                None => {
                    self.request(pc, thumb, mode, bus, true, cpu.cycles);
                    *self.variants.get(&(pc, thumb, mode))?
                }
            };
        }
    }

    fn request<B: JitBus>(&mut self, pc: u32, thumb: bool, fpscr: u32, bus: &mut B, variant: bool, now: u64) {
        let id = match self.discover(pc, thumb, fpscr & MODE_MASK, bus, now) {
            Some(region) => {
                let id = self.free.pop().unwrap_or_else(|| {
                    self.ready.push(None);
                    self.ready.len() - 1 + FIRST_REGION
                });
                let size = if thumb { 2 } else { 4 };
                let pages: BTreeSet<u32> = region.blocks.iter().flat_map(|(&at, ops)| [at >> 12, (at + (ops.len() as u32 - 1) * size) >> 12]).collect();
                for &page in &pages {
                    bus.watch_code(page << 12);
                    self.by_page.entry(page).or_default().push(id);
                }
                self.stats.ops += region.blocks.values().map(|ops| ops.len() as u64).sum::<u64>();
                let live = Arc::new(());
                let wanted = Arc::downgrade(&live);
                self.live.insert(id, Live { entry: pc, thumb, mode: region.mode.filter(|_| variant), pages: pages.into_iter().collect(), failed: false, _wanted: live });
                let sent = self.requests.as_ref().is_some_and(|requests| requests.send(Request { id, region, wanted }).is_ok());
                self.waiting += sent as usize;
                self.gone |= !sent;
                id
            }
            // its page is busy changing, it's tried again when it got as hot as this time
            None => {
                if !variant {
                    *self.slot(pc, thumb) = 0;
                }
                return;
            }
        };
        if variant {
            self.variants.insert((pc, thumb, fpscr & MODE_MASK), id);
        } else {
            *self.slot(pc, thumb) = id;
        }
        if self.wait && self.waiting != 0 {
            self.receive(true);
        }
    }

    /// does a region start there
    fn starts(&self, addr: u32, thumb: bool) -> bool {
        let page = self.index[thumb as usize][(addr >> 12) as usize] as usize;
        page != 0 && self.slots[page - 1][((addr & 0xFFF) >> if thumb { 1 } else { 2 }) as usize] >= FIRST_REGION
    }

    /// the code reachable from pc by branches known now, up to a size and to where other regions start
    /// w/o that each way into a func took most of it along again, tens of times over
    fn discover<B: JitBus>(&self, pc: u32, thumb: bool, mode: u32, bus: &mut B, now: u64) -> Option<Region> {
        let size = if thumb { 2 } else { 4 };
        let fits = |addr: u32, bus: &mut B| bus.is_executable(addr) && self.changes.get(&(addr >> 12)).is_none_or(|&(changes, since)| changes < MOST_CHANGES || now.wrapping_sub(since) > CHANGES_WITHIN);
        let mut region = Region { entry: pc, thumb, ..Region::default() };
        // instructions w/ what they do next, then cut into blocks at the leaders
        let mut ops = std::collections::BTreeMap::new();
        let mut leaders = BTreeSet::from([pc]);
        let mut to_do = std::collections::VecDeque::from([pc]);
        while let Some(start) = to_do.pop_front() {
            let mut addr = start;
            while ops.len() < MOST_OPS && !ops.contains_key(&addr) && (addr == pc || !self.starts(addr, thumb)) && fits(addr, bus) {
                let op = if thumb { bus.fetch16(addr) as u32 } else { bus.fetch32(addr) };
                let flow = translate::flow(op, addr, thumb);
                ops.insert(addr, (op, flow));
                if translate::uses_mode(op, thumb) {
                    region.mode = Some(mode);
                }
                let next = addr.wrapping_add(size);
                let mut lead = |target: u32| {
                    if leaders.len() < MOST_BLOCKS && target.abs_diff(pc) < 0x4000 && leaders.insert(target) {
                        to_do.push_back(target);
                    }
                };
                match flow {
                    Flow::Next => {}
                    Flow::Jump(target) => lead(target),
                    Flow::Branch(target) => {
                        lead(next);
                        lead(target);
                    }
                    Flow::Stop => {}
                }
                if flow != Flow::Next || next == 0 {
                    break;
                }
                addr = next;
            }
        }
        let mut cut = Vec::new();
        for &leader in &leaders {
            let mut addr = leader;
            let mut block = Vec::new();
            let mut start = leader;
            while let Some(&(op, flow)) = ops.get(&addr) {
                block.push(op);
                addr = addr.wrapping_add(size);
                if flow != Flow::Next || leaders.contains(&addr) {
                    break;
                }
                if block.len() == LONGEST_BLOCK {
                    cut.push((start, std::mem::take(&mut block)));
                    start = addr;
                }
            }
            if !block.is_empty() {
                cut.push((start, block));
            }
        }
        region.blocks = cut.into_iter().collect();
        region.blocks.contains_key(&pc).then_some(region)
    }

    fn receive(&mut self, all: bool) {
        let compiled = self.stats.compiled;
        while self.waiting != 0 {
            let compiled = if all { self.results.recv().map_err(|_| TryRecvError::Disconnected) } else { self.results.try_recv() };
            let Compiled { id, code, took } = match compiled {
                Ok(compiled) => compiled,
                Err(error) => {
                    self.gone |= error == TryRecvError::Disconnected;
                    break;
                }
            };
            self.waiting -= 1;
            self.stats.compiling += took;
            self.stats.longest = self.stats.longest.max(took);
            // gone when its page changed meanwhile
            let Some(live) = self.live.get_mut(&id) else {
                self.free.push(id);
                continue;
            };
            match code {
                Ok(code) => {
                    raw::fetch_again();
                    self.hold(id, Code { used: self.stats.runs, ..code });
                    self.stats.compiled += 1;
                    self.failing = 0;
                }
                // it stays interpreted till its page changes
                Err(why) => {
                    log::warn!("no code for 0x{:08X}, {why}", live.entry);
                    live.failed = true;
                    self.stats.failed += 1;
                    self.failing += 1;
                }
            }
        }
        // none of the code runs now, whoever got here has the JIT to itself
        if self.stats.compiled != compiled {
            self.make_room();
            self.move_together();
        }
    }

    /// has a region run the code given
    fn hold(&mut self, id: usize, code: Code) {
        let shared = self.shared.entry(code.memory.address()).or_insert_with(|| {
            let taken = code.memory.len().next_multiple_of(HOST_PAGE);
            self.taken += taken;
            Shared { ids: Vec::new(), held: 0, taken }
        });
        shared.ids.push(id);
        shared.held += code.len;
        self.held += code.len;
        self.ready[id - FIRST_REGION] = Some(code);
    }

    /// takes a region's code away, and the memory it was in w/ the last one there, false when it had none
    fn release(&mut self, id: usize) -> bool {
        let Some(code) = self.ready[id - FIRST_REGION].take() else { return false };
        let at = code.memory.address();
        let shared = self.shared.get_mut(&at).expect("code is in memory that's counted");
        shared.ids.retain(|&other| other != id);
        shared.held -= code.len;
        self.held -= code.len;
        if shared.ids.is_empty() {
            self.taken -= shared.taken;
            self.shared.remove(&at);
        }
        true
    }

    /// drops the regions that ran longest ago once there's too much code, an eighth of it so that's seldom
    fn make_room(&mut self) {
        if self.held <= self.most_code {
            return;
        }
        let mut by_use: Vec<(u64, usize)> = self.ready.iter().enumerate().filter_map(|(index, code)| Some((code.as_ref()?.used, index + FIRST_REGION))).collect();
        by_use.sort_unstable();
        for (_, id) in by_use {
            if self.held <= self.most_code / 8 * 7 {
                break;
            }
            self.forget(id);
        }
    }

    /// moves the code of the emptiest blocks to one of its own once they take a third more than there's code
    /// a block stays whole for as long as one region has code there, and one alone rarely fills its last page
    fn move_together(&mut self) {
        if self.taken - self.held <= self.held / 3 + MOST_WASTED {
            return;
        }
        let mut emptiest: Vec<(usize, usize)> = self.shared.iter().filter(|(_, shared)| shared.held < shared.taken / 4 * 3).map(|(&at, shared)| (shared.held * 256 / shared.taken, at)).collect();
        emptiest.sort_unstable();
        let (mut code, mut moved, mut given_back) = (Vec::new(), Vec::new(), 0);
        for (_, at) in emptiest {
            let shared = &self.shared[&at];
            if !code.is_empty() && code.len() + shared.held > MOST_MOVED {
                break;
            }
            given_back += shared.taken;
            for &id in &shared.ids {
                let from = self.ready[id - FIRST_REGION].as_ref().expect("it has code there");
                code.resize(code.len().next_multiple_of(32), 0xCC);
                moved.push((id, code.len(), from.len, from.used));
                code.extend_from_slice(from.memory.code(from.offset, from.len));
            }
        }
        if code.len().next_multiple_of(HOST_PAGE) >= given_back {
            return;
        }
        // the code is where it was if there's no memory for it
        let Ok(memory) = Executable::new(&code).map(Arc::new) else { return };
        raw::fetch_again();
        for (id, offset, len, used) in moved {
            self.release(id);
            self.hold(id, Code { memory: memory.clone(), offset, len, used });
        }
    }

    /// as if its compiler had gone, to try what comes after
    pub fn break_down(&mut self) {
        self.gone = true;
    }

    /// why it should be given up for the interpreter, when it should
    pub fn broken(&self) -> Option<&'static str> {
        if self.gone {
            return Some("its compiler is gone");
        }
        (self.failing >= MOST_FAILED).then_some("nothing compiles")
    }

    /// host memory the code takes now
    pub fn code_bytes(&self) -> usize {
        self.taken
    }

    fn drop_pages(&mut self, pages: &[u32], now: u64) {
        for page in pages {
            let (changes, since) = self.changes.entry(*page).or_insert((0, now));
            if now.wrapping_sub(*since) > CHANGES_WITHIN {
                (*changes, *since) = (0, now);
            }
            *changes += 1;
            for id in self.by_page.remove(page).unwrap_or_default() {
                self.forget(id);
            }
        }
    }

    /// drops a region, its code is compiled again once it got hot again
    fn forget(&mut self, id: usize) {
        let Some(live) = self.live.remove(&id) else { return };
        // one still being compiled is given back when it comes
        if self.release(id) || live.failed {
            self.free.push(id);
        }
        self.stats.dropped += 1;
        match live.mode {
            Some(mode) => {
                self.variants.remove(&(live.entry, live.thumb, mode));
            }
            None => *self.slot(live.entry, live.thumb) = 0,
        }
        for page in &live.pages {
            if let Some(ids) = self.by_page.get_mut(page) {
                ids.retain(|&other| other != id);
            }
        }
    }
}
