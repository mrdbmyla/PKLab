//! compiled code against the interpreter, on instructions drawn at random

use super::*;
use crate::Snapshot;

const PAGE: usize = 0x1000;
const SIZE: u32 = 0x4_0000;
const CODE: u32 = 0x1_0000;
const DATA: u32 = 0x2_0000;

/// flat memory from 0, its tables give the pages out except some, which go thru the bus
struct Flat {
    memory: Vec<u8>,
    read: Vec<*mut u8>,
    write: Vec<*mut u8>,
    watched: BTreeSet<u32>,
    changed: Vec<u32>,
    /// reading here panics
    broken: Option<u32>,
}

impl Flat {
    fn new() -> Box<Flat> {
        let mut memory = vec![0u8; SIZE as usize];
        let mut read = vec![std::ptr::null_mut(); 1 << 20];
        for (page, chunk) in memory.chunks_mut(PAGE).enumerate() {
            read[page] = chunk.as_mut_ptr();
        }
        let write = read.clone();
        let mut flat = Box::new(Flat { memory, read, write, watched: BTreeSet::new(), changed: Vec::new(), broken: None });
        // these two go the slow way
        flat.read[(DATA >> 12) as usize + 2] = std::ptr::null_mut();
        flat.write[(DATA >> 12) as usize + 3] = std::ptr::null_mut();
        flat
    }

    fn put(&mut self, addr: u32, ops: &[u32]) {
        for (index, op) in ops.iter().enumerate() {
            self.write32(addr + index as u32 * 4, *op);
        }
    }

    fn get(&self, addr: u32, len: usize) -> [u8; 4] {
        std::array::from_fn(|i| if i < len { self.memory.get(addr.wrapping_add(i as u32) as usize).copied().unwrap_or(0) } else { 0 })
    }

    fn set(&mut self, addr: u32, bytes: &[u8]) {
        for (i, byte) in bytes.iter().enumerate() {
            let addr = addr.wrapping_add(i as u32);
            if let Some(at) = self.memory.get_mut(addr as usize) {
                *at = *byte;
            }
            if self.watched.remove(&(addr >> 12)) {
                self.changed.push(addr >> 12);
            }
        }
    }
}

impl Bus for Flat {
    fn read8(&mut self, addr: u32) -> u8 {
        self.get(addr, 1)[0]
    }
    fn read16(&mut self, addr: u32) -> u16 {
        u32::from_le_bytes(self.get(addr, 2)) as u16
    }
    fn read32(&mut self, addr: u32) -> u32 {
        assert_ne!(Some(addr), self.broken, "broken on purpose");
        u32::from_le_bytes(self.get(addr, 4))
    }
    fn write8(&mut self, addr: u32, value: u8) {
        self.set(addr, &[value]);
    }
    fn write16(&mut self, addr: u32, value: u16) {
        self.set(addr, &value.to_le_bytes());
    }
    fn write32(&mut self, addr: u32, value: u32) {
        self.set(addr, &value.to_le_bytes());
    }
}

// safe bc both tables have every page and point into memory, which never moves or grows
unsafe impl JitBus for Flat {
    fn tables(&self) -> (*const *mut u8, *const *mut u8) {
        (self.read.as_ptr(), self.write.as_ptr())
    }
    fn is_executable(&self, addr: u32) -> bool {
        addr < SIZE
    }
    fn watch_code(&mut self, addr: u32) {
        self.watched.insert(addr >> 12);
        self.write[(addr >> 12) as usize] = std::ptr::null_mut();
    }
    fn code_changed(&self) -> bool {
        !self.changed.is_empty()
    }
    fn take_changed_code(&mut self) -> Vec<u32> {
        std::mem::take(&mut self.changed)
    }
}

struct Random(u64);

