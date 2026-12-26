//! How busy the computer is. Read only when somebody looks; nothing is kept but the last sample, to compare with.

use objc2_app_kit::{NSApplicationActivationPolicy, NSWorkspace};
use objc2_foundation::{NSProcessInfo, NSProcessInfoThermalState};
use ol_core::platform::{BusyApp, Load};
use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use std::time::Instant;

extern "C" {
    fn mach_host_self() -> u32;
    fn host_statistics(host: u32, flavor: i32, out: *mut u32, count: *mut u32) -> i32;
    fn host_statistics64(host: u32, flavor: i32, out: *mut u32, count: *mut u32) -> i32;
    fn mach_timebase_info(info: *mut [u32; 2]) -> i32;
}
const HOST_CPU_LOAD_INFO: i32 = 3;
const HOST_VM_INFO64: i32 = 4;

struct Sample {
    at: Instant,
    /// user, system, idle, nice
    ticks: [u32; 4],
    bytes: HashMap<String, (u32, u32)>,
    apps: HashMap<i32, u64>,
}
static LAST: Mutex<Option<Sample>> = Mutex::new(None);

fn cpu_ticks() -> Option<[u32; 4]> {
    let mut out = [0u32; 4];
    let mut count = 4;
    // SAFETY: the buffer holds the four counters this flavour writes.
    (unsafe { host_statistics(mach_host_self(), HOST_CPU_LOAD_INFO, out.as_mut_ptr(), &mut count) } == 0).then_some(out)
}

/// Used and total bytes, counted as Activity Monitor does: app memory, wired and compressed.
fn memory() -> Option<(u64, u64)> {
    // vm_statistics64 is 38 words long and holds 64-bit counters, so it needs their alignment.
    let mut out = [0u64; 19];
    let mut count = 38;
    let mut total = 0u64;
    let mut size = std::mem::size_of::<u64>();
    // SAFETY: the buffer is as long as `count` says; the sysctl writes one u64.
    let (ok, page) = unsafe {
        let a = host_statistics64(mach_host_self(), HOST_VM_INFO64, out.as_mut_ptr().cast(), &mut count);
        let b = libc::sysctlbyname(
            c"hw.memsize".as_ptr(),
            std::ptr::from_mut(&mut total).cast(),
            &mut size,
            std::ptr::null_mut(),
            0,
        );
        (a == 0 && b == 0, libc::sysconf(libc::_SC_PAGESIZE))
    };
    let word = |i: usize| {
        let pair = out[i / 2].to_ne_bytes();
        let at = (i % 2) * 4;
        u64::from(u32::from_ne_bytes([pair[at], pair[at + 1], pair[at + 2], pair[at + 3]]))
    };
    // wired, purgeable, compressed, internal
    let pages = word(3) + word(32) + word(35).saturating_sub(word(22));
    ok.then(|| (pages * u64::try_from(page).unwrap_or(0), total))
}

/// Bytes in and out of every real network interface since it came up; the counters wrap at 32 bits.
fn traffic() -> HashMap<String, (u32, u32)> {
    let mut out = HashMap::new();
    let mut first: *mut libc::ifaddrs = std::ptr::null_mut();
    // SAFETY: the list is walked while it is alive and freed once.
    unsafe {
        if libc::getifaddrs(&mut first) != 0 {
            return out;
        }
        let mut at = first;
        while let Some(i) = at.as_ref() {
            at = i.ifa_next;
            if i.ifa_addr.is_null()
                || i.ifa_data.is_null()
                || i32::from((*i.ifa_addr).sa_family) != libc::AF_LINK
                || i.ifa_flags & (libc::IFF_LOOPBACK as u32) != 0
            {
                continue;
            }
            let name = std::ffi::CStr::from_ptr(i.ifa_name).to_string_lossy().into_owned();
            // Tunnels carry the same bytes again.
            if name.starts_with("en") || name.starts_with("pdp_ip") {
                let d = &*i.ifa_data.cast::<libc::if_data>();
                out.insert(name, (d.ifi_ibytes, d.ifi_obytes));
            }
        }
        libc::freeifaddrs(first);
    }
    out
}

