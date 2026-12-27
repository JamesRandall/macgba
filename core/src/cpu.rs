//! The ARM7TDMI: ARM and Thumb, with its pipeline, banked registers and the
//! order it does things in on the bus.
//!
//! `r[15]` is where the next fetch is from: two instructions past the one
//! about to run, as programs see it.

use crate::state::{State, Sync};

/// What an access is, as far as how long it takes goes.
pub const SEQ: u8 = 1;
pub const CODE: u8 = 2;
pub const LOCK: u8 = 8;

/// What the processor's joined to. Addresses come as they are: the bus lines them up.
pub trait Bus {
    fn read8(&mut self, a: u32, access: u8) -> u32;
    fn read16(&mut self, a: u32, access: u8) -> u32;
    fn read32(&mut self, a: u32, access: u8) -> u32;
    fn write8(&mut self, a: u32, v: u8, access: u8);
    fn write16(&mut self, a: u32, v: u16, access: u8);
    fn write32(&mut self, a: u32, v: u32, access: u8);
    /// A cycle with nothing on the bus.
    fn idle(&mut self);
    /// Whether an interrupt's being asked for.
    fn irq(&self) -> bool;
}

pub const N: u32 = 1 << 31;
pub const Z: u32 = 1 << 30;
pub const C: u32 = 1 << 29;
pub const V: u32 = 1 << 28;
/// Interrupts off, fast ones off, and Thumb.
pub const I: u32 = 1 << 7;
pub const F: u32 = 1 << 6;
pub const T: u32 = 1 << 5;

pub const USR: u32 = 0x10;
pub const FIQ: u32 = 0x11;
pub const IRQ: u32 = 0x12;
pub const SVC: u32 = 0x13;
pub const ABT: u32 = 0x17;
pub const UND: u32 = 0x1B;
pub const SYS: u32 = 0x1F;

/// The banks of registers: the user's (and the system's), then one each for these.
pub const BANKS: [(&str, u32); 6] = [("usr", USR), ("fiq", FIQ), ("svc", SVC), ("abt", ABT), ("irq", IRQ), ("und", UND)];
pub fn bank(mode: u32) -> usize {
    match mode & 0x1F {
        FIQ => 1,
        SVC => 2,
        ABT => 3,
        IRQ => 4,
        UND => 5,
        _ => 0,
    }
}
pub fn mode_name(cpsr: u32) -> &'static str {
    match cpsr & 0x1F { USR => "user", FIQ => "fast interrupt", IRQ => "interrupt", SVC => "supervisor", ABT => "abort", UND => "undefined", SYS => "system", _ => "no such mode" }
}

/// What the last step was, besides an ordinary instruction.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Event {
    #[default]
    None,
    Irq,
    Swi(u8),
    Undefined,
}

#[derive(Clone, Debug)]
pub struct Cpu {
    pub r: [u32; 16],
    pub cpsr: u32,
    /// By bank. (The first isn't anything.)
    pub spsr: [u32; 6],
    /// r13 and r14 of the banks that aren't in use; and r8 to r12, the user's and the fast interrupt's.
    pub high: [[u32; 2]; 6],
    pub middle: [[u32; 5]; 2],
    pub pipe: [u32; 2],
    /// How the next fetch goes.
    pub access: u8,
    pub event: Event,
    pub instructions: u64,
    pub interrupts: u64,
}
impl Default for Cpu {
    fn default() -> Cpu {
        Cpu { r: [0; 16], cpsr: SVC | I | F, spsr: [0; 6], high: [[0; 2]; 6], middle: [[0; 5]; 2], pipe: [0; 2], access: CODE, event: Event::None, instructions: 0, interrupts: 0 }
    }
}
impl Sync for Cpu {
    fn sync(&mut self, s: &mut State) {
        self.r.sync(s);
        self.cpsr.sync(s);
        self.spsr.sync(s);
        self.high.sync(s);
        self.middle.sync(s);
        self.pipe.sync(s);
        self.access.sync(s);
        self.instructions.sync(s);
        self.interrupts.sync(s);
    }
}

/// Which conditions hold, for each set of flags: a bit for each.
const CONDITIONS: [u16; 16] = conditions();
const fn conditions() -> [u16; 16] {
    let mut t = [0u16; 16];
    let mut f = 0;
    while f < 16 {
        let (n, z, c, v) = (f & 8 != 0, f & 4 != 0, f & 2 != 0, f & 1 != 0);
        let all = [z, !z, c, !c, n, !n, v, !v, c && !z, !c || z, n == v, n != v, !z && n == v, z || n != v, true, false];
        let mut i = 0;
        while i < 16 {
            t[f] |= (all[i] as u16) << i;
            i += 1;
        }
        f += 1;
    }
    t
}

