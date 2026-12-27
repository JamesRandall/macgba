//! A console with its debugger, its last minute, and its symbols: what an
//! app, an agent or the command line drives. Anything that isn't needed
//! every frame is a named command, in and out as JSON.

use crate::asm::Sort;
use crate::board::{Halt, BUTTONS, INTERRUPTS};
use crate::cart::Cart;
use crate::console::{Console, Setup, Stop};
use crate::debug::{self, Breakpoint, Debugger, Goal, Kind, Reason, View, KINDS};
use crate::rewind::Rewinder;
use crate::symbols::Symbols;
use crate::{asm, bios, disasm, expr, inspect, names, png};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

struct Kept {
    state: Vec<u8>,
    at: u64,
}

pub struct Session {
    pub console: Console,
    pub debug: Debugger,
    pub rewind: Rewinder,
    pub symbols: Symbols,
    snapshots: BTreeMap<String, Kept>,
    path: PathBuf,
    /// The names of what's in a program that was assembled, which come back if symbols are cleared.
    source: Option<asm::Program>,
}

type Answer = Result<Value, String>;

/// Whether a file's a program to be assembled, by its name.
fn is_source(p: &Path) -> bool {
    p.extension().is_some_and(|e| ["s", "asm"].iter().any(|x| e.eq_ignore_ascii_case(x)))
}
fn build(p: &Path) -> Result<asm::Program, String> {
    asm::assemble_file(p, &expr::Nothing)
}

impl Session {
    /// From a description: a ROM or a program's source at `path`. `bios` is a file with a console's own, if there is one to use,
    /// and `opening` whether to see its opening; `time` is what cartridges' clocks say, in seconds since 1970 where the user is.
    pub fn new(a: &Value) -> Result<Session, String> {
        let path = PathBuf::from(text(a, "path")?);
        let mut setup = Setup { opening: flag(a, "opening"), ..Setup::default() };
        if let Some(t) = a["time"].as_i64() {
            setup.time = t;
        }
        if let Some(f) = a["bios"].as_str().filter(|f| !f.is_empty()) {
            let b = std::fs::read(f).map_err(|e| format!("The BIOS can’t be read: {e}."))?;
            if bios::name(&b).is_none() {
                return Err("That isn’t a Game Boy Advance’s BIOS: they’re 16K.".into());
            }
            setup.bios = Some(b.into());
        }
        let (cart, source) = if is_source(&path) {
            let p = build(&path)?;
            (p.cart()?, Some(p))
        } else {
            (Cart::open(&path)?, None)
        };
        let mut s = Session {
            symbols: Symbols::new(setup.bios.is_none()), console: Console::new(Arc::new(cart), setup), debug: Debugger::default(), rewind: Rewinder::default(), snapshots: BTreeMap::new(), path, source,
        };
        if !s.own_symbols() {
            // Symbols that are beside it, called what it's called.
            for e in ["elf", "sym", "map"] {
                let f = s.path.with_extension(e);
                if f.is_file() && s.symbols.load(&f).is_ok() {
                    break;
                }
            }
        }
        Ok(s)
    }
    /// The names that came in the program itself, if any did.
    fn own_symbols(&mut self) -> bool {
        if let Some(p) = &self.source {
            self.symbols.take(p);
            return true;
        }
        self.console.board.cart.elf.as_ref().is_some_and(|e| self.symbols.take_elf(e).is_ok())
    }

    /// Runs for up to so many clocks, or until a frame ends or the debugger stops it.
    pub fn run(&mut self, clocks: u64) -> Stop {
        let c = &mut self.console;
        self.rewind.truncate(c.board.now);
        self.rewind.capture_if_due(c);
        let target = c.board.now + clocks;
        let stop = if self.debug.active() {
            let stop = self.debug.run(c, target, &self.symbols);
            if stop == Stop::Debugger {
                // Going on from here doesn't stop here again.
                self.debug.pass = c.board.now;
            }
            stop
        } else {
            c.run(target)
        };
        c.settle();
        // What the program says to emulators goes in the log.
        for m in std::mem::take(&mut c.board.messages) {
            self.debug.write_log(c.board.now, m);
        }
        stop
    }

    /// Which buttons are down: see `BUTTONS`.
    pub fn input(&mut self, buttons: u16) {
        self.rewind.input(&mut self.console, buttons & 0x3FF);
    }

    /// Something from outside changed the machine: the past before it still leads up to it, but doesn't lead past it.
    fn changed(&mut self) {
        self.rewind.truncate(self.console.board.now);
        self.rewind.capture(&mut self.console, true);
        self.debug.refresh(&mut self.console.board);
    }
    /// It's a different machine now: there's no past.
    fn restarted(&mut self) {
        self.rewind.reset();
        self.debug.goal = None;
        self.debug.pass = u64::MAX;
        self.debug.trace.clear();
        self.debug.refresh(&mut self.console.board);
    }

    pub fn load_state(&mut self, data: &[u8]) -> Result<(), String> {
        // (What's held now matters more than what was.)
        let buttons = self.console.board.buttons;
        self.console.load_state(data)?;
        self.console.board.press(buttons);
        self.restarted();
        Ok(())
    }

    /// Puts back what was kept on the cartridge. Best before it's run.
    pub fn load_ram(&mut self, d: &[u8]) -> bool {
        // (Other emulators' files can be of other sizes.)
        if !self.console.board.save.load(d) {
            return false;
        }
        self.changed();
        true
    }