impl Random {
    fn next(&mut self) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 32) as u32
    }
    fn below(&mut self, most: u32) -> u32 {
        self.next() % most
    }
    fn pick<T: Copy>(&mut self, from: &[T]) -> T {
        from[self.below(from.len() as u32) as usize]
    }
    /// values at the edges more often than chance has them
    fn word(&mut self) -> u32 {
        match self.below(6) {
            0 => self.pick(&[0, 1, 2, 31, 32, 33, 0x7F, 0xFF, 0x7FFF_FFFF, 0x8000_0000, 0xFFFF_FFFF, 0x8000]),
            1 => self.below(80),
            _ => self.next(),
        }
    }
    fn float(&mut self) -> u32 {
        match self.below(5) {
            0 => self.pick(&[0, 0x8000_0000, 0x3F80_0000, 0x7F80_0000, 0xFF80_0000, 1, 0x8000_0001, 0x007F_FFFF, 0x0080_0000, 0x4F00_0000, 0x7FC0_0000]),
            1 => (self.below(2000) as f32 - 1000.0).to_bits(),
            _ => ((self.next() as i32 as f32) * 1.0e-5).to_bits(),
        }
    }
}

fn core(random: &mut Random, thumb: bool) -> Cpu {
    let mut cpu = Cpu::new();
    cpu.cpsr.mode = crate::Mode::User;
    cpu.cpsr.thumb = thumb;
    for index in 0..15 {
        cpu.regs[index] = if index % 3 == 0 { DATA + 0x800 + random.below(0x3000) } else { random.word() };
    }
    cpu.regs[13] = DATA + 0x1000 + random.below(0x800) * 4;
    cpu.regs[PC] = CODE;
    let bits = random.next();
    (cpu.cpsr.n, cpu.cpsr.z, cpu.cpsr.c, cpu.cpsr.v, cpu.cpsr.q) = (bits & 1 != 0, bits & 2 != 0, bits & 4 != 0, bits & 8 != 0, bits & 16 != 0);
    cpu.cpsr.ge = (bits >> 8 & 15) as u8;
    for reg in &mut cpu.vfp.regs {
        *reg = random.float();
    }
    cpu.vfp.fpscr = random.pick(&[0, 1 << 24, 3 << 24, 1 << 24 | 3 << 16, 3 << 16, 1 << 16 | 3 << 20, 7 << 16]);
    cpu.cp15.thread_id_ro = 0x1FF8_2000;
    cpu
}

/// runs the code at the pc compiled, then interpreted for as many cycles, and gives both cores if smth differs
fn compare(jit: &mut Jit, cpu: &Cpu, bus: &mut Box<Flat>, limit: u64) -> Result<u64, String> {
    let b4 = bus.memory.clone();
    let code = bus.memory[CODE as usize..CODE as usize + 0x80].to_vec();
    let mut ours = cpu.clone();
    let mut exit = None;
    let mut ran = false;
    for _ in 0..HOT + 2 {
        if let Some(left) = jit.run_region(&mut ours, bus.as_mut(), limit) {
            (exit, ran) = (left, true);
            break;
        }
    }
    if !ran {
        return Err("it never ran".into());
    }
    let after = std::mem::replace(&mut bus.memory, b4);
    // the tables point where memory was, so put the bytes back there
    let restored = std::mem::replace(&mut bus.memory, after);
    let ours_memory = bus.memory.clone();
    bus.memory.copy_from_slice(&restored);
    let mut theirs = cpu.clone();
    let mut other = None;
    while theirs.cycles < ours.cycles && other.is_none() {
        other = theirs.step(bus.as_mut());
    }
    // code over the block that's running shows from the next one on, a real core needs its cache flushed for it too
    if bus.memory[CODE as usize..CODE as usize + 0x80] != code {
        return Ok(0);
    }
    if (exit, ours.cycles) != (other, theirs.cycles) {
        return Err(format!("left w/ {exit:?} at {} instead of {other:?} at {}", ours.cycles, theirs.cycles));
    }
    let same = |a: Snapshot, b: Snapshot| a == b;
    if !same(ours.snapshot(), theirs.snapshot()) {
        let regs: Vec<_> = (0..16).filter(|&i| ours.regs[i] != theirs.regs[i]).map(|i| format!("r{i} {:08X} not {:08X}", ours.regs[i], theirs.regs[i])).collect();
        let vfp: Vec<_> = (0..32).filter(|&i| ours.vfp.regs[i] != theirs.vfp.regs[i]).map(|i| format!("s{i} {:08X} not {:08X}", ours.vfp.regs[i], theirs.vfp.regs[i])).collect();
        return Err(format!("{regs:?} {vfp:?} cpsr {:?} not {:?} fpscr {:08X} not {:08X} reserved {:?} not {:?}", ours.cpsr, theirs.cpsr, ours.vfp.fpscr, theirs.vfp.fpscr, ours.exclusive_addr, theirs.exclusive_addr));
    }
    if let Some(at) = (0..ours_memory.len()).find(|&i| ours_memory[i] != bus.memory[i]) {
        return Err(format!("memory at {at:X}, {:02X} not {:02X}", ours_memory[at], bus.memory[at]));
    }
    Ok(ours.cycles)
}

