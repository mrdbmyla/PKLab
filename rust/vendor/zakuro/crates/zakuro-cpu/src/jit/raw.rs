//! all the unsafe of the JIT, the context its code works on, the funcs it calls back and the memory it runs from
//!
//! what makes it sound
//! - the page tables cover the whole 32 bit address space, a non null entry is a whole live page, and the code
//!   masks its offsets into it, so it can't reach outside guest memory
//! - the code only touches the core thru the offsets of its fields and only writes 0 or 1 to the flags
//! - a panic in what the code calls can't unwind thru it, it's caught there and goes on once the code came back
//! - code runs only from an Executable the caller holds, at an offset the compiler gave for it

use std::ffi::c_void;

use super::JitBus;
use crate::{arm, thumb, Cpu, Exit, PC};

/// what compiled code gets, and leaves its reasons in
#[repr(C)]
pub(super) struct Context {
    pub cpu: *mut Cpu,
    pub read: *const *mut u8,
    pub write: *const *mut u8,
    /// cycle the code must stop b4, zeroed to have it stop at the next block
    pub limit: u64,
    pub bus: *mut c_void,
    pub svc: u32,
    exit: Option<Exit>,
    panic: Option<Box<dyn std::any::Any + Send>>,
}

/// runs what the code called, a panic in it stops the code at the next block and stays in the context till then
unsafe fn guarded<T: Default>(ctx: *mut Context, call: impl FnOnce() -> T) -> T {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(call)).unwrap_or_else(|panic| {
        (*ctx).limit = 0;
        (*ctx).panic.get_or_insert(panic);
        T::default()
    })
}

type Code = unsafe extern "C" fn(*mut Context) -> u32;

/// why the code came back
pub(super) const LEFT: u32 = 0;
pub(super) const EXIT: u32 = 1;
pub(super) const SVC: u32 = 2;
/// it was compiled for another VFP mode and did nothing
pub(super) const MODE: u32 = 3;

/// the host addrs of what the code calls
#[derive(Clone, Copy)]
pub(super) struct Helpers {
    pub read: [usize; 3],
    pub write: [usize; 3],
    pub interpret: usize,
    pub exclusive_load: usize,
    pub exclusive_store: usize,
}

impl Helpers {
    pub fn of<B: JitBus>() -> Helpers {
        Helpers {
            read: [read8::<B> as *const () as usize, read16::<B> as *const () as usize, read32::<B> as *const () as usize],
            write: [write8::<B> as *const () as usize, write16::<B> as *const () as usize, write32::<B> as *const () as usize],
            interpret: interpret::<B> as *const () as usize,
            exclusive_load: exclusive_load as *const () as usize,
            exclusive_store: exclusive_store as *const () as usize,
        }
    }
}

unsafe extern "C" fn read8<B: JitBus>(ctx: *mut Context, addr: u32) -> u32 {
    guarded(ctx, || (*((*ctx).bus as *mut B)).read8(addr) as u32)
}

unsafe extern "C" fn read16<B: JitBus>(ctx: *mut Context, addr: u32) -> u32 {
    guarded(ctx, || (*((*ctx).bus as *mut B)).read16(addr) as u32)
}

unsafe extern "C" fn read32<B: JitBus>(ctx: *mut Context, addr: u32) -> u32 {
    guarded(ctx, || (*((*ctx).bus as *mut B)).read32(addr))
}

unsafe fn wrote<B: JitBus>(ctx: *mut Context) {
    if (*((*ctx).bus as *mut B)).code_changed() {
        (*ctx).limit = 0;
    }
}

unsafe extern "C" fn write8<B: JitBus>(ctx: *mut Context, addr: u32, value: u32) {
    guarded(ctx, || (*((*ctx).bus as *mut B)).write8(addr, value as u8));
    wrote::<B>(ctx);
}

unsafe extern "C" fn write16<B: JitBus>(ctx: *mut Context, addr: u32, value: u32) {
    guarded(ctx, || (*((*ctx).bus as *mut B)).write16(addr, value as u16));
    wrote::<B>(ctx);
}

unsafe extern "C" fn write32<B: JitBus>(ctx: *mut Context, addr: u32, value: u32) {
    guarded(ctx, || (*((*ctx).bus as *mut B)).write32(addr, value));
    wrote::<B>(ctx);
}

unsafe extern "C" fn exclusive_load(ctx: *mut Context, addr: u32) {
    (*(*ctx).cpu).exclusive_addr = Some(addr);
}

