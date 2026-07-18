//! The numeric conversion model.
//!
//! Nothing here knows about editors, text, or regex — it operates purely on a
//! parsed [`Value`] and a `base_px` (pixels per rem). This keeps the maths in
//! one place and trivially testable.

/// The two CSS units this extension understands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    Px,
    Rem,
}

impl Unit {
    /// The CSS suffix rendered for this unit.
    pub fn suffix(self) -> &'static str {
        match self {
            Unit::Px => "px",
            Unit::Rem => "rem",
        }
    }

    /// The unit we convert *to*. Conversion is a bidirectional toggle:
    /// `px` becomes `rem` and vice-versa.
    pub fn opposite(self) -> Unit {
        match self {
            Unit::Px => Unit::Rem,
            Unit::Rem => Unit::Px,
        }
    }

    /// Parse a unit suffix, case-insensitively. Returns `None` for anything
    /// that is not `px`/`rem`.
    pub fn parse(suffix: &str) -> Option<Unit> {
        match suffix.to_ascii_lowercase().as_str() {
            "px" => Some(Unit::Px),
            "rem" => Some(Unit::Rem),
            _ => None,
        }
    }
}

/// A parsed numeric CSS value with its unit, e.g. `24px` or `1.5rem`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Value {
    pub number: f64,
    pub unit: Unit,
}

impl Value {
    pub fn new(number: f64, unit: Unit) -> Self {
        Value { number, unit }
    }

    /// Convert to the opposite unit using `base_px` (the number of pixels in
    /// one rem). `px → rem` divides; `rem → px` multiplies.
    pub fn convert(self, base_px: f64) -> Value {
        let number = match self.unit {
            Unit::Px => self.number / base_px,
            Unit::Rem => self.number * base_px,
        };
        Value {
            number,
            unit: self.unit.opposite(),
        }
    }

    /// Render as a compact CSS token, e.g. `1.25rem`.
    pub fn to_css(self) -> String {
        format!("{}{}", format_number(self.number), self.unit.suffix())
    }
}

/// Format a float as a compact decimal string:
/// round to 6 decimal places, then trim trailing zeros and any trailing dot.
///
/// This avoids ugly floating-point output (`1.000000rem`, `1.250000rem`) while
/// keeping meaningful precision (`0.875`, `1.25`, `1.5`).
pub fn format_number(n: f64) -> String {
    // Normalise `-0.0` to `0.0` so we never emit "-0".
    let n = if n == 0.0 { 0.0 } else { n };
    let mut s = format!("{n:.6}");
    if s.contains('.') {
        // Trim in two steps: zeros first, then a now-dangling dot ("2." → "2").
        s.truncate(s.trim_end_matches('0').trim_end_matches('.').len());
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn px_to_rem_uses_base() {
        assert_eq!(Value::new(16.0, Unit::Px).convert(16.0), Value::new(1.0, Unit::Rem));
        assert_eq!(Value::new(24.0, Unit::Px).convert(16.0), Value::new(1.5, Unit::Rem));
        assert_eq!(Value::new(20.0, Unit::Px).convert(10.0), Value::new(2.0, Unit::Rem));
    }

    #[test]
    fn rem_to_px_uses_base() {
        assert_eq!(Value::new(1.0, Unit::Rem).convert(16.0), Value::new(16.0, Unit::Px));
        assert_eq!(Value::new(1.5, Unit::Rem).convert(16.0), Value::new(24.0, Unit::Px));
        assert_eq!(Value::new(2.0, Unit::Rem).convert(10.0), Value::new(20.0, Unit::Px));
    }

    #[test]
    fn renders_trimmed_css() {
        assert_eq!(Value::new(16.0, Unit::Px).convert(16.0).to_css(), "1rem");
        assert_eq!(Value::new(20.0, Unit::Px).convert(16.0).to_css(), "1.25rem");
        assert_eq!(Value::new(14.0, Unit::Px).convert(16.0).to_css(), "0.875rem");
        assert_eq!(Value::new(1.5, Unit::Rem).convert(16.0).to_css(), "24px");
    }

    #[test]
    fn format_number_trims_trailing_zeros() {
        assert_eq!(format_number(1.0), "1");
        assert_eq!(format_number(1.25), "1.25");
        assert_eq!(format_number(0.5), "0.5");
        assert_eq!(format_number(0.875), "0.875");
        assert_eq!(format_number(0.0), "0");
        assert_eq!(format_number(-0.0), "0");
    }

    #[test]
    fn round_trip_is_stable() {
        let start = Value::new(24.0, Unit::Px);
        let there = start.convert(16.0);
        let back = there.convert(16.0);
        assert_eq!(back, start);
    }
}
