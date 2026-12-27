//! Cartridges: what files come wrapped in, what the ROM's header says, what
//! it saves with, and programs that go straight into memory instead.

use crate::elf;
use crate::save::Kind;
use std::io::Read;
use std::path::Path;

#[derive(Clone)]
pub struct Cart {
    pub rom: Vec<u8>,
    /// A program for the console's own memory, as another console would send down the cable: where each part goes, and where it starts.
    pub parts: Vec<(u32, Vec<u8>)>,
    pub start: u32,
    pub save: Kind,
    pub clock: bool,
    pub title: String,
    pub code: String,
    pub maker: String,
    pub version: u8,
    pub checksum: u8,
    /// Whether the header adds up to what it says.
    pub sound: bool,
    /// A number that's different for every ROM.
    pub id: u32,
    /// The ELF file it came from, which has its symbols.
    pub elf: Option<Vec<u8>>,
}

const BIGGEST: usize = 32 << 20;
const EWRAM: usize = 256 << 10;

impl Cart {
    pub fn open(path: &Path) -> Result<Cart, String> {
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let b = std::fs::read(path).map_err(|e| format!("“{name}” can’t be read: {e}."))?;
        Cart::new(&b, &name)
    }

    /// From a file's bytes: a ROM, a program, or a ZIP or gzip with one in. Its name says which, where it can't be told.
    pub fn new(b: &[u8], name: &str) -> Result<Cart, String> {
        let (b, name) = unwrap(b, name)?;
        let b = &b[..];
        if crate::bios::is_one(b) {
            return Err("That’s a console’s BIOS, not a game. It can be added in Settings.".into());
        }
        if b.starts_with(b"\x7FELF") {
            let e = elf::parse(b)?;
            let in_rom: Vec<_> = e.parts.iter().filter(|p| p.0 >> 24 & 0xFE == 8).collect();
            let mut c = if in_rom.is_empty() {
                if e.parts.is_empty() {
                    return Err("There’s nothing in the ELF file to run.".into());
                }
                Cart::parts(e.parts.clone(), e.entry)?
            } else {
                let mut rom = vec![];
                for (at, d) in in_rom {
                    let at = (*at & 0x1FF_FFFF) as usize;
                    if at + d.len() > BIGGEST {
                        return Err("It’s too big to be a Game Boy Advance ROM.".into());
                    }
                    if rom.len() < at + d.len() {
                        rom.resize(at + d.len(), 0);
                    }
                    rom[at..at + d.len()].copy_from_slice(d);
                }
                Cart::rom(rom)?
            };
            c.elf = Some(b.to_vec());
            return Ok(c);
        }
        if is_multiboot(&name) {
            if b.len() > EWRAM {
                return Err("It’s too big to go in the console’s memory: that’s 256K.".into());
            }
            return Cart::parts(vec![(0x0200_0000, b.to_vec())], 0x0200_00C0);
        }
        Cart::rom(b.to_vec())
    }

    pub fn parts(parts: Vec<(u32, Vec<u8>)>, start: u32) -> Result<Cart, String> {
        for (at, d) in &parts {
            let room = match at >> 24 { 2 => EWRAM, 3 => 0x8000, _ => 0 };
            if (*at as usize & 0xFF_FFFF) + d.len() > room {
                return Err(format!("It wants to go where there’s no memory, at 0x{at:08X}."));
            }
        }
        let head = parts.iter().find(|p| p.0 == 0x0200_0000).map_or(vec![], |p| p.1.clone());
        let mut c = Cart::describe(&head);
        c.id = parts.iter().fold(0x811C_9DC5, |h, p| hash(hash(h, &p.0.to_le_bytes()), &p.1));
        (c.parts, c.start) = (parts, start);
        Ok(c)
    }
    pub fn rom(mut rom: Vec<u8>) -> Result<Cart, String> {
        if rom.len() < 4 {
            return Err("There’s nothing in it.".into());
        }
        if rom.len() > BIGGEST {
            return Err("It’s too big to be a Game Boy Advance ROM.".into());
        }
        rom.resize(rom.len().next_multiple_of(4), 0);
        let mut c = Cart::describe(&rom);
        c.id = hash(0x811C_9DC5, &rom);
        c.save = Kind::find(&rom);
        c.clock = find(&rom, b"SIIRTC_V");
        c.rom = rom;
        Ok(c)
    }

    /// What the header says, if there is one. (Nothing depends on it.)
    fn describe(b: &[u8]) -> Cart {
        let text = |at: usize, n: usize| -> String { b.get(at..at + n).unwrap_or(&[]).iter().take_while(|c| **c != 0).filter(|c| (32..127).contains(*c)).map(|c| *c as char).collect::<String>().trim().into() };
        let sum = b.get(0xA0..0xBD).map_or(0, |b| b.iter().fold(0u8, |s, b| s.wrapping_sub(*b))).wrapping_sub(0x19);
        let checksum = b.get(0xBD).copied().unwrap_or(0);
        Cart {
            rom: vec![], parts: vec![], start: 0x0800_0000, save: Kind::None, clock: false,
            title: text(0xA0, 12), code: text(0xAC, 4), maker: text(0xB0, 2), version: b.get(0xBC).copied().unwrap_or(0), checksum, sound: b.len() > 0xBD && sum == checksum && b[0xB2] == 0x96, id: 0, elf: None,
        }
    }

