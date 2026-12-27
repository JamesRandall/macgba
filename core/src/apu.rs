//! The sound: the Game Boy's four channels, two more that play samples as
//! programs send them, and the mixer.

use crate::state::{State, Sync};
use crate::sync_fields;

/// What the host's given: a pair of numbers this many times a second, whatever rate the program's mixer runs at.
pub const SAMPLE_HZ: u32 = 65_536;
const STEP: u64 = 256;
/// The envelopes, sweeps and lengths go by this: 512 a second.
const BEAT: u64 = 32_768;

pub const CHANNELS: [&str; 6] = ["Pulse 1", "Pulse 2", "Wave", "Noise", "Direct A", "Direct B"];
const DUTY: [u8; 4] = [0b0000_0001, 0b0000_0011, 0b0000_1111, 0b1111_1100];

/// What the pulses, the wave and the noise have in common.
#[derive(Clone, Default, Debug)]
pub struct Voice {
    pub on: bool,
    /// Clocks until the next step, and which it's at.
    left: i32,
    pub at: u16,
    pub length: u16,
    pub volume: u8,
    beat: u8,
    /// Pulse 1's sweep.
    shadow: u16,
    sweep_beat: u8,
    sweeping: bool,
    /// The noise.
    shift: u16,
}
sync_fields!(Voice { on, left, at, length, volume, beat, shadow, sweep_beat, sweeping, shift });

/// A queue of samples: eight words that the processor or DMA fills, and one being played.
#[derive(Clone, Default)]
pub struct Fifo {
    words: [u32; 8],
    from: u8,
    pub count: u8,
    playing: u32,
    left: u8,
    pub sample: i8,
}
sync_fields!(Fifo { words, from, count, playing, left, sample });
impl Fifo {
    fn clear(&mut self) {
        *self = Fifo { sample: 0, ..Fifo::default() };
    }
    /// Part of a word, or all of it: only what's written changes.
    fn write(&mut self, at: u32, v: u16) {
        let i = (self.from + self.count & 7) as usize;
        let shift = (at & 2) * 8;
        self.words[i] = self.words[i] & !(0xFFFF << shift) | (v as u32) << shift;
        if at & 2 != 0 {
            if self.count < 7 { self.count += 1 } else { self.clear() }
        }
    }
    fn next(&mut self) {
        if self.left == 0 {
            if self.count == 0 {
                return;
            }
            (self.playing, self.left) = (self.words[self.from as usize], 4);
            self.from = self.from + 1 & 7;
            self.count -= 1;
        }
        self.sample = self.playing as i8;
        self.playing >>= 8;
        self.left -= 1;
    }
}

pub struct Apu {
    /// $04000060 to $040000AF, in halves.
    pub regs: [u16; 0x28],
    pub voices: [Voice; 4],
    pub fifo: [Fifo; 2],
    /// The wave's two banks.
    pub wave: [[u8; 16]; 2],
    now: u64,
    next: u64,
    beat: u64,
    beats: u8,
    /// Samples of the mixer's that haven't made up one of the host's yet.
    sum: [i32; 2],
    parts: u8,
    held: [i16; 2],
    pub output: Vec<i16>,
    /// Those the user's silenced, and how loud each was last.
    pub muted: u8,
    pub levels: [i16; 6],
}

const SWEEP: usize = 0;
const CNT1: usize = 1;
const CNT1X: usize = 2;
const CNT2: usize = 4;
const CNT2X: usize = 6;
const CNT3: usize = 8;
const CNT3H: usize = 9;
const CNT3X: usize = 10;
const CNT4: usize = 12;
const CNT4H: usize = 14;
pub const LOUD: usize = 16;
pub const MIX: usize = 17;
pub const MASTER: usize = 18;
pub const BIAS: usize = 20;

impl Default for Apu {
    fn default() -> Apu {
        let mut a = Apu {
            regs: [0; 0x28], voices: Default::default(), fifo: Default::default(), wave: [[0; 16]; 2], now: 0, next: STEP, beat: BEAT, beats: 0, sum: [0; 2], parts: 0, held: [0; 2], output: vec![], muted: 0, levels: [0; 6],
        };
        a.regs[BIAS] = 0x200;
        a
    }
}

