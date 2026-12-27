//! The picture: four backgrounds, sprites, windows and blending. A line's
//! drawn in as many pieces as the program changes its registers in, so a
//! change part of the way along starts part of the way along.

use crate::state::{State, Sync};

pub const WIDTH: usize = 240;
pub const HEIGHT: usize = 160;
/// Clocks in a line, and from its start to the first dot, then four for each.
pub const LINE: u64 = 1232;
pub const FIRST_DOT: u64 = 46;
pub const LINES: u16 = 228;

/// Nothing there. (Colours are 15 bits.)
const CLEAR: u16 = 0x8000;

#[derive(Clone, Copy)]
struct Dot {
    /// (Which it is: it's looked up when it's shown.)
    colour: u16,
    priority: u8,
    /// It's blended whatever the blending register says.
    glass: bool,
    mosaic: bool,
}
const EMPTY: Dot = Dot { colour: CLEAR, priority: 4, glass: false, mosaic: false };

/// Where a background that turns has got to.
#[derive(Clone, Copy, Default, Debug)]
pub struct Turn {
    pub pa: i16,
    pub pb: i16,
    pub pc: i16,
    pub pd: i16,
    /// What was written, and what's in use: added to each line.
    pub x: i32,
    pub y: i32,
    pub now: [i32; 2],
    /// Whether they've been written since the last line began, which is when it's looked at.
    pub written: [bool; 2],
    /// Those at the start of a mosaic's block.
    block: [i32; 2],
}

/// Registers, by where they are over two.
pub const DISPCNT: usize = 0;
pub const DISPSTAT: usize = 2;
pub const BGCNT: usize = 4;
pub const BGOFS: usize = 8;
pub const WINH: usize = 0x20;
pub const WINV: usize = 0x22;
pub const WININ: usize = 0x24;
pub const WINOUT: usize = 0x25;
pub const MOSAIC: usize = 0x26;
pub const BLDCNT: usize = 0x28;
pub const BLDALPHA: usize = 0x29;
pub const BLDY: usize = 0x2A;

pub struct Ppu {
    pub vram: Box<[u8; 0x1_8000]>,
    pub pram: [u8; 0x400],
    pub oam: [u8; 0x400],
    pub regs: [u16; 0x2C],
    pub turn: [Turn; 2],
    pub line: u16,
    /// How much of this line's been drawn.
    drawn: usize,
    /// Which backgrounds were on, at the starts of the last three lines: one that's turned on takes that long.
    on: [u8; 3],
    /// Whether each window's open, up and down; and across, as it goes along.
    pub open_v: [bool; 2],
    open_h: [bool; 2],
    /// The sprites on this line, drawn while the last one was; and the next's.
    sprites: Box<[Dot; WIDTH]>,
    holes: [bool; WIDTH],
    next_sprites: Box<[Dot; WIDTH]>,
    next_holes: [bool; WIDTH],
    /// The picture so far: 0xFFBBGGRR.
    pub screen: Vec<u32>,
    /// The debugger's: which aren't to be seen (four backgrounds, then sprites).
    pub hidden: u8,
}

const LAYERS: usize = 6;
const SPRITES: usize = 4;
const BACKDROP: usize = 5;

/// Sprites' sizes, by shape and size.
const SIZES: [[(u8, u8); 4]; 4] = [[(8, 8), (16, 16), (32, 32), (64, 64)], [(16, 8), (32, 8), (32, 16), (64, 32)], [(8, 16), (8, 32), (16, 32), (32, 64)], [(8, 8), (8, 8), (8, 8), (8, 8)]];

/// A sprite, taken out of its three words.
#[derive(Clone, Copy, Debug)]
pub struct Sprite {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    /// How much room it has: twice as much, if it turns and says so.
    pub room: (i32, i32),
    pub affine: bool,
    pub shown: bool,
    /// 0 solid, 1 glass, 2 a window, 3 not allowed.
    pub mode: u8,
    pub mosaic: bool,
    pub deep: bool,
    pub flip: (bool, bool),
    pub matrix: usize,
    pub tile: usize,
    pub priority: u8,
    pub palette: usize,
}

