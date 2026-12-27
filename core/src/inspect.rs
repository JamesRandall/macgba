//! The machine described as JSON, for the debugger and for agents; and its video memory as pictures.

use crate::apu::{self, CHANNELS, LOUD, MASTER, MIX};
use crate::bios;
use crate::board::{Halt, BUTTONS, HZ, INTERRUPTS};
use crate::cart::Cart;
use crate::console::Console;
use crate::cpu::{self, BANKS};
use crate::disasm::REGISTERS;
use crate::names;
use crate::ppu::{Ppu, BGCNT, BGOFS, BLDALPHA, BLDCNT, BLDY, DISPCNT, DISPSTAT, HEIGHT, LINES, MOSAIC, WIDTH, WINH, WININ, WINOUT, WINV};
use crate::save::Kind;
use serde_json::{json, Value};

pub fn flags(p: u32) -> String {
    [('n', cpu::N), ('z', cpu::Z), ('c', cpu::C), ('v', cpu::V), ('i', cpu::I), ('f', cpu::F), ('t', cpu::T)].iter().map(|(c, b)| if p & b != 0 { c.to_ascii_uppercase() } else { *c }).collect()
}
fn halted(c: &Console) -> &'static str {
    match c.board.halted { Halt::No => "", Halt::Halt => "halted", Halt::Stop => "stopped" }
}

pub fn registers(c: &Console) -> Value {
    let z = &c.cpu;
    let r = |n: &str, v: u32| json!({"name": n, "value": v, "bits": 32});
    let main: Vec<Value> = (0..16).map(|i| r(&REGISTERS[i].to_uppercase(), if i == 15 { z.at() } else { z.r[i] })).chain([r("CPSR", z.cpsr), r("SPSR", z.saved())]).collect();
    let here = cpu::bank(z.cpsr);
    let banked: Vec<Value> = BANKS.iter().enumerate().map(|(i, (name, _))| {
        let [sp, lr] = if i == here { [z.r[13], z.r[14]] } else { z.high[i] };
        let mut l = vec![r(&format!("SP_{name}"), sp), r(&format!("LR_{name}"), lr)];
        if i > 0 {
            l.push(r(&format!("SPSR_{name}"), z.spsr[i]));
        }
        json!({"bank": name, "current": i == here, "registers": l})
    }).collect();
    json!({
        "pc": z.at(), "thumb": z.thumb(), "mode": cpu::mode_name(z.cpsr), "flags": flags(z.cpsr), "cpsr": z.cpsr, "halted": halted(c), "instructions": z.instructions, "interrupts": z.interrupts, "main": main, "banked": banked,
    })
}

const LAYERS: [&str; 6] = ["BG0", "BG1", "BG2", "BG3", "Sprites", "Backdrop"];
fn layers(v: u16) -> Vec<&'static str> {
    (0..6).filter(|i| v >> i & 1 != 0).map(|i| LAYERS[i]).collect()
}

