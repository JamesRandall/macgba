//! Names for addresses: programs' own, symbol files', the hardware's, and where source lines are.

use crate::asm::Sort;
use crate::names;
use std::collections::{BTreeMap, HashMap};
use std::path::Path;

#[derive(Default)]
pub struct Symbols {
    /// By where they really are: see `fold`. The last named wins.
    by_address: BTreeMap<u32, (String, u32)>,
    by_name: HashMap<String, u32>,
    pub files: Vec<String>,
    /// Address, file, line; in order. Line 0 ends some code.
    lines: Vec<(u32, u32, u32)>,
    /// Where it changes between ARM, Thumb and things that aren't code.
    sorts: BTreeMap<u32, Sort>,
    /// Our own BIOS's, if that's what it's using.
    bios: BTreeMap<u32, &'static str>,
}

/// One address for the places that are the same place.
fn fold(a: u32) -> u32 {
    match a >> 24 { 2 => a & 0x0203_FFFF, 3 => a & 0x0300_7FFF, 8..=0xD => 0x0800_0000 | a & 0x1FF_FFFF, _ => a }
}

impl Symbols {
    pub fn new(ours: bool) -> Symbols {
        Symbols { bios: if ours { crate::bios::names().iter().map(|n| (n.1, n.0.as_str())).collect() } else { BTreeMap::new() }, ..Symbols::default() }
    }

    pub fn len(&self) -> usize {
        self.by_name.len()
    }
    pub fn is_empty(&self) -> bool {
        self.by_name.is_empty()
    }
    pub fn clear(&mut self) {
        *self = Symbols { bios: std::mem::take(&mut self.bios), ..Symbols::default() };
    }
    pub fn add(&mut self, name: &str, address: u32) {
        self.by_name.insert(name.to_lowercase(), address);
        self.by_address.insert(fold(address), (name.into(), address));
    }
    pub fn address(&self, name: &str) -> Option<u32> {
        self.by_name.get(&name.to_lowercase()).copied().or_else(|| names::address(name)).or_else(|| self.bios.iter().find(|b| b.1.eq_ignore_ascii_case(name)).map(|b| *b.0))
    }
    pub fn exact(&self, a: u32) -> Option<&str> {
        self.by_address.get(&fold(a)).map(|s| s.0.as_str()).or_else(|| self.bios.get(&a).copied())
    }
    /// A name of its own, or the hardware's.
    pub fn label(&self, a: u32) -> Option<String> {
        self.exact(a).map(String::from).or_else(|| names::hardware(a))
    }
    /// The symbol an address is in, where that is, and how far in.
    pub fn at(&self, a: u32) -> Option<(&str, u32, u32)> {
        let a = fold(a);
        if a < 0x4000 {
            let (from, n) = self.bios.range(..=a).next_back()?;
            return Some((n, *from, a - from));
        }
        let (from, n) = self.by_address.range(a & 0xFF00_0000..=a).next_back()?;
        // (Memory's names are for small things.)
        let most = if a >> 24 >= 8 { 0x1_0000 } else { 0x1000 };
        (a - from < most).then_some((n.0.as_str(), n.1, a - from))
    }
    /// Whether an address has ARM, Thumb or something else at it, if that's known.
    pub fn sort(&self, a: u32) -> Option<Sort> {
        let a = fold(a);
        if a < 0x4000 {
            return (!self.bios.is_empty()).then_some(Sort::Arm);
        }
        self.sorts.range(a & 0xFF00_0000..=a).next_back().map(|s| *s.1)
    }
    /// "main", "main+0x14".
    pub fn describe(&self, a: u32) -> Option<String> {
        names::hardware(a).or_else(|| self.at(a).map(|(s, _, off)| if off == 0 { s.into() } else { format!("{s}+0x{off:X}") }))
    }
    pub fn name(&self, a: u32) -> String {
        self.describe(a).unwrap_or(format!("0x{a:08X}"))
    }

    pub fn search(&self, text: &str, max: usize) -> Vec<(String, u32)> {
        let t = text.to_lowercase();
        let mut v: Vec<(String, u32)> = self.by_address.values().cloned().chain(names::all()).filter(|s| s.0.to_lowercase().contains(&t)).collect();
        v.sort_by_key(|s| (s.0.to_lowercase() != t, !s.0.to_lowercase().starts_with(&t), s.1));
        v.truncate(max);
        v
    }

