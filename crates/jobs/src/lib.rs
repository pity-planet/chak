//! A small background queue: bounded workers, honest states, cancel and retry.

use ol_core::media::Progress;
use ol_core::{AppError, AppResult, ErrorCode};
use serde::Serialize;
use serde_json::Value;
use std::collections::VecDeque;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Queued,
    Running,
    Cancelling,
    Succeeded,
    Failed,
    /// Some items worked and some did not; the result says which.
    Partial,
}

impl Status {
    pub fn is_over(self) -> bool {
        matches!(self, Self::Succeeded | Self::Failed | Self::Partial)
    }
}

pub enum Finish {
    Done(Value),
    Partial(Value),
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Job {
    pub id: u64,
    pub kind: String,
    /// Shown to the user; not logged.
    pub title: String,
    pub status: Status,
    pub log: Vec<Status>,
    pub steps: Vec<String>,
    /// `None` until the engine reports a real number.
    pub progress: Option<f64>,
    pub result: Option<Value>,
    pub error: Option<String>,
    pub error_code: Option<ErrorCode>,
    pub milliseconds: Option<u64>,
}

type Work = Arc<dyn Fn(&dyn Progress) -> AppResult<Finish> + Send + Sync>;
type Listener = Box<dyn Fn(&Job) + Send + Sync>;

struct Entry {
    job: Job,
    work: Work,
    cancel: Arc<AtomicBool>,
}

struct Inner {
    entries: Mutex<Vec<Entry>>,
    waiting: Mutex<VecDeque<u64>>,
    wake: Condvar,
    next: AtomicU64,
    listener: Listener,
    closed: AtomicBool,
}

#[derive(Clone)]
pub struct Queue(Arc<Inner>);

const KEPT: usize = 100;

struct Reporter<'a> {
    inner: &'a Inner,
    id: u64,
    cancel: Arc<AtomicBool>,
    last: Mutex<(f64, Instant)>,
}

impl Progress for Reporter<'_> {
    fn job_id(&self) -> Option<u64> {
        Some(self.id)
    }
    fn step(&self, message: &'static str) {
        self.inner.change(self.id, |j| j.steps.push(message.to_owned()));
    }

    fn report(&self, done: f64) {
        let done = done.clamp(0.0, 1.0);
        {
            // Enough to look alive without flooding the interface.
            let mut last = self.last.lock().unwrap_or_else(PoisonError::into_inner);
            if done < 1.0 && (done - last.0 < 0.01 || last.1.elapsed().as_millis() < 100) {
                return;
            }
            *last = (done, Instant::now());
        }
        self.inner.change(self.id, |j| j.progress = Some(done));
    }
    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::SeqCst)
    }
}

impl Inner {
    fn entries(&self) -> MutexGuard<'_, Vec<Entry>> {
        self.entries.lock().unwrap_or_else(PoisonError::into_inner)
    }
    fn change(&self, id: u64, f: impl FnOnce(&mut Job)) {
        let changed = self.entries().iter_mut().find(|e| e.job.id == id).map(|e| {
            f(&mut e.job);
            if e.job.log.last() != Some(&e.job.status) {
                e.job.log.push(e.job.status);
            }
            e.job.clone()
        });
        if let Some(j) = changed {
            (self.listener)(&j);
        }
    }

    fn worker(&self) {
        loop {
            let id = {
                let mut q = self.waiting.lock().unwrap_or_else(PoisonError::into_inner);
                loop {
                    if self.closed.load(Ordering::SeqCst) {
                        return;
                    }
                    if let Some(id) = q.pop_front() {
                        break id;
                    }
                    q = self.wake.wait(q).unwrap_or_else(PoisonError::into_inner);
                }
            };
            let found = self
                .entries()
                .iter()
                .find(|e| e.job.id == id)
                .map(|e| (e.work.clone(), e.cancel.clone(), e.job.status));
            let Some((work, cancel, Status::Queued)) = found else { continue };
            let mut started_job = false;
            self.change(id, |j| {
                if j.status == Status::Queued && !cancel.load(Ordering::SeqCst) {
                    j.status = Status::Running;
                    started_job = true;
                }
            });
            if !started_job {
                continue;
            }
            let started = Instant::now();
            let reporter = Reporter { inner: self, id, cancel, last: Mutex::new((0.0, started)) };
            // A bug in one codec must not take the queue down with it.
            let result = catch_unwind(AssertUnwindSafe(|| work(&reporter)))
                .unwrap_or_else(|_| Err(AppError::internal("작업이 중단되었습니다. 다시 시도하세요.")));
            self.change(id, |j| {
                j.milliseconds = Some(u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX));
                match result {
                    Ok(Finish::Done(v)) => {
                        j.status = Status::Succeeded;
                        j.progress = Some(1.0);
                        j.result = Some(v);
                    }
                    Ok(Finish::Partial(v)) => {
                        j.status = Status::Partial;
                        j.result = Some(v);
                    }
                    Err(e) => {
                        j.status = Status::Failed;
                        j.error = Some(e.message);
                        j.error_code = Some(e.code);
                        j.result = e.partial;
                    }
                }
            });
        }
    }
}