    pub fn peek(&self, a: u32, out: &mut [u8]) {
        for (i, b) in out.iter_mut().enumerate() {
            *b = self.console.board.peek8(a.wrapping_add(i as u32));
        }
    }

    // MARK: Going back

    /// Steps back one instruction.
    fn back(&mut self) -> bool {
        let now = self.console.board.now;
        let Some(from) = self.rewind.before(now) else { return false };
        let mut last = None;
        let mut ran = u64::MAX;
        self.rewind.replay(&mut self.console, from, |c| {
            let there = c.board.now >= now;
            // (Not every moment of a wait.)
            if !there && !debug::midway(c) && c.cpu.instructions + c.cpu.interrupts != ran {
                ran = c.cpu.instructions + c.cpu.interrupts;
                last = Some(c.board.now);
            }
            there
        });
        match last {
            Some(at) => self.go_to(at),
            None => self.go_to(now) && false,
        }
    }

    fn go_to(&mut self, at: u64) -> bool {
        let ok = self.rewind.go_to(&mut self.console, at);
        if ok {
            self.debug.pass = self.console.board.now;
            self.debug.goal = None;
            self.debug.refresh(&mut self.console.board);
        }
        ok
    }

    /// Runs backwards to the last time a breakpoint would have stopped it.
    fn reverse_continue(&mut self) -> Option<Reason> {
        let now = self.console.board.now;
        let mut end = now;
        while let Some(from) = self.rewind.before(end) {
            let mut found = None;
            let (debug, symbols) = (&self.debug, &self.symbols);
            let mut was = 0;
            self.rewind.replay(&mut self.console, from, |c| {
                if c.board.now >= end {
                    return true;
                }
                if let Some(hit) = debug.would_stop(c, symbols, was) {
                    found = Some((c.board.now, hit));
                }
                was = c.cpu.at();
                false
            });
            if let Some((at, (id, text))) = found {
                self.go_to(at);
                return Some(Reason { kind: "breakpoint".into(), text, breakpoint: Some(id) });
            }
            end = self.rewind.snapshots[from].at;
        }
        self.go_to(now);
        None
    }

    // MARK: Commands

