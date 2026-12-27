//! An assembler for ARM and Thumb, in the way GNU's is written: enough for
//! patching a program as it runs, and for writing whole ones.
//!
//! What it makes of a source file is a cartridge, or with `.multiboot` a
//! program for the console's own memory. Code starts in `.text`, in the
//! cartridge; what's in `.iwram`, `.data` and `.ewram` runs somewhere else,
//! and it's for the program to copy it there: `__iwram_lma` is where it is,
//! and `__iwram_start` and `__iwram_end` where it goes.

use crate::disasm::{self, CONDITIONS, SUMS};
use crate::expr::{self, Scope};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::Path;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Sort { Arm, Thumb, Data }

pub struct Line {
    /// Where it runs, and where it's kept.
    pub address: u32,
    pub kept: u32,
    pub bytes: Vec<u8>,
    pub sort: Sort,
    pub source: String,
    pub file: usize,
    pub line: u32,
}

#[derive(Default)]
pub struct Program {
    pub lines: Vec<Line>,
    /// Name, value, and whether it's somewhere rather than a number.
    pub labels: Vec<(String, u32, bool)>,
    pub files: Vec<String>,
    /// It's for the console's own memory, not a cartridge.
    pub multiboot: bool,
}

#[derive(Clone, Copy, PartialEq, Debug)]
struct Label {
    value: u32,
    place: bool,
    /// A Thumb function: its address is odd, wherever it's to be jumped to.
    thumb: bool,
}

/// Where things go: what each part's called, and where it runs. All but the first are kept in the cartridge after it.
const SECTIONS: [(&str, u32); 7] = [("text", 0x0800_0000), ("rodata", 0), ("iwram", 0x0300_0000), ("data", 0), ("bss", 0), ("ewram", 0x0200_0000), ("sbss", 0)];
const COUNT: usize = SECTIONS.len();
const EMPTY: [bool; COUNT] = [false, false, false, false, true, false, true];

#[derive(Clone, Copy, PartialEq, Default, Debug)]
struct Place {
    run: u32,
    kept: u32,
}

struct Names<'a> {
    p: &'a Pass<'a>,
    at: u32,
    index: Option<u32>,
    /// The first name asked for, and one that isn't there.
    first: RefCell<Option<Label>>,
    missing: Cell<bool>,
}
impl Scope for Names<'_> {
    fn name(&self, n: &str) -> Option<i64> {
        if let (Some(i), "i") = (self.index, n) {
            return Some(i as i64);
        }
        if n == "." || n == "pc" && self.p.patch {
            return Some(self.at as i64);
        }
        let l = self.p.find(n);
        if let Some(l) = l {
            self.first.borrow_mut().get_or_insert(l);
            return Some(l.value as i64);
        }
        if let Some(v) = self.p.outside.name(n).filter(|_| n.len() > 2 || self.p.patch) {
            return Some(v);
        }
        if let Some(v) = crate::names::address(n) {
            return Some(v as i64);
        }
        self.missing.set(true);
        self.p.lenient.then_some(self.at as i64)
    }
    fn read(&self, a: u32, n: u32) -> u32 {
        self.p.outside.read(a, n)
    }
    fn bare(&self) -> bool {
        self.p.patch
    }
}

struct Macro {
    args: Vec<(String, String)>,
    lines: Vec<Source>,
}

struct Pass<'a> {
    labels: HashMap<String, Label>,
    order: Vec<String>,
    outside: &'a dyn Scope,
    patch: bool,
    /// The first time through, names that aren't known yet are let by.
    lenient: bool,
    /// Where each part is, from last time, and how far through each it's got.
    bases: [Place; COUNT],
    used: [u32; COUNT],
    section: usize,
    back: Vec<usize>,
    thumb: bool,
    unified: bool,
    function: bool,
    /// Which names have been given out as numbers: `1:`, for `1b` and `1f`.
    numbered: HashMap<u32, u32>,
    macros: HashMap<String, Macro>,
    calls: u32,
    aliases: HashMap<String, usize>,
    /// Words waiting for somewhere to go, for each part; and where the last ones went.
    pool: [Vec<Word>; COUNT],
    pools: [u32; COUNT],
    pooled: HashMap<(usize, u32, usize), u32>,
    pooled_now: HashMap<(usize, u32, usize), u32>,
    rows: Vec<(u32, Vec<u8>)>,
    out: Vec<Line>,
    multiboot: bool,
    last: Sort,
    /// Which of a table's being worked out.
    index: Option<u32>,
    file: usize,
    line: u32,
    text: String,
    depth: u32,
}
#[derive(Clone, PartialEq)]
struct Word {
    value: u32,
    /// (One that isn't known is never the same as another.)
    known: bool,
}

fn is_shift(s: &str) -> bool {
    let l = s.trim().to_lowercase();
    let k = l.split([' ', '\t', '#']).next().unwrap();
    k == "rrx" || k != l && (k == "asl" || disasm::SHIFTS.contains(&k))
}

/// Splits at commas that aren't inside anything.
fn split(s: &str) -> Vec<&str> {
    let (mut out, mut depth, mut quote, mut from) = (vec![], 0, None, 0);
    let mut last = ' ';
    for (i, c) in s.char_indices() {
        match (quote, c) {
            (Some(q), c) if c == q && last != '\\' => quote = None,
            (Some(_), _) => {}
            (None, '"') => quote = Some(c),
            // (A quote in front of a comma's a character's.)
            (None, '\'') if s[i + 1..].chars().nth(1) == Some('\'') => quote = Some(c),
            (None, '(' | '[' | '{') => depth += 1,
            (None, ')' | ']' | '}') => depth -= 1,
            (None, ',') if depth == 0 => {
                out.push(s[from..i].trim());
                from = i + 1;
            }
            _ => {}
        }
        last = if last == '\\' { ' ' } else { c };
    }
    if !s[from..].trim().is_empty() || !out.is_empty() {
        out.push(s[from..].trim());
    }
    out
}

/// Takes a line's comments out, and splits it at semicolons. `open` is whether it's inside one that goes on over lines.
fn statements(l: &str, open: &mut bool) -> Vec<String> {
    let mut out = vec![String::new()];
    let c: Vec<char> = l.chars().collect();
    let mut quote = false;
    let mut i = 0;
    if !*open && l.trim_start().starts_with('#') {
        return vec![];
    }
    while i < c.len() {
        let two = (c[i], c.get(i + 1).copied().unwrap_or(' '));
        if *open {
            if two == ('*', '/') { *open = false; i += 1 }
        } else if quote {
            out.last_mut().unwrap().push(c[i]);
            if c[i] == '\\' && i + 1 < c.len() {
                i += 1;
                out.last_mut().unwrap().push(c[i]);
            } else if c[i] == '"' {
                quote = false;
            }
        } else if c[i] == '\'' && c.get(i + 2) == Some(&'\'') {
            out.last_mut().unwrap().extend(&c[i..i + 3]);
            i += 2;
        } else if two == ('/', '*') {
            *open = true;
            i += 1;
            out.last_mut().unwrap().push(' ');
        } else if c[i] == '@' || two == ('/', '/') {
            break;
        } else if c[i] == ';' {
            out.push(String::new());
        } else {
            quote = c[i] == '"';
            out.last_mut().unwrap().push(c[i]);
        }
        i += 1;
    }
    // (Names go on their own, so what's after them can be anything.)
    let mut apart = vec![];
    for s in out {
        let mut rest = s.trim();
        while let Some((n, r)) = rest.split_once(':').filter(|(n, _)| !n.is_empty() && n.chars().all(|c| c.is_ascii_alphanumeric() || "_.$\\@()".contains(c))) {
            apart.push(format!("{n}:"));
            rest = r.trim();
        }
        if !rest.is_empty() {
            apart.push(rest.into());
        }
    }
    apart
}

fn string(s: &str) -> Result<Vec<u8>, String> {
    let s = s.trim();
    let s = s.strip_prefix('"').and_then(|s| s.strip_suffix('"')).ok_or("It needs some text, in quotes.")?;
    let mut out = vec![];
    let mut c = s.bytes().peekable();
    while let Some(b) = c.next() {
        if b != b'\\' {
            out.push(b);
            continue;
        }
        match c.next() {
            Some(b'n') => out.push(10),
            Some(b't') => out.push(9),
            Some(b'r') => out.push(13),
            Some(d @ b'0'..=b'7') => {
                let mut v = (d - b'0') as u32;
                for _ in 0..2 {
                    if let Some(d @ b'0'..=b'7') = c.peek().copied() { v = v * 8 + (d - b'0') as u32; c.next(); }
                }
                out.push(v as u8);
            }
            Some(b'x') => {
                let mut v = 0;
                while let Some(d) = c.peek().and_then(|d| (*d as char).to_digit(16)) { v = v * 16 + d; c.next(); }
                out.push(v as u8);
            }
            Some(b) => out.push(b),
            None => {}
        }
    }
    Ok(out)
}

/// What can come after each instruction's name, besides a condition.
fn suffixes(base: &str) -> &'static [&'static str] {
    match base {
        "and" | "eor" | "sub" | "rsb" | "add" | "adc" | "sbc" | "rsc" | "orr" | "bic" | "mov" | "mvn" | "lsl" | "lsr" | "asr" | "ror" | "rrx" | "mul" | "mla" | "umull" | "umlal" | "smull" | "smlal" | "neg" => &["", "s"],
        "tst" | "teq" | "cmp" | "cmn" => &["p", "", "s"],
        "ldr" => &["", "b", "h", "sb", "sh", "t", "bt"],
        "str" => &["", "b", "h", "t", "bt"],
        "ldm" | "stm" => &["", "ia", "ib", "da", "db", "fd", "ed", "fa", "ea"],
        "swp" => &["", "b"],
        _ => &[""],
    }
}
const BASES: [&str; 47] = [
    "umull", "umlal", "smull", "smlal", "push", "adrl", "and", "eor", "sub", "rsb", "add", "adc", "sbc", "rsc", "orr", "bic", "mov", "mvn", "lsl", "lsr", "asr", "ror", "rrx", "mul", "mla", "neg", "tst", "teq", "cmp", "cmn", "ldr", "str", "ldm", "stm", "swp", "swi", "svc", "mrs", "msr",
    "pop", "nop", "adr", "cpy", "bx", "bl", "b", "udf",
];

