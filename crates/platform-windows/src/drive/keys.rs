//! Keys of this keyboard as those of a keyboard somewhere else. For what comes from Apple, Control becomes Command, so that
//! what the hands know, such as copying, does the same there; the Windows key takes the place of Control.

use std::collections::HashMap;
use std::sync::OnceLock;

/// Whose keys they are to be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Whose {
    Phone,
    Tablet,
    Mac,
    Windows,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    /// One bit of the first byte.
    With(u8),
    Plain(u8),
    Media(u16),
    /// Changes the language: Control and Space on the phone.
    Language,
}
pub const CONTROL: u8 = 0x01;
const SPACE: u8 = 0x2C;

/// By where the key is, not by what is printed on it: the phone has its own layout.
pub fn at(scan: u32, extended: bool, vk: u16, caps_is_language: bool, whose: Whose) -> Option<Key> {
    use Key::*;
    let apple = whose != Whose::Windows;
    // A computer has a key for the language.
    let language = if matches!(whose, Whose::Phone | Whose::Tablet) { Language } else { Plain(0x90) };
    match vk {
        // Hangul, wherever the keyboard has it.
        0x15 => return Some(language),
        0x19 => return Some(Plain(0x91)),
        0x14 => return Some(if caps_is_language { language } else { Plain(0x39) }),
        _ => {}
    }
    if extended {
        return Some(match scan {
            0x1C => Plain(0x58),
            0x1D => With(if apple { 0x80 } else { 0x10 }),
            0x35 => Plain(0x54),
            0x38 => With(0x40),
            // Home is the way to the home screen.
            0x47 if whose == Whose::Phone => Media(0x0223),
            0x47 => Plain(0x4A),
            0x48 => Plain(0x52),
            0x49 => Plain(0x4B),
            0x4B => Plain(0x50),
            0x4D => Plain(0x4F),
            0x4F => Plain(0x4D),
            0x50 => Plain(0x51),
            0x51 => Plain(0x4E),
            0x52 => Plain(0x49),
            0x53 => Plain(0x4C),
            0x5B | 0x5C if apple => With(CONTROL),
            0x5B => With(0x08),
            0x5C => With(0x80),
            0x5D => Plain(0x65),
            0x10 => Media(0xB6),
            0x19 => Media(0xB5),
            0x20 => Media(0xE2),
            0x22 => Media(0xCD),
            0x2E => Media(0xEA),
            0x30 => Media(0xE9),
            _ => return None,
        });
    }
    #[rustfmt::skip]
    const ROWS: [u8; 0x59] = [
        0, 0x29, 0x1E, 0x1F, 0x20, 0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27, 0x2D, 0x2E, 0x2A, 0x2B,
        0x14, 0x1A, 0x08, 0x15, 0x17, 0x1C, 0x18, 0x0C, 0x12, 0x13, 0x2F, 0x30, 0x28, 0, 0x04, 0x16,
        0x07, 0x09, 0x0A, 0x0B, 0x0D, 0x0E, 0x0F, 0x33, 0x34, 0x35, 0, 0x31, 0x1D, 0x1B, 0x06, 0x19,
        0x05, 0x11, 0x10, 0x36, 0x37, 0x38, 0, 0x55, 0, 0x2C, 0, 0x3A, 0x3B, 0x3C, 0x3D, 0x3E,
        0x3F, 0x40, 0x41, 0x42, 0x43, 0, 0, 0x5F, 0x60, 0x61, 0x56, 0x5C, 0x5D, 0x5E, 0x57, 0x59,
        0x5A, 0x5B, 0x62, 0x63, 0, 0, 0x64, 0x44, 0x45,
    ];
    Some(match scan {
        0x1D => With(if apple { 0x08 } else { CONTROL }),
        0x2A => With(0x02),
        0x36 => With(0x20),
        0x38 => With(0x04),
        _ => Plain(*ROWS.get(scan as usize).filter(|u| **u != 0)?),
    })
}

