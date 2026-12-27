//! The debugger: breakpoints of every sort, stepping, tracing and profiling.
//! None of it changes what the machine does, only when it stops.

use crate::board::{Board, Halt, Seen, Watch, INTERRUPTS};
use crate::console::{Console, Stop};
use crate::cpu::{self, Event};
use crate::disasm;
use crate::expr::{self, Scope};
use crate::names;
use crate::symbols::Symbols;
use std::collections::{HashMap, HashSet, VecDeque};
use std::hash::{BuildHasherDefault, Hasher};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Execute,
    Read,
    Write,
    Access,
    /// One of the console's interrupts, from 1; or any of them, 0.
    Interrupt,
    /// An instruction there isn't, or running where there's no memory: it's crashed.
    Crash,
    /// A call to the BIOS: `address` is which, and `length` how many from there.
    Bios,
    /// The picture gets to a line.
    Scanline,
}
pub const KINDS: [(&str, Kind); 8] =
    [("execute", Kind::Execute), ("read", Kind::Read), ("write", Kind::Write), ("access", Kind::Access), ("interrupt", Kind::Interrupt), ("crash", Kind::Crash), ("scanline", Kind::Scanline), ("bios", Kind::Bios)];

#[derive(Clone, Debug)]
pub struct Breakpoint {
    pub id: u32,
    pub kind: Kind,
    pub address: u32,
    pub length: u32,
    /// Only when this is true (if it isn't empty).
    pub condition: String,
    /// Write this to the log, and carry on.
    pub log: String,
    /// Let it pass this many times first.
    pub ignore: u32,
    pub hits: u32,
    pub enabled: bool,
}

/// What a step is waiting for.
#[derive(Clone, PartialEq, Debug)]
pub enum Goal {
    Instructions(u64),
    /// An address, with the stack at least this high (so not in a deeper call).
    At { pc: u32, sp: u32 },
    Frame(u64),
    /// A line of the picture, after a time.
    Scanline(u16, u64),
    Interrupt(u64),
    /// Another source line: `over` stays out of calls; `away` is where a call being stepped over returns to.
    Line { file: String, line: u32, over: bool, away: Option<(u32, u32)> },
}

#[derive(Clone, Debug, Default)]
pub struct Reason {
    /// "breakpoint" or "step".
    pub kind: String,
    pub text: String,
    pub breakpoint: Option<u32>,
}

#[derive(Clone, Copy)]
pub struct Traced {
    pub pc: u32,
    pub op: [u8; 4],
    pub at: u64,
    pub thumb: bool,
    /// The registers after it.
    pub r: [u32; 15],
    pub cpsr: u32,
}

pub struct LogLine {
    pub number: u64,
    pub at: u64,
    pub text: String,
}

#[derive(Default)]
pub struct Quick(u64);
impl Hasher for Quick {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, b: &[u8]) {
        for b in b {
            self.write_u32(*b as u32);
        }
    }
    fn write_u32(&mut self, v: u32) {
        self.0 = (self.0 ^ v as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15).rotate_left(23);
    }
}
type Set = HashSet<u32, BuildHasherDefault<Quick>>;
/// Clocks spent on, and times through, each address; and whether it was Thumb.
pub type Profile = HashMap<u32, (u64, u32, bool), BuildHasherDefault<Quick>>;

pub struct Debugger {
    pub breakpoints: Vec<Breakpoint>,
    next_id: u32,
    /// Addresses with an execution breakpoint; and ranges of them.
    marked: Set,
    ranges: Vec<(u32, u32)>,
    any_execute: bool,
    any_interrupt: bool,
    any_crash: bool,
    any_bios: bool,
    any_line: bool,
    any_watch: bool,
    pub goal: Option<Goal>,
    pub reason: Option<Reason>,
    /// Don't stop at the instruction execution's resuming from (the time it was at).
    pub pass: u64,
    pub trace_on: bool,
    pub trace: VecDeque<Traced>,
    pub trace_size: usize,
    pub profile_on: bool,
    pub profile: Profile,
    pub log: VecDeque<LogLine>,
    pub log_total: u64,
    line_was: u16,
}

