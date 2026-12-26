//! How long the records of this computer take to read, and what they add up to. Prints models and sums only.
use ol_spend::{Book, Source};
use std::time::Instant;

fn main() {
    let home = std::path::PathBuf::from(std::env::var("HOME").unwrap_or_default());
    let roots = [(Source::Claude, home.join(".claude/projects")), (Source::Codex, home.join(".codex/sessions"))];
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    let mut b = Book::default();
    for round in ["first", "again"] {
        let t = Instant::now();
        b.refresh(&roots, now, &|| false);
        println!("{round} {} ms", t.elapsed().as_millis());
    }
    for days in [1, 7, 30] {
        for r in b.report(days, now, 540) {
            println!("{days:>2} {:<22} {:>14} {:?}", r.name, r.tokens, r.cost.map(|c| (c * 100.0).round() / 100.0));
        }
    }
    println!("codex {:?}\nclaude {:?}", b.codex_limits().standing(now, None), b.claude_refused().standing(now, None));
}