/// Where a key is, by what it is called on the line: the way back, for the other end.
pub fn places() -> &'static HashMap<u8, (u16, bool)> {
    static ALL: OnceLock<HashMap<u8, (u16, bool)>> = OnceLock::new();
    ALL.get_or_init(|| {
        let mut all = HashMap::new();
        for extended in [false, true] {
            for scan in 0..0x80 {
                if let Some(Key::Plain(k)) = at(scan, extended, 0, false, Whose::Windows) {
                    all.entry(k).or_insert((scan as u16, extended));
                }
            }
        }
        all.insert(0x39, (0x3A, false));
        all
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Say {
    Keys([u8; 8]),
    Media(u16),
}
/// What is held at the phone.
#[derive(Debug, Default)]
pub struct Held {
    with: u8,
    plain: Vec<u8>,
}
impl Held {
    /// Whether the command key of Apple is held, and nothing else with it.
    pub fn commands(&self) -> bool {
        self.with != 0 && self.with & !0x88 == 0
    }
    fn now(&self) -> Say {
        let mut r = [0; 8];
        r[0] = self.with;
        for (slot, k) in r[2..].iter_mut().zip(&self.plain) {
            *slot = *k;
        }
        Say::Keys(r)
    }
    /// What is told of a key that goes down or up. Nothing for one that repeats: the phone does that itself.
    pub fn next(&mut self, key: Key, up: bool) -> Vec<Say> {
        match key {
            Key::With(bit) => {
                let was = self.with;
                self.with = if up { was & !bit } else { was | bit };
                if self.with == was {
                    return Vec::new();
                }
            }
            Key::Plain(k) => {
                let there = self.plain.contains(&k);
                match up {
                    true if there => self.plain.retain(|p| *p != k),
                    false if !there && self.plain.len() < 6 => self.plain.push(k),
                    _ => return Vec::new(),
                }
            }
            Key::Media(m) => return vec![Say::Media(if up { 0 } else { m })],
            Key::Language if up => return Vec::new(),
            Key::Language => {
                let mut both = [0; 8];
                (both[0], both[2]) = (CONTROL, SPACE);
                return vec![Say::Keys(both), self.now()];
            }
        }
        vec![self.now()]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_found_by_their_place() {
        // A, 1, Enter, F12, the arrow up, and the same place on the pad of figures.
        let plain = |scan, ext| at(scan, ext, 0, false, Whose::Phone);
        assert_eq!(
            [plain(0x1E, false), plain(0x02, false), plain(0x1C, false)],
            [4, 0x1E, 0x28].map(|k| Some(Key::Plain(k)))
        );
        assert_eq!(
            [plain(0x58, false), plain(0x48, true), plain(0x48, false)],
            [0x45, 0x52, 0x60].map(|k| Some(Key::Plain(k)))
        );
        assert_eq!((plain(0x54, false), plain(0x7F, false), plain(0x99, true)), (None, None, None));
        // Every letter once.
        let mut all: Vec<u8> = (0..0x59)
            .filter_map(|s| match plain(s, false) {
                Some(Key::Plain(k)) => Some(k),
                _ => None,
            })
            .collect();
        all.sort_unstable();
        assert!((0x04..=0x27).all(|k| all.contains(&k)) && all.windows(2).all(|w| w[0] != w[1]));
    }
    #[test]
    fn control_is_command_and_the_language_key_changes_the_language() {
        assert_eq!(at(0x1D, false, 0xA2, false, Whose::Phone), Some(Key::With(8)));
        assert_eq!(at(0x5B, true, 0x5B, false, Whose::Phone), Some(Key::With(CONTROL)));
        assert_eq!(at(0x38, true, 0x15, false, Whose::Phone), Some(Key::Language));
        assert_eq!(
            (at(0x3A, false, 0x14, true, Whose::Phone), at(0x3A, false, 0x14, false, Whose::Phone)),
            (Some(Key::Language), Some(Key::Plain(0x39)))
        );
    }
    #[test]
    fn another_computer_gets_the_same_keys() {
        let there = |scan, ext, vk| at(scan, ext, vk, false, Whose::Windows);
        assert_eq!([there(0x1D, false, 0xA2), there(0x5B, true, 0x5B)], [Some(Key::With(CONTROL)), Some(Key::With(8))]);
        assert_eq!(
            (there(0x38, true, 0x15), there(0x47, true, 0x24)),
            (Some(Key::Plain(0x90)), Some(Key::Plain(0x4A)))
        );
        assert_eq!(at(0x1D, false, 0xA2, false, Whose::Mac), Some(Key::With(8)));
        // And back to the same place.
        assert_eq!(
            [places()[&4], places()[&0x28], places()[&0x52], places()[&0x39]],
            [(0x1E, false), (0x1C, false), (0x48, true), (0x3A, false)]
        );
    }
    #[test]
    fn what_is_held_is_told_once() {
        let mut h = Held::default();
        assert_eq!(h.next(Key::With(8), false), [Say::Keys([8, 0, 0, 0, 0, 0, 0, 0])]);
        assert_eq!(h.next(Key::Plain(6), false), [Say::Keys([8, 0, 6, 0, 0, 0, 0, 0])]);
        assert!(h.next(Key::Plain(6), false).is_empty());
        assert_eq!(
            h.next(Key::Language, false),
            [Say::Keys([1, 0, SPACE, 0, 0, 0, 0, 0]), Say::Keys([8, 0, 6, 0, 0, 0, 0, 0])]
        );
        h.next(Key::Plain(6), true);
        assert_eq!(h.next(Key::With(8), true), [Say::Keys([0; 8])]);
        assert!(h.next(Key::Plain(6), true).is_empty());
        for k in 10..20 {
            h.next(Key::Plain(k), false);
        }
        assert_eq!(h.next(Key::Media(0xE9), false), [Say::Media(0xE9)]);
        assert_eq!(h.now(), Say::Keys([0, 0, 10, 11, 12, 13, 14, 15]));
    }
}