impl Cpu {
    #[inline(always)]
    pub fn thumb(&self) -> bool {
        self.cpsr & T != 0
    }
    /// Where the next instruction to run is.
    #[inline(always)]
    pub fn at(&self) -> u32 {
        if self.thumb() { self.r[15].wrapping_sub(4) & !1 } else { self.r[15].wrapping_sub(8) & !3 }
    }
    #[inline(always)]
    pub fn holds(&self, cond: u32) -> bool {
        CONDITIONS[(self.cpsr >> 28) as usize] >> cond & 1 != 0
    }
    #[inline(always)]
    fn carry(&self) -> u32 {
        self.cpsr >> 29 & 1
    }
    #[inline(always)]
    fn nz(&mut self, v: u32) {
        self.cpsr = self.cpsr & !(N | Z) | v & N | if v == 0 { Z } else { 0 };
    }
    #[inline(always)]
    fn set_c(&mut self, c: bool) {
        self.cpsr = self.cpsr & !C | (c as u32) << 29;
    }

    /// Changes mode, and with it which registers are to be seen.
    pub fn set_cpsr(&mut self, v: u32) {
        let (old, new) = (bank(self.cpsr), bank(v));
        if old != new {
            self.high[old] = [self.r[13], self.r[14]];
            [self.r[13], self.r[14]] = self.high[new];
            if (old == 1) != (new == 1) {
                self.middle[(old == 1) as usize].copy_from_slice(&self.r[8..13]);
                self.r[8..13].copy_from_slice(&self.middle[(new == 1) as usize]);
            }
        }
        self.cpsr = v;
    }
    /// The SPSR, or where there isn't one, the CPSR.
    pub fn saved(&self) -> u32 {
        match bank(self.cpsr) { 0 => self.cpsr, b => self.spsr[b] }
    }
    /// A user's register, whichever are in use.
    pub fn user(&self, n: usize) -> u32 {
        match (n, bank(self.cpsr)) {
            (8..=12, 1) => self.middle[0][n - 8],
            (13 | 14, b) if b != 0 => self.high[0][n - 13],
            _ => self.r[n],
        }
    }
    pub fn set_user(&mut self, n: usize, v: u32) {
        match (n, bank(self.cpsr)) {
            (8..=12, 1) => self.middle[0][n - 8] = v,
            (13 | 14, b) if b != 0 => self.high[0][n - 13] = v,
            _ => self.r[n] = v,
        }
    }

    // MARK: The pipeline

    /// Starts again from `r[15]`.
    pub fn refill<B: Bus>(&mut self, b: &mut B) {
        // (The program counter keeps whatever's in its bottom bits, though the bus never sees them.)
        if self.thumb() {
            let a = self.r[15];
            self.pipe[0] = b.read16(a & !1, CODE);
            self.pipe[1] = b.read16((a & !1).wrapping_add(2), CODE | SEQ);
            self.r[15] = a.wrapping_add(4);
        } else {
            let a = self.r[15];
            self.pipe[0] = b.read32(a & !3, CODE);
            self.pipe[1] = b.read32((a & !3).wrapping_add(4), CODE | SEQ);
            self.r[15] = a.wrapping_add(8);
        }
        self.access = CODE | SEQ;
    }
    #[inline(always)]
    fn go<B: Bus>(&mut self, b: &mut B, a: u32) {
        self.r[15] = if self.thumb() { a & !1 } else { a };
        self.refill(b);
    }
    /// After something internal, or on the data bus, the next fetch isn't in sequence.
    #[inline(always)]
    fn broken(&mut self) {
        self.access = CODE;
    }

    fn exception<B: Bus>(&mut self, b: &mut B, mode: u32, vector: u32, back: u32) {
        let was = self.cpsr;
        self.set_cpsr(was & !(0x1F | T) | mode | I);
        self.spsr[bank(mode)] = was;
        self.r[14] = back;
        self.go(b, vector);
    }

    /// One instruction, or going to an interrupt.
    #[inline]
    pub fn step<B: Bus>(&mut self, b: &mut B) {
        self.event = Event::None;
        let irq = self.cpsr & I == 0 && b.irq();
        if self.thumb() {
            let op = self.pipe[0];
            let pc = self.r[15];
            self.pipe[0] = self.pipe[1];
            self.pipe[1] = b.read16(pc, self.access);
            self.access = CODE | SEQ;
            if irq {
                return self.interrupt(b, pc);
            }
            self.instructions += 1;
            if self.run_thumb(b, op) {
                self.r[15] = pc.wrapping_add(2);
            }
        } else {
            let op = self.pipe[0];
            let pc = self.r[15];
            self.pipe[0] = self.pipe[1];
            self.pipe[1] = b.read32(pc, self.access);
            self.access = CODE | SEQ;
            if irq {
                return self.interrupt(b, pc.wrapping_sub(4));
            }
            self.instructions += 1;
            if !self.holds(op >> 28) || self.run_arm(b, op) {
                self.r[15] = pc.wrapping_add(4);
            }
        }
    }
    fn interrupt<B: Bus>(&mut self, b: &mut B, back: u32) {
        self.event = Event::Irq;
        self.interrupts += 1;
        self.exception(b, IRQ, 0x18, back);
    }