impl Default for Debugger {
    fn default() -> Self {
        Debugger {
            breakpoints: vec![], next_id: 1, marked: Set::default(), ranges: vec![], any_execute: false, any_interrupt: false, any_crash: false, any_bios: false, any_line: false, any_watch: false, goal: None, reason: None, pass: u64::MAX,
            trace_on: false, trace: VecDeque::new(), trace_size: 1 << 16, profile_on: false, profile: Profile::default(), log: VecDeque::new(), log_total: 0, line_was: 0,
        }
    }
}

/// Registers, symbols and memory, for expressions.
pub struct View<'a> {
    pub c: &'a Console,
    pub symbols: &'a Symbols,
}
impl Scope for View<'_> {
    fn name(&self, n: &str) -> Option<i64> {
        register(self.c, n).or_else(|| self.symbols.address(n)).map(i64::from)
    }
    fn read(&self, a: u32, bytes: u32) -> u32 {
        read(&self.c.board, a, bytes)
    }
}
pub fn read(b: &Board, a: u32, bytes: u32) -> u32 {
    (0..bytes).rev().fold(0, |v, i| v << 8 | b.peek8(a.wrapping_add(i)) as u32)
}

const FLAGS: [(&str, u32); 8] = [("carry", cpu::C), ("zero", cpu::Z), ("negative", cpu::N), ("overflow", cpu::V), ("irqoff", cpu::I), ("fiqoff", cpu::F), ("thumb", cpu::T), ("cpsr_t", cpu::T)];

/// Which of the sixteen a name is.
fn number(l: &str) -> Option<usize> {
    match l { "sp" => Some(13), "lr" => Some(14), "pc" => Some(15), "fp" => Some(11), "ip" => Some(12), _ => l.strip_prefix('r')?.parse().ok().filter(|n| *n < 16) }
}
/// "sp_irq": another bank's register, as 13, 14, or 16 for its SPSR.
fn banked(l: &str) -> Option<(usize, usize)> {
    let (r, b) = l.split_once('_')?;
    let bank = cpu::BANKS.iter().position(|x| x.0 == b)?;
    Some((bank, match r { "sp" | "r13" => 13, "lr" | "r14" => 14, "spsr" if bank > 0 => 16, _ => return None }))
}

/// A register's value, or something else about the machine.
pub fn register(c: &Console, n: &str) -> Option<u32> {
    let l = n.to_lowercase();
    let z = &c.cpu;
    let b = &c.board;
    if let Some(f) = FLAGS.iter().find(|f| f.0 == l) {
        return Some((z.cpsr & f.1 != 0) as u32);
    }
    if let Some(i) = number(&l) {
        return Some(if i == 15 { z.at() } else { z.r[i] });
    }
    if let Some((bank, i)) = banked(&l) {
        return Some(match i { 16 => z.spsr[bank], _ if bank == cpu::bank(z.cpsr) => z.r[i], _ => z.high[bank][i - 13] });
    }
    Some(match l.as_str() {
        "cpsr" => z.cpsr,
        "spsr" => z.saved(),
        "frame" => b.frame_number as u32,
        "scanline" => b.ppu.line as u32,
        "dot" => b.dot() as u32,
        "cycles" => b.now as u32,
        "in_vblank" => (b.ppu.line >= 160) as u32,
        _ => return None,
    })
}

