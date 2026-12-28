#![cfg_attr(not(windows), allow(dead_code))]
use ol_core::window::Rect;

pub fn file_ticks(at: i64) -> Option<i64> {
    let seconds = at.checked_add(11_644_473_600)?;
    if seconds < 0 {
        return None;
    }
    seconds.checked_mul(10_000_000)
}

pub fn offset_minutes(utc: i64, local: i64) -> Option<i32> {
    i32::try_from(local.checked_sub(utc)? / 600_000_000).ok()
}

#[test]
fn file_time_offsets() {
    assert_eq!(file_ticks(0), Some(116_444_736_000_000_000));
    assert_eq!(file_ticks(-11_644_473_601), None);
    assert_eq!(file_ticks(i64::MAX), None);
    assert_eq!(offset_minutes(0, 198_000_000_000), Some(330));
    assert_eq!(offset_minutes(180_000_000_000, 0), Some(-300));
    assert_eq!(offset_minutes(180_010_000_000, 36_010_000_000), Some(-240));
}

#[derive(Debug, PartialEq)]
pub struct Key(pub usize, pub u32, pub u64);
impl Key {
    pub fn encode(&self) -> String {
        format!("{:x}:{}:{}", self.0, self.1, self.2)
    }
    pub fn parse(s: &str) -> Option<Self> {
        if s.len() > 48 {
            return None;
        }
        let mut p = s.split(':');
        let k = Self(usize::from_str_radix(p.next()?, 16).ok()?, p.next()?.parse().ok()?, p.next()?.parse().ok()?);
        (k.0 > 0 && k.0 <= u32::MAX as usize && k.1 > 0 && k.2 > 0 && k.encode() == s).then_some(k)
    }
}

pub fn adjust(r: Rect, outer: Rect, visible: Rect) -> Option<[i32; 4]> {
    let x = r.x.round() + outer.x - visible.x;
    let y = r.y.round() + outer.y - visible.y;
    let w = (r.x + r.w).round() - r.x.round() + outer.w - visible.w;
    let h = (r.y + r.h).round() - r.y.round() + outer.h - visible.h;
    (r.is_valid()
        && w > 0.
        && h > 0.
        && [x, y, w, h, x + w, y + h].iter().all(|v| (i32::MIN as f64..=i32::MAX as f64).contains(v)))
    .then_some([x as _, y as _, w as _, h as _])
}

/// Whether a window as large as the screen is in full screen. An ordinary one that was only made so large has kept its
/// title bar; with a taskbar that hides, that is every window that fills the screen. A store app keeps the bar in full
/// screen, too, and can only be told where the taskbar takes room.
pub fn without_frame(caption: bool, store_app: bool, no_taskbar: bool) -> bool {
    !caption || store_app && !no_taskbar
}
#[test]
fn a_window_that_fills_the_screen_is_not_full_screen() {
    assert!(!without_frame(true, false, true) && !without_frame(true, false, false));
    assert!(without_frame(false, false, true) && without_frame(true, true, false));
    assert!(!without_frame(true, true, true));
}

/// Files that run instead of being shown.
pub fn runs(path: &std::path::Path) -> bool {
    const RUN: [&str; 24] = [
        "exe",
        "com",
        "bat",
        "cmd",
        "ps1",
        "psm1",
        "vbs",
        "vbe",
        "js",
        "jse",
        "wsf",
        "wsh",
        "msi",
        "msp",
        "scr",
        "hta",
        "reg",
        "cpl",
        "pif",
        "jar",
        "msc",
        "gadget",
        "appref-ms",
        "lnk",
    ];
    path.extension().is_some_and(|e| RUN.iter().any(|r| e.eq_ignore_ascii_case(r)))
}
#[test]
fn programs_are_not_opened_like_papers() {
    for (name, run) in [("a.EXE", true), ("설치.msi", true), ("b.pdf", false), ("폴더", false), ("c.exe.txt", false)]
    {
        assert_eq!(runs(std::path::Path::new(name)), run, "{name}");
    }
}

#[derive(Default)]
pub struct Filter {
    pub own: bool,
    pub hidden: bool,
    pub cloaked: bool,
    pub tool: bool,
    pub app: bool,
    pub owned: bool,
    pub forbidden: bool,
}