fn jit() -> Jit {
    let mut jit = Jit::new::<Flat>().unwrap();
    jit.wait = true;
    jit
}

/// an ARM instruction out of the ones games use, any registers and condition
fn arm(random: &mut Random) -> u32 {
    if random.below(24) == 0 {
        // CLREX, the barriers and a preload
        return random.pick(&[0xF57F_F01F, 0xF57F_F01F, 0xF57F_F05F, 0xF57F_F04F, 0xF5D1_F000]);
    }
    let cond = if random.below(3) == 0 { random.below(14) << 28 } else { 0xE << 28 };
    let any = random.next();
    let low = |r: &mut Random| r.below(13);
    // a base that likely points at data
    let base = |r: &mut Random| r.pick(&[0u32, 3, 6, 9, 12, 13]);
    let op = match random.below(20) {
        0..=5 => {
            let kind = any & 0x02FF_FFFF;
            let kind = if kind & 0x0200_0000 == 0 { kind & !0x80 | (kind & 0x10) * 0 } else { kind };
            let opcode = kind >> 21 & 15;
            if (8..12).contains(&opcode) { kind | 0x0010_0000 } else { kind }
        }
        6 => (any & 0x003F_0F0F) | 0x90 | low(random) << 16 | low(random) << 12,
        7 => (any & 0x00F0_0F0F) & !0x0060_0000 | 0x0080_0090 | low(random) << 16 | low(random) << 12,
        8..=9 => 0x0400_0000 | (any & 0x01F0_0FFF) | base(random) << 16 | low(random) << 12,
        10 => 0x0700_0000 | (any & 0x00D0_0FE0) | base(random) << 16 | low(random) << 12 | random.pick(&[1, 2, 4]),
        11 => 0x0040_0090 | (any & 0x01B0_0F6F) | base(random) << 16 | (low(random) & !1) << 12,
        12..=13 => 0x0800_0000 | (any & 0x01B0_7FFF) | base(random) << 16,
        14 => 0x0680_0010 | (any & 0x0070_0FEF) | low(random) << 16 | low(random) << 12,
        15 => 0x0610_0010 | (any & 0x0060_00E0) | 0xF00 | low(random) << 16 | low(random) << 12 | low(random),
        16 => 0x0100_0080 | (any & 0x0060_0F6F) | low(random) << 16 | low(random) << 12,
        17 => random.pick(&[0x016F_0F10, 0x010F_0000, 0x0E1D_0F70, 0x0E07_0F9A, 0x0128_F000]) | low(random) << 12 | (any & 0) ,
        18 => 0x0190_0F9F | base(random) << 16 | low(random) << 12,
        _ => 0x0180_0F90 | base(random) << 16 | low(random) << 12 | low(random),
    };
    cond | op
}

