//! Register both source and destination with ignore before committing a batch.
use super::*;
use notify::{Event, EventKind, RecursiveMode, Watcher as _};
use std::{
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

enum Message {
    Stop,
    Failed,
    Ignore(Vec<PathBuf>),
    Change(Event),
}
pub struct Watcher {
    reason: std::sync::Arc<std::sync::OnceLock<&'static str>>,
    tx: mpsc::Sender<Message>,
    worker: Option<thread::JoinHandle<()>>,
}
impl Watcher {
    pub fn start(path: impl AsRef<Path>, on_quiet: impl Fn() + Send + 'static) -> AppResult<Self> {
        let dir = folder(path.as_ref())?;
        let (tx, rx) = mpsc::channel();
        let callback = || {
            let send = tx.clone();
            move |result: notify::Result<Event>| {
                if let Ok(event) = result {
                    if !matches!(event.kind, EventKind::Access(_)) {
                        let _ = send.send(Message::Change(event));
                    }
                } else {
                    let _ = send.send(Message::Failed);
                }
            }
        };
        io(dir.read_dir())?;
        let native = notify::recommended_watcher(callback()).and_then(|mut w| {
            w.watch(&dir, RecursiveMode::NonRecursive)?;
            Ok(w)
        });
        let backend = match native {
            Ok(w) => (Some(w), None),
            Err(_) => {
                let w = notify::PollWatcher::new(
                    callback(),
                    notify::Config::default().with_poll_interval(Duration::from_secs(1)),
                )
                .and_then(|mut w| {
                    w.watch(&dir, RecursiveMode::NonRecursive)?;
                    Ok(w)
                })
                .map_err(|_| AppError::internal("이 폴더의 새 파일을 확인할 수 없습니다."))?;
                (None, Some(w))
            }
        };
        let reason = std::sync::Arc::new(std::sync::OnceLock::new());
        let stopped = reason.clone();
        let worker = io(thread::Builder::new().spawn(move || {
            let _backend = backend;
            let mut ignored = BTreeMap::new();
            let mut pending = HashSet::new();
            let mut last = Instant::now();
            loop {
                // Sleeps for good while nothing happens; only a change that has to settle needs a clock.
                let msg = if pending.is_empty() {
                    rx.recv_timeout(Duration::from_secs(15))
                } else {
                    rx.recv_timeout(Duration::from_millis(250))
                };
                if !dir.symlink_metadata().is_ok_and(|m| m.is_dir() && !link(&m)) {
                    let _ = stopped.set("폴더가 사라졌거나 접근 권한이 없습니다.");
                    break;
                }
                if matches!(msg, Err(mpsc::RecvTimeoutError::Timeout)) && pending.is_empty() && dir.read_dir().is_err()
                {
                    let _ = stopped.set("폴더에 접근할 권한이 없습니다.");
                    break;
                }
                let now = Instant::now();
                ignored.retain(|_, until| *until > now);
                match msg {
                    Ok(Message::Failed) => {
                        let _ = stopped.set("폴더를 확인할 수 없습니다. 폴더 권한을 확인하세요.");
                        break;
                    }
                    Ok(Message::Stop) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    Ok(Message::Ignore(paths)) => {
                        for p in paths {
                            pending.remove(&p);
                            ignored.insert(p, now + Duration::from_secs(4));
                        }
                    }
                    Ok(Message::Change(event)) => {
                        for p in event.paths {
                            if p.parent() == Some(dir.as_path()) && !skip(&p) && !ignored.contains_key(&p) {
                                pending.insert(p);
                                last = now;
                            }
                        }
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                }
                if !pending.is_empty() && last.elapsed() >= Duration::from_millis(1500) {
                    pending.clear();
                    on_quiet();
                }
            }
        }))?;
        Ok(Self { reason, tx, worker: Some(worker) })
    }
    pub fn reason(&self) -> Option<&'static str> {
        self.reason.get().copied()
    }
    pub fn running(&self) -> bool {
        self.worker.as_ref().is_some_and(|w| !w.is_finished())
    }
    pub fn ignore(&self, paths: &[PathBuf]) {
        let paths = paths.iter().filter_map(|p| Some(p.parent()?.canonicalize().ok()?.join(p.file_name()?))).collect();
        let _ = self.tx.send(Message::Ignore(paths));
    }
}
impl Drop for Watcher {
    fn drop(&mut self) {
        let _ = self.tx.send(Message::Stop);
        if let Some(worker) = self.worker.take() {
            if worker.thread().id() != thread::current().id() {
                let _ = worker.join();
            }
        }
    }
}
#[test]
#[allow(clippy::unwrap_used)]
fn missing_directory_stops() {
    let d = tempfile::tempdir().unwrap();
    let w = Watcher::start(d.path(), || {}).unwrap();
    d.close().unwrap();
    for _ in 0..50 {
        w.ignore(&[]);
        thread::sleep(Duration::from_millis(20));
        if !w.running() {
            assert!(w.reason().is_some());
            return;
        }
    }
    assert!(!w.running());
}
#[test]
#[allow(clippy::unwrap_used)]
fn ignore_own_output() {
    let d = tempfile::tempdir().unwrap();
    let (tx, rx) = mpsc::channel();
    let w = Watcher::start(d.path(), move || {
        let _ = tx.send(());
    })
    .unwrap();
    let own = d.path().join("own.txt");
    w.ignore(std::slice::from_ref(&own));
    fs::write(own, "own").unwrap();
    assert!(matches!(rx.recv_timeout(Duration::from_secs(3)), Err(mpsc::RecvTimeoutError::Timeout)));
    fs::write(d.path().join("external.txt"), "external").unwrap();
    rx.recv_timeout(Duration::from_secs(6)).unwrap();
}
