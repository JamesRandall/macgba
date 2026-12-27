//! Everything the processor's joined to: memory, the picture and sound, DMA,
//! timers, buttons, interrupts, the link port and the cartridge. It keeps the
//! time, in clocks of 16.78 MHz.

use crate::apu::{self, Apu};
use crate::bios::BIOS_SIZE;
use crate::cart::Cart;
use crate::cpu::{self, CODE, SEQ};
use crate::ppu::{self, Ppu, FIRST_DOT, HEIGHT, LINE, LINES, WIDTH};
use crate::rtc::Rtc;
use crate::save::{Kind, Save};
use crate::state::{State, Sync};
use crate::sync_fields;
use std::sync::Arc;

pub const HZ: u64 = 16_777_216;
const NEVER: u64 = u64::MAX;

/// In the order the hardware has them.
pub const BUTTONS: [&str; 10] = ["a", "b", "select", "start", "right", "left", "up", "down", "r", "l"];
pub const INTERRUPTS: [&str; 14] = ["vblank", "hblank", "vcount", "timer0", "timer1", "timer2", "timer3", "serial", "dma0", "dma1", "dma2", "dma3", "keypad", "gamepak"];
const VBLANK: usize = 0;
const HBLANK: usize = 1;
const VCOUNT: usize = 2;
const TIMER: usize = 3;
const SERIAL: usize = 7;
const DMA: usize = 8;
const KEYPAD: usize = 12;

// Things that happen at a time.
const LINE_EVENT: usize = 0;
const TIMERS: usize = 1;
const DMA_START: usize = 5;
const IRQ_EVENT: usize = 6;
const SERIAL_DONE: usize = 7;
const TIMER_SET: usize = 8;
const EVENTS: usize = 9;

#[derive(Clone, Copy, Default, Debug)]
pub struct Channel {
    pub from: u32,
    pub to: u32,
    pub count: u16,
    pub control: u16,
    /// Copies taken when it's turned on, which are what move.
    pub src: u32,
    pub dst: u32,
    pub left: u32,
    /// What it last had hold of.
    latch: u32,
    /// It's at its beginning, or something else has used the bus: the next access isn't in sequence.
    fresh: bool,
}
sync_fields!(Channel { from, to, count, control, src, dst, left, latch, fresh });

#[derive(Clone, Copy, Default, Debug)]
pub struct Timer {
    pub reload: u16,
    pub control: u16,
    /// What it had, and when.
    count: u32,
    since: u64,
    /// What's just been written: it takes a clock to get there.
    next: (u16, u16),
}
sync_fields!(Timer { reload, control, count, since, next });
impl Timer {
    fn shift(&self) -> u32 {
        [0, 6, 8, 10][(self.control & 3) as usize]
    }
    pub fn on(&self) -> bool {
        self.control & 0x80 != 0
    }
    /// It goes up when the one before goes round, not by the clock.
    pub fn follows(&self) -> bool {
        self.control & 4 != 0
    }
}

/// The cartridge's prefetch buffer: while nothing else is using the bus, it reads on ahead, eight halfwords at most.
#[derive(Clone, Copy, Default, Debug)]
struct Prefetch {
    on: bool,
    /// The next halfword the processor'll want from it, how many there are, and when the one after those was begun.
    head: u32,
    have: u32,
    since: u64,
}
sync_fields!(Prefetch { on, head, have, since });

/// Memory being watched for the debugger.
#[derive(Clone, Copy)]
pub struct Watch {
    pub id: u32,
    /// (As `canonical` has it.)
    pub from: u32,
    pub length: u32,
    pub read: bool,
    pub write: bool,
}
#[derive(Clone, Copy, Debug)]
pub struct Seen {
    pub id: u32,
    pub address: u32,
    pub size: u32,
    pub was: u32,
    pub value: u32,
    pub write: bool,
    pub dma: bool,
}
/// What's been written to the picture's registers, and when.
#[derive(Clone, Copy)]
pub struct Change {
    pub line: u16,
    pub dot: u16,
    pub register: u16,
    pub value: u16,
    pub dma: bool,
}
/// A copy DMA made: the line it was on, which channel, from, to, and how many of what size.
#[derive(Clone, Copy)]
pub struct Copied {
    pub line: u16,
    pub channel: u8,
    pub from: u32,
    pub to: u32,
    pub count: u32,
    pub size: u8,
}

pub struct Frame {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u32>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Halt {
    No,
    Halt,
    Stop,
}

pub struct Board {
    pub cart: Arc<Cart>,
    pub bios: Arc<[u8]>,
    pub ewram: Box<[u8; 0x4_0000]>,
    pub iwram: Box<[u8; 0x8000]>,
    pub ppu: Ppu,
    pub apu: Apu,
    pub save: Save,
    pub rtc: Rtc,
    pub now: u64,
    next: u64,
    when: [u64; EVENTS],
    pub line_start: u64,
    in_hblank: bool,
    matched: bool,
    pub ie: u16,
    pub iflag: u16,
    pub ime: bool,
    asking: bool,
    soon: [(u64, u8); 4],
    soon_count: u8,
    pub halted: Halt,
    pub postflg: u8,
    pub waitcnt: u16,
    /// Clocks for a halfword from the cartridge: out of sequence and in, for each of its three places; and for its saving memory.
    rom_wait: [[u64; 2]; 3],
    sram_wait: u64,
    memcnt: u32,
    ewram_wait: u64,
    prefetch: Prefetch,
    pub channels: [Channel; 4],
    /// Channels that have been set off, and those that are going.
    waiting: u8,
    going: u8,
    in_dma: bool,
    after_dma: bool,
    /// The last thing DMA had on the bus; and where the cartridge has got to, which counts up by itself.
    bus: u32,
    rom_next: u32,
    in_rom: bool,
    pub timers: [Timer; 4],
    pub keycnt: u16,
    /// Buttons held, a bit each.
    pub buttons: u16,
    keys_were: bool,
    serial: [u16; 0x20],
    /// The last thing the processor fetched, the one before, and where from.
    code: [u32; 2],
    code_at: u32,
    code_wide: bool,
    /// What reading the BIOS gives those outside it.
    bios_latch: u32,
    pub frame_number: u64,
    pub frame_ready: bool,
    pub frame: Frame,
    /// The debugger's: none of it's part of the machine.
    pub watches: Vec<Watch>,
    pub seen: Vec<Seen>,
    pub log_changes: bool,
    changes_now: Vec<Change>,
    pub changes: Vec<Change>,
    pub last_dma: Vec<Copied>,
    dma_now: Vec<Copied>,
    /// What programs have told emulators, by the registers mGBA has for it.
    pub messages: Vec<String>,
    message: Vec<u8>,
    listening: bool,
}

#[inline(always)]
fn get16(m: &[u8], a: usize) -> u32 {
    u16::from_le_bytes([m[a], m[a + 1]]) as u32
}
#[inline(always)]
fn get32(m: &[u8], a: usize) -> u32 {
    u32::from_le_bytes([m[a], m[a + 1], m[a + 2], m[a + 3]])
}

impl Board {
    pub fn new(cart: Arc<Cart>, bios: Arc<[u8]>, time: i64) -> Board {
        let mut b = Board {
            save: Save::new(cart.save), rtc: Rtc::new(cart.clock, time), cart, bios, ewram: vec![0u8; 0x4_0000].into_boxed_slice().try_into().unwrap(), iwram: vec![0u8; 0x8000].into_boxed_slice().try_into().unwrap(),
            ppu: Ppu::new(), apu: Apu::default(), now: 0, next: 0, when: [NEVER; EVENTS], line_start: 0, in_hblank: false, matched: true, ie: 0, iflag: 0, ime: false, asking: false, soon: [(0, 0); 4], soon_count: 0, halted: Halt::No, postflg: 0, waitcnt: 0,
            rom_wait: [[0; 2]; 3], sram_wait: 0, memcnt: 0x0D00_0020, ewram_wait: 3, prefetch: Prefetch::default(), channels: [Channel::default(); 4], waiting: 0, going: 0, in_dma: false, after_dma: false, bus: 0, rom_next: 0, in_rom: false,
            timers: [Timer::default(); 4], keycnt: 0, buttons: 0, keys_were: false, serial: [0; 0x20], code: [0; 2], code_at: 0, code_wide: true, bios_latch: 0,
            frame_number: 0, frame_ready: false, frame: Frame { width: WIDTH, height: HEIGHT, pixels: vec![0xFF00_0000; WIDTH * HEIGHT] },
            watches: vec![], seen: vec![], log_changes: false, changes_now: vec![], changes: vec![], last_dma: vec![], dma_now: vec![], messages: vec![], message: vec![0; 256], listening: false,
        };
        b.set_waits();
        b.at(LINE_EVENT, FIRST_DOT + 960);
        for (at, d) in &b.cart.clone().parts {
            for (i, v) in d.iter().enumerate() {
                b.poke8(at + i as u32, *v);
            }
        }
        b
    }