fn vfp(random: &mut Random) -> u32 {
    let any = random.next();
    let base = random.pick(&[0u32, 3, 6, 9, 12, 13]);
    let double = random.below(3) == 0;
    let sizes = if double { 0xB00 } else { 0xA00 };
    // VFPv2 has 16 doubles
    let extra = if double { 0 } else { any & 0x0040_00A0 };
    let regs = any & 0x0000_F00F;
    0xE000_0000
        | match random.below(8) {
            0..=3 => 0x0E00_0000 | sizes | regs | extra | (any & 0x000F_0000) | random.pick(&[0, 0x40, 0x10_0000, 0x10_0040, 0x20_0000, 0x20_0040, 0x30_0000, 0x30_0040, 0x80_0000]),
            4 => 0x0EB0_0040 | sizes | regs | extra & !0x80 | random.pick(&[0u32, 0x80, 0x1_0000, 0x1_0080, 0x4_0000, 0x4_0080, 0x5_0000, 0x7_0080, 0x8_0000, 0x8_0080, 0xC_0080, 0xD_0080, 0xD_0000]),
            5 => 0x0D00_0000 | sizes | (any & 0x0090_F03F) | extra & 0x0040_0000 | base << 16,
            6 => 0x0C00_0000 | sizes | (any & 0x0010_F000) | extra & 0x0040_0000 | random.pick(&[0x0080_0000, 0x00A0_0000, 0x0120_0000]) | base << 16 | (1 + random.below(4)) * 2,
            _ => random.pick(&[0x0E00_0A10, 0x0E10_0A10, 0x0EF1_0A10, 0x0C40_0B10, 0x0C50_0A10]) | random.below(6) << 12 | (any & 0x0007_0000) * 0 | random.below(4) << if any & 1 == 0 { 0 } else { 16 },
        }
}

fn check(name: &str, seeds: std::ops::Range<u64>, make: impl Fn(&mut Random) -> u32, thumb: bool) {
    let mut jit = jit();
    let mut bus = Flat::new();
    let mut random = Random(0x9E37_79B9_7F4A_7C15);
    let mut cycles = 0;
    for case in seeds {
        for at in (DATA..DATA + 0x5000).step_by(4) {
            let value = random.word();
            bus.memory[at as usize..at as usize + 4].copy_from_slice(&value.to_le_bytes());
        }
        let count = 1 + random.below(16) as usize;
        let mut ops: Vec<u32> = (0..count).map(|_| make(&mut random)).collect();
        if thumb {
            ops = ops.chunks(2).map(|pair| (pair[0] & 0xFFFF) | (pair.get(1).copied().unwrap_or(0x46C0) << 16)).collect();
            ops.push(0xDF00_DF00);
        } else {
            ops.push(0xEF00_0001);
        }
        bus.put(CODE, &ops);
        let cpu = core(&mut random, thumb);
        if let Err(why) = compare(&mut jit, &cpu, &mut bus, 10_000).map(|ran| cycles += ran) {
            let shown: Vec<String> = ops.iter().map(|op| format!("{op:08X}")).collect();
            panic!("{name} {case}, {shown:?}, fpscr {:08X}, regs {:08X?}\n{why}", cpu.vfp.fpscr, cpu.regs);
        }
        // the next case must find its own code
        let changed = bus.take_changed_code();
        jit.drop_pages(&changed, 0);
        jit.drop_pages(&[CODE >> 12], 0);
        jit.changes.clear();
    }
    assert!(cycles > 1000, "{name} ran {cycles} cycles");
    assert_eq!(jit.stats.failed, 0);
}

#[test]
fn random_arm_does_what_the_interpreter_does() {
    check("arm", 0..6000, arm, false);
}

#[test]
fn random_vfp_does_what_the_interpreter_does() {
    check("vfp", 0..6000, vfp, false);
}

#[test]
fn random_mixes_do_what_the_interpreter_does() {
    check("mix", 0..4000, |random| if random.below(3) == 0 { vfp(random) } else { arm(random) }, false);
}

#[test]
fn random_thumb_does_what_the_interpreter_does() {
    check("thumb", 0..8000, |random| random.next() & 0xFFFF, true);
}

