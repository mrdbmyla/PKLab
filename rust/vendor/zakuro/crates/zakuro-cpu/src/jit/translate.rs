//! turns a region of guest code into host code thru Cranelift
//!
//! every instruction does exactly what the interpreter's does, the ones not covered call the interpreter
//! registers and flags live in variables within a region and go back to the core at its exits
//! each block charges its cycles at its start, and leaves first when the budget doesn't cover it whole

use std::collections::BTreeMap;
use std::mem::offset_of;

use cranelift_codegen::control::ControlPlane;
use cranelift_codegen::ir::condcodes::{FloatCC, IntCC};
use cranelift_codegen::ir::{types, AbiParam, AliasRegionData, Block, BlockArg, InstBuilder, MemFlagsData, SigRef, Signature, Type, Value};
use cranelift_codegen::isa::TargetIsa;
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext, Variable};
use zakuro_common::bits::{bit, bits, sign_extend};

use super::raw::{self, Context, Helpers};
use crate::{Cpu, Psr, Vfp};

/// the FPSCR bits the code gets made for, flush to zero and the short vectors' length and stride
pub(super) const MODE_MASK: u32 = 1 << 24 | 0b11 << 20 | 0b111 << 16;
const FLUSH: u32 = 1 << 24;

/// guest code that gets compiled as one func
#[derive(Debug, Clone, Default)]
pub(super) struct Region {
    pub entry: u32,
    pub thumb: bool,
    /// its FPSCR bits, if it depends on them
    pub mode: Option<u32>,
    /// blocks by addr, straight runs of instructions
    pub blocks: BTreeMap<u32, Vec<u32>>,
}

/// where an instruction goes
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Flow {
    Next,
    Jump(u32),
    Branch(u32),
    /// never on to the next one, at least not within the region
    Stop,
}

pub(super) fn uses_mode(op: u32, thumb: bool) -> bool {
    !thumb && op >> 28 != 0xF && op & 0x0F00_0E10 == 0x0E00_0A00
}

pub(super) fn flow(op: u32, addr: u32, thumb: bool) -> Flow {
    if thumb {
        return match op >> 12 {
            0b1101 => match bits(op, 8, 11) {
                0b1111 | 0b1110 => Flow::Stop,
                _ => Flow::Branch(addr.wrapping_add(4).wrapping_add((sign_extend(op & 0xFF, 8) << 1) as u32)),
            },
            0b1110 if !bit(op, 11) => Flow::Jump(addr.wrapping_add(4).wrapping_add((sign_extend(op & 0x7FF, 11) << 1) as u32)),
            0b1110 => Flow::Stop,
            0b1111 if bit(op, 11) => Flow::Stop,
            0b0100 if op >> 8 == 0b0100_0111 => Flow::Stop,
            0b0100 if matches!(op >> 8, 0b0100_0100 | 0b0100_0110) && op & 0x87 == 0x87 => Flow::Stop,
            0b1011 if op >> 8 == 0b1011_1101 || op >> 8 == 0b1011_1110 => Flow::Stop,
            _ => Flow::Next,
        };
    }
    let cond = op >> 28;
    if cond == 0xF {
        return if op & 0xFE00_0000 == 0xFA00_0000 { Flow::Stop } else { Flow::Next };
    }
    let always = cond == 0xE;
    if bits(op, 25, 27) == 0b101 {
        if bit(op, 24) {
            return if always { Flow::Stop } else { Flow::Next };
        }
        let target = arm_target(op, addr);
        return if always { Flow::Jump(target) } else { Flow::Branch(target) };
    }
    let rd = bits(op, 12, 15);
    let leaves = match bits(op, 25, 27) {
        0b000 | 0b001 => {
            let misc = bits(op, 23, 24) == 0b10 && !bit(op, 20);
            let plain = bits(op, 25, 27) == 1 || op & 0x90 != 0x90;
            op & 0x0FFF_FFD0 == 0x012F_FF10 || (plain && !misc && rd == 15 && bits(op, 23, 24) != 0b10)
        }
        0b010 => bit(op, 20) && rd == 15,
        0b011 => !bit(op, 4) && bit(op, 20) && rd == 15,
        0b100 => bit(op, 20) && bit(op, 15),
        0b111 => bit(op, 24) || is_vmsr(op),
        _ => false,
    };
    if leaves && always {
        Flow::Stop
    } else {
        Flow::Next
    }
}

fn is_vmsr(op: u32) -> bool {
    op & 0x0FFF_0F10 == 0x0EE1_0A10
}

fn arm_target(op: u32, addr: u32) -> u32 {
    addr.wrapping_add(8).wrapping_add((sign_extend(op & 0x00FF_FFFF, 24) << 2) as u32)
}

/// compiles a region, gives position independent code w/ nothing left to link
pub(super) fn compile(
    region: &Region,
    helpers: &Helpers,
    isa: &dyn TargetIsa,
    context: &mut cranelift_codegen::Context,
    functions: &mut FunctionBuilderContext,
) -> Result<Vec<u8>, String> {
    context.clear();
    let convention = isa.default_call_conv();
    context.func.signature = Signature::new(convention);
    context.func.signature.params.push(AbiParam::new(types::I64));
    context.func.signature.returns.push(AbiParam::new(types::I32));
    let mut builder = FunctionBuilder::new(&mut context.func, functions);
    let mut signature = |params: usize, returns: bool| {
        let mut signature = Signature::new(convention);
        signature.params.push(AbiParam::new(types::I64));
        signature.params.extend((0..params).map(|_| AbiParam::new(types::I32)));
        if returns {
            signature.returns.push(AbiParam::new(types::I32));
        }
        builder.import_signature(signature)
    };
    let signatures = [signature(1, true), signature(2, false), signature(2, true), signature(1, false)];
    let mut region_flags = |id: u32, name: &'static str| {
        let alias = builder.func.dfg.alias_regions.insert(AliasRegionData { user_id: id, description: name.into() });
        MemFlagsData::trusted().with_alias_region(Some(alias))
    };
    let core = region_flags(0, "core");
    let table = region_flags(1, "tables");
    let guest = MemFlagsData::new().with_notrap().with_alias_region(region_flags(2, "guest").alias_region());
    let regs = std::array::from_fn(|_| builder.declare_var(types::I32));
    let flags = std::array::from_fn(|_| builder.declare_var(types::I8));
    let cycles = builder.declare_var(types::I64);

    let entry = builder.create_block();
    builder.append_block_params_for_function_params(entry);
    builder.switch_to_block(entry);
    let ctx = builder.block_params(entry)[0];
    let heads = region.blocks.keys().map(|&addr| (addr, builder.create_block())).collect();
    let trusted = MemFlagsData::trusted();
    let cpu = builder.ins().load(types::I64, trusted, ctx, offset_of!(Context, cpu) as i32);
    let read = builder.ins().load(types::I64, trusted, ctx, offset_of!(Context, read) as i32);
    let write = builder.ins().load(types::I64, trusted, ctx, offset_of!(Context, write) as i32);
    let mut t = Translator {
        b: builder,
        thumb: region.thumb,
        mode: region.mode.unwrap_or(0),
        helpers,
        signatures,
        core,
        table,
        guest,
        ctx,
        cpu,
        read,
        write,
        regs,
        flags,
        cycles,
        heads,
        exits: Vec::new(),
        regs_written: 0,
        flags_written: 0,
        addr: 0,
        started: ctx,
        count: 0,
        compared: None,
        flag_changes: 0,
    };
    t.load_core();
    let now = t.b.ins().load(types::I64, core, cpu, offset_of!(Cpu, cycles) as i32);
    t.b.def_var(cycles, now);
    let first = t.heads[&region.entry];
    if let Some(mode) = region.mode {
        let fpscr = t.load_fpscr();
        let bits = t.and_imm(fpscr, MODE_MASK);
        let expected = t.imm(mode);
        let same = t.b.ins().icmp(IntCC::Equal, bits, expected);
        let other = t.b.create_block();
        t.b.set_cold_block(other);
        t.b.ins().brif(same, first, &[], other, &[]);
        t.b.switch_to_block(other);
        let why = t.imm(raw::MODE);
        t.b.ins().return_(&[why]);
    } else {
        t.b.ins().jump(first, &[]);
    }
    for (&addr, ops) in &region.blocks {
        t.block(addr, ops);
    }
    t.finish_exits();
    t.b.seal_all_blocks();
    t.b.finalize(isa.frontend_config());
    let compiled = context.compile(isa, &mut ControlPlane::default()).map_err(|error| format!("{:?}", error.inner))?;
    if !compiled.buffer.relocs().is_empty() {
        return Err("the code needs linking".into());
    }
    Ok(compiled.buffer.data().to_vec())
}

const N: usize = 0;
const Z: usize = 1;
const C: usize = 2;
const V: usize = 3;
const FLAG_OFFSETS: [usize; 4] = [offset_of!(Psr, n), offset_of!(Psr, z), offset_of!(Psr, c), offset_of!(Psr, v)];
const LR: u32 = 14;
const SP: u32 = 13;
const PC: u32 = 15;

