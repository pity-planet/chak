//! Tablet pairing and input are opt-in for this run, independent of the phone.
use super::*;
use ol_near::{cable, live, pair::Keys};
use ol_platform_windows::{
    drive::{self, To, Told},
    iphone, push,
};
use ol_share::desk::{Desk, Screen};

pub const ID: &str = "tablet";
#[derive(Clone)]
pub struct Tablet {
    only: String,
    model: String,
    screen: Screen,
    keys: Option<Arc<Keys>>,
}
fn panel(model: &str, portrait: bool) -> Screen {
    // Approximate active glass, without the bezel. Unknown models use the common 11-inch class.
    let (w, h, width, height) = match model {
        "iPad8,5" | "iPad8,6" | "iPad8,7" | "iPad8,8" | "iPad8,11" | "iPad8,12" | "iPad13,8" | "iPad13,9"
        | "iPad13,10" | "iPad13,11" | "iPad14,5" | "iPad14,6" => (2482, 1862, 1366, 1024),
        "iPad14,1" | "iPad14,2" | "iPad16,1" | "iPad16,2" => (1772, 1156, 1133, 744),
        "iPad16,5" | "iPad16,6" => (2640, 1980, 1376, 1032),
        _ => (2300, 1600, 1194, 834),
    };
    let (w, h, width, height) = if portrait { (h, w, height, width) } else { (w, h, width, height) };
    Screen { w, h, width, height, dpi: 132, ..Default::default() }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Options {
    on: bool,
    clipboard: bool,
    portrait: bool,
}
impl Shares {
    pub fn tablet_set(&self, opt: Options) -> AppResult<()> {
        if opt.on && (self.app.demo || self.app.platform.is_locked() || !self.wanted()) {
            return Err(gone());
        }
        if lock(&self.active).as_deref() == Some(ID) {
            drive::stop()
        }
        lock(&self.pad).take();
        self.cancel_turn.fetch_add(1, Ordering::SeqCst);
        self.changed();
        if !opt.on {
            return Ok(());
        }
        let device = iphone::tablet()
            .ok_or_else(|| AppError::invalid("Bluetooth로 연결한 iPad 한 대만 켜고 다시 시도하세요."))?;
        let credentials = if opt.clipboard {
            let mut keys = Keys::new("Chak iPad");
            let paired = cable::tablet(&mut keys, "Chak iPad", Duration::from_secs(40), |_| {})
                .map_err(|_| AppError::invalid("iPadOS 27에서 케이블을 연결하고 이 컴퓨터를 신뢰하세요."))?;
            if device.model != paired.model || device.name.is_empty() || device.name != paired.name || !keys.paired() {
                return Err(AppError::invalid("Bluetooth와 케이블에 연결한 iPad의 이름과 모델을 확인하세요."));
            }
            Some(Arc::new(keys))
        } else {
            None
        };
        if !self.wanted() || self.app.is_paused() || self.app.platform.is_locked() {
            return Err(gone());
        }
        *lock(&self.pad) = Some(Tablet {
            screen: panel(&device.model, opt.portrait),
            model: device.model,
            only: device.id,
            keys: credentials,
        });
        self.changed();
        Ok(())
    }
    pub fn tablet_group(&self, fixed: &[Screen]) -> Option<board::Group> {
        let pad = lock(&self.pad).clone()?;
        let desk = Desk {
            screens: vec![pad.screen],
            pointer: true,
            keyboard: true,
            clipboard: pad.keys.is_some(),
            files: false,
        };
        let goal = *lock(&self.pad_at);
        let (x, y) = ol_share::desk::snap(fixed, &desk.screens, goal.0, goal.1)?;
        Some(board::Group { desk, x, y, known: true })
    }
    pub fn tablet_edges(self: &Arc<Self>, layout: &board::Board, sides: &mut Vec<(push::Seam, u8, push::Cross)>) {
        let Some(group) = layout.get(ID) else { return };
        for (edge, _, a, b) in board::seams(&layout[""].desk.screens, group) {
            let weak = self.me.clone();
            sides.push((
                edge,
                110,
                Arc::new(move |side, along| {
                    let Some(me) = weak.upgrade() else { return };
                    let Some(entry) = a.map(&b, side, along) else { return };
                    std::thread::spawn(move || {
                        let _ = me.drive_tablet(side, entry);
                    });
                }),
            ));
        }
    }
    pub fn drive_tablet(self: &Arc<Self>, side: u8, along: u16) -> AppResult<()> {
        if self.app.demo
            || self.app.is_paused()
            || !self.wanted()
            || self.app.platform.is_locked()
            || self.running()?.receiving_input()
        {
            return Err(gone());
        }
        let pad = lock(&self.pad).clone().ok_or_else(gone)?;
        let weak = self.me.clone();
        let only = pad.only.clone();
        let generation = self.cancel_turn.load(Ordering::SeqCst);
        let live = Arc::new(move || {
            weak.upgrade().is_some_and(|me| {
                me.cancel_turn.load(Ordering::SeqCst) == generation
                    && !me.app.is_paused()
                    && me.wanted()
                    && lock(&me.pad).as_ref().is_some_and(|p| p.only == only)
            })
        });
        let goal = To::Tablet {
            only: pad.only.clone(),
            width: pad.screen.width,
            height: pad.screen.height,
            side,
            along,
            live,
        };
        {
            let mut active = lock(&self.active);
            if active.is_some() || drive::is_on() {
                return Err(gone());
            }
            *active = Some(ID.into());
        }
        let me = self.clone();
        let answer = Arc::new(move |t: Told| {
            if t == Told::Began {
                if let Some(keys) = pad.keys.clone() {
                    let x = me.clone();
                    let model = pad.model.clone();
                    std::thread::spawn(move || x.tablet_copy(&model, &keys));
                }
            } else {
                lock(&me.active).take();
            }
            match t {
                Told::Began => me.tablet_notice("Ctrl+Alt+마침표를 누르면 이 PC로 돌아옵니다."),
                Told::Refused => me.tablet_notice(
                    "Bluetooth 입력을 시작할 수 없습니다. 이 PC의 Bluetooth LE 주변 기기 지원 여부를 확인하세요.",
                ),
                Told::Lost => me.tablet_notice("iPad 연결이 끊겨 이 PC로 돌아왔습니다."),
                Told::Ended => {}
            }
            me.changed();
        });
        if let Err(e) = drive::start(goal, 1., false, answer) {
            lock(&self.active).take();
            return Err(e);
        }
        Ok(())
    }
    fn tablet_notice(&self, text: &str) {
        crate::alarm::say(
            &self.handle,
            crate::alarm::Note {
                about: crate::alarm::About::Phone,
                title: "iPad".into(),
                text: text.into(),
                buttons: Vec::new(),
                hold: Some(5.),
                page: "share",
                open: None,
            },
        );
    }
    fn tablet_copy(&self, model: &str, session: &Arc<Keys>) {
        let keys = session.as_ref();
        let live = || {
            !self.app.is_paused()
                && self.wanted()
                && !self.app.platform.is_locked()
                && lock(&self.active).as_deref() == Some(ID)
                && lock(&self.pad)
                    .as_ref()
                    .is_some_and(|p| p.keys.as_ref().is_some_and(|keys| Arc::ptr_eq(keys, session)) && p.model == model)
        };
        let count = || self.app.platform.clipboard_count();
        let mut last = count();
        let local = || {
            let now = count();
            if now == last {
                return None;
            }
            last = now;
            if *lock(&self.own) == now || now.is_none() {
                return None;
            }
            self.app.platform.clipboard_text().filter(|t| !t.is_empty() && t.len() <= 1024 * 1024 && count() == now)
        };
        let remote = |t: String| {
            if !live() {
                return;
            }
            let mut own = lock(&self.own);
            if crate::system_commands::copy(t).is_ok() {
                *own = count()
            }
        };
        if live::tablet_text(keys, model, live, local, remote).is_err() && live() {
            self.tablet_notice("iPad와 클립보드를 공유할 수 없습니다. Bluetooth 조작은 계속됩니다.")
        }
    }
}
#[test]
fn rotate_tablet() {
    let a = panel("iPad14,2", false);
    let b = panel("iPad14,2", true);
    assert_eq!((a.w, a.height), (b.h, b.width));
    assert!(a.w < panel("iPad14,6", false).w);
}