/// a loop w/ conditional parts gets as far as the budget allows whatever that is, cycle for cycle
#[test]
fn a_loop_stops_where_the_budget_ends() {
    let ops = [
        0xE3A0_0000, // mov r0, #0
        0xE280_0001, // loop: add r0, r0, #1
        0xE310_0001, // tst r0, #1
        0x1281_1003, // addne r1, r1, #3
        0x0A00_0000, // beq skip
        0xE082_2000, // add r2, r2, r0
        0xE350_0C01, // skip: cmp r0, #256
        0x1AFF_FFF8, // bne loop
        0xEF00_0007, // svc 7
    ];
    let mut bus = Flat::new();
    bus.put(CODE, &ops);
    let mut jit = jit();
    let mut random = Random(77);
    let start = core(&mut random, false);
    for limit in (1..1800).step_by(7) {
        let (mut ours, mut theirs) = (start.clone(), start.clone());
        let exit = jit.run(&mut ours, bus.as_mut(), limit);
        let mut other = None;
        while theirs.cycles < limit && other.is_none() {
            other = theirs.step(bus.as_mut());
        }
        assert_eq!((exit, ours.cycles), (other, theirs.cycles), "limit {limit}");
        assert!(ours.snapshot() == theirs.snapshot(), "limit {limit}");
    }
    assert!(jit.stats.cycles > 10_000);
}

/// code writing over itself, over its own loop included, runs what it wrote
#[test]
fn code_that_changes_is_compiled_again() {
    // r0 adds 1 a turn till the loop patches its own add to add 16, at turn 64
    let ops = [
        0xE280_0001, // loop: add r0, r0, #1
        0xE281_1001, // add r1, r1, #1
        0xE351_0040, // cmp r1, #64
        0x0584_3000, // streq r3, [r4]
        0xE351_0080, // cmp r1, #128
        0x1AFF_FFF9, // bne loop
        0xEF00_0000, // svc 0
    ];
    let mut bus = Flat::new();
    bus.put(CODE, &ops);
    let mut jit = jit();
    let mut cpu = Cpu::new();
    cpu.regs[3] = 0xE280_0010;
    cpu.regs[4] = CODE;
    cpu.regs[PC] = CODE;
    assert_eq!(jit.run(&mut cpu, bus.as_mut(), 1_000_000), Some(Exit::Supervisor(0)));
    assert_eq!(cpu.regs[0], 64 + 64 * 16);
    assert!(jit.stats.dropped > 0 && jit.stats.compiled > 1, "{:?}", jit.stats);
}

/// code that changes over and over is left to the interpreter, and compiled again once it calmed down
#[test]
fn busy_pages_are_tried_again_later() {
    let mut bus = Flat::new();
    let mut jit = jit();
    let mut cpu = Cpu::new();
    let turn = |jit: &mut Jit, cpu: &mut Cpu, bus: &mut Box<Flat>, add: u32| {
        bus.put(CODE, &[0xE280_0000 | add, 0xEF00_0000]);
        for _ in 0..HOT + 2 {
            (cpu.regs[0], cpu.regs[PC]) = (0, CODE);
            assert_eq!(jit.run(cpu, bus.as_mut(), u64::MAX), Some(Exit::Supervisor(0)));
            assert_eq!(cpu.regs[0], add);
        }
    };
    for add in 0..200 {
        turn(&mut jit, &mut cpu, &mut bus, add);
    }
    let compiled = jit.stats.compiled;
    assert!(compiled >= 40 && compiled < 60, "{compiled}");
    // ids get used again
    assert!(jit.ready.len() < 4, "{}", jit.ready.len());
    cpu.cycles += CHANGES_WITHIN + 1;
    for _ in 0..3 {
        turn(&mut jit, &mut cpu, &mut bus, 7);
    }
    assert!(jit.stats.compiled > compiled);
}

/// CLREX drops the reservation, so the store after it fails
#[test]
fn clrex_drops_the_reservation() {
    let mut bus = Flat::new();
    bus.put(CODE, &[0xE195_0F9F, 0xF57F_F01F, 0xE185_1F92, 0xEF00_0000]);
    let mut jit = jit();
    for _ in 0..HOT * 2 {
        let mut cpu = Cpu::new();
        cpu.regs[5] = DATA;
        cpu.regs[PC] = CODE;
        assert_eq!(jit.run(&mut cpu, bus.as_mut(), u64::MAX), Some(Exit::Supervisor(0)));
        assert_eq!((cpu.regs[1], cpu.exclusive_addr), (1, None));
    }
    assert!(jit.stats.runs > 0);
}

