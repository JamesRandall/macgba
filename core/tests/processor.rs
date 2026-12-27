//! Checks the processor against SingleStepTests' recordings, if they're about:
//! MACGBA_ARM7TDMI_TESTS says where the .json.bin files are.
//! (https://github.com/SingleStepTests/ARM7TDMI)

use gba_core::cpu::{Bus, Cpu};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

#[derive(Clone, Copy, PartialEq, Debug)]
struct Access {
    /// 0 an instruction, 1 a read, 2 a write.
    kind: u32,
    size: u32,
    at: u32,
    data: u32,
    how: u32,
}
struct Tape {
    want: Vec<Access>,
    done: Vec<Access>,
    base: u32,
    opcode: u32,
}
impl Tape {
    fn read(&mut self, a: u32, size: u32, how: u8) -> u32 {
        let kind = if how & 2 != 0 { 0 } else { 1 };
        let next = self.want.get(self.done.len()).filter(|w| w.kind == kind && w.at == a);
        let data = match next {
            Some(w) => w.data,
            None if kind == 0 => if a == self.base { self.opcode } else { a },
            None => 0,
        };
        let data = match size { 1 => data & 0xFF, 2 => data & 0xFFFF, _ => data };
        self.done.push(Access { kind, size, at: a, data, how: how as u32 });
        data
    }
}
impl Bus for Tape {
    fn read8(&mut self, a: u32, how: u8) -> u32 { self.read(a, 1, how) }
    fn read16(&mut self, a: u32, how: u8) -> u32 { self.read(a, 2, how) }
    fn read32(&mut self, a: u32, how: u8) -> u32 { self.read(a, 4, how) }
    fn write8(&mut self, a: u32, v: u8, how: u8) { self.done.push(Access { kind: 2, size: 1, at: a, data: v as u32, how: how as u32 }) }
    fn write16(&mut self, a: u32, v: u16, how: u8) { self.done.push(Access { kind: 2, size: 2, at: a, data: v as u32, how: how as u32 }) }
    fn write32(&mut self, a: u32, v: u32, how: u8) { self.done.push(Access { kind: 2, size: 4, at: a, data: v, how: how as u32 }) }
    fn idle(&mut self) {}
    fn irq(&self) -> bool { false }
}

fn cpu(w: &[u32]) -> Cpu {
    let mut c = Cpu { cpsr: 0x1F, ..Cpu::default() };
    c.r.copy_from_slice(&w[..16]);
    // (The registers in use are in the first sixteen; the rest are where they're kept.)
    c.middle[1].copy_from_slice(&w[16..21]);
    c.high[1].copy_from_slice(&w[21..23]);
    for (b, at) in [(2, 23), (3, 25), (4, 27), (5, 29)] {
        c.high[b].copy_from_slice(&w[at..at + 2]);
    }
    c.set_cpsr(w[31]);
    c.spsr[1..6].copy_from_slice(&[w[32], w[33], w[34], w[35], w[36]]);
    c.pipe = [w[37], w[38]];
    c.access = w[39] as u8;
    c
}
fn show(c: &Cpu) -> Vec<u32> {
    let mut c = c.clone();
    let cpsr = c.cpsr;
    c.set_cpsr(0x1F);
    let mut v = c.r.to_vec();
    v.extend(c.middle[1]);
    [1, 2, 3, 4, 5].iter().for_each(|b| v.extend(c.high[*b]));
    v.push(cpsr);
    v.extend(&c.spsr[1..]);
    v.extend(c.pipe);
    v
}

/// One test, or why it went wrong.
fn one(w: &[u32]) -> Result<(), String> {
    // Sizes in bytes go before everything: the state before is at 1, and the state after's straight after it.
    let (before, after) = (&w[3..43], &w[45..85]);
    let n = w[89 - 2] as usize;
    let list = &w[88..88 + n * 6];
    let rest = &w[88 + n * 6..];
    let want: Vec<Access> = list.chunks(6).map(|c| Access { kind: c[0], size: c[1], at: c[2], data: c[3], how: c[5] }).collect();
    let mut b = Tape { want, done: vec![], base: rest[3], opcode: rest[2] };
    let (mut c, end) = (cpu(before), cpu(after));
    c.step(&mut b);
    let (got, wanted) = (show(&c), show(&end));
    if got != wanted {
        let i = (0..got.len()).find(|i| got[*i] != wanted[*i]).unwrap();
        return Err(format!("{:08x}: {} is {:08x} not {:08x}, from cpsr {:08x}", rest[2], ["r0", "r1", "r2", "r3", "r4", "r5", "r6", "r7", "r8", "r9", "r10", "r11", "r12", "sp", "lr", "pc"].get(i).copied().map_or(format!("[{i}]"), String::from), got[i], wanted[i], before[31]));
    }
    // (Lock and code are only notes.)
    let plain = |l: &[Access]| l.iter().map(|a| (a.kind, a.size, a.at, a.data & (u32::MAX >> (32 - a.size * 8)), a.how & 1)).collect::<Vec<_>>();
    if plain(&b.done) != plain(&b.want) {
        return Err(format!("{:08x}: {:x?} not {:x?}", rest[2], plain(&b.done), plain(&b.want)));
    }
    Ok(())
}

#[test]
fn single_steps() {
    let Ok(d) = std::env::var("MACGBA_ARM7TDMI_TESTS") else { return };
    let mut files: Vec<_> = std::fs::read_dir(d).unwrap().map(|e| e.unwrap().path()).filter(|p| p.to_string_lossy().ends_with(".json.bin")).collect();
    files.sort();
    let (next, lines, bad) = (AtomicUsize::new(0), Mutex::new(vec![]), AtomicUsize::new(0));
    std::thread::scope(|s| {
        for _ in 0..4 {
            s.spawn(|| while let Some(p) = files.get(next.fetch_add(1, Ordering::Relaxed)) {
                let b = std::fs::read(p).unwrap();
                let w: Vec<u32> = b.chunks_exact(4).map(|c| u32::from_le_bytes(c.try_into().unwrap())).collect();
                let (n, mut at, mut wrong, mut first) = (w[1] as usize, 2, 0, String::new());
                for _ in 0..n {
                    if let Err(e) = one(&w[at..]) {
                        if wrong == 0 { first = e; }
                        wrong += 1;
                    }
                    at += w[at] as usize / 4;
                }
                bad.fetch_add(wrong, Ordering::Relaxed);
                lines.lock().unwrap().push(format!("{}: {} of {n}{}{first}", p.file_name().unwrap().to_string_lossy(), n - wrong, if wrong > 0 { ": " } else { "" }));
            });
        }
    });
    let mut l = lines.into_inner().unwrap();
    l.sort();
    println!("{}", l.join("\n"));
    assert_eq!(bad.into_inner(), 0);
}