/// An instruction's name, its condition, and what else is on the end of it: in either order.
fn mnemonic(w: &str) -> Option<(&'static str, u32, &'static str)> {
    let condition = |s: &str| match s { "" | "al" => Some(14), "hs" => Some(2), "lo" => Some(3), s => CONDITIONS.iter().position(|c| *c == s).map(|c| c as u32) };
    for base in BASES {
        let Some(rest) = w.strip_prefix(base) else { continue };
        for s in suffixes(base) {
            for c in [rest.strip_suffix(s), rest.strip_prefix(s)].into_iter().flatten() {
                if let Some(c) = condition(c) {
                    return Some((base, c, s));
                }
            }
        }
    }
    None
}

impl<'a> Pass<'a> {
    fn find(&self, n: &str) -> Option<Label> {
        let b = n.as_bytes();
        let last = *b.last()?;
        if (last == b'b' || last == b'f') && b.len() > 1 && b[..b.len() - 1].iter().all(u8::is_ascii_digit) {
            let k: u32 = n[..n.len() - 1].parse().ok()?;
            let so_far = self.numbered.get(&k).copied().unwrap_or(0);
            return self.labels.get(&format!("{k}@{}", if last == b'f' { so_far + 1 } else { so_far })).copied();
        }
        self.labels.get(n).copied()
    }
    fn at(&self) -> u32 {
        self.bases[self.section].run.wrapping_add(self.used[self.section])
    }
    /// An expression, what name it starts with, and whether everything in it's known.
    fn work_out(&self, e: &str) -> Result<(i64, Option<Label>, bool), String> {
        let e = e.trim();
        let n = Names { p: self, at: self.at(), index: self.index, first: RefCell::new(None), missing: Cell::new(false) };
        let v = expr::eval(e, &n)?;
        Ok((v, n.first.take(), !n.missing.get()))
    }
    fn eval(&self, e: &str) -> Result<i64, String> {
        // (Sums come out as 32 bits, whatever their sign.)
        self.work_out(e).map(|v| if v.0 > i32::MAX as i64 { v.0 as u32 as i32 as i64 } else { v.0 })
    }
    /// A whole word: a Thumb function's is odd.
    fn word(&self, e: &str) -> Result<(u32, bool), String> {
        let (v, l, known) = self.work_out(e)?;
        Ok((v as u32 | l.is_some_and(|l| l.thumb && l.value == v as u32) as u32, known))
    }
    fn fits(&self, v: i64, bytes: u32) -> Result<(), String> {
        let top = 1i64 << (8 * bytes);
        if self.lenient || (-(top / 2)..top).contains(&v) { Ok(()) } else { Err(format!("{v} doesn’t fit in {bytes} byte{}.", if bytes == 1 { "" } else { "s" })) }
    }