/// a reservation taken in compiled code is lost to a thread switch, which clears it from outside
#[test]
fn reservations_survive_until_something_clears_them() {
    let ops = [0xE195_0F9F, 0xEF00_0000, 0xE185_1F92, 0xEF00_0001];
    let mut bus = Flat::new();
    bus.put(CODE, &ops);
    for (cleared, failed) in [(false, 0), (true, 1)] {
        let mut jit = jit();
        let mut cpu = Cpu::new();
        for _ in 0..HOT * 2 {
            cpu.regs[5] = DATA;
            cpu.regs[2] = 0x1234;
            cpu.regs[PC] = CODE;
            assert_eq!(jit.run(&mut cpu, bus.as_mut(), u64::MAX), Some(Exit::Supervisor(0)));
            if cleared {
                cpu.exclusive_addr = None;
            }
            assert_eq!(jit.run(&mut cpu, bus.as_mut(), u64::MAX), Some(Exit::Supervisor(1)));
            assert_eq!(cpu.regs[1], failed);
        }
        assert!(jit.stats.runs > 0);
    }
}

/// a panic in the memory the code reads reaches whoever runs it instead of ending the process
#[test]
fn a_panic_under_compiled_code_comes_out() {
    let mut bus = Flat::new();
    // on a page that goes thru the bus
    bus.broken = Some(DATA + 0x2FF0);
    // ldr r1, [r2]; subs r0, r0, #1; bne start; ldr r1, [r3]; b .
    bus.put(CODE, &[0xE592_1000, 0xE250_0001, 0x1AFF_FFFC, 0xE593_1000, 0xEAFF_FFFE]);
    let mut cpu = Cpu::new();
    cpu.regs[0] = 200;
    cpu.regs[2] = DATA;
    cpu.regs[3] = DATA + 0x2FF0;
    cpu.regs[PC] = CODE;
    let mut jit = Jit::new::<Flat>().unwrap();
    jit.wait = true;
    let ran = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| jit.run(&mut cpu, &mut *bus, 100_000)));
    assert!(ran.is_err() && jit.stats.compiled > 0);
}

/// a JIT nothing compiles in, or whose compiler went away, says it's no use
#[test]
fn a_broken_jit_says_so() {
    let mut jit = Jit::new::<Flat>().unwrap();
    assert_eq!(jit.broken(), None);
    jit.failing = MOST_FAILED;
    assert!(jit.broken().is_some());
    jit.failing = 0;
    let (_, results) = channel();
    (jit.results, jit.waiting) = (results, 1);
    jit.poll();
    assert!(jit.broken().is_some());
}

/// a host func that gives a number back
fn gives(number: u16) -> Vec<u8> {
    if cfg!(target_arch = "aarch64") {
        // movz w0, #number; ret
        [0x5280_0000 | (number as u32) << 5, 0xD65F_03C0].iter().flat_map(|op: &u32| op.to_le_bytes()).collect()
    } else {
        // mov eax, number; ret
        let mut code = vec![0xB8];
        code.extend((number as u32).to_le_bytes());
        code.push(0xC3);
        code
    }
}

/// code another thread made where older code just was is what runs, not what the processor remembers from there
#[test]
fn new_code_at_an_old_address_runs() {
    const ROUNDS: u16 = 4000;
    let (sender, made) = std::sync::mpsc::sync_channel(0);
    let (gone, dropped) = std::sync::mpsc::channel();
    let maker = std::thread::spawn(move || {
        for number in 0..ROUNDS {
            sender.send(Executable::new(&gives(number)).unwrap()).unwrap();
            dropped.recv().unwrap();
        }
    });
    let mut addresses = BTreeSet::new();
    let (mut cpu, mut bus) = (Cpu::new(), Flat::new());
    for number in 0..ROUNDS {
        let code = made.recv().unwrap();
        raw::fetch_again();
        addresses.insert(code.address());
        for _ in 0..3 {
            // safe bc gives makes a whole func at 0 that touches nothing but what it returns
            let (why, _) = unsafe { code.run(0, &mut cpu, bus.as_mut(), 0) };
            assert_eq!(why, number as u32);
        }
        drop(code);
        gone.send(()).unwrap();
    }
    maker.join().unwrap();
    assert!(addresses.len() < ROUNDS as usize / 2, "{} addresses, hardly any used twice", addresses.len());
}

