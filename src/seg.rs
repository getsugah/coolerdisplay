//! 7-segment helpers shared by every layout. A digit is 7 logical LEDs in segment
//! order a b c d e f g.

pub type Digit = [usize; 7];

pub const fn digit(start: usize) -> Digit {
    [start, start + 1, start + 2, start + 3, start + 4, start + 5, start + 6]
}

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
pub struct Mask(pub Vec<bool>);

impl Mask {
    pub fn new(len: usize) -> Self {
        Mask(vec![false; len])
    }

    pub fn set(&mut self, i: usize) {
        self.0[i] = true;
    }

    pub fn put_char(&mut self, ch: char, leds: &Digit) {
        for (on, &i) in segments(ch).iter().zip(leds) {
            if *on {
                self.0[i] = true;
            }
        }
    }

    pub fn put_text(&mut self, text: &str, digits: &[Digit]) {
        for (ch, leds) in text.chars().zip(digits) {
            self.put_char(ch, leds);
        }
    }

    /// Right-aligned number, leading zeros blanked, clamped to the digit count.
    pub fn put_number(&mut self, value: i64, digits: &[Digit]) {
        let n = digits.len() as u32;
        let v = value.clamp(0, 10i64.pow(n) - 1);
        self.put_text(&format!("{v:>width$}", width = n as usize), digits);
    }

    /// A value or dashes when the sensor is missing.
    pub fn put_opt(&mut self, v: Option<f64>, digits: &[Digit]) {
        match v {
            Some(v) => self.put_number(v.round() as i64, digits),
            None => digits.iter().for_each(|d| self.put_char('-', d)),
        }
    }

    /// 0–199 on two digits plus the partial "1" (segments b, c of a hundreds digit).
    pub fn put_usage(&mut self, value: Option<f64>, digits: &[Digit; 2], partial: [usize; 2]) {
        let Some(value) = value else {
            digits.iter().for_each(|d| self.put_char('-', d));
            return;
        };
        let v = (value.round() as i64).clamp(0, 199);
        if v >= 100 {
            partial.iter().for_each(|&i| self.set(i));
            self.put_text(&format!("{:02}", v - 100), digits);
        } else {
            self.put_number(v, digits);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const D: [Digit; 3] = [digit(0), digit(7), digit(14)];

    #[test]
    fn number_encoding() {
        let mut m = Mask::new(21);
        m.put_number(42, &D);
        assert!(D[0].iter().all(|&i| !m.0[i]), "leading digit blank");
        let lit: Vec<bool> = D[1].iter().map(|&i| m.0[i]).collect();
        assert_eq!(lit, vec![false, true, true, false, false, true, true], "4 = b c f g");
    }

    #[test]
    fn usage_hundred_and_missing() {
        let digits = [digit(0), digit(7)];
        let mut m = Mask::new(16);
        m.put_usage(Some(100.0), &digits, [14, 15]);
        assert!(m.0[14] && m.0[15]);
        assert_eq!(digits.iter().flatten().filter(|&&i| m.0[i]).count(), 12, "00 fully drawn");
        let mut m = Mask::new(16);
        m.put_usage(None, &digits, [14, 15]);
        assert_eq!(m.0.iter().filter(|&&b| b).count(), 2, "two dashes");
    }
}
