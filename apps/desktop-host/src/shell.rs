//! The shell window and the tray. The window is created on first use, so a start at login costs no webview.

use crate::app::App;
use crate::commands;
use ol_core::{AppError, AppResult};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;
#[cfg(not(windows))]
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::tray::TrayIconBuilder;
use tauri::window::Color;
#[cfg(not(windows))]
use tauri::Wry;
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent};

const LABEL: &str = "main";

fn ui(e: tauri::Error) -> AppError {
    eprintln!("window error: {e}");
    AppError::internal("창을 열지 못했습니다. 다시 시도하세요.")
}

/// Also while it is on its way.
pub fn is_visible(app: &AppHandle) -> bool {
    #[cfg(any(windows, target_os = "macos"))]
    if fall::coming() {
        return true;
    }
    app.get_webview_window(LABEL).is_some_and(|w| w.is_visible().unwrap_or(false))
}

/// The person is at this window: it is there and has the keyboard. On Windows the page takes the keyboard from its own
/// window, so there it only has to be there.
pub fn in_front(app: &AppHandle) -> bool {
    app.get_webview_window(LABEL).is_some_and(|w| {
        w.is_visible().unwrap_or(false)
            && !w.is_minimized().unwrap_or(true)
            && (cfg!(windows) || w.is_focused().unwrap_or(false))
    })
}

/// The window falls as a drop out of our icon in the menu bar and is taken in there again.
#[cfg(target_os = "macos")]
mod fall {
    use super::*;
    use ol_core::window::{display_for, Rect};
    use ol_platform_macos::drip::{self, Glow, Side, Way};
    use ol_platform_macos::light::Hue;
    use ol_platform_macos::on_main;
    use std::sync::atomic::AtomicBool;

    /// This window, as `drip` knows it.
    const KEY: isize = 3;
    static COMING: AtomicBool = AtomicBool::new(false);

    pub fn coming() -> bool {
        COMING.load(Ordering::SeqCst)
    }
    fn way(app: &AppHandle, w: &WebviewWindow) -> Option<Way> {
        let by = w.scale_factor().ok()?;
        let (p, s) = (w.outer_position().ok()?.to_logical::<f64>(by), w.outer_size().ok()?.to_logical::<f64>(by));
        let window = Rect::new(p.x, p.y, s.width, s.height);
        let displays = app.state::<Arc<App>>().platform.list_displays().ok()?;
        let screen = display_for(&window, &displays)?.frame;
        let icon = app.tray_by_id("tray").and_then(|t| t.rect().ok().flatten()).map(|r| {
            let (p, s) = (r.position.to_logical::<f64>(by), r.size.to_logical::<f64>(by));
            p.x + s.width / 2.0
        });
        // On another screen than the icon it falls straight down.
        let at = icon.filter(|x| (screen.x + 20.0..screen.x + screen.w - 20.0).contains(x));
        let at = at.unwrap_or(window.x + window.w / 2.0);
        let Color(r, g, b, _) = background(app, w).ok()?;
        let ground = [r, g, b].map(|c| f64::from(c) / 255.0);
        // As App.svelte has it behind the first page.
        let glow =
            crate::slide::lit(app).then_some(Glow { hue: Hue::Sky, at: (0.16, 0.16), reach: (0.86, 0.72), rest: 0.44 });
        Some(Way { screen, side: Side::Top, at, window, radius: 10.0, ground, glow, level: 25, key: KEY })
    }
    fn front(app: &AppHandle, w: &WebviewWindow) -> tauri::Result<()> {
        #[cfg(feature = "selftest")]
        if crate::slide::looks_only() {
            let window = w.ns_window()?;
            if let Some(m) = ol_platform_macos::panel::main_thread() {
                // SAFETY: Tauri's window lives as long as the app; this runs on the main thread.
                unsafe { drip::front(m, window) };
            }
            return Ok(());
        }
        app.show()?;
        w.show()?;
        w.set_focus()
    }
    pub fn come(app: &AppHandle, w: &WebviewWindow) -> AppResult<()> {
        if w.is_visible().unwrap_or(false) || w.is_minimized().unwrap_or(false) {
            let _ = w.unminimize();
            let (app, w) = (app.clone(), w.clone());
            return on_main(move |_| {
                drip::stop(KEY);
                front(&app, &w).map_err(ui)
            })?;
        }
        let Some(way) = way(app, w) else {
            let (app, w) = (app.clone(), w.clone());
            return on_main(move |_| front(&app, &w).map_err(ui))?;
        };
        COMING.store(true, Ordering::SeqCst);
        let reduce = crate::slide::reduce_motion(app);
        let (app, w) = (app.clone(), w.clone());
        on_main(move |m| {
            let show = move || {
                if COMING.swap(false, Ordering::SeqCst) {
                    if let Err(e) = front(&app, &w) {
                        eprintln!("window error: {e}");
                    }
                }
            };
            drip::come(m, way, None, reduce, show, || {});
        })
    }
    pub fn go(app: &AppHandle, w: &WebviewWindow) -> AppResult<()> {
        let early = COMING.swap(false, Ordering::SeqCst);
        let away = {
            let (app, w) = (app.clone(), w.clone());
            // Hiding the whole app is what gives the keyboard back to the app used before.
            move || {
                if let Err(e) = w.hide().and_then(|()| app.hide()) {
                    eprintln!("window error: {e}");
                }
            }
        };
        // One that is called back before it arrived goes back from where it is.
        let way = way(app, w).filter(|_| early || w.is_visible().unwrap_or(false));
        let reduce = crate::slide::reduce_motion(app);
        on_main(move |m| match way {
            Some(way) => drip::go(m, way, None, reduce, away),
            None => away(),
        })
    }
}

