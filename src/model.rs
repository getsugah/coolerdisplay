//! Supported display models, identified by the PM byte of the handshake reply.
//!
//! Logical layouts and wire-order tables are ported from trcc-linux
//! (`core/led_protocol.py` `_PM_REGISTRY` / `_REMAP_STYLE_*`, `services/led_segment.py`),
//! GPL-3.0, themselves derived from the Windows TRCC app.

use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Model {
    /// PM 0x50 — Peerless Assassin 140 Digital. 124 logical LEDs (LF8 + 31-LED decoration), 141 on the wire.
    Lf12,
    /// PM 48, 49 — LF8 / LF10 (LF8 layout). 93 LEDs.
    Lf8,
    /// PM 16–31 — Peerless Assassin 120 Digital, RK120 Digital. 84 LEDs, CPU and GPU at once.
    Pa120,
}

pub const ALL: [Model; 3] = [Model::Lf12, Model::Lf8, Model::Pa120];

impl Model {
    pub fn from_pm(pm: u8) -> Option<Model> {
        match pm {
            0x50 => Some(Model::Lf12),
            48 | 49 => Some(Model::Lf8),
            16..=31 => Some(Model::Pa120),
            _ => None,
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Model::Lf12 => "lf12",
            Model::Lf8 => "lf8",
            Model::Pa120 => "pa120",
        }
    }

    pub fn parse(s: &str) -> Option<Model> {
        ALL.into_iter().find(|m| m.id() == s)
    }

    pub fn label(self) -> &'static str {
        match self {
            Model::Lf12 => "Peerless Assassin 140 Digital",
            Model::Lf8 => "Thermalright LF8 / LF10",
            Model::Pa120 => "Peerless Assassin 120 Digital",
        }
    }

    /// Validated on real hardware.
    pub fn tested(self) -> bool {
        matches!(self, Model::Lf12)
    }

    pub fn logical_count(self) -> usize {
        match self {
            Model::Lf12 => 124,
            Model::Lf8 => 93,
            Model::Pa120 => 84,
        }
    }

    pub fn wire_table(self) -> &'static [usize] {
        match self {
            Model::Lf12 => &WIRE_LF12,
            Model::Lf8 => &WIRE_LF8,
            Model::Pa120 => &WIRE_PA120,
        }
    }

    pub fn wire_count(self) -> usize {
        self.wire_table().len()
    }

    pub fn has_decoration(self) -> bool {
        matches!(self, Model::Lf12)
    }

    /// Shows CPU and GPU at the same time (no alternation, no W/MHz).
    pub fn dual(self) -> bool {
        matches!(self, Model::Pa120)
    }

    /// Reorder per-logical colours into wire order.
    pub fn to_wire(self, logical: &[[u8; 3]]) -> Vec<[u8; 3]> {
        self.wire_table().iter().map(|&l| logical.get(l).copied().unwrap_or([0; 3])).collect()
    }
}

/// LF8 family (LF8 and LF12) logical map:
///   0 CPU · 1 GPU · 2 °C · 3 °F · 4 W · 5 MHz · 6 %
///   7–27 temperature (3 digits) · 28–48 watts (3) · 49–76 MHz (4) · 77–90 usage (2)
///   91–92 partial "1" (100 %) · LF12 only: 93–123 decoration.
pub mod lf8 {
    use crate::seg::{digit, Digit};
    pub const CPU: usize = 0;
    pub const GPU: usize = 1;
    pub const CELSIUS: usize = 2;
    pub const FAHRENHEIT: usize = 3;
    pub const WATT: usize = 4;
    pub const MHZ: usize = 5;
    pub const PERCENT: usize = 6;
    pub const TEMP: [Digit; 3] = [digit(7), digit(14), digit(21)];
    pub const WATTS: [Digit; 3] = [digit(28), digit(35), digit(42)];
    pub const MHZ_DIGITS: [Digit; 4] = [digit(49), digit(56), digit(63), digit(70)];
    pub const USAGE: [Digit; 2] = [digit(77), digit(84)];
    pub const USAGE_PARTIAL: [usize; 2] = [91, 92];
    pub const DECORATION: std::ops::Range<usize> = 93..124;
}

