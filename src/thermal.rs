//! Temperature sensors (hwmon + thermal zones) and the fan curve math.

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum TempSource {
    #[default]
    Cpu,
    Gpu,
    /// The hotter of CPU and GPU.
    Max,
}

impl TempSource {
    pub const ALL: [TempSource; 3] = [TempSource::Cpu, TempSource::Gpu, TempSource::Max];
}

#[derive(Debug, Clone, PartialEq)]
pub struct Reading {
    pub celsius: f32,
    /// Human readable sensor name, e.g. `k10temp/Tctl`.
    pub sensor: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Temperatures {
    pub cpu: Option<Reading>,
    pub gpu: Option<Reading>,
}

impl Temperatures {
    pub fn pick(&self, source: TempSource) -> Option<&Reading> {
        match source {
            TempSource::Cpu => self.cpu.as_ref().or(self.gpu.as_ref()),
            TempSource::Gpu => self.gpu.as_ref().or(self.cpu.as_ref()),
            TempSource::Max => match (&self.cpu, &self.gpu) {
                (Some(c), Some(g)) => Some(if g.celsius > c.celsius { g } else { c }),
                (c, g) => c.as_ref().or(g.as_ref()),
            },
        }
    }
}

fn read_milli(path: &Path) -> Option<f32> {
    let v: f32 = fs::read_to_string(path).ok()?.trim().parse().ok()?;
    let c = v / 1000.0;
    (5.0..=125.0).contains(&c).then_some(c)
}

fn read_trim(path: &Path) -> Option<String> {
    fs::read_to_string(path).ok().map(|s| s.trim().to_string())
}

/// Returns `(label, celsius)` for every tempN_input of one hwmon device.
fn hwmon_temps(dir: &Path) -> Vec<(String, f32)> {
    let mut out = Vec::new();
    let Ok(entries) = fs::read_dir(dir) else { return out };
    let mut names: Vec<String> = entries
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter(|n| n.starts_with("temp") && n.ends_with("_input"))
        .collect();
    names.sort();
    for name in names {
        let Some(value) = read_milli(&dir.join(&name)) else { continue };
        let label = read_trim(&dir.join(name.replace("_input", "_label")))
            .unwrap_or_else(|| name.trim_end_matches("_input").to_string());
        out.push((label, value));
    }
    out
}

pub fn read_temperatures() -> Temperatures {
    read_temperatures_from(Path::new("/sys/class/hwmon"), Path::new("/sys/class/thermal"))
}

pub fn read_temperatures_from(hwmon_root: &Path, thermal_root: &Path) -> Temperatures {
    // Ranked CPU candidates: lower rank wins.
    let mut cpu: Option<(u8, Reading)> = None;
    let mut gpu: Option<Reading> = None;
    let mut offer_cpu = |rank: u8, sensor: String, celsius: f32| {
        if cpu.as_ref().is_none_or(|(r, _)| rank < *r) {
            cpu = Some((rank, Reading { celsius, sensor }));
        }
    };

    if let Ok(entries) = fs::read_dir(hwmon_root) {
        let mut dirs: Vec<_> = entries.filter_map(|e| e.ok().map(|e| e.path())).collect();
        dirs.sort();
        for dir in dirs {
            let Some(name) = read_trim(&dir.join("name")) else { continue };
            let temps = hwmon_temps(&dir);
            let find = |labels: &[&str]| {
                labels.iter().find_map(|l| temps.iter().find(|(lab, _)| lab == l)).cloned()
            };
            match name.as_str() {
                "k10temp" | "zenpower" => {
                    if let Some((l, v)) = find(&["Tctl", "Tdie"]).or_else(|| temps.first().cloned()) {
                        offer_cpu(0, format!("{name}/{l}"), v);
                    }
                }
                "coretemp" => {
                    let pkg = temps.iter().find(|(l, _)| l.starts_with("Package")).cloned();
                    if let Some((l, v)) = pkg.or_else(|| temps.first().cloned()) {
                        offer_cpu(0, format!("{name}/{l}"), v);
                    }
                }
                "cpu_thermal" | "cpu-thermal" => {
                    if let Some((l, v)) = temps.first().cloned() {
                        offer_cpu(2, format!("{name}/{l}"), v);
                    }
                }
                "amdgpu" | "nouveau" | "radeon" | "i915" | "xe" => {
                    if let Some((l, v)) = find(&["junction", "edge"]).or_else(|| temps.first().cloned()) {
                        let better = gpu.as_ref().is_none_or(|g| v > g.celsius);
                        if better {
                            gpu = Some(Reading { celsius: v, sensor: format!("{name}/{l}") });
                        }
                    }
                }
                _ => {}
            }
        }
    }

    // Thermal zones: same priority list as the original Python tool.
    if let Ok(entries) = fs::read_dir(thermal_root) {
        let mut best_any: Option<(String, f32)> = None;
        for e in entries.filter_map(|e| e.ok()) {
            let p = e.path();
            if !p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("thermal_zone")) {
                continue;
            }
            let (Some(kind), Some(v)) = (read_trim(&p.join("type")), read_milli(&p.join("temp"))) else {
                continue;
            };
            match kind.as_str() {
                "x86_pkg_temp" => offer_cpu(1, kind, v),
                "TCPU" | "TCPU_PCI" => offer_cpu(1, kind, v),
                _ => {
                    if best_any.as_ref().is_none_or(|(_, b)| v > *b) {
                        best_any = Some((kind, v));
                    }
                }
            }
        }
        if let Some((k, v)) = best_any {
            offer_cpu(5, k, v);
        }
    }