    fn label(&mut self, n: &str, l: Label, again: bool) -> Result<(), String> {
        let number = n.contains('@');
        if !number && (!n.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_' || c == '.') || !n.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.' || c == '$')) {
            return Err(format!("“{n}” won’t do as a name."));
        }
        if self.order.iter().any(|o| o == n) {
            if !again {
                return Err(format!("“{n}” is there twice."));
            }
        } else {
            self.order.push(n.into());
        }
        self.labels.insert(n.into(), l);
        Ok(())
    }

    fn emit(&mut self, bytes: Vec<u8>, sort: Sort) -> Result<(), String> {
        if bytes.is_empty() {
            return Ok(());
        }
        let s = self.section;
        if EMPTY[s] && bytes.iter().any(|b| *b != 0) {
            return Err(format!("Nothing in “.{}” is kept: it can only be “.space”.", SECTIONS[s].0));
        }
        let (address, kept) = (self.at(), self.bases[s].kept.wrapping_add(self.used[s]));
        self.used[s] += bytes.len() as u32;
        if self.used[s] > 32 << 20 {
            return Err("That’s more than there’s room for.".into());
        }
        self.last = sort;
        if !EMPTY[s] {
            self.out.push(Line { address, kept, bytes, sort, source: self.text.clone(), file: self.file, line: self.line });
        }
        Ok(())
    }

    // MARK: Lines

    fn run(&mut self, lines: &[Source]) -> Result<(), (usize, u32, String)> {
        let mut i = 0;
        // Which .ifs it's in: whether this part's wanted, and whether one has been.
        let mut ifs: Vec<(bool, bool)> = vec![];
        while i < lines.len() {
            let l = &lines[i];
            i += 1;
            if self.depth <= 1 {
                (self.file, self.line) = (l.file, l.line);
            }
            let here = (self.file, self.line);
            let fail = |e: String| (here.0, here.1, e);
            let t = l.text.trim();
            let (word, rest) = t.split_once(char::is_whitespace).map_or((t, ""), |(a, b)| (a, b.trim()));
            let w = word.to_lowercase();
            let on = ifs.iter().all(|x| x.0);
            if w.starts_with(".if") {
                let v = on && match w.as_str() {
                    ".ifdef" => self.labels.contains_key(rest) && self.order.iter().any(|o| o == rest) || self.outside.name(rest).is_some(),
                    ".ifndef" | ".ifnotdef" => !self.order.iter().any(|o| o == rest),
                    ".ifb" => rest.is_empty(),
                    ".ifnb" => !rest.is_empty(),
                    ".ifc" | ".ifnc" => { let a = split(rest); (a.first() == a.get(1)) == (w == ".ifc") }
                    _ => {
                        let v = self.eval(rest).map_err(fail)?;
                        match w.as_str() { ".if" | ".ifne" => v != 0, ".ifeq" => v == 0, ".ifgt" => v > 0, ".ifge" => v >= 0, ".iflt" => v < 0, ".ifle" => v <= 0, _ => return Err(fail(format!("There’s no “{w}”."))) }
                    }
                };
                ifs.push((v, v || !on));
                continue;
            }
            match w.as_str() {
                ".else" => {
                    let x = ifs.last_mut().ok_or_else(|| fail("There’s no “.if” for it.".into()))?;
                    *x = (!x.1, true);
                    continue;
                }
                ".elseif" => {
                    let done = ifs.last().ok_or_else(|| fail("There’s no “.if” for it.".into()))?.1;
                    let v = !done && self.eval(rest).map_err(fail)? != 0;
                    *ifs.last_mut().unwrap() = (v, done || v);
                    continue;
                }
                ".endif" => {
                    ifs.pop().ok_or_else(|| fail("There’s no “.if” for it.".into()))?;
                    continue;
                }
                _ if !on => continue,
                ".macro" | ".rept" | ".irp" | ".irpc" => {
                    // Everything to the end of it, with whatever's inside it.
                    let from = i;
                    let mut deep = 1;
                    let (open, close): (&[&str], &str) = if w == ".macro" { (&[".macro"], ".endm") } else { (&[".rept", ".irp", ".irpc"], ".endr") };
                    while deep > 0 {
                        let l = lines.get(i).ok_or_else(|| fail(format!("There’s no “{close}” for it.")))?;
                        let x = l.text.split_whitespace().next().unwrap_or("").to_lowercase();
                        deep += open.contains(&x.as_str()) as i32 - (x == close) as i32;
                        i += 1;
                    }
                    let inside = &lines[from..i - 1];
                    self.repeat(&w, rest, inside).map_err(|(f, l, e)| if f == usize::MAX { fail(e) } else { (f, l, e) })?;
                    continue;
                }
                ".exitm" => return Ok(()),
                _ => {}
            }
            if let Some(d) = &l.data {
                self.text = l.text.clone();
                self.emit(d.to_vec(), Sort::Data).map_err(fail)?;
                continue;
            }
            self.one(t).map_err(|e| e.unwrap_or_else(&fail))?;
        }
        if !ifs.is_empty() {
            return Err((self.file, self.line, "There’s an “.if” without its “.endif”.".into()));
        }
        Ok(())
    }

    fn repeat(&mut self, w: &str, rest: &str, inside: &[Source]) -> Result<(), (usize, u32, String)> {
        let fail = |e: String| (usize::MAX, 0, e);
        if w == ".macro" {
            let (name, args) = rest.split_once([' ', '\t', ',']).unwrap_or((rest, ""));
            // (They can be apart by commas, or only by spaces.)
            let args = if args.contains(',') { split(args) } else { args.split_whitespace().collect() };
            let args = args.iter().map(|a| { let (n, v) = a.split_once('=').unwrap_or((a, "")); (n.split(':').next().unwrap().trim().to_string(), v.trim().to_string()) }).collect();
            self.macros.insert(name.to_lowercase(), Macro { args, lines: inside.to_vec() });
            return Ok(());
        }
        let mut all: Vec<Source> = vec![];
        if w == ".rept" {
            let n = self.eval(rest).map_err(fail)?;
            if !(0..=65_536).contains(&n) {
                return Err(fail("That’s too many times.".into()));
            }
            (0..n).for_each(|_| all.extend_from_slice(inside));
        } else {
            let (name, list) = rest.split_once([',', ' ']).ok_or_else(|| fail("It needs a name, and what to go through.".into()))?;
            let values: Vec<String> = if w == ".irpc" { list.trim().chars().map(String::from).collect() } else { split(list).iter().map(|s| s.to_string()).collect() };
            for v in values {
                all.extend(inside.iter().map(|l| Source { text: fill(&l.text, &[(name.trim().to_string(), v.clone())], 0), ..l.clone() }));
            }
        }
        self.inside(&all)
    }
    fn inside(&mut self, lines: &[Source]) -> Result<(), (usize, u32, String)> {
        self.depth += 1;
        if self.depth > 40 {
            return Err((self.file, self.line, "It goes round in circles: a macro uses itself.".into()));
        }
        // (In a loop each line's its own; in a macro they're all where it was used.)
        let r = self.run(lines);
        self.depth -= 1;
        r
    }

    /// A statement, perhaps with labels before it. (`Err(Some)` says where, if it's somewhere else.)
    fn one(&mut self, t: &str) -> Result<(), OneError> {
        let mut rest = t;
        let w = rest.split(char::is_whitespace).next().unwrap_or("").to_lowercase();
        if !w.starts_with(".gfx") && !self.rows.is_empty() {
            let b = self.characters()?;
            self.emit(b, Sort::Data)?;
        }
        loop {
            // A name: with a colon, or a sign to say what it is.
            let word = rest.split([' ', '\t', ':', '=']).next().unwrap_or("");
            let after = rest[word.len()..].trim_start();
            if !word.is_empty() && after.starts_with(':') {
                let place = Label { value: self.at(), place: true, thumb: self.thumb && self.function };
                if let Ok(k) = word.parse::<u32>() {
                    let n = self.numbered.entry(k).or_insert(0);
                    *n += 1;
                    let key = format!("{k}@{n}");
                    self.label(&key, Label { thumb: false, ..place }, false)?;
                } else {
                    // (Names in a macro or for the inside of a function aren't functions.)
                    self.label(word, if word.starts_with('.') { Label { thumb: false, ..place } } else { place }, false)?;
                    if !word.starts_with('.') {
                        self.function = false;
                    }
                }
                rest = after[1..].trim();
                if rest.is_empty() {
                    return Ok(());
                }
                continue;
            }
            if !word.is_empty() && after.starts_with('=') && !after.starts_with("==") {
                let (v, l, _) = self.work_out(&after[1..])?;
                self.label(word, Label { value: v as u32, place: l.is_some_and(|l| l.place), thumb: false }, true)?;
                return Ok(());
            }
            break;
        }
        self.text = rest.into();
        let (word, args) = rest.split_once(char::is_whitespace).map_or((rest, ""), |(a, b)| (a, b.trim()));
        let w = word.to_lowercase();
        if let Some(m) = self.macros.get(&w) {
            let given = if args.contains(',') || args.contains('"') { split(args) } else { args.split_whitespace().collect() };
            // By name, or in order.
            let mut values = m.args.clone();
            let mut next = 0;
            for g in given {
                if let Some((n, v)) = g.split_once('=').filter(|(n, _)| m.args.iter().any(|a| a.0 == n.trim())) {
                    values.iter_mut().find(|a| a.0 == n.trim()).unwrap().1 = v.trim().into();
                    continue;
                }
                let Some(v) = values.get_mut(next) else { return Err(format!("“{word}” has only {} thing{} after it.", m.args.len(), if m.args.len() == 1 { "" } else { "s" }).into()) };
                v.1 = g.into();
                next += 1;
            }
            self.calls += 1;
            let lines: Vec<Source> = m.lines.iter().map(|l| Source { text: fill(&l.text, &values, self.calls), ..l.clone() }).collect();
            // (Everything it makes is this line's.)
            let was = self.depth;
            self.depth = self.depth.max(1);
            let r = self.inside(&lines);
            self.depth = was;
            return r.map_err(|e| OneError::At(e.0, e.1, format!("In “{word}”: {}", e.2)));
        }
        if w.starts_with('.') {
            return self.directive(&w, args).map_err(Into::into);
        }
        let here = self.at();
        if here & if self.thumb { 1 } else { 3 } != 0 {
            return Err("It isn’t on a boundary: it needs “.align” before it.".to_string().into());
        }
        if self.thumb {
            let b: Vec<u8> = self.thumb_code(&w, args)?.iter().flat_map(|h| (*h as u16).to_le_bytes()).collect();
            self.emit(b, Sort::Thumb)?;
        } else {
            let b: Vec<u8> = self.arm_code(&w, args)?.iter().flat_map(|w| w.to_le_bytes()).collect();
            self.emit(b, Sort::Arm)?;
        }
        Ok(())
    }

    /// The words that are waiting, here.
    fn flush(&mut self) -> Result<(), String> {
        let s = self.section;
        let words = std::mem::take(&mut self.pool[s]);
        let p = self.pools[s];
        self.pools[s] += 1;
        if words.is_empty() {
            return Ok(());
        }
        self.align(4)?;
        self.text = String::new();
        let line = std::mem::take(&mut self.line);
        for (i, w) in words.iter().enumerate() {
            self.pooled_now.insert((s, p, i), self.at());
            self.emit(w.value.to_le_bytes().to_vec(), Sort::Data)?;
        }
        self.line = line;
        Ok(())
    }
    /// Somewhere a word will be: where it went last time.
    fn from_pool(&mut self, value: u32, known: bool) -> u32 {
        let s = self.section;
        let w = Word { value, known };
        let i = self.pool[s].iter().position(|x| known && *x == w).unwrap_or_else(|| {
            self.pool[s].push(w);
            self.pool[s].len() - 1
        });
        self.pooled.get(&(s, self.pools[s], i)).copied().unwrap_or(self.at() + 8 & !3)
    }
    fn align(&mut self, n: u32) -> Result<(), String> {
        let mut by = (n - self.at() % n) % n;
        let sort = self.last;
        let mut b = vec![];
        // (Between instructions it does nothing at all; anywhere else it's empty.)
        if sort != Sort::Data && self.out.last().is_some_and(|l| l.address + l.bytes.len() as u32 == self.at()) && self.section < 6 {
            let (nop, size): (&[u8], u32) = if self.last == Sort::Thumb { (&[0xC0, 0x46], 2) } else { (&[0, 0, 0xA0, 0xE1], 4) };
            while by >= size && by % size == 0 {
                b.extend_from_slice(nop);
                by -= size;
            }
        }
        b.resize(b.len() + by as usize, 0);
        let sort = if by > 0 { Sort::Data } else { sort };
        self.emit(b, sort)
    }

    // MARK: Directives

    fn directive(&mut self, w: &str, rest: &str) -> Result<(), String> {
        let args = split(rest);
        let one = || -> Result<&str, String> { if args.len() == 1 { Ok(args[0]) } else { Err(format!("“{w}” needs one thing after it.")) } };
        let mut data = vec![];
        match w {
            ".arm" => self.thumb = false,
            ".thumb" => self.thumb = true,
            ".code" => self.thumb = match one()? { "16" => true, "32" => false, _ => return Err("It’s “.code 16” or “.code 32”.".into()) },
            ".thumb_func" => (self.thumb, self.function) = (true, true),
            ".type" => if args.get(1).is_some_and(|a| a.to_lowercase().contains("func")) { self.function = true },
            ".syntax" => self.unified = rest == "unified",
            ".global" | ".globl" | ".extern" | ".local" | ".hidden" | ".size" | ".cpu" | ".arch" | ".fpu" | ".file" | ".loc" | ".ident" | ".eabi_attribute" | ".func" | ".endfunc" | ".fnstart" | ".fnend" | ".cantunwind" | ".end" | ".title" | ".list" | ".nolist" => {}
            ".section" => {
                let n = args.first().copied().unwrap_or("").trim_matches('"').trim_start_matches('.').to_lowercase();
                let n = n.split('.').next().unwrap();
                let n = match n { "ewram_data" => "ewram", "iwram_data" => "data", "gba_crt0" | "crt0" | "init" => "text", "ewram_bss" => "sbss", "iwram_bss" => "bss", n => n };
                self.section = SECTIONS.iter().position(|s| s.0 == n).ok_or_else(|| format!("There’s no section called “{}”: there’s .text, .rodata, .iwram, .data, .bss, .ewram and .sbss.", args.first().unwrap_or(&"")))?;
            }
            ".text" | ".rodata" | ".iwram" | ".data" | ".bss" | ".ewram" | ".sbss" => self.section = SECTIONS.iter().position(|s| s.0 == &w[1..]).unwrap(),
            ".pushsection" => {
                self.back.push(self.section);
                return self.directive(".section", rest);
            }
            ".popsection" => self.section = self.back.pop().ok_or("There’s nothing to go back to.")?,
            ".multiboot" => self.multiboot = true,
            ".org" => {
                let v = self.eval(args.first().ok_or("Where?")?)? as u32;
                // (A small number's from the start of this part.)
                let v = if v < 0x0100_0000 && self.bases[self.section].run >= 0x0100_0000 { v } else { v.wrapping_sub(self.bases[self.section].run) };
                let by = v.wrapping_sub(self.used[self.section]);
                if by > 32 << 20 {
                    return if self.lenient { Ok(()) } else { Err("It can’t go back.".into()) };
                }
                let fill = args.get(1).map_or(Ok(0), |a| self.eval(a))? as u8;
                data = vec![fill; by as usize];
            }
            ".equ" | ".set" | ".equiv" => {
                let [n, v] = args[..] else { return Err("It needs a name, and what it is.".into()) };
                let (v, l, _) = self.work_out(v)?;
                return self.label(n, Label { value: v as u32, place: l.is_some_and(|l| l.place), thumb: false }, w != ".equiv");
            }
            ".req" | ".unreq" => return Err("It’s “name .req register”.".into()),
            ".byte" => for a in &args {
                if a.starts_with('"') {
                    data.extend(string(a)?);
                    continue;
                }
                let v = self.eval(a)?;
                self.fits(v, 1)?;
                data.push(v as u8);
            },
            ".hword" | ".short" | ".2byte" | ".half" => for a in &args {
                let v = self.eval(a)?;
                self.fits(v, 2)?;
                data.extend((v as u16).to_le_bytes());
            },
            ".word" | ".long" | ".int" | ".4byte" => for a in &args { data.extend(self.word(a)?.0.to_le_bytes()) },
            ".quad" | ".8byte" => for a in &args { data.extend(self.eval(a)?.to_le_bytes()) },
            ".ascii" => for a in &args { data.extend(string(a)?) },
            ".asciz" | ".string" => for a in &args { data.extend(string(a)?); data.push(0) },
            ".space" | ".skip" | ".zero" | ".fill" => {
                let n = self.eval(args.first().ok_or("How many?")?)?;
                let rest: Vec<i64> = args[1..].iter().map(|a| self.eval(a)).collect::<Result<_, _>>()?;
                // (.fill has how big each is in the middle.)
                let (size, v) = if w == ".fill" { (rest.first().copied().unwrap_or(1).clamp(0, 8), rest.get(1).copied().unwrap_or(0)) } else { (1, rest.first().copied().unwrap_or(0)) };
                if !(0..=32 << 20).contains(&(n * size)) {
                    return if self.lenient { Ok(()) } else { Err("That’s too many.".into()) };
                }
                (0..n).for_each(|_| data.extend(&v.to_le_bytes()[..size as usize]));
            }
            ".align" | ".p2align" | ".balign" | ".even" => {
                let n = match args.first() { Some(a) => self.eval(a)?, None => if w == ".even" { 1 } else { 2 } };
                let n = if w == ".balign" { n.max(1) as u32 } else { 1 << n.clamp(0, 16) };
                return if args.len() > 1 && !args[1].is_empty() {
                    let v = self.eval(args[1])? as u8;
                    let by = (n - self.at() % n) % n;
                    self.emit(vec![v; by as usize], Sort::Data)
                } else {
                    self.align(n)
                };
            }
            ".ltorg" | ".pool" => return self.flush(),
            ".error" | ".err" => return Err(string(rest).map_or("It says there’s something wrong.".into(), |s| String::from_utf8_lossy(&s).into_owned())),
            ".warning" | ".print" => {}
            // .header "TITLE" [, "CODE"]: what a cartridge starts with. (Not the logo the console's own BIOS looks for: that isn't ours to give.)
            ".header" => {
                if self.used[0] != 0 || self.section != 0 {
                    return Err("It’s got to be the first thing there is.".into());
                }
                let start = self.find("_start").or(self.find("start")).or(self.find("Start")).map_or(self.at() + 0xC0, |l| l.value);
                let to = (start.wrapping_sub(self.at() + 8) >> 2 & 0xFF_FFFF | 0xEA00_0000).to_le_bytes();
                data = vec![0; 0xC0];
                data[..4].copy_from_slice(&to);
                for (at, n, a) in [(0xA0, 12, args.first()), (0xAC, 4, args.get(1))] {
                    let t = a.map_or(Ok(vec![]), |a| string(a))?;
                    data[at..at + t.len().min(n)].copy_from_slice(&t[..t.len().min(n)]);
                }
                data[0xB0..0xB2].copy_from_slice(b"00");
                data[0xB2] = 0x96;
                data[0xBD] = data[0xA0..0xBD].iter().fold(0u8, |s, b| s.wrapping_sub(*b)).wrapping_sub(0x19);
                if self.multiboot {
                    // (That's where the console starts one of these.)
                    let to = (start.wrapping_sub(self.at() + 0xC8) >> 2 & 0xFF_FFFF | 0xEA00_0000).to_le_bytes();
                    data.extend(if start == self.at() + 0xC0 { vec![] } else { to.to_vec() });
                }
            }
            ".rgb" => for a in &args {
                let v = self.eval(a)?;
                data.extend((((v >> 19 & 31) | (v >> 11 & 31) << 5 | (v >> 3 & 31) << 10) as u16).to_le_bytes());
            },
            // .sine COUNT, SIZE [, MIDDLE]: once round, as halfwords; or as bytes, or words.
            ".sine" | ".sineb" | ".sinew" => {
                if args.len() < 2 {
                    return Err("It needs how many, and how big.".into());
                }
                let (n, size) = (self.eval(args[0])?.clamp(1, 4096), self.eval(args[1])? as f64);
                let middle = args.get(2).map_or(Ok(0), |a| self.eval(a))?;
                for i in 0..n {
                    let v = (((i as f64 / n as f64) * std::f64::consts::TAU).sin() * size).round() as i64 + middle;
                    data.extend(&v.to_le_bytes()[..match w { ".sineb" => 1, ".sinew" => 4, _ => 2 }]);
                }
            }
            // .tabh COUNT, SOMETHING: that many, of an expression with `i` in it.
            ".tabb" | ".tabh" | ".tabw" => {
                if args.len() != 2 {
                    return Err("It needs how many, and what, with “i” in it.".into());
                }
                let n = self.eval(args[0])?.clamp(0, 65_536) as u32;
                for i in 0..n {
                    self.index = Some(i);
                    let v = self.eval(args[1]);
                    self.index = None;
                    data.extend(&v?.to_le_bytes()[..match w { ".tabb" => 1, ".tabh" => 2, _ => 4 }]);
                }
            }
            // Rows of pixels, a digit each: collected until there's something else.
            ".gfx1" | ".gfx4" | ".gfx8" => {
                let row: Vec<u8> = rest.trim_matches('"').chars().map(|c| if c == '.' { Some(0) } else { c.to_digit(36).map(|d| d as u8) }).collect::<Option<_>>().ok_or("Pixels are digits, letters after 9, or dots.")?;
                if row.is_empty() || row.len() % 8 != 0 {
                    return Err("A row’s eight pixels, or a multiple of it.".into());
                }
                self.rows.push((w[4..].parse().unwrap(), row));
                return Ok(());
            }
            _ if args.first().is_some() && w == ".incbin" => {}
            _ => return Err(format!("There’s no “{w}”.")),
        }
        self.emit(data, Sort::Data)
    }

    /// The rows so far, as tiles.
    fn characters(&mut self) -> Result<Vec<u8>, String> {
        let rows = std::mem::take(&mut self.rows);
        let Some((deep, first)) = rows.first() else { return Ok(vec![]) };
        let wide = first.len();
        if rows.len() % 8 != 0 || rows.iter().any(|r| r.1.len() != wide || r.0 != *deep) {
            return Err("The rows of pixels before this aren’t in eights, or aren’t all as long.".into());
        }
        let mut out = vec![];
        for block in rows.chunks(8) {
            for t in 0..wide / 8 {
                for r in block {
                    let r = &r.1[t * 8..t * 8 + 8];
                    match deep {
                        1 => out.push(r.iter().enumerate().fold(0, |v, (i, c)| v | (*c != 0) as u8 * (1 << i))),
                        4 => out.extend(r.chunks(2).map(|p| p[0] & 15 | p[1] << 4)),
                        _ => out.extend(r),
                    }
                }
            }
        }
        Ok(out)
    }

    // MARK: Operands

    fn register(&self, s: &str) -> Option<u32> {
        let l = s.trim().to_lowercase();
        if let Some(r) = self.aliases.get(&l) {
            return Some(*r as u32);
        }
        match l.as_str() {
            "sp" => Some(13), "lr" => Some(14), "pc" => Some(15), "ip" => Some(12), "fp" => Some(11), "sl" => Some(10), "sb" => Some(9),
            _ => {
                let (k, n) = l.split_at_checked(1)?;
                let n = n.parse::<u32>().ok().filter(|_| !n.starts_with('+') && (n.len() == 1 || !n.starts_with('0')))?;
                match k { "r" if n < 16 => Some(n), "a" if (1..5).contains(&n) => Some(n - 1), "v" if (1..9).contains(&n) => Some(n + 3), _ => None }
            }
        }
    }
    fn need(&self, s: Option<&&str>) -> Result<u32, String> {
        let s = s.ok_or("There’s a register missing.")?;
        self.register(s).ok_or_else(|| format!("“{s}” isn’t a register."))
    }
    fn number(&self, s: &str) -> Result<i64, String> {
        self.eval(s.trim().trim_start_matches('#'))
    }
    fn list(&self, s: &str) -> Result<u32, String> {
        let s = s.trim().strip_prefix('{').and_then(|s| s.strip_suffix('}')).ok_or("It needs a list of registers, like {r0-r3, lr}.")?;
        let mut v = 0;
        for p in s.split(',').map(str::trim).filter(|p| !p.is_empty()) {
            let (a, b) = p.split_once('-').unwrap_or((p, p));
            let (a, b) = (self.need(Some(&a))?, self.need(Some(&b))?);
            if a > b {
                return Err(format!("“{p}” is the wrong way round."));
            }
            (a..=b).for_each(|r| v |= 1 << r);
        }
        if v == 0 { Err("There’s nothing in the list.".into()) } else { Ok(v) }
    }

    // MARK: ARM

    /// The end of an instruction that takes a number or a register, turned or not. And whether it was a number that won't go.
    fn operand(&self, a: &[&str]) -> Result<Result<u32, u32>, String> {
        let first = *a.first().ok_or("There’s something missing.")?;
        if let Some(m) = self.register(first) {
            return Ok(Ok(m | self.turn(&a[1..])?));
        }
        let v = self.number(first)? as u32;
        if let Some(by) = a.get(1) {
            let by = self.number(by)? as u32;
            if v > 255 || by & 1 != 0 || by > 30 {
                return Err("It’s a number up to 255, and an even turn up to 30.".into());
            }
            return Ok(Ok(1 << 25 | by << 7 | v));
        }
        Ok(disasm::encode(v).map(|e| 1 << 25 | e).ok_or(v))
    }
    fn turn(&self, a: &[&str]) -> Result<u32, String> {
        let Some(s) = a.first() else { return Ok(0) };
        if a.len() > 1 {
            return Err("There’s too much after it.".into());
        }
        let l = s.to_lowercase();
        if l == "rrx" {
            return Ok(3 << 5);
        }
        let (k, by) = l.split_at_checked(3).ok_or("It isn’t a shift.")?;
        let kind = disasm::SHIFTS.iter().position(|x| *x == k).or((k == "asl").then_some(0)).ok_or(format!("“{s}” isn’t a shift."))? as u32;
        if let Some(r) = self.register(by) {
            return Ok(r << 8 | kind << 5 | 1 << 4);
        }
        // (The case doesn't matter to a shift, but it does to a name in it.)
        let n = self.number(&s[3..])?;
        self.amount(kind, n).map(|n| if n == 0 && kind != 0 && !self.lenient && self.number(&s[3..]) == Ok(0) { 0 } else { n << 7 | kind << 5 })
    }
    fn amount(&self, kind: u32, n: i64) -> Result<u32, String> {
        match (kind, n) {
            (0, 0..=31) | (3, 1..=31) | (1 | 2, 1..=31) => Ok(n as u32),
            (1 | 2, 32) => Ok(0),
            (_, 0) => Ok(0),
            _ if self.lenient => Ok(1),
            _ => Err(format!("It can’t be shifted by {n}.")),
        }
    }

    fn too_big(v: u32) -> String {
        format!("0x{v:X} won’t go in an instruction: “ldr” with “=” will do it.")
    }
    fn arm_code(&mut self, w: &str, rest: &str) -> Result<Vec<u32>, String> {
        // name .req register
        if let Some(r) = rest.to_lowercase().strip_prefix(".req") {
            let r = self.need(Some(&r.trim()))?;
            self.aliases.insert(w.into(), r as usize);
            return Ok(vec![]);
        }
        let (base, cond, more) = mnemonic(w).ok_or_else(|| format!("There’s no “{w}” instruction."))?;
        let a = split(rest);
        let c = cond << 28;
        let s = (more == "s") as u32;
        let here = self.at();
        let wrong = || format!("“{base}” can’t be used like that.");
        let exactly = |n: usize| if a.len() == n { Ok(()) } else { Err(wrong()) };
        if let Some(op) = SUMS.iter().position(|x| *x == base) {
            let op = op as u32;
            let compares = (8..12).contains(&op);
            let (d, n, b) = match op {
                8..=11 => (if more == "p" { 15 } else { 0 }, self.need(a.first())?, &a[1..]),
                13 | 15 => (self.need(a.first())?, 0, &a[1..]),
                _ => {
                    let d = self.need(a.first())?;
                    // (With only two, it's both the answer and one of them.)
                    match a.get(1).and_then(|r| self.register(r)) {
                        Some(n) if a.len() > 2 && !is_shift(a[2]) => (d, n, &a[2..]),
                        _ => (d, d, &a[1..]),
                    }
                }
            };
            let (op, b) = match self.operand(b)? {
                Ok(b) => (op, b),
                // The other way about, it might go.
                Err(v) => {
                    let (o, x) = match op { 13 => (15, !v), 15 => (13, !v), 0 => (14, !v), 14 => (0, !v), 4 => (2, v.wrapping_neg()), 2 => (4, v.wrapping_neg()), 10 => (11, v.wrapping_neg()), 11 => (10, v.wrapping_neg()), 5 => (6, !v), 6 => (5, !v), _ => (op, v) };
                    match disasm::encode(x) { Some(e) => (o, 1 << 25 | e), None if self.lenient => (op, 1 << 25), None => return Err(Self::too_big(v)) }
                }
            };
            return Ok(vec![c | op << 21 | (s | compares as u32) << 20 | n << 16 | d << 12 | b]);
        }
        Ok(vec![c | match base {
            "lsl" | "lsr" | "asr" | "ror" | "rrx" | "neg" => {
                let d = self.need(a.first())?;
                if base == "rrx" || base == "neg" {
                    exactly(2)?;
                    let m = self.need(a.get(1))?;
                    return Ok(vec![if base == "neg" { c | 0x0260_0000 | s << 20 | m << 16 | d << 12 } else { c | 0x01A0_0060 | s << 20 | d << 12 | m }]);
                }
                let (m, by) = if a.len() == 3 { (self.need(a.get(1))?, a[2]) } else { exactly(2)?; (d, a[1]) };
                0x01A0_0000 | s << 20 | d << 12 | m | self.turn(&[&format!("{base} {by}")])?
            }
            "mul" => {
                let (d, m) = (self.need(a.first())?, self.need(a.get(1))?);
                let (m, y) = if a.len() == 3 { (m, self.need(a.get(2))?) } else { exactly(2)?; (m, d) };
                s << 20 | d << 16 | y << 8 | 0x90 | m
            }
            "mla" => {
                exactly(4)?;
                1 << 21 | s << 20 | self.need(a.first())? << 16 | self.need(a.get(3))? << 12 | self.need(a.get(2))? << 8 | 0x90 | self.need(a.get(1))?
            }
            "umull" | "umlal" | "smull" | "smlal" => {
                exactly(4)?;
                let k = match base { "umull" => 0, "umlal" => 1, "smull" => 2, _ => 3 };
                1 << 23 | k << 21 | s << 20 | self.need(a.get(1))? << 16 | self.need(a.first())? << 12 | self.need(a.get(3))? << 8 | 0x90 | self.need(a.get(2))?
            }
            "swp" => {
                exactly(3)?;
                let n = a[2].trim().strip_prefix('[').and_then(|x| x.strip_suffix(']')).ok_or_else(wrong)?;
                0x0100_0090 | ((more == "b") as u32) << 22 | self.need(Some(&n))? << 16 | self.need(a.first())? << 12 | self.need(a.get(1))?
            }
            "bx" => { exactly(1)?; 0x012F_FF10 | self.need(a.first())? }
            "b" | "bl" => {
                exactly(1)?;
                let to = self.eval(a[0])? as u32;
                let off = (to & !1).wrapping_sub(here + 8) as i32;
                if !self.lenient && (off & 3 != 0 || !(-0x200_0000..0x200_0000).contains(&off)) {
                    return Err("It’s too far to branch, or isn’t on a boundary.".into());
                }
                0x0A00_0000 | ((base == "bl") as u32) << 24 | off as u32 >> 2 & 0xFF_FFFF
            }
            "swi" | "svc" => { exactly(1)?; 0x0F00_0000 | self.number(a[0])? as u32 & 0xFF_FFFF }
            "nop" => 0x01A0_0000,
            "udf" => 0x07F0_00F0,
            "cpy" => { exactly(2)?; 0x01A0_0000 | self.need(a.first())? << 12 | self.need(a.get(1))? }
            "mrs" => {
                exactly(2)?;
                let p = a[1].to_lowercase();
                let spsr = match p.split('_').next().unwrap() { "cpsr" | "apsr" => 0, "spsr" => 1 << 22, _ => return Err(wrong()) };
                0x010F_0000 | spsr | self.need(a.first())? << 12
            }
            "msr" => {
                let p = a.first().ok_or_else(wrong)?.to_lowercase();
                let (p, f) = p.split_once('_').unwrap_or((&p, "fc"));
                let f = match f { "all" => "fsxc", "flg" => "f", "ctl" => "c", f => f };
                let f = f.chars().try_fold(0, |v, c| "cxsf".find(c).map(|i| v | 1 << (16 + i))).ok_or_else(wrong)?;
                let spsr = match p { "cpsr" => 0, "spsr" => 1 << 22, _ => return Err(wrong()) };
                let v = self.operand(&a[1..])?.or_else(|v| if self.lenient { Ok(1 << 25) } else { Err(Self::too_big(v)) })?;
                0x0120_F000 | spsr | f | v
            }
            "push" | "pop" => {
                let l = self.list(rest)?;
                if base == "push" { 0x092D_0000 | l } else { 0x08BD_0000 | l }
            }
            "ldm" | "stm" => {
                let load = base == "ldm";
                let (n, l) = rest.split_once(',').ok_or_else(wrong)?;
                let (n, back) = n.trim().strip_suffix('!').map_or((n.trim(), 0), |n| (n, 1));
                let l = l.trim();
                let (l, user) = l.strip_suffix('^').map_or((l, 0), |l| (l, 1));
                // P and U: whether it moves first, and which way.
                let pu = match (more, load) { ("" | "ia", _) | ("fd", true) | ("ea", false) => 1, ("ib", _) | ("ed", true) | ("fa", false) => 3, ("da", _) | ("fa", true) | ("ed", false) => 0, _ => 2 };
                0x0800_0000 | pu << 23 | user << 22 | back << 21 | (load as u32) << 20 | self.need(Some(&n))? << 16 | self.list(l)?
            }
            "adr" | "adrl" => {
                exactly(2)?;
                let d = self.need(a.first())?;
                let off = (self.eval(a[1])? as u32).wrapping_sub(here + 8);
                let (op, by) = if (off as i32) < 0 { (0x0240_0000, off.wrapping_neg()) } else { (0x0280_0000, off) };
                if base == "adrl" {
                    // In two goes.
                    let low = by & 0xFF << (by.trailing_zeros() & 30);
                    let e = |v| disasm::encode(v).or(self.lenient.then_some(0)).ok_or("It’s too far away.");
                    return Ok(vec![c | op | 15 << 16 | d << 12 | e(low)?, c | op | d << 16 | d << 12 | e(by - low)?]);
                }
                op | 15 << 16 | d << 12 | disasm::encode(by).or(self.lenient.then_some(0)).ok_or("It’s too far away, or an awkward distance: “adrl” or “ldr” with “=” will do it.")?
            }
            _ => return self.arm_memory(base == "ldr", more, &a, here).map(|v| vec![c | v]),
        }])
    }

    fn arm_memory(&mut self, load: bool, more: &str, a: &[&str], here: u32) -> Result<u32, String> {
        let d = self.need(a.first())?;
        let at = *a.get(1).ok_or("Where from?")?;
        let half = matches!(more, "h" | "sb" | "sh");
        let lenient = self.lenient;
        let user = matches!(more, "t" | "bt");
        let top = if half { 0x90 | match more { "h" => 1, "sb" => 2, _ => 3 } << 5 } else { 1 << 26 | (matches!(more, "b" | "bt") as u32) << 22 } | (load as u32) << 20 | d << 12;
        // A distance, in whichever of the two ways it goes in.
        let reach = |off: i64| -> Result<u32, String> {
            let (up, n) = ((off >= 0) as u32, off.unsigned_abs() as u32);
            let most = if half { 255 } else { 4095 };
            if n > most && !lenient {
                return Err(format!("{off} is too far: it’s {most} at most."));
            }
            Ok(up << 23 | if half { 1 << 22 | (n & 0xF0) << 4 | n & 15 } else { n & 0xFFF })
        };
        if let Some(v) = at.strip_prefix('=') {
            if !load || more != "" {
                return Err("Only a plain “ldr” can do that.".into());
            }
            let (v, known) = self.word(v)?;
            // It might go in the instruction itself.
            if known {
                for (op, v) in [(0x03A0_0000, v), (0x03E0_0000, !v)] {
                    if let Some(e) = disasm::encode(v) {
                        return Ok(op | d << 12 | e);
                    }
                }
            }
            let p = self.from_pool(v, known);
            return Ok(top | 1 << 24 | 15 << 16 | reach(p as i64 - (here as i64 + 8)).map_err(|_| "Its number’s too far away: it needs an “.ltorg” nearer.")?);
        }
        let Some(open) = at.strip_prefix('[') else {
            // A place, by name.
            let v = self.eval(at)? as u32;
            return Ok(top | 1 << 24 | 15 << 16 | reach(v.wrapping_sub(here + 8) as i32 as i64)?);
        };
        let (inner, back) = match open.strip_suffix(']') { Some(i) => (i, false), None => (open.strip_suffix("]!").ok_or("There’s a “]” missing.")?, true) };
        let inner = split(inner);
        let n = self.need(inner.first())? << 16;
        let after = a.len() > 2;
        if after && (inner.len() > 1 || back) {
            return Err("It can’t move both before and after.".into());
        }
        let off = if after { &a[2..] } else { &inner[1..] };
        let how = if after { (user as u32) << 21 } else if user { return Err("That one only moves afterwards.".into()) } else { 1 << 24 | (back as u32) << 21 };
        let Some(first) = off.first() else { return Ok(top | how | n | 1 << 23 | if half { 1 << 22 } else { 0 }) };
        let (up, r) = match first.strip_prefix('-') { Some(r) => (0, r), None => (1 << 23, first.strip_prefix('+').unwrap_or(first)) };
        if let Some(m) = self.register(r) {
            if half {
                return if off.len() == 1 { Ok(top | how | n | up | m) } else { Err("Halfwords can’t have a shift there.".into()) };
            }
            let turn = self.turn(&off[1..])?;
            return if turn & 16 != 0 { Err("The shift can’t be by a register there.".into()) } else { Ok(top | how | n | up | 1 << 25 | m | turn) };
        }
        Ok(top | how | n | reach(self.number(first)?)?)
    }

    // MARK: Thumb

    fn thumb_code(&mut self, w: &str, rest: &str) -> Result<Vec<u32>, String> {
        if let Some(r) = rest.to_lowercase().strip_prefix(".req") {
            let r = self.need(Some(&r.trim()))?;
            self.aliases.insert(w.into(), r as usize);
            return Ok(vec![]);
        }
        let w = w.strip_suffix(".n").unwrap_or(w);
        let (base, cond, more) = mnemonic(w).ok_or_else(|| format!("There’s no “{w}” instruction."))?;
        let a = split(rest);
        let here = self.at();
        let wrong = || format!("Thumb’s “{base}” can’t be used like that.");
        if cond != 14 && base != "b" {
            return Err("Only branches have conditions in Thumb.".into());
        }
        let flags = more == "s";
        let low = |r: Option<u32>| r.filter(|r| *r < 8);
        let reg = |i: usize| a.get(i).and_then(|s| self.register(s));
        let small = |v: i64, most: i64, by: i64| -> Result<u32, String> {
            if self.lenient { return Ok((v.clamp(0, most) / by) as u32) }
            if v < 0 || v > most { return Err(format!("{v} won’t go: it’s from 0 to {most}.")) }
            if v % by != 0 { return Err(format!("{v} isn’t a multiple of {by}.")) }
            Ok((v / by) as u32)
        };
        // One that sets the flags has to say so, where the source has asked to be strict about it.
        let says = |ok: bool| if self.unified && !self.patch && !ok { Err(format!("“{base}” sets the flags here: write “{base}s”.")) } else { Ok(()) };
        let sum = |op: u32, d: u32, s: u32| 0x4000 | op << 6 | s << 3 | d;
        let one = |v: u32| Ok(vec![v]);
        match base {
            "mov" | "cpy" => {
                let d = reg(0).ok_or_else(wrong)?;
                if a.len() != 2 { return Err(wrong()) }
                let Some(s) = reg(1) else {
                    says(flags)?;
                    return one(0x2000 | low(Some(d)).ok_or_else(wrong)? << 8 | small(self.number(a[1])?, 255, 1)?);
                };
                if flags {
                    return one(low(Some(s)).zip(low(Some(d))).map(|(s, d)| s << 3 | d).ok_or_else(wrong)?);
                }
                // (GNU's old way of writing it is really an addition, when they're both low.)
                one(if base == "mov" && !self.unified && !self.patch && d < 8 && s < 8 { 0x1C00 | s << 3 | d } else { 0x4600 | (d & 8) << 4 | s << 3 | d & 7 })
            }
            "add" | "sub" => {
                let minus = base == "sub";
                let d = reg(0).ok_or_else(wrong)?;
                let (n, last) = if a.len() == 3 { (reg(1).ok_or_else(wrong)?, 2) } else if a.len() == 2 { (d, 1) } else { return Err(wrong()) };
                if let Some(m) = reg(last) {
                    let three = d < 8 && n < 8 && m < 8;
                    let hi = !minus && !flags && (d == n || d == m) && (!three || (self.unified || self.patch) && a.len() == 2);
                    if hi {
                        let s = if d == n { m } else { n };
                        return one(0x4400 | (d & 8) << 4 | s << 3 | d & 7);
                    }
                    says(flags)?;
                    return if three { one(0x1800 | (minus as u32) << 9 | m << 6 | n << 3 | d) } else { Err(wrong()) };
                }
                let v = self.number(a[last])?;
                if n == 13 || n == 15 {
                    if d == 13 {
                        let (minus, v) = if v < 0 { (!minus, -v) } else { (minus, v) };
                        return one(0xB000 | (minus as u32) << 7 | small(v, 508, 4)?);
                    }
                    if minus { return Err(wrong()) }
                    return one(if n == 13 { 0xA800 } else { 0xA000 } | low(Some(d)).ok_or_else(wrong)? << 8 | small(v, 1020, 4)?);
                }
                if d > 7 || n > 7 { return Err(wrong()) }
                says(flags)?;
                let (minus, v) = if v < 0 { (!minus, -v) } else { (minus, v) };
                let m = minus as u32;
                // (With three, and small enough, it's the short one: as it's written.)
                if d != n || a.len() == 3 && v < 8 { one(0x1C00 | m << 9 | small(v, 7, 1)? << 6 | n << 3 | d) } else { one(0x3000 | m << 11 | d << 8 | small(v, 255, 1)?) }
            }
            "cmp" => {
                let n = reg(0).ok_or_else(wrong)?;
                if a.len() != 2 { return Err(wrong()) }
                match reg(1) {
                    Some(m) if n < 8 && m < 8 => one(sum(10, n, m)),
                    Some(m) => one(0x4500 | (n & 8) << 4 | m << 3 | n & 7),
                    None => one(0x2800 | low(Some(n)).ok_or_else(wrong)? << 8 | small(self.number(a[1])?, 255, 1)?),
                }
            }
            "lsl" | "lsr" | "asr" | "ror" => {
                let k = match base { "lsl" => 0, "lsr" => 1, "asr" => 2, _ => 3 };
                let d = low(reg(0)).ok_or_else(wrong)?;
                says(flags)?;
                if let Some(by) = reg(a.len() - 1) {
                    if a.len() == 3 && reg(1) != Some(d) || a.len() < 2 { return Err(wrong()) }
                    return one(sum([2, 3, 4, 7][k as usize], d, low(Some(by)).ok_or_else(wrong)?));
                }
                let s = if a.len() == 3 { low(reg(1)).ok_or_else(wrong)? } else { d };
                if k == 3 { return Err(wrong()) }
                let n = self.amount(k, self.number(a[a.len() - 1])?)?;
                one(k << 11 | n << 6 | s << 3 | d)
            }
            "neg" | "rsb" => {
                let (d, s) = low(reg(0)).zip(low(reg(1))).ok_or_else(wrong)?;
                if base == "rsb" && (a.len() != 3 || self.number(a[2])? != 0) { return Err(wrong()) }
                one(sum(9, d, s))
            }
            "mul" | "and" | "eor" | "adc" | "sbc" | "tst" | "cmn" | "orr" | "bic" | "mvn" => {
                let k = match base { "and" => 0, "eor" => 1, "adc" => 5, "sbc" => 6, "tst" => 8, "cmn" => 11, "orr" => 12, "mul" => 13, "bic" => 14, _ => 15 };
                let d = low(reg(0)).ok_or_else(wrong)?;
                if !matches!(base, "tst" | "cmn") { says(flags)? }
                let s = match a.len() {
                    2 => reg(1),
                    // (Written with three, one of them's got to be the answer.)
                    3 if reg(1) == Some(d) => reg(2),
                    3 if reg(2) == Some(d) && !matches!(base, "bic" | "sbc" | "mvn") => reg(1),
                    _ => None,
                };
                one(sum(k, d, low(s).ok_or_else(wrong)?))
            }
            "bx" => one(0x4700 | reg(0).filter(|_| a.len() == 1).ok_or_else(wrong)? << 3),
            "b" | "bl" => {
                if a.len() != 1 { return Err(wrong()) }
                let off = (self.eval(a[0])? as u32 & !1).wrapping_sub(here + 4) as i32;
                let most = if base == "bl" { 0x40_0000 } else if cond != 14 { 256 } else { 2048 };
                if !self.lenient && !(-most..most).contains(&off) {
                    return Err(format!("It’s too far to branch: {off} bytes, and it’s {most} at most."));
                }
                let h = off as u32 >> 1;
                if base == "bl" { Ok(vec![0xF000 | h >> 11 & 0x7FF, 0xF800 | h & 0x7FF]) } else if cond != 14 { one(0xD000 | cond << 8 | h & 0xFF) } else { one(0xE000 | h & 0x7FF) }
            }
            "swi" | "svc" => one(0xDF00 | small(self.number(rest)?, 255, 1)?),
            "nop" => one(0x46C0),
            "udf" => one(0xE800),
            "adr" => one(0xA000 | low(reg(0)).ok_or_else(wrong)? << 8 | small(self.eval(a.get(1).ok_or_else(wrong)?)? - ((here + 4 & !3) as i64), 1020, 4)?),
            "push" | "pop" => {
                let l = self.list(rest)?;
                let extra = if base == "push" { 1 << 14 } else { 1 << 15 };
                if l & !(255 | extra) != 0 {
                    return Err(format!("It can only be r0 to r7, and {}.", if base == "push" { "lr" } else { "pc" }));
                }
                one(if base == "push" { 0xB400 } else { 0xBC00 } | ((l & extra != 0) as u32) << 8 | l & 255)
            }
            "ldm" | "stm" => {
                let (n, l) = rest.split_once(',').ok_or_else(wrong)?;
                let n = n.trim().trim_end_matches('!');
                let l = self.list(l)?;
                let n = low(self.register(n)).ok_or_else(wrong)?;
                if l > 255 || !matches!(more, "" | "ia" | "fd" | "ea") { return Err(wrong()) }
                one(0xC000 | ((base == "ldm") as u32) << 11 | n << 8 | l)
            }
            "ldr" | "str" => self.thumb_memory(base == "ldr", more, &a, here).map(|v| vec![v]),
            _ => Err(format!("Thumb hasn’t got “{base}”.")),
        }
    }

    fn thumb_memory(&mut self, load: bool, more: &str, a: &[&str], here: u32) -> Result<u32, String> {
        let wrong = || "Thumb can’t do that one.".to_string();
        let low = |s: Option<&&str>| -> Result<u32, String> { self.need(s).and_then(|r| if r < 8 { Ok(r) } else { Err("It can only be r0 to r7.".into()) }) };
        let d = low(a.first())?;
        let at = *a.get(1).ok_or("Where from?")?;
        if a.len() > 2 { return Err(wrong()) }
        let near = |p: &Self, v: u32| -> Result<u32, String> {
            let off = v.wrapping_sub(here + 4 & !3);
            if !p.lenient && (off > 1020 || off & 3 != 0) { return Err("It’s too far away: it’s 1020 bytes at most, and only ahead. An “.ltorg” nearer might do.".into()) }
            Ok(0x4800 | d << 8 | off >> 2 & 255)
        };
        if let Some(v) = at.strip_prefix('=') {
            if !load || !more.is_empty() { return Err("Only a plain “ldr” can do that.".into()) }
            let (v, known) = self.word(v)?;
            let p = self.from_pool(v, known);
            return near(self, p);
        }
        let Some(inner) = at.strip_prefix('[') else {
            if !load || !more.is_empty() { return Err(wrong()) }
            return near(self, self.eval(at)? as u32);
        };
        let inner = split(inner.strip_suffix(']').ok_or("There’s a “]” missing, or it can’t move.")?);
        let n = self.need(inner.first())?;
        if inner.len() > 2 { return Err(wrong()) }
        if let Some(m) = inner.get(1).and_then(|s| self.register(s)) {
            let k = match (load, more) { (false, "") => 0, (false, "h") => 1, (false, "b") => 2, (true, "sb") => 3, (true, "") => 4, (true, "h") => 5, (true, "b") => 6, (true, "sh") => 7, _ => return Err(wrong()) };
            if m > 7 || n > 7 { return Err(wrong()) }
            return Ok(0x5000 | k << 9 | m << 6 | n << 3 | d);
        }
        let v = inner.get(1).map_or(Ok(0), |s| self.number(s))?;
        let l = load as u32;
        let (by, most) = match more { "" if n == 13 || n == 15 => (4, 1020), "" => (4, 124), "h" => (2, 62), "b" => (1, 31), _ => return Err(wrong()) };
        if !self.lenient && (!(0..=most).contains(&v) || v % by != 0) {
            return Err(format!("{v} won’t go there: it’s a multiple of {by}, from 0 to {most}."));
        }
        let i = (v / by) as u32;
        match (n, more) {
            (13, "") => Ok(0x9000 | l << 11 | d << 8 | i & 255),
            (15, "") if load => Ok(0x4800 | d << 8 | i & 255),
            (0..=7, _) => Ok(match more { "" => 0x6000, "b" => 0x7000, _ => 0x8000 } | l << 11 | (i & 31) << 6 | n << 3 | d),
            _ => Err(wrong()),
        }
    }
}