    pub fn region_name(&self) -> &'static str {
        match self.code.chars().nth(3) {
            Some('J') => "Japan",
            Some('E') => "North America",
            Some('P') => "Europe",
            Some('D') => "Germany",
            Some('F') => "France",
            Some('S') => "Spain",
            Some('I') => "Italy",
            Some('H') => "Netherlands",
            Some('K') => "South Korea",
            Some('C') => "China",
            Some('X' | 'Y' | 'Z') => "Europe",
            _ => "",
        }
    }
    pub fn multiboot(&self) -> bool {
        self.rom.is_empty()
    }
    pub fn size(&self) -> usize {
        if self.multiboot() { self.parts.iter().map(|p| p.1.len()).sum() } else { self.rom.len() }
    }
}

fn hash(h: u32, b: &[u8]) -> u32 {
    b.iter().fold(h, |h, b| (h ^ *b as u32).wrapping_mul(0x0100_0193))
}
/// Whether some words are in the ROM: the libraries that do the saving put their names there, on a word.
pub fn find(rom: &[u8], what: &[u8]) -> bool {
    rom.chunks_exact(4).enumerate().any(|(i, w)| w == &what[..4] && rom[i * 4..].starts_with(what))
}

/// Whether a file's name is one a program for the console's own memory has.
fn is_multiboot(n: &str) -> bool {
    let l = n.to_lowercase();
    l.ends_with(".mb") || l.ends_with("_mb.gba") || l.ends_with(".mb.gba") || l.ends_with("_mb.bin")
}
/// Whether a file's name is one a ROM might have.
pub fn is_rom_name(n: &str) -> bool {
    let l = n.to_lowercase();
    [".gba", ".agb", ".bin", ".mb", ".elf"].iter().any(|e| l.ends_with(e))
}

fn unwrap<'a>(b: &'a [u8], name: &str) -> Result<(std::borrow::Cow<'a, [u8]>, String), String> {
    if b.starts_with(&[0x1F, 0x8B]) {
        let mut out = vec![];
        flate2::read::GzDecoder::new(b).take(BIGGEST as u64 + 1024).read_to_end(&mut out).map_err(|_| "It’s compressed, but damaged.")?;
        return Ok((out.into(), name.to_lowercase().trim_end_matches(".gz").into()));
    }
    if b.starts_with(b"PK\x03\x04") {
        return unzip(b).map(|(b, n)| (b.into(), n));
    }
    if b.starts_with(b"7z\xBC\xAF") {
        return Err("It’s a 7-Zip archive: take the ROM out of it first.".into());
    }
    Ok((b.into(), name.into()))
}

/// The ROM in a ZIP, and what it's called: the first file that's called one, or else the biggest.
fn unzip(b: &[u8]) -> Result<(Vec<u8>, String), String> {
    let bad = || "The ZIP’s damaged.".to_string();
    let le = |at: usize, n: usize| b.get(at..at + n).map(|b| b.iter().rev().fold(0usize, |v, b| v << 8 | *b as usize)).ok_or_else(bad);
    let end = (0..=b.len().saturating_sub(22)).rev().take(70_000).find(|i| b[*i..].starts_with(b"PK\x05\x06")).ok_or_else(bad)?;
    let (n, mut at) = (le(end + 10, 2)?, le(end + 16, 4)?);
    let mut best: Option<(bool, usize, usize, usize, usize, String)> = None;
    for _ in 0..n {
        if b.get(at..at + 4) != Some(b"PK\x01\x02") {
            return Err(bad());
        }
        let (method, packed, size, name, local) = (le(at + 10, 2)?, le(at + 20, 4)?, le(at + 24, 4)?, le(at + 28, 2)?, le(at + 42, 4)?);
        let text = String::from_utf8_lossy(b.get(at + 46..at + 46 + name).ok_or_else(bad)?).to_string();
        at += 46 + name + le(at + 30, 2)? + le(at + 32, 2)?;
        let is = is_rom_name(&text);
        if !text.ends_with('/') && best.as_ref().is_none_or(|x| (is, size) > (x.0, x.2)) {
            best = Some((is, packed, size, method, local, text));
        }
    }
    let (_, packed, size, method, local, name) = best.ok_or("There’s nothing in the ZIP.")?;
    let from = local + 30 + le(local + 26, 2)? + le(local + 28, 2)?;
    let d = b.get(from..from + packed).ok_or_else(bad)?;
    match method {
        0 => Ok((d.to_vec(), name)),
        8 => {
            let mut v = vec![];
            flate2::read::DeflateDecoder::new(d).take(size.min(BIGGEST + 1024) as u64).read_to_end(&mut v).map_err(|_| bad())?;
            Ok((v, name))
        }
        _ => Err("The ZIP’s compressed in a way that isn’t supported.".into()),
    }
}