/// regions compile for Apple silicon too w/ nothing left to link, whatever host the tests run on
#[test]
fn random_code_compiles_for_apple_silicon() {
    let mut flags = settings::builder();
    for (name, value) in FLAGS {
        flags.set(name, value).unwrap();
    }
    let mut builder = cranelift_codegen::isa::lookup_by_name("aarch64-apple-darwin").unwrap();
    // what cranelift_native turns on there
    for name in ["has_lse", "has_pauth", "has_fp16", "sign_return_address", "sign_return_address_with_bkey"] {
        builder.enable(name).unwrap();
    }
    let isa = builder.finish(settings::Flags::new(flags)).unwrap();
    let (helpers, jit, mut bus) = (Helpers::of::<Flat>(), jit(), Flat::new());
    let (mut context, mut functions) = (cranelift_codegen::Context::new(), FunctionBuilderContext::new());
    let mut random = Random(0x5DEE_CE66_D1CE_4E5B);
    for case in 0..3000 {
        let thumb = case % 3 == 2;
        let ops: Vec<u32> = (0..1 + random.below(16))
            .map(|_| match case % 3 {
                0 => arm(&mut random),
                1 => vfp(&mut random),
                _ => random.next(),
            })
            .chain([if thumb { 0xDF00_DF00 } else { 0xEF00_0001 }])
            .collect();
        bus.put(CODE, &ops);
        let mode = random.pick(&[0, 1 << 24, 1 << 24 | 3 << 16, 1 << 16 | 3 << 20]);
        let region = jit.discover(CODE, thumb, mode, bus.as_mut(), 0).unwrap();
        let code = translate::compile(&region, &helpers, &*isa, &mut context, &mut functions);
        assert!(code.as_ref().is_ok_and(|code| !code.is_empty() && code.len() % 4 == 0), "{case}, {ops:08X?}, {:?}", code.err());
    }
}

/// compiles what starts at these addrs together, w/o running any of it
fn compile_together(jit: &mut Jit, bus: &mut Box<Flat>, starts: &[u32]) {
    for &start in starts {
        let mut cpu = Cpu::new();
        cpu.regs[PC] = start;
        for _ in 0..=HOT {
            assert!(jit.run_region(&mut cpu, bus.as_mut(), 0).is_none());
        }
    }
    jit.receive(true);
}

/// what a func started at an addr leaves in r0, compiled
fn result(jit: &mut Jit, bus: &mut Box<Flat>, start: u32) -> u32 {
    let mut cpu = Cpu::new();
    cpu.regs[PC] = start;
    assert_eq!(jit.run(&mut cpu, bus.as_mut(), 10_000), Some(Exit::Supervisor(0)));
    cpu.regs[0]
}

/// a title that keeps loading modules over one another next to code that stays
/// only takes memory for the code there still is, not for all there ever was
#[test]
fn code_of_modules_that_went_gives_its_memory_back() {
    const STAYS: u32 = CODE + 0x4000;
    const TURNS: u32 = 40;
    let (mut bus, mut jit) = (Flat::new(), Jit::new::<Flat>().unwrap());
    let mut most = 0;
    for turn in 0..TURNS {
        bus.put(STAYS + turn * 0x10, &[0xE3A0_0000 | turn & 0xFF, 0xEF00_0000]);
    }
    for turn in 0..TURNS {
        let mut starts = Vec::new();
        for func in 0..24 {
            let start = CODE + func * 0x200;
            // ldr of r0 to r11, about as long as the funcs games have
            let loads: Vec<u32> = (0..100).map(|index| 0xE590_0004 | (index % 12) << 16 | (index % 12) << 12).chain([0xEF00_0000]).collect();
            bus.put(start, &loads);
            starts.push(start);
        }
        starts.insert(12, STAYS + turn * 0x10);
        jit.changes.clear();
        compile_together(&mut jit, &mut bus, &starts);
        most = most.max(jit.code_bytes());
    }
    assert_eq!(jit.stats.failed, 0);
    assert!(most < 3 << 20, "{most} bytes of memory for code that fits into one");
    let runs = jit.stats.runs;
    for turn in 0..TURNS {
        assert_eq!(result(&mut jit, &mut bus, STAYS + turn * 0x10), turn & 0xFF);
    }
    assert_eq!(jit.stats.runs, runs + TURNS as u64, "code moved elsewhere still runs");
}