    pub fn line(&self, a: u32) -> Option<(&str, u32)> {
        let a = fold(a);
        let i = self.lines.partition_point(|l| l.0 <= a);
        let l = self.lines[..i].last()?;
        (l.2 != 0).then(|| (self.files[l.1 as usize].as_str(), l.2))
    }
    /// The first address of a line, or the next with any code.
    pub fn line_address(&self, file: &str, line: u32) -> Option<(u32, u32)> {
        let tail = |p: &str| p.rsplit(['/', '\\']).next().unwrap_or(p).to_lowercase();
        let exact: Vec<u32> = (0..self.files.len() as u32).filter(|&i| self.files[i as usize] == file).collect();
        let files = if exact.is_empty() { (0..self.files.len() as u32).filter(|&i| tail(&self.files[i as usize]) == tail(file)).collect() } else { exact };
        self.lines.iter().filter(|l| files.contains(&l.1) && l.2 >= line && l.2 < line + 20).min_by_key(|l| (l.2, l.0)).map(|l| (l.0, l.2))
    }

    /// Lines of source: where each is, how long, its file, and its number.
    fn take_lines(&mut self, mut v: Vec<(u32, u32, u32, u32)>) {
        for l in v.iter_mut() {
            l.0 = fold(l.0);
        }
        v.sort();
        let mut end = None;
        for (at, length, file, line) in v {
            if let Some(e) = end.filter(|e| *e < at) {
                self.lines.push((e, 0, 0));
            }
            self.lines.push((at, file, line));
            end = Some(at + length);
        }
        if let Some(e) = end {
            self.lines.push((e, 0, 0));
        }
        self.lines.sort_by_key(|l| (l.0, l.2 != 0));
    }

    /// Takes in what's known of a program that's been assembled here.
    pub fn take(&mut self, p: &crate::asm::Program) {
        for (n, a, place) in &p.labels {
            // (A constant has a value but isn't the name of a place.)
            if *place {
                self.add(n, *a);
            } else {
                self.by_name.insert(n.to_lowercase(), *a);
            }
        }
        for l in &p.lines {
            if !l.bytes.is_empty() && self.sort(l.address) != Some(l.sort) {
                self.sorts.insert(fold(l.address), l.sort);
            }
        }
        let base = self.files.len() as u32;
        self.files.extend(p.files.iter().cloned());
        self.take_lines(p.lines.iter().filter(|l| l.line > 0).map(|l| (l.address, l.bytes.len() as u32, base + l.file as u32, l.line)).collect());
    }

    /// Takes what an ELF file knows: names, lines, and where it's Thumb.
    pub fn take_elf(&mut self, b: &[u8]) -> Result<(), String> {
        let e = crate::elf::parse(b)?;
        for n in &e.names {
            // ($a, $t and $d say what's from there on.)
            let mark = match n.name.split('.').next().unwrap() { "$a" => Some(Sort::Arm), "$t" => Some(Sort::Thumb), "$d" => Some(Sort::Data), _ => None };
            match mark {
                Some(s) => { self.sorts.insert(fold(n.address), s); }
                None if n.name.starts_with('$') => {}
                None if n.place && n.address != 0 => self.add(&n.name, n.address),
                None => { self.by_name.insert(n.name.to_lowercase(), n.address); }
            }
        }
        let base = self.files.len() as u32;
        self.files.extend(e.files);
        self.lines.extend(e.lines.iter().map(|l| (fold(l.0), if l.2 == 0 { 0 } else { base + l.1 }, l.2)));
        self.lines.sort_by_key(|l| (l.0, l.2 != 0));
        Ok(())
    }

    /// Reads a symbol file: an ELF, No$gba's .sym, a linker's map, or a name and an address to a line however it's put.
    /// Says how many names and lines there were.
    pub fn load(&mut self, path: &Path) -> Result<(usize, usize), String> {
        let b = std::fs::read(path).map_err(|e| e.to_string())?;
        let before = (self.len(), self.lines.len());
        if b.starts_with(b"\x7FELF") { self.take_elf(&b)? } else { self.plain(&String::from_utf8_lossy(&b)) }
        if (self.len(), self.lines.len()) == before && before.0 == 0 {
            return Err("There are no symbols in it.".into());
        }
        Ok((self.len().saturating_sub(before.0), self.lines.len().saturating_sub(before.1)))
    }