impl Apu {
    pub fn on(&self) -> bool {
        self.regs[MASTER] & 0x80 != 0
    }
    /// How many times a second the mixer runs.
    pub fn rate(&self) -> u32 {
        32_768 << (self.regs[BIAS] >> 14)
    }
    /// How long a step of a channel is, in clocks.
    pub fn period(&self, n: usize) -> i32 {
        let f = |r: usize| 2048 - (self.regs[r] & 0x7FF) as i32;
        match n {
            0 => f(CNT1X) * 16,
            1 => f(CNT2X) * 16,
            2 => f(CNT3X) * 8,
            _ => {
                let c = self.regs[CNT4H];
                let r = (c & 7) as i32;
                (if r == 0 { 32 } else { r * 64 }) << (c >> 4 & 15)
            }
        }
    }
    /// The note a channel's playing, if it's one.
    pub fn hz(&self, n: usize) -> f64 {
        let steps = match n { 0 | 1 => 8.0, 2 => if self.regs[CNT3] & 0x20 != 0 { 64.0 } else { 32.0 }, _ => 1.0 };
        16_777_216.0 / self.period(n) as f64 / steps
    }

    /// Brings it up to a time. It makes no difference how often.
    pub fn run_to(&mut self, now: u64) {
        while self.next <= now {
            let at = self.next;
            self.go(at);
            self.mix();
            // The mixer's own rate can be half the host's, the same, or more.
            self.next = at + self.step();
        }
        self.go(now);
    }
    fn step(&self) -> u64 {
        512 >> (self.regs[BIAS] >> 14)
    }

    /// Moves every channel on, with nothing to be heard from it.
    fn go(&mut self, to: u64) {
        while self.beat <= to {
            let at = self.beat;
            self.steps((at - self.now) as i32);
            self.now = at;
            self.beat += BEAT;
            if self.on() {
                self.tick();
            }
        }
        self.steps((to - self.now) as i32);
        self.now = to;
    }
    fn steps(&mut self, clocks: i32) {
        if clocks == 0 {
            return;
        }
        for n in 0..4 {
            if !self.voices[n].on {
                continue;
            }
            let period = self.period(n);
            let wide = self.regs[CNT4H] & 8 != 0;
            let v = &mut self.voices[n];
            v.left -= clocks;
            while v.left <= 0 {
                v.left += period;
                if n == 3 {
                    let bit = (v.shift ^ v.shift >> 1) & 1;
                    v.shift = v.shift >> 1 | bit << 14;
                    if wide {
                        v.shift = v.shift & !0x40 | bit << 6;
                    }
                } else {
                    v.at = v.at + 1 & if n == 2 { 63 } else { 7 };
                }
            }
        }
    }

    /// One of the 512 beats a second.
    fn tick(&mut self) {
        let b = self.beats;
        self.beats = b + 1 & 7;
        if b & 1 == 0 {
            for (n, r) in [(0, CNT1X), (1, CNT2X), (2, CNT3X), (3, CNT4H)] {
                let v = &mut self.voices[n];
                if self.regs[r] & 0x4000 != 0 && v.length > 0 {
                    v.length -= 1;
                    v.on &= v.length > 0;
                }
            }
        }
        if b & 3 == 2 {
            self.sweep();
        }
        if b == 7 {
            for (n, r) in [(0, CNT1), (1, CNT2), (3, CNT4)] {
                let c = self.regs[r];
                let (v, every) = (&mut self.voices[n], (c >> 8 & 7) as u8);
                if every == 0 {
                    continue;
                }
                v.beat = v.beat.saturating_sub(1);
                if v.beat == 0 {
                    v.beat = every;
                    v.volume = if c & 0x800 != 0 { (v.volume + 1).min(15) } else { v.volume.saturating_sub(1) };
                }
            }
        }
    }
    fn swept(&mut self) -> u16 {
        let c = self.regs[SWEEP];
        let by = self.voices[0].shadow >> (c & 7);
        let f = if c & 8 != 0 { self.voices[0].shadow.wrapping_sub(by) } else { self.voices[0].shadow + by };
        if f > 2047 {
            self.voices[0].on = false;
        }
        f
    }
    fn sweep(&mut self) {
        let c = self.regs[SWEEP];
        let every = (c >> 4 & 7) as u8;
        if !self.voices[0].sweeping {
            return;
        }
        self.voices[0].sweep_beat = self.voices[0].sweep_beat.saturating_sub(1);
        if self.voices[0].sweep_beat == 0 {
            self.voices[0].sweep_beat = if every == 0 { 8 } else { every };
            if every != 0 {
                let f = self.swept();
                if f <= 2047 && c & 7 != 0 {
                    self.voices[0].shadow = f;
                    self.regs[CNT1X] = self.regs[CNT1X] & !0x7FF | f;
                    self.swept();
                }
            }
        }
    }

