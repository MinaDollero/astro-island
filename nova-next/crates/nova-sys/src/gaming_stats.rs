//! Gaming strip numbers that Windows does not publish itself: CPU and GPU temperature from
//! LibreHardwareMonitor's WMI namespace, and GPU utilisation from PDH performance counters.
//!
//! Temperatures: LibreHardwareMonitor (LHM) publishes `root\LibreHardwareMonitor` while it
//! runs; there is no other unprivileged source for a CPU or GPU temperature on Windows. One
//! probe of the namespace yields both ([`lhm_temps`]), each with three outcomes kept apart so
//! the UI can say the right thing:
//!   * [`Lhm::NotInstalled`] - connecting to the namespace failed. That covers LHM not being
//!     installed AND installed but not running (the namespace only exists while it runs), plus
//!     a broken/stopped WMI service; the API cannot tell those apart, so UI copy should say
//!     "install / run LibreHardwareMonitor", not just "not installed". Both temperatures
//!     report this together: it is a property of the probe, not of either sensor.
//!   * [`Lhm::Offline`] - the namespace connected (or COM/the locator/query itself failed) but
//!     no usable temperature row for that part came back: LHM running with no such sensor
//!     (e.g. a CPU temperature but no GPU one), sensors not ready yet, only board/drive
//!     temperatures, implausible values, or the query timed out.
//!   * [`Lhm::Value`] - degrees Celsius.
//!
//! GPU: `\GPU Engine(*)\Utilization Percentage` (English counter names, so it works on any
//! Windows display language), summed over the 3D engine instances and capped at 100. The PDH
//! query is kept in thread-local state because utilisation is measured between two samples:
//! the first call on a thread only primes the counter and returns `None`, later calls return
//! the utilisation since the previous call on that same thread. Call it from one thread at a
//! steady cadence (the island's tick is fine); calling from a fresh thread each time would
//! prime forever and always return `None`.

use std::{
    cell::RefCell,
    time::{Duration, Instant},
};

use windows::{
    core::{BSTR, PCWSTR},
    Win32::{
        Foundation::RPC_E_CHANGED_MODE,
        System::{
            Com::{
                CoCreateInstance, CoInitializeEx, CoSetProxyBlanket, CoTaskMemFree, CoUninitialize,
                CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, EOAC_NONE, RPC_C_AUTHN_LEVEL_CALL,
                RPC_C_IMP_LEVEL_IMPERSONATE,
            },
            Performance::{
                PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData,
                PdhGetFormattedCounterArrayW, PdhOpenQueryW, PDH_CSTATUS_NEW_DATA,
                PDH_CSTATUS_VALID_DATA, PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE, PDH_HCOUNTER,
                PDH_HQUERY, PDH_MORE_DATA,
            },
            Variant::{VariantClear, VariantToDouble, VariantToStringAlloc, VARIANT},
            Wmi::{
                IWbemClassObject, IWbemLocator, WbemLocator, WBEM_FLAG_FORWARD_ONLY,
                WBEM_FLAG_RETURN_IMMEDIATELY, WBEM_S_FALSE, WBEM_S_TIMEDOUT,
            },
        },
    },
};

/// One temperature from LibreHardwareMonitor; see the module docs for what each case means.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Lhm {
    NotInstalled,
    Offline,
    /// Degrees Celsius.
    Value(f32),
}

/// Both temperatures from one probe of the LHM namespace.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Temps {
    pub cpu: Lhm,
    pub gpu: Lhm,
}

/// One row of LHM's `Sensor` class (only the columns the query selects). `parent` is the
/// owning hardware's identifier (e.g. `/amdcpu/0`, `/gpu-nvidia/0`), empty when LHM does
/// not report one; it tells a GPU sensor from a CPU one when the name alone would not.
struct SensorRow {
    name: String,
    kind: String,
    value: f32,
    parent: String,
}