    pub fn hz(&self) -> u64 {
        HZ
    }
    pub fn refresh_rate(&self) -> f64 {
        HZ as f64 / (LINE * LINES as u64) as f64
    }
    /// How far along the line it is: 240 and over is between lines.
    pub fn dot(&self) -> u16 {
        (self.now.saturating_sub(self.line_start + FIRST_DOT) / 4) as u16
    }
    fn seconds(&self) -> i64 {
        (self.now / HZ) as i64
    }

    // MARK: Time

    #[inline(always)]
    fn tick(&mut self, n: u64) {
        let to = self.now + n;
        if to >= self.next {
            self.events(to);
        }
        self.now = to;
    }
    #[inline]
    fn at(&mut self, event: usize, when: u64) {
        self.when[event] = when;
        self.next = self.when.iter().copied().fold(NEVER, u64::min);
    }

    #[inline(never)]
    fn events(&mut self, to: u64) {
        while self.next <= to {
            let i = (0..EVENTS).min_by_key(|i| self.when[*i]).unwrap();
            // (Each happens at its own time, whatever it was the processor was in the middle of.)
            self.now = self.when[i];
            self.at(i, NEVER);
            match i {
                LINE_EVENT => if self.in_hblank { self.new_line() } else { self.hblank() },
                DMA_START => {
                    self.going |= self.waiting;
                    self.waiting = 0;
                }
                IRQ_EVENT => {
                    self.asking = self.soon[0].1 != 0;
                    self.soon.rotate_left(1);
                    self.soon_count -= 1;
                    if self.soon_count > 0 {
                        self.at(IRQ_EVENT, self.soon[0].0);
                    }
                }
                SERIAL_DONE => self.serial_done(),
                TIMER_SET => self.set_timers(),
                _ => self.overflow(i - TIMERS),
            }
        }
    }

    fn new_line(&mut self) {
        self.line_start = self.now;
        self.in_hblank = false;
        self.at(LINE_EVENT, self.now + FIRST_DOT + 960);
        let line = (self.ppu.line + 1) % LINES;
        self.ppu.start_line(line);
        if line == 0 {
            if self.log_changes {
                self.changes = std::mem::take(&mut self.changes_now);
            }
            self.last_dma = std::mem::take(&mut self.dma_now);
        }
        if line == HEIGHT as u16 {
            if self.ppu.regs[ppu::DISPSTAT] & 8 != 0 {
                self.raise(VBLANK);
            }
            self.set_off(1);
            self.apu.run_to(self.now);
            self.compose();
            self.frame_number += 1;
            self.frame_ready = true;
        }
        self.compare();
    }
    fn hblank(&mut self) {
        self.in_hblank = true;
        self.at(LINE_EVENT, self.line_start + LINE);
        self.ppu.end_line();
        if self.ppu.regs[ppu::DISPSTAT] & 16 != 0 {
            self.raise(HBLANK);
        }
        let line = self.ppu.line;
        if line < HEIGHT as u16 {
            self.set_off(2);
        }
        // The last channel can follow the picture along, for cartridges with a camera.
        let c = &mut self.channels[3];
        if c.control & 0xB000 == 0xB000 {
            if (2..162).contains(&line) {
                self.start_channel(3);
            } else if line == 162 {
                c.control &= 0x7FFF;
            }
        }
    }
    /// Whether it's got to the line the program's waiting for.
    fn compare(&mut self) {
        let is = self.ppu.regs[ppu::DISPSTAT] >> 8 == self.ppu.line;
        if is && !self.matched && self.ppu.regs[ppu::DISPSTAT] & 32 != 0 {
            self.raise(VCOUNT);
        }
        self.matched = is;
    }
    pub fn serial_on(&self) -> bool { self.serial[4] & 0x80 != 0 }
    /// The picture as it is now, for the host.
    pub fn compose(&mut self) {
        self.frame.pixels.copy_from_slice(&self.ppu.screen);
    }

    // MARK: Interrupts

    fn raise(&mut self, which: usize) {
        self.iflag |= 1 << which;
        self.ask();
    }
    /// It takes the processor a few clocks to hear about it: and as many to hear that it's changed its mind.
    fn ask(&mut self) {
        let v = (self.ime && self.ie & self.iflag != 0) as u8;
        let n = self.soon_count as usize;
        if n < 4 && v != if n > 0 { self.soon[n - 1].1 } else { self.asking as u8 } {
            self.soon[n] = (self.now + 3, v);
            self.soon_count += 1;
            self.at(IRQ_EVENT, self.soon[0].0);
        }
    }
    /// Waits, with the processor stopped, for the next thing to happen.
    pub fn wait(&mut self) {
        if self.going != 0 {
            return self.run_dma();
        }
        let wakes = if self.halted == Halt::Stop { self.ie & self.iflag & (1 << KEYPAD | 1 << 13) } else { self.ie & self.iflag };
        if wakes != 0 {
            self.halted = Halt::No;
            return self.tick(4);
        }
        self.tick(self.next.saturating_sub(self.now).max(1));
    }

    // MARK: Buttons