    pub fn command(&mut self, name: &str, a: &Value) -> Answer {
        let c = &mut self.console;
        match name {
            "status" => Ok(self.status()),
            "registers" => Ok(inspect::registers(c)),
            "hardware" => Ok(inspect::hardware(c)),
            "sprites" => Ok(inspect::sprites(c)),
            "cartridge" => Ok(self.cartridge()),
            "set_register" => {
                let v = self.number(a, "value")?;
                let n = text(a, "name")?;
                if !debug::set_register(&mut self.console, n, v) {
                    return Err(format!("There’s no register called “{n}”."));
                }
                self.changed();
                Ok(json!({"name": n, "value": v}))
            }
            "peek" => {
                let at = self.number(a, "address")?;
                let n = (self.number_or(a, "length", 256)? as usize).min(1 << 20);
                let mut b = vec![0; n];
                self.peek_in(a["space"].as_str().unwrap_or("cpu"), at, &mut b)?;
                Ok(json!({"address": at, "hex": hex(&b)}))
            }
            "poke" => {
                let at = self.number(a, "address")?;
                let b = self.bytes(a)?;
                self.poke_in(a["space"].as_str().unwrap_or("cpu"), at, &b)?;
                Ok(json!({"address": at, "written": b.len()}))
            }
            "search" => self.search(a),
            "disassemble" => self.disassemble(a),
            "assemble" => {
                let at = self.number(a, "address")?;
                let view = View { c: &self.console, symbols: &self.symbols };
                let thumb = a["thumb"].as_bool().unwrap_or_else(|| self.sort(at & !1, self.console.cpu.thumb()) == Sort::Thumb || at & 1 != 0);
                let made = asm::assemble(text(a, "source")?, "", at & if thumb { !1 } else { !3 }, thumb, true, &view)?;
                let out: Vec<Value> = made.lines.iter().map(|l| json!({"address": l.address, "hex": hex(&l.bytes), "source": l.source})).collect();
                let write = flag(a, "write");
                if write {
                    if let Some(l) = made.lines.iter().find(|l| !self.console.board.is_memory(l.address)) {
                        return Err(format!("There’s no memory at 0x{:08X}.", l.address));
                    }
                    for l in &made.lines {
                        for (i, b) in l.bytes.iter().enumerate() {
                            self.console.board.poke8(l.address.wrapping_add(i as u32), *b);
                        }
                    }
                    self.changed();
                }
                let labels: BTreeMap<&str, u32> = made.labels.iter().map(|l| (l.0.as_str(), l.1)).collect();
                let bytes: usize = made.lines.iter().map(|l| l.bytes.len()).sum();
                Ok(json!({"lines": out, "labels": labels, "bytes": bytes, "thumb": thumb, "written": write}))
            }
            "evaluate" => {
                let v = expr::eval(text(a, "expression")?, &View { c, symbols: &self.symbols })? as u32;
                Ok(json!({"value": v, "signed": v as i32, "symbol": self.symbols.describe(v).filter(|n| v >= 0x4000 || !n.contains('+'))}))
            }
            "call_stack" => {
                let frames = debug::call_stack(c);
                Ok(frames.iter().map(|f| {
                    let l = self.symbols.line(f.pc);
                    json!({"pc": f.pc, "function": f.function, "back": f.back, "sp": f.sp, "name": self.symbols.describe(f.pc), "file": l.map(|l| l.0), "line": l.map(|l| l.1)})
                }).collect())
            }
            "breakpoints" => Ok(self.debug.breakpoints.iter().map(|b| self.describe(b)).collect()),
            "add_breakpoint" => self.add_breakpoint(a),
            "update_breakpoint" => {
                let id = a["id"].as_u64().ok_or("Which one? It needs an “id”.")? as u32;
                self.check(a)?;
                let b = self.debug.breakpoints.iter_mut().find(|b| b.id == id).ok_or(format!("There’s no breakpoint {id}."))?;
                set(b, a);
                self.debug.refresh(&mut self.console.board);
                let b = self.debug.breakpoints.iter().find(|b| b.id == id).unwrap();
                Ok(self.describe(b))
            }
            "delete_breakpoint" => {
                let before = self.debug.breakpoints.len();
                match a["id"].as_u64() {
                    Some(id) => self.debug.breakpoints.retain(|b| b.id != id as u32),
                    None if flag(a, "all") => self.debug.breakpoints.clear(),
                    None => return Err("Which one? It needs an “id”, or “all”.".into()),
                }
                self.debug.refresh(&mut self.console.board);
                Ok(json!({"deleted": before - self.debug.breakpoints.len()}))
            }
            "step" => self.step(a),
            "cancel_step" => {
                self.debug.goal = None;
                Ok(Value::Null)
            }
            "stop_reason" => Ok(self.debug.reason.as_ref().map_or(Value::Null, reason)),
            "back" => {
                let n = self.number_or(a, "count", 1)?.clamp(1, 1000);
                let mut done = 0;
                while done < n && self.back() {
                    done += 1;
                }
                if done == 0 {
                    return Err("There’s nothing further back.".into());
                }
                Ok(self.place())
            }
            "reverse_continue" => match self.reverse_continue() {
                Some(r) => {
                    let mut p = self.place();
                    p["reason"] = reason(&r);
                    Ok(p)
                }
                None => Err("None of the breakpoints was met in the time there is to go back over.".into()),
            },
            "rewind" => {
                let s = a["seconds"].as_f64().unwrap_or(1.0).max(0.0);
                let at = c.board.now.saturating_sub((s * c.board.hz() as f64) as u64);
                let at = at.max(self.rewind.oldest().ok_or("There’s nothing to go back to.")?);
                self.go_to(at);
                Ok(self.place())
            }
            "go_to" => {
                let at = a["at"].as_u64().ok_or("It needs a time, “at”.")?;
                if !self.go_to(at) {
                    return Err("That’s too long ago.".into());
                }
                Ok(self.place())
            }
            "timeline" => {
                let s: Vec<u64> = self.rewind.snapshots.iter().map(|s| s.at).collect();
                Ok(json!({"now": c.board.now, "snapshots": s, "bytes": self.rewind.bytes(), "hz": c.board.hz()}))
            }
            "trace" => self.trace(a),
            "profile" => self.profile(a),
            "log" => {
                let since = a["since"].as_u64().unwrap_or(0);
                let hz = c.board.hz() as f64;
                let lines: Vec<Value> = self.debug.log.iter().filter(|l| l.number > since).map(|l| json!({"number": l.number, "seconds": l.at as f64 / hz, "text": l.text})).collect();
                Ok(json!({"lines": lines, "last": self.debug.log_total}))
            }
            "clear_log" => {
                self.debug.log.clear();
                Ok(Value::Null)
            }
            "load_symbols" => {
                if flag(a, "replace") {
                    self.symbols.clear();
                }
                let (symbols, lines) = self.symbols.load(Path::new(text(a, "path")?))?;
                Ok(json!({"symbols": symbols, "lines": lines, "total": self.symbols.len(), "files": self.symbols.files.len()}))
            }
            "clear_symbols" => {
                self.symbols.clear();
                self.own_symbols();
                Ok(Value::Null)
            }
            "add_symbol" => {
                let at = self.number(a, "address")?;
                self.symbols.add(text(a, "name")?, at);
                Ok(json!({"address": at}))
            }
            "find_symbols" => {
                let max = self.number_or(a, "max", 100)? as usize;
                let found = self.symbols.search(a["text"].as_str().unwrap_or(""), max);
                Ok(found.iter().map(|s| json!({"name": s.0, "address": s.1})).collect())
            }
            "source_line" => {
                let at = self.number(a, "address")?;
                Ok(self.symbols.line(at).map_or(Value::Null, |(f, l)| json!({"file": f, "line": l})))
            }
            "line_address" => {
                let l = self.symbols.line_address(text(a, "file")?, self.number(a, "line")?);
                Ok(l.map_or(Value::Null, |(at, line)| json!({"address": at, "line": line})))
            }
            "source_files" => Ok(json!(self.symbols.files)),
            "power_cycle" => {
                c.power_cycle();
                self.restarted();
                Ok(self.place())
            }
            "reset" => {
                c.reset();
                self.restarted();
                Ok(self.place())
            }
            "options" => {
                if let Some(v) = a["rewind"].as_bool() {
                    self.rewind.enabled = v;
                    if !v {
                        self.rewind.reset();
                    }
                }
                if let Some(v) = a["mutedVoices"].as_u64() {
                    c.board.apu.muted = v as u8 & 63;
                }
                if let Some(v) = a["hiddenLayers"].as_u64() {
                    c.board.ppu.hidden = v as u8 & 31;
                }
                if let Some(v) = a["logPicture"].as_bool() {
                    c.board.log_changes = v;
                }
                Ok(json!({"rewind": self.rewind.enabled, "mutedVoices": c.board.apu.muted, "hiddenLayers": c.board.ppu.hidden, "logPicture": c.board.log_changes}))
            }
            // What was written to the picture's registers in the last frame, and where the beam was.
            "picture_log" => {
                if !c.board.log_changes {
                    c.board.log_changes = true;
                    return Ok(json!({"on": true, "changes": []}));
                }
                let max = a["max"].as_u64().unwrap_or(2000) as usize;
                let v: Vec<Value> = c.board.changes.iter().take(max).map(|x| json!({"line": x.line, "dot": x.dot, "register": 0x0400_0000 + x.register as u32, "name": names::hardware(0x0400_0000 + x.register as u32), "value": x.value, "dma": x.dma})).collect();
                Ok(json!({"on": true, "changes": v, "total": c.board.changes.len()}))
            }
            "save_picture" => {
                let (w, _, px) = inspect::picture(c, a["what"].as_str().unwrap_or("screen"), a)?;
                std::fs::write(text(a, "path")?, png::encode(&px, w, 1, 1)).map_err(|e| e.to_string())?;
                Ok(json!({"width": w, "height": px.len() / w.max(1)}))
            }
            "keep" => {
                let n = a["name"].as_str().unwrap_or("snapshot").to_string();
                self.snapshots.insert(n.clone(), Kept { state: c.save_state(), at: c.board.now });
                Ok(json!({"name": n, "seconds": self.console.seconds()}))
            }
            "restore" => {
                let n = a["name"].as_str().unwrap_or("snapshot");
                let state = self.snapshots.get(n).ok_or(format!("There’s no snapshot called “{n}”."))?.state.clone();
                self.load_state(&state)?;
                Ok(self.place())
            }
            "snapshots" => {
                let hz = c.board.hz() as f64;
                Ok(self.snapshots.iter().map(|(n, k)| json!({"name": n, "seconds": k.at as f64 / hz})).collect())
            }
            "input" => {
                let l: Vec<&str> = a["buttons"].as_array().ok_or("It needs “buttons”: a list of those that are down.")?.iter().filter_map(|b| b.as_str()).collect();
                self.input(crate::console::buttons(&l)?);
                Ok(Value::Null)
            }
            "save_ram" => {
                if c.board.save.data.is_empty() {
                    return Err("There’s no memory in this cartridge to save.".into());
                }
                std::fs::write(text(a, "path")?, &c.board.save.data).map_err(|e| e.to_string())?;
                Ok(json!({"size": self.console.board.save.data.len()}))
            }
            "load_ram" => {
                let b = std::fs::read(text(a, "path")?).map_err(|e| e.to_string())?;
                if !self.load_ram(&b) {
                    return Err("There’s no memory in this cartridge to put it in.".into());
                }
                Ok(json!({"size": b.len()}))
            }
            "clear_ram" => {
                c.board.save.data.fill(0xFF);
                c.power_cycle();
                self.restarted();
                Ok(self.place())
            }
            "save_rom" => {
                let b = &c.board;
                // (One that's in memory goes back as it came.)
                let whole = if b.cart.multiboot() { b.cart.parts.first().map_or(&[][..], |p| &p.1) } else { &b.cart.rom[..] };
                std::fs::write(text(a, "path")?, whole).map_err(|e| e.to_string())?;
                Ok(json!({"size": whole.len()}))
            }
            _ => Err(format!("There’s no “{name}” command.")),
        }
    }

