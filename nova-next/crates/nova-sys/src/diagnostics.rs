//! EXPERIMENTAL diagnostics (Settings > Troubleshooting): the app's own resource check.
//! Self-contained on purpose — one flag below, this file, one router arm and the Settings
//! row are the whole feature, so removing it later touches nothing else.
//!
//! The check samples the app's process tree (this process plus its children, which is
//! where WebView2 lives) over a fixed 30-second window from a worker thread: process CPU
//! times and memory at the window's edges and every 5 s between. The sampler sleeps
//! between samples and its own thread CPU is measured and subtracted, so the act of
//! measuring is not counted in the number it reports.

use std::{
    collections::HashMap,
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use serde_json::{json, Value};

/// The one flag: false and the router refuses the check (the Settings row then only
/// reports it is off). Delete this file, its `pub mod`, the router arm and the row to
/// remove the feature entirely.
pub const DIAGNOSTICS_ENABLED: bool = true;

const WINDOW_SECS: u64 = 30;
const SAMPLE_EVERY_SECS: u64 = 5;

static RUNNING: AtomicBool = AtomicBool::new(false);

/// The three states that matter, as the Settings picker names them.
pub fn state_label(state: &str) -> Option<&'static str> {
    match state {
        "idle" => Some("Idle and collapsed"),
        "lyrics" => Some("Playing, with lyrics showing"),
        "browser" => Some("Maximized browser in front"),
        _ => None,
    }
}

#[derive(Clone, Copy, Default)]
struct Sample {
    /// Per-process CPU ticks (100 ns units, kernel + user) keyed by pid.
    cpu_ticks: u64,
    working_set: u64,
    private: u64,
    processes: usize,
}

/// CPU seconds from per-pid tick readings taken across the window. A process that
/// appears mid-window contributes from its first reading; one that exits contributes
/// up to its last. Pure, so the arithmetic is testable without Windows.
fn cpu_seconds(readings: &[HashMap<u32, u64>]) -> f64 {
    let mut last: HashMap<u32, u64> = HashMap::new();
    let mut ticks: u64 = 0;
    for reading in readings {
        for (pid, now) in reading {
            if let Some(before) = last.get(pid) {
                ticks += now.saturating_sub(*before);
            }
            last.insert(*pid, *now);
        }
    }
    ticks as f64 / 10_000_000.0
}

fn mb(bytes: u64) -> f64 {
    bytes as f64 / 1_048_576.0
}

struct Summary {
    cpu_secs: f64,
    sampler_secs: f64,
    wall_secs: f64,
    processors: u32,
    working_avg: u64,
    working_peak: u64,
    private_avg: u64,
    private_peak: u64,
    processes_max: usize,
    samples: usize,
}

fn summarise(
    samples: &[Sample],
    cpu_secs: f64,
    sampler_secs: f64,
    wall_secs: f64,
    processors: u32,
) -> Summary {
    let n = samples.len().max(1) as u64;
    Summary {
        // the sampler's own CPU is not the app's load being reported
        cpu_secs: (cpu_secs - sampler_secs).max(0.0),
        sampler_secs,
        wall_secs,
        processors: processors.max(1),
        working_avg: samples.iter().map(|s| s.working_set).sum::<u64>() / n,
        working_peak: samples.iter().map(|s| s.working_set).max().unwrap_or(0),
        private_avg: samples.iter().map(|s| s.private).sum::<u64>() / n,
        private_peak: samples.iter().map(|s| s.private).max().unwrap_or(0),
        processes_max: samples.iter().map(|s| s.processes).max().unwrap_or(0),
        samples: samples.len(),
    }
}

fn report_text(state: &str, version: &str, specs: &str, s: &Summary) -> String {
    let one_core = if s.wall_secs > 0.0 {
        s.cpu_secs / s.wall_secs * 100.0
    } else {
        0.0
    };
    format!(
        "Astro Island diagnostics (experimental)\n\
         ======================================\n\
         App version: {version}\n\
         State measured: {state}\n\
         {specs}\n\
         \n\
         Measurement: the app's process tree (the app plus its child processes,\n\
         where WebView2 runs) sampled from a worker thread over a fixed\n\
         {WINDOW_SECS}-second window — process CPU times and memory read at the\n\
         start, every {SAMPLE_EVERY_SECS} seconds, and at the end ({samples} samples).\n\
         The sampler slept between samples and its own CPU time ({sampler:.3} s)\n\
         was measured and subtracted, so measuring is not counted as load.\n\
         \n\
         CPU time used in the window: {cpu:.2} s over {wall:.1} s\n\
         CPU load: {one_core:.1}% of one core ({machine:.2}% of this {procs}-processor machine)\n\
         Memory, working set: {wavg:.0} MB average, {wpeak:.0} MB peak\n\
         Memory, private: {pavg:.0} MB average, {ppeak:.0} MB peak\n\
         Processes in the tree: up to {procs_max}\n",
        samples = s.samples,
        sampler = s.sampler_secs,
        cpu = s.cpu_secs,
        wall = s.wall_secs,
        machine = one_core / s.processors as f64,
        procs = s.processors,
        wavg = mb(s.working_avg),
        wpeak = mb(s.working_peak),
        pavg = mb(s.private_avg),
        ppeak = mb(s.private_peak),
        procs_max = s.processes_max,
    )
}