enum OneError {
    Here(String),
    At(usize, u32, String),
}
impl From<String> for OneError {
    fn from(e: String) -> Self {
        OneError::Here(e)
    }
}
impl OneError {
    fn unwrap_or_else(self, f: impl Fn(String) -> (usize, u32, String)) -> (usize, u32, String) {
        match self { OneError::Here(e) => f(e), OneError::At(a, b, c) => (a, b, c) }
    }
}

/// Puts a macro's values in: `\name`, `\()` for nothing, and `\@` for a number that's different each time.
fn fill(t: &str, values: &[(String, String)], call: u32) -> String {
    let mut out = String::new();
    let mut rest = t;
    while let Some(i) = rest.find('\\') {
        out += &rest[..i];
        rest = &rest[i + 1..];
        if let Some(r) = rest.strip_prefix("()") {
            rest = r;
        } else if let Some(r) = rest.strip_prefix('@') {
            out += &call.to_string();
            rest = r;
        } else {
            let n = rest.find(|c: char| !c.is_ascii_alphanumeric() && c != '_').unwrap_or(rest.len());
            match values.iter().find(|v| v.0 == rest[..n]) {
                Some(v) => {
                    out += &v.1;
                    rest = &rest[n..];
                }
                None => out.push('\\'),
            }
        }
    }
    out + rest
}