impl Filter {
    pub fn accepts(&self, class: &str, title: &str) -> bool {
        !(self.own
            || self.hidden
            || self.cloaked
            || self.tool && !self.app
            || self.owned
            || self.forbidden
            || title.trim().is_empty()
            || matches!(class, "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"))
    }
}

pub fn hash(s: &str) -> u64 {
    s.to_lowercase().bytes().fold(0xcbf29ce484222325, |a, b| (a ^ u64::from(b)).wrapping_mul(0x100000001b3))
}

pub fn hardware_level(level: f64, min: u32, max: u32) -> Option<u32> {
    if !level.is_finite() || min >= max {
        return None;
    }
    let span = f64::from(max - min);
    let floor = ol_core::platform::MIN_BRIGHTNESS * span;
    Some(min + (level.min(1.) * span).round().max(floor.ceil()) as u32)
}
pub fn panel_id(instance: &str) -> Option<String> {
    let (device, index) = instance.rsplit_once('_')?;
    index.parse::<u32>().ok()?;
    Some(format!(
        "M-{:016x}",
        hash(&format!(r"\\?\{}#{{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}}", device.replace('\\', "#")))
    ))
}

pub fn safe_path(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() > 3
        && b[0].is_ascii_alphabetic()
        && b[1..3] == *b":\\"
        && !s[3..].contains([':', '/'])
        && s[3..].split('\\').all(|p| {
            !p.is_empty()
                && !p.ends_with(['.', ' '])
                && !["$Recycle.Bin", "Recycler", "Recycled"].iter().any(|name| p.eq_ignore_ascii_case(name))
        })
}
pub fn explorer_pid(pid: u32, shell: u32) -> bool {
    pid != 0 && pid == shell
}
pub fn view_selection(in_view: bool, count: usize) -> bool {
    in_view && (1..=25).contains(&count)
}
pub fn local_item(drive_type: u32, attributes: u32) -> bool {
    // reparse, offline, recall on open / data access, unpinned, system
    drive_type == 3 && attributes & (0x400 | 0x1000 | 0x40000 | 0x400000 | 0x100000 | 4) == 0
}
pub fn plain_backspace(
    vk: u32,
    injected: bool,
    repeat: bool,
    modified: bool,
    age_ms: u128,
    matching_focus: bool,
) -> bool {
    vk == 8 && !injected && !repeat && !modified && age_ms < 450 && matching_focus
}
pub fn file_focus(class: &str, control: i32, selected: bool, ime: bool) -> bool {
    matches!(class, "DirectUIHWND" | "SysListView32") && control == 50007 && selected && !ime
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keys() {
        assert_eq!(Key::parse("ab:12:34"), Some(Key(171, 12, 34)));
        for s in ["0:1:1", "a:+1:1", "a:1:1:", "a:1:01", "AB:1:1", "fffffffff:1:1", "a:1:18446744073709551616"] {
            assert_eq!(Key::parse(s), None)
        }
    }
    #[test]
    fn frame() {
        let v = Rect::new(0., 0., 100., 100.);
        assert_eq!(
            adjust(Rect::new(-500., 10., 300., 200.), Rect::new(-8., 0., 116., 108.), v),
            Some([-508, 10, 316, 208])
        );
        assert!(adjust(Rect::new(f64::NAN, 0., 1., 1.), v, v).is_none())
    }
    #[test]
    fn filters() {
        let mut f = Filter { tool: true, ..Default::default() };
        assert!(!f.accepts("A", "B"));
        f.app = true;
        assert!(f.accepts("A", "B"));
        assert!(!f.accepts("WorkerW", "B"));
        assert!(!f.accepts("A", " "));
        f.forbidden = true;
        assert!(!f.accepts("A", "B"))
    }
    #[test]
    fn monitor_range() {
        assert_eq!(hardware_level(0., 10, 111), Some(16));
        assert_eq!(hardware_level(-1., 0, 100), Some(5));
        assert_eq!(hardware_level(2., 10, 110), Some(110));
        assert_eq!(hardware_level(f64::NAN, 10, 110), None);
        assert_eq!(hardware_level(1., 20, 20), None);
        assert_eq!(hardware_level(0.5, 20, 100), Some(60));
    }
    #[test]
    fn panel_mapping() {
        assert_eq!(
            panel_id(r"DISPLAY\ABC\1_0"),
            Some(format!("M-{:016x}", hash(r"\\?\display#abc#1#{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}")))
        );
        assert_eq!(panel_id("unknown"), None);
    }
    #[test]
    fn only_plain_fresh_backspace() {
        for vk in [8, 46, 65, 13] {
            for bits in 0..32 {
                let accepted = plain_backspace(
                    vk,
                    bits & 1 != 0,
                    bits & 2 != 0,
                    bits & 4 != 0,
                    if bits & 8 != 0 { 450 } else { 449 },
                    bits & 16 == 0,
                );
                assert_eq!(accepted, vk == 8 && bits == 0);
            }
        }
    }
    #[test]
    fn focus_must_be_selected_file_item() {
        for class in ["DirectUIHWND", "SysListView32"] {
            assert!(file_focus(class, 50007, true, false));
            assert!(!file_focus(class, 50007, false, false));
            assert!(!file_focus(class, 50007, true, true));
            for control in [50004, 50020, 50030, 50032, 0] {
                assert!(!file_focus(class, control, true, false))
            }
        }
        for class in ["Edit", "SearchBox", "Address Band Root", "Rename", "ComboBox", "#32770", ""] {
            assert!(!file_focus(class, 50007, true, false))
        }
    }
    #[test]
    fn rejects_virtual_and_recycle_paths() {
        assert!(safe_path(r"C:\folder\a.txt"));
        for path in [
            r"\\server\share\a",
            r"\\?\C:\a",
            r"C:\$RECYCLE.BIN\a",
            r"D:\Recycler\a",
            r"Z:\Recycled\a",
            r"C:\a\..\b",
            r"C:\a:stream",
            r"shell:RecycleBinFolder",
            "",
            r"C:\",
        ] {
            assert!(!safe_path(path))
        }
    }
    #[test]
    fn fixed_online_regular_attributes_only() {
        assert!(local_item(3, 32));
        for drive in [0, 1, 2, 4, 5, 6] {
            assert!(!local_item(drive, 32))
        }
        for attr in [0x400, 0x1000, 0x40000, 0x400000, 0x100000, 4, u32::MAX] {
            assert!(!local_item(3, attr | 32))
        }
    }

    #[test]
    fn only_shell_process_and_visible_view() {
        assert!(explorer_pid(7, 7));
        assert!(!explorer_pid(0, 0));
        assert!(!explorer_pid(1, 7));
        assert!(view_selection(true, 1));
        assert!(view_selection(true, 25));
        assert!(!view_selection(true, 26));
        assert!(!view_selection(false, 1));
        assert!(!view_selection(true, 0));
    }
}

