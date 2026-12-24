//! runs the JIT from the system, and checks it against the interpreter when asked

use zakuro_cpu::jit::Jit;
use zakuro_cpu::Exit;

use crate::memory::Memory;
use crate::{Config, System, HISTORY_LENGTH};

/// a JIT when the config wants one and the host can run it
pub(crate) fn start(config: &Config) -> Option<Jit> {
    if !config.batch || !config.jit {
        return None;
    }
    Jit::new::<Memory>().map_err(|error| log::warn!("no JIT, {error}, interpreting")).ok()
}

impl System {
    /// runs the core till limit, where there's no code to fetch or smth ends the run
    pub(crate) fn run_jit(&mut self, limit: u64) -> Option<Exit> {
        let mut jit = self.jit.take()?;
        let (started, compiled) = (self.cpu.cycles, jit.stats.cycles);
        let exit = if self.jit_checked.is_some() { self.run_checked(&mut jit, limit) } else { jit.run(&mut self.cpu, &mut self.memory, limit) };
        let compiled = jit.stats.cycles - compiled;
        self.recompiled_instructions += compiled;
        self.interpreted_instructions += (self.cpu.cycles - started).saturating_sub(compiled);
        match jit.broken() {
            None => self.jit = Some(jit),
            Some(why) => log::warn!("the JIT stops, {why}, interpreting from here on"),
        }
        exit
    }

    /// interprets till limit, where there's no code to fetch or smth ends the run
    pub(crate) fn run_batch(&mut self, limit: u64) -> Option<Exit> {
        while self.cpu.cycles < limit {
            let pc = self.cpu.regs[15];
            if !self.memory.is_executable(pc) {
                break;
            }
            self.history[self.history_index % HISTORY_LENGTH] = pc | self.cpu.cpsr.thumb as u32;
            self.history_index = (self.history_index + 1) % HISTORY_LENGTH;
            self.interpreted_instructions += 1;
            if let Some(exit) = self.cpu.step(&mut self.memory) {
                return Some(exit);
            }
        }
        None
    }

    /// what Jit::run does, each region then undone and run by the interpreter, which must leave the same core and memory
    fn run_checked(&mut self, jit: &mut Jit, limit: u64) -> Option<Exit> {
        self.memory.note_compiled_writes(true);
        let mut exit = None;
        while exit.is_none() && self.cpu.cycles < limit && self.memory.is_executable(self.cpu.regs[15]) {
            let b4 = self.cpu.clone();
            self.memory.log_all_writes();
            jit.poll();
            if let Some(ours_exit) = jit.run_region(&mut self.cpu, &mut self.memory, limit) {
                let ours = std::mem::replace(&mut self.cpu, b4.clone());
                let written: Vec<(u32, u8, u8)> = self.memory.logged_old().into_iter().map(|(addr, old)| (addr, old, self.byte(addr))).collect();
                self.memory.undo_writes();
                while exit.is_none() && self.cpu.cycles < ours.cycles {
                    exit = self.cpu.step(&mut self.memory);
                }
                let mut wrong = Vec::new();
                if (ours_exit, ours.cycles) != (exit, self.cpu.cycles) {
                    wrong.push(format!("exit {ours_exit:?} at {} not {exit:?} at {}", ours.cycles, self.cpu.cycles));
                }
                for index in 0..16 {
                    if ours.regs[index] != self.cpu.regs[index] {
                        wrong.push(format!("r{index} {:08X} not {:08X}", ours.regs[index], self.cpu.regs[index]));
                    }
                }
                if ours.snapshot() != self.cpu.snapshot() && wrong.is_empty() {
                    let vfp: Vec<_> = (0..32).filter(|&i| ours.vfp.regs[i] != self.cpu.vfp.regs[i]).collect();
                    wrong.push(format!("cpsr {:?} not {:?}, fpscr {:08X} not {:08X}, s{vfp:?}, reserved {:?} not {:?}", ours.cpsr, self.cpu.cpsr, ours.vfp.fpscr, self.cpu.vfp.fpscr, ours.exclusive_addr, self.cpu.exclusive_addr));
                }
                let theirs = self.memory.logged_old();
                for &(addr, _, new) in &written {
                    let now = self.byte(addr);
                    if now != new {
                        wrong.push(format!("[{addr:08X}] {new:02X} not {now:02X}"));
                    }
                }
                let ours: std::collections::HashSet<u32> = written.iter().map(|&(addr, ..)| addr).collect();
                for (addr, old) in theirs {
                    if !ours.contains(&addr) && self.byte(addr) != old {
                        wrong.push(format!("[{addr:08X}] not written"));
                    }
                }
                let (checked, differed) = self.jit_checked.as_mut().unwrap();
                *checked += 1;
                if !wrong.is_empty() {
                    *differed += 1;
                    if *differed <= 10 {
                        wrong.truncate(12);
                        log::error!("JIT mismatch at 0x{:08X} thumb {} {wrong:?}", b4.regs[15], b4.cpsr.thumb);
                    }
                }
                continue;
            }
            self.memory.stop_logging_writes();
            // the interpreter goes on till code could start
            loop {
                let next = self.cpu.regs[15].wrapping_add(if self.cpu.cpsr.thumb { 2 } else { 4 });
                exit = self.cpu.step(&mut self.memory);
                if exit.is_some() || self.cpu.cycles >= limit || self.cpu.regs[15] != next || next & 0xFFF == 0 {
                    break;
                }
            }
        }
        self.memory.stop_logging_writes();
        exit
    }

    fn byte(&mut self, addr: u32) -> u8 {
        let mut byte = [0];
        self.memory.read_bytes(addr, &mut byte);
        byte[0]
    }
}