/// A statement of source, and where it's from.
#[derive(Clone)]
struct Source {
    file: usize,
    line: u32,
    text: String,
    /// What `.incbin` had it bring in.
    data: Option<std::sync::Arc<Vec<u8>>>,
}
impl Source {
    fn all(text: &str, file: usize) -> Vec<Source> {
        let mut open = false;
        text.lines().enumerate().flat_map(|(i, l)| statements(l, &mut open).into_iter().map(move |text| Source { file, line: i as u32 + 1, text, data: None })).collect()
    }
}

/// Reads a file's lines, and those of whatever it includes.
fn gather(p: &Path, files: &mut Vec<String>, out: &mut Vec<Source>, depth: u32) -> Result<(), String> {
    let name = |p: &Path| p.file_name().unwrap_or_default().to_string_lossy().into_owned();
    if depth > 8 {
        return Err(format!("“{}” includes itself.", name(p)));
    }
    let b = std::fs::read(p).map_err(|e| format!("“{}” can’t be read: {e}.", name(p)))?;
    let file = files.len();
    files.push(p.to_string_lossy().into());
    for mut s in Source::all(&String::from_utf8_lossy(&b), file) {
        let t = s.text.trim().to_string();
        let (word, rest) = t.split_once(char::is_whitespace).unwrap_or((&t, ""));
        match word.to_lowercase().as_str() {
            ".include" => {
                gather(&p.parent().unwrap_or(Path::new("")).join(rest.trim().trim_matches('"')), files, out, depth + 1)?;
                continue;
            }
            ".incbin" => {
                let a = split(rest);
                let other = p.parent().unwrap_or(Path::new("")).join(a.first().unwrap_or(&"").trim_matches('"'));
                let d = std::fs::read(&other).map_err(|e| format!("“{}” can’t be read: {e}.", name(&other)))?;
                // (It can be only part of it: how much to leave off the start, and how much to have.)
                let n = |i: usize, or: usize| a.get(i).and_then(|v| expr::number(v)).map_or(or, |v| v as usize);
                let from = n(1, 0).min(d.len());
                s.data = Some(d[from..from + n(2, d.len()).min(d.len() - from)].to_vec().into());
            }
            _ => {}
        }
        out.push(s);
    }
    Ok(())
}

