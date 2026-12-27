//! ARM and Thumb instructions as text, written so the assembler takes them back.

use crate::cpu::Cpu;

pub const CONDITIONS: [&str; 16] = ["eq", "ne", "cs", "cc", "mi", "pl", "vs", "vc", "hi", "ls", "ge", "lt", "gt", "le", "", "nv"];
pub const REGISTERS: [&str; 16] = ["r0", "r1", "r2", "r3", "r4", "r5", "r6", "r7", "r8", "r9", "r10", "r11", "r12", "sp", "lr", "pc"];
pub const SUMS: [&str; 16] = ["and", "eor", "sub", "rsb", "add", "adc", "sbc", "rsc", "tst", "teq", "cmp", "cmn", "orr", "mov", "bic", "mvn"];
pub const SHIFTS: [&str; 4] = ["lsl", "lsr", "asr", "ror"];
pub const THUMB_SUMS: [&str; 16] = ["ands", "eors", "lsls", "lsrs", "asrs", "adcs", "sbcs", "rors", "tst", "rsbs", "cmp", "cmn", "orrs", "muls", "bics", "mvns"];

pub struct Instruction {
    pub bytes: Vec<u8>,
    pub text: String,
    /// Where it goes to, if it's a jump, branch or call that says.
    pub target: Option<u32>,
    pub is_call: bool,
    /// Something worth knowing about it: what it loads from the pool, or which BIOS call it is.
    pub note: Option<String>,
}
impl Instruction {
    pub fn length(&self) -> u32 {
        self.bytes.len() as u32
    }
}

fn number(v: u32) -> String {
    if v < 10 { v.to_string() } else { format!("0x{v:X}") }
}
fn list(bits: u32) -> String {
    let mut out: Vec<String> = vec![];
    let mut i = 0;
    while i < 16 {
        if bits >> i & 1 == 0 {
            i += 1;
            continue;
        }
        let from = i;
        // (Only the plain ones go in a run: “r0-r3, lr” reads better.)
        while i < 12 && bits >> (i + 1) & 1 != 0 {
            i += 1;
        }
        out.push(if from == i { REGISTERS[i].into() } else { format!("{}-{}", REGISTERS[from], REGISTERS[i]) });
        i += 1;
    }
    format!("{{{}}}", out.join(", "))
}

struct Made {
    text: String,
    target: Option<u32>,
    call: bool,
    note: Option<String>,
}
type Label<'a> = &'a dyn Fn(u32) -> Option<String>;

/// `label` names addresses.
pub fn disassemble(at: u32, thumb: bool, read: &dyn Fn(u32) -> u8, label: Label) -> Instruction {
    let word = |a: u32, n: u32| (0..n).rev().fold(0u32, |v, i| v << 8 | read(a.wrapping_add(i)) as u32);
    // What a load from the program counter's going to get.
    let pool = |a: u32| -> String {
        let v = word(a, 4);
        format!("={}", label(v).or(crate::names::hardware(v)).unwrap_or(format!("0x{v:X}")))
    };
    if thumb {
        let op = word(at, 2);
        let next = word(at.wrapping_add(2), 2);
        let long = op >> 11 == 30 && next >> 11 == 31;
        let m = thumb_text(at, op, next, label, &pool);
        return Instruction { bytes: (0..if long { 4 } else { 2 }).map(|i| read(at.wrapping_add(i))).collect(), text: m.text, target: m.target, is_call: m.call, note: m.note };
    }
    let m = arm_text(at, word(at, 4), label, &pool);
    Instruction { bytes: (0..4).map(|i| read(at.wrapping_add(i))).collect(), text: m.text, target: m.target, is_call: m.call, note: m.note }
}

fn plain(name: String, args: String) -> Made {
    Made { text: if args.is_empty() { name } else { format!("{name:<6} {args}") }, target: None, call: false, note: None }
}
fn to(name: String, t: u32, call: bool, label: Label) -> Made {
    Made { target: Some(t), call, ..plain(name, label(t).unwrap_or(format!("0x{t:08X}"))) }
}