impl Ppu {
    pub fn new() -> Ppu {
        let mut p = Ppu {
            vram: vec![0u8; 0x1_8000].into_boxed_slice().try_into().unwrap(), pram: [0; 0x400], oam: [0; 0x400], regs: [0; 0x2C], turn: [Turn::default(); 2], line: 0, drawn: 0, on: [0; 3],
            open_v: [false; 2], open_h: [false; 2], sprites: Box::new([EMPTY; WIDTH]), holes: [false; WIDTH], next_sprites: Box::new([EMPTY; WIDTH]), next_holes: [false; WIDTH], screen: vec![0xFF00_0000; WIDTH * HEIGHT], hidden: 0,
        };
        p.regs[DISPCNT] = 0x80;
        for t in &mut p.turn {
            (t.pa, t.pd) = (256, 256);
        }
        p
    }

    pub fn mode(&self) -> u8 {
        (self.regs[DISPCNT] & 7) as u8
    }
    pub fn blank(&self) -> bool {
        self.regs[DISPCNT] & 0x80 != 0
    }
    pub fn bitmap(&self) -> bool {
        (3..=5).contains(&self.mode())
    }
    /// A colour as the console has it, as the picture has it.
    #[inline(always)]
    pub fn rgb(c: u16) -> u32 {
        let c = c as u32;
        let wide = |v: u32| v << 3 | v >> 2;
        0xFF00_0000 | wide(c >> 10 & 31) << 16 | wide(c >> 5 & 31) << 8 | wide(c & 31)
    }
    #[inline(always)]
    pub fn colour(&self, i: usize) -> u16 {
        u16::from_le_bytes([self.pram[i * 2 & 0x3FE], self.pram[i * 2 & 0x3FE | 1]]) & 0x7FFF
    }
    #[inline(always)]
    pub fn vram16(&self, a: usize) -> u16 {
        u16::from_le_bytes([self.vram[a], self.vram[a + 1]])
    }

    /// The backgrounds this mode has: 0 none, 1 ordinary, 2 one that turns, 3 a picture.
    pub fn sort(&self, n: usize) -> u8 {
        match (self.mode(), n) {
            (0, _) | (1, 0 | 1) => 1,
            (1, 2) | (2, 2 | 3) => 2,
            (3..=5, 2) => 3,
            _ => 0,
        }
    }

    // MARK: Lines

    /// A register's about to change, or the line's over: draws up to here with it as it was.
    pub fn draw_to(&mut self, x: usize) {
        if self.line >= HEIGHT as u16 || x <= self.drawn {
            return;
        }
        let (from, to) = (self.drawn, x.min(WIDTH));
        self.drawn = to;
        if from < to {
            self.draw(from, to);
        }
    }

    pub fn start_line(&mut self, line: u16) {
        self.line = line;
        self.drawn = 0;
        let on = (self.regs[DISPCNT] >> 8 & 15) as u8;
        self.on = [self.on[1], self.on[2], on];
        for w in 0..2 {
            let v = self.regs[WINV + w];
            if line == v >> 8 { self.open_v[w] = true }
            if line == v & 255 { self.open_v[w] = false }
        }
        for t in &mut self.turn {
            let (from, by) = ([t.x, t.y], [t.pb as i32, t.pd as i32]);
            for i in 0..2 {
                if line == HEIGHT as u16 || std::mem::take(&mut t.written[i]) {
                    t.now[i] = from[i];
                } else if (1..HEIGHT as u16).contains(&line) {
                    t.now[i] = t.now[i].wrapping_add(by[i]);
                }
            }
        }
        if line < HEIGHT as u16 {
            let tall = (self.regs[MOSAIC] >> 4 & 15) + 1;
            for t in &mut self.turn {
                if line % tall == 0 {
                    t.block = t.now;
                }
            }
        }
        std::mem::swap(&mut self.sprites, &mut self.next_sprites);
        std::mem::swap(&mut self.holes, &mut self.next_holes);
    }

    /// The last of the line's dots has gone: it's drawn, and the next line's sprites are got ready.
    pub fn end_line(&mut self) {
        self.draw_to(WIDTH);
        let next = if self.line == LINES - 1 { 0 } else { self.line + 1 };
        if next < HEIGHT as u16 {
            self.draw_sprites(next as i32);
        }
    }

