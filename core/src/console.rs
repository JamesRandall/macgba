//! The whole machine.

use crate::bios;
use crate::board::{Board, Halt, BUTTONS};
use crate::cart::Cart;
use crate::cpu::{Cpu, Event, IRQ, SVC, SYS};
use crate::state::{State, Sync};
use std::sync::Arc;

/// Why the machine stopped running.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Stop {
    /// It ran as long as it was asked to.
    Done,
    /// A frame finished.
    Frame,
    /// The debugger stopped it.
    Debugger,
}

/// How it's set up: what the user's chosen, rather than anything to do with the cartridge.
#[derive(Clone)]
pub struct Setup {
    /// A console's own BIOS, if there is one: otherwise it's ours.
    pub bios: Option<Arc<[u8]>>,
    /// Whether to go through that BIOS's opening.
    pub opening: bool,
    /// What time it is for cartridges with a clock: seconds since 1970, where the user is. (It's always the same if it isn't said, so everything happens the same way twice.)
    pub time: i64,
}
impl Default for Setup {
    fn default() -> Setup {
        // (The first of January 2001, when there first was one.)
        Setup { bios: None, opening: false, time: 978_307_200 }
    }
}

pub struct Console {
    pub cpu: Cpu,
    pub board: Board,
    pub setup: Setup,
    /// The program's run into something that isn't an instruction, or where there's no memory.
    pub crashed: bool,
}

const MAGIC: &[u8; 8] = b"MACGBA\0\x01";
/// The magic, and the numbers of the cartridge and the BIOS.
const HEAD: usize = 16;

impl Console {
    pub fn new(cart: Arc<Cart>, setup: Setup) -> Console {
        let bios = setup.bios.clone().unwrap_or_else(bios::ours);
        let mut c = Console { cpu: Cpu::default(), board: Board::new(cart, bios, setup.time), setup, crashed: false };
        c.start();
        c
    }
    /// As it is when it's switched on: or if there's no opening to be seen, as that leaves it.
    fn start(&mut self) {
        let (cpu, b) = (&mut self.cpu, &mut self.board);
        let parts = b.cart.multiboot();
        if self.setup.bios.is_some() && self.setup.opening && !parts {
            cpu.cpsr = SVC | 0xC0;
            cpu.r[15] = 0;
            return cpu.refill(b);
        }
        b.skip_opening();
        for (mode, sp) in [(SVC, 0x0300_7FE0), (IRQ, 0x0300_7FA0), (SYS, 0x0300_7F00)] {
            cpu.set_cpsr(mode);
            cpu.r[13] = sp;
        }
        cpu.r[15] = if parts { b.cart.start } else { 0x0800_0000 };
        cpu.refill(b);
    }

    /// Off and on again. What's saved on the cartridge stays, and so do the buttons.
    pub fn power_cycle(&mut self) {
        let was = &mut self.board;
        // (A clock goes on by itself.)
        let time = was.rtc.base + if was.rtc.present { (was.now / crate::board::HZ) as i64 } else { 0 };
        let bios = self.setup.bios.clone().unwrap_or_else(bios::ours);
        let mut b = Board::new(was.cart.clone(), bios, time);
        b.save.load(&was.save.data);
        b.save.written = was.save.written;
        b.buttons = was.buttons;
        b.apu.muted = was.apu.muted;
        b.ppu.hidden = was.ppu.hidden;
        b.log_changes = was.log_changes;
        *was = b;
        self.cpu = Cpu::default();
        self.crashed = false;
        self.start();
    }

    /// The console hasn't a button for it, but it's what one would do: memory keeps what it had.
    pub fn reset(&mut self) {
        let (ewram, iwram, vram) = (self.board.ewram.clone(), self.board.iwram.clone(), self.board.ppu.vram.clone());
        self.power_cycle();
        if !self.board.cart.multiboot() {
            (self.board.ewram, self.board.iwram, self.board.ppu.vram) = (ewram, iwram, vram);
        }
    }

    pub fn seconds(&self) -> f64 {
        self.board.now as f64 / self.board.hz() as f64
    }

    // MARK: Running

    /// One instruction, or an interrupt; or if it's stopped, until something happens.
    #[inline]
    pub fn step(&mut self) {
        if self.board.halted != Halt::No {
            self.cpu.event = Event::None;
            return self.board.wait();
        }
        self.cpu.step(&mut self.board);
        if self.cpu.event == Event::Undefined {
            self.crashed = true;
        }
    }

    /// Runs until `target`, in clocks since it was switched on, or until a frame finishes.
    pub fn run(&mut self, target: u64) -> Stop {
        while self.board.now < target {
            self.step();
            if self.board.frame_ready {
                self.frame_done();
                return Stop::Frame;
            }
        }
        Stop::Done
    }

    /// Takes note of the end of a frame. (If it's run off to where there's no memory, it isn't coming back.)
    pub fn frame_done(&mut self) {
        self.board.frame_ready = false;
        self.crashed |= !self.board.is_memory(self.cpu.at());
    }

    /// Brings the sound up to now, so it's all there to be taken.
    pub fn settle(&mut self) {
        let now = self.board.now;
        self.board.apu.run_to(now);
    }
    pub fn take_audio(&mut self, into: &mut Vec<i16>) {
        into.append(&mut self.board.apu.output);
    }

    // MARK: Save states

    fn sync(&mut self, s: &mut State) {
        self.board.sync(s);
        self.cpu.sync(s);
        self.crashed.sync(s);
    }
    fn bios_id(&self) -> u32 {
        // (Ours is 0, so states outlive changes to it that don't matter.)
        self.setup.bios.as_ref().map_or(0, |b| b.iter().fold(0x811C_9DC5, |h, b| (h ^ *b as u32).wrapping_mul(0x0100_0193)))
    }

    /// Everything but the cartridge's ROM and the BIOS.
    pub fn save_state(&mut self) -> Vec<u8> {
        self.settle();
        let mut s = State::saver();
        s.bytes(&mut MAGIC.clone());
        let (mut id, mut bios) = (self.board.cart.id, self.bios_id());
        id.sync(&mut s);
        bios.sync(&mut s);
        self.sync(&mut s);
        s.finish()
    }

    /// Goes back to a saved state. If it can't, the machine's as it was.
    pub fn load_state(&mut self, data: &[u8]) -> Result<(), String> {
        let mut magic = [0u8; 8];
        let (mut id, mut bios) = (0u32, 0u32);
        let mut s = State::loader(data);
        s.bytes(&mut magic);
        id.sync(&mut s);
        bios.sync(&mut s);
        if &magic != MAGIC {
            return Err(if magic[..7] == MAGIC[..7] { "This state is from a different version of MacGba.".into() } else { "This isn’t a MacGba state.".into() });
        }
        if id != self.board.cart.id {
            return Err("This state was saved with a different cartridge.".into());
        }
        if bios != self.bios_id() {
            return Err("This state was saved with a different BIOS.".into());
        }
        let before = self.save_state();
        self.sync(&mut s);
        if !s.complete() {
            let mut b = State::loader(&before[HEAD..]);
            self.sync(&mut b);
            return Err("This state is damaged.".into());
        }
        Ok(())
    }
}

/// Buttons' names as bits.
pub fn buttons(names: &[&str]) -> Result<u16, String> {
    names.iter().try_fold(0, |v, n| BUTTONS.iter().position(|b| b.eq_ignore_ascii_case(n)).map(|i| v | 1 << i).ok_or(format!("“{n}” isn’t a button. They’re: {}.", BUTTONS.join(", "))))
}
