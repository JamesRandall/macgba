//! The clock some cartridges have (a Seiko S-3511A), and the four pins of the
//! cartridge that programs talk to it through. It keeps the machine's time:
//! so many seconds past whatever time it was told it was.

use crate::sync_fields;

#[derive(Clone, Default)]
pub struct Rtc {
    pub present: bool,
    /// What time it was when the machine was switched on, in seconds since 1970, where the user is.
    pub base: i64,
    pins: u8,
    out: u8,
    readable: bool,
    status: u8,
    /// Bits in, how many, and which command's being done.
    shift: u8,
    count: u8,
    command: u8,
    data: [u8; 7],
    at: u8,
}
sync_fields!(Rtc { present, base, pins, out, readable, status, shift, count, command, data, at });

fn bcd(v: u32) -> u8 {
    (v / 10 << 4 | v % 10) as u8
}
fn plain(v: u8) -> i64 {
    (v >> 4) as i64 * 10 + (v & 15) as i64
}
/// Days since 1970 as a year, a month and a day; and back.
fn date(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let d = z.rem_euclid(146_097);
    let y = (d - d / 1460 + d / 36_524 - d / 146_096) / 365;
    let n = d - (365 * y + y / 4 - y / 100);
    let m = (5 * n + 2) / 153;
    let month = if m < 10 { m + 3 } else { m - 9 };
    (y + era * 400 + (month <= 2) as i64, month as u32, (n - (153 * m + 2) / 5 + 1) as u32)
}
fn days(y: i64, m: i64, d: i64) -> i64 {
    let y = y - (m <= 2) as i64;
    let n = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let e = y.rem_euclid(400);
    y.div_euclid(400) * 146_097 + e * 365 + e / 4 - e / 100 + n - 719_468
}

impl Rtc {
    pub fn new(present: bool, base: i64) -> Rtc {
        Rtc { present, base, status: 0x40, ..Rtc::default() }
    }
    fn time(&self, now: i64) -> [u8; 7] {
        let t = self.base + now;
        let (day, s) = (t.div_euclid(86_400), t.rem_euclid(86_400) as u32);
        let (y, m, d) = date(day);
        let hour = s / 3600;
        // (On a twelve-hour clock, the top bit's the afternoon.)
        let h = if self.status & 0x40 != 0 { bcd(hour) } else { bcd(hour % 12) } | if hour >= 12 { 0x80 } else { 0 };
        [bcd(y.rem_euclid(100) as u32), bcd(m), bcd(d), (day + 4).rem_euclid(7) as u8, h, bcd(s / 60 % 60), bcd(s % 60)]
    }
    fn set(&mut self, now: i64, from: usize) {
        let mut v = self.time(now);
        v[from..].copy_from_slice(&self.data[..7 - from]);
        let hour = plain(v[4] & 0x3F) % 24;
        let hour = if self.status & 0x40 == 0 && v[4] & 0x80 != 0 { hour % 12 + 12 } else { hour };
        self.base = days(2000 + plain(v[0]), plain(v[1]).clamp(1, 12), plain(v[2]).max(1)) * 86_400 + hour * 3600 + plain(v[5]) * 60 + plain(v[6]) - now;
    }

    /// The pins, their directions, and whether they can be read: at $080000C4, C6 and C8.
    pub fn read(&self, a: u32) -> Option<u16> {
        if !self.present || !self.readable {
            return None;
        }
        match a & 0xFE { 0xC4 => Some(self.pins as u16), 0xC6 => Some(self.out as u16), 0xC8 => Some(1), _ => None }
    }
    pub fn write(&mut self, a: u32, v: u16, now: i64) {
        if !self.present {
            return;
        }
        match a & 0xFE {
            0xC4 => {
                let was = self.pins;
                self.pins = self.pins & !self.out & 15 | v as u8 & self.out;
                self.moved(was, now);
            }
            0xC6 => self.out = v as u8 & 15,
            0xC8 => self.readable = v & 1 != 0,
            _ => {}
        }
    }

    /// Clock, data and select are the first three pins. Bits go in as the clock rises, and come out as it falls.
    fn moved(&mut self, was: u8, now: i64) {
        let (clock, data, on) = (self.pins & 1 != 0, self.pins >> 1 & 1, self.pins & 4 != 0);
        if !on || was & 4 == 0 {
            (self.shift, self.count, self.command, self.at) = (0, 0, 0, 0);
            return;
        }
        let reading = self.command & 0x81 == 0x81;
        if reading && !clock && was & 1 != 0 {
            let b = self.data.get(self.at as usize).map_or(0, |b| b >> self.count & 1);
            self.pins = self.pins & !2 | b << 1;
            self.count += 1;
            if self.count == 8 {
                (self.count, self.at) = (0, self.at.saturating_add(1));
            }
        }
        if reading || !clock || was & 1 != 0 {
            return;
        }
        self.shift = self.shift >> 1 | data << 7;
        self.count += 1;
        if self.count < 8 {
            return;
        }
        (self.count, self.shift, self.at) = (0, 0, { self.take(self.shift, now) });
    }
    /// A whole byte: a command, or something for one.
    fn take(&mut self, b: u8, now: i64) -> u8 {
        if self.command == 0 {
            // 0110, which command, and whether it's to read: some send it the other way round.
            let c = if b & 15 == 6 { b.reverse_bits() } else { b };
            if c >> 4 != 6 {
                return 0;
            }
            // (Kept with the top bit set, so it isn't nothing.)
            self.command = 0x80 | c & 15;
            match c >> 1 & 7 {
                0 => { self.status = 0; self.base = days(2000, 1, 1) * 86_400 - now }
                1 if c & 1 != 0 => self.data[0] = self.status,
                2 if c & 1 != 0 => self.data = self.time(now),
                3 if c & 1 != 0 => { let t = self.time(now); self.data[..3].copy_from_slice(&t[4..]) }
                _ => {}
            }
            return 0;
        }
        let i = self.at as usize;
        if i < 7 {
            self.data[i] = b;
        }
        match (self.command >> 1 & 7, i) {
            (1, 0) => self.status = b & 0x6A,
            (2, 6) => self.set(now, 0),
            (3, 2) => self.set(now, 4),
            _ => {}
        }
        self.at.saturating_add(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates() {
        for (n, y, m, d) in [(0, 1970, 1, 1), (11_016, 2000, 2, 29), (11_017, 2000, 3, 1), (20_814, 2026, 12, 27)] {
            assert_eq!((date(n), days(y, m as i64, d as i64)), ((y, m, d), n));
        }
        let mut r = Rtc::new(true, 11_016 * 86_400 + 13 * 3600 + 5 * 60 + 9);
        assert_eq!(r.time(0), [0, 2, 0x29, 2, 0x93, 5, 9]);
        r.data = [0x21, 0x12, 0x31, 5, 0x23, 0x59, 0x58];
        r.set(100, 0);
        assert_eq!(r.time(102), [0x22, 1, 1, 6, 0x00, 0, 0]);
    }
}