    // MARK: Sums

    #[inline(always)]
    fn add(&mut self, a: u32, b: u32, c: u32, flags: bool) -> u32 {
        let wide = a as u64 + b as u64 + c as u64;
        let v = wide as u32;
        if flags {
            self.cpsr = self.cpsr & 0x0FFF_FFFF | v & N | if v == 0 { Z } else { 0 } | ((wide >> 32) as u32) << 29 | ((a ^ v) & (b ^ v)) >> 31 << 28;
        }
        v
    }
    #[inline(always)]
    fn sub(&mut self, a: u32, b: u32, flags: bool) -> u32 {
        self.add(a, !b, 1, flags)
    }

    /// A shift by an amount that's in the instruction, where 0 means something else.
    #[inline(always)]
    fn shift_fixed(&self, kind: u32, v: u32, n: u32) -> (u32, bool) {
        match (kind, n) {
            (0, 0) => (v, self.cpsr & C != 0),
            (3, 0) => (self.carry() << 31 | v >> 1, v & 1 != 0),
            (_, 0) => self.shift(kind, v, 32),
            _ => self.shift(kind, v, n),
        }
    }
    #[inline(always)]
    fn shift(&self, kind: u32, v: u32, n: u32) -> (u32, bool) {
        if n == 0 {
            return (v, self.cpsr & C != 0);
        }
        match kind {
            0 => match n { 1..=31 => (v << n, v >> (32 - n) & 1 != 0), 32 => (0, v & 1 != 0), _ => (0, false) },
            1 => match n { 1..=31 => (v >> n, v >> (n - 1) & 1 != 0), 32 => (0, v >> 31 != 0), _ => (0, false) },
            2 => if n < 32 { ((v as i32 >> n) as u32, v >> (n - 1) & 1 != 0) } else { ((v as i32 >> 31) as u32, v >> 31 != 0) },
            _ => { let r = v.rotate_right(n & 31); (r, r >> 31 != 0) }
        }
    }

    /// One of the sixteen things it does to two numbers. Says whether it was one that keeps the answer.
    #[inline(always)]
    fn alu(&mut self, op: u32, a: u32, b: u32, shifted: bool, flags: bool) -> Option<u32> {
        let logic = |c: &mut Cpu, v: u32| {
            if flags {
                c.nz(v);
                c.set_c(shifted);
            }
            v
        };
        let c = self.carry();
        Some(match op {
            0 => logic(self, a & b),
            1 => logic(self, a ^ b),
            2 => self.sub(a, b, flags),
            3 => self.sub(b, a, flags),
            4 => self.add(a, b, 0, flags),
            5 => self.add(a, b, c, flags),
            6 => self.add(a, !b, c, flags),
            7 => self.add(b, !a, c, flags),
            8 => { logic(self, a & b); return None }
            9 => { logic(self, a ^ b); return None }
            10 => { self.sub(a, b, flags); return None }
            11 => { self.add(a, b, 0, flags); return None }
            12 => logic(self, a | b),
            13 => logic(self, b),
            14 => logic(self, a & !b),
            _ => logic(self, !b),
        })
    }

    /// How many cycles a multiplication by `v` goes on for: it stops when there's nothing but sign left.
    #[inline(always)]
    fn multiply_time<B: Bus>(b: &mut B, v: u32, signed: bool) {
        let left = if signed && v >> 31 != 0 { !v } else { v };
        let n = if left >> 8 == 0 { 1 } else if left >> 16 == 0 { 2 } else if left >> 24 == 0 { 3 } else { 4 };
        (0..n).for_each(|_| b.idle());
    }

    // MARK: Memory

    #[inline(always)]
    fn load32<B: Bus>(b: &mut B, a: u32, access: u8) -> u32 {
        b.read32(a, access).rotate_right((a & 3) * 8)
    }
    #[inline(always)]
    fn load16<B: Bus>(b: &mut B, a: u32) -> u32 {
        b.read16(a, 0).rotate_right((a & 1) * 8)
    }
    /// (Off a boundary, it's only the byte.)
    #[inline(always)]
    fn load16s<B: Bus>(b: &mut B, a: u32) -> u32 {
        let v = b.read16(a, 0);
        if a & 1 != 0 { (v >> 8) as u8 as i8 as u32 } else { v as i16 as u32 }
    }
    /// A load's last cycle, with what was read going to its register.
    #[inline(always)]
    fn loaded<B: Bus>(&mut self, b: &mut B) {
        b.idle();
        self.broken();
    }

    // MARK: ARM