/// PA120 logical map (84 LEDs):
///   0–1 CPU icons · 2–3 GPU icons · 4 °C / 5 °F (CPU) · 6 % (CPU) · 7 °C / 8 °F (GPU) · 9 % (GPU)
///   10–30 CPU temperature · 31–44 CPU usage · 45–65 GPU temperature · 66–79 GPU usage
///   80–81 CPU partial "1" · 82–83 GPU partial "1".
pub mod pa120 {
    use crate::seg::{digit, Digit};
    pub const CPU_ICONS: [usize; 2] = [0, 1];
    pub const GPU_ICONS: [usize; 2] = [2, 3];
    pub const CPU_CELSIUS: usize = 4;
    pub const CPU_FAHRENHEIT: usize = 5;
    pub const CPU_PERCENT: usize = 6;
    pub const GPU_CELSIUS: usize = 7;
    pub const GPU_FAHRENHEIT: usize = 8;
    pub const GPU_PERCENT: usize = 9;
    pub const CPU_TEMP: [Digit; 3] = [digit(10), digit(17), digit(24)];
    pub const CPU_USAGE: [Digit; 2] = [digit(31), digit(38)];
    pub const GPU_TEMP: [Digit; 3] = [digit(45), digit(52), digit(59)];
    pub const GPU_USAGE: [Digit; 2] = [digit(66), digit(73)];
    pub const CPU_PARTIAL: [usize; 2] = [80, 81];
    pub const GPU_PARTIAL: [usize; 2] = [82, 83];
    /// LEDs of the CPU half (coloured by CPU temperature in gradient mode).
    pub fn is_cpu(i: usize) -> bool {
        matches!(i, 0 | 1 | 4..=6 | 10..=44 | 80 | 81)
    }
}

/// Physical wire index → logical index.
const WIRE_LF12: [usize; 141] = [
    119, 120, 121, 122, 123, 122, 121, 120, 119, 6, 6, 86, 87, 88, 90, 85, 84, 89, 79, 80, 81, 83,
    78, 77, 82, 92, 91, 5, 72, 73, 74, 76, 71, 70, 75, 65, 66, 67, 69, 64, 63, 68, 58, 59, 60, 62,
    57, 56, 61, 51, 52, 53, 55, 50, 49, 54, 105, 106, 107, 108, 109, 110, 111, 112, 113, 114, 115,
    116, 117, 118, 4, 44, 45, 46, 48, 43, 42, 47, 37, 38, 39, 41, 36, 35, 40, 30, 31, 32, 34, 29,
    28, 33, 2, 3, 23, 24, 25, 27, 22, 21, 1, 26, 16, 17, 18, 20, 15, 14, 19, 9, 10, 11, 13, 8, 7,
    12, 0, 93, 93, 94, 94, 95, 95, 96, 96, 97, 97, 98, 98, 99, 99, 100, 100, 101, 101, 102, 102,
    103, 103, 104, 104,
];

const WIRE_LF8: [usize; 93] = [
    6, 86, 87, 88, 90, 85, 84, 89, 79, 80, 81, 83, 78, 77, 82, 91, 5, 72, 73, 74, 76, 71, 70, 75,
    65, 66, 67, 69, 64, 63, 68, 58, 59, 60, 62, 57, 56, 61, 51, 52, 53, 55, 50, 49, 54, 11, 10, 9,
    13, 12, 7, 0, 8, 18, 17, 16, 20, 19, 14, 1, 15, 25, 24, 23, 27, 26, 21, 22, 3, 2, 32, 31, 30,
    34, 33, 28, 29, 39, 38, 37, 41, 40, 35, 36, 46, 45, 44, 48, 47, 42, 43, 4, 92,
];

const WIRE_PA120: [usize; 84] = [
    1, 0, 15, 10, 11, 16, 14, 13, 12, 22, 17, 18, 23, 21, 20, 19, 29, 24, 25, 30, 28, 27, 26, 4, 5,
    81, 80, 36, 31, 32, 37, 35, 34, 33, 43, 38, 39, 44, 42, 41, 40, 6, 9, 75, 76, 77, 79, 74, 73,
    78, 68, 69, 70, 72, 67, 66, 71, 82, 83, 7, 8, 61, 62, 63, 65, 60, 59, 64, 54, 55, 56, 58, 53,
    52, 57, 47, 48, 49, 51, 46, 45, 50, 2, 3,
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wire_tables_cover_every_logical_led() {
        for m in ALL {
            let mut seen = vec![false; m.logical_count()];
            for &l in m.wire_table() {
                assert!(l < m.logical_count(), "{m:?}: index {l} out of range");
                seen[l] = true;
            }
            assert!(seen.iter().all(|&s| s), "{m:?}: logical LED never driven");
        }
        assert_eq!(Model::Lf12.wire_count(), 141);
    }

    #[test]
    fn pm_mapping() {
        assert_eq!(Model::from_pm(0x50), Some(Model::Lf12));
        assert_eq!(Model::from_pm(23), Some(Model::Pa120));
        assert_eq!(Model::from_pm(48), Some(Model::Lf8));
        assert_eq!(Model::from_pm(176), None);
        assert_eq!(Model::parse("pa120"), Some(Model::Pa120));
    }

    #[test]
    fn pa120_halves_partition_the_layout() {
        let cpu = (0..84).filter(|&i| pa120::is_cpu(i)).count();
        // icons 2 + units/percent 3 + temp 21 + usage 14 + partial 2
        assert_eq!(cpu, 42);
    }
}
