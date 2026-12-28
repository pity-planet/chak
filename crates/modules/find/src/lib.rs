//! Finding files by name, and seeing what takes up the disk. Nothing here runs by itself: the list of names is read when
//! somebody searches and let go afterwards, and the disk is measured when somebody asks. Only names, sizes and dates are
//! looked at, never what is inside a file.

mod hangul;
mod list;
pub mod names;
pub mod rules;
pub mod space;
pub mod twins;

pub use names::{Hit, Index};
pub use rules::{Rules, Scope};
pub use space::{Kind, Map, Progress};

/// Files that live in a cloud are not fetched just because somebody looks at their names.
pub(crate) fn leave_the_cloud_alone() {
    #[cfg(target_os = "macos")]
    {
        // <sys/resource.h>: IOPOL_TYPE_VFS_MATERIALIZE_DATALESS_FILES, IOPOL_SCOPE_THREAD, ..._OFF
        extern "C" {
            fn setiopolicy_np(kind: libc::c_int, scope: libc::c_int, policy: libc::c_int) -> libc::c_int;
        }
        // SAFETY: plain integers, for this thread only.
        unsafe { setiopolicy_np(3, 1, 1) };
    }
}

/// Runs `work` for every one of `n` things on a few threads and gives the answers back in order.
pub(crate) fn each<T: Send>(n: usize, work: impl Fn(usize) -> T + Sync) -> Vec<T> {
    use std::sync::atomic::{AtomicUsize, Ordering};
    // More threads wait for the disk rather than work, and the rest of the computer should not notice.
    let threads = std::thread::available_parallelism().map_or(2, |c| c.get() / 2).clamp(1, 4).min(n);
    let step = (n / 64).clamp(1, 16);
    let next = AtomicUsize::new(0);
    let run = || {
        leave_the_cloud_alone();
        let mut out = Vec::new();
        loop {
            let from = next.fetch_add(step, Ordering::Relaxed);
            if from >= n {
                return out;
            }
            out.extend((from..(from + step).min(n)).map(|i| (i, work(i))));
        }
    };
    let mut all: Vec<(usize, T)> = std::thread::scope(|s| {
        let others: Vec<_> = (0..threads).map(|_| s.spawn(run)).collect();
        others.into_iter().flat_map(|t| t.join().unwrap_or_default()).collect()
    });
    all.sort_unstable_by_key(|(i, _)| *i);
    all.into_iter().map(|(_, t)| t).collect()
}