pub fn hardware(c: &Console) -> Value {
    let b = &c.board;
    let p = &b.ppu;
    let r = &p.regs;
    let control = r[DISPCNT];
    let windows: Vec<Value> = (0..2).map(|i| {
        let (h, v, inside) = (r[WINH + i], r[WINV + i], r[WININ] >> (i * 8));
        json!({"name": format!("Window {i}"), "on": control >> (13 + i) & 1 != 0, "x": [h >> 8, h & 255], "y": [v >> 8, v & 255], "layers": layers(inside & 31), "effects": inside & 32 != 0})
    }).chain([
        json!({"name": "Sprites’ window", "on": control >> 15 != 0, "layers": layers(r[WINOUT] >> 8 & 31), "effects": r[WINOUT] >> 13 & 1 != 0}),
        json!({"name": "Outside", "on": control >> 13 != 0, "layers": layers(r[WINOUT] & 31), "effects": r[WINOUT] >> 5 & 1 != 0}),
    ]).collect();
    let m = r[MOSAIC];
    let picture = json!({
        "mode": p.mode(), "forcedBlank": p.blank(), "vblank": p.line >= HEIGHT as u16, "line": p.line, "lines": LINES, "dot": b.dot(), "frame": b.frame_number, "width": WIDTH, "height": HEIGHT, "refresh": b.refresh_rate(),
        "layers": layers(control >> 8 & 31), "page": control >> 4 & 1, "lineInterrupt": r[DISPSTAT] >> 8, "greenSwap": r[1] & 1 != 0, "hidden": p.hidden, "windows": windows,
        "mosaic": {"backgrounds": [(m & 15) + 1, (m >> 4 & 15) + 1], "sprites": [(m >> 8 & 15) + 1, (m >> 12) + 1]},
        "blending": {"effect": (["none", "blend", "brighten", "darken"][(r[BLDCNT] >> 6 & 3) as usize]), "first": layers(r[BLDCNT] & 63), "second": layers(r[BLDCNT] >> 8 & 63), "amounts": [(r[BLDALPHA] & 31).min(16), (r[BLDALPHA] >> 8 & 31).min(16)], "brightness": (r[BLDY] & 31).min(16)},
    });
    let backgrounds: Vec<Value> = (0..4).filter(|i| p.sort(*i) > 0).map(|i| {
        let g = r[BGCNT + i];
        let sort = p.sort(i);
        let size = match sort {
            1 => [256 << (g >> 14 & 1), 256 << (g >> 15)],
            2 => [128 << (g >> 14); 2],
            _ if p.mode() == 5 => [160, 128],
            _ => [240, 160],
        };
        let mut v = json!({
            "number": i, "kind": (["", "text", "affine", "bitmap"][sort as usize]), "on": control >> (8 + i) & 1 != 0, "hidden": p.hidden >> i & 1 != 0, "priority": g & 3, "mosaic": g & 0x40 != 0, "size": size,
            "colours": match (sort, p.mode()) { (3, 3 | 5) => 32768, (1, _) if g & 0x80 == 0 => 16, _ => 256 },
        });
        if sort < 3 {
            v["tiles"] = json!(0x0600_0000 + (g as u32 >> 2 & 3) * 0x4000);
            v["map"] = json!(0x0600_0000 + (g as u32 >> 8 & 31) * 0x800);
        }
        if sort == 1 {
            v["scroll"] = json!([r[BGOFS + i * 2] & 511, r[BGOFS + i * 2 + 1] & 511]);
        } else {
            let t = &p.turn[i - 2];
            v["matrix"] = json!([t.pa, t.pb, t.pc, t.pd]);
            v["origin"] = json!([t.x as f64 / 256.0, t.y as f64 / 256.0]);
            v["wraps"] = json!(g & 0x2000 != 0);
        }
        v
    }).collect();
    let sprites = json!({"on": control >> 12 & 1 != 0, "mapping": if control & 0x40 != 0 { "1D" } else { "2D" }, "freeInHBlank": control & 0x20 != 0, "hidden": p.hidden & 16 != 0, "tiles": 0x0601_0000});
    let step = |v: u16| ["up", "down", "fixed", "up, then back"][(v & 3) as usize];
    let dma: Vec<Value> = b.channels.iter().enumerate().map(|(i, d)| {
        let k = d.control;
        let when = match (k >> 12 & 3, i) { (0, _) => "at once", (1, _) => "each frame", (2, _) => "each line", (_, 0) => "never", (_, 3) => "with the picture", _ => "for the sound" };
        json!({
            "channel": i, "on": k >> 15 != 0, "control": k, "when": when, "from": d.from, "to": d.to, "name": names::hardware(d.to), "count": if d.count == 0 { if i == 3 { 0x1_0000 } else { 0x4000 } } else { d.count as u32 }, "size": if k & 0x400 != 0 { 4 } else { 2 },
            "source": step(k >> 7), "destination": step(k >> 5), "repeats": k >> 9 & 1 != 0, "interrupt": k >> 14 & 1 != 0, "at": [d.src, d.dst],
        })
    }).collect();
    let copies: Vec<Value> = b.last_dma.iter().map(|d| json!({"line": d.line, "channel": d.channel, "from": d.from, "to": d.to, "name": names::hardware(d.to), "count": d.count, "size": d.size})).collect();
    let timers: Vec<Value> = b.timers.iter().enumerate().map(|(i, t)| {
        let divider = [1u32, 64, 256, 1024][(t.control & 3) as usize];
        let follows = t.follows() && i > 0;
        json!({
            "timer": i, "on": t.on(), "count": b.timer_count(i), "reload": t.reload, "divider": divider, "follows": follows, "interrupt": t.control & 0x40 != 0,
            "hz": if follows { Value::Null } else { json!(HZ as f64 / divider as f64 / (0x1_0000 - t.reload as u32) as f64) },
        })
    }).collect();
    let interrupts = json!({
        "on": b.ime, "irqOff": c.cpu.cpsr & cpu::I != 0, "halted": halted(c), "sources": INTERRUPTS.iter().enumerate().map(|(i, n)| json!({"name": n, "enabled": b.ie >> i & 1 != 0, "pending": b.iflag >> i & 1 != 0})).collect::<Vec<_>>(),
    });
    let named = |v: u16| (0..10).filter(|i| v >> i & 1 != 0).map(|i| BUTTONS[i]).collect::<Vec<_>>();
    let k = b.keycnt;
    let pad = json!({"buttons": named(b.buttons), "interrupt": k & 0x4000 != 0, "for": named(k), "all": k >> 15 != 0});
    let a = &b.apu;
    let (loud, mix) = (a.regs[LOUD], a.regs[MIX]);
    let channels: Vec<Value> = CHANNELS.iter().enumerate().map(|(i, name)| {
        let mut v = json!({"channel": i, "name": name, "level": a.levels[i], "muted": a.muted >> i & 1 != 0});
        if i < 4 {
            v["on"] = json!(a.on() && a.voices[i].on);
            v["volume"] = json!(if i == 2 { [0, 16, 8, 4][(a.regs[9] >> 13 & 3) as usize] } else { a.voices[i].volume });
            v["hz"] = json!(a.hz(i));
            (v["left"], v["right"]) = (json!(loud >> (12 + i) & 1 != 0), json!(loud >> (8 + i) & 1 != 0));
        } else {
            let at = (i - 4) * 4;
            let timer = (mix >> (10 + at) & 1) as usize;
            v["on"] = json!(a.on() && mix >> (8 + at) & 3 != 0);
            v["volume"] = json!(if mix >> (i - 2) & 1 != 0 { 100 } else { 50 });
            v["timer"] = json!(timer);
            v["hz"] = timers[timer]["hz"].clone();
            v["waiting"] = json!(a.fifo[i - 4].count);
            (v["right"], v["left"]) = (json!(mix >> (8 + at) & 1 != 0), json!(mix >> (9 + at) & 1 != 0));
        }
        v
    }).collect();
    let sound = json!({
        "on": a.on(), "channels": channels, "volume": [loud >> 4 & 7, loud & 7], "pulses": ([25, 50, 100, 0][(mix & 3) as usize]), "bias": a.regs[apu::BIAS] & 0x3FE, "rate": a.rate(), "status": a.regs[MASTER],
        "waves": a.wave.iter().map(|w| w.iter().flat_map(|b| [b >> 4, b & 15]).collect::<Vec<_>>()).collect::<Vec<_>>(),
    });
    let w = b.waitcnt as usize;
    let first = |v: usize| [4, 3, 2, 8][v & 3];
    let memory = json!({
        "waitcnt": w, "prefetch": w & 0x4000 != 0, "sram": first(w), "rom": [[first(w >> 2), ([2, 1][w >> 4 & 1])], [first(w >> 5), ([4, 1][w >> 7 & 1])], [first(w >> 8), ([8, 1][w >> 10 & 1])]],
        "save": b.save.kind.name(), "saveSize": b.save.data.len(), "clock": b.rtc.present, "bios": if c.setup.bios.is_none() { "MacGba’s own" } else { bios::name(&b.bios).unwrap_or("unknown") },
    });
    json!({
        "picture": picture, "backgrounds": backgrounds, "sprites": sprites, "dma": dma, "copies": copies, "timers": timers, "interrupts": interrupts, "pad": pad, "sound": sound, "memory": memory,
    })
}