/// What one probe of the LHM namespace established, before it is mapped onto [`Lhm`].
enum Probe {
    /// `ConnectServer(root\LibreHardwareMonitor)` failed.
    ConnectFailed,
    /// COM, the WMI locator, or the query itself failed: no verdict on LHM either way.
    Unavailable,
    /// The query ran; these are the rows it returned (possibly none, possibly partial if
    /// enumeration timed out or errored part-way - what was read is still classified).
    Rows(Vec<SensorRow>),
}

/// Pure mapping from a probe outcome to the public result. A failed connect or query
/// settles both temperatures the same way; only a row set can split them (one part has a
/// sensor LHM reports, the other does not).
fn classify(probe: Probe) -> Temps {
    match probe {
        Probe::ConnectFailed => Temps {
            cpu: Lhm::NotInstalled,
            gpu: Lhm::NotInstalled,
        },
        Probe::Unavailable => Temps {
            cpu: Lhm::Offline,
            gpu: Lhm::Offline,
        },
        Probe::Rows(rows) => Temps {
            cpu: pick_cpu_temp(&rows).map_or(Lhm::Offline, Lhm::Value),
            gpu: pick_gpu_temp(&rows).map_or(Lhm::Offline, Lhm::Value),
        },
    }
}

/// The temperature rows either pick may use: `(lowercased name, lowercased parent, °C)`.
/// Non-temperature rows, `Distance to TjMax`-style deltas, and implausible values (LHM
/// reports 0 for a dead sensor) are dropped here, once, for both picks.
fn usable_temps(rows: &[SensorRow]) -> Vec<(String, String, f32)> {
    rows.iter()
        .filter(|r| r.kind.eq_ignore_ascii_case("Temperature"))
        .filter(|r| r.value.is_finite() && r.value > 0.0 && r.value <= 125.0)
        .map(|r| (r.name.to_lowercase(), r.parent.to_lowercase(), r.value))
        .filter(|(name, _, _)| !name.contains("distance") && !name.contains("tjmax"))
        .collect()
}

/// A row belongs to the GPU when its name says so (`GPU Core`, `GPU Hot Spot`, `GPU Memory
/// Junction` - the last two are GPU-only sensors even without the prefix) or its parent
/// hardware is a GPU (`/gpu-nvidia/0`, `/atigpu/0`, ...), whatever the sensor is called.
fn is_gpu_sensor(name: &str, parent: &str) -> bool {
    parent.contains("gpu")
        || name.contains("gpu")
        || name.contains("hot spot")
        || name.contains("hotspot")
        || name.contains("memory junction")
}

/// Pick the CPU temperature out of LHM temperature rows, in this order (first tier with a
/// plausible value wins; within a tier the hottest sensor wins, e.g. two sockets):
///   1. `CPU Package` (Intel package sensor)
///   2. `... Tctl/Tdie` (AMD combined control/die sensor, e.g. `Core (Tctl/Tdie)`)
///   3. `... Tdie` (AMD die temperature; per-CCD `CPU CCDn (Tdie)` is tier 5, not here)
///   4. `... Tctl` (AMD control temperature, may carry an offset - hence below Tdie)
///   5. `CPU CCDn (Tdie)` (hottest CCD)
///   6. `Core Max` (hottest core)
///   7. `Core Average`
///   8. the average of the per-core sensors (`CPU Core #1`, `P-Core #1`, ...)
///   9. any other sensor whose name mentions the CPU
/// GPU rows are excluded first, by name or parent ([`is_gpu_sensor`]), so `GPU Core` can
/// never be read as a CPU core; a GPU-only row set therefore yields `None`.
fn pick_cpu_temp(rows: &[SensorRow]) -> Option<f32> {
    let usable: Vec<(String, f32)> = usable_temps(rows)
        .into_iter()
        .filter(|(name, parent, _)| !is_gpu_sensor(name, parent))
        .map(|(name, _, v)| (name, v))
        .collect();

    let tiers: &[fn(&str) -> bool] = &[
        |n| n.contains("cpu package"),
        |n| n.contains("tctl/tdie"),
        |n| n.contains("tdie") && !n.contains("ccd"),
        |n| n.contains("tctl"),
        |n| n.contains("ccd") && n.contains("tdie"),
        |n| n.contains("core max"),
        |n| n.contains("core average"),
    ];
    for tier in tiers {
        if let Some(v) = usable
            .iter()
            .filter(|(name, _)| tier(name))
            .map(|(_, v)| *v)
            .reduce(f32::max)
        {
            return Some(v);
        }
    }

    let cores: Vec<f32> = usable
        .iter()
        .filter(|(name, _)| is_per_core(name))
        .map(|(_, v)| *v)
        .collect();
    if !cores.is_empty() {
        return Some(cores.iter().sum::<f32>() / cores.len() as f32);
    }

    usable
        .iter()
        .filter(|(name, _)| name.contains("cpu"))
        .map(|(_, v)| *v)
        .reduce(f32::max)
}