    pub fn press(&mut self, buttons: u16) {
        self.buttons = buttons & 0x3FF;
        self.check_keys();
    }
    fn check_keys(&mut self) {
        let (c, want) = (self.keycnt, self.keycnt & 0x3FF);
        let met = if c & 0x8000 != 0 { self.buttons & want == want } else { self.buttons & want != 0 };
        let met = c & 0x4000 != 0 && met;
        if met && !self.keys_were {
            self.raise(KEYPAD);
        }
        self.keys_were = met;
    }

    // MARK: Timers

    pub fn timer_count(&self, n: usize) -> u16 {
        let t = &self.timers[n];
        if !t.on() || t.follows() && n > 0 || self.now < t.since {
            return t.count as u16;
        }
        // (The clock's divided once for them all, so one that starts part way through a step has a short first one.)
        (t.count as u64 + (self.now >> t.shift()) - (t.since >> t.shift())) as u16
    }
    fn plan_timer(&mut self, n: usize) {
        let t = &self.timers[n];
        let at = if t.on() && !(t.follows() && n > 0) { (t.since >> t.shift()) + (0x1_0000 - t.count as u64) << t.shift() } else { NEVER };
        self.at(TIMERS + n, at);
    }
    fn overflow(&mut self, n: usize) {
        let t = &mut self.timers[n];
        (t.count, t.since) = (t.reload as u32, self.now);
        if t.control & 0x40 != 0 {
            self.raise(TIMER + n);
        }
        self.plan_timer(n);
        if n < 2 {
            let want = self.apu.timer(n as u16, self.now);
            for (i, _) in want.iter().enumerate().filter(|w| *w.1) {
                let to = 0x0400_00A0 + i as u32 * 4;
                for c in 1..3 {
                    if self.channels[c].control & 0xB000 == 0xB000 && self.channels[c].dst == to {
                        self.start_channel(c);
                    }
                }
            }
        }
        if n < 3 && self.timers[n + 1].on() && self.timers[n + 1].follows() {
            let t = &mut self.timers[n + 1];
            t.count += 1;
            if t.count > 0xFFFF {
                self.overflow(n + 1);
            }
        }
    }
    fn set_timers(&mut self) {
        for n in 0..4 {
            let (reload, control) = self.timers[n].next;
            self.timers[n].reload = reload;
            if control == self.timers[n].control {
                continue;
            }
            let count = self.timer_count(n) as u32;
            let t = &mut self.timers[n];
            let was = t.on();
            t.control = control;
            (t.count, t.since) = (count, self.now);
            if t.on() && !was {
                t.count = t.reload as u32;
                t.since += 1;
            }
            self.plan_timer(n);
        }
    }

    // MARK: DMA

    /// Sets off the channels that wait for something.
    fn set_off(&mut self, timing: u16) {
        for n in 0..4 {
            if self.channels[n].control & 0x8000 != 0 && self.channels[n].control >> 12 & 3 == timing {
                self.start_channel(n);
            }
        }
    }
    fn start_channel(&mut self, n: usize) {
        self.waiting |= 1 << n;
        if self.when[DMA_START] == NEVER {
            self.at(DMA_START, self.now + 2);
        }
    }
    fn set_dma(&mut self, n: usize, v: u16, mask: u16) {
        let c = &mut self.channels[n];
        let was = c.control;
        c.control = (was & !mask | v & mask) & if n == 3 { 0xFFE0 } else { 0xF7E0 };
        if c.control & 0x8000 == 0 {
            self.waiting &= !(1 << n);
            self.going &= !(1 << n);
            return;
        }
        if was & 0x8000 != 0 {
            return;
        }
        let wide = c.control & 0x400 != 0;
        let line_up = if wide { !3 } else { !1 };
        c.src = c.from & line_up;
        c.dst = c.to & line_up;
        c.left = Self::dma_count(n, c.count);
        c.fresh = true;
        // (Sound's always four words, to where it's going.)
        if c.control >> 12 & 3 == 0 {
            self.start_channel(n);
        }
    }
    fn dma_count(n: usize, count: u16) -> u32 {
        let most = if n == 3 { 0x1_0000 } else { 0x4000 };
        match count as u32 & (most - 1) { 0 => most, c => c }
    }

    #[inline(never)]
    fn run_dma(&mut self) {
        let halted = self.halted != Halt::No;
        self.in_dma = true;
        self.in_rom = false;
        self.tick(1);
        let mut last = 4;
        while self.going != 0 {
            let n = self.going.trailing_zeros() as usize;
            if n != last {
                self.channels[n].fresh = true;
                self.in_rom = false;
                last = n;
                let c = &self.channels[n];
                if self.dma_now.len() < 512 {
                    let sound = c.control >> 12 & 3 == 3 && (1..3).contains(&n);
                    self.dma_now.push(Copied { line: self.ppu.line, channel: n as u8, from: c.src, to: c.dst, count: if sound { 4 } else { c.left }, size: if sound || c.control & 0x400 != 0 { 4 } else { 2 } });
                }
            }
            self.dma_unit(n);
        }
        self.tick(1);
        self.in_dma = false;
        while !halted && self.halted != Halt::No {
            // (It's what's stopped the processor, part of the way through something.)
            self.wait();
        }
    }

    /// Where an access really goes. The cartridge is only told where to begin: after that it counts up, whatever it's asked for.
    fn dma_place(&mut self, a: u32, access: u8, wide: bool) -> (u32, u8) {
        if !Self::is_rom(a) || self.is_eeprom(a) {
            return (a, access);
        }
        let from = if self.in_rom { self.rom_next } else { a };
        let access = if self.in_rom { SEQ } else { 0 };
        self.in_rom = true;
        self.rom_next = from.wrapping_add(if wide { 4 } else { 2 });
        (from, access)
    }

    fn dma_unit(&mut self, n: usize) {
        let c = self.channels[n];
        let sound = c.control >> 12 & 3 == 3 && (1..3).contains(&n);
        let wide = sound || c.control & 0x400 != 0;
        let access = if c.fresh { 0 } else { SEQ };
        self.channels[n].fresh = false;
        if self.cart.save == Kind::Eeprom && n == 3 && c.fresh {
            if self.is_eeprom(c.dst) || self.is_eeprom(c.src) {
                self.save.eeprom_length(c.left);
            }
        }
        // (It can't see the BIOS: what it had last goes again.)
        let mut latch = c.latch;
        if c.src >= 0x0200_0000 {
            let (from, access) = self.dma_place(c.src, access, wide);
            latch = if wide { self.load32(from, access) } else { self.load16(from, access) * 0x1_0001 };
        } else {
            self.tick(1);
        }
        self.channels[n].latch = latch;
        self.bus = latch;
        self.after_dma = true;
        let (to, access) = self.dma_place(c.dst, access, wide);
        if wide { self.store32(to, latch, access) } else { self.store16(to, (latch >> ((c.dst & 2) * 8)) as u16, access) }
        let by = if wide { 4 } else { 2 };
        let c = &mut self.channels[n];
        let step = |a: u32, how: u16| match how { 0 | 3 => a.wrapping_add(by), 1 => a.wrapping_sub(by), _ => a };
        c.src = step(c.src, c.control >> 7 & 3);
        if !sound {
            c.dst = step(c.dst, c.control >> 5 & 3);
        }
        if sound {
            // Four words at a go, counted by the low bits of a count that means nothing else.
            c.left = if c.left > 4 || c.left == 0 { 4 } else { c.left };
        }
        c.left -= 1;
        if c.left > 0 {
            return;
        }
        self.going &= !(1 << n);
        let c = &mut self.channels[n];
        if c.control & 0x200 != 0 && c.control >> 12 & 3 != 0 {
            c.left = if sound { 4 } else { Self::dma_count(n, c.count) };
            c.fresh = true;
            if c.control >> 5 & 3 == 3 && !sound {
                c.dst = c.to & if wide { !3 } else { !1 };
            }
        } else {
            c.control &= 0x7FFF;
        }
        if c.control & 0x4000 != 0 {
            self.raise(DMA + n);
        }
    }