    fn plain(&mut self, t: &str) {
        let map = t.contains("Memory Configuration");
        for l in t.lines() {
            let l = l.split(';').next().unwrap().trim();
            let mut w = l.split_whitespace();
            // "08000100 .thumb"
            if let (Some(a), Some(s), None) = (w.next(), w.next(), w.next()) {
                if let (Ok(a), true) = (u32::from_str_radix(a, 16), s.starts_with('.')) {
                    let sort = match &s[1..] { "arm" => Sort::Arm, "thumb" => Sort::Thumb, _ => Sort::Data };
                    self.sorts.insert(fold(a), sort);
                    continue;
                }
            } else if map {
                // (The rest of it's sections and the files they came from.)
                continue;
            }
            if let Some((n, a)) = parse(l) {
                self.add(&n, a);
            }
        }
    }
}

/// A line with a name and an address.
fn parse(l: &str) -> Option<(String, u32)> {
    let w: Vec<&str> = l.split([' ', '\t', '=', ',']).filter(|w| !w.is_empty()).collect();
    let hex = |h: &str| u32::from_str_radix(h, 16).ok();
    let marked = |w: &str| hex(w.strip_prefix('$').or(w.strip_prefix("0x"))?.trim_end_matches(':'));
    let bare = |w: &str| if (4..=8).contains(&w.len()) { hex(w) } else { None };
    let named = |w: &str| {
        let n = w.trim_end_matches(':');
        (n.starts_with(|c: char| c.is_ascii_alphabetic() || "_@.:".contains(c)) && n.len() > 1 && !matches!(n.to_lowercase().as_str(), "equ" | "abs")).then(|| n.to_string())
    };
    let i = w.iter().position(|w| marked(w).is_some()).or_else(|| w.iter().position(|w| bare(w).is_some() && w.starts_with(|c: char| c.is_ascii_digit()))).or_else(|| w.iter().rposition(|w| bare(w).is_some()))?;
    let a = marked(w[i]).or_else(|| bare(w[i]))?;
    let n = w.iter().enumerate().filter(|(k, _)| *k != i).find_map(|(_, w)| named(w))?;
    // (Thumb functions' addresses are sometimes odd.)
    Some((n, if a >> 24 >= 8 { a & !1 } else { a }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_of_symbols() {
        for (l, n, a) in [("08000100 T main", "main", 0x0800_0100), ("0x03000010 player_x", "player_x", 0x0300_0010), ("main = $08000201", "main", 0x0800_0200), ("08000010 00000020 t loop", "loop", 0x0800_0010), ("Reset 080000C0", "Reset", 0x0800_00C0)] {
            assert_eq!(parse(l), Some((n.into(), a)), "{l}");
        }
        assert_eq!(parse("nothing here"), None);
    }

    #[test]
    fn files_of_symbols() {
        let d = std::env::temp_dir().join(format!("macgba-symbols-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let write = |n: &str, t: &str| { std::fs::write(d.join(n), t).unwrap(); d.join(n) };
        let mut s = Symbols::default();
        let p = write("a.sym", "; made by no$gba\n080000C0 .arm\n080000C0 start\n08000100 .thumb\n08000100 main\n08000200 .wrd:0010\n");
        assert_eq!(s.load(&p).unwrap().0, 2);
        assert_eq!((s.sort(0x0800_00C4), s.sort(0x0A00_0102), s.sort(0x0800_0204), s.sort(0x0200_0000)), (Some(Sort::Arm), Some(Sort::Thumb), Some(Sort::Data), None));
        assert_eq!(s.describe(0x0A00_0112).as_deref(), Some("main+0x12"));
        s.clear();
        let p = write("a.map", "Archive member included\nMemory Configuration\n .text.main     0x08000400       0x20 main.o\n                0x08000400                main\n");
        s.load(&p).unwrap();
        assert_eq!((s.len(), s.address("MAIN")), (1, Some(0x0800_0400)));
        std::fs::remove_dir_all(&d).unwrap();
    }
}