pub fn selection(a: (i32, i32), b: (i32, i32)) -> Option<Rect> {
    let r = Rect::new(a.0.min(b.0).into(), a.1.min(b.1).into(), a.0.abs_diff(b.0).into(), a.1.abs_diff(b.1).into());
    adjust(r, r, r).map(|_| r)
}

pub fn meter(area: Rect, scale: f64, left: bool) -> Rect {
    let w = (12. * scale).round();
    let h = (176. * scale).round().min(area.h);
    Rect::new(if left { area.x + 2. * w } else { area.x + area.w - 3. * w }, area.y + (area.h - h) / 2., w, h)
}

#[test]
fn mixed_dpi_and_reverse_drag() {
    let area = Rect::new(-1920., -200., 1920., 1080.);
    assert_eq!(meter(area, 1.5, true).x, -1884.);
    assert_eq!(meter(area, 2., false).x, -72.);
    assert_eq!(selection((20, 30), (-100, -50)), Some(Rect::new(-100., -50., 120., 80.)));
    assert!(selection((1, 1), (1, 10)).is_none());
}

/// Bound the number of driver calls. Small slider changes go straight through.
pub fn ramp(from: u32, to: u32, span: u32) -> Vec<u32> {
    let steps = (u64::from(from.abs_diff(to)) * 5 / u64::from(span.max(1))).clamp(1, 5);
    (1..=steps).map(|i| ((u64::from(from) * (steps - i) + u64::from(to) * i) / steps) as u32).collect()
}
#[test]
fn level_steps() {
    assert_eq!(ramp(100, 0, 100), [80, 60, 40, 20, 0]);
    assert_eq!(ramp(5, 6, 100), [6]);
    assert_eq!(ramp(0, u32::MAX, u32::MAX).last(), Some(&u32::MAX));
}