    /// Runs an instruction. False if it went somewhere else.
    fn run_arm<B: Bus>(&mut self, b: &mut B, op: u32) -> bool {
        let reg = |at: u32| (op >> at & 15) as usize;
        match op >> 25 & 7 {
            0 if op & 0x90 == 0x90 => {
                let (rn, rd, rs, rm) = (reg(16), reg(12), reg(8), reg(0));
                if op & 0x60 != 0 {
                    return self.arm_half(b, op);
                }
                match op >> 23 & 3 {
                    0 => {
                        // MUL and MLA: the destination's where Rn usually is.
                        let (x, by) = (self.pc_after(rm), self.pc_after(rs));
                        Self::multiply_time(b, by, true);
                        let mut v = x.wrapping_mul(by);
                        let more = if op >> 21 & 1 != 0 { self.pc_after(rd) } else { 0 };
                        if op >> 21 & 1 != 0 {
                            v = v.wrapping_add(more);
                            b.idle();
                        }
                        if op >> 20 & 1 != 0 {
                            self.nz(v);
                            let c = multiply_carry(x, by, more as u64, true, false);
                            self.set_c(c);
                        }
                        self.broken();
                        self.put(b, rn, v)
                    }
                    1 => {
                        let (signed, more) = (op >> 22 & 1 != 0, op >> 21 & 1 != 0);
                        let (x, by) = (self.pc_after(rm), self.pc_after(rs));
                        b.idle();
                        Self::multiply_time(b, by, signed);
                        let mut v = if signed { (x as i32 as i64).wrapping_mul(by as i32 as i64) as u64 } else { x as u64 * by as u64 };
                        let plus = if more { (self.pc_after(rn) as u64) << 32 | self.pc_after(rd) as u64 } else { 0 };
                        if more {
                            v = v.wrapping_add(plus);
                            b.idle();
                        }
                        if op >> 20 & 1 != 0 {
                            self.cpsr = self.cpsr & !(N | Z) | (v >> 32) as u32 & N | if v == 0 { Z } else { 0 };
                            let c = multiply_carry(x, by, plus, signed, true);
                            self.set_c(c);
                        }
                        self.broken();
                        self.r[rd] = v as u32;
                        self.r[rn] = (v >> 32) as u32;
                        if rd == 15 || rn == 15 {
                            self.refill(b);
                        }
                        rd != 15 && rn != 15
                    }
                    2 => {
                        // SWP: a read and a write that nothing can come between.
                        let a = self.pc_after(rn);
                        let v = if op >> 22 & 1 != 0 {
                            let v = b.read8(a, 0);
                            b.write8(a, self.pc_after(rm) as u8, LOCK);
                            v
                        } else {
                            let v = Self::load32(b, a, 0);
                            b.write32(a, self.pc_after(rm), LOCK);
                            v
                        };
                        self.loaded(b);
                        self.put(b, rd, v)
                    }
                    _ => self.undefined(b),
                }
            }
            0 | 1 => {
                if op & 0x0190_0000 == 0x0100_0000 {
                    return self.arm_status(b, op);
                }
                let (n, d) = (reg(16), reg(12));
                let flags = op >> 20 & 1 != 0;
                let (a, (v, c));
                if op >> 25 & 1 != 0 {
                    let turn = op >> 7 & 30;
                    let i = (op & 255).rotate_right(turn);
                    (v, c) = (i, if turn == 0 { self.cpsr & C != 0 } else { i >> 31 != 0 });
                    a = self.r[n];
                } else if op >> 4 & 1 != 0 {
                    // By a register: another cycle, and the program's got further on by then.
                    b.idle();
                    self.broken();
                    (v, c) = self.shift(op >> 5 & 3, self.pc_after(reg(0)), self.r[reg(8)] & 255);
                    a = self.pc_after(n);
                } else {
                    (v, c) = self.shift_fixed(op >> 5 & 3, self.r[reg(0)], op >> 7 & 31);
                    a = self.r[n];
                }
                let answer = self.alu(op >> 21 & 15, a, v, c, flags);
                if d == 15 && flags {
                    // It comes back from an exception.
                    let s = self.saved();
                    self.set_cpsr(s);
                }
                match answer {
                    Some(v) => self.put(b, d, v),
                    None => true,
                }
            }
            2 | 3 => {
                if op & 0x0200_0010 == 0x0200_0010 {
                    return self.undefined(b);
                }
                let by = if op >> 25 & 1 != 0 { self.shift_fixed(op >> 5 & 3, self.r[reg(0)], op >> 7 & 31).0 } else { op & 0xFFF };
                let (n, d) = (reg(16), reg(12));
                let (before, up, byte, write_back, load) = (op >> 24 & 1 != 0, op >> 23 & 1 != 0, op >> 22 & 1 != 0, op >> 21 & 1 != 0, op >> 20 & 1 != 0);
                let base = self.r[n];
                let moved = if up { base.wrapping_add(by) } else { base.wrapping_sub(by) };
                let a = if before { moved } else { base };
                let writes = !before || write_back;
                if load {
                    let v = if byte { b.read8(a, 0) } else { Self::load32(b, a, 0) };
                    if writes && n != d {
                        self.write_back(n, moved);
                    }
                    self.loaded(b);
                    let on = self.put(b, d, v);
                    if writes && n == 15 && d != 15 { self.gone(b, moved.wrapping_add(4)) } else { on }
                } else {
                    let v = self.pc_after(d);
                    if byte { b.write8(a, v as u8, 0) } else { b.write32(a, v, 0) }
                    self.broken();
                    if writes && n == 15 {
                        return self.gone(b, moved.wrapping_add(4));
                    }
                    if writes {
                        self.r[n] = moved;
                    }
                    true
                }
            }
            4 => self.arm_block(b, op),
            5 => {
                let to = self.r[15].wrapping_add(((op << 8) as i32 >> 6) as u32);
                if op >> 24 & 1 != 0 {
                    self.r[14] = self.r[15].wrapping_sub(4);
                }
                self.go(b, to);
                false
            }
            7 if op >> 24 & 1 != 0 => {
                self.event = Event::Swi((op >> 16) as u8);
                let back = self.r[15].wrapping_sub(4);
                self.exception(b, SVC, 8, back);
                false
            }
            // There are no coprocessors.
            _ => self.undefined(b),
        }
    }