impl Queue {
    /// `listener` hears every change, from any thread.
    pub fn new(workers: usize, listener: impl Fn(&Job) + Send + Sync + 'static) -> Self {
        let q = Self(Arc::new(Inner {
            entries: Mutex::default(),
            waiting: Mutex::default(),
            wake: Condvar::new(),
            next: AtomicU64::new(1),
            listener: Box::new(listener),
            closed: AtomicBool::new(false),
        }));
        for _ in 0..workers.max(1) {
            let inner = q.0.clone();
            std::thread::spawn(move || inner.worker());
        }
        q
    }

    pub fn submit(
        &self,
        kind: &str,
        title: &str,
        work: impl Fn(&dyn Progress) -> AppResult<Finish> + Send + Sync + 'static,
    ) -> u64 {
        self.add(kind, title, Arc::new(work))
    }

    fn add(&self, kind: &str, title: &str, work: Work) -> u64 {
        let id = self.0.next.fetch_add(1, Ordering::SeqCst);
        let job = Job {
            id,
            kind: kind.into(),
            title: title.into(),
            status: Status::Queued,
            log: vec![Status::Queued],
            steps: Vec::new(),
            progress: None,
            result: None,
            error: None,
            error_code: None,
            milliseconds: None,
        };
        {
            let mut all = self.0.entries();
            all.push(Entry { job: job.clone(), work, cancel: Arc::default() });
            while all.len() > KEPT {
                let Some(old) = all.iter().position(|e| e.job.status.is_over()) else { break };
                all.remove(old);
            }
        }
        (self.0.listener)(&job);
        self.0.waiting.lock().unwrap_or_else(PoisonError::into_inner).push_back(id);
        self.0.wake.notify_one();
        id
    }

    pub fn list(&self) -> Vec<Job> {
        self.0.entries().iter().rev().map(|e| e.job.clone()).collect()
    }
    pub fn get(&self, id: u64) -> Option<Job> {
        self.0.entries().iter().find(|e| e.job.id == id).map(|e| e.job.clone())
    }

    pub fn cancel(&self, id: u64) -> AppResult<()> {
        let mut found = false;
        self.0.change(id, |_| found = true);
        if !found {
            return Err(AppError::new(ErrorCode::NotFound, "작업을 찾을 수 없습니다."));
        }
        if let Some(e) = self.0.entries().iter().find(|e| e.job.id == id) {
            e.cancel.store(true, Ordering::SeqCst);
        }
        self.0.change(id, |j| match j.status {
            Status::Queued => {
                j.status = Status::Failed;
                j.error_code = Some(ErrorCode::Cancelled);
                j.error = Some("취소했습니다.".into());
            }
            Status::Running => j.status = Status::Cancelling,
            _ => {}
        });
        Ok(())
    }