    fn cartridge(&self) -> Value {
        let mut v = inspect::cart(&self.console.board.cart);
        v["path"] = json!(self.path.to_string_lossy());
        v["assembled"] = json!(self.source.is_some());
        v
    }

    fn status(&self) -> Value {
        let c = &self.console;
        let b = &c.board;
        let pc = c.cpu.at();
        json!({
            "cartridge": self.cartridge(), "seconds": c.seconds(), "cycles": b.now, "frame": b.frame_number, "pc": pc, "place": self.symbols.describe(pc), "crashed": c.crashed,
            "width": b.frame.width, "height": b.frame.height, "refresh": b.refresh_rate(), "halted": b.halted != Halt::No, "bios": if c.setup.bios.is_none() { "MacGba’s own" } else { bios::name(&b.bios).unwrap_or("unknown") }, "mode": b.ppu.mode(), "breakpoints": self.debug.breakpoints.len(), "symbols": self.symbols.len(),
            "canRewindSeconds": self.rewind.oldest().map_or(0.0, |o| (b.now.saturating_sub(o)) as f64 / b.hz() as f64),
        })
    }

    fn instruction(&self, at: u32, sort: Sort) -> disasm::Instruction {
        let b = &self.console.board;
        if sort == Sort::Data {
            let word = at & 3 == 0;
            let v = if word { b.peek32(at) } else { b.peek16(at) as u32 };
            let text = if word { format!(".word  {}", self.symbols.exact(v & !1).filter(|_| v > 0xFF_FFFF).map_or(format!("0x{v:08X}"), |s| s.into())) } else { format!(".hword 0x{v:04X}") };
            return disasm::Instruction { bytes: v.to_le_bytes()[..if word { 4 } else { 2 }].to_vec(), text, target: None, is_call: false, note: None };
        }
        disasm::disassemble(at, sort == Sort::Thumb, &|a| b.peek8(a), &|a| self.symbols.label(a & if a >> 24 == 8 { !1 } else { !0 }))
    }
    /// What's at an address: as it was when it last ran, if that's known; or as its symbols say; or as `thumb` does.
    fn sort(&self, at: u32, thumb: bool) -> Sort {
        let c = &self.console.cpu;
        let ran = if at == c.at() { Some(c.thumb()) } else { self.debug.profile.get(&at).map(|p| p.2) };
        ran.map(|t| if t { Sort::Thumb } else { Sort::Arm }).or_else(|| self.symbols.sort(at)).unwrap_or(if thumb { Sort::Thumb } else { Sort::Arm })
    }