pub fn set_register(c: &mut Console, n: &str, v: u32) -> bool {
    let l = n.to_lowercase();
    if let Some(i) = number(&l) {
        if i < 15 {
            c.cpu.r[i] = v;
        } else {
            // (An odd address is a Thumb one, as it is to a BX. And somewhere new to go gets it out of a wait.)
            if v & 1 != 0 { c.cpu.cpsr |= cpu::T }
            c.board.halted = Halt::No;
            go(c, v);
        }
        return true;
    }
    if let Some((bank, i)) = banked(&l) {
        let z = &mut c.cpu;
        match i { 16 => z.spsr[bank] = v, _ if bank == cpu::bank(z.cpsr) => z.r[i] = v, _ => z.high[bank][i - 13] = v }
        return true;
    }
    let (at, was) = (c.cpu.at(), c.cpu.cpsr);
    match l.as_str() {
        "cpsr" => c.cpu.set_cpsr(v),
        "spsr" => match cpu::bank(was) { 0 => return false, b => c.cpu.spsr[b] = v },
        l => match FLAGS.iter().find(|f| f.0 == l) {
            Some(f) => c.cpu.cpsr = was & !f.1 | if v != 0 { f.1 } else { 0 },
            None => return false,
        },
    }
    if (was ^ c.cpu.cpsr) & cpu::T != 0 {
        go(c, at);
    }
    true
}
/// Goes somewhere, without taking any time to get the instructions there.
fn go(c: &mut Console, to: u32) {
    let (z, b) = (&mut c.cpu, &c.board);
    z.pipe = if z.thumb() { [0, 2].map(|i| b.peek16((to & !1).wrapping_add(i)) as u32) } else { [0, 4].map(|i| b.peek32((to & !3).wrapping_add(i))) };
    z.r[15] = if z.thumb() { (to & !1).wrapping_add(4) } else { (to & !3).wrapping_add(8) };
    z.access = cpu::CODE;
}

/// Whether it's between the two halves of a Thumb call, which are one instruction to anyone reading it.
pub fn midway(c: &Console) -> bool {
    c.cpu.thumb() && c.cpu.pipe[0] >> 11 == 31 && c.board.peek16(c.cpu.at().wrapping_sub(2)) >> 11 == 30
}

pub struct CallFrame {
    pub pc: u32,
    /// Where it goes back to, and what the stack's at least at by then.
    pub back: u32,
    pub sp: u32,
    /// What was called: 0 if it can't be told.
    pub function: u32,
}

/// If an address is one that a call would leave to come back to: where the call is, and what it called.
fn called(b: &Board, back: u32) -> Option<(u32, u32)> {
    if back & 1 != 0 {
        let at = back.wrapping_sub(5);
        if !b.is_memory(at) {
            return None;
        }
        let (high, low) = (b.peek16(at) as u32, b.peek16(at.wrapping_add(2)) as u32);
        return (high >> 11 == 30 && low >> 11 == 31).then(|| (at, (at + 4).wrapping_add(((high << 21) as i32 >> 9) as u32).wrapping_add((low & 0x7FF) << 1)));
    }
    let at = back.wrapping_sub(4);
    if back & 3 != 0 || !b.is_memory(at) {
        return None;
    }
    let op = b.peek32(at);
    if op >> 28 != 15 && op >> 24 & 15 == 11 {
        return Some((at, (at + 8).wrapping_add(((op << 8) as i32 >> 6) as u32)));
    }
    // (Or a MOV LR, PC and some way of going there.)
    (b.is_memory(at.wrapping_sub(4)) && b.peek32(at.wrapping_sub(4)) == 0xE1A0_E00F).then_some((at, 0))
}

/// Whether what's in LR is still where this routine goes back to: not if it's been put on the stack, or was left by a call since.
fn fresh(b: &Board, pc: u32, thumb: bool, function: u32) -> bool {
    let (from, size) = (function & !1, if thumb { 2 } else { 4 });
    if function == 0 {
        return true;
    }
    if from > pc || pc - from > 4096 {
        return false;
    }
    (from..pc).step_by(size).all(|a| {
        let op = if thumb { b.peek16(a) as u32 } else { b.peek32(a) };
        if thumb {
            !(op & 0xFF00 == 0xB500 || op & 0xFF00 == 0xBD00 || op == 0x4770)
        } else {
            !(op & 0x0FFF_4000 == 0x092D_4000 || op & 0x0FFF_8000 == 0x08BD_8000 || op == 0xE12F_FF1E || op & 0xFFFF_F000 == 0xE52D_E000)
        }
    })
}