    // MARK: Sprites

    pub fn sprite(&self, n: usize) -> Sprite {
        let w = |i: usize| u16::from_le_bytes([self.oam[n * 8 + i * 2], self.oam[n * 8 + i * 2 + 1]]);
        let (a, b, c) = (w(0), w(1), w(2));
        let (width, height) = SIZES[(a >> 14) as usize][(b >> 14) as usize];
        let (width, height) = (width as i32, height as i32);
        let affine = a & 0x100 != 0;
        let twice = affine && a & 0x200 != 0;
        let (x, y) = ((b & 0x1FF) as i32, (a & 0xFF) as i32);
        Sprite {
            x: if x >= 240 { x - 512 } else { x }, y: if y >= 160 { y - 256 } else { y }, width, height, room: if twice { (width * 2, height * 2) } else { (width, height) }, affine, shown: affine || a & 0x200 == 0,
            mode: (a >> 10 & 3) as u8, mosaic: a & 0x1000 != 0, deep: a & 0x2000 != 0, flip: (!affine && b & 0x1000 != 0, !affine && b & 0x2000 != 0), matrix: (b >> 9 & 31) as usize,
            tile: (c & 0x3FF) as usize, priority: (c >> 10 & 3) as u8, palette: (c >> 12) as usize,
        }
    }
    pub fn matrix(&self, n: usize) -> [i16; 4] {
        [0, 1, 2, 3].map(|i| i16::from_le_bytes([self.oam[n * 32 + i * 8 + 6], self.oam[n * 32 + i * 8 + 7]]))
    }
    /// A dot of a sprite: which colour of its palette, and 0 if it's clear.
    #[inline(always)]
    pub fn sprite_dot(&self, s: &Sprite, x: usize, y: usize) -> u8 {
        let across = if self.regs[DISPCNT] & 0x40 != 0 { s.width as usize / 8 << s.deep as usize } else { 32 };
        let mut t = s.tile;
        if s.deep && across == 32 {
            t &= !1;
        }
        let t = t + y / 8 * across + (x / 8 << s.deep as usize) & 0x3FF;
        if self.bitmap() && t < 512 {
            return 0;
        }
        let at = 0x1_0000 + t * 32;
        if s.deep {
            // (Past the end, it starts again.)
            self.vram[0x1_0000 | (at + (y & 7) * 8 + (x & 7)) & 0x7FFF]
        } else {
            self.vram[at + (y & 7) * 4 + (x & 7) / 2] >> ((x & 1) * 4) & 15
        }
    }

    fn draw_sprites(&mut self, line: i32) {
        self.next_sprites.fill(EMPTY);
        self.next_holes.fill(false);
        let c = self.regs[DISPCNT];
        if c & 0x1000 == 0 || self.blank() {
            return;
        }
        // There's only so much time to do them in.
        let mut time = if c & 0x20 != 0 { 954 } else { 1210 };
        let tall = (self.regs[MOSAIC] >> 12 & 15) as i32 + 1;
        for n in 0..128 {
            let s = self.sprite(n);
            if !s.shown || s.mode == 3 {
                continue;
            }
            // (Tall ones that start near the bottom come round to the top.)
            let (rw, rh) = s.room;
            let y = if s.y + rh > 256 && s.y > line { s.y - 256 } else { s.y };
            if line < y || line >= y + rh {
                continue;
            }
            time -= if s.affine { 10 + rw * 2 } else { rw };
            if time < 0 {
                break;
            }
            let line = if s.mosaic { (line - line % tall).max(y) } else { line };
            let base = if s.deep { 256 } else { 256 + s.palette * 16 };
            let row = line - y;
            let m = if s.affine { self.matrix(s.matrix) } else { [0; 4] };
            let (hx, hy) = (rw / 2, rh / 2);
            for i in 0..rw {
                let x = s.x + i;
                if !(0..WIDTH as i32).contains(&x) {
                    continue;
                }
                let (tx, ty) = if s.affine {
                    let (dx, dy) = (i - hx, row - hy);
                    ((m[0] as i32 * dx + m[1] as i32 * dy >> 8) + s.width / 2, (m[2] as i32 * dx + m[3] as i32 * dy >> 8) + s.height / 2)
                } else {
                    (if s.flip.0 { rw - 1 - i } else { i }, if s.flip.1 { rh - 1 - row } else { row })
                };
                if tx < 0 || ty < 0 || tx >= s.width || ty >= s.height {
                    continue;
                }
                let k = self.sprite_dot(&s, tx as usize, ty as usize) as usize;
                let x = x as usize;
                if s.mode == 2 {
                    self.next_holes[x] |= k != 0;
                    continue;
                }
                let d = &mut self.next_sprites[x];
                if s.priority < d.priority || d.colour == CLEAR {
                    // (Even a clear dot of one in front has its priority taken: the hardware's mistake, which games rely on.)
                    if k != 0 {
                        d.colour = (base + k) as u16;
                        d.glass = s.mode == 1;
                    }
                    d.priority = s.priority;
                    d.mosaic = s.mosaic;
                }
            }
        }
    }

