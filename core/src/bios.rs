//! The BIOS: our own, unless the user has one they've copied from a console.

use crate::{asm, expr::Nothing};
use std::sync::{Arc, OnceLock};

pub const BIOS_SIZE: usize = 0x4000;

/// Ours, and the names in it.
fn made() -> &'static (Arc<[u8]>, Vec<(String, u32)>) {
    static MADE: OnceLock<(Arc<[u8]>, Vec<(String, u32)>)> = OnceLock::new();
    MADE.get_or_init(|| {
        let p = asm::assemble(include_str!("bios.s"), "bios.s", 0, false, false, &Nothing).unwrap_or_else(|e| panic!("bios.s: {e}"));
        let mut b = vec![0u8; BIOS_SIZE];
        for l in &p.lines {
            b[l.address as usize..][..l.bytes.len()].copy_from_slice(&l.bytes);
        }
        (b.into(), p.labels.into_iter().filter(|l| l.2).map(|l| (l.0, l.1)).collect())
    })
}
pub fn ours() -> Arc<[u8]> {
    made().0.clone()
}
pub fn names() -> &'static [(String, u32)] {
    &made().1
}

/// Whether it can only be a BIOS: a game starts with a jump too, but a BIOS with one for everything that can happen.
pub fn is_one(b: &[u8]) -> bool {
    b.len() == BIOS_SIZE && [3, 7, 11, 15, 19, 27].iter().all(|i| b[*i] == 0xEA)
}

/// Whether a file could be a console's BIOS, and which it is.
pub fn name(b: &[u8]) -> Option<&'static str> {
    if b.len() != BIOS_SIZE || b[3] != 0xEA {
        return None;
    }
    // (It adds up to a number that everybody's does.)
    let sum = b.chunks_exact(4).fold(0u32, |s, w| s.wrapping_add(u32::from_le_bytes(w.try_into().unwrap())));
    Some(match sum { 0xBAAE_187F => "Game Boy Advance", 0xBAAE_1880 => "Nintendo DS", _ => "One that isn’t known" })
}
