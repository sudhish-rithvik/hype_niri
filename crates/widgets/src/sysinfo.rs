use std::{ffi::CString, fs, path::Path};

#[derive(Clone, Debug, Default)]
pub struct CpuSample {
    pub total: u64,
    pub idle: u64,
}

#[derive(Clone, Debug, Default)]
pub struct NetSample {
    pub rx_bytes: u64,
    pub tx_bytes: u64,
}

pub fn read_cpu_sample() -> Option<CpuSample> {
    let text = fs::read_to_string("/proc/stat").ok()?;
    let line = text.lines().next()?.strip_prefix("cpu ")?;
    let vals: Vec<u64> = line
        .split_whitespace()
        .filter_map(|s| s.parse::<u64>().ok())
        .collect();
    if vals.len() < 4 {
        return None;
    }
    let idle = vals[3] + vals.get(4).copied().unwrap_or(0);
    let total: u64 = vals.iter().sum();
    Some(CpuSample { total, idle })
}

pub fn cpu_percent(prev: &CpuSample, curr: &CpuSample) -> Option<f64> {
    let total_delta = curr.total.saturating_sub(prev.total);
    let idle_delta = curr.idle.saturating_sub(prev.idle);
    if total_delta == 0 {
        return None;
    }
    Some(((total_delta - idle_delta) as f64 / total_delta as f64) * 100.0)
}

pub fn read_cpu_temp() -> Option<f64> {
    let entries = fs::read_dir("/sys/class/thermal").ok()?;
    for entry in entries.flatten() {
        let p = entry.path();
        let kind = fs::read_to_string(p.join("type")).unwrap_or_default();
        if (kind.contains("x86_pkg_temp") || kind.contains("TCPU") || kind.contains("acpitz"))
            && let Ok(raw) = fs::read_to_string(p.join("temp"))
            && let Ok(milli) = raw.trim().parse::<f64>()
        {
            return Some(milli / 1000.0);
        }
    }
    None
}

pub fn read_memory() -> (f64, f64, f64) {
    let Ok(text) = fs::read_to_string("/proc/meminfo") else {
        return (0.0, 0.0, 0.0);
    };
    let mut total_kb = 0_f64;
    let mut avail_kb = 0_f64;
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("MemTotal:") {
            total_kb = rest.split_whitespace().next().and_then(|s| s.parse().ok()).unwrap_or(0.0);
        } else if let Some(rest) = line.strip_prefix("MemAvailable:") {
            avail_kb = rest.split_whitespace().next().and_then(|s| s.parse().ok()).unwrap_or(0.0);
        }
    }
    if total_kb <= 0.0 {
        return (0.0, 0.0, 0.0);
    }
    let used_kb = (total_kb - avail_kb).max(0.0);
    let div = 1024.0 * 1024.0;
    (used_kb / div, total_kb / div, (used_kb / total_kb) * 100.0)
}

pub fn read_battery() -> (Option<u8>, Option<String>, Option<u8>) {
    let Ok(entries) = fs::read_dir("/sys/class/power_supply") else {
        return (None, None, None);
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if !entry.file_name().to_string_lossy().starts_with("BAT") {
            continue;
        }
        let cap = fs::read_to_string(p.join("capacity"))
            .ok()
            .and_then(|s| s.trim().parse::<u8>().ok());
        let status = fs::read_to_string(p.join("status"))
            .ok()
            .map(|s| s.trim().to_string());
        let full = fs::read_to_string(p.join("energy_full"))
            .or_else(|_| fs::read_to_string(p.join("charge_full")))
            .ok()
            .and_then(|s| s.trim().parse::<f64>().ok());
        let design = fs::read_to_string(p.join("energy_full_design"))
            .or_else(|_| fs::read_to_string(p.join("charge_full_design")))
            .ok()
            .and_then(|s| s.trim().parse::<f64>().ok());
        let health = match (full, design) {
            (Some(f), Some(d)) if d > 0.0 => Some(((f / d) * 100.0).round().clamp(1.0, 100.0) as u8),
            _ => None,
        };
        return (cap, status, health);
    }
    (None, None, None)
}

pub fn read_net_sample() -> (bool, NetSample) {
    let Ok(text) = fs::read_to_string("/proc/net/dev") else {
        return (false, NetSample::default());
    };
    let mut rx = 0_u64;
    let mut tx = 0_u64;
    let mut up = false;
    for line in text.lines().skip(2) {
        let Some((iface, rest)) = line.split_once(':') else {
            continue;
        };
        let iface = iface.trim();
        if iface == "lo" {
            continue;
        }
        let oper = Path::new("/sys/class/net").join(iface).join("operstate");
        if fs::read_to_string(oper).is_ok_and(|s| s.trim() == "up") {
            up = true;
        }
        let cols: Vec<u64> = rest
            .split_whitespace()
            .filter_map(|s| s.parse::<u64>().ok())
            .collect();
        if cols.len() >= 9 {
            rx += cols[0];
            tx += cols[8];
        }
    }
    (up, NetSample { rx_bytes: rx, tx_bytes: tx })
}

pub fn read_storage_root() -> (f64, f64, f64, f64) {
    let c_path = CString::new("/").unwrap();
    let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
    let rc = unsafe { libc::statvfs(c_path.as_ptr(), &mut stat) };
    if rc != 0 || stat.f_blocks == 0 {
        return (0.0, 0.0, 0.0, 0.0);
    }
    let bsize = stat.f_frsize as f64;
    let total = (stat.f_blocks as f64 * bsize) / 1e9;
    let avail = (stat.f_bavail as f64 * bsize) / 1e9;
    let free = (stat.f_bfree as f64 * bsize) / 1e9;
    let used = (total - free).max(0.0);
    let pct = if total > 0.0 { (used / total) * 100.0 } else { 0.0 };
    (used, total, avail, pct)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn computes_cpu_percent_and_reads_memory_and_storage() {
        let a = CpuSample { total: 1000, idle: 800 };
        let b = CpuSample { total: 1200, idle: 900 };
        assert!((cpu_percent(&a, &b).unwrap() - 50.0).abs() < 0.01);
        let (_, mem_total, _) = read_memory();
        assert!(mem_total > 0.0);
        let (_, disk_total, _, _) = read_storage_root();
        assert!(disk_total > 0.0);
    }
}