    fn undefined<B: Bus>(&mut self, b: &mut B) -> bool {
        self.event = Event::Undefined;
        let back = self.r[15].wrapping_sub(if self.thumb() { 2 } else { 4 });
        b.idle();
        self.exception(b, UND, 4, back);
        false
    }

    /// A register, a cycle later than usual: which only the program counter notices.
    #[inline(always)]
    fn pc_after(&self, n: usize) -> u32 {
        self.r[n].wrapping_add(if n == 15 { 4 } else { 0 })
    }
    /// Sets a register. False if it's the program counter, so it's gone somewhere.
    #[inline(always)]
    fn put<B: Bus>(&mut self, b: &mut B, n: usize, v: u32) -> bool {
        self.r[n] = v;
        if n == 15 {
            self.refill(b);
        }
        n != 15
    }
    #[inline(always)]
    fn write_back(&mut self, n: usize, v: u32) {
        if n != 15 {
            self.r[n] = v;
        }
    }
    fn gone<B: Bus>(&mut self, b: &mut B, a: u32) -> bool {
        self.go(b, a);
        false
    }

    /// Halfwords, and bytes with a sign.
    fn arm_half<B: Bus>(&mut self, b: &mut B, op: u32) -> bool {
        let reg = |at: u32| (op >> at & 15) as usize;
        let (n, d) = (reg(16), reg(12));
        let by = if op >> 22 & 1 != 0 { op >> 4 & 0xF0 | op & 15 } else { self.r[reg(0)] };
        let (before, up, write_back, load) = (op >> 24 & 1 != 0, op >> 23 & 1 != 0, op >> 21 & 1 != 0, op >> 20 & 1 != 0);
        let base = self.r[n];
        let moved = if up { base.wrapping_add(by) } else { base.wrapping_sub(by) };
        let a = if before { moved } else { base };
        let writes = !before || write_back;
        if load {
            let v = match op >> 5 & 3 { 1 => Self::load16(b, a), 2 => b.read8(a, 0) as u8 as i8 as u32, _ => Self::load16s(b, a) };
            if writes && n != d {
                self.write_back(n, moved);
            }
            self.loaded(b);
            let on = self.put(b, d, v);
            return if writes && n == 15 && d != 15 { self.gone(b, moved.wrapping_add(4)) } else { on };
        }
        if op >> 5 & 3 == 1 {
            let v = self.pc_after(d);
            b.write16(a, v as u16, 0);
        }
        self.broken();
        if writes {
            if n == 15 {
                return self.gone(b, moved.wrapping_add(4));
            }
            self.r[n] = moved;
        }
        true
    }

    /// MRS, MSR and BX.
    fn arm_status<B: Bus>(&mut self, b: &mut B, op: u32) -> bool {
        let spsr = op >> 22 & 1 != 0;
        if op & 0x0FF0_00F0 == 0x0120_0010 {
            let to = self.r[(op & 15) as usize];
            self.cpsr = self.cpsr & !T | (to & 1) << 5;
            self.go(b, to);
            return false;
        }
        if op >> 21 & 1 == 0 {
            let v = if spsr { self.saved() } else { self.cpsr };
            let d = (op >> 12 & 15) as usize;
            if d == 15 {
                // (Nobody should: it changes, but the pipeline doesn't.)
                self.r[15] = v.wrapping_add(4);
                return false;
            }
            self.r[d] = v;
            return true;
        }
        let v = if op >> 25 & 1 != 0 { (op & 255).rotate_right(op >> 7 & 30) } else { self.r[(op & 15) as usize] };
        let mut mask = (op >> 19 & 1) * 0xFF00_0000 | (op >> 18 & 1) * 0xFF_0000 | (op >> 17 & 1) * 0xFF00 | (op >> 16 & 1) * 0xFF;
        if spsr {
            let i = bank(self.cpsr);
            if i != 0 {
                self.spsr[i] = self.spsr[i] & !mask | v & mask;
            }
            return true;
        }
        if self.cpsr & 0x1F == USR {
            mask &= 0xFF00_0000;
        }
        // (The mode's top bit's always there.)
        let new = self.cpsr & !mask | v & mask | 0x10;
        self.set_cpsr(new);
        true
    }