    /// What a channel's putting out: the Game Boy's from -15 to 15, and the others' whole samples.
    fn level(&self, n: usize) -> i32 {
        match n {
            0..=1 => {
                let v = &self.voices[n];
                let duty = self.regs[if n == 0 { CNT1 } else { CNT2 }] >> 6 & 3;
                if !v.on { 0 } else if DUTY[duty as usize] >> v.at & 1 != 0 { v.volume as i32 } else { -(v.volume as i32) }
            }
            2 => {
                let v = &self.voices[2];
                let c = self.regs[CNT3];
                if !v.on || c & 0x80 == 0 {
                    return 0;
                }
                let bank = if c & 0x20 != 0 { (c >> 6 & 1 ^ v.at >> 5 & 1) as usize } else { (c >> 6 & 1) as usize };
                let b = self.wave[bank][(v.at >> 1 & 15) as usize];
                let s = (if v.at & 1 != 0 { b & 15 } else { b >> 4 }) as i32 * 2 - 15;
                match self.regs[CNT3H] >> 13 { 0 => 0, 1 => s, 2 => s >> 1, 3 => s >> 2, _ => s * 3 / 4 }
            }
            3 => {
                let v = &self.voices[3];
                if !v.on { 0 } else if v.shift & 1 == 0 { v.volume as i32 } else { -(v.volume as i32) }
            }
            _ => self.fifo[n - 4].sample as i32,
        }
    }

    /// One sample of the mixer's.
    fn mix(&mut self) {
        let (loud, mix) = (self.regs[LOUD], self.regs[MIX]);
        let mut out = [0i32; 2];
        if self.on() {
            for n in 0..6 {
                let v = self.level(n);
                self.levels[n] = v as i16;
                if self.muted >> n & 1 != 0 {
                    continue;
                }
                for side in 0..2 {
                    // (Right's first, in the register.)
                    let (r, l) = (1 - side, side);
                    if n < 4 {
                        if loud >> (8 + r * 4 + n) & 1 == 0 { continue }
                        let master = (loud >> (r * 4) & 7) as i32 + 1;
                        out[l] += v * master * match mix & 3 { 0 => 1, 1 => 2, _ => 4 };
                    } else {
                        if mix >> (8 + (n - 4) * 4 + r) & 1 == 0 { continue }
                        out[l] += v * if mix >> (n - 2) & 1 != 0 { 16 } else { 8 };
                    }
                }
            }
        } else {
            self.levels = [0; 6];
        }
        // Ten bits about the bias, less those lost to going faster.
        let bias = (self.regs[BIAS] & 0x3FE) as i32;
        let lost = self.regs[BIAS] >> 14;
        let out = out.map(|v| ((v >> 2) + bias).clamp(0, 0x3FF) >> lost << lost).map(|v| v - bias);
        self.sum = [self.sum[0] + out[0], self.sum[1] + out[1]];
        self.parts += 1;
        let whole = match lost { 0 | 1 => 1, 2 => 2, _ => 4 };
        if self.parts >= whole {
            self.held = self.sum.map(|v| (v * 60 / whole as i32).clamp(-32768, 32767) as i16);
            (self.sum, self.parts) = ([0; 2], 0);
            // (Someone's got to take it: but if nobody does, it isn't kept for ever.)
            if self.output.len() < 1 << 20 {
                self.output.extend(self.held);
                if lost == 0 {
                    self.output.extend(self.held);
                }
            }
        }
    }

    /// A timer that one or both of the sample channels go by has gone round. Says which want more.
    pub fn timer(&mut self, timer: u16, now: u64) -> [bool; 2] {
        let mix = self.regs[MIX];
        let uses = [mix >> 10 & 1 == timer, mix >> 14 & 1 == timer];
        if !self.on() || !(uses[0] || uses[1]) {
            return [false; 2];
        }
        self.run_to(now);
        [0, 1].map(|i| {
            if !uses[i] {
                return false;
            }
            self.fifo[i].next();
            self.fifo[i].count <= 3
        })
    }

    // MARK: Registers

    pub fn read(&self, i: usize) -> u16 {
        match i {
            0x18..=0x1F => {
                let b = &self.wave[(self.regs[CNT3] >> 6 & 1 ^ 1) as usize];
                let i = (i - 0x18) * 2;
                b[i] as u16 | (b[i + 1] as u16) << 8
            }
            MASTER => self.regs[MASTER] & 0x80 | (0..4).fold(0, |v, n| v | (self.voices[n].on as u16) << n),
            _ => self.regs[i] & match i { SWEEP => 0x7F, CNT1 | CNT2 => 0xFFC0, CNT1X | CNT2X | CNT3X => 0x4000, CNT3 => 0xE0, CNT3H => 0xE000, CNT4 => 0xFF00, CNT4H => 0x40FF, LOUD => 0xFF77, MIX => 0x770F, BIAS => 0xC3FE, _ => 0 },
        }
    }