/// Assembles a whole program.
pub fn assemble_file(p: &Path, outside: &dyn Scope) -> Result<Program, String> {
    let (mut files, mut lines) = (vec![], vec![]);
    gather(p, &mut files, &mut lines, 0)?;
    passes(&lines, files, 0x0800_0000, false, false, outside)
}

/// Assembles some source, from an address. `patch` says it's a few instructions and not a program.
pub fn assemble(source: &str, file: &str, at: u32, thumb: bool, patch: bool, outside: &dyn Scope) -> Result<Program, String> {
    passes(&Source::all(source, 0), vec![file.into()], at, thumb, patch, outside)
}

fn passes(source: &[Source], files: Vec<String>, at: u32, thumb: bool, patch: bool, outside: &dyn Scope) -> Result<Program, String> {
    let mut labels = HashMap::new();
    let mut pooled = HashMap::new();
    let mut bases = SECTIONS.map(|s| Place { run: s.1, kept: s.1 });
    bases[0] = Place { run: at, kept: at };
    // (Things can't be told to be too far from each other until it's known where it all starts.)
    let mut lenient = true;
    for n in 0..20 {
        let mut p = Pass {
            labels, order: vec![], outside, patch, lenient, bases, used: [0; COUNT], section: 0, back: vec![], thumb, unified: false, function: false, numbered: HashMap::new(), macros: HashMap::new(), calls: 0, aliases: HashMap::new(),
            pool: Default::default(), pools: [0; COUNT], pooled, pooled_now: HashMap::new(), rows: vec![], out: vec![], multiboot: false, last: Sort::Data, index: None, file: 0, line: 0, text: String::new(), depth: 0,
        };
        let before = p.labels.clone();
        let place = |e: (usize, u32, String)| match (source.len(), e.0) {
            (1, _) => e.2,
            (_, 0) => format!("Line {}: {}", e.1, e.2),
            (_, f) => format!("{}, line {}: {}", files[f].rsplit('/').next().unwrap(), e.1, e.2),
        };
        p.run(source).map_err(place)?;
        let rows = p.characters()?;
        p.emit(rows, Sort::Data)?;
        for s in 0..COUNT {
            p.section = s;
            p.flush()?;
        }
        // Now it's known how long everything is, where it all goes.
        let mut next = bases;
        let start = if p.multiboot { 0x0200_0000 } else { at };
        let up = |v: u32| v + 3 & !3;
        let mut kept = start;
        for s in 0..COUNT {
            let run = match s {
                0 => start,
                1 => kept,
                2 => 0x0300_0000,
                3 | 4 => up(next[s - 1].run + p.used[s - 1]),
                5 => if p.multiboot { kept } else { 0x0200_0000 },
                _ => up(next[5].run + p.used[5]),
            };
            next[s] = Place { run, kept };
            if !EMPTY[s] {
                kept = up(kept + p.used[s]);
            }
        }
        lenient = next[0] != bases[0];
        let known = p.order.len();
        if !patch {
            for (s, (name, _)) in SECTIONS.iter().enumerate() {
                let b = p.bases[s];
                for (what, v) in [("start", b.run), ("end", b.run + p.used[s]), ("lma", b.kept)] {
                    p.labels.insert(format!("__{name}_{what}"), Label { value: v, place: true, thumb: false });
                }
            }
        }
        let settled = n > 0 && p.labels == before && next == bases && p.pooled_now == p.pooled;
        if settled {
            let labels = p.order[..known].iter().filter(|o| !o.contains('@') && !o.starts_with(".L")).map(|o| { let l = p.labels[o]; (o.clone(), l.value, l.place) }).collect();
            return Ok(Program { lines: p.out, labels, files, multiboot: p.multiboot });
        }
        (labels, pooled, bases) = (p.labels, p.pooled_now, next);
    }
    Err("It never settles: something’s size depends on where it is, and where it is on its size.".into())
}