/// takes the reservation when it's on addr, 1 when it was
unsafe extern "C" fn exclusive_store(ctx: *mut Context, addr: u32) -> u32 {
    let cpu = &mut *(*ctx).cpu;
    let held = cpu.exclusive_addr == Some(addr);
    if held {
        cpu.exclusive_addr = None;
    }
    held as u32
}

/// runs one instruction the compiler doesn't cover, all the core's state being in the core
/// 0 to go on after it, 1 when it went elsewhere, 2 when it ends the run
unsafe extern "C" fn interpret<B: JitBus>(ctx: *mut Context, op: u32, addr: u32) -> u32 {
    let cpu = &mut *(*ctx).cpu;
    let bus = &mut *((*ctx).bus as *mut B);
    let size = if cpu.cpsr.thumb { 2 } else { 4 };
    cpu.regs[PC] = addr.wrapping_add(size * 2);
    cpu.branched = false;
    let exit = guarded(ctx, || if cpu.cpsr.thumb { thumb::execute(cpu, bus, op) } else { arm::execute(cpu, bus, op) });
    let branched = std::mem::take(&mut cpu.branched);
    if !branched {
        cpu.regs[PC] = addr.wrapping_add(size);
    }
    wrote::<B>(ctx);
    if exit.is_some() {
        (*ctx).exit = exit;
        return 2;
    }
    branched as u32
}

/// has every processor drop the instructions it cached from memory that just got written
/// goes after the memory became executable and b4 anyone learns where it is
#[cfg(all(target_arch = "aarch64", target_vendor = "apple"))]
fn forget_instructions(code: &[u8]) -> std::io::Result<()> {
    extern "C" {
        fn sys_icache_invalidate(start: *mut c_void, len: usize);
    }
    // safe bc it's the system's own, and the range is live memory it only drops from caches
    unsafe { sys_icache_invalidate(code.as_ptr() as *mut c_void, code.len()) };
    Ok(())
}

/// x86 sees its own writes, any other host is refused instead of running stale code
#[cfg(not(all(target_arch = "aarch64", target_vendor = "apple")))]
fn forget_instructions(_: &[u8]) -> std::io::Result<()> {
    if cfg!(any(target_arch = "x86_64", target_arch = "x86")) {
        Ok(())
    } else {
        Err(std::io::ErrorKind::Unsupported.into())
    }
}

/// has this thread fetch again what it's about to run
/// the caches got cleaned by the thread that compiled, but only a processor itself can empty its own pipeline on ARM
pub(super) fn fetch_again() {
    #[cfg(target_arch = "aarch64")]
    // safe bc a barrier touches neither memory nor registers
    unsafe {
        std::arch::asm!("isb", options(nostack, preserves_flags))
    };
}

/// host code in memory that can run and can't be written anymore
pub(super) struct Executable(memmap2::Mmap);

impl Executable {
    pub fn new(code: &[u8]) -> std::io::Result<Executable> {
        let mut map = memmap2::MmapMut::map_anon(code.len())?;
        map.copy_from_slice(code);
        let map = map.make_exec()?;
        forget_instructions(&map)?;
        Ok(Executable(map))
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn address(&self) -> usize {
        self.0.as_ptr() as usize
    }

    /// the code a func there is made of, it runs the same from anywhere else
    pub fn code(&self, offset: usize, len: usize) -> &[u8] {
        &self.0[offset..offset + len]
    }

    /// runs the code at offset, gives why it came back and what ended the run if smth did
    ///
    /// # Safety
    ///
    /// offset must be where a func translate::compile made for this kind of bus starts
    pub unsafe fn run<B: JitBus>(&self, offset: usize, cpu: &mut Cpu, bus: &mut B, limit: u64) -> (u32, Option<Exit>) {
        debug_assert!(offset < self.0.len());
        let (read, write) = bus.tables();
        let mut context = Context { cpu, read, write, limit, bus: bus as *mut B as *mut c_void, svc: 0, exit: None, panic: None };
        let code = std::mem::transmute::<*const u8, Code>(self.0.as_ptr().add(offset));
        let why = code(&mut context);
        if let Some(panic) = context.panic.take() {
            std::panic::resume_unwind(panic);
        }
        let exit = if why == SVC { Some(Exit::Supervisor(context.svc)) } else { context.exit };
        (why, exit)
    }
}