/// The same on Windows, where our icon is at the lower edge: the drop is a page of its own, and the window takes its place.
#[cfg(windows)]
mod fall {
    use super::*;
    use crate::air::{self, Side, Way};
    use ol_platform_windows::overlay;
    use std::sync::atomic::AtomicBool;

    static COMING: AtomicBool = AtomicBool::new(false);
    pub fn coming() -> bool {
        COMING.load(Ordering::SeqCst)
    }
    fn way(app: &AppHandle, w: &WebviewWindow) -> Option<Way> {
        let window = overlay::place(w.hwnd().ok()?.0 as isize)?;
        let screen = air::screen_of(app, &window)?;
        let s = screen.frame;
        let icon = app.tray_by_id("tray").and_then(|t| t.rect().ok().flatten()).map(|r| {
            let (p, z) = (r.position.to_physical::<f64>(1.0), r.size.to_physical::<f64>(1.0));
            p.x + z.width / 2.0
        });
        // On another screen than the icon it falls straight.
        let at = icon.filter(|x| (s.x + 40.0..s.x + s.w - 40.0).contains(x)).unwrap_or(window.x + window.w / 2.0);
        let glow = Some(("sky", (0.16, 0.16), (0.86, 0.72), 0.44));
        Some(Way { screen, side: Side::Bottom, at, window, radius: 8.0, glow })
    }
    pub fn come(app: &AppHandle, w: &WebviewWindow) -> AppResult<()> {
        #[cfg(feature = "selftest")]
        if crate::slide::looks_only() {
            return overlay::show(w.hwnd().map_err(ui)?.0 as isize);
        }
        let front = || {
            w.show().and_then(|()| w.unminimize()).map_err(ui)?;
            ol_platform_windows::raise_window(w.hwnd().map_err(ui)?.0 as isize);
            w.set_focus().map_err(ui)
        };
        let there = w.is_visible().unwrap_or(false) || w.is_minimized().unwrap_or(false);
        let Some(way) = way(app, w).filter(|_| !there && !crate::slide::reduce_motion(app)) else { return front() };
        // Opened once more while it falls: it is on its way already.
        if COMING.swap(true, Ordering::SeqCst) {
            return Ok(());
        }
        air::come(app, &way);
        // Not when it was called back meanwhile.
        if COMING.swap(false, Ordering::SeqCst) {
            front()?;
        }
        Ok(())
    }
    pub fn go(app: &AppHandle, w: &WebviewWindow) -> AppResult<()> {
        let early = COMING.swap(false, Ordering::SeqCst);
        let seen = w.is_visible().unwrap_or(false) && !w.is_minimized().unwrap_or(false);
        overlay::give_back();
        if let Some(way) = way(app, w).filter(|_| (early || seen) && !crate::slide::reduce_motion(app)) {
            air::go(app, &way);
        }
        w.hide().map_err(ui)
    }
}

pub fn own_page(url: &tauri::Url) -> bool {
    url.scheme() == "tauri" || (url.scheme() == "http" && url.host_str() == Some("tauri.localhost"))
}

/// The UI's own shell colour, so the first frame before the page paints is not a white flash.
pub fn background(app: &AppHandle, window: &WebviewWindow) -> AppResult<Color> {
    let saved = app.state::<Arc<App>>().store().setting("theme")?;
    let dark = match saved.as_deref() {
        Some("light") => false,
        Some("system") => window.theme().is_ok_and(|t| t == tauri::Theme::Dark),
        _ => true,
    };
    Ok(if dark { Color(0, 0, 0, 0xff) } else { Color(0xef, 0xef, 0xee, 0xff) })
}

