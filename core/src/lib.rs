//! A Game Boy Advance, and a debugger for it. It has no clock, threads or
//! windows of its own, and does the same thing every time.
#![allow(clippy::precedence)]
pub mod apu;
pub mod asm;
pub mod bios;
pub mod board;
pub mod cart;
pub mod console;
pub mod cpu;
pub mod debug;
pub mod disasm;
pub mod elf;
pub mod expr;
pub mod inspect;
pub mod names;
pub mod png;
pub mod ppu;
pub mod rewind;
pub mod rtc;
pub mod save;
pub mod session;
pub mod state;
pub mod symbols;
pub use console::{Console, Stop};