fn thumb_text(at: u32, op: u32, next: u32, label: Label, pool: &dyn Fn(u32) -> String) -> Made {
    let r = |s: u32| REGISTERS[(op >> s & 7) as usize];
    let p = |n: &str, a: String| plain(n.into(), a);
    let i5 = op >> 6 & 31;
    let i8 = op & 255;
    let raw = || p(".hword", format!("0x{op:04X}"));
    // (Nothing's added to a plain base.)
    let off = |b: &str, i: u32| if i == 0 { format!("[{b}]") } else { format!("[{b}, #{}]", number(i)) };
    match op >> 11 {
        0 if i5 == 0 => p("movs", format!("{}, {}", r(0), r(3))),
        k @ 0..=2 => p(["lsls", "lsrs", "asrs"][k as usize], format!("{}, {}, #{}", r(0), r(3), if i5 == 0 { 32 } else { i5 })),
        3 => p(if op >> 9 & 1 != 0 { "subs" } else { "adds" }, format!("{}, {}, {}", r(0), r(3), if op >> 10 & 1 != 0 { format!("#{}", op >> 6 & 7) } else { r(6).into() })),
        k @ 4..=7 => {
            // (Small ones could go in the other form, so they're written out in full there.)
            p(["movs", "cmp", "adds", "subs"][k as usize - 4], format!("{}, #{}", r(8), number(i8)))
        }
        8 if op >> 10 & 1 == 0 => {
            let k = (op >> 6 & 15) as usize;
            p(THUMB_SUMS[k], match k { 9 => format!("{}, {}, #0", r(0), r(3)), _ => format!("{}, {}", r(0), r(3)) })
        }
        8 => {
            let (d, s) = (REGISTERS[(op & 7 | op >> 4 & 8) as usize], REGISTERS[(op >> 3 & 15) as usize]);
            match op >> 8 & 3 {
                3 if op & 0x87 == 0 => p("bx", s.into()),
                3 => raw(),
                // (A comparison of two low ones is the other instruction, when it's written.)
                1 if op & 0xC0 == 0 => raw(),
                k => p(["add", "cmp", "mov"][k as usize], format!("{d}, {s}")),
            }
        }
        9 => {
            let a = (at.wrapping_add(4) & !3).wrapping_add(i8 * 4);
            Made { note: Some(pool(a)), ..p("ldr", format!("{}, [pc, #{}]", r(8), number(i8 * 4))) }
        }
        10 | 11 => p(["str", "strh", "strb", "ldrsb", "ldr", "ldrh", "ldrb", "ldrsh"][(op >> 9 & 7) as usize], format!("{}, [{}, {}]", r(0), r(3), r(6))),
        k @ 12..=17 => {
            let (n, by) = [("str", 4), ("ldr", 4), ("strb", 1), ("ldrb", 1), ("strh", 2), ("ldrh", 2)][k as usize - 12];
            p(n, format!("{}, {}", r(0), off(r(3), i5 * by)))
        }
        18 => p("str", format!("{}, {}", r(8), off("sp", i8 * 4))),
        19 => p("ldr", format!("{}, {}", r(8), off("sp", i8 * 4))),
        20 => p("add", format!("{}, pc, #{}", r(8), number(i8 * 4))),
        21 => p("add", format!("{}, sp, #{}", r(8), number(i8 * 4))),
        22 | 23 => match op >> 8 & 15 {
            0 if op & 0x80 != 0 => p("sub", format!("sp, #{}", number((op & 127) * 4))),
            0 => p("add", format!("sp, #{}", number((op & 127) * 4))),
            k @ (4 | 5 | 12 | 13) if op & 0x1FF != 0 => p(if k & 8 != 0 { "pop" } else { "push" }, list(i8 | (k & 1) << if k & 8 != 0 { 15 } else { 14 })),
            _ => raw(),
        },
        24 if i8 != 0 => p("stmia", format!("{}!, {}", r(8), list(i8))),
        25 if i8 != 0 => p("ldmia", format!("{}!, {}", r(8), list(i8))),
        24 | 25 => raw(),
        26 | 27 => match (op >> 8 & 15) as usize {
            15 => Made { note: crate::names::call(i8).map(Into::into), ..p("swi", format!("0x{i8:02X}")) },
            14 => raw(),
            c => to(format!("b{}", CONDITIONS[c]), at.wrapping_add(4).wrapping_add((op as u8 as i8 as i32 * 2) as u32), false, label),
        },
        28 => to("b".into(), at.wrapping_add(4).wrapping_add(((op << 21) as i32 >> 20) as u32), false, label),
        30 if next >> 11 == 31 => to("bl".into(), at.wrapping_add(4).wrapping_add(((op << 21) as i32 >> 9) as u32).wrapping_add((next & 0x7FF) * 2), true, label),
        _ => raw(),
    }
}