/// a way out of the region, its code goes last once it's known what the region writes
struct Pending {
    block: Block,
    kind: Way,
    started: Value,
    count: u32,
}

#[derive(Clone, Copy)]
enum Way {
    /// to a pc, w/ the new Thumb bit if it can change
    To(Value, Option<Value>),
    /// the interpreter left the core as it should be, comes back w/ this
    Interpreted(Value),
    Svc(u32, u32),
}

/// how an instruction ended, None is for not covered, the interpreter does it then
type Done = Option<bool>;
const ON: Done = Some(false);
/// the block ends here, it went somewhere
const GONE: Done = Some(true);

struct Translator<'a> {
    b: FunctionBuilder<'a>,
    thumb: bool,
    mode: u32,
    helpers: &'a Helpers,
    signatures: [SigRef; 4],
    core: MemFlagsData,
    table: MemFlagsData,
    guest: MemFlagsData,
    ctx: Value,
    cpu: Value,
    read: Value,
    write: Value,
    regs: [Variable; 15],
    flags: [Variable; 4],
    cycles: Variable,
    heads: BTreeMap<u32, Block>,
    exits: Vec<Pending>,
    regs_written: u32,
    flags_written: u32,
    /// the instruction being translated
    addr: u32,
    /// cycles at the start of its block
    started: Value,
    /// instructions of the block up to it, itself included
    count: u32,
    /// what the flags came from when that was a compare or subtraction, conditions read it directly
    compared: Option<(Value, Value)>,
    /// goes up when an instruction sets flags
    flag_changes: u32,
}

fn reg_offset(index: u32) -> i32 {
    (offset_of!(Cpu, regs) + index as usize * 4) as i32
}

fn vfp_offset(index: u32) -> i32 {
    (offset_of!(Cpu, vfp) + offset_of!(Vfp, regs) + (index as usize & 31) * 4) as i32
}

fn flag_offset(index: usize) -> i32 {
    (offset_of!(Cpu, cpsr) + FLAG_OFFSETS[index]) as i32
}

