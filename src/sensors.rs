//! Hardware metrics read from sysfs/procfs (AMD CPU via k10temp + RAPL, AMD GPU via amdgpu).
//! Every value is optional: a missing or unreadable sensor yields `None`, never an error.

use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

#[derive(Clone, Debug, Default, Serialize)]
pub struct Metrics {
    pub cpu_temp: Option<f64>,
    pub cpu_usage: Option<f64>,
    pub cpu_mhz: Option<f64>,
    pub cpu_watt: Option<f64>,
    pub gpu_temp: Option<f64>,
    pub gpu_usage: Option<f64>,
    pub gpu_mhz: Option<f64>,
    pub gpu_watt: Option<f64>,
}

fn read_f64(p: &Path) -> Option<f64> {
    fs::read_to_string(p).ok()?.trim().parse().ok()
}

fn hwmon_by_name(name: &str) -> Option<PathBuf> {
    fs::read_dir("/sys/class/hwmon").ok()?.flatten().map(|e| e.path()).find(|p| {
        fs::read_to_string(p.join("name")).map(|n| n.trim() == name).unwrap_or(false)
    })
}

/// Find `<prefix>N_input` whose `<prefix>N_label` equals `label`.
fn labelled(dir: &Path, prefix: &str, label: &str) -> Option<PathBuf> {
    (1..=16).map(|i| dir.join(format!("{prefix}{i}_label"))).find_map(|l| {
        let ok = fs::read_to_string(&l).map(|s| s.trim() == label).unwrap_or(false);
        ok.then(|| PathBuf::from(l.to_string_lossy().replace("_label", "_input")))
    })
}

pub struct Sensors {
    k10temp: Option<PathBuf>,
    amdgpu: Option<PathBuf>,
    rapl: PathBuf,
    cpufreq: Vec<PathBuf>,
    last_stat: Option<(u64, u64)>,
    last_energy: Option<(u64, Instant)>,
    /// "edge" or "junction"
    pub gpu_temp_label: String,
}

impl Sensors {
    pub fn new() -> Self {
        let cpufreq = fs::read_dir("/sys/devices/system/cpu")
            .map(|d| {
                d.flatten()
                    .map(|e| e.path().join("cpufreq/scaling_cur_freq"))
                    .filter(|p| p.exists())
                    .collect()
            })
            .unwrap_or_default();
        Self {
            k10temp: hwmon_by_name("k10temp"),
            amdgpu: hwmon_by_name("amdgpu"),
            rapl: PathBuf::from("/sys/class/powercap/intel-rapl:0/energy_uj"),
            cpufreq,
            last_stat: None,
            last_energy: None,
            gpu_temp_label: "edge".into(),
        }
    }

    pub fn sample(&mut self) -> Metrics {
        let mut m = Metrics::default();

        if let Some(k) = &self.k10temp {
            m.cpu_temp = labelled(k, "temp", "Tctl").and_then(|p| read_f64(&p)).map(|v| v / 1000.0);
        }
        m.cpu_usage = self.cpu_usage();
        m.cpu_mhz = self
            .cpufreq
            .iter()
            .filter_map(|p| read_f64(p))
            .fold(None, |acc: Option<f64>, v| Some(acc.map_or(v, |a| a.max(v))))
            .map(|khz| khz / 1000.0);
        m.cpu_watt = self.cpu_watt();

        if let Some(g) = &self.amdgpu {
            m.gpu_temp = labelled(g, "temp", &self.gpu_temp_label)
                .and_then(|p| read_f64(&p))
                .map(|v| v / 1000.0);
            m.gpu_mhz = labelled(g, "freq", "sclk").and_then(|p| read_f64(&p)).map(|hz| hz / 1e6);
            m.gpu_watt = read_f64(&g.join("power1_average"))
                .or_else(|| read_f64(&g.join("power1_input")))
                .map(|uw| uw / 1e6);
            m.gpu_usage = read_f64(&g.join("device/gpu_busy_percent"));
        }
        m
    }

    fn cpu_usage(&mut self) -> Option<f64> {
        let stat = fs::read_to_string("/proc/stat").ok()?;
        let line = stat.lines().next()?;
        let v: Vec<u64> = line.split_whitespace().skip(1).filter_map(|x| x.parse().ok()).collect();
        let idle = v.get(3)? + v.get(4).unwrap_or(&0);
        let total: u64 = v.iter().take(8).sum();
        let prev = self.last_stat.replace((idle, total));
        let (pi, pt) = prev?;
        let dt = total.saturating_sub(pt);
        (dt > 0).then(|| 100.0 * (1.0 - idle.saturating_sub(pi) as f64 / dt as f64))
    }

    fn cpu_watt(&mut self) -> Option<f64> {
        let e = fs::read_to_string(&self.rapl).ok()?.trim().parse::<u64>().ok()?;
        let now = Instant::now();
        let prev = self.last_energy.replace((e, now));
        let (pe, pt) = prev?;
        let dt = now.duration_since(pt).as_secs_f64();
        // counter wraps: skip that sample
        (dt > 0.0 && e >= pe).then(|| (e - pe) as f64 / 1e6 / dt)
    }
}

impl Default for Sensors {
    fn default() -> Self {
        Self::new()
    }
}
