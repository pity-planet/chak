//! How busy the computer is, for the widgets. Every question compares with the one before.

use ol_core::platform::{BusyApp, Load};
use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use std::time::Instant;
use windows::core::Owned;
use windows::Win32::Foundation::FILETIME;
use windows::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2, MIB_IF_TABLE2};
use windows::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::{
    GetProcessTimes, GetSystemTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
};

struct Before {
    at: Instant,
    idle: u64,
    all: u64,
    down: u64,
    up: u64,
    apps: HashMap<u32, u64>,
}
static BEFORE: Mutex<Option<Before>> = Mutex::new(None);

fn ticks(t: FILETIME) -> u64 {
    u64::from(t.dwHighDateTime) << 32 | u64::from(t.dwLowDateTime)
}
fn cpu() -> Option<(u64, u64)> {
    let (mut idle, mut kernel, mut user) = (FILETIME::default(), FILETIME::default(), FILETIME::default());
    // SAFETY: three outputs of ours.
    unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)) }.ok()?;
    // The time of the kernel counts what is idle as well.
    Some((ticks(idle), ticks(kernel) + ticks(user)))
}
fn network() -> (u64, u64) {
    let mut table: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
    // SAFETY: the system makes the table and takes it back; it has as many rows as it says.
    unsafe {
        if GetIfTable2(&mut table).is_err() || table.is_null() {
            return (0, 0);
        }
        let rows = std::slice::from_raw_parts((*table).Table.as_ptr(), (*table).NumEntries as usize);
        // Only what is hardware and connected: filters and tunnels count the same bytes again.
        let real = rows.iter().filter(|r| r.InterfaceAndOperStatusFlags._bitfield & 1 != 0 && r.OperStatus.0 == 1);
        let sum = real.fold((0, 0), |s, r| (s.0 + r.InOctets, s.1 + r.OutOctets));
        FreeMibTable(table.cast());
        sum
    }
}
/// The time a process has used, and its memory.
fn process(pid: u32) -> Option<(u64, u64)> {
    let mut t = [FILETIME::default(); 4];
    let mut m = PROCESS_MEMORY_COUNTERS::default();
    // SAFETY: a handle that may only ask, and outputs of the sizes given.
    unsafe {
        let p = Owned::new(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?);
        let [a, b, kernel, user] = &mut t;
        GetProcessTimes(*p, a, b, kernel, user).ok()?;
        K32GetProcessMemoryInfo(*p, &mut m, size_of_val(&m) as u32).ok().ok()?;
    }
    Some((ticks(t[2]) + ticks(t[3]), m.WorkingSetSize as u64))
}

pub fn load() -> Option<Load> {
    let (idle, all) = cpu()?;
    let mut memory = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    // SAFETY: a sized record.
    unsafe { GlobalMemoryStatusEx(&mut memory) }.ok()?;
    let (down, up) = network();
    let now = Instant::now();
    let mut times = HashMap::new();
    let mut busy: HashMap<String, BusyApp> = HashMap::new();
    let mut before = BEFORE.lock().unwrap_or_else(PoisonError::into_inner);
    let passed = before.as_ref().map_or(0.0, |b| now.duration_since(b.at).as_secs_f64());
    for w in crate::windows::list().unwrap_or_default() {
        let Some(pid) = crate::logic::Key::parse(&w.id).map(|k| k.1) else { continue };
        if times.contains_key(&pid) {
            continue;
        }
        let Some((time, size)) = process(pid) else { continue };
        times.insert(pid, time);
        let old = before.as_ref().and_then(|b| b.apps.get(&pid)).copied();
        let share = old.filter(|_| passed > 0.2).map_or(0.0, |o| time.saturating_sub(o) as f64 / 1e7 / passed);
        let app =
            busy.entry(w.app_id.clone()).or_insert(BusyApp { id: w.app_id, name: w.app_name, cpu: 0.0, memory: 0 });
        app.cpu += share;
        app.memory += size;
    }
    let mut apps: Vec<_> = busy.into_values().collect();
    apps.sort_by(|a, b| b.cpu.total_cmp(&a.cpu));
    apps.truncate(3);
    let rate = |now: u64, then: u64| if passed > 0.2 { now.saturating_sub(then) as f64 / passed } else { 0.0 };
    let answer = Load {
        cpu: before.as_ref().map_or(0.0, |b| {
            let (all, idle) = (all.saturating_sub(b.all), idle.saturating_sub(b.idle));
            if all == 0 {
                0.0
            } else {
                (1.0 - idle as f64 / all as f64).clamp(0.0, 1.0)
            }
        }),
        memory_used: memory.ullTotalPhys - memory.ullAvailPhys,
        memory_total: memory.ullTotalPhys,
        down: before.as_ref().map_or(0.0, |b| rate(down, b.down)),
        up: before.as_ref().map_or(0.0, |b| rate(up, b.up)),
        // Windows tells no ordinary app how warm the computer is.
        heat: 0,
        apps,
    };
    *before = Some(Before { at: now, idle, all, down, up, apps: times });
    Some(answer)
}