    /// Half a register: `mask` says which bytes of it are being written.
    pub fn write(&mut self, i: usize, v: u16, mask: u16, now: u64) {
        self.run_to(now);
        if (0x20..0x24).contains(&i) {
            // (Bytes on their own aren't something programs send.)
            return self.fifo[(i - 0x20) / 2].write((i as u32 & 1) * 2, v);
        }
        if (0x18..0x20).contains(&i) {
            let b = &mut self.wave[(self.regs[CNT3] >> 6 & 1 ^ 1) as usize];
            let i = (i - 0x18) * 2;
            if mask & 0xFF != 0 { b[i] = v as u8 }
            if mask & 0xFF00 != 0 { b[i + 1] = (v >> 8) as u8 }
            return;
        }
        // Switched off, the Game Boy's part can't be written to.
        if !self.on() && i < MIX {
            return;
        }
        self.regs[i] = self.regs[i] & !mask | v & mask;
        let v = self.regs[i];
        let low = mask & 0xFF != 0;
        let start = mask & 0x8000 != 0 && v & 0x8000 != 0;
        match i {
            CNT1 | CNT2 | CNT4 => {
                let n = match i { CNT1 => 0, CNT2 => 1, _ => 3 };
                if low {
                    self.voices[n].length = 64 - (v & 63);
                }
                // (With no volume and none to come, it's off altogether.)
                if v & 0xF800 == 0 {
                    self.voices[n].on = false;
                }
            }
            CNT3 if v & 0x80 == 0 => self.voices[2].on = false,
            CNT3H if low => self.voices[2].length = 256 - (v & 255),
            CNT1X | CNT2X | CNT3X | CNT4H if start => {
                self.regs[i] &= 0x7FFF;
                self.start(match i { CNT1X => 0, CNT2X => 1, CNT3X => 2, _ => 3 });
            }
            MIX => {
                for (n, bit) in [(0, 0x800), (1, 0x8000)] {
                    if v & bit != 0 && mask & bit != 0 {
                        self.fifo[n].clear();
                    }
                }
                self.regs[MIX] &= 0x770F;
            }
            MASTER => {
                self.regs[MASTER] = v & 0x80;
                if v & 0x80 == 0 {
                    self.regs[..MIX].fill(0);
                    self.voices = Default::default();
                    self.fifo.iter_mut().for_each(Fifo::clear);
                }
            }
            _ => {}
        }
    }

    fn start(&mut self, n: usize) {
        let period = self.period(n);
        let c = self.regs[[CNT1, CNT2, CNT3, CNT4][n]];
        let v = &mut self.voices[n];
        v.on = if n == 2 { c & 0x80 != 0 } else { c & 0xF800 != 0 };
        v.left = period;
        if v.length == 0 {
            v.length = if n == 2 { 256 } else { 64 };
        }
        v.volume = (c >> 12) as u8;
        v.beat = (c >> 8 & 7) as u8;
        match n {
            0 => {
                let s = self.regs[SWEEP];
                v.shadow = self.regs[CNT1X] & 0x7FF;
                v.sweep_beat = if s >> 4 & 7 == 0 { 8 } else { (s >> 4 & 7) as u8 };
                v.sweeping = s & 0x77 != 0;
                if s & 7 != 0 {
                    self.swept();
                }
            }
            2 => v.at = 0,
            3 => v.shift = 0x7FFF,
            _ => {}
        }
    }
}

impl Sync for Apu {
    fn sync(&mut self, s: &mut State) {
        self.regs.sync(s);
        self.voices.sync(s);
        self.fifo.sync(s);
        self.wave.sync(s);
        self.now.sync(s);
        self.next.sync(s);
        self.beat.sync(s);
        self.beats.sync(s);
        self.sum.sync(s);
        self.parts.sync(s);
        if s.loading() {
            for f in &mut self.fifo {
                (f.from, f.count, f.left) = (f.from & 7, f.count.min(8), f.left.min(4));
            }
            self.voices.iter_mut().for_each(|v| (v.at, v.volume) = (v.at & 63, v.volume & 15));
        }
    }
}