impl Translator<'_> {
    fn load_core(&mut self) {
        for index in 0..15 {
            let value = self.b.ins().load(types::I32, self.core, self.cpu, reg_offset(index));
            self.b.def_var(self.regs[index as usize], value);
        }
        for index in 0..4 {
            let value = self.b.ins().load(types::I8, self.core, self.cpu, flag_offset(index));
            self.b.def_var(self.flags[index], value);
        }
    }

    fn block(&mut self, addr: u32, ops: &[u32]) {
        let head = self.heads[&addr];
        self.b.switch_to_block(head);
        self.compared = None;
        self.addr = addr;
        self.count = 0;
        self.started = self.b.use_var(self.cycles);
        let cost = self.b.ins().iconst(types::I64, ops.len() as i64);
        let after = self.b.ins().iadd(self.started, cost);
        let limit = self.b.ins().load(types::I64, MemFlagsData::trusted(), self.ctx, offset_of!(Context, limit) as i32);
        let over = self.b.ins().icmp(IntCC::UnsignedGreaterThan, after, limit);
        let here = self.imm(addr);
        let out = self.exit_block(Way::To(here, None));
        let body = self.b.create_block();
        self.b.ins().brif(over, out, &[], body, &[]);
        self.b.switch_to_block(body);
        self.b.def_var(self.cycles, after);

        let size = if self.thumb { 2 } else { 4 };
        // the merge block of the conditional instructions being translated and their condition
        let mut open: Option<(u32, Block)> = None;
        let mut gone = false;
        for (index, &op) in ops.iter().enumerate() {
            self.addr = addr + index as u32 * size;
            self.count = index as u32 + 1;
            if self.thumb {
                gone = self.thumb(op).unwrap_or_else(|| self.interpret(op, false));
                debug_assert!(!gone || index + 1 == ops.len());
                continue;
            }
            let cond = op >> 28;
            if let Some((_, merge)) = open.filter(|&(running, _)| running != cond) {
                self.b.ins().jump(merge, &[]);
                self.b.switch_to_block(merge);
                open = None;
            }
            if cond < 0xE && open.is_none() {
                let holds = self.condition(cond);
                let (then, merge) = (self.b.create_block(), self.b.create_block());
                self.b.ins().brif(holds, then, &[], merge, &[]);
                self.b.switch_to_block(then);
                open = Some((cond, merge));
            }
            let flags = self.flag_changes;
            let ended = self.arm(op).unwrap_or_else(|| self.interpret(op, is_vmsr(op)));
            if let Some((_, merge)) = open {
                let changed = self.flag_changes != flags;
                if ended || changed {
                    if !ended {
                        self.b.ins().jump(merge, &[]);
                    }
                    self.b.switch_to_block(merge);
                    open = None;
                }
                if changed {
                    self.compared = None;
                }
            } else {
                gone = ended;
            }
        }
        if let Some((_, merge)) = open {
            self.b.ins().jump(merge, &[]);
            self.b.switch_to_block(merge);
        }
        if !gone {
            self.go_to(addr.wrapping_add(ops.len() as u32 * size));
        }
    }

    // values

    fn imm(&mut self, value: u32) -> Value {
        self.b.ins().iconst(types::I32, value as i64)
    }

    fn imm8(&mut self, value: bool) -> Value {
        self.b.ins().iconst(types::I8, value as i64)
    }

    fn and_imm(&mut self, value: Value, mask: u32) -> Value {
        let mask = self.imm(mask);
        self.b.ins().band(value, mask)
    }

    fn add_imm(&mut self, value: Value, other: u32) -> Value {
        if other == 0 {
            return value;
        }
        let other = self.imm(other);
        self.b.ins().iadd(value, other)
    }

    fn shl(&mut self, value: Value, by: u32) -> Value {
        let by = self.imm(by);
        self.b.ins().ishl(value, by)
    }

    fn shr(&mut self, value: Value, by: u32) -> Value {
        let by = self.imm(by);
        self.b.ins().ushr(value, by)
    }

    fn sar(&mut self, value: Value, by: u32) -> Value {
        let by = self.imm(by);
        self.b.ins().sshr(value, by)
    }

    fn ror(&mut self, value: Value, by: u32) -> Value {
        let by = self.imm(by);
        self.b.ins().rotr(value, by)
    }

    /// a bit of a word as a flag
    fn bit(&mut self, value: Value, index: u32) -> Value {
        let moved = self.shr(value, index);
        let one = self.and_imm(moved, 1);
        self.b.ins().ireduce(types::I8, one)
    }

    fn reg(&mut self, index: u32) -> Value {
        if index == PC {
            return self.imm(self.addr.wrapping_add(if self.thumb { 4 } else { 8 }));
        }
        self.b.use_var(self.regs[index as usize])
    }

    fn set(&mut self, index: u32, value: Value) {
        debug_assert!(index < 15);
        self.regs_written |= 1 << index;
        self.b.def_var(self.regs[index as usize], value);
    }

    fn flag(&mut self, index: usize) -> Value {
        self.b.use_var(self.flags[index])
    }

    fn set_flag(&mut self, index: usize, value: Value) {
        self.compared = None;
        self.flag_changes += 1;
        self.flags_written |= 1 << index;
        self.b.def_var(self.flags[index], value);
    }

    fn set_nz(&mut self, value: Value) {
        let zero = self.imm(0);
        let negative = self.b.ins().icmp(IntCC::SignedLessThan, value, zero);
        let is_zero = self.b.ins().icmp(IntCC::Equal, value, zero);
        self.set_flag(N, negative);
        self.set_flag(Z, is_zero);
    }

    fn not(&mut self, flag: Value) -> Value {
        let one = self.imm8(true);
        self.b.ins().bxor(flag, one)
    }

    fn condition(&mut self, cond: u32) -> Value {
        if let Some((a, b)) = self.compared {
            let test = match cond {
                0x0 => Some(IntCC::Equal),
                0x1 => Some(IntCC::NotEqual),
                0x2 => Some(IntCC::UnsignedGreaterThanOrEqual),
                0x3 => Some(IntCC::UnsignedLessThan),
                0x8 => Some(IntCC::UnsignedGreaterThan),
                0x9 => Some(IntCC::UnsignedLessThanOrEqual),
                0xA => Some(IntCC::SignedGreaterThanOrEqual),
                0xB => Some(IntCC::SignedLessThan),
                0xC => Some(IntCC::SignedGreaterThan),
                0xD => Some(IntCC::SignedLessThanOrEqual),
                _ => None,
            };
            if let Some(test) = test {
                return self.b.ins().icmp(test, a, b);
            }
        }
        let holds = match cond >> 1 {
            0 => self.flag(Z),
            1 => self.flag(C),
            2 => self.flag(N),
            3 => self.flag(V),
            4 => {
                let (c, z) = (self.flag(C), self.flag(Z));
                let z = self.not(z);
                self.b.ins().band(c, z)
            }
            5 => {
                let (n, v) = (self.flag(N), self.flag(V));
                self.b.ins().icmp(IntCC::Equal, n, v)
            }
            6 => {
                let (n, v, z) = (self.flag(N), self.flag(V), self.flag(Z));
                let same = self.b.ins().icmp(IntCC::Equal, n, v);
                let z = self.not(z);
                self.b.ins().band(same, z)
            }
            _ => self.imm8(true),
        };
        if cond & 1 != 0 {
            self.not(holds)
        } else {
            holds
        }
    }

    // ways out

    fn exit_block(&mut self, kind: Way) -> Block {
        let block = self.b.create_block();
        self.b.set_cold_block(block);
        self.exits.push(Pending { block, kind, started: self.started, count: self.count });
        block
    }

    fn leave(&mut self, kind: Way) -> Done {
        let block = self.exit_block(kind);
        self.b.ins().jump(block, &[]);
        GONE
    }

    fn go_to(&mut self, target: u32) -> Done {
        if let Some(&head) = self.heads.get(&target) {
            self.b.ins().jump(head, &[]);
            return GONE;
        }
        let target = self.imm(target);
        self.leave(Way::To(target, None))
    }

    /// Cpu::branch
    fn branch(&mut self, target: Value) -> Done {
        let target = self.and_imm(target, if self.thumb { !1 } else { !3 });
        self.leave(Way::To(target, None))
    }

    /// Cpu::branch_exchange
    fn branch_exchange(&mut self, target: Value) -> Done {
        let thumb = self.bit(target, 0);
        let (half, word) = (self.imm(!1), self.imm(!3));
        let mask = self.b.ins().select(thumb, half, word);
        let target = self.b.ins().band(target, mask);
        self.leave(Way::To(target, Some(thumb)))
    }

    fn finish_exits(&mut self) {
        for Pending { block, kind, started, count } in std::mem::take(&mut self.exits) {
            self.b.switch_to_block(block);
            let count = self.b.ins().iconst(types::I64, count as i64);
            let cycles = self.b.ins().iadd(started, count);
            self.b.ins().store(self.core, cycles, self.cpu, offset_of!(Cpu, cycles) as i32);
            let why = match kind {
                Way::Interpreted(why) => why,
                Way::To(..) | Way::Svc(..) => {
                    let (regs, flags) = (self.regs_written, self.flags_written);
                    for index in (0..15).filter(|index| regs & 1 << index != 0) {
                        self.store_reg(index);
                    }
                    for index in (0..4).filter(|index| flags & 1 << index != 0) {
                        self.store_flag(index);
                    }
                    let (pc, why) = match kind {
                        Way::Svc(number, next) => {
                            let number = self.imm(number);
                            self.b.ins().store(MemFlagsData::trusted(), number, self.ctx, offset_of!(Context, svc) as i32);
                            (self.imm(next), raw::SVC)
                        }
                        Way::To(pc, thumb) => {
                            if let Some(thumb) = thumb {
                                let at = offset_of!(Cpu, cpsr) + offset_of!(Psr, thumb);
                                self.b.ins().store(self.core, thumb, self.cpu, at as i32);
                            }
                            (pc, raw::LEFT)
                        }
                        Way::Interpreted(_) => unreachable!(),
                    };
                    self.b.ins().store(self.core, pc, self.cpu, reg_offset(PC));
                    self.imm(why)
                }
            };
            self.b.ins().return_(&[why]);
        }
    }

    fn store_reg(&mut self, index: u32) {
        let value = self.b.use_var(self.regs[index as usize]);
        self.b.ins().store(self.core, value, self.cpu, reg_offset(index));
    }

    fn store_flag(&mut self, index: usize) {
        let value = self.b.use_var(self.flags[index]);
        self.b.ins().store(self.core, value, self.cpu, flag_offset(index));
    }

    /// has the interpreter run an instruction, leave has the region end after it wherever it goes
    fn interpret(&mut self, op: u32, leave: bool) -> bool {
        for index in 0..15 {
            self.store_reg(index);
        }
        for index in 0..4 {
            self.store_flag(index);
        }
        let (op, addr) = (self.imm(op), self.imm(self.addr));
        let result = self.call(self.helpers.interpret, 2, &[op, addr]).unwrap();
        self.compared = None;
        self.flag_changes += 1;
        let one = self.imm(1);
        if leave {
            let zero = self.imm(0);
            let exited = self.b.ins().icmp(IntCC::UnsignedGreaterThan, result, one);
            let why = self.b.ins().select(exited, one, zero);
            self.leave(Way::Interpreted(why));
            return true;
        }
        let on = self.b.create_block();
        let why = self.b.ins().isub(result, one);
        let out = self.exit_block(Way::Interpreted(why));
        self.b.ins().brif(result, out, &[], on, &[]);
        self.b.switch_to_block(on);
        self.load_core();
        false
    }

    // calls and memory

    fn call(&mut self, helper: usize, signature: usize, arguments: &[Value]) -> Option<Value> {
        let helper = self.b.ins().iconst(types::I64, helper as i64);
        let mut all = vec![self.ctx];
        all.extend_from_slice(arguments);
        let call = self.b.ins().call_indirect(self.signatures[signature], helper, &all);
        self.b.inst_results(call).first().copied()
    }

    /// the host page behind addr and the offset into it, and whether an access of len bytes there must go the slow way
    fn page(&mut self, table: Value, addr: Value, len: u32) -> (Value, Value) {
        let index = self.shr(addr, 12);
        let index = self.b.ins().uextend(types::I64, index);
        let three = self.b.ins().iconst(types::I64, 3);
        let scaled = self.b.ins().ishl(index, three);
        let entry = self.b.ins().iadd(table, scaled);
        let page = self.b.ins().load(types::I64, self.table, entry, 0);
        let null = self.b.ins().iconst(types::I64, 0);
        let mut slow = self.b.ins().icmp(IntCC::Equal, page, null);
        let offset = self.and_imm(addr, 0xFFF);
        if len > 1 {
            let last = self.imm(0x1000 - len);
            let crosses = self.b.ins().icmp(IntCC::UnsignedGreaterThan, offset, last);
            slow = self.b.ins().bor(slow, crosses);
        }
        let offset = self.b.ins().uextend(types::I64, offset);
        (slow, self.b.ins().iadd(page, offset))
    }

    /// reads count units of size bytes from addr on
    fn read_many(&mut self, addr: Value, size: u32, count: usize) -> Vec<Value> {
        let (slow, at) = self.page(self.read, addr, size * count as u32);
        let (fast, slowly, merge) = (self.b.create_block(), self.b.create_block(), self.b.create_block());
        let read = (0..count).map(|_| self.b.append_block_param(merge, types::I32)).collect();
        self.b.set_cold_block(slowly);
        self.b.ins().brif(slow, slowly, &[], fast, &[]);
        let ty = [types::I8, types::I16, types::I32][size.trailing_zeros() as usize];
        self.b.switch_to_block(fast);
        let values: Vec<BlockArg> = (0..count)
            .map(|index| {
                let value = self.b.ins().load(ty, self.guest, at, index as i32 * size as i32);
                self.widen(value, ty)
            })
            .map(Into::into)
            .collect();
        self.b.ins().jump(merge, &values);
        self.b.switch_to_block(slowly);
        let values: Vec<BlockArg> = (0..count as u32)
            .map(|index| {
                let addr = self.add_imm(addr, index * size);
                self.call(self.helpers.read[size.trailing_zeros() as usize], 0, &[addr]).unwrap()
            })
            .map(Into::into)
            .collect();
        self.b.ins().jump(merge, &values);
        self.b.switch_to_block(merge);
        read
    }

    fn widen(&mut self, value: Value, ty: Type) -> Value {
        if ty == types::I32 {
            value
        } else {
            self.b.ins().uextend(types::I32, value)
        }
    }

    fn read(&mut self, addr: Value, size: u32) -> Value {
        self.read_many(addr, size, 1)[0]
    }

    fn write_many(&mut self, addr: Value, size: u32, values: &[Value]) {
        let (slow, at) = self.page(self.write, addr, size * values.len() as u32);
        let (fast, slowly, merge) = (self.b.create_block(), self.b.create_block(), self.b.create_block());
        self.b.set_cold_block(slowly);
        self.b.ins().brif(slow, slowly, &[], fast, &[]);
        self.b.switch_to_block(fast);
        for (index, &value) in values.iter().enumerate() {
            let at_offset = index as i32 * size as i32;
            match size {
                1 => self.b.ins().istore8(self.guest, value, at, at_offset),
                2 => self.b.ins().istore16(self.guest, value, at, at_offset),
                _ => self.b.ins().store(self.guest, value, at, at_offset),
            };
        }
        self.b.ins().jump(merge, &[]);
        self.b.switch_to_block(slowly);
        for (index, &value) in values.iter().enumerate() {
            let addr = self.add_imm(addr, index as u32 * size);
            self.call(self.helpers.write[size.trailing_zeros() as usize], 1, &[addr, value]);
        }
        self.b.ins().jump(merge, &[]);
        self.b.switch_to_block(merge);
    }

    fn write(&mut self, addr: Value, size: u32, value: Value) {
        self.write_many(addr, size, &[value]);
    }

    fn sign(&mut self, value: Value, bits: u32) -> Value {
        let ty = if bits == 8 { types::I8 } else { types::I16 };
        let narrow = self.b.ins().ireduce(ty, value);
        self.b.ins().sextend(types::I32, narrow)
    }

    // arithmetic, results and the carry and overflow they make

    fn add_flags(&mut self, a: Value, b: Value) -> Value {
        let result = self.b.ins().iadd(a, b);
        let carry = self.b.ins().icmp(IntCC::UnsignedLessThan, result, a);
        let overflow = self.overflow(a, b, result, false);
        self.set_nz(result);
        self.set_flag(C, carry);
        self.set_flag(V, overflow);
        result
    }

    fn sub_flags(&mut self, a: Value, b: Value) -> Value {
        let result = self.b.ins().isub(a, b);
        let zero = self.imm(0);
        let negative = self.b.ins().icmp(IntCC::SignedLessThan, result, zero);
        let equal = self.b.ins().icmp(IntCC::Equal, a, b);
        let carry = self.b.ins().icmp(IntCC::UnsignedGreaterThanOrEqual, a, b);
        let overflow = self.overflow(a, b, result, true);
        self.set_flag(N, negative);
        self.set_flag(Z, equal);
        self.set_flag(C, carry);
        self.set_flag(V, overflow);
        self.compared = Some((a, b));
        result
    }

    fn overflow(&mut self, a: Value, b: Value, result: Value, subtract: bool) -> Value {
        let left = self.b.ins().bxor(a, result);
        let right = if subtract { self.b.ins().bxor(a, b) } else { self.b.ins().bxor(b, result) };
        let both = self.b.ins().band(left, right);
        self.bit(both, 31)
    }

    /// a + b + carry, subtracting is adding the complement
    fn adc(&mut self, a: Value, b: Value, set_flags: bool) -> Value {
        let carry = self.flag(C);
        let parts = [a, b].map(|part| self.b.ins().uextend(types::I64, part));
        let carry = self.b.ins().uextend(types::I64, carry);
        let sum = self.b.ins().iadd(parts[0], parts[1]);
        let sum = self.b.ins().iadd(sum, carry);
        let result = self.b.ins().ireduce(types::I32, sum);
        if set_flags {
            let thirty_two = self.b.ins().iconst(types::I64, 32);
            let high = self.b.ins().ushr(sum, thirty_two);
            let carry = self.b.ins().ireduce(types::I8, high);
            let overflow = self.overflow(a, b, result, false);
            self.set_nz(result);
            self.set_flag(C, carry);
            self.set_flag(V, overflow);
        }
        result
    }

    fn shift_by_immediate(&mut self, ty: u32, value: Value, amount: u32) -> (Value, Value) {
        match (ty, amount) {
            (0, 0) => (value, self.flag(C)),
            (0, _) => (self.shl(value, amount), self.bit(value, 32 - amount)),
            (1, 0) => (self.imm(0), self.bit(value, 31)),
            (1, _) => (self.shr(value, amount), self.bit(value, amount - 1)),
            (2, 0) => (self.sar(value, 31), self.bit(value, 31)),
            (2, _) => (self.sar(value, amount), self.bit(value, amount - 1)),
            (_, 0) => {
                let carry = self.flag(C);
                let carry = self.b.ins().uextend(types::I32, carry);
                let top = self.shl(carry, 31);
                let rest = self.shr(value, 1);
                (self.b.ins().bor(top, rest), self.bit(value, 0))
            }
            _ => (self.ror(value, amount), self.bit(value, amount - 1)),
        }
    }

    fn shift_by_register(&mut self, ty: u32, value: Value, amount: Value) -> (Value, Value) {
        let amount = self.and_imm(amount, 0xFF);
        let zero = self.imm(0);
        let none = self.b.ins().icmp(IntCC::Equal, amount, zero);
        let carry_in = self.flag(C);
        if ty == 3 {
            let result = self.b.ins().rotr(value, amount);
            let top = self.bit(result, 31);
            return (result, self.b.ins().select(none, carry_in, top));
        }
        // one spare bit past the end holds the carry, amounts past 63 give the same as 63
        let most = self.imm(63);
        let amount = self.b.ins().umin(amount, most);
        let wide = if ty == 2 { self.b.ins().sextend(types::I64, value) } else { self.b.ins().uextend(types::I64, value) };
        let one = self.b.ins().iconst(types::I64, 1);
        let (result, carry) = if ty == 0 {
            let moved = self.b.ins().ishl(wide, amount);
            let by = self.b.ins().iconst(types::I64, 32);
            (moved, self.b.ins().ushr(moved, by))
        } else {
            let doubled = self.b.ins().ishl(wide, one);
            let moved = if ty == 1 { self.b.ins().ushr(doubled, amount) } else { self.b.ins().sshr(doubled, amount) };
            (self.b.ins().ushr(moved, one), moved)
        };
        let result = self.b.ins().ireduce(types::I32, result);
        let carry = self.b.ins().band(carry, one);
        let carry = self.b.ins().ireduce(types::I8, carry);
        (result, self.b.ins().select(none, carry_in, carry))
    }

    // ARM

    fn arm(&mut self, op: u32) -> Done {
        if op >> 28 == 0xF {
            if op & 0xFE00_0000 == 0xFA00_0000 {
                let target = arm_target(op, self.addr).wrapping_add((bit(op, 24) as u32) << 1);
                let (link, target, thumb) = (self.imm(self.addr.wrapping_add(4)), self.imm(target & !1), self.imm8(true));
                self.set(LR, link);
                return self.leave(Way::To(target, Some(thumb)));
            }
            // the preload hints do nothing, CLREX sits among them
            let clears = op & 0xFFF0_00F0 == 0xF570_0010;
            return if matches!(bits(op, 25, 27), 0b010 | 0b011) && !clears { ON } else { None };
        }
        match bits(op, 25, 27) {
            0b000 if op & 0x90 == 0x90 => {
                if bits(op, 5, 6) != 0 {
                    self.extra(op)
                } else if bit(op, 24) {
                    if bit(op, 23) { self.exclusive(op) } else { None }
                } else {
                    self.multiply(op)
                }
            }
            0b000 | 0b001 if bits(op, 23, 24) == 0b10 && !bit(op, 20) => self.miscellaneous(op),
            0b000 | 0b001 => self.data_processing(op),
            0b010 => self.single(op),
            0b011 if bit(op, 4) => self.media(op),
            0b011 => self.single(op),
            0b100 => self.block_transfer(op),
            0b101 => {
                if bit(op, 24) {
                    let link = self.imm(self.addr.wrapping_add(4));
                    self.set(LR, link);
                }
                self.go_to(arm_target(op, self.addr))
            }
            0b110 => self.vfp_transfer(op),
            _ if bit(op, 24) => self.leave(Way::Svc(op & 0x00FF_FFFF, self.addr.wrapping_add(4))),
            _ if bit(op, 4) => self.coprocessor(op),
            _ => self.vfp_arithmetic(op),
        }
    }

    fn data_processing(&mut self, op: u32) -> Done {
        let opcode = bits(op, 21, 24);
        let set_flags = bit(op, 20);
        let compare = (0b1000..=0b1011).contains(&opcode);
        let (rn, rd) = (bits(op, 16, 19), bits(op, 12, 15));
        if set_flags && rd == PC && !compare {
            return None;
        }
        let by_register = !bit(op, 25) && bit(op, 4);
        let late = |t: &mut Self, index: u32| {
            if index == PC && by_register { t.imm(t.addr.wrapping_add(12)) } else { t.reg(index) }
        };
        let (operand, carry) = if bit(op, 25) {
            let rotate = bits(op, 8, 11) * 2;
            let value = (op & 0xFF).rotate_right(rotate);
            let carry = if rotate == 0 { self.flag(C) } else { self.imm8(value >> 31 != 0) };
            (self.imm(value), carry)
        } else {
            let value = late(self, op & 0xF);
            let ty = bits(op, 5, 6);
            if by_register {
                let amount = late(self, bits(op, 8, 11));
                self.shift_by_register(ty, value, amount)
            } else {
                self.shift_by_immediate(ty, value, bits(op, 7, 11))
            }
        };
        let a = late(self, rn);
        let arithmetic = match (opcode, set_flags) {
            (0b0010, false) => Some(self.b.ins().isub(a, operand)),
            (0b0010 | 0b1010, true) => Some(self.sub_flags(a, operand)),
            (0b0011, false) => Some(self.b.ins().isub(operand, a)),
            (0b0011, true) => Some(self.sub_flags(operand, a)),
            (0b0100, false) => Some(self.b.ins().iadd(a, operand)),
            (0b0100 | 0b1011, true) => Some(self.add_flags(a, operand)),
            (0b0101, _) => Some(self.adc(a, operand, set_flags)),
            (0b0110, _) => {
                let other = self.b.ins().bnot(operand);
                Some(self.adc(a, other, set_flags))
            }
            (0b0111, _) => {
                let other = self.b.ins().bnot(a);
                Some(self.adc(operand, other, set_flags))
            }
            _ => None,
        };
        let result = arithmetic.unwrap_or_else(|| {
            let result = match opcode {
                0b0000 | 0b1000 => self.b.ins().band(a, operand),
                0b0001 | 0b1001 => self.b.ins().bxor(a, operand),
                0b1100 => self.b.ins().bor(a, operand),
                0b1101 => operand,
                0b1110 => self.b.ins().band_not(a, operand),
                _ => self.b.ins().bnot(operand),
            };
            if set_flags {
                self.set_nz(result);
                self.set_flag(C, carry);
            }
            result
        });
        if compare {
            return ON;
        }
        if rd == PC {
            return self.branch(result);
        }
        self.set(rd, result);
        ON
    }

    fn miscellaneous(&mut self, op: u32) -> Done {
        if bit(op, 25) {
            return None;
        }
        let rm = op & 0xF;
        match (bits(op, 4, 7), bits(op, 21, 22)) {
            (0b0001, 0b11) if bits(op, 12, 15) != PC => {
                let value = self.reg(rm);
                let zeros = self.b.ins().clz(value);
                self.set(bits(op, 12, 15), zeros);
                ON
            }
            (0b0001, _) | (0b0011, _) => {
                let target = self.reg(rm);
                if bits(op, 4, 7) == 0b0011 {
                    let link = self.imm(self.addr.wrapping_add(4));
                    self.set(LR, link);
                }
                self.branch_exchange(target)
            }
            (n, kind) if n & 0b1001 == 0b1000 => self.halfword_multiply(op, kind),
            _ => None,
        }
    }

    fn halfword_multiply(&mut self, op: u32, kind: u32) -> Done {
        let (rd, rn, rs, rm) = (bits(op, 16, 19), bits(op, 12, 15), bits(op, 8, 11), op & 0xF);
        if [rd, rn, rs, rm].contains(&PC) && kind != 0b11 || rd == PC || kind == 0b10 {
            return None;
        }
        let (x, y) = (bit(op, 5), bit(op, 6));
        let half = |t: &mut Self, index: u32, top: bool| {
            let value = t.reg(index);
            if top { t.sar(value, 16) } else { t.sign(value, 16) }
        };
        let right = half(self, rs, y);
        let product = if kind == 0b01 {
            let left = self.reg(rm);
            let [left, right] = [left, right].map(|v| self.b.ins().sextend(types::I64, v));
            let product = self.b.ins().imul(left, right);
            let sixteen = self.b.ins().iconst(types::I64, 16);
            let top = self.b.ins().sshr(product, sixteen);
            self.b.ins().ireduce(types::I32, top)
        } else {
            let left = half(self, rm, x);
            self.b.ins().imul(left, right)
        };
        let accumulate = kind == 0b00 || (kind == 0b01 && !x);
        if !accumulate {
            self.set(rd, product);
            return ON;
        }
        // neither product goes past 32 bits, only the sum can
        let with = self.reg(rn);
        let sum = self.b.ins().iadd(product, with);
        let overflow = self.overflow(product, with, sum, false);
        self.sticky(overflow);
        self.set(rd, sum);
        ON
    }

    /// ors a flag into Q
    fn sticky(&mut self, saturated: Value) {
        let at = (offset_of!(Cpu, cpsr) + offset_of!(Psr, q)) as i32;
        let old = self.b.ins().load(types::I8, self.core, self.cpu, at);
        let new = self.b.ins().bor(old, saturated);
        self.b.ins().store(self.core, new, self.cpu, at);
    }

    fn multiply(&mut self, op: u32) -> Done {
        let (high, low, rs, rm) = (bits(op, 16, 19), bits(op, 12, 15), bits(op, 8, 11), op & 0xF);
        let kind = bits(op, 21, 23);
        let set_flags = bit(op, 20);
        if high == PC || (kind != 0 && low == PC) || kind == 0b011 {
            return None;
        }
        let (a, b) = (self.reg(rm), self.reg(rs));
        if kind < 2 {
            let mut result = self.b.ins().imul(a, b);
            if kind == 1 {
                let with = self.reg(low);
                result = self.b.ins().iadd(result, with);
            }
            self.set(high, result);
            if set_flags {
                self.set_nz(result);
            }
            return ON;
        }
        let signed = kind & 0b010 != 0 && kind != 0b010;
        let [a, b] = [a, b].map(|v| if signed { self.b.ins().sextend(types::I64, v) } else { self.b.ins().uextend(types::I64, v) });
        let mut result = self.b.ins().imul(a, b);
        if kind == 0b010 {
            for index in [low, high] {
                let with = self.reg(index);
                let with = self.b.ins().uextend(types::I64, with);
                result = self.b.ins().iadd(result, with);
            }
        } else if kind & 1 != 0 {
            let (low, high) = (self.reg(low), self.reg(high));
            let by = self.b.ins().iconst(types::I64, 32);
            let [low, high] = [low, high].map(|v| self.b.ins().uextend(types::I64, v));
            let high = self.b.ins().ishl(high, by);
            let with = self.b.ins().bor(high, low);
            result = self.b.ins().iadd(result, with);
        }
        let bottom = self.b.ins().ireduce(types::I32, result);
        let by = self.b.ins().iconst(types::I64, 32);
        let top = self.b.ins().ushr(result, by);
        let top = self.b.ins().ireduce(types::I32, top);
        self.set(low, bottom);
        self.set(high, top);
        if set_flags && kind != 0b010 {
            let zero = self.b.ins().iconst(types::I64, 0);
            let negative = self.b.ins().icmp(IntCC::SignedLessThan, result, zero);
            let is_zero = self.b.ins().icmp(IntCC::Equal, result, zero);
            self.set_flag(N, negative);
            self.set_flag(Z, is_zero);
        }
        ON
    }

    /// base plus or minus offset, the addr to use and the one to write back if it is
    fn addressing(&mut self, op: u32, offset: Value) -> (Value, Option<Value>) {
        let base = self.reg(bits(op, 16, 19));
        let moved = if bit(op, 23) { self.b.ins().iadd(base, offset) } else { self.b.ins().isub(base, offset) };
        let pre = bit(op, 24);
        (if pre { moved } else { base }, (!pre || bit(op, 21)).then_some(moved))
    }

    fn single(&mut self, op: u32) -> Done {
        let (rn, rd) = (bits(op, 16, 19), bits(op, 12, 15));
        let (byte, load) = (bit(op, 22), bit(op, 20));
        if rn == PC && (!bit(op, 24) || bit(op, 21)) {
            return None;
        }
        let offset = if bit(op, 25) {
            let value = self.reg(op & 0xF);
            self.shift_by_immediate(bits(op, 5, 6), value, bits(op, 7, 11)).0
        } else {
            self.imm(op & 0xFFF)
        };
        let (addr, back) = self.addressing(op, offset);
        let size = if byte { 1 } else { 4 };
        if load {
            let value = self.read(addr, size);
            if let Some(back) = back {
                self.set(rn, back);
            }
            if rd == PC {
                return self.branch_exchange(value);
            }
            self.set(rd, value);
        } else {
            let value = if rd == PC { self.imm(self.addr.wrapping_add(12)) } else { self.reg(rd) };
            self.write(addr, size, value);
            if let Some(back) = back {
                self.set(rn, back);
            }
        }
        ON
    }

    fn extra(&mut self, op: u32) -> Done {
        let (rn, rd) = (bits(op, 16, 19), bits(op, 12, 15));
        if (rn == PC && (!bit(op, 24) || bit(op, 21))) || rd == PC || (rd == LR && !bit(op, 20) && bit(op, 6)) {
            return None;
        }
        let offset = if bit(op, 22) { self.imm(bits(op, 8, 11) << 4 | (op & 0xF)) } else { self.reg(op & 0xF) };
        let (addr, back) = self.addressing(op, offset);
        let mut loaded = [None; 2];
        match (bits(op, 5, 6), bit(op, 20)) {
            (0b01, false) => {
                let value = self.reg(rd);
                self.write(addr, 2, value);
            }
            (0b11, false) => {
                let values = [self.reg(rd), self.reg(rd + 1)];
                self.write_many(addr, 4, &values);
            }
            (0b10, false) => {
                let values = self.read_many(addr, 4, 2);
                loaded = [Some(values[0]), Some(values[1])];
            }
            (0b01, true) => loaded[0] = Some(self.read(addr, 2)),
            (kind, _) => {
                let size = if kind == 0b10 { 1 } else { 2 };
                let value = self.read(addr, size);
                loaded[0] = Some(self.sign(value, size * 8));
            }
        }
        if let Some(back) = back {
            self.set(rn, back);
        }
        for (index, value) in loaded.into_iter().enumerate() {
            if let Some(value) = value {
                self.set(rd + index as u32, value);
            }
        }
        ON
    }

    fn block_transfer(&mut self, op: u32) -> Done {
        let rn = bits(op, 16, 19);
        let (pre, add, writeback, load) = (bit(op, 24), bit(op, 23), bit(op, 21), bit(op, 20));
        let list = op & 0xFFFF;
        if bit(op, 22) || rn == PC || list == 0 {
            return None;
        }
        let span = list.count_ones() * 4;
        let base = self.reg(rn);
        let lowest = match (add, pre) {
            (true, true) => 4,
            (true, false) => 0,
            (false, true) => span.wrapping_neg(),
            (false, false) => 4u32.wrapping_sub(span),
        };
        let addr = self.add_imm(base, lowest);
        let last = self.add_imm(base, if add { span } else { span.wrapping_neg() });
        let listed = (0..16).filter(|index| list & 1 << index != 0);
        if load {
            let values = self.read_many(addr, 4, list.count_ones() as usize);
            if writeback && list & 1 << rn == 0 {
                self.set(rn, last);
            }
            for (index, value) in listed.zip(values) {
                if index == PC {
                    return self.branch_exchange(value);
                }
                self.set(index, value);
            }
        } else {
            let values: Vec<Value> = listed
                .map(|index| {
                    if index == PC {
                        self.imm(self.addr.wrapping_add(12))
                    } else if index == rn && writeback && list & ((1 << rn) - 1) != 0 {
                        last
                    } else {
                        self.reg(index)
                    }
                })
                .collect();
            self.write_many(addr, 4, &values);
            if writeback {
                self.set(rn, last);
            }
        }
        ON
    }

    /// LDREX and STREX, the word forms
    fn exclusive(&mut self, op: u32) -> Done {
        let (rn, rd, rm) = (bits(op, 16, 19), bits(op, 12, 15), op & 0xF);
        if bits(op, 21, 22) != 0 || rn == PC || rd == PC || rm == PC && !bit(op, 20) {
            return None;
        }
        let addr = self.reg(rn);
        if bit(op, 20) {
            self.call(self.helpers.exclusive_load, 3, &[addr]);
            let value = self.read(addr, 4);
            self.set(rd, value);
            return ON;
        }
        let value = self.reg(rm);
        let held = self.call(self.helpers.exclusive_store, 0, &[addr]).unwrap();
        let (store, merge) = (self.b.create_block(), self.b.create_block());
        self.b.ins().brif(held, store, &[], merge, &[]);
        self.b.switch_to_block(store);
        self.write(addr, 4, value);
        self.b.ins().jump(merge, &[]);
        self.b.switch_to_block(merge);
        let one = self.imm(1);
        let failed = self.b.ins().bxor(held, one);
        self.set(rd, failed);
        ON
    }

    fn media(&mut self, op: u32) -> Done {
        let (op1, op2) = (bits(op, 20, 24), bits(op, 5, 7));
        let rd = bits(op, 12, 15);
        if op1 >> 3 != 0b01 || rd == PC {
            return None;
        }
        let rm = self.reg(op & 0xF);
        let value = match (op1 & 0b111, op2) {
            (0b011, 0b001) => self.b.ins().bswap(rm),
            (0b011, 0b101) => {
                let swapped = self.b.ins().bswap(rm);
                self.ror(swapped, 16)
            }
            (0b111, 0b101) => {
                let swapped = self.b.ins().bswap(rm);
                self.sar(swapped, 16)
            }
            (0b000, 0b000 | 0b010 | 0b100 | 0b110) => {
                let a = self.reg(bits(op, 16, 19));
                let shift = bits(op, 7, 11);
                if bit(op, 6) {
                    let low = self.sar(rm, if shift == 0 { 31 } else { shift });
                    let (low, high) = (self.and_imm(low, 0xFFFF), self.and_imm(a, 0xFFFF_0000));
                    self.b.ins().bor(low, high)
                } else {
                    let high = self.shl(rm, shift);
                    let (low, high) = (self.and_imm(a, 0xFFFF), self.and_imm(high, 0xFFFF_0000));
                    self.b.ins().bor(low, high)
                }
            }
            (kind @ (0b010 | 0b011 | 0b110 | 0b111), 0b011) => {
                let rotated = self.ror(rm, bits(op, 10, 11) * 8);
                let value = match kind {
                    0b010 => self.sign(rotated, 8),
                    0b011 => self.sign(rotated, 16),
                    0b110 => self.and_imm(rotated, 0xFF),
                    _ => self.and_imm(rotated, 0xFFFF),
                };
                let rn = bits(op, 16, 19);
                if rn == PC {
                    value
                } else {
                    let with = self.reg(rn);
                    self.b.ins().iadd(with, value)
                }
            }
            (kind, o) if o & 1 == 0 && kind & 0b010 != 0 => {
                let unsigned = kind & 0b100 != 0;
                let width = bits(op, 16, 20) + !unsigned as u32;
                let shift = bits(op, 7, 11);
                let shifted = if bit(op, 6) { self.sar(rm, if shift == 0 { 31 } else { shift }) } else { self.shl(rm, shift) };
                let (most, least) = if unsigned { ((1i64 << width) - 1, 0) } else { ((1i64 << (width - 1)) - 1, -(1i64 << (width - 1))) };
                let (most, least) = (self.imm(most as u32), self.imm(least as u32));
                let low = self.b.ins().smax(shifted, least);
                let value = self.b.ins().smin(low, most);
                let saturated = self.b.ins().icmp(IntCC::NotEqual, value, shifted);
                self.sticky(saturated);
                value
            }
            _ => return None,
        };
        self.set(rd, value);
        ON
    }

    fn coprocessor(&mut self, op: u32) -> Done {
        let (rd, crn, crm) = (bits(op, 12, 15), bits(op, 16, 19), op & 0xF);
        let (opc1, opc2, load) = (bits(op, 21, 23), bits(op, 5, 7), bit(op, 20));
        match bits(op, 8, 11) {
            15 if load && (opc1, crn, crm, opc2) == (0, 13, 0, 3) && rd != PC => {
                let at = offset_of!(Cpu, cp15) + offset_of!(crate::Cp15, thread_id_ro);
                let value = self.b.ins().load(types::I32, self.core, self.cpu, at as i32);
                self.set(rd, value);
                ON
            }
            // the barriers and data cache maintenance do nothing
            15 if !load && opc1 == 0 && crn == 7 && crm == 10 => ON,
            10 | 11 if opc1 == 7 && load && crn == 1 => {
                let fpscr = self.load_fpscr();
                if rd == PC {
                    for (flag, index) in [(N, 31), (Z, 30), (C, 29), (V, 28)] {
                        let value = self.bit(fpscr, index);
                        self.set_flag(flag, value);
                    }
                } else {
                    self.set(rd, fpscr);
                }
                ON
            }
            10 | 11 if opc1 == 0 && rd != PC => {
                let single = crn << 1 | bit(op, 7) as u32;
                if load {
                    let value = self.load_vfp(types::I32, single);
                    self.set(rd, value);
                } else {
                    let value = self.reg(rd);
                    self.store_vfp(value, single);
                }
                ON
            }
            _ => None,
        }
    }

    // VFP, its registers stay in the core

    fn load_fpscr(&mut self) -> Value {
        let at = offset_of!(Cpu, vfp) + offset_of!(Vfp, fpscr);
        self.b.ins().load(types::I32, self.core, self.cpu, at as i32)
    }

    fn load_vfp(&mut self, ty: Type, single: u32) -> Value {
        self.b.ins().load(ty, self.core, self.cpu, vfp_offset(single))
    }

    fn store_vfp(&mut self, value: Value, single: u32) {
        self.b.ins().store(self.core, value, self.cpu, vfp_offset(single));
    }

    fn vfp_transfer(&mut self, op: u32) -> Done {
        let double = match bits(op, 8, 11) {
            10 => false,
            11 => true,
            _ => return None,
        };
        let load = bit(op, 20);
        if bits(op, 21, 27) == 0b110_0010 {
            let (rt, rt2) = (bits(op, 12, 15), bits(op, 16, 19));
            if rt == PC || rt2 == PC {
                return None;
            }
            let first = if double { ((bit(op, 5) as u32) << 4 | (op & 0xF)) * 2 } else { (op & 0xF) << 1 | bit(op, 5) as u32 };
            for (index, reg) in [rt, rt2].into_iter().enumerate() {
                if load {
                    let value = self.load_vfp(types::I32, first + index as u32);
                    self.set(reg, value);
                } else {
                    let value = self.reg(reg);
                    self.store_vfp(value, first + index as u32);
                }
            }
            return ON;
        }
        let (pre, add, writeback) = (bit(op, 24), bit(op, 23), bit(op, 21));
        let rn = bits(op, 16, 19);
        if rn == PC && writeback {
            return None;
        }
        let one = pre && !writeback;
        let words = if one { 1 + double as u32 } else if double { (op & 0xFF) & !1 } else { op & 0xFF };
        let vd = bits(op, 12, 15);
        let first = if double { ((bit(op, 22) as u32) << 4 | vd) * 2 } else { vd << 1 | bit(op, 22) as u32 };
        if words == 0 || words > 32 {
            return None;
        }
        let offset = (op & 0xFF) * 4;
        let base = self.reg(rn);
        let moved = self.add_imm(base, if add { offset } else { offset.wrapping_neg() });
        let addr = if one || !add { moved } else { base };
        if load {
            let values = self.read_many(addr, 4, words as usize);
            for (index, value) in values.into_iter().enumerate() {
                self.store_vfp(value, first + index as u32);
            }
        } else {
            let values: Vec<Value> = (0..words).map(|index| self.load_vfp(types::I32, first + index)).collect();
            self.write_many(addr, 4, &values);
        }
        if writeback {
            self.set(rn, moved);
        }
        ON
    }

    /// writes an arithmetic result, flushing subnormals if the mode says so
    fn store_result(&mut self, value: Value, single: u32, double: bool) {
        let (ty, magnitude, least, infinity, nan) = if double {
            (types::I64, i64::MAX, 1i64 << 52, 0x7FF0_0000_0000_0000, 0x7FF8_0000_0000_0000)
        } else {
            (types::I32, 0x7FFF_FFFF, 1 << 23, 0x7F80_0000, 0x7FC0_0000)
        };
        let bits = self.b.ins().bitcast(ty, MemFlagsData::new(), value);
        let mask = self.b.ins().iconst(ty, magnitude);
        let size = self.b.ins().band(bits, mask);
        let [least, infinity, nan] = [least, infinity, nan].map(|v| self.b.ins().iconst(ty, v));
        let is_nan = self.b.ins().icmp(IntCC::UnsignedGreaterThan, size, infinity);
        let bits = self.b.ins().select(is_nan, nan, bits);
        if self.mode & FLUSH == 0 {
            return self.store_vfp(bits, single);
        }
        let tiny = self.b.ins().icmp(IntCC::UnsignedLessThan, size, least);
        // what's left of a zero is itself
        let signed_zero = self.b.ins().bxor(bits, size);
        let value = self.b.ins().select(tiny, signed_zero, bits);
        self.store_vfp(value, single);
    }

    fn vfp_arithmetic(&mut self, op: u32) -> Done {
        let double = match bits(op, 8, 11) {
            10 => false,
            11 => true,
            _ => return None,
        };
        let number = |field: u32, extra: bool| if double { (extra as u32) << 4 | field } else { field << 1 | extra as u32 };
        let rd = number(bits(op, 12, 15), bit(op, 22));
        let rn = number(bits(op, 16, 19), bit(op, 7));
        let rm = number(op & 0xF, bit(op, 5));
        let ty = if double { types::F64 } else { types::F32 };
        let raw = if double { types::I64 } else { types::I32 };
        let scale = 1 + double as u32;
        let negate = bit(op, 6);
        let kind = match (bits(op, 20, 23) & 0b1011, negate) {
            (kind @ 0b0000..=0b0011, _) => kind,
            (0b1000, false) => 0b1000,
            (0b1011, true) => match (bits(op, 16, 19), bit(op, 7)) {
                (0b0000 | 0b0001, _) => 0b1011,
                (kind @ (0b0100 | 0b0101), _) => {
                    let a = self.load_vfp(ty, rd * scale);
                    let b = if kind == 0b0100 {
                        self.load_vfp(ty, rm * scale)
                    } else if double {
                        self.b.ins().f64const(0.0)
                    } else {
                        self.b.ins().f32const(0.0)
                    };
                    let tests = [(FloatCC::LessThan, 31), (FloatCC::Equal, 30), (FloatCC::UnorderedOrGreaterThanOrEqual, 29), (FloatCC::Unordered, 28)];
                    let old = self.load_fpscr();
                    let mut new = self.and_imm(old, 0x0FFF_FFFF);
                    for (test, index) in tests {
                        let holds = self.b.ins().fcmp(test, a, b);
                        let holds = self.b.ins().uextend(types::I32, holds);
                        let moved = self.shl(holds, index);
                        new = self.b.ins().bor(new, moved);
                    }
                    let at = offset_of!(Cpu, vfp) + offset_of!(Vfp, fpscr);
                    self.b.ins().store(self.core, new, self.cpu, at as i32);
                    return ON;
                }
                (0b0111, true) => {
                    if double {
                        let value = self.load_vfp(types::F64, rm * 2);
                        let value = self.b.ins().fdemote(types::F32, value);
                        self.store_result(value, bits(op, 12, 15) << 1 | bit(op, 22) as u32, false);
                    } else {
                        let value = self.load_vfp(types::F32, rm);
                        let value = self.b.ins().fpromote(types::F64, value);
                        self.store_result(value, ((bit(op, 22) as u32) << 4 | bits(op, 12, 15)) * 2, true);
                    }
                    return ON;
                }
                (0b1000, signed) => {
                    let value = self.load_vfp(types::I32, (op & 0xF) << 1 | bit(op, 5) as u32);
                    let wide = if signed { self.b.ins().sextend(types::I64, value) } else { self.b.ins().uextend(types::I64, value) };
                    let value = self.b.ins().fcvt_from_sint(ty, wide);
                    self.store_vfp(value, rd * scale);
                    return ON;
                }
                (kind @ (0b1100 | 0b1101), true) => {
                    let value = self.load_vfp(ty, rm * scale);
                    let value = if kind == 0b1101 {
                        self.b.ins().fcvt_to_sint_sat(types::I32, value)
                    } else {
                        self.b.ins().fcvt_to_uint_sat(types::I32, value)
                    };
                    self.store_vfp(value, bits(op, 12, 15) << 1 | bit(op, 22) as u32);
                    return ON;
                }
                _ => return None,
            },
            _ => return None,
        };
        // the short vectors, registers step within their bank and a first bank destination means one scalar operation
        let bank = if double { 4 } else { 8 };
        let count = if rd & 31 < bank { 1 } else { bits(self.mode, 16, 18) + 1 };
        let stride = if bits(self.mode, 20, 21) == 0b11 { 2 } else { 1 };
        let step = |register: u32, index: u32| (register & !(bank - 1)) | ((register + index * stride) & (bank - 1));
        for index in 0..count {
            let d = step(rd, index) * scale;
            let n = step(rn, index) * scale;
            let m = (if rm < bank { rm } else { step(rm, index) }) * scale;
            if kind == 0b1011 {
                if bit(op, 16) && bit(op, 7) {
                    let value = self.load_vfp(ty, m);
                    let root = self.b.ins().sqrt(value);
                    self.store_result(root, d, double);
                    continue;
                }
                let value = self.load_vfp(raw, m);
                let sign = self.b.ins().iconst(raw, if double { i64::MIN } else { 0x8000_0000 });
                let value = match (bit(op, 16), bit(op, 7)) {
                    (false, false) => value,
                    (false, true) => self.b.ins().band_not(value, sign),
                    _ => self.b.ins().bxor(value, sign),
                };
                self.store_vfp(value, d);
                continue;
            }
            let (a, b) = (self.load_vfp(ty, n), self.load_vfp(ty, m));
            let result = match kind {
                0b0011 if negate => self.b.ins().fsub(a, b),
                0b0011 => self.b.ins().fadd(a, b),
                0b1000 => self.b.ins().fdiv(a, b),
                _ => {
                    let product = self.b.ins().fmul(a, b);
                    match (kind, negate) {
                        (0b0010, false) => product,
                        (0b0010, true) => self.b.ins().fneg(product),
                        _ => {
                            let mut with = self.load_vfp(ty, d);
                            if kind == 0b0001 {
                                with = self.b.ins().fneg(with);
                            }
                            // VMLA adds, VMLS and VNMLA subtract, VNMLS adds
                            if negate { self.b.ins().fsub(with, product) } else { self.b.ins().fadd(with, product) }
                        }
                    }
                }
            };
            self.store_result(result, d, double);
        }
        ON
    }

    // Thumb

    fn thumb(&mut self, op: u32) -> Done {
        let (rd, rs) = (op & 7, bits(op, 3, 5));
        let high = bits(op, 8, 10);
        match op >> 11 {
            0b00011 => {
                let a = self.reg(rs);
                let b = if bit(op, 10) { self.imm(bits(op, 6, 8)) } else { self.reg(bits(op, 6, 8)) };
                let result = if bit(op, 9) { self.sub_flags(a, b) } else { self.add_flags(a, b) };
                self.set(rd, result);
            }
            ty @ 0b00000..=0b00010 => {
                let value = self.reg(rs);
                let (result, carry) = self.shift_by_immediate(ty, value, bits(op, 6, 10));
                self.set(rd, result);
                self.set_nz(result);
                self.set_flag(C, carry);
            }
            0b00100 => {
                let value = self.imm(op & 0xFF);
                self.set(high, value);
                self.set_nz(value);
            }
            kind @ 0b00101..=0b00111 => {
                let (a, b) = (self.reg(high), self.imm(op & 0xFF));
                let result = if kind == 0b00110 { self.add_flags(a, b) } else { self.sub_flags(a, b) };
                if kind != 0b00101 {
                    self.set(high, result);
                }
            }
            0b01000 if !bit(op, 10) => self.thumb_alu(op, rd, rs),
            0b01000 => {
                let (rd, rs) = (rd | (op >> 4 & 8), bits(op, 3, 6));
                let source = self.reg(rs);
                match bits(op, 8, 9) {
                    0b01 => {
                        let a = self.reg(rd);
                        self.sub_flags(a, source);
                    }
                    0b11 => {
                        if bit(op, 7) {
                            let link = self.imm(self.addr.wrapping_add(2) | 1);
                            self.set(LR, link);
                        }
                        return self.branch_exchange(source);
                    }
                    kind => {
                        let result = if kind == 0 {
                            let a = self.reg(rd);
                            self.b.ins().iadd(a, source)
                        } else {
                            source
                        };
                        if rd == PC {
                            return self.branch(result);
                        }
                        self.set(rd, result);
                    }
                }
            }
            0b01001 => {
                let addr = self.imm((self.addr.wrapping_add(4) & !3).wrapping_add((op & 0xFF) * 4));
                let value = self.read(addr, 4);
                self.set(high, value);
            }
            0b01010 | 0b01011 => {
                let (a, b) = (self.reg(rs), self.reg(bits(op, 6, 8)));
                let addr = self.b.ins().iadd(a, b);
                let value = match bits(op, 9, 11) {
                    0b000 | 0b001 | 0b010 => {
                        let value = self.reg(rd);
                        self.write(addr, [4, 2, 1][bits(op, 9, 11) as usize], value);
                        return ON;
                    }
                    0b011 => {
                        let value = self.read(addr, 1);
                        self.sign(value, 8)
                    }
                    0b100 => self.read(addr, 4),
                    0b101 => self.read(addr, 2),
                    0b110 => self.read(addr, 1),
                    _ => {
                        let value = self.read(addr, 2);
                        self.sign(value, 16)
                    }
                };
                self.set(rd, value);
            }
            kind @ (0b01100..=0b01111 | 0b10000 | 0b10001) => {
                let size = match kind >> 1 {
                    0b0110 => 4,
                    0b0111 => 1,
                    _ => 2,
                };
                let base = self.reg(rs);
                let addr = self.add_imm(base, bits(op, 6, 10) * size);
                self.thumb_move(addr, size, rd, kind & 1 != 0);
            }
            kind @ (0b10010 | 0b10011) => {
                let base = self.reg(SP);
                let addr = self.add_imm(base, (op & 0xFF) * 4);
                self.thumb_move(addr, 4, high, kind & 1 != 0);
            }
            0b10100 => {
                let value = self.imm((self.addr.wrapping_add(4) & !3).wrapping_add((op & 0xFF) * 4));
                self.set(high, value);
            }
            0b10101 => {
                let base = self.reg(SP);
                let value = self.add_imm(base, (op & 0xFF) * 4);
                self.set(high, value);
            }
            0b10110 | 0b10111 => return self.thumb_miscellaneous(op, rd, rs),
            kind @ (0b11000 | 0b11001) => {
                let list = op & 0xFF;
                if list == 0 {
                    return None;
                }
                let base = self.reg(high);
                let last = self.add_imm(base, list.count_ones() * 4);
                let listed = (0..8).filter(|index| list & 1 << index != 0);
                if kind & 1 != 0 {
                    let values = self.read_many(base, 4, list.count_ones() as usize);
                    self.set(high, last);
                    for (index, value) in listed.zip(values) {
                        self.set(index, value);
                    }
                } else {
                    let values: Vec<Value> = listed.map(|index| self.reg(index)).collect();
                    self.write_many(base, 4, &values);
                    self.set(high, last);
                }
            }
            0b11010 | 0b11011 => {
                let cond = bits(op, 8, 11);
                if cond == 0xF {
                    return self.leave(Way::Svc(op & 0xFF, self.addr.wrapping_add(2)));
                }
                if cond == 0xE {
                    return None;
                }
                let holds = self.condition(cond);
                let (taken, on) = (self.b.create_block(), self.b.create_block());
                self.b.ins().brif(holds, taken, &[], on, &[]);
                self.b.switch_to_block(taken);
                if let Flow::Branch(target) = flow(op, self.addr, true) {
                    self.go_to(target);
                }
                self.b.switch_to_block(on);
            }
            0b11100 => {
                if let Flow::Jump(target) = flow(op, self.addr, true) {
                    return self.go_to(target);
                }
            }
            0b11110 => {
                let link = self.imm(self.addr.wrapping_add(4).wrapping_add((sign_extend(op & 0x7FF, 11) << 12) as u32));
                self.set(LR, link);
            }
            kind => {
                let base = self.reg(LR);
                let target = self.add_imm(base, (op & 0x7FF) << 1);
                let link = self.imm(self.addr.wrapping_add(2) | 1);
                self.set(LR, link);
                if kind == 0b11101 {
                    let (target, thumb) = (self.and_imm(target, !3), self.imm8(false));
                    return self.leave(Way::To(target, Some(thumb)));
                }
                return self.branch(target);
            }
        }
        ON
    }

    fn thumb_move(&mut self, addr: Value, size: u32, rd: u32, load: bool) {
        if load {
            let value = self.read(addr, size);
            self.set(rd, value);
        } else {
            let value = self.reg(rd);
            self.write(addr, size, value);
        }
    }

    fn thumb_alu(&mut self, op: u32, rd: u32, rs: u32) {
        let (a, b) = (self.reg(rd), self.reg(rs));
        let kind = bits(op, 6, 9);
        let result = match kind {
            0x0 | 0x8 => self.b.ins().band(a, b),
            0x1 => self.b.ins().bxor(a, b),
            0x2 | 0x3 | 0x4 | 0x7 => {
                let (result, carry) = self.shift_by_register(if kind == 7 { 3 } else { kind - 2 }, a, b);
                self.set_flag(C, carry);
                result
            }
            0x5 | 0x6 => {
                let b = if kind == 6 { self.b.ins().bnot(b) } else { b };
                let result = self.adc(a, b, true);
                return self.set(rd, result);
            }
            0x9 => {
                let zero = self.imm(0);
                let result = self.sub_flags(zero, b);
                return self.set(rd, result);
            }
            0xA => {
                self.sub_flags(a, b);
                return;
            }
            0xB => {
                self.add_flags(a, b);
                return;
            }
            0xC => self.b.ins().bor(a, b),
            0xD => self.b.ins().imul(a, b),
            0xE => self.b.ins().band_not(a, b),
            _ => self.b.ins().bnot(b),
        };
        self.set_nz(result);
        if kind != 0x8 {
            self.set(rd, result);
        }
    }

    fn thumb_miscellaneous(&mut self, op: u32, rd: u32, rs: u32) -> Done {
        match bits(op, 8, 11) {
            0b0000 => {
                let offset = (op & 0x7F) * 4;
                let base = self.reg(SP);
                let value = self.add_imm(base, if bit(op, 7) { offset.wrapping_neg() } else { offset });
                self.set(SP, value);
            }
            0b0010 => {
                let value = self.reg(rs);
                let value = match bits(op, 6, 7) {
                    0b00 => self.sign(value, 16),
                    0b01 => self.sign(value, 8),
                    0b10 => self.and_imm(value, 0xFFFF),
                    _ => self.and_imm(value, 0xFF),
                };
                self.set(rd, value);
            }
            0b0100 | 0b0101 => {
                let mut values: Vec<Value> = (0..8).filter(|index| op & 1 << index != 0).map(|index| self.reg(index)).collect();
                if bit(op, 8) {
                    values.push(self.reg(LR));
                }
                if values.is_empty() {
                    return ON;
                }
                let base = self.reg(SP);
                let start = self.add_imm(base, (values.len() as u32 * 4).wrapping_neg());
                self.write_many(start, 4, &values);
                self.set(SP, start);
            }
            0b1100 | 0b1101 => {
                let count = (op & 0x1FF).count_ones();
                if count == 0 {
                    return ON;
                }
                let base = self.reg(SP);
                let values = self.read_many(base, 4, count as usize);
                let last = self.add_imm(base, count * 4);
                self.set(SP, last);
                for (index, &value) in (0..8).filter(|index| op & 1 << index != 0).zip(&values) {
                    self.set(index, value);
                }
                if bit(op, 8) {
                    return self.branch_exchange(values[count as usize - 1]);
                }
            }
            0b0110 | 0b1111 => {}
            _ => return None,
        }
        ON
    }
}
