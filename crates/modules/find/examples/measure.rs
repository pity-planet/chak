//! How long it takes on this computer. Counts and times only, no names.
#![allow(clippy::unwrap_used)]
use ol_find::{Index, Rules, Scope};
use std::{path::PathBuf, sync::atomic::AtomicBool, time::Instant};
fn main() {
    let home = PathBuf::from(std::env::var_os("HOME").unwrap());
    let scope = if std::env::args().any(|a| a == "all") { Scope::All } else { Scope::Mine };
    let r = Rules::new(scope, &home, &[]);
    let go = AtomicBool::new(false);
    let t = Instant::now();
    let (i, _) = Index::read(&r, None, &go).unwrap();
    println!("first read: {} names, {:?}", i.len(), t.elapsed());
    let f = std::env::temp_dir().join("ol-measure.idx");
    let t = Instant::now();
    i.save(&f).unwrap();
    println!("save: {} KB, {:?}", f.metadata().unwrap().len() / 1024, t.elapsed());
    drop(i);
    let t = Instant::now();
    let i = Index::load(&f, &r).unwrap();
    println!("load: {:?}", t.elapsed());
    let t = Instant::now();
    let (_, changed) = Index::read(&r, Some(&i), &go).unwrap();
    println!("again: changed {changed}, {:?}", t.elapsed());
    for q in ["a", "report", "계약", "ㄱㅇ", "pdf 2025", "사ㅈ"] {
        let t = Instant::now();
        let n = i.search(q, 60).1;
        println!("search of {} letters: {n} found, {:?}", q.chars().count(), t.elapsed());
    }
    std::fs::remove_file(f).unwrap();
}