    // MARK: Backgrounds

    fn draw_text(&self, n: usize, from: usize, to: usize, out: &mut [u16; WIDTH]) {
        let c = self.regs[BGCNT + n];
        let (ox, oy) = (self.regs[BGOFS + n * 2] as usize & 511, self.regs[BGOFS + n * 2 + 1] as usize & 511);
        let (tiles, map) = ((c as usize >> 2 & 3) << 14, (c as usize >> 8 & 31) << 11);
        let deep = c & 0x80 != 0;
        let (wide, high) = (c & 0x4000 != 0, c & 0x8000 != 0);
        let (mx, my) = self.blocks(c);
        let line = self.line as usize;
        let y = oy + line - line % my;
        let row = map + if high && y & 256 != 0 { if wide { 0x1000 } else { 0x800 } } else { 0 } + (y >> 3 & 31) * 64;
        let (mut last, mut entry, mut at) = (usize::MAX, 0u16, 0usize);
        for x in from..to {
            let px = ox + x - x % mx;
            let column = px >> 3 & 63;
            if column != last {
                last = column;
                let a = row + if wide && column >= 32 { 0x800 } else { 0 } + (column & 31) * 2;
                entry = self.vram16(a & 0xFFFE);
                let ty = if entry & 0x800 != 0 { 7 - (y & 7) } else { y & 7 };
                at = tiles + (entry as usize & 0x3FF) * if deep { 64 } else { 32 } + ty * if deep { 8 } else { 4 };
            }
            // (There's nothing for backgrounds in the sprites' memory.)
            if at >= 0x1_0000 {
                out[x] = CLEAR;
                continue;
            }
            let tx = if entry & 0x400 != 0 { 7 - (px & 7) } else { px & 7 };
            let (k, base) = if deep { (self.vram[at + tx], 0) } else { (self.vram[at + tx / 2] >> ((tx & 1) * 4) & 15, (entry >> 12) as usize * 16) };
            out[x] = if k == 0 { CLEAR } else { self.colour(base + k as usize) };
        }
    }
    /// How big a mosaic's blocks are, for a background.
    fn blocks(&self, c: u16) -> (usize, usize) {
        let m = self.regs[MOSAIC] as usize;
        if c & 0x40 != 0 { ((m & 15) + 1, (m >> 4 & 15) + 1) } else { (1, 1) }
    }