/// Run the check (blocking, ~30 s: worker threads only) and write the report into the
/// app's data folder. Answers { ok, report, path } or { ok: false, error }.
pub fn run(state: &str, version: &str, dir: &Path) -> Value {
    if !DIAGNOSTICS_ENABLED {
        return json!({ "ok": false, "error": "disabled" });
    }
    let Some(label) = state_label(state) else {
        return json!({ "ok": false, "error": "bad-state" });
    };
    if RUNNING.swap(true, Ordering::SeqCst) {
        return json!({ "ok": false, "error": "already-running" });
    }
    let out = run_inner(label, version, dir);
    RUNNING.store(false, Ordering::SeqCst);
    out
}

#[cfg(windows)]
fn run_inner(label: &str, version: &str, dir: &Path) -> Value {
    let sampler_start = win::thread_ticks();
    let started = Instant::now();
    let mut samples = Vec::new();
    let mut readings = Vec::new();
    loop {
        let (sample, ticks) = win::sample_tree();
        samples.push(sample);
        readings.push(ticks);
        if started.elapsed() >= Duration::from_secs(WINDOW_SECS) {
            break;
        }
        std::thread::sleep(Duration::from_secs(SAMPLE_EVERY_SECS));
    }
    let wall = started.elapsed().as_secs_f64();
    let sampler = (win::thread_ticks().saturating_sub(sampler_start)) as f64 / 10_000_000.0;
    let summary = summarise(
        &samples,
        cpu_seconds(&readings),
        sampler,
        wall,
        win::processors(),
    );
    let report = report_text(label, version, &win::specs(), &summary);
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let path = dir.join(format!("diagnostics-{stamp}.txt"));
    let written = std::fs::create_dir_all(dir)
        .and_then(|_| std::fs::write(&path, &report))
        .is_ok();
    json!({
        "ok": true,
        "report": report,
        "path": if written { path.to_string_lossy().into_owned() } else { String::new() },
    })
}

#[cfg(not(windows))]
fn run_inner(_label: &str, _version: &str, _dir: &Path) -> Value {
    json!({ "ok": false, "error": "windows-only" })
}

#[cfg(windows)]
mod win {
    use super::Sample;
    use std::collections::{HashMap, HashSet};

