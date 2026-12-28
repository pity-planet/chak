//! How long measuring the disk takes. Sizes and times only, no names.
#![allow(clippy::unwrap_used)]
use ol_find::space::{Area, Map, Progress};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    time::{Instant, SystemTime},
};
fn main() {
    let home = PathBuf::from(std::env::var_os("HOME").unwrap());
    let start = if std::env::args().any(|a| a == "all") { Path::new("/").to_owned() } else { home.clone() };
    let t = Instant::now();
    let m = Map::read(&Area::new(&start, &home, false), &Progress::default()).unwrap();
    println!("{:.1} GB, {} files, {} unseen, {:?}", m.total().0 as f64 / 1e9, m.total().1, m.unseen(), t.elapsed());
    let t = Instant::now();
    let p = m.look(0, 5).unwrap();
    println!("picture of {} parts, {:?}", serde_len(&p), t.elapsed());
    let t = Instant::now();
    let mut by: BTreeMap<String, (usize, u64)> = BTreeMap::new();
    for s in m.spare(&home, SystemTime::now()) {
        let e = by.entry(format!("{:?}", s.why)).or_default();
        e.0 += 1;
        e.1 += s.size / 1_000_000;
    }
    println!("spare {by:?}, {:?}", t.elapsed());
    #[cfg(unix)]
    {
        let mut u: libc::rusage = unsafe { std::mem::zeroed() };
        unsafe { libc::getrusage(0, &mut u) };
        println!(
            "peak {} MB, cpu {}.{:02} s",
            u.ru_maxrss / 1_048_576,
            u.ru_utime.tv_sec + u.ru_stime.tv_sec,
            (u.ru_utime.tv_usec + u.ru_stime.tv_usec) / 10_000
        );
    }
}
fn serde_len(p: &ol_find::space::Part) -> usize {
    1 + p.parts.iter().map(serde_len).sum::<usize>()
}