    // MARK: The cartridge's bus

    fn set_waits(&mut self) {
        let w = self.waitcnt;
        let n = |at: u16| [5, 4, 3, 9][(w >> at & 3) as usize];
        self.sram_wait = n(0);
        self.rom_wait = [[n(2), if w & 0x10 != 0 { 2 } else { 3 }], [n(5), if w & 0x80 != 0 { 2 } else { 5 }], [n(8), if w & 0x400 != 0 { 2 } else { 9 }]];
    }
    /// How many clocks some halfwords from the cartridge take.
    #[inline(always)]
    fn rom_time(&self, a: u32, halves: u64, access: u8) -> u64 {
        let w = &self.rom_wait[(a >> 25 & 3) as usize & 3];
        // (Every 128K, it has to be told the address again.)
        let first = if access & SEQ != 0 && a & 0x1_FFFF != 0 { w[1] } else { w[0] };
        first + (halves - 1) * w[1]
    }
    #[inline(always)]
    fn is_rom(a: u32) -> bool {
        (0x0800_0000..0x0E00_0000).contains(&a)
    }

    /// Brings the buffer up to now.
    #[inline(always)]
    fn catch_up(&mut self) {
        let p = &mut self.prefetch;
        let each = self.rom_wait[(p.head >> 25 & 3) as usize][1];
        if p.have < 8 {
            let n = ((self.now - p.since) / each).min(8 - p.have as u64);
            p.have += n as u32;
            p.since += n * each;
        }
        if p.have >= 8 {
            p.since = self.now;
        }
    }
    /// Something else wants the cartridge. If the buffer's just finishing with it, there's a clock to wait.
    #[inline(always)]
    fn stop_prefetch(&mut self) {
        if self.prefetch.on {
            self.catch_up();
            let p = self.prefetch;
            self.prefetch.on = false;
            let each = self.rom_wait[(p.head >> 25 & 3) as usize][1];
            if p.have < 8 && Self::is_rom(self.code_at) && self.now - p.since == each - 1 {
                self.tick(1);
            }
        }
    }
    /// An instruction's halves, from the buffer if they're there.
    #[inline(always)]
    fn fetch_rom(&mut self, a: u32, halves: u32, access: u8) {
        if self.prefetch.on && self.prefetch.head == a {
            self.catch_up();
            self.prefetch.head += halves * 2;
            let p = &mut self.prefetch;
            if p.have >= halves {
                p.have -= halves;
                self.tick(1);
            } else {
                let each = self.rom_wait[(a >> 25 & 3) as usize][1];
                let need = (halves - p.have) as u64 * each - (self.now - p.since);
                p.have = 0;
                p.since = self.now + need;
                self.tick(need);
            }
            return;
        }
        self.stop_prefetch();
        let n = self.rom_time(a, halves as u64, access);
        if self.waitcnt & 0x4000 != 0 {
            self.prefetch = Prefetch { on: true, head: a + halves * 2, have: 0, since: self.now + n };
        }
        self.tick(n);
    }

    #[inline(always)]
    fn is_eeprom(&self, a: u32) -> bool {
        self.save.kind == Kind::Eeprom && a >> 24 == 0xD && (self.cart.rom.len() <= 16 << 20 || a & 0xFF_FFFF >= 0xFF_FF00)
    }
    #[inline(always)]
    fn rom16(&mut self, a: u32) -> u32 {
        let i = (a & 0x1FF_FFFE) as usize;
        if a >> 24 == 0xD && self.is_eeprom(a) {
            return self.save.eeprom_read() as u32;
        }
        if i >= 0xC4 && i < 0xCA && self.rtc.present {
            if let Some(v) = self.rtc.read(i as u32) {
                return v as u32;
            }
        }
        self.rom_peek16(a)
    }
    fn rom_peek16(&self, a: u32) -> u32 {
        let i = (a & 0x1FF_FFFE) as usize;
        match self.cart.rom.get(i..i + 2) {
            Some(b) => u16::from_le_bytes([b[0], b[1]]) as u32,
            // (With nothing there, the address is still on the lines.)
            None => a >> 1 & 0xFFFF,
        }
    }

    // MARK: Memory

    #[inline(always)]
    fn vram_place(&self, a: u32) -> Option<usize> {
        let i = (a & 0x1_FFFF) as usize;
        if i < 0x1_8000 {
            Some(i)
        } else if self.ppu.bitmap() && i < 0x1_C000 {
            None
        } else {
            Some(i - 0x8000)
        }
    }
    /// What's left on the bus where there's nothing to answer.
    fn open(&self) -> u32 {
        if self.after_dma {
            return self.bus;
        }
        let [last, before] = self.code;
        if self.code_wide {
            return last;
        }
        match self.code_at >> 24 {
            3 => if self.code_at & 2 == 0 { before << 16 | last } else { last << 16 | before },
            0 | 7 if self.code_at & 2 != 0 => last << 16 | before,
            _ => last * 0x1_0001,
        }
    }
    #[inline(always)]
    fn fetched(&mut self, a: u32, v: u32, wide: bool) {
        self.code = [v, self.code[0]];
        self.code_at = a;
        self.code_wide = wide;
        self.after_dma = false;
    }
    fn bios_read(&mut self, a: u32, access: u8) -> u32 {
        if a < BIOS_SIZE as u32 {
            // (Nobody can look at it but itself.)
            if access & CODE != 0 || self.code_at < BIOS_SIZE as u32 {
                let v = get32(&self.bios, a as usize & !3);
                if access & CODE != 0 {
                    self.bios_latch = v;
                }
                return v;
            }
            return self.bios_latch;
        }
        self.open()
    }