/// An immediate as the instruction has it: with how far it's turned, where that isn't how the assembler would do it.
fn turned(op: u32) -> String {
    let (v, by) = (op & 255, op >> 7 & 30);
    let n = v.rotate_right(by);
    if encode(n) == Some(op & 0xFFF) { format!("#{}", number(n)) } else { format!("#{v}, {by}") }
}
/// A number as eight bits, turned an even way round: the least it can be.
pub fn encode(v: u32) -> Option<u32> {
    (0..16).find(|r| v.rotate_left(r * 2) < 256).map(|r| r << 8 | v.rotate_left(r * 2))
}

fn shifted(op: u32) -> String {
    let m = REGISTERS[(op & 15) as usize];
    let (k, n) = ((op >> 5 & 3) as usize, op >> 7 & 31);
    match (op >> 4 & 1, k, n) {
        (1, ..) => format!("{m}, {} {}", SHIFTS[k], REGISTERS[(op >> 8 & 15) as usize]),
        (_, 0, 0) => m.into(),
        (_, 3, 0) => format!("{m}, rrx"),
        (_, _, n) => format!("{m}, {} #{}", SHIFTS[k], if n == 0 { 32 } else { n }),
    }
}
/// [base, offset], in its three ways.
fn indexed(op: u32, off: String) -> String {
    let n = REGISTERS[(op >> 16 & 15) as usize];
    match (op >> 24 & 1, op >> 21 & 1) {
        (0, _) => format!("[{n}], {off}"),
        (_, 0) if off == "#0" => format!("[{n}]"),
        (_, w) => format!("[{n}, {off}]{}", if w != 0 { "!" } else { "" }),
    }
}

