//! The whole machine, run from the programs that come with it and from small ones made here.

use gba_core::asm;
use gba_core::cart::Cart;
use gba_core::console::{buttons, Console, Setup, Stop};
use gba_core::expr::Nothing;
use gba_core::save::Kind;
use gba_core::session::{lone_command, Session};
use serde_json::{json, Value};
use std::path::PathBuf;

fn program(n: &str) -> String {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../resources/programs").join(n).to_string_lossy().into()
}
fn session(n: &str) -> Session {
    Session::new(&json!({"path": program(n)})).unwrap()
}
fn ask(s: &mut Session, name: &str, a: Value) -> Value {
    s.command(name, &a).unwrap_or_else(|e| panic!("{name}: {e}"))
}
fn frames(s: &mut Session, n: u64) {
    let end = s.console.board.frame_number + n;
    while s.console.board.frame_number < end {
        s.run(10_000_000);
    }
}
/// Runs until the debugger stops it, and says why.
fn until(s: &mut Session) -> Value {
    for _ in 0..600 {
        if s.run(10_000_000) == Stop::Debugger {
            return ask(s, "stop_reason", Value::Null);
        }
    }
    panic!("it never stopped");
}
fn made(source: &str) -> asm::Program {
    asm::assemble(source, "test.s", 0x0800_0000, false, false, &Nothing).unwrap()
}
/// A machine running a small program, in ARM and from the start of the cartridge.
fn small(source: &str) -> Console {
    Console::new(made(&format!("{source}\ndone: b done\n")).cart().unwrap().into(), Setup::default())
}
fn go(c: &mut Console, frames: u32) {
    (0..frames).for_each(|_| { c.run(u64::MAX); });
    c.settle();
}
/// Somewhere to put files, that's gone afterwards.
struct Folder(PathBuf);
impl Folder {
    fn new(n: &str) -> Folder {
        let d = std::env::temp_dir().join(format!("macgba-{n}-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        Folder(d)
    }
    fn put(&self, n: &str, b: &[u8]) -> String {
        std::fs::write(self.0.join(n), b).unwrap();
        self.0.join(n).to_string_lossy().into()
    }
}
impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn the_same_every_time() {
    for n in ["Hello.s", "Glide.s", "Burrow.s"] {
        let run = || {
            let mut s = session(n);
            for f in 0..200u16 {
                s.input(if f > 100 { buttons(&["a", if f / 20 % 2 == 0 { "left" } else { "up" }]).unwrap() } else if f == 90 { 8 } else { 0 });
                frames(&mut s, 1);
            }
            assert!(!s.console.crashed && s.console.board.apu.output.iter().any(|v| *v != 0), "{n}");
            assert!(s.console.board.frame.pixels.iter().any(|p| *p != s.console.board.frame.pixels[0]), "{n} has a picture");
            (s.console.save_state(), s.console.board.frame.pixels.clone(), std::mem::take(&mut s.console.board.apu.output))
        };
        assert!(run() == run(), "{n}");
    }
}

#[test]
fn states_go_back_to_where_they_were() {
    let mut s = session("Glide.s");
    frames(&mut s, 40);
    let state = s.console.save_state();
    s.input(1);
    frames(&mut s, 30);
    let (after, picture) = (s.console.save_state(), s.console.board.frame.pixels.clone());
    s.input(0);
    s.load_state(&state).unwrap();
    s.input(1);
    frames(&mut s, 30);
    assert!(s.console.save_state() == after && s.console.board.frame.pixels == picture);
    // Ones that are no good are turned down, and nothing's changed.
    let mut bad = after.clone();
    bad.truncate(5000);
    assert!(s.load_state(&bad).is_err() && s.console.save_state() == after);
    assert!(s.load_state(b"nonsense").is_err());
    let other = session("Hello.s").console.save_state();
    assert!(s.load_state(&other).unwrap_err().contains("different cartridge"));
}

#[test]
fn a_bios_of_ones_own() {
    // It isn't a game.
    assert!(gba_core::cart::Cart::new(&gba_core::bios::ours(), "bios.bin").is_err_and(|e| e.contains("BIOS")));
    let d = Folder::new("bios");
    // (As good as one, for this: ours, with something after it that isn't.)
    let mut b = gba_core::bios::ours().to_vec();
    b[0x3FFF] = 1;
    let f = d.put("own.bin", &b);
    assert_eq!(lone_command("bios", &json!({"path": f})).unwrap()["valid"], true);
    let mut own = Session::new(&json!({"path": program("Hello.s"), "bios": f, "opening": true})).unwrap();
    assert_eq!(own.console.cpu.at(), 0, "it starts at the BIOS's beginning");
    frames(&mut own, 100);
    assert!(own.console.cpu.instructions > 100_000 && !own.console.crashed);
    // States don't go from one to the other.
    let state = own.console.save_state();
    assert!(session("Hello.s").load_state(&state).unwrap_err().contains("different BIOS"));
    let short = d.put("short.bin", &b[..100]);
    assert!(Session::new(&json!({"path": program("Hello.s"), "bios": short})).is_err());
    assert_eq!(lone_command("bios", &json!({"path": short})).unwrap()["valid"], false);
}

#[test]
fn going_back() {
    let mut s = session("Glide.s");
    for f in 0..240u16 {
        s.input(1 | 1 << (4 + f / 30 % 2));
        frames(&mut s, 1);
    }
    let (now, state, picture) = (s.console.board.now, s.console.save_state(), s.console.board.frame.pixels.clone());
    let line = ask(&mut s, "timeline", Value::Null);
    assert!(line["snapshots"].as_array().unwrap().len() >= 7);
    ask(&mut s, "rewind", json!({"seconds": 2}));
    assert!(s.console.seconds() < now as f64 / s.console.board.hz() as f64 - 1.9);
    // And forward again: exactly, what was held and all.
    ask(&mut s, "go_to", json!({"at": now}));
    assert!(s.console.board.now == now && s.console.save_state() == state, "it's all as it was");
    assert!(s.console.board.frame.pixels == picture, "and so's the picture");

    // An instruction at a time.
    s.run(100_000);
    ask(&mut s, "step", json!({"kind": "into", "count": 25}));
    until(&mut s);
    let there = (s.console.cpu.at(), s.console.cpu.r, s.console.board.now);
    ask(&mut s, "step", json!({"kind": "into"}));
    until(&mut s);
    ask(&mut s, "back", Value::Null);
    assert_eq!((s.console.cpu.at(), s.console.cpu.r, s.console.board.now), there);

    // Back to when something was last written.
    ask(&mut s, "add_breakpoint", json!({"kind": "write", "address": "speed", "length": 4}));
    let r = ask(&mut s, "reverse_continue", Value::Null);
    assert!(r["reason"]["text"].as_str().unwrap().contains("to speed"), "{r}");
    assert!(s.console.board.now < there.2);
}

/// What's changed from outside is part of the past too.
#[test]
fn going_back_over_a_change() {
    let mut s = session("Burrow.s");
    frames(&mut s, 60);
    s.run(150_000); // (Not just as there's an interrupt.)
    ask(&mut s, "assemble", json!({"address": "0x02000000", "thumb": true, "source": "mov r0, #0\nloop: add r0, #1\nb loop", "write": true}));
    ask(&mut s, "set_register", json!({"name": "pc", "value": "0x02000001"}));
    ask(&mut s, "step", json!({"kind": "into", "count": 20}));
    until(&mut s);
    let (at, a) = (s.console.cpu.at(), s.console.cpu.r[0]);
    assert_eq!((at, a), (0x0200_0004, 10));
    ask(&mut s, "back", json!({"count": 2}));
    assert_eq!((s.console.cpu.at(), s.console.cpu.r[0]), (0x0200_0004, 9));
    ask(&mut s, "back", json!({"count": 18}));
    assert_eq!(s.console.cpu.at(), 0x0200_0000);
}

#[test]
fn breakpoints() {
    let mut s = session("Burrow.s");
    // Its symbols and lines are known, from having been assembled.
    let b = ask(&mut s, "add_breakpoint", json!({"address": "new_berry"}));
    assert!(b["file"].as_str().unwrap().ends_with("Burrow.s") && b["place"] == "new_berry");
    let r = until(&mut s);
    assert_eq!((r["breakpoint"].clone(), r["text"].clone()), (b["id"].clone(), json!("Reached new_berry")));
    // Where it was called from: once by what's in LR, and then by what's on the stack.
    let calls = ask(&mut s, "call_stack", Value::Null);
    let names: Vec<&str> = calls.as_array().unwrap().iter().map(|c| c["name"].as_str().unwrap()).collect();
    assert_eq!(names[0], "new_berry");
    assert!(names[1].starts_with("new_game+") && names[2].starts_with("main+"), "{names:?}");
    // Going on doesn't stop at the same place again.
    ask(&mut s, "delete_breakpoint", json!({"all": true}));

    // Memory, from the processor and from DMA.
    ask(&mut s, "add_breakpoint", json!({"kind": "write", "address": "moved", "condition": "r0 != 0"}));
    let t = until(&mut s)["text"].as_str().unwrap().to_string();
    assert!(t.contains(" wrote 0x0000000") && t.contains(" to moved"), "{t}");
    ask(&mut s, "delete_breakpoint", json!({"all": true}));
    ask(&mut s, "add_breakpoint", json!({"kind": "write", "address": "FIFO_A"}));
    assert!(until(&mut s)["text"].as_str().unwrap().starts_with("DMA wrote 0x"));
    ask(&mut s, "delete_breakpoint", json!({"all": true}));
    // The same place by another address.
    let time = s.symbols.address("time").unwrap();
    ask(&mut s, "add_breakpoint", json!({"kind": "access", "address": time + 0x8000, "length": 2}));
    let t = until(&mut s)["text"].as_str().unwrap().to_string();
    assert!(t.contains("time"), "{t}");
    ask(&mut s, "delete_breakpoint", json!({"all": true}));

    // A log point doesn't stop it; ignoring lets it pass; a line of the picture; an interrupt; a call to the BIOS.
    ask(&mut s, "add_breakpoint", json!({"address": "steer", "log": "at {w[moved]} {r4:x}"}));
    ask(&mut s, "add_breakpoint", json!({"address": "steer", "ignore": 3}));
    let from = s.console.board.frame_number;
    until(&mut s);
    assert!((3..=4).contains(&(s.console.board.frame_number - from)));
    assert_eq!(ask(&mut s, "log", Value::Null)["lines"].as_array().unwrap().len(), 4);
    ask(&mut s, "delete_breakpoint", json!({"all": true}));
    ask(&mut s, "add_breakpoint", json!({"kind": "scanline", "address": 100}));
    until(&mut s);
    assert_eq!(s.console.board.ppu.line, 100, "{:?}", s.debug.reason);
    ask(&mut s, "delete_breakpoint", json!({"all": true}));
    ask(&mut s, "add_breakpoint", json!({"kind": "interrupt", "source": "vblank"}));
    until(&mut s);
    assert_eq!((s.console.board.ppu.line, s.console.cpu.at()), (160, 0x18));
    ask(&mut s, "delete_breakpoint", json!({"all": true}));
    let b = ask(&mut s, "add_breakpoint", json!({"kind": "bios", "source": "ObjAffineSet"}));
    assert_eq!(b["place"], "ObjAffineSet");
    assert!(until(&mut s)["text"].as_str().unwrap().ends_with("called the BIOS: ObjAffineSet"));
    ask(&mut s, "delete_breakpoint", json!({"all": true}));
    // And it going wrong.
    ask(&mut s, "add_breakpoint", json!({"kind": "crash"}));
    ask(&mut s, "set_register", json!({"name": "pc", "value": "0x05000000"}));
    ask(&mut s, "poke", json!({"address": "0x05000000", "hex": "00 DE 00 DE"}));
    ask(&mut s, "set_register", json!({"name": "pc", "value": "0x05000001"}));
    assert!(until(&mut s)["text"].as_str().unwrap().contains("no such instruction"));
    for bad in [json!({"address": "nowhere"}), json!({"address": 0x0400_0000}), json!({"address": "main", "condition": "a +"}), json!({"kind": "odd"}), json!({"kind": "bios", "source": "odd"}), json!({"kind": "interrupt", "source": "odd"})] {
        assert!(s.command("add_breakpoint", &bad).is_err(), "{bad}");
    }
}

#[test]
fn stepping() {
    let mut s = session("Burrow.s");
    ask(&mut s, "add_breakpoint", json!({"address": "main"}));
    until(&mut s);
    ask(&mut s, "delete_breakpoint", json!({"all": true}));
    let text = std::fs::read_to_string(program("Burrow.s")).unwrap();
    let call = text.lines().position(|l| l.contains("bl      copy")).unwrap() as u64 + 1;
    let mut step = |k: &str| {
        ask(&mut s, "step", json!({"kind": k}));
        until(&mut s);
        let v = ask(&mut s, "status", Value::Null);
        let pc = v["pc"].as_u64().unwrap();
        (v["place"].as_str().unwrap_or("").to_string(), ask(&mut s, "source_line", json!({"address": pc}))["line"].as_u64().unwrap_or(0), s.console.cpu.r[13])
    };
    let (_, line, sp) = step("line");
    let (p, next, _) = step("line_over");
    assert!(p.starts_with("main+") && next == line + 1);
    // Over a call, and into and out of one.
    let mut at = step("over");
    while at.1 != call {
        at = step("line_over");
        assert_eq!(at.2, sp);
    }
    assert_eq!(step("into").0, "copy");
    for _ in 0..3 {
        step("into");
    }
    let (p, l, s2) = step("out");
    assert!(p.starts_with("main+") && l == call + 1 && s2 == sp, "{p} {l}");
    // Over a call made in one step, which has to go all the way in and back; and over one to the BIOS.
    while !matches!(at.1, x if x == call + 3) {
        at = step("line_over");
    }
    let (p, l, _) = step("over");
    assert!(p.starts_with("main+") && l == call + 4, "{p} {l}");
    ask(&mut s, "step", json!({"kind": "to", "address": "copy"}));
    until(&mut s);
    while !ask(&mut s, "disassemble", json!({"count": 1}))[0]["text"].as_str().unwrap().starts_with("swi") {
        ask(&mut s, "step", json!({"kind": "into"}));
        until(&mut s);
    }
    ask(&mut s, "step", json!({"kind": "over"}));
    until(&mut s);
    assert_eq!(ask(&mut s, "disassemble", json!({"count": 1}))[0]["text"], "bx     lr");
    ask(&mut s, "step", json!({"kind": "scanline", "line": 30}));
    until(&mut s);
    assert_eq!(s.console.board.ppu.line, 30);
    let f = s.console.board.frame_number;
    ask(&mut s, "step", json!({"kind": "frame"}));
    until(&mut s);
    assert_eq!(s.console.board.frame_number, f + 1);
    ask(&mut s, "step", json!({"kind": "to", "address": "show"}));
    until(&mut s);
    assert_eq!(s.symbols.describe(s.console.cpu.at()).unwrap(), "show");
}

#[test]
fn looking_and_changing() {
    let mut s = session("Glide.s");
    frames(&mut s, 120);
    let v = ask(&mut s, "disassemble", json!({"address": "main", "count": 4, "before": 2}));
    let v = v.as_array().unwrap();
    assert!(v.iter().any(|l| l["symbol"] == "main" && l["text"] == "push   {lr}" && l["thumb"] == true), "{v:?}");
    let v = ask(&mut s, "disassemble", json!({"address": "make_lines", "count": 2}));
    assert!(v[0]["thumb"] == false && v[0]["text"].as_str().unwrap().starts_with("push") | v[0]["text"].as_str().unwrap().starts_with("stm"), "{v:?}");
    for n in ["registers", "hardware", "sprites", "status", "cartridge", "trace", "profile", "picture_log"] {
        ask(&mut s, n, Value::Null);
    }
    let h = ask(&mut s, "hardware", Value::Null);
    assert_eq!((h["picture"]["mode"].as_u64(), h["backgrounds"].as_array().unwrap().len(), h["backgrounds"][2]["kind"].as_str()), (Some(1), 3, Some("affine")));
    assert!(h["dma"][0]["on"] == true && h["dma"][0]["name"] == "BG2PA" && h["dma"][1]["name"] == "FIFO_A");
    assert!((h["timers"][0]["hz"].as_f64().unwrap() - 18157.16).abs() < 0.01);
    // All of its memories.
    for (space, at) in [("vram", 0x1_7F00u32), ("palette", 4), ("oam", 10), ("ewram", 0x4000), ("iwram", 0x7000), ("cpu", 0x0203_1234), ("rom", 0x40)] {
        ask(&mut s, "poke", json!({"space": space, "address": at, "hex": "1234"}));
        assert_eq!(ask(&mut s, "peek", json!({"space": space, "address": at, "length": 2}))["hex"], "1234", "{space}");
    }
    assert!(s.command("poke", &json!({"space": "oam", "address": 1023, "hex": "1234"})).is_err());
    assert!(s.command("poke", &json!({"address": 0x0100_0000, "hex": "12"})).is_err());
    let f = ask(&mut s, "search", json!({"hex": "1234"}));
    assert!(f["addresses"].as_array().unwrap().contains(&json!(0x0203_1234)));
    // A patch.
    ask(&mut s, "assemble", json!({"address": "0x02008000", "thumb": false, "source": "ldr r0, =0x12345678\nloop: b loop", "write": true}));
    assert_eq!(ask(&mut s, "evaluate", json!({"expression": "w[0x02008008]"}))["value"], 0x1234_5678);
    ask(&mut s, "set_register", json!({"name": "r5", "value": 0x42}));
    ask(&mut s, "set_register", json!({"name": "sp_irq", "value": "0x03007F80"}));
    assert_eq!((s.console.cpu.r[5], ask(&mut s, "evaluate", json!({"expression": "sp_irq"}))["value"].clone()), (0x42, json!(0x0300_7F80)));
    // Profiling and tracing.
    ask(&mut s, "profile", json!({"on": true}));
    ask(&mut s, "trace", json!({"on": true}));
    frames(&mut s, 5);
    assert!(ask(&mut s, "profile", json!({"on": false}))["functions"].as_array().unwrap().iter().any(|f| f["name"] == "make_lines"));
    assert_eq!(ask(&mut s, "trace", json!({"on": false, "count": 10}))["lines"].as_array().unwrap().len(), 10);
    for (what, w, h) in [("screen", 240, 160), ("tiles", 256, 256), ("map", 256, 256), ("palette", 16, 32), ("sprites", 1024, 512), ("sprite", 64, 64)] {
        let p = gba_core::inspect::picture(&s.console, what, &Value::Null).unwrap();
        assert_eq!((p.0, p.1, p.2.len()), (w, h, w * h), "{what}");
    }
    assert_eq!(gba_core::inspect::picture(&s.console, "map", &json!({"bg": 2})).unwrap().0, 1024);
    assert!(gba_core::inspect::picture(&s.console, "map", &json!({"bg": 3})).is_err());
    assert!(s.command("nonsense", &Value::Null).is_err());
}

#[test]
fn what_the_cartridge_keeps() {
    let mut s = session("Burrow.s");
    assert_eq!(s.console.board.save.kind, Kind::Sram);
    let mut ram = vec![0xFF; 0x8000];
    ram[..6].copy_from_slice(&[b'B', b'R', b'R', b'W', 0, 0]);
    frames(&mut s, 60);
    assert_eq!((&s.console.board.save.data, s.console.board.save.written), (&ram, true), "a new one's marked");
    ram[4..6].copy_from_slice(&[0x39, 0x05]);
    let mut s = session("Burrow.s");
    assert!(s.load_ram(&ram));
    frames(&mut s, 60);
    assert_eq!(ask(&mut s, "evaluate", json!({"expression": "w[best]"}))["value"], 0x0539);
    // Turning it off doesn't lose it.
    ask(&mut s, "power_cycle", Value::Null);
    assert_eq!(s.console.board.save.data, ram);
    assert_eq!(s.console.board.now, session("Burrow.s").console.board.now, "and it's starting again");
}

#[test]
fn flash_and_eeprom() {
    // Flash: what it is, and a byte written after its sector's cleared.
    let mut c = small(r#"
        b 1f
        .ascii "FLASH1M_V103"
        .macro cmd v
        mov r1, #0xAA
        strb r1, [r5]
        mov r1, #0x55
        strb r1, [r6]
        mov r1, #\v
        strb r1, [r5]
        .endm
1:      ldr r5, =0x0E005555
        ldr r6, =0x0E002AAA
        mov r7, #0x0E000000
        mov r8, #0x02000000
        cmd 0x90
        ldrb r0, [r7]
        strb r0, [r8]
        ldrb r0, [r7, #1]
        strb r0, [r8, #1]
        cmd 0xF0
        cmd 0xB0
        mov r1, #1
        strb r1, [r7]           @ the second bank
        cmd 0x80
        mov r1, #0xAA
        strb r1, [r5]
        mov r1, #0x55
        strb r1, [r6]
        mov r1, #0x30
        strb r1, [r7]
        cmd 0xA0
        mov r1, #0x42
        strb r1, [r7, #7]
        ldrb r0, [r7, #7]
        strb r0, [r8, #2]"#);
    assert_eq!(c.board.save.kind, Kind::Flash128);
    go(&mut c, 5);
    assert_eq!((&c.board.ewram[..3], c.board.save.data[0x1_0007], c.board.save.data[7]), (&[0x62, 0x13, 0x42][..], 0x42, 0xFF));

    // EEPROM: eight bytes sent a bit at a time by DMA, as every game does; and had back.
    let source = |bits: u32| format!(r#"
        b 1f
        .ascii "EEPROM_V124"
        .align
1:      mov r0, #0x04000000
        add r0, r0, #0xD4
        ldr r1, =stream
        ldr r2, =0x0D000000
        ldr r3, =0x80000000 | {bits} + 67
        stmia r0, {{r1-r3}}
2:      ldrh r3, [r2]           @ busy?
        tst r3, #1
        beq 2b
        ldr r1, =ask
        ldr r3, =0x80000000 | {bits} + 3
        stmia r0, {{r1-r3}}
        mov r1, #0x02000000
        ldr r3, =0x80000000 | 68
        str r2, [r0]
        str r1, [r0, #4]
        str r3, [r0, #8]
        b done
        .macro bits v, n
        .tabh \n, \v >> (\n - 1 - i) & 1
        .endm
stream: bits 2, 2
        bits 3, {bits}
        bits 0xDEADBEEF, 32
        bits 0x01234567, 32
        .hword 0
ask:    bits 3, 2
        bits 3, {bits}
        .hword 0
        .align"#);
    for (bits, size) in [(6, 512), (14, 8192)] {
        let mut c = small(&source(bits));
        assert_eq!(c.board.save.kind, Kind::Eeprom);
        go(&mut c, 5);
        assert_eq!((c.board.save.data.len(), &c.board.save.data[24..32]), (size, &[0xDE, 0xAD, 0xBE, 0xEF, 0x01, 0x23, 0x45, 0x67][..]), "{bits} bits");
        let back = (0..64).fold(0u64, |v, i| v << 1 | (c.board.ewram[(4 + i) * 2] & 1) as u64);
        assert_eq!(back, 0xDEAD_BEEF_0123_4567, "{bits} bits");
    }
}

#[test]
fn cartridges() {
    let p = made(".header \"A TEST\", \"ATSE\"\nmov r0, #1\nb .");
    let rom = p.bytes().unwrap();
    let c = Cart::new(&rom, "a.gba").unwrap();
    assert_eq!((c.title.as_str(), c.code.as_str(), c.region_name(), c.sound, c.save, c.multiboot()), ("A TEST", "ATSE", "North America", true, Kind::None, false));
    // In a ZIP, or squeezed.
    let mut gz = flate2::write::GzEncoder::new(vec![], flate2::Compression::default());
    std::io::Write::write_all(&mut gz, &rom).unwrap();
    assert_eq!(Cart::new(&gz.finish().unwrap(), "a.gba.gz").unwrap().id, c.id);
    // One for the console's memory, by its name or by its source saying so.
    let m = Cart::new(&rom, "a_mb.gba").unwrap();
    assert!(m.multiboot() && m.start == 0x0200_00C0);
    let p = asm::assemble(".multiboot\n.header \"SMALL\"\nstart: ldr r0, =value\nldr r0, [r0]\nstr r0, [r0]\n1: b 1b\nvalue: .word 0x02001000", "m.s", 0x0800_0000, false, false, &Nothing).unwrap();
    let mut c = Console::new(p.cart().unwrap().into(), Setup::default());
    go(&mut c, 2);
    assert_eq!((c.board.peek32(0x0200_1000), c.cpu.at() >> 24), (0x0200_1000, 2));
    c.reset();
    go(&mut c, 2);
    assert_eq!(c.board.peek32(0x0200_1000), 0x0200_1000, "a reset puts it back");
    assert!(Cart::new(b"PK\x03\x04nothing", "a.zip").is_err() && Cart::new(&[], "a.gba").is_err());
}

/// An ELF file, with a ROM, names, and lines, put together by hand.
#[test]
fn an_elf() {
    let code: Vec<u8> = [0xE3A0_0001u32, 0xE28F_1001, 0xE12F_FF11, 0xE7FE_3001].iter().flat_map(|w| w.to_le_bytes()).collect();
    let mut line = vec![2, 0]; // DWARF 2
    let head = [1u8, 1, 0xFB, 14, 13, 0, 1, 1, 1, 1, 0, 0, 0, 1, 0, 0, 1, 0, b'm', b'a', b'i', b'n', b'.', b'c', 0, 0, 0, 0, 0];
    line.extend((head.len() as u32).to_le_bytes());
    line.extend(head);
    line.extend([0, 5, 2, 0, 0, 0, 8, 3, 9, 1, 2, 12, 3, 2, 1, 2, 4, 0, 1, 1]); // $08000000 is line 10, and 12 on is line 12
    let mut debug = (line.len() as u32).to_le_bytes().to_vec();
    debug.extend(line);
    let strings = b"\0main\0tiny\0$a\0$t\0";
    let symbol = |n: u32, at: u32, info: u8| [&n.to_le_bytes()[..], &at.to_le_bytes(), &4u32.to_le_bytes(), &[info, 0, 1, 0]].concat();
    let symbols = [vec![0; 16], symbol(1, 0x0800_0000, 0x12), symbol(6, 0x0800_000D, 0x12), symbol(11, 0x0800_0000, 0), symbol(14, 0x0800_000C, 0)].concat();
    let names = b"\0.text\0.symtab\0.strtab\0.shstrtab\0.debug_line\0";
    let mut f = vec![0u8; 52 + 32];
    let mut sections = vec![0u8; 40];
    for (name, kind, d, link) in [(1u32, 1u32, &code[..], 0u32), (7, 2, &symbols, 3), (15, 3, &strings[..], 0), (23, 3, &names[..], 0), (33, 1, &debug, 0)] {
        for v in [name, kind, 0, 0, f.len() as u32, d.len() as u32, link, 0, 4, 16] {
            sections.extend(v.to_le_bytes());
        }
        f.extend(d);
    }
    let at = f.len() as u32;
    f.extend(sections);
    let mut h = b"\x7FELF\x01\x01\x01\0\0\0\0\0\0\0\0\0\x02\0\x28\0\x01\0\0\0".to_vec();
    for v in [0x0800_0000u32, 52, at, 0] {
        h.extend(v.to_le_bytes());
    }
    for v in [52u16, 32, 1, 40, 6, 4] {
        h.extend(v.to_le_bytes());
    }
    for v in [1u32, 84, 0x0800_0000, 0x0800_0000, 16, 16, 5, 4] {
        h.extend(v.to_le_bytes());
    }
    f[..84].copy_from_slice(&h);
    let d = Folder::new("elf");
    let mut s = Session::new(&json!({"path": d.put("a.elf", &f)})).unwrap();
    assert_eq!(ask(&mut s, "source_line", json!({"address": "main+4"})), json!({"file": "main.c", "line": 10}));
    assert_eq!(ask(&mut s, "line_address", json!({"file": "main.c", "line": 12})), json!({"address": 0x0800_000C, "line": 12}));
    ask(&mut s, "add_breakpoint", json!({"address": "tiny"}));
    until(&mut s);
    assert_eq!((s.console.cpu.at(), s.console.cpu.thumb()), (0x0800_000C, true));
    let v = ask(&mut s, "disassemble", json!({"address": "main", "count": 4}));
    assert!(v[2]["thumb"] == false && v[3]["thumb"] == true && v[3]["symbol"] == "tiny", "{v}");
}

#[test]
fn timers_and_interrupts() {
    // The second counts the first's going round; and each time it does there's an interrupt, which wakes it.
    let mut c = small(r#"
        ldr r0, =handler
        ldr r1, =0x03007FFC
        str r0, [r1]
        mov r4, #0x04000000
        add r5, r4, #0x200
        mov r0, #0x10
        strh r0, [r5]
        mov r0, #1
        strh r0, [r5, #8]
        add r6, r4, #0x100
        ldr r0, =0x0084FFF0
        str r0, [r6, #4]
        ldr r0, =0x0080FF00
        str r0, [r6]
        ldr r0, =0x00C4FFF0
        str r0, [r6, #4]
        mov r7, #0
        mov r8, #0x02000000
2:      swi 0x020000
        add r7, r7, #1
        str r7, [r8]
        cmp r7, #5
        bne 2b
        b done
handler: mov r0, #0x04000000
        add r0, r0, #0x200
        ldrh r1, [r0, #2]
        strh r1, [r0, #2]
        ldrh r1, [r0, #-0x100 + 4]
        mov r2, #0x02000000
        str r1, [r2, #4]
        bx lr"#);
    go(&mut c, 3);
    assert_eq!((c.board.peek32(0x0200_0000), c.cpu.interrupts >= 5), (5, true));
    // The button's own interrupt gets it out of a stop.
    let mut c = small(r#"
        ldr r0, =handler
        ldr r1, =0x03007FFC
        str r0, [r1]
        ldr r0, =0x04000200
        mov r1, #0x1000
        strh r1, [r0]
        mov r1, #1
        strh r1, [r0, #8]
        ldr r0, =0x04000130
        ldr r1, =0x4001
        strh r1, [r0, #2]
        swi 0x030000
        mov r7, #42
        b done
handler: ldr r0, =0x04000200
        ldrh r1, [r0, #2]
        strh r1, [r0, #2]
        bx lr"#);
    go(&mut c, 5);
    assert_ne!(c.cpu.r[7], 42);
    c.board.press(1);
    go(&mut c, 2);
    assert_eq!(c.cpu.r[7], 42);
}

#[test]
fn what_the_clock_says() {
    // Asks it the time, a pin at a time, and leaves the seven bytes in memory.
    let mut c = Console::new(made(r#"
        b start
        .ascii "SIIRTC_V001"
        .align
start:  ldr r4, =0x080000C4
        mov r0, #1
        strh r0, [r4, #4]
        mov r0, #1
        strh r0, [r4]
        mov r0, #5
        strh r0, [r4]
        mov r0, #7
        strh r0, [r4, #2]
        mov r5, #0x65           @ the date and the time, to be read
        mov r6, #8
1:      mov r0, r5, lsr #7
        and r0, r0, #1
        mov r0, r0, lsl #1
        orr r0, r0, #4
        strh r0, [r4]
        orr r0, r0, #1
        strh r0, [r4]
        mov r5, r5, lsl #1
        subs r6, r6, #1
        bne 1b
        mov r0, #5
        strh r0, [r4, #2]
        mov r8, #0x02000000
        mov r9, #7
2:      mov r7, #0
        mov r6, #8
3:      mov r0, #4
        strh r0, [r4]
        mov r0, #5
        strh r0, [r4]
        ldrh r0, [r4]
        and r0, r0, #2
        mov r7, r7, lsr #1
        orr r7, r7, r0, lsl #6
        subs r6, r6, #1
        bne 3b
        strb r7, [r8], #1
        subs r9, r9, #1
        bne 2b
done:   b done"#).cart().unwrap().into(), Setup { time: 1_785_683_723, ..Setup::default() });
    assert!(c.board.rtc.present);
    go(&mut c, 2);
    // Sunday the 2nd of August 2026, at 15:15:23. (The top bit of the hour's the afternoon.)
    assert_eq!(c.board.ewram[..7], [0x26, 0x08, 0x02, 0x00, 0x15 | 0x80, 0x15, 0x23], "{:02X?}", &c.board.ewram[..7]);
}

/// Every channel can be silenced, and each layer hidden, without the program's knowing.
#[test]
fn silencing_and_hiding() {
    let mut s = session("Hello.s");
    frames(&mut s, 100);
    let loud = |s: &mut Session, muted: u64| {
        ask(s, "restore", Value::Null);
        ask(s, "options", json!({"mutedVoices": muted}));
        s.console.board.apu.output.clear();
        frames(s, 30);
        let o = std::mem::take(&mut s.console.board.apu.output);
        o.iter().map(|v| (*v as i64 - o[0] as i64).abs()).sum::<i64>()
    };
    ask(&mut s, "keep", Value::Null);
    let (all, none) = (loud(&mut s, 0), loud(&mut s, 63));
    assert!(all > 1_000_000 && none < all / 100, "{all} {none}");
    for i in [0, 1, 2, 3, 4] {
        assert!(loud(&mut s, 63 & !(1 << i)) > 50_000, "channel {i}");
    }
    let seen = |s: &mut Session, hidden: u64| {
        ask(s, "options", json!({"hiddenLayers": hidden}));
        frames(s, 2);
        s.console.board.frame.pixels.clone()
    };
    let all = seen(&mut s, 0);
    for i in 0..5 {
        assert!(seen(&mut s, 1 << i) != all, "layer {i}");
    }
}

#[test]
fn what_programs_say() {
    let d = Folder::new("says");
    let p = d.put("a.s", br#"
        ldr r0, =0x04FFF780
        ldr r1, =0xC0DE
        strh r1, [r0]
        ldr r0, =0x04FFF600
        ldr r1, =0x69482148
        str r1, [r0]
        mov r1, #0
        strb r1, [r0, #2]
        ldr r0, =0x04FFF700
        ldr r1, =0x102
        strh r1, [r0]
done:   b done"#);
    let mut s = Session::new(&json!({"path": p})).unwrap();
    frames(&mut s, 2);
    let l = ask(&mut s, "log", Value::Null);
    assert!(l["lines"][0]["text"].as_str().unwrap().contains("H!"), "{l}");
}

/// From an interrupt, back to the BIOS waiting for it, and to the program that asked it to: round `again`, in main.
#[test]
fn out_of_the_bios() {
    let mut s = session("Hello.s");
    frames(&mut s, 60);
    ask(&mut s, "add_breakpoint", json!({"kind": "interrupt", "source": "vblank"}));
    until(&mut s);
    ask(&mut s, "delete_breakpoint", json!({"all": true}));
    let names = |s: &mut Session| ask(s, "call_stack", Value::Null).as_array().unwrap().iter().map(|f| f["name"].as_str().unwrap_or("").to_string()).collect::<Vec<_>>();
    let sp = s.console.cpu.high[0][0];
    let l = names(&mut s);
    assert!(l[1].starts_with("intr_wait") && l.iter().any(|n| n.starts_with("next_frame")) && l.last().unwrap() == "again", "{l:?}");
    // In the program's own part of it, too.
    ask(&mut s, "step", json!({"kind": "to", "address": "irq"}));
    until(&mut s);
    let l = names(&mut s);
    assert!(l[1].starts_with("intr_wait"), "{l:?}");
    let mut out = || {
        ask(&mut s, "step", json!({"kind": "out"}));
        until(&mut s);
        (ask(&mut s, "status", Value::Null)["place"].as_str().unwrap_or("").to_string(), s.console.cpu.r[13])
    };
    assert_eq!(out(), ("intr_wait+0x1C".into(), sp));
    let (p, _) = out();
    assert!(p.starts_with("next_frame"), "{p}");
    let (p, _) = out();
    assert!(p.starts_with("again"), "{p}");
}