    /// Where it's stopped, for the ends of steps.
    fn place(&self) -> Value {
        let c = &self.console;
        let pc = c.cpu.at();
        let l = self.symbols.line(pc);
        json!({"pc": pc, "place": self.symbols.describe(pc), "instruction": self.instruction(pc, self.sort(pc, false)).text, "thumb": c.cpu.thumb(), "seconds": c.seconds(), "cycles": c.board.now, "frame": c.board.frame_number, "file": l.map(|l| l.0), "line": l.map(|l| l.1)})
    }

    /// A number, or an expression that makes one.
    fn number(&self, a: &Value, key: &str) -> Result<u32, String> {
        match &a[key] {
            Value::Number(n) => n.as_i64().map(|v| v as u32).ok_or(format!("“{key}” should be a whole number.")),
            Value::String(s) => Ok(expr::eval(s, &View { c: &self.console, symbols: &self.symbols })? as u32),
            _ => Err(format!("It needs “{key}”.")),
        }
    }
    fn number_or(&self, a: &Value, key: &str, or: u32) -> Result<u32, String> {
        if a[key].is_null() { Ok(or) } else { self.number(a, key) }
    }

    /// Bytes as `hex`, `text`, or a `value` of a `size`.
    fn bytes(&self, a: &Value) -> Result<Vec<u8>, String> {
        if let Some(h) = a["hex"].as_str() {
            return unhex(h).ok_or("That isn’t hex bytes.".into());
        }
        if let Some(t) = a["text"].as_str() {
            return Ok(t.as_bytes().to_vec());
        }
        let v = self.number(a, "value").map_err(|_| "It needs “hex”, “text” or a “value”.")?;
        let n = self.number_or(a, "size", if v > 0xFFFF { 4 } else if v > 0xFF { 2 } else { 1 })?;
        if !(1..=4).contains(&n) {
            return Err("The size can be 1 to 4 bytes.".into());
        }
        Ok(v.to_le_bytes()[..n as usize].to_vec())
    }

    /// Reads one of the machine's memories: they're not all where the processor can see them.
    fn peek_in(&self, space: &str, at: u32, out: &mut [u8]) -> Result<(), String> {
        let b = &self.console.board;
        let at = at as usize;
        let from = |d: &[u8], out: &mut [u8]| out.iter_mut().enumerate().for_each(|(i, o)| *o = d.get(at + i).copied().unwrap_or(0));
        match space {
            "cpu" => self.peek(at as u32, out),
            "ewram" => from(&b.ewram[..], out),
            "iwram" => from(&b.iwram[..], out),
            "vram" => from(&b.ppu.vram[..], out),
            "palette" => from(&b.ppu.pram, out),
            "oam" => from(&b.ppu.oam, out),
            "rom" => from(&b.cart.rom, out),
            "save" => from(&b.save.data, out),
            "bios" => from(&b.bios, out),
            _ => return Err(format!("“{space}” isn’t one of its memories: they’re {}.", SPACES.join(", "))),
        }
        Ok(())
    }
    fn poke_in(&mut self, space: &str, at: u32, d: &[u8]) -> Result<(), String> {
        let b = &mut self.console.board;
        let at = at as usize;
        let to: &mut [u8] = match space {
            "cpu" => return if self.write(at as u32, d) { Ok(()) } else { Err("There’s no memory there that can be changed.".into()) },
            "ewram" => &mut b.ewram[..],
            "iwram" => &mut b.iwram[..],
            "vram" => &mut b.ppu.vram[..],
            "palette" => &mut b.ppu.pram,
            "oam" => &mut b.ppu.oam,
            "rom" => &mut Arc::make_mut(&mut b.cart).rom,
            "save" => &mut b.save.data,
            "bios" => return Err("The BIOS can’t be changed.".into()),
            _ => return Err(format!("“{space}” isn’t one of its memories: they’re {}.", SPACES.join(", "))),
        };
        let size = to.len();
        if at + d.len() > size {
            return Err(format!("That’s past the end: there are {size} bytes."));
        }
        to[at..at + d.len()].copy_from_slice(d);
        self.changed();
        Ok(())
    }

    pub fn write(&mut self, at: u32, b: &[u8]) -> bool {
        let ok = b.iter().enumerate().all(|(i, v)| self.console.board.poke8(at.wrapping_add(i as u32), *v));
        self.changed();
        ok
    }