pub fn cart(c: &Cart) -> Value {
    json!({
        "title": c.title, "region": c.region_name(), "multiboot": c.multiboot(), "size": c.size(), "ram": c.save.size(), "save": c.save.name(), "battery": c.save != Kind::None, "clock": c.clock,
        "code": c.code, "maker": c.maker, "version": c.version, "checksum": c.checksum, "checksumOK": c.sound, "id": format!("{:08x}", c.id),
    })
}

pub fn sprites(c: &Console) -> Value {
    let p = &c.board.ppu;
    (0..128).map(|n| {
        let s = p.sprite(n);
        json!({
            "number": n, "x": s.x, "y": s.y, "width": s.width, "height": s.height, "tile": s.tile, "address": 0x0601_0000 + s.tile * 32, "palette": s.palette, "colours": if s.deep { 256 } else { 16 }, "priority": s.priority, "flipX": s.flip.0, "flipY": s.flip.1,
            "mode": (["normal", "glass", "window", "none"][s.mode as usize]), "mosaic": s.mosaic, "matrix": if s.affine { json!(p.matrix(s.matrix)) } else { Value::Null }, "double": s.room.0 > s.width,
            "visible": s.shown && s.x + s.room.0 > 0 && s.x < WIDTH as i32 && s.y + s.room.1 > 0 && s.y < HEIGHT as i32,
        })
    }).collect()
}