/// Pick the GPU temperature out of LHM temperature rows, in this order (first tier with a
/// plausible value wins; within a tier the hottest sensor wins, e.g. two GPUs):
///   1. `GPU Core` (the headline die temperature every vendor reports)
///   2. `GPU Hot Spot` (hottest point on the die; runs well above Core, so only a fallback)
///   3. `GPU Memory Junction` (VRAM; hotter still, last of the named sensors)
///   4. any other sensor whose name mentions the GPU
///   5. any temperature sensor owned by GPU hardware, whatever it is called
/// Only GPU rows ([`is_gpu_sensor`]) are considered, so a CPU/board/drive temperature can
/// never be read as the GPU's; a row set with no GPU sensor yields `None`, never a guess.
fn pick_gpu_temp(rows: &[SensorRow]) -> Option<f32> {
    let usable: Vec<(String, String, f32)> = usable_temps(rows)
        .into_iter()
        .filter(|(name, parent, _)| is_gpu_sensor(name, parent))
        .collect();

    let tiers: &[fn(&str, &str) -> bool] = &[
        |n, _| n.contains("gpu core"),
        |n, _| n.contains("hot spot") || n.contains("hotspot"),
        |n, _| n.contains("memory junction"),
        |n, _| n.contains("gpu"),
        |_, p| p.contains("gpu"),
    ];
    for tier in tiers {
        if let Some(v) = usable
            .iter()
            .filter(|(name, parent, _)| tier(name, parent))
            .map(|(_, _, v)| *v)
            .reduce(f32::max)
        {
            return Some(v);
        }
    }
    None
}

/// `cpu core #1`, `p-core #2`, `core 3` - but not `core max` / `core average`.
fn is_per_core(name: &str) -> bool {
    if name.contains("core #") || name.contains("core#") {
        return true;
    }
    match name.find("core ") {
        Some(i) => name[i + "core ".len()..]
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_digit()),
        None => false,
    }
}

/// Balances one `CoInitializeEx` on the calling thread. COM is initialised per call (the
/// caller may be any thread); `S_FALSE` (already initialised) is balanced the same way, and
/// `RPC_E_CHANGED_MODE` means the thread is already in an STA, which WMI works from, so the
/// probe proceeds without uninitialising someone else's apartment.
struct ComGuard {
    uninit: bool,
}

impl ComGuard {
    fn init() -> Option<Self> {
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        if hr.is_ok() {
            Some(Self { uninit: true })
        } else if hr == RPC_E_CHANGED_MODE {
            Some(Self { uninit: false })
        } else {
            None
        }
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.uninit {
            unsafe { CoUninitialize() };
        }
    }
}

/// CPU and GPU temperature from one probe of LibreHardwareMonitor's WMI namespace; see the
/// module docs. Blocking:
/// the namespace connect has no short timeout to set (WMI offers none), and enumeration is
/// bounded by a per-batch timeout plus an overall deadline, but a wedged WMI service can
/// still stall the connect - call it off the UI thread, at strip cadence, not per frame.
/// No `CoInitializeSecurity`: that is process-wide and once-only, and this app deliberately
/// sets security per connection instead (see brightness.rs), so WebView2 is unaffected.
pub fn lhm_temps() -> Temps {
    let Some(_com) = ComGuard::init() else {
        return Temps {
            cpu: Lhm::Offline,
            gpu: Lhm::Offline,
        };
    };
    // probe_lhm's COM objects are dropped inside it, before the guard uninitialises COM.
    classify(probe_lhm())
}

