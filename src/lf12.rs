//! Layout of the LF12 style (PM 0x50): 124 LEDs, used by the Peerless Assassin 140 Digital.
//!
//! Logical indices and the wire-order table are ported from trcc-linux
//! (`core/led_protocol.py` `_REMAP_STYLE_LF12`, `services/led_segment.py` `LF8Display`/
//! `LF12Display`), GPL-3.0, themselves derived from the Windows TRCC app.
//!
//! Logical map:
//!   0 CPU icon · 1 GPU icon · 2 °C · 3 °F · 4 W · 5 MHz · 6 %
//!   7–27 temperature (3 digits) · 28–48 watts (3) · 49–76 MHz (4) · 77–90 usage (2)
//!   91–92 partial "1" (100 %) · 93–123 decoration strip.
//! Each digit = 7 LEDs in segment order a b c d e f g.

/// Logical LEDs (what the layout addresses).
pub const LED_COUNT: usize = 124;
/// Physical LEDs on the wire: some decoration LEDs are driven twice.
pub const WIRE_COUNT: usize = 141;

pub const CPU: usize = 0;
pub const GPU: usize = 1;
pub const CELSIUS: usize = 2;
pub const FAHRENHEIT: usize = 3;
pub const WATT: usize = 4;
pub const MHZ: usize = 5;
pub const PERCENT: usize = 6;
pub const USE_PARTIAL: [usize; 2] = [91, 92];
pub const DECORATION: std::ops::Range<usize> = 93..124;

const fn digit(start: usize) -> [usize; 7] {
    [start, start + 1, start + 2, start + 3, start + 4, start + 5, start + 6]
}

pub const TEMP_DIGITS: [[usize; 7]; 3] = [digit(7), digit(14), digit(21)];
pub const WATT_DIGITS: [[usize; 7]; 3] = [digit(28), digit(35), digit(42)];
pub const MHZ_DIGITS: [[usize; 7]; 4] = [digit(49), digit(56), digit(63), digit(70)];
pub const USE_DIGITS: [[usize; 7]; 2] = [digit(77), digit(84)];

/// Physical wire index → logical index.
pub const WIRE_TO_LOGICAL: [usize; WIRE_COUNT] = [
    119, 120, 121, 122, 123, 122, 121, 120, 119, 6, 6, 86, 87, 88, 90, 85, 84, 89, 79, 80, 81, 83,
    78, 77, 82, 92, 91, 5, 72, 73, 74, 76, 71, 70, 75, 65, 66, 67, 69, 64, 63, 68, 58, 59, 60, 62,
    57, 56, 61, 51, 52, 53, 55, 50, 49, 54, 105, 106, 107, 108, 109, 110, 111, 112, 113, 114, 115,
    116, 117, 118, 4, 44, 45, 46, 48, 43, 42, 47, 37, 38, 39, 41, 36, 35, 40, 30, 31, 32, 34, 29,
    28, 33, 2, 3, 23, 24, 25, 27, 22, 21, 1, 26, 16, 17, 18, 20, 15, 14, 19, 9, 10, 11, 13, 8, 7,
    12, 0, 93, 93, 94, 94, 95, 95, 96, 96, 97, 97, 98, 98, 99, 99, 100, 100, 101, 101, 102, 102,
    103, 103, 104, 104,
];

/// Segments a..g lit for a character.
fn segments(ch: char) -> [bool; 7] {
    let s: &str = match ch {
        '0' => "abcdef",
        '1' => "bc",
        '2' => "abdeg",
        '3' => "abcdg",
        '4' => "bcfg",
        '5' => "acdfg",
        '6' => "acdefg",
        '7' => "abc",
        '8' => "abcdefg",
        '9' => "abcdfg",
        'C' => "adef",
        'F' => "aefg",
        'H' => "bcefg",
        '-' => "g",
        _ => "",
    };
    let mut out = [false; 7];
    for c in s.chars() {
        out[(c as u8 - b'a') as usize] = true;
    }
    out
}

/// Which logical LEDs are lit. Colours are applied later.
#[derive(Clone, Debug)]
pub struct Mask(pub [bool; LED_COUNT]);

impl Default for Mask {
    fn default() -> Self {
        Mask([false; LED_COUNT])
    }
}

impl Mask {
    pub fn set(&mut self, i: usize) {
        self.0[i] = true;
    }

    pub fn put_char(&mut self, ch: char, leds: &[usize; 7]) {
        for (on, &i) in segments(ch).iter().zip(leds) {
            if *on {
                self.0[i] = true;
            }
        }
    }

    /// Right-aligned number, leading zeros blanked, clamped to the digit count.
    pub fn put_number(&mut self, value: i64, digits: &[[usize; 7]]) {
        let n = digits.len() as u32;
        let v = value.clamp(0, 10i64.pow(n) - 1);
        let text = format!("{v:>width$}", width = n as usize);
        for (ch, leds) in text.chars().zip(digits) {
            self.put_char(ch, leds);
        }
    }

    /// 0–199 on two digits plus the partial "1".
    pub fn put_usage(&mut self, value: i64) {
        let v = value.clamp(0, 199);
        if v >= 100 {
            USE_PARTIAL.iter().for_each(|&i| self.set(i));
            let rest = format!("{:02}", v - 100);
            for (ch, leds) in rest.chars().zip(&USE_DIGITS) {
                self.put_char(ch, leds);
            }
        } else {
            self.put_number(v, &USE_DIGITS);
        }
    }
}

/// Convert per-logical colours to the wire-ordered frame.
pub fn to_wire(logical: &[[u8; 3]; LED_COUNT]) -> [[u8; 3]; WIRE_COUNT] {
    let mut out = [[0u8; 3]; WIRE_COUNT];
    for (w, &l) in WIRE_TO_LOGICAL.iter().enumerate() {
        out[w] = logical[l];
    }
    out
}

/// Apply one colour to every lit LED of a mask and return the wire frame.
pub fn render(mask: &Mask, color: [u8; 3]) -> [[u8; 3]; WIRE_COUNT] {
    let mut logical = [[0u8; 3]; LED_COUNT];
    for (i, &on) in mask.0.iter().enumerate() {
        if on {
            logical[i] = color;
        }
    }
    to_wire(&logical)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wire_table_covers_every_logical_led() {
        let mut seen = [false; LED_COUNT];
        WIRE_TO_LOGICAL.iter().for_each(|&l| seen[l] = true);
        // 93–104 are each driven twice and 119–122 mirrored, so not every logical index is
        // unique, but every logical LED must appear at least once.
        assert!(seen.iter().all(|&s| s));
    }

    #[test]
    fn number_encoding() {
        let mut m = Mask::default();
        m.put_number(42, &TEMP_DIGITS);
        // first digit blank
        assert!(TEMP_DIGITS[0].iter().all(|&i| !m.0[i]));
        // "4" = b c f g
        let lit: Vec<bool> = TEMP_DIGITS[1].iter().map(|&i| m.0[i]).collect();
        assert_eq!(lit, vec![false, true, true, false, false, true, true]);
    }

    #[test]
    fn usage_hundred() {
        let mut m = Mask::default();
        m.put_usage(100);
        assert!(m.0[91] && m.0[92]);
        // "00" fully drawn
        assert_eq!(USE_DIGITS.iter().flatten().filter(|&&i| m.0[i]).count(), 12);
    }
}