    #[inline(always)]
    fn load32(&mut self, a: u32, access: u8) -> u32 {
        let whole = a;
        let a = a & !3;
        let v = match a >> 24 {
            3 => { self.tick(1); get32(&self.iwram[..], a as usize & 0x7FFC) }
            8..=0xD => {
                if access & CODE != 0 {
                    self.fetch_rom(a, 2, access);
                } else {
                    self.stop_prefetch();
                    let n = self.rom_time(a, 2, access);
                    self.tick(n);
                }
                let i = (a & 0x1FF_FFFF) as usize;
                if i >= 0xCC && i + 4 <= self.cart.rom.len() && a >> 24 != 0xD { get32(&self.cart.rom, i) } else { self.rom16(a) | self.rom16(a + 2) << 16 }
            }
            2 => { self.tick(self.ewram_wait * 2); get32(&self.ewram[..], a as usize & 0x3_FFFC) }
            0 => { self.tick(1); self.bios_read(a, access) }
            4 => { self.tick(1); self.io_read(a) as u32 | (self.io_read(a + 2) as u32) << 16 }
            5 => { self.tick(2); get32(&self.ppu.pram, a as usize & 0x3FC) }
            6 => { self.tick(2); self.vram_place(a).map_or(0, |i| get32(&self.ppu.vram[..], i)) }
            7 => { self.tick(1); get32(&self.ppu.oam, a as usize & 0x3FC) }
            0xE | 0xF => { self.sram_time(); self.save.read(whole) as u32 * 0x0101_0101 }
            _ => { self.tick(1); self.open() }
        };
        if access & CODE != 0 {
            self.fetched(a, v, true);
        } else if !self.watches.is_empty() {
            self.watch(a, 4, v, false);
        }
        v
    }
    #[inline(always)]
    fn load16(&mut self, a: u32, access: u8) -> u32 {
        let whole = a;
        let a = a & !1;
        let v = match a >> 24 {
            3 => { self.tick(1); get16(&self.iwram[..], a as usize & 0x7FFE) }
            8..=0xD => {
                if access & CODE != 0 {
                    self.fetch_rom(a, 1, access);
                } else {
                    self.stop_prefetch();
                    let n = self.rom_time(a, 1, access);
                    self.tick(n);
                }
                self.rom16(a)
            }
            2 => { self.tick(self.ewram_wait); get16(&self.ewram[..], a as usize & 0x3_FFFE) }
            0 => { self.tick(1); self.bios_read(a, access) >> ((a & 2) * 8) & 0xFFFF }
            4 => { self.tick(1); self.io_read(a) as u32 }
            5 => { self.tick(1); get16(&self.ppu.pram, a as usize & 0x3FE) }
            6 => { self.tick(1); self.vram_place(a).map_or(0, |i| get16(&self.ppu.vram[..], i)) }
            7 => { self.tick(1); get16(&self.ppu.oam, a as usize & 0x3FE) }
            0xE | 0xF => { self.sram_time(); self.save.read(whole) as u32 * 0x0101 }
            _ => { self.tick(1); self.open() >> ((a & 2) * 8) & 0xFFFF }
        };
        if access & CODE != 0 {
            self.fetched(a, v, false);
        } else if !self.watches.is_empty() {
            self.watch(a, 2, v, false);
        }
        v
    }
    #[inline(always)]
    fn load8(&mut self, a: u32, access: u8) -> u32 {
        let v = match a >> 24 {
            3 => { self.tick(1); self.iwram[a as usize & 0x7FFF] as u32 }
            2 => { self.tick(self.ewram_wait); self.ewram[a as usize & 0x3_FFFF] as u32 }
            0xE | 0xF => { self.sram_time(); self.save.read(a) as u32 }
            _ => {
                let watches = std::mem::take(&mut self.watches);
                let v = self.load16(a, access) >> ((a & 1) * 8) & 0xFF;
                self.watches = watches;
                v
            }
        };
        if !self.watches.is_empty() {
            self.watch(a, 1, v, false);
        }
        v
    }
    fn sram_time(&mut self) {
        self.stop_prefetch();
        self.tick(self.sram_wait);
    }

    #[inline(always)]
    fn store32(&mut self, a: u32, v: u32, access: u8) {
        let whole = a;
        let a = a & !3;
        if !self.watches.is_empty() {
            self.watch(a, 4, v, true);
        }
        match a >> 24 {
            3 => { self.tick(1); self.iwram[a as usize & 0x7FFC..][..4].copy_from_slice(&v.to_le_bytes()) }
            2 => { self.tick(self.ewram_wait * 2); self.ewram[a as usize & 0x3_FFFC..][..4].copy_from_slice(&v.to_le_bytes()) }
            4 => { self.tick(1); self.io_write(a, v as u16, 0xFFFF); self.io_write(a + 2, (v >> 16) as u16, 0xFFFF) }
            5 => { self.tick(2); self.draw_now(); self.ppu.pram[a as usize & 0x3FC..][..4].copy_from_slice(&v.to_le_bytes()) }
            6 => { self.tick(2); if let Some(i) = self.vram_place(a) { self.ppu.vram[i..i + 4].copy_from_slice(&v.to_le_bytes()) } }
            7 => { self.tick(1); self.ppu.oam[a as usize & 0x3FC..][..4].copy_from_slice(&v.to_le_bytes()) }
            8..=0xD => {
                self.stop_prefetch();
                let n = self.rom_time(a, 2, access);
                self.tick(n);
                self.rom_write(a, v as u16);
                self.rom_write(a + 2, (v >> 16) as u16);
            }
            0xE | 0xF => { self.sram_time(); self.save.write(whole, (v >> ((whole & 3) * 8)) as u8) }
            _ => self.tick(1),
        }
    }
    #[inline(always)]
    fn store16(&mut self, a: u32, v: u16, access: u8) {
        let whole = a;
        let a = a & !1;
        if !self.watches.is_empty() {
            self.watch(a, 2, v as u32, true);
        }
        match a >> 24 {
            3 => { self.tick(1); self.iwram[a as usize & 0x7FFE..][..2].copy_from_slice(&v.to_le_bytes()) }
            2 => { self.tick(self.ewram_wait); self.ewram[a as usize & 0x3_FFFE..][..2].copy_from_slice(&v.to_le_bytes()) }
            4 => { self.tick(1); self.io_write(a, v, 0xFFFF) }
            5 => { self.tick(1); self.draw_now(); self.ppu.pram[a as usize & 0x3FE..][..2].copy_from_slice(&v.to_le_bytes()) }
            6 => { self.tick(1); if let Some(i) = self.vram_place(a) { self.ppu.vram[i..i + 2].copy_from_slice(&v.to_le_bytes()) } }
            7 => { self.tick(1); self.ppu.oam[a as usize & 0x3FE..][..2].copy_from_slice(&v.to_le_bytes()) }
            8..=0xD => {
                self.stop_prefetch();
                let n = self.rom_time(a, 1, access);
                self.tick(n);
                self.rom_write(a, v);
            }
            0xE | 0xF => { self.sram_time(); self.save.write(whole, (v >> ((whole & 1) * 8)) as u8) }
            _ => self.tick(1),
        }
    }
    fn store8(&mut self, a: u32, v: u8, access: u8) {
        if !self.watches.is_empty() {
            self.watch(a, 1, v as u32, true);
        }
        match a >> 24 {
            3 => { self.tick(1); self.iwram[a as usize & 0x7FFF] = v }
            2 => { self.tick(self.ewram_wait); self.ewram[a as usize & 0x3_FFFF] = v }
            4 => { self.tick(1); self.io_write(a & !1, v as u16 * 0x101, 0xFF << ((a & 1) * 8)) }
            // (Video memory hasn't got lines for single bytes: colours and backgrounds have it twice, and sprites not at all.)
            5 => { self.tick(1); self.draw_now(); let i = a as usize & 0x3FE; self.ppu.pram[i..i + 2].fill(v) }
            6 => {
                self.tick(1);
                if let Some(i) = self.vram_place(a & !1).filter(|i| *i < if self.ppu.bitmap() { 0x1_4000 } else { 0x1_0000 }) {
                    self.ppu.vram[i..i + 2].fill(v);
                }
            }
            7 => self.tick(1),
            8..=0xD => {
                self.stop_prefetch();
                let n = self.rom_time(a, 1, access);
                self.tick(n);
                self.rom_write(a & !1, v as u16 * 0x101);
            }
            0xE | 0xF => { self.sram_time(); self.save.write(a, v) }
            _ => self.tick(1),
        }
    }
    fn rom_write(&mut self, a: u32, v: u16) {
        if self.is_eeprom(a) {
            self.save.eeprom_write(v & 1 != 0);
        } else if self.rtc.present && matches!(a & 0x1FF_FFFF, 0xC4..=0xC9) {
            let t = self.seconds();
            self.rtc.write(a, v, t);
        }
    }