    /// LDM and STM, in all their ways.
    fn arm_block<B: Bus>(&mut self, b: &mut B, op: u32) -> bool {
        let n = (op >> 16 & 15) as usize;
        let (before, up, user, write_back, load) = (op >> 24 & 1 != 0, op >> 23 & 1 != 0, op >> 22 & 1 != 0, op >> 21 & 1 != 0, op >> 20 & 1 != 0);
        let mut list = op & 0xFFFF;
        let mut bytes = list.count_ones() * 4;
        if list == 0 {
            // Nothing at all moves the program counter, and the base as if it were everything.
            list = 0x8000;
            bytes = 64;
        }
        let base = self.r[n];
        let end = if up { base.wrapping_add(bytes) } else { base.wrapping_sub(bytes) };
        let mut a = if up { base } else { end };
        if before == up {
            a = a.wrapping_add(4);
        }
        // (With the program counter in it, ^ is for the flags, not the user's registers.)
        let to_pc = list >> 15 & 1 != 0;
        let users = user && (!load || !to_pc);
        let mut access = 0;
        let mut first = true;
        // (What's stored of the program counter: as moved on, if it was the base, by the time it's its turn.)
        let mut pc = self.r[15].wrapping_add(4);
        for i in 0..16usize {
            if list >> i & 1 == 0 {
                continue;
            }
            if load {
                let v = b.read32(a, access);
                if write_back && first {
                    if users && n != 15 { self.set_user(n, end) } else { self.write_back(n, end) }
                }
                if users { self.set_user(i, v) } else { self.r[i] = v }
            } else {
                let v = if i == 15 { pc } else if users { self.user(i) } else { self.r[i] };
                b.write32(a, v, access);
                if write_back && first && n == 15 {
                    pc = end;
                }
                if write_back && first {
                    if users && n != 15 { self.set_user(n, end) } else { self.write_back(n, end) }
                }
            }
            first = false;
            access = SEQ;
            a = a.wrapping_add(4);
        }
        if !load {
            self.broken();
            if write_back && n == 15 {
                return self.gone(b, end);
            }
            return true;
        }
        self.loaded(b);
        if to_pc {
            if user {
                let s = self.saved();
                self.set_cpsr(s);
            }
            self.refill(b);
            return false;
        }
        if write_back && n == 15 { self.gone(b, end) } else { true }
    }

    // MARK: Thumb

