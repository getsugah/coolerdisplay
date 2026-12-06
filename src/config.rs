//! User settings, persisted as JSON. Unknown/missing fields fall back to defaults.

use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    /// CPU then GPU, switching every `alternate_secs`.
    Alternate,
    Cpu,
    Gpu,
    /// HH:MM on the 4 big digits, CPU temperature kept.
    Clock,
    Off,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DigitColor {
    Static,
    /// Gradient between `cold_color` and `hot_color` over [temp_min, temp_max].
    Temperature,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Effect {
    Static,
    Rainbow,
    Breathe,
    Temperature,
    Off,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TempUnit {
    C,
    F,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// "auto" (handshake / cache) or a forced model id: lf12, lf8, pa120.
    pub model: String,
    pub mode: Mode,
    pub alternate_secs: u32,
    pub temp_unit: TempUnit,
    /// amdgpu sensor used for the GPU temperature: "edge" or "junction".
    pub gpu_temp_sensor: String,
    /// 0–100 %.
    pub brightness: u8,
    pub digit_color_mode: DigitColor,
    pub digit_color: String,
    pub cold_color: String,
    pub hot_color: String,
    pub temp_min: f64,
    pub temp_max: f64,
    pub decoration: Effect,
    pub decoration_color: String,
    /// Effect speed multiplier (rainbow / breathe), 0.1–5.
    pub effect_speed: f64,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            model: "auto".into(),
            mode: Mode::Alternate,
            alternate_secs: 5,
            temp_unit: TempUnit::C,
            gpu_temp_sensor: "edge".into(),
            brightness: 100,
            digit_color_mode: DigitColor::Static,
            digit_color: "#19d6d0".into(),
            cold_color: "#19d6d0".into(),
            hot_color: "#ff3b1f".into(),
            temp_min: 35.0,
            temp_max: 85.0,
            decoration: Effect::Rainbow,
            decoration_color: "#ff8a2a".into(),
            effect_speed: 1.0,
        }
    }
}

impl Config {
    pub fn load(path: &Path) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str::<Config>(&s).ok())
            .map(Config::sanitized)
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(self)?)?;
        std::fs::rename(tmp, path)
    }

    /// Merge a partial JSON object into the current settings, then validate.
    pub fn merged(&self, patch: &serde_json::Value) -> Result<Self, String> {
        let mut base = serde_json::to_value(self).map_err(|e| e.to_string())?;
        let (Some(b), Some(p)) = (base.as_object_mut(), patch.as_object()) else {
            return Err("objet JSON attendu".into());
        };
        for (k, v) in p {
            if !b.contains_key(k) {
                return Err(format!("réglage inconnu : {k}"));
            }
            b.insert(k.clone(), v.clone());
        }
        let cfg: Config = serde_json::from_value(base).map_err(|e| e.to_string())?;
        for c in [&cfg.digit_color, &cfg.cold_color, &cfg.hot_color, &cfg.decoration_color] {
            if crate::parse_color(c).is_none() {
                return Err(format!("couleur invalide : {c}"));
            }
        }
        if cfg.model != "auto" && crate::model::Model::parse(&cfg.model).is_none() {
            return Err("model : auto, lf12, lf8 ou pa120".into());
        }
        if !matches!(cfg.gpu_temp_sensor.as_str(), "edge" | "junction") {
            return Err("gpu_temp_sensor : edge ou junction".into());
        }
        Ok(cfg.sanitized())
    }

    fn sanitized(mut self) -> Self {
        self.alternate_secs = self.alternate_secs.clamp(1, 600);
        self.brightness = self.brightness.min(100);
        self.effect_speed = self.effect_speed.clamp(0.1, 5.0);
        if self.temp_max <= self.temp_min {
            self.temp_max = self.temp_min + 1.0;
        }
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn merge_partial_and_reject_unknown() {
        let c = Config::default();
        let m = c.merged(&json!({"mode": "gpu", "brightness": 250})).unwrap();
        assert_eq!(m.mode, Mode::Gpu);
        assert_eq!(m.brightness, 100);
        assert!(c.merged(&json!({"nope": 1})).is_err());
        assert!(c.merged(&json!({"digit_color": "#zzzzzz"})).is_err());
    }
}
