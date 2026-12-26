//! `--perf`: drives the real window through show/hide cycles, prints one JSON line, then stays hidden
//! so that `scripts/perf.py` can sample the idle process. The script ends it.

use crate::{app::App, commands, shell};
use serde_json::json;
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};

const CYCLES: u32 = 30;

pub struct Painted(Mutex<Sender<u32>>);
impl Painted {
    pub fn report(&self, frames: u32) {
        let _ = self.0.lock().unwrap_or_else(PoisonError::into_inner).send(frames);
    }
}

pub fn start(app: &AppHandle, launched: Instant) {
    let (tx, rx) = channel();
    app.manage(Painted(Mutex::new(tx)));
    println!("{}", json!({ "pid": std::process::id() }));
    let ready_ms = launched.elapsed().as_secs_f64() * 1e3;
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(500));
        let mut times = Vec::new();
        let mut hidden_frames = Vec::new();
        let mut missed = 0;
        let slide = std::env::args().any(|a| a == "--perf-slide");
        if slide {
            // The perf run has its own data folder, so this does not touch the user's choice.
            let _ = app.state::<Arc<App>>().set_module(ol_core::ModuleId::Window, true);
        }
        let command = if slide { "slide.toggle" } else { "surface.toggle" };
        for i in 0..=CYCLES {
            let t = Instant::now();
            commands::run(&app, &format!("perf-{i}"), "hotkey", command, json!({}));
            match rx.recv_timeout(Duration::from_secs(5)) {
                Ok(frames) => {
                    times.push(t.elapsed().as_secs_f64() * 1e3);
                    hidden_frames.push(frames);
                }
                Err(_) => missed += 1,
            }
            std::thread::sleep(Duration::from_millis(150));
            let _ = if slide { crate::slide::hide(&app) } else { shell::hide(&app) };
            std::thread::sleep(Duration::from_millis(300));
        }
        let first = if times.is_empty() { None } else { Some(times.remove(0)) };
        times.sort_by(f64::total_cmp);
        let at = |q: f64| times.get(((times.len() as f64 * q).ceil() as usize).saturating_sub(1)).copied();
        println!(
            "{}",
            json!({ "setupReadyMs": ready_ms, "firstShowMs": first, "warmCycles": times.len(), "missed": missed,
                    "warmP50Ms": at(0.5), "warmP95Ms": at(0.95), "warmMaxMs": times.last(),
                    "framesWhileHidden": hidden_frames.iter().skip(1).sum::<u32>(),
                    "eventRevision": app.state::<Arc<App>>().bus.revision() })
        );
    });
}