    fn run_thumb<B: Bus>(&mut self, b: &mut B, op: u32) -> bool {
        let low = |at: u32| (op >> at & 7) as usize;
        match op >> 11 & 31 {
            k @ 0..=2 => {
                let (v, c) = self.shift_fixed(k, self.r[low(3)], op >> 6 & 31);
                self.nz(v);
                self.set_c(c);
                self.r[low(0)] = v;
            }
            3 => {
                let a = self.r[low(3)];
                let v = if op >> 10 & 1 != 0 { op >> 6 & 7 } else { self.r[low(6)] };
                self.r[low(0)] = if op >> 9 & 1 != 0 { self.sub(a, v, true) } else { self.add(a, v, 0, true) };
            }
            k @ 4..=7 => {
                let (d, v) = (low(8), op & 255);
                match k {
                    4 => { self.nz(v); self.r[d] = v }
                    5 => { self.sub(self.r[d], v, true); }
                    6 => self.r[d] = self.add(self.r[d], v, 0, true),
                    _ => self.r[d] = self.sub(self.r[d], v, true),
                }
            }
            8 if op >> 10 & 1 == 0 => self.thumb_alu(b, op),
            8 => {
                let (d, s) = ((op & 7 | op >> 4 & 8) as usize, (op >> 3 & 15) as usize);
                let v = self.r[s];
                match op >> 8 & 3 {
                    0 => { let v = self.r[d].wrapping_add(v); return self.put(b, d, if d == 15 { v & !1 } else { v }) }
                    1 => { self.sub(self.r[d], v, true); }
                    2 => return self.put(b, d, if d == 15 { v & !1 } else { v }),
                    _ => {
                        self.cpsr = self.cpsr & !T | (v & 1) << 5;
                        self.go(b, v);
                        return false;
                    }
                }
            }
            9 => {
                let a = (self.r[15] & !3).wrapping_add((op & 255) * 4);
                self.r[low(8)] = b.read32(a, 0);
                self.loaded(b);
            }
            10 | 11 => {
                let (a, d) = (self.r[low(3)].wrapping_add(self.r[low(6)]), low(0));
                let v = self.r[d];
                match op >> 9 & 7 {
                    0 => b.write32(a, v, 0),
                    1 => b.write16(a, v as u16, 0),
                    2 => b.write8(a, v as u8, 0),
                    k => {
                        self.r[d] = match k { 3 => b.read8(a, 0) as u8 as i8 as u32, 4 => Self::load32(b, a, 0), 5 => Self::load16(b, a), 6 => b.read8(a, 0), _ => Self::load16s(b, a) };
                        self.loaded(b);
                    }
                }
                self.broken();
            }
            k @ 12..=17 => {
                let (n, i, d) = (self.r[low(3)], op >> 6 & 31, low(0));
                let v = self.r[d];
                match k {
                    12 => b.write32(n.wrapping_add(i * 4), v, 0),
                    14 => b.write8(n.wrapping_add(i), v as u8, 0),
                    16 => b.write16(n.wrapping_add(i * 2), v as u16, 0),
                    _ => {
                        self.r[d] = match k { 13 => Self::load32(b, n.wrapping_add(i * 4), 0), 15 => b.read8(n.wrapping_add(i), 0), _ => Self::load16(b, n.wrapping_add(i * 2)) };
                        self.loaded(b);
                    }
                }
                self.broken();
            }
            k @ (18 | 19) => {
                let (a, d) = (self.r[13].wrapping_add((op & 255) * 4), low(8));
                if k == 18 {
                    b.write32(a, self.r[d], 0);
                    self.broken();
                } else {
                    self.r[d] = Self::load32(b, a, 0);
                    self.loaded(b);
                }
            }
            20 => self.r[low(8)] = (self.r[15] & !3).wrapping_add((op & 255) * 4),
            21 => self.r[low(8)] = self.r[13].wrapping_add((op & 255) * 4),
            22 | 23 => match op >> 8 & 15 {
                0 => {
                    let n = (op & 127) * 4;
                    self.r[13] = if op >> 7 & 1 != 0 { self.r[13].wrapping_sub(n) } else { self.r[13].wrapping_add(n) };
                }
                k @ (4 | 5 | 12 | 13) => return self.thumb_stack(b, op, k),
                _ => return self.undefined(b),
            },
            24 | 25 => return self.thumb_block(b, op),
            26 | 27 => match op >> 8 & 15 {
                15 => {
                    self.event = Event::Swi(op as u8);
                    let back = self.r[15].wrapping_sub(2);
                    self.exception(b, SVC, 8, back);
                    return false;
                }
                // (“Always” isn't one the manual has, but it does what it says.)
                c => if self.holds(c) {
                    let to = self.r[15].wrapping_add((op as u8 as i8 as i32 * 2) as u32);
                    self.go(b, to);
                    return false;
                },
            },
            28 => {
                let to = self.r[15].wrapping_add(((op << 21) as i32 >> 20) as u32);
                self.go(b, to);
                return false;
            }
            29 => return self.undefined(b),
            // BL, in two halves.
            30 => self.r[14] = self.r[15].wrapping_add(((op << 21) as i32 >> 9) as u32),
            _ => {
                let to = self.r[14].wrapping_add((op & 0x7FF) * 2);
                self.r[14] = self.r[15].wrapping_sub(2) | 1;
                self.go(b, to);
                return false;
            }
        }
        true
    }

    fn thumb_alu<B: Bus>(&mut self, b: &mut B, op: u32) {
        let (d, s) = ((op & 7) as usize, (op >> 3 & 7) as usize);
        let (a, v) = (self.r[d], self.r[s]);
        let c = self.cpsr & C != 0;
        match op >> 6 & 15 {
            k @ (2 | 3 | 4 | 7) => {
                b.idle();
                self.broken();
                let (r, c) = self.shift(match k { 2 => 0, 3 => 1, 4 => 2, _ => 3 }, a, v & 255);
                self.nz(r);
                self.set_c(c);
                self.r[d] = r;
            }
            13 => {
                Self::multiply_time(b, a, true);
                self.broken();
                let r = a.wrapping_mul(v);
                self.nz(r);
                self.set_c(multiply_carry(v, a, 0, true, false));
                self.r[d] = r;
            }
            9 => self.r[d] = self.sub(0, v, true),
            k => {
                // The rest are ARM's, with different numbers.
                if let Some(r) = self.alu([0, 1, 0, 0, 0, 5, 6, 0, 8, 0, 10, 11, 12, 0, 14, 15][k as usize], a, v, c, true) {
                    self.r[d] = r;
                }
            }
        }
    }

    /// PUSH and POP.
    fn thumb_stack<B: Bus>(&mut self, b: &mut B, op: u32, kind: u32) -> bool {
        let (load, extra) = (kind & 8 != 0, kind & 1 != 0);
        let list = op & 255;
        let sp = self.r[13];
        let mut access = 0;
        if load {
            if list == 0 && !extra {
                self.r[15] = b.read32(sp, 0);
                self.r[13] = sp.wrapping_add(64);
                self.loaded(b);
                self.refill(b);
                return false;
            }
            let mut a = sp;
            for i in (0..8).filter(|i| list >> i & 1 != 0) {
                self.r[i] = b.read32(a, access);
                access = SEQ;
                a = a.wrapping_add(4);
            }
            if extra {
                self.r[15] = b.read32(a, access) & !1;
                a = a.wrapping_add(4);
            }
            self.r[13] = a;
            self.loaded(b);
            if extra {
                self.refill(b);
            }
            return !extra;
        }
        if list == 0 && !extra {
            let a = sp.wrapping_sub(64);
            b.write32(a, self.r[15].wrapping_add(2), 0);
            self.r[13] = a;
            self.broken();
            return true;
        }
        let mut a = sp.wrapping_sub((list.count_ones() + extra as u32) * 4);
        self.r[13] = a;
        for i in (0..8).filter(|i| list >> i & 1 != 0) {
            b.write32(a, self.r[i], access);
            access = SEQ;
            a = a.wrapping_add(4);
        }
        if extra {
            b.write32(a, self.r[14], access);
        }
        self.broken();
        true
    }

