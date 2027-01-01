//! CHAK_TIMING=1. Only monotonic offsets, no video or input payload.
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

fn percentile(values: &mut [u64], p: usize) -> u64 {
    values.sort_unstable();
    values[(values.len() * p).div_ceil(100).saturating_sub(1)]
}

#[derive(Default)]
struct Trace {
    first: Option<Instant>,
    packet: Option<Instant>,
    arrivals: std::collections::VecDeque<Instant>,
    frames: std::collections::VecDeque<(i64, Instant, Instant)>,
    samples: Vec<[u64; 3]>,
}

fn record(work: impl FnOnce(&mut Trace, Instant, u64)) {
    static MODE: OnceLock<Option<Mutex<Trace>>> = OnceLock::new();
    let Some(lock) = MODE.get_or_init(|| {
        (std::env::var_os("CHAK_TIMING").as_deref() == Some(std::ffi::OsStr::new("1")))
            .then(|| Mutex::new(Trace::default()))
    }) else {
        return;
    };
    if let Ok(mut t) = lock.lock() {
        let now = Instant::now();
        let us = now.duration_since(*t.first.get_or_insert(now)).as_micros() as u64;
        work(&mut t, now, us);
    }
}
pub fn reset() {
    record(|t, _, _| {
        t.packet = None;
        t.frames.clear();
        t.arrivals.clear();
        t.samples.clear();
    });
}
pub fn packet() {
    record(|t, now, _| {
        t.packet.get_or_insert(now);
    });
}
pub fn input() -> Option<Instant> {
    let mut started = None;
    record(|_, now, us| {
        started = Some(now);
        eprintln!("timing input_us={us}");
    });
    started
}
pub fn sent(started: Option<Instant>) {
    if let Some(start) = started {
        record(|_, now, us| eprintln!("timing sent_us={us} touch_send_us={}", now.duration_since(start).as_micros()));
    }
}
pub(crate) fn assembled() {
    record(|t, now, _| {
        if t.arrivals.len() == 4 {
            t.arrivals.pop_front();
        }
        t.arrivals.push_back(t.packet.take().unwrap_or(now));
    });
}
pub fn submit(pts: i64) {
    record(|t, now, us| {
        if t.frames.len() == 64 {
            t.frames.pop_front();
        }
        let arrived = t.arrivals.pop_front().unwrap_or(now);
        eprintln!("timing arrival_us={} submit_us={us}", us - now.duration_since(arrived).as_micros() as u64);
        t.frames.push_back((pts, arrived, now));
    });
}
pub fn output(pts: i64) -> Option<(Instant, Instant)> {
    let mut pair = None;
    record(|t, now, us| {
        eprintln!("timing output_us={us}");
        if let Some(i) = t.frames.iter().position(|x| x.0 == pts) {
            if let Some((_, arrived, submitted)) = t.frames.remove(i) {
                pair = Some((arrived, submitted));
            }
        }
        let _ = now;
    });
    pair
}
pub fn present(pair: Option<(Instant, Instant)>, decoded: Instant) {
    record(|t, now, us| {
        eprintln!("timing present_us={us}");
        let Some((a, b)) = pair else { return };
        let micros = |start, end: Instant| end.saturating_duration_since(start).as_micros() as u64;
        t.samples.push([micros(a, b), micros(b, decoded), micros(decoded, now)]);
        if t.samples.len() == 120 {
            for (i, stage) in ["assembly", "decode", "present"].iter().enumerate() {
                let mut v: Vec<_> = t.samples.iter().map(|s| s[i]).collect();
                eprintln!("timing {stage} us median={} p95={}", percentile(&mut v, 50), percentile(&mut v, 95));
            }
            t.samples.clear();
        }
    });
}

#[test]
fn ranks_are_nearest_observed_values() {
    let mut v: Vec<_> = (1..=120).rev().collect();
    assert_eq!(percentile(&mut v, 50), 60);
    assert_eq!(percentile(&mut v, 95), 114);
}