fn arm_text(at: u32, op: u32, label: Label, pool: &dyn Fn(u32) -> String) -> Made {
    let cond = (op >> 28) as usize;
    let c = CONDITIONS[cond];
    let r = |s: u32| REGISTERS[(op >> s & 15) as usize];
    let raw = || plain(".word".into(), format!("0x{op:08X}"));
    if cond == 15 {
        return raw();
    }
    let sign = if op >> 23 & 1 != 0 { "" } else { "-" };
    let s = if op >> 20 & 1 != 0 { "s" } else { "" };
    let load = op >> 20 & 1 != 0;
    match op >> 25 & 7 {
        0 if op & 0x90 == 0x90 => {
            if op & 0x60 != 0 {
                // Halfwords.
                let kind = (op >> 5 & 3) as usize;
                let now = op >> 22 & 1 != 0;
                if !load && kind != 1 || op >> 24 & 1 == 0 && op >> 21 & 1 != 0 || !now && op & 0xF00 != 0 {
                    return raw();
                }
                let i = op >> 4 & 0xF0 | op & 15;
                if now && i == 0 && !sign.is_empty() {
                    return raw();
                }
                let off = if now { format!("#{sign}{}", number(i)) } else { format!("{sign}{}", r(0)) };
                return plain(format!("{}{}{c}", if load { "ldr" } else { "str" }, ["", "h", "sb", "sh"][kind]), format!("{}, {}", r(12), indexed(op, off)));
            }
            match op >> 23 & 3 {
                0 if op >> 22 & 1 != 0 => raw(),
                0 if op >> 21 & 1 != 0 => plain(format!("mla{s}{c}"), format!("{}, {}, {}, {}", r(16), r(0), r(8), r(12))),
                0 if op & 0xF000 == 0 => plain(format!("mul{s}{c}"), format!("{}, {}, {}", r(16), r(0), r(8))),
                1 => plain(format!("{}{s}{c}", ["umull", "umlal", "smull", "smlal"][(op >> 21 & 3) as usize]), format!("{}, {}, {}, {}", r(12), r(16), r(0), r(8))),
                2 if op & 0x30_0F00 == 0 => plain(format!("swp{}{c}", if op >> 22 & 1 != 0 { "b" } else { "" }), format!("{}, {}, [{}]", r(12), r(0), r(16))),
                _ => raw(),
            }
        }
        k @ (0 | 1) => {
            if op & 0x0190_0000 == 0x0100_0000 {
                let psr = if op >> 22 & 1 != 0 { "spsr" } else { "cpsr" };
                if op & 0x0FFF_FFF0 == 0x012F_FF10 {
                    return plain(format!("bx{c}"), r(0).into());
                }
                if op & 0x0FBF_0FFF == 0x010F_0000 {
                    return plain(format!("mrs{c}"), format!("{}, {psr}", r(12)));
                }
                if op >> 21 & 1 != 0 && op & 0xF000 == 0xF000 && op & 0xF_0000 != 0 && (k == 1 || op & 0xFF0 == 0) {
                    let fields: String = [(19, 'f'), (18, 's'), (17, 'x'), (16, 'c')].iter().filter(|f| op >> f.0 & 1 != 0).map(|f| f.1).collect();
                    return plain(format!("msr{c}"), format!("{psr}_{fields}, {}", if k == 1 { turned(op) } else { r(0).into() }));
                }
                return raw();
            }
            let code = (op >> 21 & 15) as usize;
            let name = SUMS[code];
            let b = if k == 1 { turned(op) } else { shifted(op) };
            // (A shift that's really a move is written as one.)
            match code {
                8..=11 => match op >> 12 & 15 {
                    0 => plain(format!("{name}{c}"), format!("{}, {b}", r(16))),
                    15 => plain(format!("{name}p{c}"), format!("{}, {b}", r(16))),
                    _ => raw(),
                },
                13 | 15 if op & 0xF_0000 != 0 => raw(),
                13 | 15 => plain(format!("{name}{s}{c}"), format!("{}, {b}", r(12))),
                _ => plain(format!("{name}{s}{c}"), format!("{}, {}, {b}", r(12), r(16))),
            }
        }
        k @ (2 | 3) => {
            let user = op >> 24 & 1 == 0 && op >> 21 & 1 != 0;
            let i = op & 0xFFF;
            if k == 3 && op & 16 != 0 || k == 2 && i == 0 && !sign.is_empty() {
                return raw();
            }
            let off = if k == 2 { format!("#{sign}{}", number(i)) } else { format!("{sign}{}", shifted(op)) };
            let name = format!("{}{}{}{c}", if load { "ldr" } else { "str" }, if op >> 22 & 1 != 0 { "b" } else { "" }, if user { "t" } else { "" });
            let a = at.wrapping_add(8);
            let a = if sign.is_empty() { a.wrapping_add(i) } else { a.wrapping_sub(i) };
            Made { note: (k == 2 && load && op >> 16 & 15 == 15 && op >> 24 & 1 != 0 && op >> 22 & 1 == 0).then(|| pool(a)), ..plain(name, format!("{}, {}", r(12), indexed(op, off))) }
        }
        4 => {
            if op & 0xFFFF == 0 {
                return raw();
            }
            let (user, back) = (if op >> 22 & 1 != 0 { "^" } else { "" }, if op >> 21 & 1 != 0 { "!" } else { "" });
            let l = list(op & 0xFFFF);
            // (The stack's have their own names: but one register at a time isn't how the assembler would do those.)
            match op & 0x0FFF_0000 {
                0x092D_0000 => plain(format!("push{c}"), l),
                0x08BD_0000 => plain(format!("pop{c}"), l),
                _ => plain(format!("{}{}{c}", if load { "ldm" } else { "stm" }, ["da", "ia", "db", "ib"][(op >> 23 & 3) as usize]), format!("{}{back}, {l}{user}", r(16))),
            }
        }
        5 => to(format!("b{}{c}", if op >> 24 & 1 != 0 { "l" } else { "" }), at.wrapping_add(8).wrapping_add(((op << 8) as i32 >> 6) as u32), op >> 24 & 1 != 0, label),
        7 if op >> 24 & 1 != 0 => {
            let n = op & 0xFF_FFFF;
            // (The number's in the top of it, which is all the BIOS looks at.)
            Made { note: crate::names::call(n >> 16).map(Into::into), ..plain(format!("swi{c}"), format!("0x{n:X}")) }
        }
        _ => raw(),
    }
}

