//! Integer minor-unit money helpers (`DATA_MODEL.md` §1: money is never a float).

use crate::model::Minor;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MoneyError {
    Empty,
    InvalidCharacter,
    TooManyDecimals,
    Overflow,
}

impl std::fmt::Display for MoneyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Empty => "empty amount",
            Self::InvalidCharacter => "invalid character in amount",
            Self::TooManyDecimals => "too many decimal places for currency exponent",
            Self::Overflow => "amount does not fit in minor units",
        })
    }
}

impl std::error::Error for MoneyError {}

/// Parse a decimal amount string into signed integer minor units.
///
/// Accepts an optional leading sign, optional `,` thousands separators, and at most `exponent`
/// fractional digits. No floating point arithmetic is used anywhere.
pub fn parse_minor(text: &str, exponent: u32) -> Result<Minor, MoneyError> {
    if exponent > 18 {
        return Err(MoneyError::Overflow);
    }
    let text = text.trim();
    if text.is_empty() {
        return Err(MoneyError::Empty);
    }
    let (negative, rest) = match text.as_bytes()[0] {
        b'-' => (true, &text[1..]),
        b'+' => (false, &text[1..]),
        _ => (false, text),
    };
    let mut parts = rest.split('.');
    let whole_raw = parts.next().unwrap_or("");
    let frac_raw = parts.next();
    if parts.next().is_some() {
        return Err(MoneyError::InvalidCharacter);
    }
    let whole_digits: String = whole_raw.chars().filter(|c| *c != ',').collect();
    if whole_digits.is_empty() || !whole_digits.chars().all(|c| c.is_ascii_digit()) {
        return Err(MoneyError::InvalidCharacter);
    }
    let frac = frac_raw.unwrap_or("");
    if frac.len() > exponent as usize {
        return Err(MoneyError::TooManyDecimals);
    }
    if !frac.chars().all(|c| c.is_ascii_digit()) {
        return Err(MoneyError::InvalidCharacter);
    }
    let scale = 10i128.pow(exponent);
    let whole: i128 = whole_digits.parse().map_err(|_| MoneyError::Overflow)?;
    let mut frac_value: i128 = if frac.is_empty() {
        0
    } else {
        frac.parse().map_err(|_| MoneyError::Overflow)?
    };
    for _ in frac.len()..exponent as usize {
        frac_value *= 10;
    }
    let magnitude = whole
        .checked_mul(scale)
        .and_then(|value| value.checked_add(frac_value))
        .ok_or(MoneyError::Overflow)?;
    let signed = if negative { -magnitude } else { magnitude };
    Minor::try_from(signed).map_err(|_| MoneyError::Overflow)
}

/// Format signed minor units as a plain decimal string for display/tests (no grouping).
pub fn format_minor(minor: Minor, exponent: u32) -> String {
    let negative = minor < 0;
    let magnitude = (minor as i128).unsigned_abs();
    let scale = 10u128.pow(exponent);
    let whole = magnitude / scale;
    let frac = magnitude % scale;
    let sign = if negative { "-" } else { "" };
    if exponent == 0 {
        format!("{sign}{whole}")
    } else {
        format!("{sign}{whole}.{frac:0width$}", width = exponent as usize)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_signed_decimal_strings_exactly() {
        assert_eq!(parse_minor("0", 2), Ok(0));
        assert_eq!(parse_minor("-150.00", 2), Ok(-15000));
        assert_eq!(parse_minor("+5000.00", 2), Ok(500000));
        assert_eq!(parse_minor("1,00,000.50", 2), Ok(10000050));
        assert_eq!(parse_minor("1,400", 0), Ok(1400));
    }

    #[test]
    fn rejects_precision_and_overflow() {
        assert_eq!(parse_minor("1.234", 2), Err(MoneyError::TooManyDecimals));
        assert_eq!(parse_minor("12.3.4", 2), Err(MoneyError::InvalidCharacter));
        assert_eq!(parse_minor("  ", 2), Err(MoneyError::Empty));
        assert_eq!(
            parse_minor("999999999999999999999.99", 2),
            Err(MoneyError::Overflow)
        );
    }

    #[test]
    fn formats_back_without_floats() {
        assert_eq!(format_minor(-15000, 2), "-150.00");
        assert_eq!(format_minor(1419975, 2), "14199.75");
        assert_eq!(format_minor(42, 0), "42");
        assert_eq!(parse_minor(&format_minor(-65025, 2), 2), Ok(-65025));
    }
}