impl Program {
    pub fn label(&self, n: &str) -> Option<u32> {
        self.labels.iter().find(|l| l.0 == n).map(|l| l.1)
    }
    /// Everything it is, as it's kept.
    pub fn bytes(&self) -> Result<Vec<u8>, String> {
        let from = if self.multiboot { 0x0200_0000 } else { 0x0800_0000 };
        let most = if self.multiboot { 256 << 10 } else { 32 << 20 };
        let mut b = vec![];
        for l in &self.lines {
            let at = l.kept.wrapping_sub(from) as usize;
            let end = at.saturating_add(l.bytes.len());
            if end > most {
                return Err(format!("Line {}: there isn’t room for it, at 0x{:08X}.", l.line, l.kept));
            }
            if b.len() < end {
                b.resize(end, 0);
            }
            b[at..end].copy_from_slice(&l.bytes);
        }
        if b.is_empty() { Err("There’s nothing in it.".into()) } else { Ok(b) }
    }
    /// Makes a cartridge of it, or a program for the console's memory.
    pub fn cart(&self) -> Result<crate::cart::Cart, String> {
        let b = self.bytes()?;
        if self.multiboot { crate::cart::Cart::parts(vec![(0x0200_0000, b)], 0x0200_00C0) } else { crate::cart::Cart::rom(b) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::expr::Nothing;

    /// Takes an instruction apart and puts it back, and says what came of it.
    fn round(at: u32, thumb: bool, b: [u8; 4]) -> bool {
        let i = disasm::disassemble(at, thumb, &|a| b[(a.wrapping_sub(at) & 3) as usize], &|_| None);
        let r = assemble(&i.text, "", at, thumb, true, &Nothing).unwrap_or_else(|e| panic!("{b:02X?} {}: {e}", i.text));
        let back: Vec<u8> = r.lines.iter().flat_map(|l| l.bytes.clone()).collect();
        assert_eq!(back, i.bytes, "{}", i.text);
        !i.text.starts_with('.')
    }

    #[test]
    fn everything_there_and_back() {
        // Every Thumb instruction, taken apart and put together again.
        let known = (0..0x1_0000u32).filter(|op| round(0x0800_1000, true, [*op as u8, (op >> 8) as u8, 0x34, 0xF9])).count();
        assert!(known > 58_000, "{known}");
        // And enough of ARM's to have all of them, with all sorts in them.
        let mut x = 0x1234_5678u32;
        let mut known = 0;
        for top in 0..0x1000u32 {
            for low in 0..16 {
                for _ in 0..3 {
                    x ^= x << 13;
                    x ^= x >> 17;
                    x ^= x << 5;
                    known += round(0x0800_1000, false, (top << 20 | x & 0xF_FF0F | low << 4).to_le_bytes()) as u32;
                    // (Many have to have nothing in some of the places.)
                    known += round(0x0800_1000, false, (top << 20 | x & 0xF_000F | low << 4).to_le_bytes()) as u32;
                }
            }
        }
        for op in [0xE12F_FF1Eu32, 0xE10F_0000, 0xE14F_3000, 0xE129_F000, 0xE321_F0DF, 0xE169_F003, 0xE330_F000, 0xE1A0_0060, 0xE8FD_8000, 0xE92D_500F, 0xE25E_F004, 0xE1B0_F00E] {
            assert!(round(0, false, op.to_le_bytes()), "{op:08X}");
        }
        assert!(known > 240_000, "{known}");
    }

    fn bytes(p: &Program) -> Vec<u32> {
        p.bytes().unwrap().chunks(4).map(|c| c.iter().rev().fold(0, |v, b| v << 8 | *b as u32)).collect()
    }

    #[test]
    fn a_program() {
        let s = r#"
        .equ    Count, 3
        .macro  give reg, value=7
        mov     \reg, #\value
        .endm
_start: mov     r0, #Count          @ a comment
1:      subs    r0, r0, #1; bne 1b  // and another
        ldr     r1, =0x12345678     /* and
        one over lines */
        ldr     r2, =__iwram_lma
        give    r3
        give    r4, 0xFF00
        .rept   2
        add     r0, r0, r1, lsl #2
        .endr
        .if     Count == 3
        ldr     r5, =thumb
        .else
        frob
        .endif
        and     r0, r0, #0xFFFFFF00
        beq     2f
        bx      r5
2:      .word   thumb, 1b
        .thumb
        .thumb_func
thumb:  mov     r0, #1
        ldr     r1, =0x12345678
        push    {r4, lr}
        bl      thumb
        pop     {r4, pc}
        .section .iwram, "ax"
fast:   .byte   1, 'A', "Hi"
        .bss
thing:  .space  12
"#;
        let p = assemble(s, "t.s", 0x0800_0000, false, false, &Nothing).unwrap();
        let w = bytes(&p);
        assert_eq!(w[..5], [0xE3A0_0003, 0xE250_0001, 0x1AFF_FFFD, 0xE59F_1034, 0xE59F_2034]);
        assert_eq!(w[5..13], [0xE3A0_3007, 0xE3A0_4CFF, 0xE080_0101, 0xE080_0101, 0xE59F_5024, 0xE3C0_00FF, 0x0A00_0000, 0xE12F_FF15]);
        assert_eq!(w[13..16], [0x0800_003D, 0x0800_0004, 0x4902_2001]);
        assert_eq!(p.label("thing"), Some(0x0300_0004));
        assert_eq!(p.label("fast"), Some(0x0300_0000));
        assert_eq!(p.bytes().unwrap().last_chunk::<4>(), Some(b"\x01AHi"));
        for (bad, thumb) in [("ldr", false), ("frob r0", false), ("mov r0, #0x101", false), ("b 0xB000000", false), ("ldr r0, [r1", false), ("ldr r0, nowhere", false), ("mov r0, #256", true), ("add r9, r1, r2", true), ("ldr r9, [r0]", true)] {
            assert!(assemble(bad, "", 0x0800_0000, thumb, true, &Nothing).is_err(), "{bad}");
        }
    }
}