fn probe_lhm() -> Probe {
    let loc: IWbemLocator =
        match unsafe { CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER) } {
            Ok(loc) => loc,
            Err(_) => return Probe::Unavailable,
        };
    let svc = match unsafe {
        loc.ConnectServer(
            &BSTR::from(r"root\LibreHardwareMonitor"),
            &BSTR::new(),
            &BSTR::new(),
            &BSTR::new(),
            0,
            &BSTR::new(),
            None,
        )
    } {
        Ok(svc) => svc,
        Err(_) => return Probe::ConnectFailed,
    };
    // Best effort, same blanket as brightness.rs (10 = RPC_C_AUTHN_WINNT, 0 = RPC_C_AUTHZ_NONE;
    // neither has a constant in the windows crate's Com module). If it fails the query below
    // is still tried - its result is the verdict, not the blanket's.
    let _ = unsafe {
        CoSetProxyBlanket(
            &svc,
            10,
            0,
            PCWSTR::null(),
            RPC_C_AUTHN_LEVEL_CALL,
            RPC_C_IMP_LEVEL_IMPERSONATE,
            None,
            EOAC_NONE,
        )
    };
    let en = match unsafe {
        svc.ExecQuery(
            &BSTR::from("WQL"),
            &BSTR::from(
                "SELECT Name, SensorType, Value, Parent FROM Sensor WHERE SensorType = 'Temperature'",
            ),
            WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
            None,
        )
    } {
        Ok(en) => en,
        Err(_) => return Probe::Unavailable,
    };

    // Semisynchronous enumeration: each Next waits at most 2 s, the whole read at most ~5 s,
    // and at most 512 rows are kept (LHM has far fewer temperature sensors than that).
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut rows = Vec::new();
    loop {
        let mut objs: [Option<IWbemClassObject>; 32] = std::array::from_fn(|_| None);
        let mut n = 0u32;
        let hr = unsafe { en.Next(2000, &mut objs, &mut n) };
        for obj in objs.iter_mut().take(n as usize) {
            if let Some(obj) = obj.take() {
                if let Some(row) = read_row(&obj) {
                    rows.push(row);
                }
            }
        }
        if rows.len() >= 512 {
            break;
        }
        if hr.0 == WBEM_S_TIMEDOUT.0 {
            if Instant::now() >= deadline {
                break;
            }
            continue;
        }
        // WBEM_S_FALSE: fewer objects than asked for, enumeration is done. An error part-way
        // keeps the rows already read; with none read, Rows(empty) classifies as Offline.
        if hr.is_err() || hr.0 == WBEM_S_FALSE.0 || n == 0 || Instant::now() >= deadline {
            break;
        }
    }
    Probe::Rows(rows)
}

fn read_row(obj: &IWbemClassObject) -> Option<SensorRow> {
    let name = get_string(obj, windows::core::w!("Name"))?;
    // The query already filters on SensorType; a missing/unreadable one is treated as
    // Temperature rather than dropping a row the provider chose to return.
    let kind = get_string(obj, windows::core::w!("SensorType"))
        .unwrap_or_else(|| "Temperature".to_string());
    let value = get_double(obj, windows::core::w!("Value"))? as f32;
    // Parent only disambiguates CPU from GPU; a missing one leaves the name to decide,
    // so it never drops a row the way a missing Name/Value does.
    let parent = get_string(obj, windows::core::w!("Parent")).unwrap_or_default();
    Some(SensorRow {
        name,
        kind,
        value,
        parent,
    })
}

