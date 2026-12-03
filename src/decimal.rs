//! Exact decimal numbers kept as scaled integers. The crate uses no floating point.

/// A decimal number equal to `digits / 10^scale`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Dec {
    pub digits: i128,
    pub scale: u32,
}

/// Largest scale that `parse_decimal` accepts.
const MAX_SCALE: i64 = 18;

/// Return 10 to the power `n`. Keep `n` at 36 or less.
pub fn pow10(n: u32) -> i128 {
    10i128.pow(n)
}

/// Parse text such as "12", "-2.40", ".5", "1e3" or " +40 ".
/// Return None for text that is not a finite number or that is too large.
pub fn parse_decimal(text: &str) -> Option<Dec> {
    let bytes = text.trim().as_bytes();
    let mut i = 0;
    let mut negative = false;
    if i < bytes.len() && (bytes[i] == b'+' || bytes[i] == b'-') {
        negative = bytes[i] == b'-';
        i += 1;
    }
    let mut digits: i128 = 0;
    let mut significant = 0;
    let mut seen_digit = false;
    let mut in_fraction = false;
    let mut fraction_len: i64 = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b.is_ascii_digit() {
            seen_digit = true;
            if digits != 0 || b != b'0' {
                significant += 1;
            }
            if significant > 30 {
                return None;
            }
            digits = digits * 10 + i128::from(b - b'0');
            if in_fraction {
                fraction_len += 1;
            }
        } else if b == b'.' && !in_fraction {
            in_fraction = true;
        } else {
            break;
        }
        i += 1;
    }
    if !seen_digit {
        return None;
    }
    let mut exponent: i64 = 0;
    if i < bytes.len() && (bytes[i] == b'e' || bytes[i] == b'E') {
        i += 1;
        let mut exponent_negative = false;
        if i < bytes.len() && (bytes[i] == b'+' || bytes[i] == b'-') {
            exponent_negative = bytes[i] == b'-';
            i += 1;
        }
        let first = i;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            if i - first >= 6 {
                return None;
            }
            exponent = exponent * 10 + i64::from(bytes[i] - b'0');
            i += 1;
        }
        if i == first {
            return None;
        }
        if exponent_negative {
            exponent = -exponent;
        }
    }
    if i != bytes.len() {
        return None;
    }
    let mut scale = fraction_len - exponent;
    if digits == 0 {
        scale = 0;
    }
    while scale < 0 {
        digits = digits.checked_mul(10)?;
        scale += 1;
    }
    // Drop trailing zeros so that "2.40" and "2.4" are the same value.
    while scale > 0 && digits % 10 == 0 {
        digits /= 10;
        scale -= 1;
    }
    if scale > MAX_SCALE || digits >= pow10(27) {
        return None;
    }
    if negative {
        digits = -digits;
    }
    Some(Dec {
        digits,
        scale: scale as u32,
    })
}

impl Dec {
    /// Return the value times 10^scale when that is a whole number that fits.
    pub fn at_scale(&self, scale: u32) -> Option<i128> {
        if self.scale > scale {
            return None;
        }
        self.digits.checked_mul(pow10(scale - self.scale))
    }
}

/// Long division: return (floor(num * 10^places / den), remainder).
/// The caller gives num >= 0 and den > 0.
pub fn div_places(num: i128, den: i128, places: u32) -> (i128, i128) {
    let mut quotient = num / den;
    let mut remainder = num % den;
    for _ in 0..places {
        quotient = quotient * 10 + (remainder * 10) / den;
        remainder = (remainder * 10) % den;
    }
    (quotient, remainder)
}

/// Return num / den rounded half up to `places` decimals, as a scaled integer.
pub fn div_round(num: i128, den: i128, places: u32) -> i128 {
    let (quotient, remainder) = div_places(num, den, places);
    if remainder * 2 >= den {
        quotient + 1
    } else {
        quotient
    }
}

/// True when num / den is less than `limit`. The caller gives num >= 0 and den > 0.
pub fn ratio_below(num: i128, den: i128, limit: &Dec) -> bool {
    if limit.digits <= 0 {
        return false;
    }
    // For a whole number L: x < L exactly when floor(x) < L.
    div_places(num, den, limit.scale).0 < limit.digits
}

/// Write a scaled integer with `places` decimals, for example 80400 and 4 give "8.0400".
pub fn format_scaled(value: i128, places: u32) -> String {
    let sign = if value < 0 { "-" } else { "" };
    let magnitude = value.abs();
    if places == 0 {
        return format!("{}{}", sign, magnitude);
    }
    let unit = pow10(places);
    format!(
        "{}{}.{:0width$}",
        sign,
        magnitude / unit,
        magnitude % unit,
        width = places as usize
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dec(digits: i128, scale: u32) -> Option<Dec> {
        Some(Dec { digits, scale })
    }

    #[test]
    fn parses_plain_and_signed_numbers() {
        assert_eq!(parse_decimal("2.40"), dec(24, 1));
        assert_eq!(parse_decimal(" +40 "), dec(40, 0));
        assert_eq!(parse_decimal("-5"), dec(-5, 0));
        assert_eq!(parse_decimal(".5"), dec(5, 1));
        assert_eq!(parse_decimal("5."), dec(5, 0));
        assert_eq!(parse_decimal("0.000"), dec(0, 0));
    }

    #[test]
    fn parses_exponents() {
        assert_eq!(parse_decimal("1e3"), dec(1000, 0));
        assert_eq!(parse_decimal("25E-2"), dec(25, 2));
        assert_eq!(parse_decimal("0e99"), dec(0, 0));
    }

    #[test]
    fn rejects_text_that_is_not_a_number() {
        for text in ["", "abc", "NaN", "Infinity", "1.2.3", "1e", "--1", ".", "1 000", "0x10"] {
            assert_eq!(parse_decimal(text), None, "{}", text);
        }
    }

    #[test]
    fn at_scale_is_exact_or_none() {
        let cost = parse_decimal("0.335").unwrap();
        assert_eq!(cost.at_scale(6), Some(335_000));
        assert_eq!(parse_decimal("0.1234567").unwrap().at_scale(6), None);
    }

    #[test]
    fn division_rounds_half_up() {
        assert_eq!(div_round(10001, 20000, 4), 5001); // 0.50005
        assert_eq!(div_round(1, 3, 4), 3333);
        assert_eq!(div_round(2, 3, 4), 6667);
        assert_eq!(div_round(5, 5, 4), 10000);
    }

    #[test]
    fn ratio_below_is_exact() {
        let cut = parse_decimal("0.8").unwrap();
        assert!(ratio_below(79, 100, &cut));
        assert!(!ratio_below(80, 100, &cut));
        assert!(!ratio_below(81, 100, &cut));
    }

    #[test]
    fn formats_scaled_values() {
        assert_eq!(format_scaled(6000, 4), "0.6000");
        assert_eq!(format_scaled(10000, 4), "1.0000");
        assert_eq!(format_scaled(240000, 2), "2400.00");
        assert_eq!(format_scaled(804, 1), "80.4");
        assert_eq!(format_scaled(7, 0), "7");
    }
}