/// The calls that led here: what LR says, then addresses on the stack that come just after a call.
/// An interrupt, and a call to the BIOS, have stacks of their own, and leave where they go back to at the start of them.
pub fn call_stack(c: &Console) -> Vec<CallFrame> {
    let (z, b) = (&c.cpu, &c.board);
    let mut out = vec![CallFrame { pc: z.at(), back: 0, sp: z.r[13], function: 0 }];
    let (mut pc, mut thumb, mut sp, mut lr) = (z.at(), z.thumb(), z.r[13], z.r[14]);
    let mode = z.cpsr & 0x1F;
    let kept = |m: u32, top: u32| {
        let now = mode == m;
        let at = if now { z.r[13] } else { z.high[cpu::bank(m)][0] };
        if at == top { now.then_some(z.r[14]) } else { (at < top && top - at <= 160).then(|| b.peek32(top - 4)) }
    };
    if let Some(back) = kept(cpu::IRQ, 0x0300_7FA0).filter(|_| mode == cpu::IRQ) {
        // (The BIOS's own six are at the top of it.)
        calls(b, pc, (thumb, sp, lr), 0x0300_7F88, None, &mut out);
        let was = z.spsr[4];
        (pc, thumb) = (back.wrapping_sub(4), was & cpu::T != 0);
        [sp, lr] = z.high[cpu::bank(was)];
        out.push(CallFrame { pc, back: pc, sp, function: 0 });
    }
    let mut from = kept(cpu::SVC, 0x0300_7FE0).filter(|_| pc < 0x4000).map(|back| {
        let back = back & !1;
        CallFrame { pc: back.wrapping_sub(if z.spsr[2] & cpu::T != 0 { 2 } else { 4 }), back, sp: if mode == cpu::SVC { z.high[0][0] } else { sp }, function: 0 }
    });
    if mode == cpu::SVC && let Some(f) = from.take() {
        (pc, thumb) = (f.pc, z.spsr[2] & cpu::T != 0);
        [sp, lr] = z.high[0];
        out.push(f);
    }
    // (A program's own stack ends where the BIOS's begin, if it's left where it was put.)
    let end = match sp { 0x0300_0000..=0x0300_7F00 => 0x0300_7F00, _ if sp >> 24 == 3 => (sp | 0x7FFF) + 1, _ => (sp | 0x3_FFFF) + 1 };
    calls(b, pc, (thumb, sp, lr), end, from, &mut out);
    out
}

/// Those from one place, with one stack. If it's in the BIOS, where that was called from comes before any of the program's.
fn calls(b: &Board, pc: u32, (thumb, sp, lr): (bool, u32, u32), end: u32, mut from: Option<CallFrame>, out: &mut Vec<CallFrame>) {
    let mut add = |out: &mut Vec<CallFrame>, back: u32, sp: u32, (at, function): (u32, u32)| {
        if at >= 0x4000 && let Some(f) = from.take() {
            out.push(f);
        }
        // (The BIOS saves LR more than once.)
        if pc < 0x4000 && out.last().unwrap().back == back & !1 {
            return;
        }
        out.last_mut().unwrap().function = function;
        out.push(CallFrame { pc: at, back: back & !1, sp, function: 0 });
    };
    if let Some(x) = called(b, lr).filter(|x| fresh(b, pc, thumb, x.1)) {
        add(out, lr, sp, x);
    }
    if sp >> 24 == 2 || sp >> 24 == 3 {
        for at in (sp & !3..end.min((sp & !3) + 2048)).step_by(4) {
            let back = b.peek32(at);
            if out.len() >= 40 {
                break;
            }
            // (It has to have been calling somewhere there could be a program.)
            if let Some(x) = called(b, back).filter(|x| x.1 == 0 || b.is_memory(x.1)) {
                add(out, back, at + 4, x);
            }
        }
    }
    out.extend(from);
}

impl Debugger {
    pub fn add(&mut self, kind: Kind, address: u32, length: u32) -> &mut Breakpoint {
        let id = self.next_id;
        self.next_id += 1;
        self.breakpoints.push(Breakpoint { id, kind, address, length: length.max(1), condition: String::new(), log: String::new(), ignore: 0, hits: 0, enabled: true });
        self.breakpoints.last_mut().unwrap()
    }