    // The NVIDIA driver exposes no hwmon. On hybrid laptops the discrete GPU
    // is the one under load, so prefer it whenever it is awake (asking a
    // runtime-suspended GPU would wake it up and waste power).
    if hwmon_root == Path::new("/sys/class/hwmon") && nvidia_awake() {
        if let Some(r) = nvidia_smi_temp() {
            gpu = Some(r);
        }
    }

    Temperatures { cpu: cpu.map(|(_, r)| r), gpu }
}

/// True if an NVIDIA display controller is present and not runtime-suspended.
fn nvidia_awake() -> bool {
    if !Path::new("/proc/driver/nvidia/version").exists() {
        return false;
    }
    let Ok(entries) = fs::read_dir("/sys/bus/pci/devices") else { return false };
    entries.filter_map(|e| e.ok()).any(|e| {
        let d = e.path();
        read_trim(&d.join("vendor")).as_deref() == Some("0x10de")
            && read_trim(&d.join("class")).is_some_and(|c| c.starts_with("0x03"))
            && read_trim(&d.join("power/runtime_status")).is_none_or(|s| s == "active")
    })
}

fn nvidia_smi_temp() -> Option<Reading> {
    let out = std::process::Command::new("nvidia-smi")
        .args(["--query-gpu=temperature.gpu", "--format=csv,noheader,nounits"])
        .output()
        .ok()?;
    let v: f32 = String::from_utf8_lossy(&out.stdout).lines().next()?.trim().parse().ok()?;
    Some(Reading { celsius: v, sensor: "nvidia-smi".into() })
}

// ───────────────────────────── fan curve ─────────────────────────────

pub type CurvePoint = [i32; 2]; // [°C, RPM]

pub const CURVE_MIN_POINTS: usize = 2;
pub const CURVE_MAX_POINTS: usize = 8;
pub const CURVE_TEMP_RANGE: (i32, i32) = (20, 100);
pub const PANIC_TEMP: f32 = 90.0;
pub const DEADBAND_RPM: i32 = 100;

