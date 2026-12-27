//! What cartridges keep games on: battery-backed memory, flash chips and
//! EEPROMs.

use crate::cart::find;
use crate::state::{State, Sync};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    None,
    Sram,
    Flash64,
    Flash128,
    /// Of 512 bytes or 8K: only what the program does with it says which.
    Eeprom,
}
impl Kind {
    /// The libraries that do the saving say what they are.
    pub fn find(rom: &[u8]) -> Kind {
        let all: [(&[u8], Kind); 5] = [(b"EEPROM_V", Kind::Eeprom), (b"FLASH1M_V", Kind::Flash128), (b"FLASH512_V", Kind::Flash64), (b"FLASH_V", Kind::Flash64), (b"SRAM_", Kind::Sram)];
        all.iter().find(|(n, _)| find(rom, n)).map_or(Kind::None, |x| x.1)
    }
    pub fn name(self) -> &'static str {
        match self { Kind::None => "", Kind::Sram => "SRAM", Kind::Flash64 | Kind::Flash128 => "Flash", Kind::Eeprom => "EEPROM" }
    }
    pub fn size(self) -> usize {
        match self { Kind::None => 0, Kind::Sram => 0x8000, Kind::Flash64 => 0x1_0000, Kind::Flash128 => 0x2_0000, Kind::Eeprom => 8192 }
    }
}

pub struct Save {
    pub kind: Kind,
    pub data: Vec<u8>,
    /// Whether it's been written to: the host takes this, to know to keep it.
    pub written: bool,
    /// How far through a flash chip's commands it is, and which it's in.
    step: u8,
    mode: u8,
    bank: u32,
    /// How many bits an EEPROM's addresses are: 0 until it's known.
    bits: u8,
    shift: u64,
    count: u8,
    reading: bool,
    out: u64,
    left: u8,
}

const READ_ID: u8 = 1;
const ERASE: u8 = 2;
const WRITE: u8 = 3;
const BANK: u8 = 4;

impl Save {
    pub fn new(kind: Kind) -> Save {
        Save { kind, data: vec![0xFF; kind.size()], written: false, step: 0, mode: 0, bank: 0, bits: 0, shift: 0, count: 0, reading: false, out: 0, left: 0 }
    }
    /// Puts back what was kept. (How big it is says which size of EEPROM it was.)
    pub fn load(&mut self, d: &[u8]) -> bool {
        if d.is_empty() || self.kind == Kind::None {
            return false;
        }
        if self.kind == Kind::Eeprom {
            self.resize(if d.len() <= 512 { 6 } else { 14 });
        }
        let n = d.len().min(self.data.len());
        self.data[..n].copy_from_slice(&d[..n]);
        true
    }
    fn resize(&mut self, bits: u8) {
        self.bits = bits;
        self.data.resize(if bits == 6 { 512 } else { 8192 }, 0xFF);
    }
    pub fn eeprom_bits(&self) -> u8 {
        self.bits
    }

    // MARK: SRAM and flash

    pub fn read(&self, a: u32) -> u8 {
        let a = a & 0xFFFF;
        match self.kind {
            Kind::Sram => self.data[a as usize & 0x7FFF],
            Kind::Flash64 | Kind::Flash128 => {
                if self.mode == READ_ID && a < 2 {
                    // (A Panasonic one, and a Sanyo.)
                    return match (self.kind, a) { (Kind::Flash64, 0) => 0x32, (Kind::Flash64, _) => 0x1B, (_, 0) => 0x62, _ => 0x13 };
                }
                self.data[(self.bank | a) as usize]
            }
            _ => 0xFF,
        }
    }
    pub fn write(&mut self, a: u32, v: u8) {
        let a = a & 0xFFFF;
        match self.kind {
            Kind::Sram => {
                self.data[a as usize & 0x7FFF] = v;
                self.written = true;
            }
            Kind::Flash64 | Kind::Flash128 => self.flash(a, v),
            _ => {}
        }
    }
    fn flash(&mut self, a: u32, v: u8) {
        if self.mode == WRITE {
            self.data[(self.bank | a) as usize] &= v;
            self.written = true;
            self.mode = 0;
            return;
        }
        if self.mode == BANK && a == 0 {
            self.bank = if self.kind == Kind::Flash128 { (v as u32 & 1) << 16 } else { 0 };
            self.mode = 0;
            return;
        }
        // Everything's asked for by writing two things in two places first.
        match (self.step, a, v) {
            (0, 0x5555, 0xAA) => self.step = 1,
            (1, 0x2AAA, 0x55) => self.step = 2,
            (2, 0x5555, _) => {
                self.step = 0;
                let erasing = self.mode == ERASE;
                match v {
                    0x90 => self.mode = READ_ID,
                    0x80 => self.mode = ERASE,
                    0x10 if erasing => {
                        self.data.fill(0xFF);
                        self.written = true;
                        self.mode = 0;
                    }
                    0xA0 => self.mode = WRITE,
                    0xB0 if self.kind == Kind::Flash128 => self.mode = BANK,
                    _ => self.mode = 0,
                }
            }
            (2, _, 0x30) if self.mode == ERASE => {
                let at = (self.bank | a & 0xF000) as usize;
                self.data[at..at + 0x1000].fill(0xFF);
                self.written = true;
                (self.step, self.mode) = (0, 0);
            }
            (_, _, 0xF0) => (self.step, self.mode) = (0, 0),
            _ => self.step = 0,
        }
    }