    fn draw_turned(&self, n: usize, from: usize, to: usize, out: &mut [u16; WIDTH]) {
        let c = self.regs[BGCNT + n];
        let (tiles, map) = ((c as usize >> 2 & 3) << 14, (c as usize >> 8 & 31) << 11);
        let size = 128i32 << (c >> 14);
        let around = c & 0x2000 != 0;
        self.each_turned(n, from, to, |x, mut px, mut py| {
            if around {
                (px, py) = (px & (size - 1), py & (size - 1));
            } else if px < 0 || py < 0 || px >= size || py >= size {
                out[x] = CLEAR;
                return;
            }
            let (px, py) = (px as usize, py as usize);
            let t = self.vram[(map + (py >> 3) * (size as usize >> 3) + (px >> 3)) & 0xFFFF] as usize;
            let k = self.vram[(tiles + t * 64 + (py & 7) * 8 + (px & 7)) & 0xFFFF];
            out[x] = if k == 0 { CLEAR } else { self.colour(k as usize) };
        });
    }
    #[inline(always)]
    fn each_turned(&self, n: usize, from: usize, to: usize, mut f: impl FnMut(usize, i32, i32)) {
        let c = self.regs[BGCNT + n];
        let t = &self.turn[n - 2];
        let mosaic = c & 0x40 != 0;
        let (mx, _) = self.blocks(c);
        let [ox, oy] = if mosaic { t.block } else { t.now };
        for x in from..to {
            let i = (x - x % mx) as i32;
            f(x, ox.wrapping_add(t.pa as i32 * i) >> 8, oy.wrapping_add(t.pc as i32 * i) >> 8);
        }
    }
    fn draw_picture(&self, from: usize, to: usize, out: &mut [u16; WIDTH]) {
        let mode = self.mode();
        let page = if self.regs[DISPCNT] & 0x10 != 0 { 0xA000 } else { 0 };
        let (w, h) = if mode == 5 { (160, 128) } else { (240, 160) };
        self.each_turned(2, from, to, |x, px, py| {
            if px < 0 || py < 0 || px >= w || py >= h {
                out[x] = CLEAR;
                return;
            }
            let i = (py * w + px) as usize;
            out[x] = match mode {
                3 => self.vram16(i * 2) & 0x7FFF,
                4 => match self.vram[page + i] { 0 => CLEAR, k => self.colour(k as usize) },
                _ => self.vram16(page + i * 2) & 0x7FFF,
            };
        });
    }

    // MARK: Putting it together

    fn draw(&mut self, from: usize, to: usize) {
        let row = self.line as usize * WIDTH;
        let c = self.regs[DISPCNT];
        if from == 0 {
            // (One whose left is past its right goes round the edge of the picture.)
            for w in 0..2 {
                let h = self.regs[WINH + w];
                let (left, right) = (h >> 8, h & 255);
                self.open_h[w] = left > right;
            }
        }
        if self.blank() {
            self.screen[row + from..row + to].fill(0xFFFF_FFFF);
            return;
        }
        let hidden = self.hidden;
        let mut layers = [[CLEAR; WIDTH]; 4];
        // Backgrounds that are on, in the order they're in, front to back.
        let on = self.on[0] & self.on[1] & self.on[2] & (c >> 8) as u8 & !hidden;
        let mut order = [(0usize, 0u8); 4];
        let mut count = 0;
        for priority in 0..4 {
            for n in 0..4 {
                if on >> n & 1 == 0 || (self.regs[BGCNT + n] & 3) as u8 != priority {
                    continue;
                }
                match self.sort(n) {
                    1 => self.draw_text(n, from, to, &mut layers[n]),
                    2 => self.draw_turned(n, from, to, &mut layers[n]),
                    3 => self.draw_picture(from, to, &mut layers[n]),
                    _ => continue,
                }
                order[count] = (n, priority);
                count += 1;
            }
        }
        let backdrop = self.colour(0);
        let blend = self.regs[BLDCNT];
        let effect = blend >> 6 & 3;
        let (eva, evb, evy) = ((self.regs[BLDALPHA] & 31).min(16) as u32, (self.regs[BLDALPHA] >> 8 & 31).min(16) as u32, (self.regs[BLDY] & 31).min(16) as u32);
        let windows = (c >> 13) as u8;
        let (inside, outside) = (self.regs[WININ], self.regs[WINOUT]);
        let sprites = c & 0x1000 != 0 && hidden & 16 == 0;
        let wide = (self.regs[MOSAIC] >> 8 & 15) as usize + 1;
        for x in from..to {
            // Which window it's in says what's to be seen.
            for w in 0..2 {
                let h = self.regs[WINH + w];
                if x == (h >> 8) as usize { self.open_h[w] = true }
                if x == (h & 255) as usize { self.open_h[w] = false }
            }
            let seen = if windows == 0 {
                0x3F
            } else if windows & 1 != 0 && self.open_v[0] && self.open_h[0] {
                inside as u8 & 0x3F
            } else if windows & 2 != 0 && self.open_v[1] && self.open_h[1] {
                (inside >> 8) as u8 & 0x3F
            } else if windows & 4 != 0 && self.holes[x] {
                (outside >> 8) as u8 & 0x3F
            } else {
                outside as u8 & 0x3F
            };
            let mut s = if sprites && seen & 16 != 0 { self.sprites[x] } else { EMPTY };
            if s.mosaic && wide > 1 {
                // A block starts again where the first of the sprites in it does.
                let mut from = x;
                while from % wide != 0 && self.sprites[from - 1].mosaic {
                    from -= 1;
                }
                s = self.sprites[from];
            }
            // The two at the front.
            let mut top = [(BACKDROP, backdrop); 2];
            let mut found = 0;
            let mut left = s.colour != CLEAR;
            for &(n, priority) in &order[..count] {
                if left && s.priority <= priority {
                    top[found] = (SPRITES, self.colour(s.colour as usize));
                    found += 1;
                    left = false;
                    if found == 2 { break }
                }
                if seen >> n & 1 != 0 && layers[n][x] != CLEAR {
                    top[found] = (n, layers[n][x]);
                    found += 1;
                    if found == 2 { break }
                }
            }
            if left && found < 2 {
                top[found] = (SPRITES, self.colour(s.colour as usize));
            }
            let [(a, front), (b, behind)] = top;
            debug_assert!(a < LAYERS && b < LAYERS);
            let under = blend >> (8 + b) & 1 != 0 && !(a == BACKDROP && b == BACKDROP);
            let v = if a == SPRITES && s.glass && under {
                mix(front, behind, eva, evb)
            } else if seen & 32 != 0 && blend >> a & 1 != 0 {
                match effect {
                    1 if under => mix(front, behind, eva, evb),
                    2 => fade(front, evy, true),
                    3 => fade(front, evy, false),
                    _ => front,
                }
            } else {
                front
            };
            self.screen[row + x] = Self::rgb(v);
        }
        if self.regs[1] & 1 != 0 {
            // A test the makers left in: neighbours swap their greens.
            for x in (from & !1..to & !1).step_by(2) {
                let (l, r) = (self.screen[row + x], self.screen[row + x + 1]);
                (self.screen[row + x], self.screen[row + x + 1]) = (l & 0xFFFF_00FF | r & 0xFF00, r & 0xFFFF_00FF | l & 0xFF00);
            }
        }
    }
}