fn get_string(obj: &IWbemClassObject, name: PCWSTR) -> Option<String> {
    unsafe {
        let mut v = VARIANT::default();
        obj.Get(name, 0, &mut v, None, None).ok()?;
        let s = VariantToStringAlloc(&v).ok().map(|p| {
            let s = p.to_string().unwrap_or_default();
            CoTaskMemFree(Some(p.0 as _));
            s
        });
        let _ = VariantClear(&mut v);
        s.filter(|s| !s.is_empty())
    }
}

fn get_double(obj: &IWbemClassObject, name: PCWSTR) -> Option<f64> {
    unsafe {
        let mut v = VARIANT::default();
        obj.Get(name, 0, &mut v, None, None).ok()?;
        // VT_NULL (a sensor with no current value) and non-numeric variants fail here.
        let n = VariantToDouble(&v).ok();
        let _ = VariantClear(&mut v);
        n
    }
}

/// Sum PDH GPU-engine utilisation items into one percentage: the `engtype_3D` instances
/// summed (that is the engine games load; summing copy/video engines in would double-count),
/// capped at 100 - per-process instances of one engine, and several GPUs, can sum past it.
/// If no 3D instance is present (odd driver/engine naming) all instances are summed instead
/// of reporting nothing. `None` when there is no usable item at all; `Some(0)` is a real
/// idle reading, not an error.
fn sum_gpu_percent(items: &[(String, f64)]) -> Option<u32> {
    let usable: Vec<&(String, f64)> = items
        .iter()
        .filter(|(_, v)| v.is_finite() && *v >= 0.0)
        .collect();
    if usable.is_empty() {
        return None;
    }
    let d3: Vec<&(String, f64)> = usable
        .iter()
        .filter(|(name, _)| name.to_lowercase().contains("engtype_3d"))
        .copied()
        .collect();
    let chosen = if d3.is_empty() { &usable } else { &d3 };
    let sum: f64 = chosen.iter().map(|(_, v)| *v).sum();
    Some(sum.round().clamp(0.0, 100.0) as u32)
}

struct GpuQuery {
    query: PDH_HQUERY,
    counter: PDH_HCOUNTER,
}

impl Drop for GpuQuery {
    fn drop(&mut self) {
        unsafe { PdhCloseQuery(self.query) };
    }
}

enum GpuState {
    Ready(GpuQuery),
    /// Opening/priming failed at this instant; retried after a pause instead of hammering
    /// PDH on every tick on a machine with no GPU-engine counters.
    Failed(Instant),
}

thread_local! {
    static GPU: RefCell<Option<GpuState>> = RefCell::new(None);
}

/// GPU utilisation 0-100, or `None` when there is no reading yet (first call on this thread
/// primes the counter), the counters are unavailable, or a collect failed (the query is then
/// dropped and the next call re-primes, returning `None` once). See the module docs for the
/// thread/cadence contract.
pub fn gpu_percent() -> Option<u32> {
    GPU.with(|cell| {
        let mut slot = cell.borrow_mut();
        if let Some(GpuState::Failed(at)) = &*slot {
            if at.elapsed() < Duration::from_secs(30) {
                return None;
            }
        }
        if !matches!(&*slot, Some(GpuState::Ready(_))) {
            *slot = Some(match open_gpu() {
                Some(q) => GpuState::Ready(q),
                None => GpuState::Failed(Instant::now()),
            });
            return None;
        }
        let items = {
            let Some(GpuState::Ready(q)) = &*slot else {
                return None;
            };
            collect_gpu(q)
        };
        match items {
            Some(items) => sum_gpu_percent(&items),
            None => {
                // Driver reset / instances gone: drop the query so the next call re-opens
                // and re-primes instead of failing on a stale handle forever.
                *slot = None;
                None
            }
        }
    })
}

fn open_gpu() -> Option<GpuQuery> {
    unsafe {
        let mut query = PDH_HQUERY::default();
        if PdhOpenQueryW(PCWSTR::null(), 0, &mut query) != 0 {
            return None;
        }
        let mut counter = PDH_HCOUNTER::default();
        let added = PdhAddEnglishCounterW(
            query,
            windows::core::w!(r"\GPU Engine(*)\Utilization Percentage"),
            0,
            &mut counter,
        );
        // Prime: utilisation needs two samples, so collect once now and let the next call
        // measure against this. A failed prime (no instances yet, no such counter) is a
        // failed open, retried after the pause in gpu_percent.
        if added != 0 || PdhCollectQueryData(query) != 0 {
            PdhCloseQuery(query);
            return None;
        }
        Some(GpuQuery { query, counter })
    }
}