fn create(app: &AppHandle, page: &str) -> AppResult<WebviewWindow> {
    let builder = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App(format!("index.html#{page}").into()))
        .title(crate::NAME)
        .inner_size(860.0, 620.0)
        .min_inner_size(680.0, 440.0)
        .center()
        .visible(false)
        // The only content is the bundled UI; links never leave through this webview.
        .on_navigation(own_page);
    #[cfg(target_os = "macos")]
    let builder = builder.title_bar_style(tauri::TitleBarStyle::Overlay).hidden_title(true);
    // The light of the page goes up to its upper edge; the buttons are on the page (look/Frame.svelte).
    #[cfg(windows)]
    let builder = builder.decorations(false);
    let window = builder.build().map_err(ui)?;
    #[cfg(target_os = "macos")]
    {
        let w = window.clone();
        ol_platform_macos::on_main(move |m| {
            if let Ok(w) = w.ns_window() {
                // SAFETY: Tauri's window lives as long as the app; this runs on the main thread.
                unsafe { ol_platform_macos::drip::come_along(m, w) };
            }
        })?;
    }
    window.set_background_color(Some(background(app, &window)?)).map_err(ui)?;
    let handle = app.clone();
    window.on_window_event(move |event| {
        if let WindowEvent::CloseRequested { api, .. } = event {
            api.prevent_close();
            let _ = hide(&handle);
        }
    });
    Ok(window)
}

/// How often the window was opened, so that a visit is known by its number.
static VISITS: AtomicU64 = AtomicU64::new(0);
/// So long a closed window is kept, since it comes back at once then. After that its page only takes up memory.
const KEPT: Duration = Duration::from_secs(300);

pub fn show(app: &AppHandle, page: Option<&str>) -> AppResult<()> {
    VISITS.fetch_add(1, Ordering::SeqCst);
    let window = match app.get_webview_window(LABEL) {
        Some(w) => {
            if let Some(p) = page {
                app.state::<Arc<App>>().bus.publish("surface.navigate", None, json!({ "page": p }));
            }
            w
        }
        None => create(app, page.unwrap_or("overview"))?,
    };
    #[cfg(any(windows, target_os = "macos"))]
    fall::come(app, &window)?;
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        window.show().map_err(ui)?;
        window.set_focus().map_err(ui)?;
    }
    app.state::<Arc<App>>().bus.publish("surface.visibility", None, json!({ "visible": true }));
    Ok(())
}

pub fn hide(app: &AppHandle) -> AppResult<()> {
    if let Some(w) = app.get_webview_window(LABEL) {
        #[cfg(any(windows, target_os = "macos"))]
        fall::go(app, &w)?;
        #[cfg(not(any(windows, target_os = "macos")))]
        w.hide().map_err(ui)?;
        app.state::<Arc<App>>().bus.publish("surface.visibility", None, json!({ "visible": false }));
        let (app, visit) = (app.clone(), VISITS.load(Ordering::SeqCst));
        std::thread::spawn(move || {
            std::thread::sleep(KEPT);
            if VISITS.load(Ordering::SeqCst) != visit {
                return;
            }
            if let Some(w) = app.get_webview_window(LABEL).filter(|w| !w.is_visible().unwrap_or(true)) {
                let _ = w.destroy();
            }
        });
    }
    Ok(())
}

/// Puts the window into the taskbar, or makes it as large as the screen and back.
pub fn size(app: &AppHandle, minimize: bool) -> AppResult<()> {
    let Some(w) = app.get_webview_window(LABEL) else { return Ok(()) };
    if minimize {
        w.minimize()
    } else if w.is_maximized().unwrap_or(false) {
        w.unmaximize()
    } else {
        w.maximize()
    }
    .map_err(ui)
}

pub struct Tray {
    #[cfg(not(windows))]
    pause: CheckMenuItem<Wry>,
}

impl Tray {
    /// On Windows the menu is made anew every time, with the state of that moment.
    #[cfg_attr(windows, allow(clippy::unused_self))]
    pub fn show_paused(&self, _paused: bool) {
        #[cfg(not(windows))]
        let _ = self.pause.set_checked(_paused);
    }
}