    /// Runs the same work again as a new job.
    pub fn retry(&self, id: u64) -> AppResult<u64> {
        let again = {
            let all = self.0.entries();
            let e = all
                .iter()
                .find(|e| e.job.id == id)
                .ok_or_else(|| AppError::new(ErrorCode::NotFound, "작업을 찾을 수 없습니다."))?;
            if !matches!(e.job.status, Status::Failed | Status::Partial) {
                return Err(AppError::new(ErrorCode::Conflict, "실패한 작업만 다시 시도할 수 있습니다."));
            }
            (e.job.kind.clone(), e.job.title.clone(), e.work.clone())
        };
        Ok(self.add(&again.0, &again.1, again.2))
    }

    pub fn cancel_all(&self) {
        let open: Vec<_> = self.list().into_iter().filter(|j| !j.status.is_over()).map(|j| j.id).collect();
        for id in open {
            let _ = self.cancel(id);
        }
    }
    pub fn clear_finished(&self) {
        self.0.entries().retain(|e| !e.job.status.is_over());
    }
    /// Cancels everything and lets the workers end.
    pub fn close(&self) {
        self.cancel_all();
        self.0.closed.store(true, Ordering::SeqCst);
        self.0.wake.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn wait(q: &Queue, id: u64) -> Job {
        for _ in 0..400 {
            if let Some(j) = q.get(id).filter(|j| j.status.is_over()) {
                return j;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("job did not finish")
    }

    #[test]
    fn runs_reports_and_survives_a_panic() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = seen.clone();
        let q = Queue::new(1, move |j| log.lock().unwrap().push((j.id, j.status)));
        let bad = q.submit("t", "bad", |_| panic!("boom"));
        let ok = q.submit("t", "ok", |p| {
            p.step("처리");
            p.report(0.5);
            Ok(Finish::Done(Value::from(7)))
        });
        assert_eq!(wait(&q, bad).status, Status::Failed);
        let j = wait(&q, ok);
        assert_eq!((j.status, j.result), (Status::Succeeded, Some(Value::from(7))));
        assert_eq!(j.steps, ["처리"]);
        assert_eq!(q.get(ok).unwrap().log, vec![Status::Queued, Status::Running, Status::Succeeded]);
        let states: Vec<_> = seen.lock().unwrap().iter().filter(|s| s.0 == ok).map(|s| s.1).collect();
        assert_eq!((states[0], *states.last().unwrap()), (Status::Queued, Status::Succeeded));
        q.close();
    }

    #[test]
    fn cancel_stops_running_and_waiting_jobs() {
        let q = Queue::new(1, |_| {});
        let slow = q.submit("t", "slow", |p| loop {
            p.check()?;
            std::thread::sleep(Duration::from_millis(3));
        });
        let waiting = q.submit("t", "waiting", |_| Ok(Finish::Done(Value::Null)));
        std::thread::sleep(Duration::from_millis(30));
        q.cancel(waiting).unwrap();
        q.cancel(slow).unwrap();
        for id in [slow, waiting] {
            let j = wait(&q, id);
            assert_eq!((j.status, j.error_code), (Status::Failed, Some(ErrorCode::Cancelled)));
        }
        assert!(q.cancel(999).is_err());
        q.close();
    }

    #[test]
    fn retry_runs_the_same_work_as_a_new_job() {
        let q = Queue::new(2, |_| {});
        let tries = Arc::new(AtomicU64::new(0));
        let n = tries.clone();
        let a = q.submit("t", "flaky", move |_| {
            if n.fetch_add(1, Ordering::SeqCst) == 0 {
                Err(AppError::internal("x"))
            } else {
                Ok(Finish::Partial(Value::Null))
            }
        });
        assert_eq!(wait(&q, a).status, Status::Failed);
        let b = q.retry(a).unwrap();
        assert_ne!(a, b);
        assert_eq!(wait(&q, b).status, Status::Partial);
        q.close();
    }
}