/// The address an instruction's about to use, and how many bytes there; or none, for ones that don't.
pub fn address(c: &Cpu) -> Option<(u32, u32)> {
    let op = c.pipe[0];
    let r = |s: u32| c.r[(op >> s & 15) as usize];
    if c.thumb() {
        let l = |s: u32| c.r[(op >> s & 7) as usize];
        let (i5, i8) = (op >> 6 & 31, op & 255);
        return Some(match op >> 11 {
            9 => ((c.r[15] & !3).wrapping_add(i8 * 4), 4),
            10 | 11 => (l(3).wrapping_add(l(6)), [4, 2, 1, 1, 4, 2, 1, 2][(op >> 9 & 7) as usize]),
            k @ 12..=17 => { let by = [4, 1, 2][(k as usize - 12) / 2]; (l(3).wrapping_add(i5 * by), by) }
            18 | 19 => (c.r[13].wrapping_add(i8 * 4), 4),
            22 | 23 => match op >> 8 & 15 { 4 | 5 => (c.r[13].wrapping_sub(((op & 511).count_ones()) * 4), 4), 12 | 13 => (c.r[13], 4), _ => return None },
            24 | 25 => (l(8), 4),
            _ => return None,
        });
    }
    if !c.holds(op >> 28) {
        return None;
    }
    let up = op >> 23 & 1 != 0;
    let moved = |by: u32| if op >> 24 & 1 == 0 { r(16) } else if up { r(16).wrapping_add(by) } else { r(16).wrapping_sub(by) };
    match op >> 25 & 7 {
        0 if op & 0x90 == 0x90 && op & 0x60 != 0 => Some((moved(if op >> 22 & 1 != 0 { op >> 4 & 0xF0 | op & 15 } else { r(0) }), if op >> 5 & 3 == 2 { 1 } else { 2 })),
        0 if op & 0x0FB0_0FF0 == 0x0100_0090 => Some((r(16), if op >> 22 & 1 != 0 { 1 } else { 4 })),
        2 => Some((moved(op & 0xFFF), if op >> 22 & 1 != 0 { 1 } else { 4 })),
        3 if op & 16 == 0 => {
            let (v, n) = (r(0), op >> 7 & 31);
            let by = match (op >> 5 & 3, n) { (0, n) => v << n, (1, 0) => 0, (1, n) => v >> n, (2, n) => (v as i32 >> if n == 0 { 31 } else { n }) as u32, (_, 0) => v >> 1 | (c.cpsr >> 29 & 1) << 31, (_, n) => v.rotate_right(n) };
            Some((moved(by), if op >> 22 & 1 != 0 { 1 } else { 4 }))
        }
        4 => {
            let n = (op & 0xFFFF).count_ones() * 4;
            Some((match op >> 23 & 3 { 0 => r(16).wrapping_sub(n - 4), 1 => r(16), 2 => r(16).wrapping_sub(n), _ => r(16).wrapping_add(4) }, 4))
        }
        _ => None,
    }
}
