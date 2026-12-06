//! Turns settings + metrics into a wire frame for a given display model.

use crate::config::{Config, DigitColor, Effect, Mode, TempUnit};
use crate::model::{lf8, pa120, Model};
use crate::parse_color;
use crate::seg::Mask;
use crate::sensors::Metrics;
use serde::Serialize;

pub type Rgb = [u8; 3];

/// What the display currently shows (exposed to the GUI).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Showing {
    Cpu,
    Gpu,
    /// CPU and GPU at once (dual layouts).
    Both,
    Clock,
    Off,
}

pub struct Frame {
    pub wire: Vec<Rgb>,
    pub logical: Vec<Rgb>,
    pub showing: Showing,
}

fn lerp(a: Rgb, b: Rgb, t: f64) -> Rgb {
    let t = t.clamp(0.0, 1.0);
    [0, 1, 2].map(|i| (a[i] as f64 + (b[i] as f64 - a[i] as f64) * t).round() as u8)
}

fn hsv(h: f64, s: f64, v: f64) -> Rgb {
    let h = h.rem_euclid(1.0) * 6.0;
    let i = h.floor();
    let f = h - i;
    let (p, q, t) = (v * (1.0 - s), v * (1.0 - s * f), v * (1.0 - s * (1.0 - f)));
    let (r, g, b) = match i as u8 {
        0 => (v, t, p),
        1 => (q, v, p),
        2 => (p, v, t),
        3 => (p, q, v),
        4 => (t, p, v),
        _ => (v, p, q),
    };
    [r, g, b].map(|c| (c * 255.0).round() as u8)
}

fn col(s: &str) -> Rgb {
    parse_color(s).unwrap_or([255, 255, 255])
}

fn temp_display(c: Option<f64>, unit: TempUnit) -> Option<f64> {
    c.map(|c| match unit {
        TempUnit::C => c,
        TempUnit::F => c * 9.0 / 5.0 + 32.0,
    })
}

fn heat_color(cfg: &Config, temp: Option<f64>) -> Rgb {
    let heat = temp
        .map(|c| (c - cfg.temp_min) / (cfg.temp_max - cfg.temp_min))
        .unwrap_or(0.0)
        .clamp(0.0, 1.0);
    lerp(col(&cfg.cold_color), col(&cfg.hot_color), heat)
}

fn digit_color(cfg: &Config, temp: Option<f64>) -> Rgb {
    match cfg.digit_color_mode {
        DigitColor::Static => col(&cfg.digit_color),
        DigitColor::Temperature => heat_color(cfg, temp),
    }
}

/// `t` = seconds since start (drives effects and alternation), `hm` = local (hour, minute).
pub fn render(model: Model, cfg: &Config, met: &Metrics, t: f64, hm: (u32, u32)) -> Frame {
    let (logical, showing) = if model.dual() {
        render_dual(cfg, met, hm)
    } else {
        render_single(model, cfg, met, t, hm)
    };
    Frame { wire: model.to_wire(&logical), logical, showing }
}

/// LF8 / LF12: one source at a time (temperature, watts, MHz, usage) + optional decoration.
fn render_single(model: Model, cfg: &Config, met: &Metrics, t: f64, hm: (u32, u32)) -> (Vec<Rgb>, Showing) {
    let showing = match cfg.mode {
        Mode::Off => Showing::Off,
        Mode::Cpu => Showing::Cpu,
        Mode::Gpu => Showing::Gpu,
        Mode::Clock => Showing::Clock,
        Mode::Alternate => {
            if (t / cfg.alternate_secs as f64) as u64 % 2 == 0 {
                Showing::Cpu
            } else {
                Showing::Gpu
            }
        }
    };
    let n = model.logical_count();
    let mut logical = vec![[0u8; 3]; n];
    if showing == Showing::Off {
        return (logical, showing);
    }

    let (temp, watt, mhz, usage) = match showing {
        Showing::Gpu => (met.gpu_temp, met.gpu_watt, met.gpu_mhz, met.gpu_usage),
        _ => (met.cpu_temp, met.cpu_watt, met.cpu_mhz, met.cpu_usage),
    };

    let mut m = Mask::new(n);
    m.set(if cfg.temp_unit == TempUnit::C { lf8::CELSIUS } else { lf8::FAHRENHEIT });
    m.put_opt(temp_display(temp, cfg.temp_unit), &lf8::TEMP);
    if showing == Showing::Clock {
        m.put_text(&format!("{:02}{:02}", hm.0, hm.1), &lf8::MHZ_DIGITS);
        m.set(lf8::CPU);
    } else {
        m.set(if showing == Showing::Gpu { lf8::GPU } else { lf8::CPU });
        for i in [lf8::WATT, lf8::MHZ, lf8::PERCENT] {
            m.set(i);
        }
        m.put_opt(watt, &lf8::WATTS);
        m.put_opt(mhz, &lf8::MHZ_DIGITS);
        m.put_usage(usage, &lf8::USAGE, lf8::USAGE_PARTIAL);
    }

    let dc = digit_color(cfg, temp);
    for (i, on) in m.0.iter().enumerate() {
        if *on {
            logical[i] = dc;
        }
    }

    if model.has_decoration() {
        let heat = heat_color(cfg, temp);
        let len = lf8::DECORATION.len() as f64;
        let speed = cfg.effect_speed;
        for (k, i) in lf8::DECORATION.enumerate() {
            logical[i] = match cfg.decoration {
                Effect::Off => [0; 3],
                Effect::Static => col(&cfg.decoration_color),
                Effect::Temperature => heat,
                Effect::Rainbow => hsv(k as f64 / len + t * 0.15 * speed, 1.0, 1.0),
                Effect::Breathe => {
                    let level = 0.15 + 0.85 * (0.5 - 0.5 * (t * speed * std::f64::consts::PI * 0.5).cos());
                    lerp([0; 3], col(&cfg.decoration_color), level)
                }
            };
        }
    }
    (logical, showing)
}

