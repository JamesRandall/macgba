//! mGBA's test suite, if it's there: it's in the file that MACGBA_SUITE names.
//! It says what it finds on the registers mGBA has for that, and we have too.

use gba_core::{board::BUTTONS, cart::Cart, console::{Console, Setup}};
use std::sync::{atomic::{AtomicUsize, Ordering}, Mutex};

/// What each part's got to have passed at least, of how many: so it can't get worse unnoticed. (Video's are pictures to look at.)
const PARTS: [(&str, usize, usize); 14] = [
    ("Memory", 1552, 1552), ("I/O read", 130, 130), ("Timing", 2020, 2020), ("Timer count-up", 936, 936), ("Timer IRQ", 90, 90), ("Shifter", 140, 140), ("Carry", 93, 93), ("Multiply long", 72, 72), ("BIOS math", 615, 615), ("DMA", 1244, 1244), ("SIO register R/W", 90, 90), ("SIO timing", 8, 8), ("Misc. edge case", 6, 12), ("Video", 0, 0),
];

fn run(cart: &std::sync::Arc<Cart>, part: usize) -> Vec<String> {
    let mut m = Console::new(cart.clone(), Setup::default());
    let key = |n: &str| 1 << BUTTONS.iter().position(|b| *b == n).unwrap();
    let frames = |m: &mut Console, n: u64, b: u16| {
        m.board.press(b);
        for _ in 0..n {
            m.run(u64::MAX);
            m.board.apu.output.clear();
        }
    };
    frames(&mut m, 100, 0);
    for _ in 0..part {
        frames(&mut m, 4, key("down"));
        frames(&mut m, 4, 0);
    }
    frames(&mut m, 4, key("a"));
    for _ in 0..600 {
        frames(&mut m, 20, 0);
        if m.board.messages.iter().any(|l| l.starts_with("END")) {
            break;
        }
    }
    std::mem::take(&mut m.board.messages)
}

#[test]
fn mgba_suite() {
    let Ok(p) = std::env::var("MACGBA_SUITE") else { return eprintln!("MACGBA_SUITE isn’t set: nothing to run.") };
    let cart = std::sync::Arc::new(Cart::open(p.as_ref()).unwrap());
    let only: Option<usize> = std::env::var("PART").ok().and_then(|p| p.parse().ok());
    let next = AtomicUsize::new(0);
    let all = Mutex::new(vec![]);
    std::thread::scope(|s| {
        for _ in 0..4 {
            s.spawn(|| loop {
                let n = next.fetch_add(1, Ordering::Relaxed);
                if n >= PARTS.len() { break }
                if only.is_none_or(|o| o == n) {
                    let r = run(&cart, n);
                    all.lock().unwrap().push((n, r));
                }
            });
        }
    });
    let mut all = all.into_inner().unwrap();
    all.sort();
    let (mut worse, mut sum) = (vec![], (0, 0));
    for (n, lines) in &all {
        let (name, least, of) = PARTS[*n];
        let end = lines.iter().find_map(|l| l.strip_prefix("END: ")).unwrap_or("0/0");
        let (got, total) = end.split_once('/').map(|(a, b)| (a.parse::<usize>().unwrap(), b.parse::<usize>().unwrap())).unwrap();
        println!("{name}: {got} of {total}");
        if std::env::var("SAY").is_ok() {
            lines.iter().filter(|l| !l.contains("PASS")).for_each(|l| println!("    {l}"));
        }
        sum = (sum.0 + got, sum.1 + total);
        if got < least || total != of { worse.push(name) }
    }
    println!("All: {} of {}", sum.0, sum.1);
    assert!(worse.is_empty() || only.is_some(), "worse than it was: {worse:?}");
}