    /// Looks through the console's memory, and the cartridge's.
    fn search(&self, a: &Value) -> Answer {
        let want = self.bytes(a)?;
        if want.is_empty() {
            return Err("What for?".into());
        }
        let max = self.number_or(a, "max", 100)? as usize;
        let b = &self.console.board;
        let mut found: Vec<u32> = Vec::new();
        if let Some(l) = a["within"].as_array() {
            // Narrowing down an earlier search.
            found.extend(l.iter().filter_map(|x| x.as_u64()).map(|x| x as u32).filter(|x| want.iter().enumerate().all(|(i, w)| b.peek8(x + i as u32) == *w)));
        } else {
            for (d, base) in [(&b.ewram[..], 0x0200_0000u32), (&b.iwram[..], 0x0300_0000), (if b.save.kind == crate::save::Kind::Eeprom { &[] } else { &b.save.data[..] }, 0x0E00_0000)] {
                for i in 0..(d.len() + 1).saturating_sub(want.len()) {
                    if d[i] == want[0] && d[i..i + want.len()] == want[..] {
                        found.push(base + i as u32);
                    }
                }
            }
        }
        let total = found.len();
        found.truncate(max);
        Ok(json!({"addresses": found, "total": total}))
    }

    fn disassemble(&self, a: &Value) -> Answer {
        let c = &self.console;
        let pc = c.cpu.at();
        let target = self.number_or(a, "address", pc)?;
        // (An odd address is a Thumb one.)
        let said = a["thumb"].as_bool().or((target & 1 != 0).then_some(true));
        let thumb = said.unwrap_or(c.cpu.thumb());
        let sort = |at: u32| match said { Some(t) if at != pc && self.symbols.sort(at) != Some(Sort::Data) => if t { Sort::Thumb } else { Sort::Arm }, _ => self.sort(at, thumb) };
        let target = target & if sort(target & !1) == Sort::Arm { !3 } else { !1 };
        let before = self.number_or(a, "before", 0)?.min(4096) as usize;
        let count = self.number_or(a, "count", 32)?.min(4096) as usize;
        // What's where, from an address; and the most it can be without going past the one that was asked for.
        let next = |at: u32| -> disasm::Instruction {
            let mut i = self.instruction(at, sort(at));
            let short = target.wrapping_sub(at);
            if short > 0 && short < i.length() {
                i = self.instruction(at, Sort::Data);
                i.bytes.truncate(2);
                i.text = format!(".hword 0x{:04X}", c.board.peek16(at));
            }
            i
        };
        let mut at = target;
        if before > 0 {
            // Some are twice as long as others: start well before, and take the last of them.
            let size = if thumb { 2 } else { 4 };
            let mut q = target.saturating_sub((before as u32 * 2 + 4) * size).max(if target >> 24 > 0 { target & 0xFF00_0000 } else { 0 });
            let mut starts = vec![];
            while q < target {
                starts.push(q);
                q += next(q).length();
            }
            at = starts[starts.len().saturating_sub(before)..].first().copied().unwrap_or(at);
        }
        let mut last = None;
        let mut out: Vec<Value> = vec![];
        for _ in 0..count {
            let i = next(at);
            let (mut text, n) = (i.text.clone(), i.length());
            if !c.board.is_memory(at) {
                text = "—".into();
            }
            let kind = sort(at);
            let mut v = json!({"address": at, "hex": spaced(&i.bytes), "current": at == pc, "text": text, "thumb": kind == Sort::Thumb, "data": kind == Sort::Data});
            if let Some(s) = self.symbols.exact(at) {
                v["symbol"] = json!(s);
            }
            if let Some(l) = self.symbols.line(at) {
                if last != Some(l) {
                    v["file"] = json!(l.0);
                    v["line"] = json!(l.1);
                }
                last = Some(l);
            }
            if let Some(t) = i.target {
                v["target"] = json!(t);
            }
            if let Some(n) = i.note {
                v["note"] = json!(n);
            }
            let here = c.board.canonical(at);
            if let Some(b) = self.debug.breakpoints.iter().find(|b| b.kind == Kind::Execute && here.wrapping_sub(c.board.canonical(b.address)) < b.length) {
                v["breakpoint"] = json!(b.id);
                v["breakpointEnabled"] = json!(b.enabled);
            }
            if let Some(p) = self.debug.profile.get(&at) {
                v["count"] = json!(p.1);
                v["cycles"] = json!(p.0);
            }
            if at == pc {
                if let Some((m, size)) = disasm::address(&c.cpu) {
                    let m = m & !(size - 1);
                    let now = debug::read(&c.board, m, size);
                    v["note"] = json!(format!("{} = 0x{now:0w$X}", self.symbols.name(m), w = size as usize * 2));
                }
            }
            out.push(v);
            at = at.wrapping_add(n);
        }
        Ok(json!(out))
    }

    /// Conditions are tried once, so mistakes show now and not later.
    fn check(&self, a: &Value) -> Result<(), String> {
        match a["condition"].as_str() {
            Some(s) if !s.is_empty() => {
                let r = expr::eval(s, &View { c: &self.console, symbols: &self.symbols });
                r.map(|_| ()).or_else(|e| if e.contains("zero") { Ok(()) } else { Err(e) })
            }
            _ => Ok(()),
        }
    }

