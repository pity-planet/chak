//! Development look at the menu bar with our looks on it. Shows each for a moment, takes a picture of the bar and puts
//! everything back; the process ends by itself after a few seconds whatever happens.
//!
//! `menubar looks <folder for the pictures>` · `menubar rest <seconds>` · `menubar fold <folder> sheet|bar [again]`

#[cfg(target_os = "macos")]
fn main() {
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy};
    use objc2_foundation::{NSString, NSUserDefaults};
    use ol_platform_macos::menubar::{self, Fill, Folding, Look, Opens};
    use ol_platform_macos::on_main;
    use std::time::{Duration, Instant};

    extern "C" {
        fn alarm(seconds: u32) -> u32;
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    let text = move |i: usize| args.get(i).cloned().unwrap_or_default();
    // SAFETY: a plain call. Nothing of this may stay in the bar of somebody at work.
    unsafe { alarm(if text(0) == "rest" { 40 } else { 14 }) };
    let Some(m) = MainThreadMarker::new() else { return };
    let app = NSApplication::sharedApplication(m);
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    let wait = |ms: u64| std::thread::sleep(Duration::from_millis(ms));
    let shoot = |to: String| {
        let _ = std::process::Command::new("/usr/sbin/screencapture").args(["-x", "-R0,0,1280,24", &to]).status();
    };
    let cpu = || {
        // SAFETY: a valid out-pointer.
        let u = unsafe {
            let mut u: libc::rusage = std::mem::zeroed();
            libc::getrusage(libc::RUSAGE_SELF, &mut u);
            u
        };
        let s = |t: libc::timeval| t.tv_sec as f64 + f64::from(t.tv_usec) / 1e6;
        s(u.ru_utime) + s(u.ru_stime)
    };
    std::thread::spawn(move || {
        wait(300);
        let orange = Some([255, 177, 74]);
        match text(0).as_str() {
            "looks" => {
                println!("supported {} plain {:?}", menubar::supported(), menubar::plain());
                let looks = [
                    ("clear", Look { fill: Some((Fill::Blur, 0.0)), ink: None }),
                    ("blur", Look { fill: Some((Fill::Blur, 1.0)), ink: None }),
                    ("half", Look { fill: Some((Fill::Color([16, 24, 60]), 0.5)), ink: None }),
                    ("ink", Look { fill: None, ink: orange }),
                    ("clear-ink", Look { fill: Some((Fill::Blur, 0.0)), ink: orange }),
                    ("pale-ink", Look { fill: Some((Fill::Color([240, 240, 235]), 1.0)), ink: Some([30, 40, 90]) }),
                    ("sweep", Look { fill: Some((Fill::Gradient([60, 20, 90], [10, 60, 80]), 0.9)), ink: None }),
                ];
                for (name, look) in looks {
                    let t = Instant::now();
                    let n = menubar::paint(&look);
                    println!("{name}: {n:?} in {} ms", t.elapsed().as_millis());
                    wait(250);
                    shoot(format!("{}/look-{name}.png", text(1)));
                }
                let _ = menubar::paint(&Look::default());
                wait(150);
                shoot(format!("{}/look-after.png", text(1)));
            }
            "rest" => {
                let seconds: u64 = text(1).parse().unwrap_or(10);
                // White words stay white, so nobody sees that it is there.
                let same = menubar::plain().map(|(c, _)| (Fill::Color(c), 1.0));
                let look = if text(2) == "fill" {
                    Look { fill: same, ink: None }
                } else {
                    Look { fill: None, ink: Some([255; 3]) }
                };
                let n = menubar::paint(&look);
                wait(1000);
                let (t, c) = (Instant::now(), cpu());
                println!("covering {n:?}");
                wait(seconds * 1000);
                println!("own cpu {:.3} %", (cpu() - c) / t.elapsed().as_secs_f64() * 100.0);
                let _ = menubar::paint(&Look::default());
            }
            "fold" => {
                let opens = if text(2) == "sheet" { Opens::Sheet } else { Opens::Bar };
                let how = Folding { opens, seconds: 1.0, reduce: false, lit: true };
                let state = |s: &str| println!("{s}: {:?}", on_main(menubar::folded).ok().flatten());
                // `again` relies on the place the run before has left.
                if text(3) != "again" {
                    let _ = on_main(|_| {
                        let key = NSString::from_str("NSStatusItem Preferred Position ol-folder");
                        NSUserDefaults::standardUserDefaults().setDouble_forKey(550.0, &key);
                    });
                }
                println!("{:?}", on_main(|m| menubar::fold(m, Some(how))));
                wait(250);
                shoot(format!("{}/fold-0.png", text(1)));
                wait(700);
                state("folded");
                shoot(format!("{}/fold-1.png", text(1)));
                let _ = on_main(menubar::press_folder);
                for (i, ms) in [120, 500].into_iter().enumerate() {
                    wait(ms);
                    // Only what is ours, never what else lies on the desktop.
                    let sheet = on_main(|m| {
                        let app = NSApplication::sharedApplication(m);
                        app.windows().iter().find(|w| w.isVisible() && w.level() == 26).map(|w| w.windowNumber())
                    });
                    let to = format!("{}/fold-{}.png", text(1), i + 2);
                    match sheet.ok().flatten() {
                        Some(n) => {
                            let _ = std::process::Command::new("/usr/sbin/screencapture")
                                .args(["-x", "-o", &format!("-l{n}"), &to])
                                .status();
                        }
                        None => shoot(to),
                    }
                }
                state("pressed");
                wait(2600);
                state("later");
                shoot(format!("{}/fold-4.png", text(1)));
                let _ = on_main(|m| menubar::fold(m, None));
                wait(300);
                shoot(format!("{}/fold-5.png", text(1)));
            }
            _ => println!("looks <folder> | rest <seconds> | fold <folder> sheet|bar [again]"),
        }
        std::process::exit(0);
    });
    app.run();
}

#[cfg(not(target_os = "macos"))]
fn main() {}