/// past the most it may take, the code that ran longest ago goes and what still runs stays
#[test]
fn there_is_only_so_much_code() {
    let (mut bus, mut jit) = (Flat::new(), jit());
    jit.most_code = 64 << 10;
    let start = |index: u32| CODE + index * 0x10;
    for index in 0..1000 {
        bus.put(start(index), &[0xE3A0_0000 | index & 0xFF, 0xE280_0C01, 0xEF00_0000]);
    }
    let mut runs = 0;
    for index in 0..1000 {
        for _ in 0..HOT + 2 {
            assert_eq!(result(&mut jit, &mut bus, start(index)), 0x100 + (index & 0xFF));
            if index > 0 {
                let b4 = jit.stats.runs;
                assert_eq!(result(&mut jit, &mut bus, start(0)), 0x100);
                runs += (jit.stats.runs == b4) as u32;
            }
        }
        assert!(jit.held <= jit.most_code, "{} after {index}", jit.held);
    }
    assert!(jit.stats.dropped > 100 && jit.live.len() < 500, "{:?}", jit.stats);
    assert!(runs <= HOT as u32 + 1, "code that runs all the time went {runs}");
    assert!(jit.ready.len() < 600 && jit.by_page.values().map(Vec::len).sum::<usize>() == jit.live.len());
    jit.clear();
    assert_eq!((jit.held, jit.taken, jit.shared.len()), (0, 0, 0));
}

/// what a region reaches that another one starts at is left to that one, and does what it did
#[test]
fn regions_go_on_into_one_another() {
    // r0 counts down from 100 and r1 gets 3 a turn, entered at each instruction of the loop in turn
    let ops = [0xE281_1001, 0xE281_1002, 0xE250_0001, 0x1AFF_FFFB, 0xEF00_0000];
    let mut bus = Flat::new();
    bus.put(CODE, &ops);
    let mut jit = jit();
    for _ in 0..HOT + 2 {
        for entry in 0..4 {
            let mut cpu = Cpu::new();
            (cpu.regs[0], cpu.cpsr.z, cpu.regs[PC]) = (100, false, CODE + entry * 4);
            let mut other = cpu.clone();
            assert_eq!(jit.run(&mut cpu, bus.as_mut(), 1_000_000), Some(Exit::Supervisor(0)));
            while other.step(bus.as_mut()).is_none() {}
            assert!(cpu.snapshot() == other.snapshot() && cpu.cycles == other.cycles, "entry {entry}");
        }
    }
    // the first has it all, the others what's left till they're back at the first
    assert_eq!((jit.stats.compiled, jit.stats.ops), (4, 5 + 4 + 3 + 2));
}

/// code that isn't wanted anymore by the time its turn comes isn't compiled
#[test]
fn code_that_went_while_it_waited_is_not_compiled() {
    let mut bus = Flat::new();
    bus.put(CODE, &[0xE3A0_0001, 0xEF00_0000]);
    let region = jit().discover(CODE, false, 0, bus.as_mut(), 0).unwrap();
    let ((requests, received), (sender, results)) = (channel(), channel());
    let there = Arc::new(());
    for (id, wanted) in [(1, Arc::downgrade(&there)), (2, Weak::new())] {
        requests.send(Request { id, region: region.clone(), wanted }).unwrap();
    }
    drop(requests);
    compiler(&*host().unwrap(), Helpers::of::<Flat>(), received, sender);
    let came: Vec<_> = results.iter().map(|compiled| (compiled.id, compiled.code.is_ok())).collect();
    assert_eq!(came, [(1, true), (2, false)]);
}