    use windows::{
        core::HSTRING,
        Win32::{
            Foundation::{CloseHandle, FILETIME, HANDLE},
            System::{
                Diagnostics::ToolHelp::{
                    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
                    TH32CS_SNAPPROCESS,
                },
                ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX},
                Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ},
                SystemInformation::{GetSystemInfo, OSVERSIONINFOW, SYSTEM_INFO},
                Threading::{
                    GetCurrentProcessId, GetCurrentThread, GetProcessTimes, GetThreadTimes,
                    OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_VM_READ,
                },
            },
        },
    };

    fn ticks(f: FILETIME) -> u64 {
        ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64
    }

    pub fn thread_ticks() -> u64 {
        let (mut c, mut e, mut k, mut u) = Default::default();
        unsafe {
            let _ = GetThreadTimes(GetCurrentThread(), &mut c, &mut e, &mut k, &mut u);
        }
        ticks(k) + ticks(u)
    }

    pub fn processors() -> u32 {
        let mut info = SYSTEM_INFO::default();
        unsafe { GetSystemInfo(&mut info) };
        info.dwNumberOfProcessors.max(1)
    }

    /// This process and every descendant (WebView2's helpers), by pid.
    fn tree_pids() -> Vec<u32> {
        let mut parent: HashMap<u32, u32> = HashMap::new();
        unsafe {
            let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
                return vec![GetCurrentProcessId()];
            };
            let mut e = PROCESSENTRY32W {
                dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
                ..Default::default()
            };
            let mut ok = Process32FirstW(snap, &mut e).is_ok();
            while ok {
                parent.insert(e.th32ProcessID, e.th32ParentProcessID);
                ok = Process32NextW(snap, &mut e).is_ok();
            }
            let _ = CloseHandle(HANDLE(snap.0));
        }
        let me = GetCurrentProcessId();
        let mut tree: HashSet<u32> = HashSet::from([me]);
        loop {
            let before = tree.len();
            for (pid, ppid) in &parent {
                if tree.contains(ppid) {
                    tree.insert(*pid);
                }
            }
            if tree.len() == before {
                break;
            }
        }
        tree.into_iter().collect()
    }

    /// One reading of the whole tree: summed memory, and CPU ticks kept per pid so a
    /// child that exits or restarts mid-window cannot make the total go backwards.
    pub fn sample_tree() -> (Sample, HashMap<u32, u64>) {
        let mut sample = Sample::default();
        let mut per_pid = HashMap::new();
        for pid in tree_pids() {
            let Ok(handle) = (unsafe {
                OpenProcess(
                    PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_VM_READ,
                    false,
                    pid,
                )
            }) else {
                continue;
            };
            let (mut c, mut e, mut k, mut u) = Default::default();
            if unsafe { GetProcessTimes(handle, &mut c, &mut e, &mut k, &mut u) }.is_ok() {
                per_pid.insert(pid, ticks(k) + ticks(u));
            }
            let mut mem = PROCESS_MEMORY_COUNTERS_EX {
                cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
                ..Default::default()
            };
            if unsafe { GetProcessMemoryInfo(handle, &mut mem as *mut _ as *mut _, mem.cb) }.is_ok()
            {
                sample.working_set += mem.WorkingSetSize as u64;
                sample.private += mem.PrivateUsage as u64;
            }
            sample.processes += 1;
            unsafe {
                let _ = CloseHandle(handle);
            }
        }
        sample.cpu_ticks = per_pid.values().sum();
        (sample, per_pid)
    }

    fn cpu_name() -> String {
        let mut buf = [0u16; 256];
        let mut size = (buf.len() * 2) as u32;
        let ok = unsafe {
            RegGetValueW(
                HKEY_LOCAL_MACHINE,
                &HSTRING::from(r"HARDWARE\DESCRIPTION\System\CentralProcessor\0"),
                &HSTRING::from("ProcessorNameString"),
                RRF_RT_REG_SZ,
                None,
                Some(buf.as_mut_ptr() as *mut _),
                Some(&mut size),
            )
        }
        .is_ok();
        if !ok {
            return "unknown".into();
        }
        String::from_utf16_lossy(&buf)
            .trim_end_matches('\0')
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    }

    pub fn specs() -> String {
        let mut v = OSVERSIONINFOW {
            dwOSVersionInfoSize: std::mem::size_of::<OSVERSIONINFOW>() as u32,
            ..Default::default()
        };
        unsafe {
            // RtlGetVersion tells the real Windows version (as in main::report)
            windows::core::link!("ntdll.dll" "system" fn RtlGetVersion(info: *mut OSVERSIONINFOW) -> i32);
            RtlGetVersion(&mut v);
        }
        let (total, free) = crate::sysinfo::memory();
        format!(
            "Machine: Windows {}.{}.{} · {} · {} logical processors · {:.0} GB RAM ({:.0} GB free)",
            v.dwMajorVersion,
            v.dwMinorVersion,
            v.dwBuildNumber,
            cpu_name(),
            processors(),
            total / 1e9,
            free / 1e9,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cpu_seconds_handles_children_coming_and_going() {
        // pid 1 runs the whole window (+30 s), pid 2 exits after the first sample
        // (+5 s), pid 3 appears mid-window (its first reading is a baseline, +5 s after)
        let readings = vec![
            HashMap::from([(1, 0), (2, 100_000_000)]),
            HashMap::from([(1, 150_000_000), (2, 150_000_000), (3, 900_000_000)]),
            HashMap::from([(1, 300_000_000), (3, 950_000_000)]),
        ];
        assert_eq!(cpu_seconds(&readings), 40.0);
        assert_eq!(cpu_seconds(&[]), 0.0);
    }

    #[test]
    fn summary_subtracts_the_sampler_and_averages_memory() {
        let samples = vec![
            Sample {
                cpu_ticks: 0,
                working_set: 100 * 1_048_576,
                private: 80 * 1_048_576,
                processes: 4,
            },
            Sample {
                cpu_ticks: 0,
                working_set: 300 * 1_048_576,
                private: 120 * 1_048_576,
                processes: 6,
            },
        ];
        let s = summarise(&samples, 3.0, 0.5, 30.0, 8);
        assert_eq!(s.cpu_secs, 2.5);
        assert_eq!(mb(s.working_avg), 200.0);
        assert_eq!(mb(s.working_peak), 300.0);
        assert_eq!(s.processes_max, 6);
        let text = report_text("Idle and collapsed", "1.8.7", "Machine: test", &s);
        assert!(text.contains("8.3% of one core"));
        assert!(text.contains("subtracted"));
    }

    #[test]
    fn states_are_the_three_that_matter() {
        assert!(state_label("idle").is_some());
        assert!(state_label("lyrics").is_some());
        assert!(state_label("browser").is_some());
        assert!(state_label("gaming").is_none());
    }
}