    // MARK: EEPROM, a bit at a time

    /// How long a run of bits is about to come says how long its addresses are.
    pub fn eeprom_length(&mut self, count: u32) {
        if self.bits == 0 {
            match count { 9 | 73 => self.resize(6), 17 | 81 => self.resize(14), _ => {} }
        }
    }
    pub fn eeprom_write(&mut self, bit: bool) {
        self.reading = false;
        if self.count == 0 && !bit {
            // (Every request starts with a 1.)
            return;
        }
        self.count += 1;
        self.shift = self.shift << 1 | bit as u64;
        let bits = if self.bits == 0 { 14 } else { self.bits };
        // 11, the address and a 0 to read; 10, the address, 64 bits and a 0 to write.
        if self.count == 2 && self.shift & 3 < 2 {
            self.count = 0;
        }
        if self.count == 2 {
            self.left = (self.shift & 1) as u8;
            self.shift = 0;
        }
        if self.count == 2 + bits {
            self.out = (self.shift & if bits == 6 { 63 } else { 1023 }) * 8;
            self.shift = 0;
        }
        let at = self.out as usize;
        if self.left == 1 && self.count == 3 + bits {
            self.out = self.data[at..at + 8].iter().fold(0, |v, b| v << 8 | *b as u64);
            (self.reading, self.left, self.count) = (true, 68, 0);
        } else if self.left == 0 && self.count == 2 + bits + 64 {
            self.data[at..at + 8].copy_from_slice(&self.shift.to_be_bytes());
            self.written = true;
        } else if self.count == 3 + bits + 64 {
            self.count = 0;
        }
    }
    pub fn eeprom_read(&mut self) -> bool {
        // (Four that mean nothing, then the 64. Otherwise, that it's ready.)
        if !self.reading {
            return true;
        }
        self.left -= 1;
        let v = self.left < 64 && self.out >> self.left & 1 != 0;
        if self.left == 0 {
            self.reading = false;
        }
        v
    }
}

impl Sync for Save {
    fn sync(&mut self, s: &mut State) {
        s.vec(&mut self.data, 0x2_0000);
        self.step.sync(s);
        self.mode.sync(s);
        self.bank.sync(s);
        self.bits.sync(s);
        self.shift.sync(s);
        self.count.sync(s);
        self.reading.sync(s);
        self.out.sync(s);
        self.left.sync(s);
        if s.loading() {
            // (Whatever a damaged file says, it stays inside its memory.)
            let right = if self.kind == Kind::Eeprom { matches!(self.data.len(), 512 | 8192) } else { self.data.len() == self.kind.size() };
            if !right {
                self.data = vec![0xFF; self.kind.size()];
                s.fail();
            }
            self.bank &= if self.kind == Kind::Flash128 { 0x1_0000 } else { 0 };
            if self.kind == Kind::Eeprom && self.data.len() == 512 { self.bits = 6 }
            if !self.reading { self.out &= self.data.len().max(8) as u64 - 8 }
            self.left = self.left.clamp(self.reading as u8, 68);
        }
    }
}