    /// LDMIA and STMIA.
    fn thumb_block<B: Bus>(&mut self, b: &mut B, op: u32) -> bool {
        let n = (op >> 8 & 7) as usize;
        let list = op & 255;
        let load = op >> 11 & 1 != 0;
        let mut a = self.r[n];
        let mut access = 0;
        if list == 0 {
            if load {
                self.r[15] = b.read32(a, 0);
                self.r[n] = a.wrapping_add(64);
                self.loaded(b);
                self.refill(b);
                return false;
            }
            b.write32(a, self.r[15].wrapping_add(2), 0);
            self.r[n] = a.wrapping_add(64);
            self.broken();
            return true;
        }
        let end = a.wrapping_add(list.count_ones() * 4);
        for i in (0..8usize).filter(|i| list >> i & 1 != 0) {
            if load {
                let v = b.read32(a, access);
                if access == 0 {
                    self.r[n] = end;
                }
                self.r[i] = v;
            } else {
                b.write32(a, self.r[i], access);
                if access == 0 {
                    self.r[n] = end;
                }
            }
            access = SEQ;
            a = a.wrapping_add(4);
        }
        if load { self.loaded(b) } else { self.broken() }
        true
    }
}

/// What a multiplication leaves in the carry. The manuals say it means nothing:
/// it's what falls out of the last of its adders, which take the multiplier two
/// bits at a time (Booth's way), four times a cycle, and keep the carries apart
/// from the sum. (calc84maniac and zaydlang worked it out, from the chip.)
fn multiply_carry(x: u32, by: u32, plus: u64, signed: bool, long: bool) -> bool {
    let whole = (if signed && by >> 31 != 0 { !by } else { by }) >> 24 != 0;
    match (whole, long) {
        (true, false) => by >> 30 == 2,
        (true, true) => long_carry(x, by, plus, signed),
        _ => short_carry(x, by, plus as u32),
    }
}
/// One that stopped early. The carries are the whole answer so far, less the sum.
fn short_carry(x: u32, by: u32, plus: u32) -> bool {
    // (Taking away is adding the opposite and one: this puts the one where it can't matter.)
    let x = x | 1;
    let mut known = 0u32.wrapping_sub(by & 1);
    let mut carries = x.wrapping_mul(known);
    let mut sum = plus;
    let mut total = sum.wrapping_add(carries);
    let mut left = 29;
    loop {
        for _ in 0..4 {
            let more = ((by << left) as i32 >> left) as u32;
            let part = x.wrapping_mul(more.wrapping_sub(known));
            known = more;
            sum ^= carries ^ part;
            total = total.wrapping_add(part);
            carries = total.wrapping_sub(sum);
            left -= 2;
        }
        if known == by || left < 5 {
            return carries >> 31 != 0;
        }
    }
}
/// A long one that went the whole way: sixteen rounds of adders 33 bits wide,
/// which move up two bits a time. Instead of the signs of everything above
/// them, they're fed a few bits that come to the same.
fn long_carry(x: u32, by: u32, plus: u64, signed: bool) -> bool {
    let wide = |v: u32| if signed { v as i32 as i64 } else { v as i64 };
    const TOP: u64 = (1 << 34) - 1;
    let (x, mut by) = (wide(x) as u64 & TOP, wide(by));
    let mut sum = plus;
    let mut above = plus >> 34;
    let mut carries = if by & 1 != 0 { !x & TOP } else { 0 };
    for _ in 0..16 {
        let (part, one) = match by & 7 { 0 | 7 => (0, 0), 1 | 2 => (x, 0), 3 => (x << 1 & TOP, 0), 4 => (!(x << 1) & TOP, 1), _ => (!x & TOP, 1) };
        let (s, c) = (sum & TOP >> 1, carries & TOP >> 1);
        let feed = (above & 1) + (c >> 32 & 1 ^ 1) + (part >> 33 & 1 ^ 1);
        sum = ((s ^ c ^ part) >> 2 & 0x7FFF_FFFF) + (feed << 31);
        carries = ((s & c | s & part | c & part) << 1 | one) >> 2 & 0xFFFF_FFFF | (above >> 1 & 1 ^ 1) << 32;
        above >>= 2;
        by >>= 2;
    }
    carries >> 30 & 1 != 0
}