    /// The colours are about to change: what's been shown already had the old ones.
    #[inline(always)]
    fn draw_now(&mut self) {
        if self.ppu.line < HEIGHT as u16 && !self.in_hblank {
            let dot = self.dot() as usize;
            self.ppu.draw_to(dot);
        }
    }

    #[inline(never)]
    fn watch(&mut self, a: u32, size: u32, v: u32, write: bool) {
        let c = self.canonical(a);
        for i in 0..self.watches.len() {
            let w = self.watches[i];
            // (Once for each in an instruction is enough.)
            if (if write { w.write } else { w.read }) && c < w.from + w.length && w.from < c + size && !self.seen.iter().any(|s| s.id == w.id) {
                let was = (0..size).rev().fold(0, |t, i| t << 8 | self.peek8(a + i) as u32);
                self.seen.push(Seen { id: w.id, address: a, size, was, value: v, write, dma: self.in_dma });
            }
        }
    }

    // MARK: Registers

    fn dispstat(&self) -> u16 {
        let line = self.ppu.line;
        self.ppu.regs[ppu::DISPSTAT] & 0xFF38 | (line >= HEIGHT as u16 && line < LINES - 1) as u16 | (self.in_hblank as u16) << 1 | (self.matched as u16) << 2
    }

    /// Half a register, or nothing if it can't be read.
    fn io_get(&self, a: u32) -> Option<u16> {
        let r = a & 0xFF_FFFE;
        Some(match r {
            0x00 => self.ppu.regs[0],
            0x02 => self.ppu.regs[1],
            0x04 => self.dispstat(),
            0x06 => self.ppu.line,
            0x08 | 0x0A => self.ppu.regs[r as usize / 2] & 0xDFFF,
            0x0C | 0x0E => self.ppu.regs[r as usize / 2],
            0x48 | 0x4A => self.ppu.regs[r as usize / 2] & 0x3F3F,
            0x50 => self.ppu.regs[ppu::BLDCNT] & 0x3FFF,
            0x52 => self.ppu.regs[ppu::BLDALPHA] & 0x1F1F,
            0x60..=0x8A | 0x90..=0x9E if r != 0x8C && r != 0x8E => self.apu.read((r as usize - 0x60) / 2),
            0xB8 | 0xC4 | 0xD0 | 0xDC => 0,
            0xBA | 0xC6 | 0xD2 | 0xDE => self.channels[(r as usize - 0xBA) / 12].control,
            0x100 | 0x104 | 0x108 | 0x10C => self.timer_count((r as usize - 0x100) / 4),
            0x102 | 0x106 | 0x10A | 0x10E => self.timers[(r as usize - 0x100) / 4].next.1,
            0x120..=0x12A | 0x134..=0x15A => self.serial_read(r)?,
            0x130 => !self.buttons & 0x3FF,
            0x132 => self.keycnt,
            0x200 => self.ie,
            0x202 => self.iflag,
            0x204 => self.waitcnt,
            0x206 | 0x20A => 0,
            0x208 => self.ime as u16,
            0x300 => self.postflg as u16,
            0x302 => 0,
            _ if r & 0xFFFF == 0x800 => self.memcnt as u16,
            _ if r & 0xFFFF == 0x802 => (self.memcnt >> 16) as u16,
            0xFFF780 if self.listening => 0x1DEA,
            _ => return None,
        })
    }
    fn io_read(&mut self, a: u32) -> u16 {
        if (0x60..0xA0).contains(&(a & 0xFF_FFFF)) {
            self.apu.run_to(self.now);
        }
        self.io_get(a).unwrap_or_else(|| (self.open() >> ((a & 2) * 8)) as u16)
    }

