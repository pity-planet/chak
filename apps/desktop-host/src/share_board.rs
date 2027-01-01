use super::desktop::{displays, push::Seam};
use super::*;
use ol_share::desk::{snap, Desk, Screen};
use std::collections::BTreeMap;

#[derive(Clone, PartialEq, serde::Serialize)]
pub struct Group {
    pub desk: Desk,
    pub x: i32,
    pub y: i32,
    pub known: bool,
}
pub type Board = BTreeMap<String, Group>;

pub fn here() -> Vec<Screen> {
    layout(false)
}
pub fn reported() -> Vec<Screen> {
    layout(true)
}
fn layout(_wire: bool) -> Vec<Screen> {
    let mut screens: Vec<Screen> = Vec::new();
    let displays = displays::list().unwrap_or_default();
    for d in displays.iter().take(32) {
        let r = d.frame;
        let dpi = (d.scale * 96.).round().max(1.) as i32;
        let mm = |v: f64| (v * 254. / f64::from(dpi)).round() as i32;
        let mut a = Screen {
            x: mm(r.x),
            y: mm(r.y),
            w: mm(r.w).max(1),
            h: mm(r.h).max(1),
            px: r.x as i32,
            py: r.y as i32,
            width: r.w as i32,
            height: r.h as i32,
            dpi,
        };
        #[cfg(windows)]
        let size = displays::millimetres(r);
        #[cfg(target_os = "macos")]
        let size = d.mm;
        if let Some((w, h)) = size {
            a.w = w;
            a.h = h;
            a.x = (r.x * f64::from(w) / r.w).round() as i32;
            a.y = (r.y * f64::from(h) / r.h).round() as i32;
        }
        if !screens.is_empty() {
            // Preserve a common edge in desktop pixels even across unequal DPI settings.
            let mut goal = (0, 0);
            for b in &screens {
                let off = |v: i32, length: i32, mm: i32| (i64::from(v) * i64::from(mm) / i64::from(length)) as i32;
                if a.py.max(b.py) < (a.py + a.height).min(b.py + b.height)
                    && (a.px == b.px + b.width || b.px == a.px + a.width)
                {
                    goal = (
                        if a.px > b.px { b.x + b.w } else { b.x - a.w } - a.x,
                        b.y + off(a.py - b.py, b.height, b.h) - a.y,
                    );
                    break;
                }
                if a.px.max(b.px) < (a.px + a.width).min(b.px + b.width)
                    && (a.py == b.py + b.height || b.py == a.py + a.height)
                {
                    goal = (
                        b.x + off(a.px - b.px, b.width, b.w) - a.x,
                        if a.py > b.py { b.y + b.h } else { b.y - a.h } - a.y,
                    );
                    break;
                }
            }
            let Some((x, y)) = snap(&screens, std::slice::from_ref(&a), goal.0, goal.1) else { continue };
            a = a.shift(x, y);
        }
        #[cfg(target_os = "macos")]
        {
            a.dpi = d.dpi;
        }
        screens.push(a);
    }
    #[cfg(target_os = "macos")]
    for a in &mut screens {
        if let Some(d) = displays.iter().find(|d| d.origin() == (a.px, a.py)) {
            // Quartz addresses the pointer in points. Only D uses a pixel desktop.
            if _wire {
                let primary = displays.first().map_or(1., |d| d.scale);
                let px = |n: f64| (n * if n < 0. { d.scale } else { primary }).round() as i32;
                a.px = px(d.frame.x);
                a.py = px(d.frame.y);
            }
            (a.width, a.height) = d.pixels;
        }
    }
    screens
}
pub fn seams(local: &[Screen], g: &Group) -> Vec<(Seam, u16, Screen, Screen)> {
    let mut seams = Vec::new();
    for a in local {
        for (i, b) in g.desk.screens.iter().enumerate() {
            let dest = b.shift(g.x, g.y);
            for side in 1..=4 {
                if let Some((start, end)) = a.interval(&dest, side) {
                    seams.push((Seam { side, origin: (a.px, a.py), start, end }, i as u16, a.clone(), dest.clone()));
                }
            }
        }
    }
    seams
}
/// The controller chooses the next peer only from its own paired layout.
pub fn next(layout: &Board, id: &str, index: usize, side: u8, along: u16) -> Option<(String, u16, u16)> {
    let current = layout.get(id)?;
    let from = current.desk.screens.get(index)?.shift(current.x, current.y);
    for (other, g) in layout {
        if other == id || !g.known || !g.desk.pointer || !g.desk.keyboard {
            continue;
        }
        for (i, to) in g.desk.screens.iter().enumerate() {
            if let Some(entry) = from.map(&to.shift(g.x, g.y), side, along) {
                return Some((other.clone(), i as u16, entry));
            }
        }
    }
    None
}
#[test]
fn across_three() {
    let mut map = Board::new();
    for (id, x) in [("", -100), ("b", 0), ("c", 100)] {
        map.insert(
            id.into(),
            Group {
                desk: Desk {
                    screens: vec![Screen { w: 100, h: 100, ..Default::default() }],
                    pointer: true,
                    keyboard: true,
                    ..Default::default()
                },
                x,
                y: 0,
                known: true,
            },
        );
    }
    assert_eq!(next(&map, "b", 0, 3, 23000), Some(("c".into(), 0, 23000)));
    assert_eq!(next(&map, "b", 0, 1, 23000), Some(("".into(), 0, 23000)));
    assert_eq!(next(&map, "b", 0, 2, 23000), None);
    assert_eq!(next(&map, "b", 1, 3, 23000), None);
    map.get_mut("c").unwrap().desk.keyboard = false;
    assert_eq!(next(&map, "b", 0, 3, 23000), None);
    map.get_mut("c").unwrap().desk.keyboard = true;
    map.get_mut("c").unwrap().y = 50;
    assert_eq!(next(&map, "b", 0, 3, 23000), None);
    assert_eq!(next(&map, "b", 0, 3, 40000), Some(("c".into(), 0, 7232)));
    assert_eq!(next(&map, "c", 0, 1, 7232), Some(("b".into(), 0, 40000)));
}
impl Shares {
    pub fn position(&self, p: &Peer, x: i32, y: i32) -> AppResult<()> {
        if x.unsigned_abs() > 500000 || y.unsigned_abs() > 500000 {
            return Err(AppError::invalid("화면 위치를 확인하세요."));
        }
        self.app.store().set_setting(&format!("desk.{}", p.id), &format!("{x},{y}"))?;
        Ok(())
    }
    pub fn board(&self) -> Board {
        let screens = here();
        let mut fixed = screens.clone();
        let mut board = Board::new();
        board.insert(
            String::new(),
            Group {
                desk: Desk { screens: screens.clone(), pointer: true, keyboard: true, clipboard: true, files: true },
                x: 0,
                y: 0,
                known: true,
            },
        );
        let Ok(s) = self.running() else { return board };
        let linked = s.status().linked;
        let cache = lock(&self.desks);
        let mut peers = self.peers();
        peers.sort_by_key(|p| self.app.store().setting(&format!("desk.{}", p.id)).ok().flatten().is_none());
        for p in peers.into_iter().filter(|p| linked.contains(&p.id)) {
            let known = cache.contains_key(&p.id);
            let desk = cache.get(&p.id).cloned().unwrap_or_else(|| Desk {
                screens: vec![Screen { w: 5080, h: 2858, width: 1920, height: 1080, dpi: 96, ..Default::default() }],
                files: true,
                clipboard: p.clipboard,
                ..Default::default()
            });
            let saved = self.app.store().setting(&format!("desk.{}", p.id)).ok().flatten().and_then(|v| {
                let (x, y) = v.split_once(',')?;
                Some((x.parse::<i32>().ok()?, y.parse::<i32>().ok()?))
            });
            let preferred = match p.side {
                1 => (-30000, 0),
                2 => (0, -30000),
                4 => (0, 30000),
                3 => (30000, 0),
                _ => [(30000, 0), (-30000, 0), (0, 30000), (0, -30000)]
                    .into_iter()
                    .find(|&(x, y)| {
                        snap(&fixed, &desk.screens, x, y).is_some_and(|(i, j)| {
                            screens.iter().any(|s| {
                                desk.screens.iter().any(|r| (1..=4).any(|side| s.seam(&r.shift(i, j), side).is_some()))
                            })
                        })
                    })
                    .unwrap_or((30000, 0)),
            };
            if let Some((x, y)) =
                snap(&fixed, &desk.screens, saved.unwrap_or(preferred).0, saved.unwrap_or(preferred).1)
            {
                fixed.extend(desk.screens.iter().map(|a| a.shift(x, y)));
                board.insert(p.id, Group { desk, x, y, known });
            }
        }
        #[cfg(windows)]
        if let Some(g) = self.tablet_group(&fixed) {
            board.insert(tablet::ID.into(), g);
        }
        board
    }
    pub fn survey(&self, s: &Share) {
        let mut next = BTreeMap::new();
        for id in s.status().linked {
            if let Ok(d) = s.desk(&id, None) {
                next.insert(id, d);
            }
        }
        let mut cache = lock(&self.desks);
        let screens = here();
        if *cache != next || *lock(&self.monitors) != screens {
            *cache = next;
            *lock(&self.monitors) = screens;
            drop(cache);
            self.changed();
        }
    }
}
