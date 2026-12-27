//! Runs a ROM for so many frames, pressing buttons at given ones, and writes its last picture: shot ROM OUT.png FRAMES [FRAME:button+button ...]
use gba_core::{cart::Cart, console::{buttons, Console, Setup}, png};
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let p = std::path::Path::new(&a[1]);
    let c = if a[1].ends_with(".s") { gba_core::asm::assemble_file(p, &gba_core::expr::Nothing).and_then(|p| p.cart()) } else { Cart::open(p) }.unwrap_or_else(|e| panic!("{e}"));
    let mut m = Console::new(c.into(), Setup::default());
    let end: u64 = a[3].parse().unwrap();
    let keys: Vec<(u64, u16)> = a[4..].iter().map(|k| { let (f, b) = k.split_once(':').unwrap(); (f.parse().unwrap(), if b.is_empty() { 0 } else { buttons(&b.split('+').collect::<Vec<_>>()).unwrap() }) }).collect();
    while m.board.frame_number < end {
        let now = m.board.frame_number;
        for k in keys.iter().filter(|k| k.0 == now) { m.board.press(k.1) }
        m.run(u64::MAX);
        m.board.apu.output.clear();
    }
    for l in &m.board.messages { println!("{l}") }
    println!("pc {:08X} cpsr {:08X} halted {:?} crashed {} r {:X?}", m.cpu.at(), m.cpu.cpsr, m.board.halted, m.crashed, &m.cpu.r[..15]);
    std::fs::write(&a[2], png::encode(&m.board.frame.pixels, 240, 2, 2)).unwrap();
}