    pub fn io_write(&mut self, a: u32, v: u16, mask: u16) {
        let r = (a & 0xFF_FFFE) as usize;
        let put = |old: u16| old & !mask | v & mask;
        match r {
            0..=0x56 => {
                self.draw_now();
                if self.log_changes && self.changes_now.len() < 20_000 {
                    self.changes_now.push(Change { line: self.ppu.line, dot: self.dot(), register: r as u16, value: v, dma: self.in_dma });
                }
                let i = r / 2;
                match r {
                    0x06 => return,
                    // (Only the BIOS can choose the Game Boy's mode.)
                    0x00 => self.ppu.regs[0] = put(self.ppu.regs[0]) & 0xFFF7,
                    0x04 => {
                        self.ppu.regs[i] = put(self.ppu.regs[i]) & 0xFF38;
                        self.compare();
                    }
                    _ => self.ppu.regs[i] = put(self.ppu.regs[i]),
                }
                if (0x20..0x40).contains(&r) {
                    let v = self.ppu.regs[i];
                    let t = &mut self.ppu.turn[(r - 0x20) / 16];
                    let low = |x: i32| x & !0xFFFF | v as i32;
                    let high = |x: i32| (x & 0xFFFF) | ((v << 4) as i16 as i32) << 12;
                    match r & 15 {
                        0 => t.pa = v as i16,
                        2 => t.pb = v as i16,
                        4 => t.pc = v as i16,
                        6 => t.pd = v as i16,
                        8 => t.x = low(t.x),
                        10 => t.x = high(t.x),
                        12 => t.y = low(t.y),
                        _ => t.y = high(t.y),
                    }
                    // Where it starts is used from the next line on.
                    if r & 8 != 0 {
                        t.written[r >> 2 & 1] = true;
                    }
                }
            }
            0x60..=0xA6 => self.apu.write((r - 0x60) / 2, v, mask, self.now),
            0xB0..=0xDE => {
                let n = (r - 0xB0) / 12;
                let c = &mut self.channels[n];
                let low = |x: u32| x & 0xFFFF_0000 | put(x as u16) as u32;
                let high = |x: u32, most: u16| x & 0xFFFF | ((put((x >> 16) as u16) & most) as u32) << 16;
                match (r - 0xB0) % 12 {
                    0 => c.from = low(c.from),
                    2 => c.from = high(c.from, if n == 0 { 0x7FF } else { 0xFFF }),
                    4 => c.to = low(c.to),
                    6 => c.to = high(c.to, if n == 3 { 0xFFF } else { 0x7FF }),
                    8 => c.count = put(c.count),
                    _ => self.set_dma(n, v, mask),
                }
            }
            0x100..=0x10E => {
                let n = (r - 0x100) / 4;
                let next = &mut self.timers[n].next;
                if r & 2 == 0 { next.0 = put(next.0) } else { next.1 = put(next.1) & if n == 0 { 0xC3 } else { 0xC7 } }
                self.at(TIMER_SET, self.now + 1);
            }
            0x120..=0x12A | 0x134..=0x15A => self.serial_write(r as u32, v, mask),
            0x132 => {
                self.keycnt = put(self.keycnt) & 0xC3FF;
                self.check_keys();
            }
            0x200 => {
                self.ie = put(self.ie) & 0x3FFF;
                self.ask();
            }
            0x202 => {
                self.iflag &= !(v & mask);
                self.ask();
            }
            0x204 => {
                self.waitcnt = put(self.waitcnt) & 0x5FFF;
                self.set_waits();
                if self.waitcnt & 0x4000 == 0 {
                    self.prefetch.on = false;
                }
            }
            0x208 => {
                self.ime = put(self.ime as u16) & 1 != 0;
                self.ask();
            }
            // Only the BIOS can stop the processor.
            0x300 if self.code_at < BIOS_SIZE as u32 => {
                if mask & 0xFF != 0 {
                    self.postflg |= v as u8 & 1;
                }
                if mask & 0xFF00 != 0 {
                    self.halted = if v & 0x8000 != 0 { Halt::Stop } else { Halt::Halt };
                }
            }
            _ if r & 0xFFFF == 0x800 => self.memcnt = self.memcnt & 0xFFFF_0000 | put(self.memcnt as u16) as u32 & 0x2F,
            _ if r & 0xFFFF == 0x802 => {
                self.memcnt = self.memcnt & 0xFFFF | ((put((self.memcnt >> 16) as u16) & 0xFF00) as u32) << 16;
                self.ewram_wait = 16 - (self.memcnt >> 24 & 15) as u64;
            }
            0xFFF600..=0xFFF6FE if self.listening => {
                let i = r - 0xFFF600;
                if mask & 0xFF != 0 { self.message[i] = v as u8 }
                if mask & 0xFF00 != 0 { self.message[i + 1] = (v >> 8) as u8 }
            }
            0xFFF700 if self.listening && v & 0x100 != 0 => {
                let n = self.message.iter().position(|c| *c == 0).unwrap_or(256);
                if self.messages.len() < 10_000 {
                    self.messages.push(String::from_utf8_lossy(&self.message[..n]).into_owned());
                }
                self.message.fill(0);
            }
            0xFFF780 => self.listening = v == 0xC0DE,
            _ => {}
        }
    }

    // MARK: The link port, with nobody at the other end

    fn serial_mode(&self) -> u8 {
        let (rcnt, cnt) = (self.serial[0x14 / 2], self.serial[8 / 2]);
        // 0 a word or a byte, 1 several consoles, 2 a UART, 3 plain wires, 4 the JOY bus.
        if rcnt & 0x8000 != 0 { if rcnt & 0x4000 != 0 { 4 } else { 3 } } else { match cnt >> 12 & 3 { 0 | 1 => 0, 2 => 1, _ => 2 } }
    }
    fn serial_read(&self, r: u32) -> Option<u16> {
        let v = self.serial[(r as usize - 0x120) / 2];
        let mode = self.serial_mode();
        Some(match r {
            0x120 | 0x122 => if mode == 1 || mode == 0 && self.serial[4] & 0x1000 != 0 { v } else { 0 },
            0x124 | 0x126 => if mode == 1 { v } else { 0 },
            0x128 => v & 0x7F8F | if mode == 2 { 0x20 } else { 0 },
            0x12A => if mode == 2 { 0 } else { v },
            // (With nothing plugged in, some of the lines are low whatever's written.)
            0x134 => v & match mode { 0 => !10, 4 => !3, _ => !0 },
            0x140 | 0x158 => v,
            0x136 | 0x142 | 0x150..=0x156 | 0x15A => 0,
            _ => return None,
        })
    }
    fn serial_write(&mut self, r: u32, v: u16, mask: u16) {
        let i = (r as usize - 0x120) / 2;
        let new = self.serial[i] & !mask | v & mask;
        match r {
            0x128 => {
                let was = self.serial[i];
                self.serial[i] = new & 0x7FFF;
                match self.serial_mode() {
                    0 if new & 0x80 != 0 && was & 0x80 == 0 => {
                        // (With the clock coming from here, it goes whether or not there's anyone listening.)
                        if new & 1 != 0 {
                            let bits = if new & 0x1000 != 0 { 32 } else { 8 };
                            self.at(SERIAL_DONE, self.now + 5 + bits * if new & 2 != 0 { 8 } else { 64 });
                        }
                    }
                    1 if new & 0x80 != 0 && was & 0x80 == 0 => self.at(SERIAL_DONE, self.now + 5 + [31_976, 8378, 5750, 3140][(new & 3) as usize]),
                    _ => {}
                }
                if new & 0x80 == 0 {
                    self.at(SERIAL_DONE, NEVER);
                }
            }
            0x120..=0x126 => if self.serial_mode() == 0 && self.serial[4] & 0x1000 != 0 { self.serial[i] = new },
            0x134 => self.serial[i] = new & 0xC1FF,
            0x140 => self.serial[i] = self.serial[i] & !(new & 7) & 7 | new & 0x40,
            0x158 => self.serial[i] = new & 0x30,
            _ => self.serial[i] = new,
        }
    }
    fn serial_done(&mut self) {
        let c = self.serial[4];
        if self.serial_mode() == 1 {
            // (Ones are all there is on the other lines.)
            self.serial[0] = self.serial[5];
            self.serial[1..4].fill(0xFFFF);
        } else if c & 0x1000 != 0 {
            self.serial[..2].fill(0xFFFF);
        } else {
            self.serial[5] = 0xFF;
        }
        self.serial[4] &= !0x80;
        if c & 0x4000 != 0 {
            self.raise(SERIAL);
        }
    }

    // MARK: For the debugger

