//! Sends keys and clicks of ours from a thread that listens to none. Whoever listens is asked about them as well; sent from
//! the very thread that has to answer, they would wait for it until the system gives up, a third of a second each.

use std::sync::mpsc::{channel, Sender};
use std::sync::{Mutex, OnceLock, PoisonError};

type Work = Box<dyn FnOnce() + Send>;

/// Does this as soon as the one who asks has gone on. One after the other, in their order.
pub fn run(f: impl FnOnce() + Send + 'static) {
    static LINE: OnceLock<Mutex<Sender<Work>>> = OnceLock::new();
    let line = LINE.get_or_init(|| {
        let (tell, told) = channel::<Work>();
        std::thread::spawn(move || told.into_iter().for_each(|f| f()));
        Mutex::new(tell)
    });
    let _ = line.lock().unwrap_or_else(PoisonError::into_inner).send(Box::new(f));
}

#[test]
fn they_are_done_in_their_order() {
    let (tell, told) = channel();
    for i in 0..50 {
        let tell = tell.clone();
        run(move || tell.send(i).unwrap());
    }
    drop(tell);
    assert_eq!(told.into_iter().collect::<Vec<_>>(), (0..50).collect::<Vec<_>>());
}