/// What the menu opens at once: its id and name there, the command and its arguments.
const OPENS: [(&str, &str, &str, &str); 5] = [
    ("panel", "옆 패널", "slide.toggle", r#"{"page":"windows"}"#),
    ("search", "검색", "palette.toggle", "{}"),
    ("dial", "다이얼", "quick.toggle", r#"{"page":"dial"}"#),
    ("files", "파일 변환", "drop.toggle", "{}"),
    ("music", "음악 배경화면 켜기/끄기", "ambient.toggle", "{}"),
];

/// The command behind an entry of the menu.
fn chosen(id: &str, paused: bool) -> Option<(&'static str, Value)> {
    Some(match id {
        "settings" => ("surface.show", json!({})),
        "pause" => ("app.pause", json!({ "paused": !paused })),
        "release" => ("window.release_all_slots", json!({})),
        "quit" => ("app.quit", json!({})),
        _ => {
            let (.., command, args) = OPENS.iter().find(|o| o.0 == id)?;
            (*command, serde_json::from_str(args).ok()?)
        }
    })
}

/// The icon is drawn in black. macOS colours it by itself; a dark taskbar would swallow it.
fn tray_icon(white: bool) -> tauri::Result<tauri::image::Image<'static>> {
    let icon = tauri::image::Image::from_bytes(include_bytes!("../icons/tray.png"))?;
    let mut rgba = icon.rgba().to_vec();
    if white {
        for p in rgba.as_chunks_mut::<4>().0 {
            p[..3].fill(255);
        }
    }
    Ok(tauri::image::Image::new_owned(rgba, icon.width(), icon.height()))
}

/// The menu of the system.
#[cfg(not(windows))]
pub fn build_tray(app: &AppHandle) -> tauri::Result<()> {
    let entry = |id: &str, name: &str| MenuItem::with_id(app, id, name, true, None::<&str>);
    let settings = entry("settings", "설정…")?;
    let opens = Submenu::new(app, "바로 열기", true)?;
    for (id, name, ..) in OPENS {
        opens.append(&entry(id, name)?)?;
    }
    let pause = CheckMenuItem::with_id(app, "pause", "모든 기능 일시 정지", true, false, None::<&str>)?;
    let release = entry("release", "Slide Over 앱을 모두 원래 위치로")?;
    let quit = entry("quit", "종료")?;
    let line = PredefinedMenuItem::separator(app)?;
    let line2 = PredefinedMenuItem::separator(app)?;
    let menu = Menu::with_items(app, &[&settings, &opens, &line, &pause, &release, &line2, &quit])?;
    TrayIconBuilder::with_id("tray")
        .icon_templated(tray_icon(false)?)
        .tooltip(crate::NAME)
        .menu(&menu)
        .on_menu_event(|app, event| {
            if let Some((command, args)) = chosen(event.id().as_ref(), app.state::<Arc<App>>().is_paused()) {
                commands::run_in_background(app, command, args);
            }
        })
        .build(app)?;
    app.manage(Tray { pause });
    Ok(())
}

/// The same lines in a menu that looks as on the Mac, for either button of the mouse.
#[cfg(windows)]
pub fn build_tray(app: &AppHandle) -> tauri::Result<()> {
    use crate::menu::{ask, line, rule};
    use tauri::tray::{MouseButton, MouseButtonState, TrayIconEvent};
    let h = app.clone();
    ol_platform_windows::taskbar::watch(Arc::new(move |dark| {
        if let (Some(tray), Ok(icon)) = (h.tray_by_id("tray"), tray_icon(dark)) {
            let _ = tray.set_icon(Some(icon));
        }
    }));
    TrayIconBuilder::with_id("tray")
        .icon(tray_icon(ol_platform_windows::taskbar::is_dark())?)
        .tooltip(crate::NAME)
        .on_tray_icon_event(|tray, event| {
            let TrayIconEvent::Click { button, button_state: MouseButtonState::Up, .. } = event else { return };
            if button == MouseButton::Middle {
                return;
            }
            let app = tray.app_handle().clone();
            // It waits for the choice.
            std::thread::spawn(move || {
                let paused = app.state::<Arc<App>>().is_paused();
                let lines = [
                    line("settings", "설정…"),
                    line("opens", "바로 열기").with(OPENS.iter().map(|o| line(o.0, o.1)).collect()),
                    rule(),
                    line("pause", "모든 기능 일시 정지").checked(paused),
                    line("release", "Slide Over 앱을 모두 원래 위치로"),
                    rule(),
                    line("quit", "종료"),
                ];
                let picked = ask(&app, &lines);
                if let Some((command, args)) = picked.and_then(|id| chosen(&id, paused)) {
                    commands::run_in_background(&app, command, args);
                }
            });
        })
        .build(app)?;
    app.manage(Tray {});
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_entry_of_the_menu_does_something() {
        for (id, _, command, args) in OPENS {
            // A name used twice would hide the second one, and arguments that cannot be read would do nothing.
            assert_eq!(chosen(id, false), Some((command, serde_json::from_str(args).unwrap())), "{id}");
        }
        assert_eq!(chosen("dial", false).unwrap().1, json!({ "page": "dial" }));
        assert_eq!(chosen("settings", false), Some(("surface.show", json!({}))));
        assert_eq!(chosen("pause", true).unwrap().1, json!({ "paused": false }));
        assert_eq!(chosen("nothing", false), None);
    }
}
