//! The other end: what the mouse and the keyboard of another computer do here. Whatever they hold is let go when they
//! leave, however that happens.

use super::keys::places;
use std::mem::size_of;
use windows::Win32::Foundation::POINT;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Debug, Default)]
pub struct Hands {
    buttons: u8,
    keys: [u8; 8],
    media: u16,
    rest: (f64, f64),
}
fn send(all: &[INPUT]) {
    if !all.is_empty() {
        // SAFETY: whole records of the size given.
        unsafe { SendInput(all, size_of::<INPUT>() as i32) };
    }
}
fn mouse(flags: MOUSE_EVENT_FLAGS, x: i32, y: i32, data: i32) -> INPUT {
    let mi = MOUSEINPUT { dx: x, dy: y, mouseData: data.cast_unsigned(), dwFlags: flags, ..Default::default() };
    INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi } }
}
fn key(vk: u16, scan: u16, flags: KEYBD_EVENT_FLAGS, up: bool) -> INPUT {
    let flags = if up { flags | KEYEVENTF_KEYUP } else { flags };
    let ki = KEYBDINPUT { wVk: VIRTUAL_KEY(vk), wScan: scan, dwFlags: flags, ..Default::default() };
    INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki } }
}
/// A key by its place on the keyboard, so that the layout here decides what it means.
fn at(usage: u8, up: bool) -> Option<INPUT> {
    // Hangul and Hanja have no place that all keyboards share.
    match usage {
        0x90 => return Some(key(VK_HANGUL.0, 0, KEYBD_EVENT_FLAGS(0), up)),
        0x91 => return Some(key(VK_HANJA.0, 0, KEYBD_EVENT_FLAGS(0), up)),
        _ => {}
    }
    let (scan, extended) = places().get(&usage).copied()?;
    let more = if extended { KEYEVENTF_EXTENDEDKEY } else { KEYBD_EVENT_FLAGS(0) };
    Some(key(0, scan, KEYEVENTF_SCANCODE | more, up))
}
/// The eight that are held with others: left and right Control, Shift, Alt and Windows.
const WITH: [(u16, bool); 8] = [
    (0x1D, false),
    (0x2A, false),
    (0x38, false),
    (0x5B, true),
    (0x1D, true),
    (0x36, false),
    (0x38, true),
    (0x5C, true),
];

/// One key, or the number of one that goes with others, and whether it goes up.
type Change = (u8, bool);
/// What has to go down and up between two reports.
fn between(was: &[u8; 8], now: &[u8; 8]) -> (Vec<Change>, Vec<Change>) {
    let mut plain: Vec<Change> =
        was[2..].iter().filter(|k| **k > 3 && !now[2..].contains(k)).map(|k| (*k, true)).collect();
    plain.extend(now[2..].iter().filter(|k| **k > 3 && !was[2..].contains(k)).map(|k| (*k, false)));
    let with = (0..8).filter(|i| (was[0] ^ now[0]) >> i & 1 == 1).map(|i| (i, now[0] >> i & 1 == 0)).collect();
    (plain, with)
}