    fn add_breakpoint(&mut self, a: &Value) -> Answer {
        let k = a["kind"].as_str().unwrap_or("execute");
        let kind = KINDS.iter().find(|x| x.0 == k).map(|x| x.1).ok_or(format!("“{k}” isn’t a kind of breakpoint: {}.", KINDS.map(|k| k.0).join(", ")))?;
        self.check(a)?;
        let address = match kind {
            Kind::Crash => 0,
            Kind::Interrupt => match a["source"].as_str() {
                Some(s) if !s.is_empty() && s != "any" => INTERRUPTS.iter().position(|x| x.eq_ignore_ascii_case(s)).ok_or(format!("“{s}” isn’t an interrupt: they’re any, {}.", INTERRUPTS.join(", ")))? as u32 + 1,
                _ => self.number_or(a, "address", 0)?.min(INTERRUPTS.len() as u32),
            },
            Kind::Bios => match a["source"].as_str() {
                Some(s) if !s.is_empty() && s != "any" => names::CALLS.iter().position(|x| x.eq_ignore_ascii_case(s)).or_else(|| expr::number(s).filter(|n| (0..256).contains(n)).map(|n| n as usize)).ok_or(format!("The BIOS has no call named “{s}”."))? as u32,
                _ => self.number_or(a, "address", 0)?.min(255),
            },
            _ => match (a["file"].as_str(), a["line"].as_u64()) {
                (Some(f), Some(l)) => self.symbols.line_address(f, l as u32).ok_or(format!("No code came from line {l} of {f}."))?.0,
                _ => self.number(a, "address")?,
            },
        };
        // (One on a Thumb function's own address is on its first instruction.)
        let address = if kind == Kind::Execute { address & !1 } else { address };
        if kind == Kind::Execute && !self.console.board.is_memory(address) {
            return Err(format!("No code can run at 0x{address:08X}."));
        }
        // (Any call to the BIOS, if it doesn't say which.)
        let any = kind == Kind::Bios && a["address"].is_null() && a["source"].as_str().is_none_or(|s| s.is_empty() || s == "any");
        let length = self.number_or(a, "length", if any { 256 } else { 1 })?;
        let id = {
            let b = self.debug.add(kind, address, length);
            set(b, a);
            b.id
        };
        self.debug.refresh(&mut self.console.board);
        let b = self.debug.breakpoints.iter().find(|b| b.id == id).unwrap();
        Ok(self.describe(b))
    }

    fn describe(&self, b: &Breakpoint) -> Value {
        let kind = KINDS.iter().find(|k| k.1 == b.kind).unwrap().0;
        let place = match b.kind {
            Kind::Interrupt => b.address.checked_sub(1).and_then(|i| INTERRUPTS.get(i as usize)).map_or("any interrupt".into(), |n| format!("the {n} interrupt")),
            Kind::Crash => "a crash".into(),
            Kind::Bios if b.length > 1 => "any BIOS call".into(),
            Kind::Bios => names::call(b.address).map_or(format!("BIOS call 0x{:X}", b.address), |n| n.into()),
            Kind::Scanline => format!("line {} of the picture", b.address),
            _ => self.symbols.name(b.address),
        };
        let l = if b.kind == Kind::Execute { self.symbols.line(b.address) } else { None };
        json!({
            "id": b.id, "kind": kind, "address": b.address, "length": b.length, "place": place, "condition": b.condition, "log": b.log, "ignore": b.ignore,
            "hits": b.hits, "enabled": b.enabled, "file": l.map(|l| l.0), "line": l.map(|l| l.1),
        })
    }

    /// Sets what to run to. The machine then has to be run: it stops when it's there.
    fn step(&mut self, a: &Value) -> Answer {
        let c = &self.console;
        let (pc, sp) = (c.cpu.at(), c.cpu.r[13]);
        let n = self.number_or(a, "count", 1)?.max(1) as u64;
        let line = self.symbols.line(pc).map(|(f, l)| (f.to_string(), l));
        let i = self.instruction(pc, self.sort(pc, false));
        let goal = match a["kind"].as_str().unwrap_or("into") {
            "into" => Goal::Instructions(n),
            // (A call can also be made of a MOV LR, PC and then a jump.)
            "over" if i.is_call || i.text.starts_with("swi") || !c.cpu.thumb() && c.cpu.r[14] == pc + 4 && c.board.peek32(pc.wrapping_sub(4)) == 0xE1A0_E00F => Goal::At { pc: pc + i.length(), sp },
            "over" => Goal::Instructions(1),
            "out" => {
                let stack = debug::call_stack(c);
                let f = stack.get(1).ok_or("It’s not clear where this returns to.")?;
                Goal::At { pc: f.back, sp: f.sp }
            }
            "frame" => Goal::Frame(c.board.frame_number + n),
            "scanline" => {
                let line = match a["line"].as_u64() {
                    Some(l) => l as u16,
                    None => c.board.ppu.line + n as u16,
                };
                Goal::Scanline(line % crate::ppu::LINES, c.board.now)
            }
            "interrupt" => Goal::Interrupt(c.cpu.interrupts),
            "to" => Goal::At { pc: self.number(a, "address")? & !1, sp: 0 },
            k @ ("line" | "line_over") => match line {
                Some((file, line)) => Goal::Line { file, line, over: k == "line_over", away: None },
                None => return self.step(&json!({"kind": if k == "line" { "into" } else { "over" }})),
            },
            k => return Err(format!("“{k}” isn’t a kind of step.")),
        };
        self.debug.goal = Some(goal);
        self.debug.pass = self.console.board.now;
        Ok(Value::Null)
    }