impl Default for Ppu {
    fn default() -> Self {
        Self::new()
    }
}

fn mix(a: u16, b: u16, eva: u32, evb: u32) -> u16 {
    let one = |at: u32| ((a as u32 >> at & 31) * eva + (b as u32 >> at & 31) * evb >> 4).min(31) << at;
    (one(0) | one(5) | one(10)) as u16
}
fn fade(a: u16, by: u32, up: bool) -> u16 {
    let one = |at: u32| { let v = a as u32 >> at & 31; (if up { v + ((31 - v) * by >> 4) } else { v - (v * by >> 4) }) << at };
    (one(0) | one(5) | one(10)) as u16
}

impl Sync for Turn {
    fn sync(&mut self, s: &mut State) {
        self.pa.sync(s);
        self.pb.sync(s);
        self.pc.sync(s);
        self.pd.sync(s);
        self.x.sync(s);
        self.y.sync(s);
        self.now.sync(s);
        self.written.sync(s);
        self.block.sync(s);
    }
}
impl Sync for Dot {
    fn sync(&mut self, s: &mut State) {
        self.colour.sync(s);
        self.priority.sync(s);
        self.glass.sync(s);
        self.mosaic.sync(s);
        if s.loading() && self.colour != CLEAR {
            self.colour &= 511;
        }
    }
}
impl Sync for Ppu {
    fn sync(&mut self, s: &mut State) {
        s.bytes(&mut self.vram[..]);
        s.bytes(&mut self.pram);
        s.bytes(&mut self.oam);
        self.regs.sync(s);
        self.turn.sync(s);
        self.line.sync(s);
        self.drawn.sync(s);
        self.on.sync(s);
        self.open_v.sync(s);
        self.open_h.sync(s);
        self.sprites.sync(s);
        self.holes.sync(s);
        self.next_sprites.sync(s);
        self.next_holes.sync(s);
        if s.loading() {
            self.line %= LINES;
            self.drawn = self.drawn.min(WIDTH);
        }
    }
}