    /// Call after changing the breakpoints.
    pub fn refresh(&mut self, b: &mut Board) {
        self.marked.clear();
        self.ranges.clear();
        (self.any_execute, self.any_interrupt, self.any_crash, self.any_line, self.any_watch, self.any_bios) = (false, false, false, false, false, false);
        b.watches.clear();
        b.seen.clear();
        for p in self.breakpoints.iter().filter(|b| b.enabled) {
            match p.kind {
                Kind::Execute => {
                    self.any_execute = true;
                    let from = b.canonical(p.address);
                    if p.length <= 1024 {
                        self.marked.extend(from..from + p.length);
                    } else {
                        self.ranges.push((from, p.length));
                    }
                }
                Kind::Interrupt => self.any_interrupt = true,
                Kind::Crash => self.any_crash = true,
                Kind::Bios => self.any_bios = true,
                Kind::Scanline => self.any_line = true,
                Kind::Read | Kind::Write | Kind::Access => {
                    self.any_watch = true;
                    let from = b.canonical(p.address);
                    b.watches.push(Watch { id: p.id, from, length: p.length, read: p.kind != Kind::Write, write: p.kind != Kind::Read });
                }
            }
        }
        self.line_was = b.ppu.line;
    }

    pub fn active(&self) -> bool {
        self.any_execute || self.any_interrupt || self.any_crash || self.any_bios || self.any_line || self.any_watch || self.goal.is_some() || self.trace_on || self.profile_on
    }

    pub fn write_log(&mut self, at: u64, text: String) {
        self.log_total += 1;
        self.log.push_back(LogLine { number: self.log_total, at, text });
        if self.log.len() > 10_000 {
            self.log.pop_front();
        }
    }

    /// `Console::run`, watching.
    pub fn run(&mut self, c: &mut Console, target: u64, symbols: &Symbols) -> Stop {
        self.reason = None;
        while c.board.now < target {
            if c.board.now != self.pass {
                if let Some(r) = self.before(c, symbols) {
                    self.reason = Some(r);
                    self.goal = None;
                    return Stop::Debugger;
                }
            }
            if self.step(c, symbols) {
                self.goal = None;
                return Stop::Debugger;
            }
            if matches!(self.goal, Some(Goal::Scanline(line, after)) if c.board.now > after && c.board.line_start > after && c.board.ppu.line == line) {
                return self.reached("a scanline");
            }
            if c.board.frame_ready {
                c.frame_done();
                if matches!(self.goal, Some(Goal::Frame(n)) if c.board.frame_number >= n) {
                    return self.reached("a frame");
                }
                return Stop::Frame;
            }
        }
        Stop::Done
    }

    fn reached(&mut self, what: &str) -> Stop {
        self.goal = None;
        self.reason = Some(stepped(&format!("Stepped to {what}.")));
        Stop::Debugger
    }

    /// Sees whether any breakpoint of a kind that `suits` stops it.
    fn any(&mut self, c: &Console, symbols: &Symbols, text: &str, suits: impl Fn(&Breakpoint) -> bool) -> bool {
        for n in 0..self.breakpoints.len() {
            if self.breakpoints[n].enabled && suits(&self.breakpoints[n]) {
                if let Some(r) = self.hit(n, c, symbols, text) {
                    self.reason = Some(r);
                    return true;
                }
            }
        }
        false
    }