/// Processor time in nanoseconds and memory of one of the user's own processes.
fn process(pid: i32) -> Option<(u64, u64)> {
    static BASE: std::sync::OnceLock<[u32; 2]> = std::sync::OnceLock::new();
    let base = BASE.get_or_init(|| {
        let mut b = [1, 1];
        // SAFETY: writes numerator and denominator.
        unsafe { mach_timebase_info(&mut b) };
        b
    });
    // SAFETY: plain integers, for which zero is valid; the call fills the version asked for.
    let (ok, r) = unsafe {
        let mut r: libc::rusage_info_v2 = std::mem::zeroed();
        let ok = libc::proc_pid_rusage(pid, libc::RUSAGE_INFO_V2, std::ptr::from_mut(&mut r).cast()) == 0;
        (ok, r)
    };
    let ticks = u128::from(r.ri_user_time) + u128::from(r.ri_system_time);
    let nanos = ticks * u128::from(base[0]) / u128::from(base[1].max(1));
    ok.then(|| (u64::try_from(nanos).unwrap_or(u64::MAX), r.ri_phys_footprint))
}

/// `None` when the system does not tell. The first call has nothing to compare with and reports no rates.
pub fn load() -> Option<Load> {
    let ticks = cpu_ticks()?;
    let (used, total) = memory()?;
    let bytes = traffic();
    let running: Vec<(i32, String, String)> = NSWorkspace::sharedWorkspace()
        .runningApplications()
        .iter()
        .filter(|a| a.activationPolicy() == NSApplicationActivationPolicy::Regular)
        .filter_map(|a| {
            Some((a.processIdentifier(), a.bundleIdentifier()?.to_string(), a.localizedName()?.to_string()))
        })
        .collect();
    let spent: HashMap<i32, (u64, u64)> = running.iter().filter_map(|(p, ..)| Some((*p, process(*p)?))).collect();
    let now =
        Sample { at: Instant::now(), ticks, bytes, apps: spent.iter().map(|(p, (nanos, _))| (*p, *nanos)).collect() };
    let mut last = LAST.lock().unwrap_or_else(PoisonError::into_inner);
    let before = last.as_ref();
    let seconds = before.map_or(0.0, |b| b.at.elapsed().as_secs_f64());
    let mut cpu = 0.0;
    let (mut down, mut up) = (0.0, 0.0);
    if let Some(b) = before.filter(|_| seconds > 0.2) {
        let d: Vec<f64> = ticks.iter().zip(b.ticks).map(|(n, o)| f64::from(n.wrapping_sub(o))).collect();
        cpu = (d[0] + d[1] + d[3]) / d.iter().sum::<f64>().max(1.0);
        for (name, (i, o)) in &now.bytes {
            if let Some((bi, bo)) = b.bytes.get(name) {
                down += f64::from(i.wrapping_sub(*bi)) / seconds;
                up += f64::from(o.wrapping_sub(*bo)) / seconds;
            }
        }
    }
    let mut apps: Vec<BusyApp> = running
        .into_iter()
        .filter_map(|(pid, id, name)| {
            let (nanos, memory) = *spent.get(&pid)?;
            let old = before.and_then(|b| b.apps.get(&pid)).copied();
            let share = old.filter(|_| seconds > 0.2).map_or(0.0, |o| nanos.saturating_sub(o) as f64 / 1e9 / seconds);
            Some(BusyApp { id, name, cpu: share, memory })
        })
        .collect();
    apps.sort_by(|a, b| b.cpu.total_cmp(&a.cpu).then(b.memory.cmp(&a.memory)));
    apps.truncate(3);
    *last = Some(now);
    // Apple's chips give no temperature away; how hard the system has to hold back is public.
    let heat = match NSProcessInfo::processInfo().thermalState() {
        NSProcessInfoThermalState::Nominal => 0,
        NSProcessInfoThermalState::Fair => 1,
        NSProcessInfoThermalState::Serious => 2,
        _ => 3,
    };
    Some(Load { cpu, memory_used: used, memory_total: total, down, up, heat, apps })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_make_sense_and_follow_real_work() {
        load().unwrap();
        // Keeps one core busy, which must show.
        let t = Instant::now();
        let mut x = 1u64;
        while t.elapsed().as_millis() < 600 {
            x = x.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        }
        assert_ne!(x, 0);
        let l = load().unwrap();
        assert!(l.cpu > 0.02 && l.cpu <= 1.0, "{l:?}");
        assert!(l.memory_total >= 4 << 30 && l.memory_used > l.memory_total / 20 && l.memory_used < l.memory_total);
        assert!(l.heat <= 3 && l.down >= 0.0 && l.apps.len() <= 3);
        let me = process(std::process::id().cast_signed()).unwrap();
        assert!(me.0 > 500_000_000 && me.0 < 60_000_000_000 && me.1 > 1 << 20, "{me:?}");
    }
}