    /// The one address for memory that's in many places: so a breakpoint on one's on them all.
    pub fn canonical(&self, a: u32) -> u32 {
        match a >> 24 {
            2 => 0x0200_0000 | a & 0x3_FFFF,
            3 => 0x0300_0000 | a & 0x7FFF,
            5 | 7 => a & 0x0F00_03FF,
            6 => 0x0600_0000 | self.vram_place(a).map_or(a & 0x1_FFFF, |i| i as u32),
            8..=0xD => 0x0800_0000 | a & 0x1FF_FFFF,
            0xE | 0xF => 0x0E00_0000 | a & 0xFFFF,
            _ => a,
        }
    }
    /// Whether there's memory there, to run or to change.
    pub fn is_memory(&self, a: u32) -> bool {
        match a >> 24 { 0 => a < BIOS_SIZE as u32, 2 | 3 | 5 | 6 | 7 => true, 8..=0xD => (a as usize & 0x1FF_FFFF) < self.cart.rom.len(), _ => false }
    }
    /// What's there, without its noticing.
    pub fn peek8(&self, a: u32) -> u8 {
        match a >> 24 {
            0 if a < BIOS_SIZE as u32 => self.bios[a as usize],
            2 => self.ewram[a as usize & 0x3_FFFF],
            3 => self.iwram[a as usize & 0x7FFF],
            4 => (self.io_peek(a) >> ((a & 1) * 8)) as u8,
            5 => self.ppu.pram[a as usize & 0x3FF],
            6 => self.vram_place(a).map_or(0, |i| self.ppu.vram[i]),
            7 => self.ppu.oam[a as usize & 0x3FF],
            8..=0xD => (self.rom_peek16(a) >> ((a & 1) * 8)) as u8,
            0xE | 0xF if self.save.kind != Kind::Eeprom => self.save.data.get(a as usize & 0xFFFF & self.save.data.len().wrapping_sub(1)).copied().unwrap_or(0xFF),
            _ => 0,
        }
    }
    /// A register, even one programs can't read: then it's what was last written.
    pub fn io_peek(&self, a: u32) -> u16 {
        let r = a & 0xFF_FFFE;
        let c = |n: u32| &self.channels[(n as usize - 0xB0) / 12];
        match r {
            0x10..=0x56 => self.ppu.regs[r as usize / 2],
            0xB0..=0xDF => match (r - 0xB0) % 12 { 0 => c(r).from as u16, 2 => (c(r).from >> 16) as u16, 4 => c(r).to as u16, 6 => (c(r).to >> 16) as u16, 8 => c(r).count, _ => c(r).control },
            _ => self.io_get(r).unwrap_or(0),
        }
    }
    pub fn peek16(&self, a: u32) -> u16 {
        self.peek8(a) as u16 | (self.peek8(a.wrapping_add(1)) as u16) << 8
    }
    pub fn peek32(&self, a: u32) -> u32 {
        self.peek16(a) as u32 | (self.peek16(a.wrapping_add(2)) as u32) << 16
    }
    /// Changes memory from outside: even the ROM, though only this copy of it.
    pub fn poke8(&mut self, a: u32, v: u8) -> bool {
        match a >> 24 {
            2 => self.ewram[a as usize & 0x3_FFFF] = v,
            3 => self.iwram[a as usize & 0x7FFF] = v,
            4 => self.io_write(a & !1, v as u16 * 0x101, 0xFF << ((a & 1) * 8)),
            5 => self.ppu.pram[a as usize & 0x3FF] = v,
            6 => match self.vram_place(a) { Some(i) => self.ppu.vram[i] = v, None => return false },
            7 => self.ppu.oam[a as usize & 0x3FF] = v,
            8..=0xD => {
                let i = a as usize & 0x1FF_FFFF;
                let Some(old) = self.cart.rom.get(i) else { return false };
                if *old != v {
                    Arc::make_mut(&mut self.cart).rom[i] = v;
                }
            }
            0xE | 0xF if matches!(self.save.kind, Kind::Sram | Kind::Flash64 | Kind::Flash128) => {
                let n = self.save.data.len() - 1;
                self.save.data[a as usize & 0xFFFF & n] = v;
            }
            _ => return false,
        }
        true
    }
    /// Which channels' sound the last bits of the frame had in it are apart from this: see `Apu`.
    pub fn channel_name(n: usize) -> &'static str {
        apu::CHANNELS[n]
    }
    /// As the BIOS leaves things for a cartridge.
    pub fn skip_opening(&mut self) {
        self.postflg = 1;
        self.serial[0x14 / 2] = 0x8000;
        self.bios_latch = 0xE129_F000;
        self.code_at = 0x0800_0000;
    }
}

impl Board {
    /// DMA goes first. After it, whatever it was isn't in sequence any more.
    #[inline(always)]
    fn give_way(&mut self, access: u8) -> u8 {
        if self.going == 0 {
            return access;
        }
        self.run_dma();
        access & !SEQ
    }
}

impl cpu::Bus for Board {
    #[inline(always)]
    fn read8(&mut self, a: u32, access: u8) -> u32 {
        let access = self.give_way(access);
        self.load8(a, access)
    }
    #[inline(always)]
    fn read16(&mut self, a: u32, access: u8) -> u32 {
        let access = self.give_way(access);
        self.load16(a, access)
    }
    #[inline(always)]
    fn read32(&mut self, a: u32, access: u8) -> u32 {
        let access = self.give_way(access);
        self.load32(a, access)
    }
    #[inline(always)]
    fn write8(&mut self, a: u32, v: u8, access: u8) {
        let access = self.give_way(access);
        self.store8(a, v, access)
    }
    #[inline(always)]
    fn write16(&mut self, a: u32, v: u16, access: u8) {
        let access = self.give_way(access);
        self.store16(a, v, access)
    }
    #[inline(always)]
    fn write32(&mut self, a: u32, v: u32, access: u8) {
        let access = self.give_way(access);
        self.store32(a, v, access)
    }
    #[inline(always)]
    fn idle(&mut self) {
        if self.going != 0 { self.run_dma() }
        self.tick(1);
    }
    #[inline(always)]
    fn irq(&self) -> bool {
        self.asking
    }
}

impl Sync for Halt {
    fn sync(&mut self, s: &mut State) {
        let mut v = *self as u8;
        v.sync(s);
        *self = match v { 0 => Halt::No, 1 => Halt::Halt, _ => Halt::Stop };
    }
}

impl Sync for Board {
    fn sync(&mut self, s: &mut State) {
        s.bytes(&mut self.ewram[..]);
        s.bytes(&mut self.iwram[..]);
        self.ppu.sync(s);
        self.apu.sync(s);
        self.save.sync(s);
        self.rtc.sync(s);
        self.now.sync(s);
        self.when.sync(s);
        self.line_start.sync(s);
        self.in_hblank.sync(s);
        self.matched.sync(s);
        self.ie.sync(s);
        self.iflag.sync(s);
        self.ime.sync(s);
        self.asking.sync(s);
        self.soon.sync(s);
        self.soon_count.sync(s);
        self.halted.sync(s);
        self.postflg.sync(s);
        self.waitcnt.sync(s);
        self.memcnt.sync(s);
        self.prefetch.sync(s);
        self.channels.sync(s);
        self.waiting.sync(s);
        self.going.sync(s);
        self.after_dma.sync(s);
        self.bus.sync(s);
        self.timers.sync(s);
        self.keycnt.sync(s);
        self.buttons.sync(s);
        self.keys_were.sync(s);
        self.serial.sync(s);
        self.code.sync(s);
        self.code_at.sync(s);
        self.code_wide.sync(s);
        self.bios_latch.sync(s);
        self.frame_number.sync(s);
        self.frame_ready.sync(s);
        if s.loading() {
            self.set_waits();
            self.ewram_wait = 16 - (self.memcnt >> 24 & 15) as u64;
            self.next = self.when.iter().copied().fold(NEVER, u64::min);
            (self.waiting, self.going) = (self.waiting & 15, self.going & 15);
            self.soon_count = self.soon_count.min(4);
        }
    }
}
