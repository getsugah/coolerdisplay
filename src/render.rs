//! Turns settings + metrics into a wire frame for the LF12 layout.

use crate::config::{Config, DigitColor, Effect, Mode, TempUnit};
use crate::lf12::{self, Mask, LED_COUNT, WIRE_COUNT};
use crate::parse_color;
use crate::sensors::Metrics;
use serde::Serialize;

pub type Rgb = [u8; 3];

/// Which source the display currently shows (exposed to the GUI).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Showing {
    Cpu,
    Gpu,
    Clock,
    Off,
}

pub struct Frame {
    pub wire: [Rgb; WIRE_COUNT],
    pub logical: [Rgb; LED_COUNT],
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

fn temp_display(c: f64, unit: TempUnit) -> f64 {
    match unit {
        TempUnit::C => c,
        TempUnit::F => c * 9.0 / 5.0 + 32.0,
    }
}

/// Put a value, or dashes when the sensor is missing.
fn put_opt(m: &mut Mask, v: Option<f64>, digits: &[[usize; 7]]) {
    match v {
        Some(v) => m.put_number(v.round() as i64, digits),
        None => digits.iter().for_each(|d| m.put_char('-', d)),
    }
}

/// `t` = seconds since start (drives effects and alternation), `hm` = local (hour, minute).
pub fn render(cfg: &Config, met: &Metrics, t: f64, hm: (u32, u32)) -> Frame {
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

    let (temp, watt, mhz, usage) = match showing {
        Showing::Gpu => (met.gpu_temp, met.gpu_watt, met.gpu_mhz, met.gpu_usage),
        _ => (met.cpu_temp, met.cpu_watt, met.cpu_mhz, met.cpu_usage),
    };

    let mut digits = Mask::default();
    if showing != Showing::Off {
        let unit_led = if cfg.temp_unit == TempUnit::C { lf12::CELSIUS } else { lf12::FAHRENHEIT };
        digits.set(unit_led);
        put_opt(&mut digits, temp.map(|c| temp_display(c, cfg.temp_unit)), &lf12::TEMP_DIGITS);
        if showing == Showing::Clock {
            let text = format!("{:02}{:02}", hm.0, hm.1);
            for (ch, d) in text.chars().zip(&lf12::MHZ_DIGITS) {
                digits.put_char(ch, d);
            }
            digits.set(lf12::CPU);
        } else {
            digits.set(if showing == Showing::Gpu { lf12::GPU } else { lf12::CPU });
            digits.set(lf12::WATT);
            digits.set(lf12::MHZ);
            digits.set(lf12::PERCENT);
            put_opt(&mut digits, watt, &lf12::WATT_DIGITS);
            put_opt(&mut digits, mhz, &lf12::MHZ_DIGITS);
            match usage {
                Some(u) => digits.put_usage(u.round() as i64),
                None => lf12::USE_DIGITS.iter().for_each(|d| digits.put_char('-', d)),
            }
        }
    }

    let heat = temp
        .map(|c| (c - cfg.temp_min) / (cfg.temp_max - cfg.temp_min))
        .unwrap_or(0.0)
        .clamp(0.0, 1.0);
    let heat_color = lerp(col(&cfg.cold_color), col(&cfg.hot_color), heat);
    let digit_color = match cfg.digit_color_mode {
        DigitColor::Static => col(&cfg.digit_color),
        DigitColor::Temperature => heat_color,
    };

    let mut logical = [[0u8; 3]; LED_COUNT];
    for (i, on) in digits.0.iter().enumerate() {
        if *on {
            logical[i] = digit_color;
        }
    }

    if showing != Showing::Off {
        let n = lf12::DECORATION.len() as f64;
        let speed = cfg.effect_speed;
        for (k, i) in lf12::DECORATION.enumerate() {
            logical[i] = match cfg.decoration {
                Effect::Off => [0; 3],
                Effect::Static => col(&cfg.decoration_color),
                Effect::Temperature => heat_color,
                Effect::Rainbow => hsv(k as f64 / n + t * 0.15 * speed, 1.0, 1.0),
                Effect::Breathe => {
                    let level = 0.15 + 0.85 * (0.5 - 0.5 * (t * speed * std::f64::consts::PI * 0.5).cos());
                    lerp([0; 3], col(&cfg.decoration_color), level)
                }
            };
        }
    }

    Frame { wire: lf12::to_wire(&logical), logical, showing }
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
        assert_eq!(render(&cfg, &metrics(), 1.0, (0, 0)).showing, Showing::Cpu);
        assert_eq!(render(&cfg, &metrics(), 6.0, (0, 0)).showing, Showing::Gpu);
    }

    #[test]
    fn missing_sensor_shows_dashes() {
        let cfg = Config { mode: Mode::Cpu, ..Config::default() };
        let f = render(&cfg, &metrics(), 0.0, (0, 0));
        // segment g (index 6) of each watt digit lit, nothing else
        for d in &lf12::WATT_DIGITS {
            assert!(f.logical[d[6]] != [0; 3]);
            assert!(f.logical[d[0]] == [0; 3]);
        }
    }

    #[test]
    fn off_is_dark() {
        let cfg = Config { mode: Mode::Off, ..Config::default() };
        let f = render(&cfg, &metrics(), 0.0, (0, 0));
        assert!(f.wire.iter().all(|c| *c == [0; 3]));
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
        let f = render(&cfg, &metrics(), 0.0, (0, 0));
        assert_eq!(f.logical[lf12::CELSIUS], [128, 0, 128]);
    }
}