    /// One instruction, recorded. True if something in it should stop the machine.
    fn step(&mut self, c: &mut Console, symbols: &Symbols) -> bool {
        let (pc, at, sp, thumb) = (c.cpu.at(), c.board.now, c.cpu.r[13], c.cpu.thumb());
        let (instructions, interrupts) = (c.cpu.instructions, c.cpu.interrupts);
        let over = matches!(self.goal, Some(Goal::Line { over: true, away: None, .. }));
        let op = if self.trace_on || over { c.board.peek32(pc).to_le_bytes() } else { [0; 4] };
        c.step();
        let ran = c.cpu.instructions != instructions;
        if self.profile_on && ran {
            let e = self.profile.entry(pc).or_insert((0, 0, thumb));
            *e = (e.0 + c.board.now - at, e.1.saturating_add(1), thumb);
        }
        if self.trace_on && ran {
            if self.trace.len() >= self.trace_size {
                self.trace.pop_front();
            }
            self.trace.push_back(Traced { pc, op, at, thumb, r: c.cpu.r[..15].try_into().unwrap(), cpsr: c.cpu.cpsr });
        }
        if !c.board.seen.is_empty() {
            for s in std::mem::take(&mut c.board.seen) {
                if self.any(c, symbols, &tell(symbols, pc, &s), |b| b.id == s.id) {
                    return true;
                }
            }
        }
        let event = c.cpu.event;
        if self.any_interrupt && c.cpu.interrupts != interrupts {
            let asking = c.board.ie & c.board.iflag;
            let what = (0..INTERRUPTS.len()).filter(|i| asking >> i & 1 != 0).map(|i| INTERRUPTS[i]).collect::<Vec<_>>().join(", ");
            let text = format!("An interrupt ({what}), at {}", symbols.name(pc));
            if self.any(c, symbols, &text, |b| b.kind == Kind::Interrupt && (b.address == 0 || asking >> (b.address - 1) & 1 != 0)) {
                return true;
            }
        }
        if self.any_crash && ran && (event == Event::Undefined || !c.board.is_memory(c.cpu.at())) {
            let text = if event == Event::Undefined { format!("There’s no such instruction as the one at {}", symbols.name(pc)) } else { format!("{} went to 0x{:08X}, where there’s no memory", symbols.name(pc), c.cpu.at()) };
            if self.any(c, symbols, &text, |b| b.kind == Kind::Crash) {
                return true;
            }
        }
        if let (true, true, Event::Swi(n)) = (self.any_bios, ran, event) {
            let text = format!("{} called the BIOS: {}", symbols.name(pc), names::call(n as u32).map_or(format!("0x{n:X}"), |s| s.into()));
            if self.any(c, symbols, &text, |b| b.kind == Kind::Bios && (n as u32).wrapping_sub(b.address) < b.length) {
                return true;
            }
        }
        if self.any_line {
            let line = c.board.ppu.line;
            if line != self.line_was {
                // (One instruction can go on for more than a line.)
                let from = if line > self.line_was { self.line_was + 1 } else { 0 };
                self.line_was = line;
                let text = format!("The picture got to line {line}, at {}", symbols.name(c.cpu.at()));
                if self.any(c, symbols, &text, |b| b.kind == Kind::Scanline && b.address <= line as u32 && b.address.saturating_add(b.length) > from as u32) {
                    return true;
                }
            }
        }
        match &mut self.goal {
            // (Waiting for an interrupt is all one step, however long it is.)
            Some(Goal::Instructions(n)) if (ran && !midway(c)) || c.cpu.interrupts != interrupts => {
                *n = n.saturating_sub(1);
                if *n == 0 {
                    self.reason = Some(stepped("Stepped."));
                    return true;
                }
            }
            Some(Goal::Interrupt(n)) if c.cpu.interrupts > *n => {
                self.reason = Some(stepped("Stepped to an interrupt."));
                return true;
            }
            Some(Goal::Line { over: true, away: away @ None, .. }) if ran || c.cpu.interrupts != interrupts => {
                let i = disasm::disassemble(pc, thumb, &|a| op[(a.wrapping_sub(pc) & 3) as usize], &|_| None);
                if !ran {
                    *away = Some((pc, sp));
                } else if i.is_call || matches!(event, Event::Swi(_)) {
                    *away = Some((pc + i.length(), sp));
                } else if let Some(x) = called(&c.board, c.cpu.r[14]).filter(|x| x.0 == pc) {
                    // (A call made of two instructions.)
                    *away = Some((x.0 + 4, sp));
                }
            }
            _ => {}
        }
        false
    }