impl Hands {
    /// `x` and `y` in points of this screen, `wheel` as Windows counts it.
    pub fn mouse(&mut self, buttons: u8, x: i32, y: i32, wheel: i32) {
        let mut all = Vec::new();
        if (x, y) != (0, 0) {
            let mut p = POINT::default();
            // SAFETY: plain calls with a live output.
            let (left, top, wide, tall, scale) = unsafe {
                let _ = GetCursorPos(&mut p);
                let m = |i| f64::from(GetSystemMetrics(i));
                let dpi = windows::Win32::UI::HiDpi::GetDpiForSystem();
                (
                    m(SM_XVIRTUALSCREEN),
                    m(SM_YVIRTUALSCREEN),
                    m(SM_CXVIRTUALSCREEN),
                    m(SM_CYVIRTUALSCREEN),
                    f64::from(dpi) / 96.0,
                )
            };
            let (dx, dy) = (f64::from(x) * scale + self.rest.0, f64::from(y) * scale + self.rest.1);
            self.rest = (dx.fract(), dy.fract());
            // To a place and not by a way: a way would be made longer once more by the speed that is set here.
            let part = |to: f64, from: f64, all: f64| {
                (((to - from) + 0.5) * 65_536.0 / all.max(1.0)).clamp(0.0, 65_535.0) as i32
            };
            let to = (part(f64::from(p.x) + dx.trunc(), left, wide), part(f64::from(p.y) + dy.trunc(), top, tall));
            all.push(mouse(MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK, to.0, to.1, 0));
        }
        const EACH: [(u8, MOUSE_EVENT_FLAGS, MOUSE_EVENT_FLAGS); 3] = [
            (1, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP),
            (2, MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP),
            (4, MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP),
        ];
        for (bit, down, up) in EACH.into_iter().filter(|b| (self.buttons ^ buttons) & b.0 != 0) {
            all.push(mouse(if buttons & bit != 0 { down } else { up }, 0, 0, 0));
        }
        self.buttons = buttons & 7;
        if wheel != 0 {
            all.push(mouse(MOUSEEVENTF_WHEEL, 0, 0, wheel.clamp(-2400, 2400)));
        }
        send(&all);
    }
    pub fn keys(&mut self, now: [u8; 8]) {
        let (plain, with) = between(&self.keys, &now);
        self.keys = now;
        let with = with.into_iter().map(|(i, up)| {
            let (scan, extended) = WITH[usize::from(i)];
            let more = if extended { KEYEVENTF_EXTENDEDKEY } else { KEYBD_EVENT_FLAGS(0) };
            key(0, scan, KEYEVENTF_SCANCODE | more, up)
        });
        let plain = plain.into_iter().filter_map(|(k, up)| at(k, up));
        // Those that go with others are there before them, and leave after them.
        let ends = now[0] == 0;
        let all: Vec<INPUT> = if ends { plain.chain(with).collect() } else { with.chain(plain).collect() };
        send(&all);
    }
    pub fn media(&mut self, now: u16) {
        let code = |m: u16| {
            Some(match m {
                0xE2 => VK_VOLUME_MUTE,
                0xEA => VK_VOLUME_DOWN,
                0xE9 => VK_VOLUME_UP,
                0xB5 => VK_MEDIA_NEXT_TRACK,
                0xB6 => VK_MEDIA_PREV_TRACK,
                0xCD => VK_MEDIA_PLAY_PAUSE,
                _ => return None,
            })
        };
        let was = std::mem::replace(&mut self.media, now);
        let end = code(was).map(|v| key(v.0, 0, KEYEVENTF_EXTENDEDKEY, true));
        let begin = code(now).map(|v| key(v.0, 0, KEYEVENTF_EXTENDEDKEY, false));
        send(&end.into_iter().chain(begin).collect::<Vec<_>>());
    }
}
impl Drop for Hands {
    fn drop(&mut self) {
        self.keys([0; 8]);
        self.media(0);
        self.mouse(0, 0, 0, 0);
    }
}

#[cfg(test)]
mod tests {
    use super::super::keys::CONTROL;
    use super::*;

    #[test]
    fn only_what_is_different_is_pressed_or_let_go() {
        let (plain, with) = between(&[CONTROL, 0, 6, 0, 0, 0, 0, 0], &[CONTROL | 2, 0, 25, 6, 0, 0, 0, 0]);
        assert_eq!((plain, with), (vec![(25, false)], vec![(1, false)]));
        let (plain, with) = between(&[3, 0, 25, 6, 0, 0, 0, 0], &[0; 8]);
        assert_eq!((plain, with), (vec![(25, true), (6, true)], vec![(0, true), (1, true)]));
        // The mark for too many keys is no key.
        assert_eq!(between(&[0; 8], &[0, 0, 1, 1, 1, 1, 1, 1]), (vec![], vec![]));
    }
    /// Writes into the window in front and moves the pointer. For a script that has put one there.
    #[test]
    #[ignore = "types into the window in front"]
    fn types_and_moves() {
        let mut h = Hands::default();
        h.mouse(0, 20, -10, 0);
        for k in [4, 5, 0x1E] {
            h.keys([0, 0, k, 0, 0, 0, 0, 0]);
            h.keys([0; 8]);
        }
        // Shift and C, held until the end.
        h.keys([2, 0, 0, 0, 0, 0, 0, 0]);
        h.keys([2, 0, 6, 0, 0, 0, 0, 0]);
    }
    /// Small steps there and back end where they began, and none of them is lost.
    #[test]
    #[ignore = "moves the pointer"]
    fn every_step_counts() {
        let place = || {
            let mut p = POINT::default();
            // SAFETY: a live output.
            let _ = unsafe { GetCursorPos(&mut p) };
            std::thread::sleep(std::time::Duration::from_millis(4));
            (p.x, p.y)
        };
        let mut h = Hands::default();
        let from = place();
        let mut seen = Vec::new();
        for d in [1, -1] {
            for _ in 0..40 {
                h.mouse(0, d, d, 0);
                std::thread::sleep(std::time::Duration::from_millis(4));
            }
            let at = place();
            seen.push((at.0 - from.0, at.1 - from.1));
        }
        println!("{seen:?}");
        assert_eq!((seen[0].0 == seen[0].1, seen[1]), (true, (0, 0)));
    }
}