const CLEAR: u32 = 0;

/// Video memory as a picture: `tiles`, `map`, `sprites`, `sprite`, `palette` or `screen`. RGBA, clear where there's nothing.
pub fn picture(c: &Console, what: &str, a: &Value) -> Result<(usize, usize, Vec<u32>), String> {
    let p = &c.board.ppu;
    let v = &p.vram;
    let number = |k: &str, or: u64| a[k].as_u64().unwrap_or(or) as usize;
    let colour = |i: usize| Ppu::rgb(p.colour(i & 511));
    // A dot of a tile, `at` being where the tile is: 0 is clear.
    let dot = |at: usize, deep: bool, x: usize, y: usize| if deep { v.get(at + y * 8 + x).copied().unwrap_or(0) } else { v.get(at + y * 4 + x / 2).map_or(0, |b| b >> ((x & 1) * 4) & 15) };
    Ok(match what {
        "screen" => (WIDTH, HEIGHT, c.board.frame.pixels.clone()),
        "palette" => (16, 32, (0..512).map(colour).collect()),
        "tiles" => {
            let depth = number("depth", 4);
            if !matches!(depth, 4 | 8) {
                return Err("The depth’s 4 or 8 bits.".into());
            }
            let at = number("address", 0x0600_0000) & 0x1_FFFF;
            let columns = number("columns", 32).clamp(1, 64);
            let rows = number("rows", 32).clamp(1, 128);
            // (Sprites have the second half of the palette.)
            let base = if at >= 0x1_0000 { 256 } else { 0 } + if depth == 8 { 0 } else { (number("palette", 0) & 15) * 16 };
            let w = columns * 8;
            (w, rows * 8, (0..w * rows * 8).map(|i| {
                let (x, y) = (i % w, i / w);
                match dot(at + (y / 8 * columns + x / 8) * depth * 8, depth == 8, x & 7, y & 7) { 0 => CLEAR, k => colour(base + k as usize) }
            }).collect())
        }
        "map" => {
            let n = number("bg", 0);
            let sort = if n < 4 { p.sort(n) } else { 0 };
            let g = p.regs[BGCNT + n.min(3)] as usize;
            let (tiles, map, deep) = ((g >> 2 & 3) << 14, (g >> 8 & 31) << 11, g & 0x80 != 0);
            match sort {
                0 => return Err(format!("There’s no background {n} in mode {}.", p.mode())),
                1 => {
                    let (w, h) = (256usize << (g >> 14 & 1), 256usize << (g >> 15));
                    (w, h, (0..w * h).map(|i| {
                        let (x, y) = (i % w, i / w);
                        let block = x / 256 + y / 256 * (w / 256);
                        let e = p.vram16((map + block * 0x800 + (y / 8 % 32 * 32 + x / 8 % 32) * 2) & 0xFFFE) as usize;
                        let (x, y) = (if e & 0x400 != 0 { 7 - x % 8 } else { x % 8 }, if e & 0x800 != 0 { 7 - y % 8 } else { y % 8 });
                        let at = tiles + (e & 0x3FF) * if deep { 64 } else { 32 };
                        match if at < 0x1_0000 { dot(at, deep, x, y) } else { 0 } { 0 => CLEAR, k => colour(k as usize + if deep { 0 } else { (e >> 12) * 16 }) }
                    }).collect())
                }
                2 => {
                    let w = 128usize << (g >> 14);
                    (w, w, (0..w * w).map(|i| {
                        let (x, y) = (i % w, i / w);
                        let t = v[(map + y / 8 * (w / 8) + x / 8) & 0xFFFF] as usize;
                        match dot(tiles + t * 64 & 0xFFFF, true, x & 7, y & 7) { 0 => CLEAR, k => colour(k as usize) }
                    }).collect())
                }
                _ => {
                    // (Either page: the one that's showing if it isn't said.)
                    let page = if number("page", p.regs[DISPCNT] as u64 >> 4 & 1) != 0 { 0xA000 } else { 0 };
                    let (w, h) = if p.mode() == 5 { (160, 128) } else { (240, 160) };
                    (w, h, (0..w * h).map(|i| match p.mode() { 3 => Ppu::rgb(p.vram16(i * 2)), 4 => colour(v[page + i] as usize), _ => Ppu::rgb(p.vram16(page + i * 2)) }).collect())
                }
            }
        }
        "sprite" | "sprites" => {
            let one = |out: &mut Vec<u32>, wide: usize, n: usize, ox: usize, oy: usize| {
                let s = p.sprite(n);
                for (y, x) in (0..s.height).flat_map(|y| (0..s.width).map(move |x| (y, x))) {
                    let (fx, fy) = (if s.flip.0 { s.width - 1 - x } else { x }, if s.flip.1 { s.height - 1 - y } else { y });
                    let k = p.sprite_dot(&s, fx as usize, fy as usize) as usize;
                    if k != 0 {
                        out[(oy + y as usize) * wide + ox + x as usize] = colour(256 + k + if s.deep { 0 } else { s.palette * 16 });
                    }
                }
            };
            if what == "sprite" {
                let n = number("number", 0) & 127;
                let (w, h) = (p.sprite(n).width as usize, p.sprite(n).height as usize);
                let mut out = vec![CLEAR; w * h];
                one(&mut out, w, n, 0, 0);
                (w, h, out)
            } else {
                // All 128, sixteen to a row, each in as much room as the largest could take.
                let mut out = vec![CLEAR; 1024 * 512];
                (0..128).for_each(|n| one(&mut out, 1024, n, n % 16 * 64, n / 16 * 64));
                (1024, 512, out)
            }
        }
        _ => return Err(format!("There’s no picture of “{what}”: it’s screen, tiles, map, sprites, sprite or palette.")),
    })
}