    /// Whether to stop before the instruction at PC.
    #[inline(always)]
    fn before(&mut self, c: &Console, symbols: &Symbols) -> Option<Reason> {
        let pc = c.cpu.at();
        match &mut self.goal {
            Some(Goal::At { pc: to, sp }) if c.cpu.r[13] >= *sp && c.board.canonical(pc) == c.board.canonical(*to) => return Some(stepped("Stepped.")),
            Some(Goal::Line { file, line, away, .. }) => {
                if away.is_some_and(|(to, sp)| pc == to && c.cpu.r[13] >= sp) {
                    *away = None;
                }
                if away.is_none() && symbols.line(pc).is_some_and(|(f, l)| l != *line || f != file) {
                    return Some(stepped("Stepped."));
                }
            }
            _ => {}
        }
        if self.any_execute {
            let at = c.board.canonical(pc);
            if self.is_marked(at) && self.any(c, symbols, &format!("Reached {}", symbols.name(pc)), |b| b.kind == Kind::Execute && at.wrapping_sub(c.board.canonical(b.address)) < b.length) {
                return self.reason.take();
            }
        }
        None
    }
    fn is_marked(&self, at: u32) -> bool {
        self.marked.contains(&at) || self.ranges.iter().any(|r| at.wrapping_sub(r.0) < r.1)
    }

    /// A breakpoint's been met: whether it stops.
    fn hit(&mut self, n: usize, c: &Console, symbols: &Symbols, text: &str) -> Option<Reason> {
        let view = View { c, symbols };
        let b = &mut self.breakpoints[n];
        if !b.condition.is_empty() {
            match expr::eval(&b.condition, &view) {
                Ok(0) => return None,
                Ok(_) => {}
                Err(e) => return Some(Reason { kind: "breakpoint".into(), text: format!("{text}, but its condition doesn’t work: {e}"), breakpoint: Some(b.id) }),
            }
        }
        b.hits += 1;
        if b.hits <= b.ignore {
            return None;
        }
        if !b.log.is_empty() {
            let line = expr::format(&b.log, &view);
            self.write_log(c.board.now, line);
            return None;
        }
        Some(Reason { kind: "breakpoint".into(), text: text.into(), breakpoint: Some(b.id) })
    }

    /// Whether a plain breakpoint would stop here: for running backwards, so nothing's counted or logged.
    /// `was` is the instruction just run.
    pub fn would_stop(&self, c: &mut Console, symbols: &Symbols, was: u32) -> Option<(u32, String)> {
        let seen = std::mem::take(&mut c.board.seen);
        let c = &*c;
        let view = View { c, symbols };
        let ok = |b: &Breakpoint| b.enabled && b.log.is_empty() && (b.condition.is_empty() || expr::eval(&b.condition, &view).is_ok_and(|v| v != 0));
        for s in &seen {
            if self.breakpoints.iter().any(|b| b.id == s.id && ok(b)) {
                return Some((s.id, tell(symbols, was, s)));
            }
        }
        if self.any_execute {
            let pc = c.cpu.at();
            let at = c.board.canonical(pc);
            if self.is_marked(at) {
                if let Some(b) = self.breakpoints.iter().find(|b| b.kind == Kind::Execute && at.wrapping_sub(c.board.canonical(b.address)) < b.length && ok(b)) {
                    return Some((b.id, format!("Went back to {}", symbols.name(pc))));
                }
            }
        }
        None
    }
}

fn stepped(t: &str) -> Reason {
    Reason { kind: "step".into(), text: t.into(), breakpoint: None }
}

fn tell(symbols: &Symbols, pc: u32, s: &Seen) -> String {
    let from = if s.dma { "DMA".into() } else { symbols.name(pc) };
    let to = symbols.name(s.address);
    let w = s.size as usize * 2;
    if s.write { format!("{from} wrote 0x{:0w$X} to {to} (it was 0x{:0w$X})", s.value, s.was) } else { format!("{from} read 0x{:0w$X} from {to}", s.value) }
}
