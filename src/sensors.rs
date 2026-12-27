//! Live readings through Windows performance counters (no kernel driver needed).
//! Energy Meter = Intel RAPL: package, CPU cores (PP0), graphics (PP1), in milliwatts.
use windows::Win32::System::Performance::*;
use windows::core::PCWSTR;

#[derive(Default, Clone, Copy)]
pub struct Reading {
    pub pkg_w: f64,
    pub cpu_w: f64,
    pub gpu_w: f64,
    pub temp_c: f64,
    pub gpu_util: f64,
    pub cpu_util: f64,
    /// the busiest single core, % (a game's main thread shows here)
    pub core_max: f64,
    /// % Passive Limit of the CPU thermal zone: 100 = not slowed down by heat
    pub passive: f64,
    /// memory in GB: used, total, and what the Arc graphics took from it
    pub ram_used: f64,
    pub ram_total: f64,
    pub gpu_mem: f64,
}

pub struct Sensors {
    q: PDH_HQUERY,
    pkg: PDH_HCOUNTER,
    pp0: PDH_HCOUNTER,
    pp1: PDH_HCOUNTER,
    temp: PDH_HCOUNTER,
    gpu3d: PDH_HCOUNTER,
    cpu: PDH_HCOUNTER,
    cores: PDH_HCOUNTER,
    passive: PDH_HCOUNTER,
    gpumem: PDH_HCOUNTER,
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

unsafe fn add(q: PDH_HQUERY, path: &str) -> PDH_HCOUNTER {
    let mut h = PDH_HCOUNTER::default();
    let p = wide(path);
    let _ = unsafe { PdhAddEnglishCounterW(q, PCWSTR(p.as_ptr()), 0, &mut h) };
    h
}

unsafe fn value(h: PDH_HCOUNTER) -> f64 {
    if h.0.is_null() {
        return 0.0;
    }
    let mut v = PDH_FMT_COUNTERVALUE::default();
    let r = unsafe { PdhGetFormattedCounterValue(h, PDH_FMT_DOUBLE, None, &mut v) };
    if r == 0 { unsafe { v.Anonymous.doubleValue } } else { 0.0 }
}

/// Sum of a wildcard counter (e.g. all 3D engines).
unsafe fn sum_array(h: PDH_HCOUNTER) -> f64 {
    if h.0.is_null() {
        return 0.0;
    }
    let mut size = 0u32;
    let mut count = 0u32;
    let _ = unsafe { PdhGetFormattedCounterArrayW(h, PDH_FMT_DOUBLE, &mut size, &mut count, None) };
    if size == 0 {
        return 0.0;
    }
    let mut buf = vec![0u8; size as usize];
    let items = buf.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W;
    let r = unsafe { PdhGetFormattedCounterArrayW(h, PDH_FMT_DOUBLE, &mut size, &mut count, Some(items)) };
    if r != 0 {
        return 0.0;
    }
    let mut s = 0.0;
    for i in 0..count as usize {
        s += unsafe { (*items.add(i)).FmtValue.Anonymous.doubleValue };
    }
    s
}

/// Highest value among single cores of a wildcard counter (instances like "0,5"; totals skipped).
unsafe fn max_core(h: PDH_HCOUNTER) -> f64 {
    if h.0.is_null() {
        return 0.0;
    }
    let mut size = 0u32;
    let mut count = 0u32;
    let _ = unsafe { PdhGetFormattedCounterArrayW(h, PDH_FMT_DOUBLE, &mut size, &mut count, None) };
    if size == 0 {
        return 0.0;
    }
    let mut buf = vec![0u8; size as usize];
    let items = buf.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W;
    let r = unsafe { PdhGetFormattedCounterArrayW(h, PDH_FMT_DOUBLE, &mut size, &mut count, Some(items)) };
    if r != 0 {
        return 0.0;
    }
    let mut m: f64 = 0.0;
    for i in 0..count as usize {
        let it = unsafe { &*items.add(i) };
        let name = unsafe { it.szName.to_string() }.unwrap_or_default();
        if name.contains("_Total") {
            continue;
        }
        m = m.max(unsafe { it.FmtValue.Anonymous.doubleValue });
    }
    m
}

impl Sensors {
    pub fn new() -> Self {
        unsafe {
            let mut q = PDH_HQUERY::default();
            let _ = PdhOpenQueryW(None, 0, &mut q);
            let s = Sensors {
                pkg: add(q, r"\Energy Meter(RAPL_Package0_PKG)\Power"),
                pp0: add(q, r"\Energy Meter(RAPL_Package0_PP0)\Power"),
                pp1: add(q, r"\Energy Meter(RAPL_Package0_PP1)\Power"),
                temp: add(q, r"\Thermal Zone Information(\_TZ.THRM)\High Precision Temperature"),
                gpu3d: add(q, r"\GPU Engine(*engtype_3D)\Utilization Percentage"),
                cpu: add(q, r"\Processor Information(_Total)\% Processor Utility"),
                cores: add(q, r"\Processor Information(*)\% Processor Utility"),
                passive: add(q, r"\Thermal Zone Information(\_TZ.THRM)\% Passive Limit"),
                gpumem: add(q, r"\GPU Adapter Memory(*)\Shared Usage"),
                q,
            };
            let _ = PdhCollectQueryData(q);
            s
        }
    }

    pub fn read(&self) -> Reading {
        const GB: f64 = 1024.0 * 1024.0 * 1024.0;
        let mut m = windows::Win32::System::SystemInformation::MEMORYSTATUSEX {
            dwLength: std::mem::size_of::<windows::Win32::System::SystemInformation::MEMORYSTATUSEX>() as u32,
            ..Default::default()
        };
        let mem_ok = unsafe { windows::Win32::System::SystemInformation::GlobalMemoryStatusEx(&mut m) }.is_ok();
        unsafe {
            let _ = PdhCollectQueryData(self.q);
            Reading {
                ram_total: if mem_ok { m.ullTotalPhys as f64 / GB } else { 0.0 },
                ram_used: if mem_ok { m.ullTotalPhys.saturating_sub(m.ullAvailPhys) as f64 / GB } else { 0.0 },
                gpu_mem: sum_array(self.gpumem) / GB,
                pkg_w: value(self.pkg) / 1000.0,
                cpu_w: value(self.pp0) / 1000.0,
                gpu_w: value(self.pp1) / 1000.0,
                // tenths of Kelvin
                temp_c: { let t = value(self.temp); if t > 0.0 { t / 10.0 - 273.15 } else { 0.0 } },
                gpu_util: sum_array(self.gpu3d).min(100.0),
                cpu_util: value(self.cpu).min(100.0),
                core_max: max_core(self.cores).min(100.0),
                passive: { let v = value(self.passive); if v > 0.0 { v } else { 100.0 } },
            }
        }
    }
}