/// PA120: CPU (temperature + usage) and GPU (temperature + usage) at the same time.
/// Clock mode puts the hour on the CPU temperature digits and the minutes on the GPU ones.
fn render_dual(cfg: &Config, met: &Metrics, hm: (u32, u32)) -> (Vec<Rgb>, Showing) {
    use pa120::*;
    let mut logical = vec![[0u8; 3]; 84];
    let showing = match cfg.mode {
        Mode::Off => return (logical, Showing::Off),
        Mode::Clock => Showing::Clock,
        _ => Showing::Both,
    };

    let mut m = Mask::new(84);
    CPU_ICONS.iter().chain(&GPU_ICONS).for_each(|&i| m.set(i));
    if showing == Showing::Clock {
        m.put_text(&format!(" {:02}", hm.0), &CPU_TEMP);
        m.put_text(&format!(" {:02}", hm.1), &GPU_TEMP);
    } else {
        let celsius = cfg.temp_unit == TempUnit::C;
        m.set(if celsius { CPU_CELSIUS } else { CPU_FAHRENHEIT });
        m.set(if celsius { GPU_CELSIUS } else { GPU_FAHRENHEIT });
        m.set(CPU_PERCENT);
        m.set(GPU_PERCENT);
        m.put_opt(temp_display(met.cpu_temp, cfg.temp_unit), &CPU_TEMP);
        m.put_opt(temp_display(met.gpu_temp, cfg.temp_unit), &GPU_TEMP);
        m.put_usage(met.cpu_usage, &CPU_USAGE, CPU_PARTIAL);
        m.put_usage(met.gpu_usage, &GPU_USAGE, GPU_PARTIAL);
    }

    let (cpu_c, gpu_c) = (digit_color(cfg, met.cpu_temp), digit_color(cfg, met.gpu_temp));
    for (i, on) in m.0.iter().enumerate() {
        if *on {
            logical[i] = if is_cpu(i) { cpu_c } else { gpu_c };
        }
    }
    (logical, showing)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn metrics() -> Metrics {
        Metrics {
            cpu_temp: Some(42.0),
            cpu_usage: Some(37.0),
            cpu_mhz: Some(4500.0),
            cpu_watt: None,
            gpu_temp: Some(60.0),
            gpu_usage: Some(100.0),
            gpu_mhz: Some(2400.0),
            gpu_watt: Some(180.0),
        }
    }

    #[test]
    fn alternates_between_cpu_and_gpu() {
        let cfg = Config::default();
        assert_eq!(render(Model::Lf12, &cfg, &metrics(), 1.0, (0, 0)).showing, Showing::Cpu);
        assert_eq!(render(Model::Lf12, &cfg, &metrics(), 6.0, (0, 0)).showing, Showing::Gpu);
    }

    #[test]
    fn missing_sensor_shows_dashes() {
        let cfg = Config { mode: Mode::Cpu, ..Config::default() };
        let f = render(Model::Lf12, &cfg, &metrics(), 0.0, (0, 0));
        for d in &lf8::WATTS {
            assert!(f.logical[d[6]] != [0; 3], "segment g lit");
            assert!(f.logical[d[0]] == [0; 3], "segment a dark");
        }
    }

    #[test]
    fn off_is_dark_on_every_model() {
        let cfg = Config { mode: Mode::Off, ..Config::default() };
        for m in crate::model::ALL {
            let f = render(m, &cfg, &metrics(), 0.0, (0, 0));
            assert_eq!(f.wire.len(), m.wire_count());
            assert!(f.wire.iter().all(|c| *c == [0; 3]));
        }
    }

    #[test]
    fn temperature_gradient() {
        let cfg = Config {
            mode: Mode::Cpu,
            digit_color_mode: DigitColor::Temperature,
            cold_color: "#0000ff".into(),
            hot_color: "#ff0000".into(),
            temp_min: 40.0,
            temp_max: 44.0,
            ..Config::default()
        };
        let f = render(Model::Lf12, &cfg, &metrics(), 0.0, (0, 0));
        assert_eq!(f.logical[lf8::CELSIUS], [128, 0, 128]);
    }

    #[test]
    fn lf8_has_no_decoration_and_right_length() {
        let f = render(Model::Lf8, &Config::default(), &metrics(), 0.0, (0, 0));
        assert_eq!(f.logical.len(), 93);
        assert_eq!(f.wire.len(), 93);
    }

    #[test]
    fn pa120_shows_both_halves() {
        let cfg = Config {
            digit_color_mode: DigitColor::Temperature,
            cold_color: "#0000ff".into(),
            hot_color: "#ff0000".into(),
            temp_min: 40.0,
            temp_max: 60.0,
            ..Config::default()
        };
        let f = render(Model::Pa120, &cfg, &metrics(), 0.0, (0, 0));
        assert_eq!(f.showing, Showing::Both);
        // GPU at 100 %: partial "1" lit; CPU at 42 °C is near-cold, GPU at 60 °C fully hot
        assert!(f.logical[pa120::GPU_PARTIAL[0]] != [0; 3]);
        assert!(f.logical[pa120::CPU_PARTIAL[0]] == [0; 3]);
        assert_eq!(f.logical[pa120::GPU_CELSIUS], [255, 0, 0]);
        assert!(f.logical[pa120::CPU_CELSIUS][2] > 200);
    }
}