fn collect_gpu(q: &GpuQuery) -> Option<Vec<(String, f64)>> {
    unsafe {
        if PdhCollectQueryData(q.query) != 0 {
            return None;
        }
        // Instances come and go between the sizing call and the read, so allow a few
        // rounds of PDH_MORE_DATA with a bigger buffer.
        for _ in 0..3 {
            let (mut size, mut count) = (0u32, 0u32);
            let rc = PdhGetFormattedCounterArrayW(
                q.counter,
                PDH_FMT_DOUBLE,
                &mut size,
                &mut count,
                None,
            );
            if rc != PDH_MORE_DATA || size == 0 {
                return None;
            }
            // The buffer holds the item array followed by the instance name strings.
            // u64 words keep it 8-aligned for the item struct (a Vec<u8> would not).
            let mut buf = vec![0u64; (size as usize + 7) / 8];
            let rc = PdhGetFormattedCounterArrayW(
                q.counter,
                PDH_FMT_DOUBLE,
                &mut size,
                &mut count,
                Some(buf.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W),
            );
            if rc == PDH_MORE_DATA {
                continue;
            }
            if rc != 0 {
                return None;
            }
            let items = std::slice::from_raw_parts(
                buf.as_ptr() as *const PDH_FMT_COUNTERVALUE_ITEM_W,
                count as usize,
            );
            let mut out = Vec::with_capacity(count as usize);
            for item in items {
                let status = item.FmtValue.CStatus;
                if status != PDH_CSTATUS_VALID_DATA && status != PDH_CSTATUS_NEW_DATA {
                    continue;
                }
                let name = if item.szName.is_null() {
                    String::new()
                } else {
                    item.szName.to_string().unwrap_or_default()
                };
                out.push((name, item.FmtValue.Anonymous.doubleValue));
            }
            return Some(out);
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::{
        classify, pick_cpu_temp, pick_gpu_temp, sum_gpu_percent, Lhm, Probe, SensorRow, Temps,
    };

    fn row(name: &str, value: f32) -> SensorRow {
        SensorRow {
            name: name.to_string(),
            kind: "Temperature".to_string(),
            value,
            parent: String::new(),
        }
    }

    fn kind_row(name: &str, kind: &str, value: f32) -> SensorRow {
        SensorRow {
            kind: kind.to_string(),
            ..row(name, value)
        }
    }

    fn parent_row(name: &str, parent: &str, value: f32) -> SensorRow {
        SensorRow {
            parent: parent.to_string(),
            ..row(name, value)
        }
    }

    #[test]
    fn classify_maps_each_probe_outcome() {
        // A failed connect/query settles both temperatures together.
        assert_eq!(
            classify(Probe::ConnectFailed),
            Temps {
                cpu: Lhm::NotInstalled,
                gpu: Lhm::NotInstalled
            }
        );
        assert_eq!(
            classify(Probe::Unavailable),
            Temps {
                cpu: Lhm::Offline,
                gpu: Lhm::Offline
            }
        );
        assert_eq!(
            classify(Probe::Rows(vec![])),
            Temps {
                cpu: Lhm::Offline,
                gpu: Lhm::Offline
            }
        );
        // A row set can split them: one part reported, the other not.
        assert_eq!(
            classify(Probe::Rows(vec![row("GPU Core", 61.0)])),
            Temps {
                cpu: Lhm::Offline,
                gpu: Lhm::Value(61.0)
            },
            "a GPU temperature is not a CPU temperature"
        );
        assert_eq!(
            classify(Probe::Rows(vec![row("CPU Package", 71.0)])),
            Temps {
                cpu: Lhm::Value(71.0),
                gpu: Lhm::Offline
            },
            "a CPU temperature is not a GPU temperature"
        );
        assert_eq!(
            classify(Probe::Rows(vec![
                row("CPU Package", 71.0),
                row("GPU Core", 61.0),
            ])),
            Temps {
                cpu: Lhm::Value(71.0),
                gpu: Lhm::Value(61.0)
            }
        );
    }

    #[test]
    fn pick_prefers_package_then_amd_die_sensors() {
        let rows = vec![
            row("CPU Core #1", 80.0),
            row("Core Max", 82.0),
            row("CPU Package", 71.0),
        ];
        assert_eq!(pick_cpu_temp(&rows), Some(71.0));

        let rows = vec![row("CPU Tctl", 75.0), row("Core (Tctl/Tdie)", 68.0)];
        assert_eq!(pick_cpu_temp(&rows), Some(68.0));

        // Tdie is the real die temperature; Tctl may carry an offset.
        let rows = vec![row("CPU Tctl", 75.0), row("CPU Tdie", 65.0)];
        assert_eq!(pick_cpu_temp(&rows), Some(65.0));

        // Per-CCD sensors: hottest CCD, but a plain Tdie still beats them.
        let rows = vec![
            row("CPU CCD1 (Tdie)", 70.0),
            row("CPU CCD2 (Tdie)", 74.0),
            row("Core Max", 90.0),
        ];
        assert_eq!(pick_cpu_temp(&rows), Some(74.0));
        let rows = vec![row("CPU CCD1 (Tdie)", 70.0), row("CPU Tdie", 65.0)];
        assert_eq!(pick_cpu_temp(&rows), Some(65.0));
    }

    #[test]
    fn pick_falls_back_to_core_max_average_then_per_core_average() {
        let rows = vec![row("Core Average", 60.0), row("Core Max", 82.0)];
        assert_eq!(pick_cpu_temp(&rows), Some(82.0));

        let rows = vec![row("CPU Core #1", 80.0), row("Core Average", 60.0)];
        assert_eq!(pick_cpu_temp(&rows), Some(60.0));

        let rows = vec![
            row("CPU Core #1", 70.0),
            row("CPU Core #2", 80.0),
            row("GPU Core", 99.0),
        ];
        assert_eq!(pick_cpu_temp(&rows), Some(75.0));
    }

    #[test]
    fn pick_ignores_non_temperature_deltas_and_implausible_values() {
        let rows = vec![
            kind_row("CPU Package", "Load", 55.0),
            row("Distance to TjMax", 30.0),
            row("CPU Package", 0.0),
            row("CPU Core #1", f32::NAN),
            row("CPU Core #2", 200.0),
        ];
        assert_eq!(pick_cpu_temp(&rows), None);

        // A dead package sensor does not hide a live core sensor.
        let rows = vec![row("CPU Package", 0.0), row("Core Max", 66.0)];
        assert_eq!(pick_cpu_temp(&rows), Some(66.0));
    }

    #[test]
    fn pick_cpu_never_grabs_a_gpu_sensor() {
        // By name: none of the GPU sensors is a CPU core, however hot.
        let rows = vec![
            row("GPU Core", 99.0),
            row("GPU Hot Spot", 110.0),
            row("GPU Memory Junction", 104.0),
        ];
        assert_eq!(pick_cpu_temp(&rows), None);

        // By parent: a generically named sensor on GPU hardware is still the GPU's,
        // even when its name matches a CPU tier.
        let rows = vec![
            parent_row("Core Max", "/gpu-nvidia/0", 99.0),
            parent_row("CPU Core #1", "/atigpu/0", 98.0),
            row("Core Average", 60.0),
        ];
        assert_eq!(pick_cpu_temp(&rows), Some(60.0));
    }

    #[test]
    fn pick_gpu_prefers_core_then_hot_spot_then_memory_junction() {
        let rows = vec![
            row("GPU Memory Junction", 104.0),
            row("GPU Hot Spot", 92.0),
            row("GPU Core", 71.0),
        ];
        assert_eq!(pick_gpu_temp(&rows), Some(71.0), "Core is the headline");

        let rows = vec![row("GPU Memory Junction", 104.0), row("GPU Hot Spot", 92.0)];
        assert_eq!(pick_gpu_temp(&rows), Some(92.0));

        let rows = vec![row("GPU Memory Junction", 104.0)];
        assert_eq!(pick_gpu_temp(&rows), Some(104.0));

        // Two GPUs: the hottest Core wins.
        let rows = vec![
            parent_row("GPU Core", "/gpu-nvidia/0", 71.0),
            parent_row("GPU Core", "/gpu-nvidia/1", 78.0),
        ];
        assert_eq!(pick_gpu_temp(&rows), Some(78.0));
    }

    #[test]
    fn pick_gpu_falls_back_to_named_then_parent_owned_sensors() {
        let rows = vec![row("GPU Temperature", 65.0), row("CPU Package", 90.0)];
        assert_eq!(pick_gpu_temp(&rows), Some(65.0));

        // A generically named sensor is the GPU's only via its parent hardware.
        let rows = vec![
            parent_row("Temperature #1", "/gpu-intel/0", 63.0),
            parent_row("Temperature #2", "/lpc/nct6798d/0", 45.0),
        ];
        assert_eq!(pick_gpu_temp(&rows), Some(63.0));
    }

    #[test]
    fn pick_gpu_never_grabs_cpu_board_or_drive_sensors() {
        let rows = vec![
            parent_row("CPU Package", "/intelcpu/0", 71.0),
            parent_row("Core Max", "/amdcpu/0", 82.0),
            parent_row("Temperature #1", "/lpc/nct6798d/0", 45.0),
            parent_row("Temperature", "/nvme/0", 40.0),
        ];
        assert_eq!(pick_gpu_temp(&rows), None);
        assert_eq!(pick_gpu_temp(&[]), None);
    }

    #[test]
    fn pick_gpu_ignores_non_temperature_and_implausible_values() {
        let rows = vec![
            kind_row("GPU Core", "Load", 55.0),
            row("GPU Core", 0.0),
            row("GPU Hot Spot", f32::NAN),
            row("GPU Memory Junction", 200.0),
        ];
        assert_eq!(pick_gpu_temp(&rows), None);

        // A dead Core sensor does not hide a live Hot Spot.
        let rows = vec![row("GPU Core", 0.0), row("GPU Hot Spot", 88.0)];
        assert_eq!(pick_gpu_temp(&rows), Some(88.0));
    }

    fn item(name: &str, value: f64) -> (String, f64) {
        (name.to_string(), value)
    }

    #[test]
    fn gpu_sum_counts_3d_engines_only_and_caps_at_100() {
        let items = vec![
            item("pid_1_engtype_3D", 40.0),
            item("pid_2_engtype_3D", 35.0),
            item("pid_1_engtype_VideoDecode", 90.0),
            item("pid_1_engtype_Copy", 10.0),
        ];
        assert_eq!(sum_gpu_percent(&items), Some(75));

        let items = vec![
            item("pid_1_engtype_3D", 80.0),
            item("pid_2_engtype_3D", 55.0),
        ];
        assert_eq!(sum_gpu_percent(&items), Some(100));
    }

    #[test]
    fn gpu_sum_falls_back_to_all_engines_and_rounds() {
        let items = vec![
            item("pid_1_engtype_VideoDecode", 20.4),
            item("pid_1_engtype_Copy", 10.2),
        ];
        assert_eq!(sum_gpu_percent(&items), Some(31));
    }

    #[test]
    fn gpu_sum_none_without_usable_items_but_zero_is_a_reading() {
        assert_eq!(sum_gpu_percent(&[]), None);
        assert_eq!(
            sum_gpu_percent(&[item("pid_1_engtype_3D", f64::NAN), item("x", -1.0)]),
            None
        );
        assert_eq!(sum_gpu_percent(&[item("pid_1_engtype_3D", 0.0)]), Some(0));
    }
}