pub fn default_curve() -> Vec<CurvePoint> {
    vec![[35, 1000], [45, 1400], [55, 2000], [65, 2700], [75, 3400], [85, 4000]]
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CurveError {
    PointCount,
    TempRange,
    RpmRange,
    NotIncreasing,
}

pub fn validate_curve(points: &[CurvePoint]) -> Result<(), CurveError> {
    if !(CURVE_MIN_POINTS..=CURVE_MAX_POINTS).contains(&points.len()) {
        return Err(CurveError::PointCount);
    }
    for [t, r] in points {
        if !(CURVE_TEMP_RANGE.0..=CURVE_TEMP_RANGE.1).contains(t) {
            return Err(CurveError::TempRange);
        }
        if !(1000..=4000).contains(r) {
            return Err(CurveError::RpmRange);
        }
    }
    if points.windows(2).any(|w| w[0][0] >= w[1][0]) {
        return Err(CurveError::NotIncreasing);
    }
    Ok(())
}

/// Linear interpolation between curve points, rounded to 50 RPM and clamped
/// to the ends of the curve.
pub fn interpolate_curve(points: &[CurvePoint], temperature: f32) -> i32 {
    let first = points[0];
    let last = points[points.len() - 1];
    if temperature <= first[0] as f32 {
        return first[1];
    }
    if temperature >= last[0] as f32 {
        return last[1];
    }
    for w in points.windows(2) {
        let ([lt, lr], [rt, rr]) = (w[0], w[1]);
        if (lt as f32) <= temperature && temperature <= rt as f32 {
            let ratio = (temperature - lt as f32) / (rt - lt) as f32;
            let value = lr as f32 + ratio * (rr - lr) as f32;
            return ((value / 50.0).round() * 50.0) as i32;
        }
    }
    last[1]
}

/// Exponential smoothing used by the automatic controller.
pub fn smooth(previous: Option<f32>, current: f32) -> f32 {
    match previous {
        None => current,
        Some(p) => p * 0.7 + current * 0.3,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn curve() -> Vec<CurvePoint> {
        vec![[35, 1000], [45, 1400], [55, 2000], [65, 2700]]
    }

    #[test]
    fn interpolates_and_rounds() {
        assert_eq!(interpolate_curve(&curve(), 50.0), 1700);
        assert_eq!(interpolate_curve(&curve(), 47.3), 1550);
    }

    #[test]
    fn clamps_to_curve_ends() {
        assert_eq!(interpolate_curve(&curve(), 20.0), 1000);
        assert_eq!(interpolate_curve(&curve(), 90.0), 2700);
    }

    #[test]
    fn validates() {
        assert!(validate_curve(&curve()).is_ok());
        assert_eq!(validate_curve(&[[45, 1400], [35, 1000]]), Err(CurveError::NotIncreasing));
        assert_eq!(validate_curve(&[[45, 1400]]), Err(CurveError::PointCount));
        assert_eq!(validate_curve(&[[10, 1400], [35, 1000]]), Err(CurveError::TempRange));
        assert_eq!(validate_curve(&[[30, 900], [35, 1000]]), Err(CurveError::RpmRange));
    }

    #[test]
    fn reads_fake_sysfs() {
        let dir = std::env::temp_dir().join(format!("bs3pro-test-{}", std::process::id()));
        let hw = dir.join("hwmon");
        let th = dir.join("thermal");
        let k = hw.join("hwmon0");
        let g = hw.join("hwmon1");
        let z = th.join("thermal_zone0");
        for d in [&k, &g, &z] {
            fs::create_dir_all(d).unwrap();
        }
        fs::write(k.join("name"), "k10temp\n").unwrap();
        fs::write(k.join("temp1_input"), "58000\n").unwrap();
        fs::write(k.join("temp1_label"), "Tctl\n").unwrap();
        fs::write(g.join("name"), "amdgpu\n").unwrap();
        fs::write(g.join("temp1_input"), "61000\n").unwrap();
        fs::write(g.join("temp1_label"), "edge\n").unwrap();
        fs::write(z.join("type"), "acpitz\n").unwrap();
        fs::write(z.join("temp"), "70000\n").unwrap();

        let t = read_temperatures_from(&hw, &th);
        let cpu = t.cpu.clone().unwrap();
        assert_eq!(cpu.sensor, "k10temp/Tctl");
        assert_eq!(cpu.celsius, 58.0);
        assert_eq!(t.gpu.clone().unwrap().celsius, 61.0);
        assert_eq!(t.pick(TempSource::Max).unwrap().celsius, 61.0);
        fs::remove_dir_all(dir).ok();
    }
}