    fn trace(&mut self, a: &Value) -> Answer {
        if let Some(on) = a["on"].as_bool() {
            if on && !self.debug.trace_on {
                self.debug.trace.clear();
            }
            self.debug.trace_on = on;
        }
        let n = self.number_or(a, "count", 100)? as usize;
        let d = &self.debug;
        let lines: Vec<Value> = d.trace.iter().skip(d.trace.len().saturating_sub(n)).map(|t| {
            let i = disasm::disassemble(t.pc, t.thumb, &|a| t.op.get(a.wrapping_sub(t.pc) as usize).copied().unwrap_or_else(|| self.console.board.peek8(a)), &|a| self.symbols.label(a));
            let r = t.r.iter().enumerate().map(|(i, v)| format!("{} {v:08X}", disasm::REGISTERS[i])).chain([inspect::flags(t.cpsr)]).collect::<Vec<_>>().join("  ");
            json!({"address": t.pc, "hex": spaced(&i.bytes), "cycle": t.at, "text": i.text, "thumb": t.thumb, "place": self.symbols.describe(t.pc), "registers": r})
        }).collect();
        Ok(json!({"on": d.trace_on, "lines": lines, "kept": d.trace.len()}))
    }

    fn profile(&mut self, a: &Value) -> Answer {
        if flag(a, "clear") {
            self.debug.profile.clear();
        }
        if let Some(on) = a["on"].as_bool() {
            self.debug.profile_on = on;
        }
        let d = &self.debug;
        let total: u64 = d.profile.values().map(|p| p.0).sum();
        let max = self.number_or(a, "max", 40)? as usize;
        // By routine: each symbol's, or without symbols, each 256 bytes.
        let mut by: BTreeMap<u32, (u64, u64, String)> = BTreeMap::new();
        for (&at, &(n, count, _)) in &d.profile {
            let (key, name) = match self.symbols.at(at) {
                Some((s, from, _)) => (from, s.to_string()),
                None => (at & !0xFF, format!("0x{:08X}", at & !0xFF)),
            };
            let e = by.entry(key).or_insert((0, 0, name));
            e.0 += n;
            e.1 += count as u64;
        }
        let mut v: Vec<_> = by.into_iter().collect();
        v.sort_by_key(|x| std::cmp::Reverse(x.1 .0));
        let functions: Vec<Value> = v.iter().take(max).map(|(at, (n, count, name))| json!({
            "address": at, "name": name, "cycles": n, "instructions": count, "percent": *n as f64 * 100.0 / total.max(1) as f64,
        })).collect();
        Ok(json!({"on": d.profile_on, "cycles": total, "functions": functions}))
    }
}

pub const SPACES: [&str; 9] = ["cpu", "ewram", "iwram", "vram", "palette", "oam", "rom", "save", "bios"];

/// Commands that don't need a machine.
pub fn lone_command(name: &str, a: &Value) -> Answer {
    match name {
        // What a file is: a ROM, or a program's source.
        "look" => {
            let p = Path::new(text(a, "path")?);
            if is_source(p) {
                let made = build(p)?;
                let mut v = inspect::cart(&made.cart()?);
                v["assembled"] = json!(true);
                return Ok(v);
            }
            Ok(inspect::cart(&Cart::open(p)?))
        }
        "build" => {
            let made = build(Path::new(text(a, "path")?))?;
            let rom = made.bytes()?;
            std::fs::write(text(a, "to")?, &rom).map_err(|e| e.to_string())?;
            Ok(json!({"size": rom.len(), "labels": made.labels.len()}))
        }
        "buttons" => Ok(json!(BUTTONS)),
        // Whether a file's a console's BIOS, and which.
        "bios" => {
            let b = std::fs::read(text(a, "path")?).map_err(|e| e.to_string())?;
            let n = bios::name(&b);
            Ok(json!({"valid": n.is_some(), "name": n.unwrap_or("")}))
        }
        _ => Err(format!("There’s no “{name}” command, without a cartridge in.")),
    }
}

fn set(b: &mut Breakpoint, a: &Value) {
    if let Some(s) = a["condition"].as_str() {
        b.condition = s.trim().into();
    }
    if let Some(s) = a["log"].as_str() {
        b.log = s.into();
    }
    if let Some(n) = a["ignore"].as_u64() {
        b.ignore = n as u32;
    }
    if let Some(v) = a["enabled"].as_bool() {
        b.enabled = v;
    }
    if let Some(v) = a["hits"].as_u64() {
        b.hits = v as u32;
    }
}

fn reason(r: &Reason) -> Value {
    json!({"kind": r.kind, "text": r.text, "breakpoint": r.breakpoint})
}
fn text<'a>(a: &'a Value, key: &str) -> Result<&'a str, String> {
    a[key].as_str().ok_or(format!("It needs “{key}”."))
}
fn flag(a: &Value, key: &str) -> bool {
    a[key].as_bool().unwrap_or(false)
}
fn spaced(b: &[u8]) -> String {
    b.iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(" ")
}
pub fn hex(b: &[u8]) -> String {
    b.iter().map(|b| format!("{b:02X}")).collect()
}
pub fn unhex(s: &str) -> Option<Vec<u8>> {
    let d: Vec<u8> = s.chars().filter(|c| !c.is_whitespace()).map(|c| c.to_digit(16).map(|d| d as u8)).collect::<Option<_>>()?;
    (d.len() % 2 == 0).then(|| d.chunks(2).map(|p| p[0] << 4 | p[1]).collect())
}
