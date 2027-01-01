//! USB boot reports, independent of the current input source.
#[derive(Clone, Copy)]
pub enum Whose {
    Mac,
    Windows,
}
#[derive(Debug, PartialEq)]
pub enum Say {
    Keys([u8; 8]),
    Media(u16),
}

pub const MODS: [u16; 8] = [59, 56, 58, 55, 62, 60, 61, 54];
const FLAGS: [u64; 4] = [1 << 18, 1 << 17, 1 << 19, 1 << 20];
pub fn flags(bits: u8) -> u64 {
    MODS.iter().enumerate().filter(|(i, _)| bits & (1 << i) != 0).fold(0, |n, (i, _)| n | FLAGS[i % 4])
}
// Physical positions, starting at HID usage 4 (A). 255 has no Mac equivalent.
const CODES: &[u8] = &[
    0, 11, 8, 2, 14, 3, 5, 4, 34, 38, 40, 37, 46, 45, 31, 35, 12, 15, 1, 17, 32, 9, 13, 7, 16, 6, 18, 19, 20, 21, 23,
    22, 26, 28, 25, 29, 36, 53, 51, 48, 49, 27, 24, 33, 30, 42, 255, 41, 39, 50, 43, 47, 44, 57, 122, 120, 99, 118, 96,
    97, 98, 100, 101, 109, 103, 111, 105, 107, 113, 114, 115, 116, 117, 119, 121, 124, 123, 125, 126, 71, 75, 67, 78,
    69, 76, 83, 84, 85, 86, 87, 88, 89, 91, 92, 82, 65, 10, 110, 255, 81, 255, 255, 255, 106, 64, 79, 80, 90,
];
pub fn code(usage: u8) -> Option<u16> {
    if usage == 50 {
        return Some(42);
    }
    CODES.get(usize::from(usage.checked_sub(4)?)).copied().filter(|&c| c != 255).map(u16::from)
}
pub const MEDIA: [(u16, isize); 6] = [(0xe9, 0), (0xea, 1), (0xe2, 7), (0xcd, 16), (0xb5, 17), (0xb6, 18)];

#[derive(Default)]
pub struct Keyboard {
    report: [u8; 8],
    caps: bool,
}
impl Keyboard {
    pub fn key(&mut self, key: u16, down: bool, f: u64, whose: Whose) -> Option<Say> {
        if let Some(i) = MODS.iter().position(|&k| k == key) {
            let bit = 1 << i;
            if f & FLAGS[i % 4] == 0 {
                self.report[0] &= !(0x11 << (i % 4));
            } else {
                self.report[0] ^= bit;
            }
        } else {
            let hid = if key == 102 || key == 104 {
                0x90
            } else {
                CODES.iter().position(|&c| c != 255 && u16::from(c) == key)? as u8 + 4
            };
            let held = &mut self.report[2..];
            if down {
                if held.contains(&hid) {
                    return None;
                }
                *held.iter_mut().find(|v| **v == 0)? = hid;
            } else if let Some(slot) = held.iter_mut().find(|v| **v == hid) {
                *slot = 0;
            }
        }
        let mut report = self.report;
        if matches!(whose, Whose::Windows) {
            let m = report[0];
            report[0] = (m & 0x66) | ((m & 0x88) >> 3) | ((m & 0x11) << 3);
        }
        Some(Say::Keys(report))
    }
    pub fn caps(&mut self, f: u64) -> bool {
        let next = f & (1 << 16) != 0;
        std::mem::replace(&mut self.caps, next) != next
    }
}

#[derive(Debug, PartialEq)]
pub enum Action {
    Key(u16, bool, u64),
    Source,
    Media(isize, bool),
    Button(u8, bool, i64),
}
#[derive(Default)]
pub struct Held {
    keys: [u8; 8],
    media: u16,
    pub buttons: u8,
    clicks: [i64; 3],
    last: Option<(u8, u128, f64, f64)>,
}
impl Held {
    pub fn flags(&self) -> u64 {
        flags(self.keys[0])
    }
    pub fn keys(&mut self, now: [u8; 8]) -> Vec<Action> {
        let mut out = vec![];
        let old = self.keys;
        for down in [false, true] {
            if down {
                for (i, &k) in MODS.iter().enumerate() {
                    if (old[0] ^ now[0]) & (1 << i) != 0 {
                        out.push(Action::Key(k, now[0] & (1 << i) != 0, flags(now[0])))
                    }
                }
            }
            let (a, b) = if down { (now, old) } else { (old, now) };
            for (i, &u) in a.iter().enumerate().skip(2) {
                if b[2..].contains(&u) || a[2..i].contains(&u) {
                    continue;
                }
                if u == 0x90 && down {
                    out.push(Action::Source)
                } else if let Some(k) = code(u) {
                    out.push(Action::Key(k, down, flags(a[0])))
                }
            }
        }
        self.keys = now;
        out
    }
    pub fn media(&mut self, m: u16) -> Vec<Action> {
        if self.media == m {
            return vec![];
        }
        [(std::mem::replace(&mut self.media, m), false), (m, true)]
            .into_iter()
            .filter_map(|(u, d)| MEDIA.iter().find(|p| p.0 == u).map(|p| Action::Media(p.1, d)))
            .collect()
    }
    pub fn buttons(&mut self, b: u8, x: f64, y: f64, ms: u128, interval: u128) -> Vec<Action> {
        let mut out = vec![];
        for i in 0..3u8 {
            if (self.buttons ^ b) & (1 << i) == 0 {
                continue;
            }
            let down = b & (1 << i) != 0;
            let count = &mut self.clicks[i as usize];
            if down {
                let again = self.last.is_some_and(|(j, t, a, c)| {
                    i == j && ms.saturating_sub(t) <= interval && (a - x).hypot(c - y) <= 4.
                });
                *count = if again { *count + 1 } else { 1 };
                self.last = Some((i, ms, x, y));
            }
            out.push(Action::Button(i, down, *count));
        }
        self.buttons = b & 7;
        out
    }
    pub fn release(&mut self) -> Vec<Action> {
        let mut v = self.buttons(0, 0., 0., 0, 0);
        v.extend(self.keys([0; 8]));
        v.extend(self.media(0));
        v
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn positions() {
        for (u, k) in [(4, 0), (29, 6), (40, 36), (55, 47), (57, 57), (79, 124), (99, 65)] {
            assert_eq!(code(u), Some(k))
        }
        let mut kb = Keyboard::default();
        assert_eq!(kb.key(55, true, 1 << 20, Whose::Windows), Some(Say::Keys([1, 0, 0, 0, 0, 0, 0, 0])));
        assert_eq!(kb.key(8, true, 1 << 20, Whose::Mac), Some(Say::Keys([8, 0, 6, 0, 0, 0, 0, 0])));
    }
    #[test]
    fn no_stuck_input() {
        let mut held = Held::default();
        assert_eq!(
            held.keys([8, 0, 4, 4, 0x90, 0, 0, 0]),
            [Action::Key(55, true, 1 << 20), Action::Key(0, true, 1 << 20), Action::Source]
        );
        held.media(0xcd);
        held.buttons(1, 0., 0., 10, 500);
        held.buttons(0, 0., 0., 20, 500);
        assert_eq!(held.buttons(1, 0., 0., 100, 500), [Action::Button(0, true, 2)]);
        assert_eq!(
            held.release(),
            [
                Action::Button(0, false, 2),
                Action::Key(0, false, 1 << 20),
                Action::Key(55, false, 0),
                Action::Media(16, false)
            ]
        );
        assert!(held.release().is_empty());
    }
}
