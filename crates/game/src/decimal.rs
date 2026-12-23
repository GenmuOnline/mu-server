//! The canonical decimal of a configured `f64`, so money follows what the operator reads.
use std::fmt;

// An `f64` never has more significant digits than this, so printing this many is exact.
const EXACT_DIGITS: usize = 800;
// Seventeen significant digits are always enough to read an `f64` back.
const LONGEST_SHORTEST: usize = 17;
// Below this power of ten a decimal is written with an exponent.
const SMALLEST_POSITIONAL: i32 = -5;

/// A non-negative decimal, `coefficient × 10^exponent`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ExactDecimal {
    coefficient: u64,
    exponent: i32,
}

impl ExactDecimal {
    pub(crate) const ZERO: Self = Self {
        coefficient: 0,
        exponent: 0,
    };

    pub(crate) const ONE: Self = Self {
        coefficient: 1,
        exponent: 0,
    };

    /// The closest of the shortest decimals reading back as `value`, ties to even; `None` if negative or not finite.
    pub fn canonical(value: f64) -> Option<Self> {
        if !value.is_finite() || value < 0.0 {
            return None;
        }
        if value == 0.0 {
            return Some(Self::ZERO);
        }
        // `{:e}` alone does not promise the even digit on a tie, so the choice is made from the exact expansion.
        let exact = format!("{value:.EXACT_DIGITS$e}");
        let (mantissa, power) = exact.split_once('e')?;
        let power: i32 = power.parse().ok()?;
        let digits: Vec<u8> = mantissa
            .bytes()
            .filter(u8::is_ascii_digit)
            .map(|byte| byte - b'0')
            .collect();
        (1..=LONGEST_SHORTEST)
            .find_map(|length| Self::nearest(value, &digits, power, length))
            .map(Self::trimmed)
    }

    /// The exact product with an integer.
    pub(crate) fn times(self, factor: u64) -> Product {
        Product {
            coefficient: u128::from(self.coefficient) * u128::from(factor),
            exponent: self.exponent,
        }
    }

    fn nearest(value: f64, digits: &[u8], power: i32, length: usize) -> Option<Self> {
        let (head, tail) = digits.split_at_checked(length)?;
        let floor = head.iter().fold(0_u64, |number, &digit| number * 10 + u64::from(digit));
        let exponent = power + 1 - i32::try_from(length).ok()?;
        let [lower, upper] = [floor, floor + 1].map(|coefficient| Self { coefficient, exponent });
        match (lower.reads_as(value), upper.reads_as(value)) {
            (true, true) if rounds_up(tail, floor) => Some(upper),
            (true, _) => Some(lower),
            (false, true) => Some(upper),
            (false, false) => None,
        }
    }

    fn reads_as(self, value: f64) -> bool {
        format!("{}e{}", self.coefficient, self.exponent).parse() == Ok(value)
    }

    fn trimmed(mut self) -> Self {
        while self.coefficient != 0 && self.coefficient.is_multiple_of(10) {
            self.coefficient /= 10;
            self.exponent += 1;
        }
        self
    }
}

impl From<u32> for ExactDecimal {
    fn from(integer: u32) -> Self {
        Self {
            coefficient: u64::from(integer),
            exponent: 0,
        }
        .trimmed()
    }
}

/// Positional with a decimal point, `.0` on integers; an exponent only below `0.00001`.
impl fmt::Display for ExactDecimal {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let digits = self.coefficient.to_string();
        let length = i32::try_from(digits.len()).map_err(|_| fmt::Error)?;
        let magnitude = self.exponent + length - 1;
        if self.coefficient != 0 && magnitude < SMALLEST_POSITIONAL {
            let (first, rest) = digits.split_at(1);
            let point = if rest.is_empty() { "" } else { "." };
            return write!(formatter, "{first}{point}{rest}e{magnitude}");
        }
        let shift = usize::try_from(self.exponent.unsigned_abs()).map_err(|_| fmt::Error)?;
        if self.exponent >= 0 {
            return write!(formatter, "{digits}{}.0", "0".repeat(shift));
        }
        match digits.len().checked_sub(shift) {
            Some(point) if point > 0 => {
                let (whole, fraction) = digits.split_at(point);
                write!(formatter, "{whole}.{fraction}")
            }
            _ => write!(formatter, "0.{}{digits}", "0".repeat(shift - digits.len())),
        }
    }
}

/// A product that has not been truncated yet, `coefficient × 10^exponent`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Product {
    coefficient: u128,
    exponent: i32,
}

impl Product {
    /// The product as a percentage of one.
    pub(crate) fn percent(self) -> Self {
        Self {
            exponent: self.exponent - 2,
            ..self
        }
    }

    /// `None` if the whole part is too large to hold.
    pub(crate) fn split(self) -> Option<Split> {
        let digits = self.coefficient.to_string();
        let Ok(places) = usize::try_from(-self.exponent) else {
            return shifted_left(self.coefficient, self.exponent.unsigned_abs()).map(Split::integer);
        };
        let (head, tail) = digits.split_at(digits.len().saturating_sub(places));
        let mut fraction = vec![0; places - tail.len()];
        fraction.extend(tail.bytes().map(|byte| byte - b'0'));
        Some(Split {
            // An empty head is a product below one.
            whole: head.parse().unwrap_or(0),
            fraction,
        })
    }
}

fn shifted_left(coefficient: u128, places: u32) -> Option<u128> {
    if coefficient == 0 {
        return Some(0);
    }
    coefficient.checked_mul(10_u128.checked_pow(places)?)
}

/// An exact number as its whole part and the decimal digits after the point.
#[derive(Clone, Debug)]
pub(crate) struct Split {
    pub(crate) whole: u128,
    pub(crate) fraction: Vec<u8>,
}

impl Split {
    fn integer(whole: u128) -> Self {
        Self {
            whole,
            fraction: Vec::new(),
        }
    }

    /// `None` if the sum is too large to hold.
    pub(crate) fn plus(mut self, mut other: Self) -> Option<Self> {
        let places = self.fraction.len().max(other.fraction.len());
        self.fraction.resize(places, 0);
        other.fraction.resize(places, 0);
        let mut carry = 0;
        for (digit, added) in self.fraction.iter_mut().zip(other.fraction).rev() {
            let sum = *digit + added + carry;
            *digit = sum % 10;
            carry = sum / 10;
        }
        self.whole = self.whole.checked_add(other.whole)?.checked_add(u128::from(carry))?;
        Some(self)
    }
}

fn rounds_up(tail: &[u8], floor: u64) -> bool {
    match tail.split_first() {
        Some((5, rest)) if rest.iter().all(|&digit| digit == 0) => !floor.is_multiple_of(2),
        Some((&digit, _)) => digit >= 5,
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::ExactDecimal;

    fn parts(value: f64) -> Option<(u64, i32)> {
        ExactDecimal::canonical(value).map(|decimal| (decimal.coefficient, decimal.exponent))
    }

    #[test]
    fn both_writings_of_two_to_the_minus_25_keep_the_even_digit() {
        let expected = Some((29_802_322_387_695_312, -24));
        assert_eq!(parts(2.980_232_238_769_531_2e-8), expected);
        assert_eq!(parts(2.980_232_238_769_531_3e-8), expected);
        assert_eq!(parts((-25_f64).exp2()), expected);
    }

    #[test]
    fn a_decimal_is_the_shortest_one_that_reads_back() {
        assert_eq!(parts(0.29), Some((29, -2)));
        assert_eq!(parts(0.428_571_428_571_428_55), Some((42_857_142_857_142_855, -17)));
        assert_eq!(parts(2500.0), Some((25, 2)));
        assert_eq!(parts(1.0), Some((1, 0)));
    }

    #[test]
    fn zero_has_one_form_and_negative_or_infinite_values_have_none() {
        assert_eq!(parts(0.0), Some((0, 0)));
        assert_eq!(parts(-0.0), Some((0, 0)));
        assert_eq!(parts(-1.0), None);
        assert_eq!(parts(f64::INFINITY), None);
        assert_eq!(parts(f64::NAN), None);
    }

    #[test]
    fn an_integer_and_its_rate_are_the_same_decimal() {
        for integer in [0_u32, 40, 2500] {
            assert_eq!(
                Some(ExactDecimal::from(integer)),
                ExactDecimal::canonical(f64::from(integer))
            );
        }
    }

    #[test]
    fn a_decimal_prints_as_the_operator_reads_it() {
        let printed = [0.0, 2500.0, 1.5, 0.29, 0.000_01, 1e16, 2.980_232_238_769_531_3e-8, 1e-6]
            .map(|value| ExactDecimal::canonical(value).map(|decimal| decimal.to_string()));
        let expected = [
            "0.0",
            "2500.0",
            "1.5",
            "0.29",
            "0.00001",
            "10000000000000000.0",
            "2.9802322387695312e-8",
            "1e-6",
        ]
        .map(|text| Some(text.to_owned()));
        assert_eq!(printed, expected);
    }

    #[test]
    fn the_extremes_of_the_range_have_a_decimal() {
        assert_eq!(parts(f64::from_bits(1)), Some((5, -324)));
        assert_eq!(parts(f64::MAX), Some((17_976_931_348_623_157, 292)));
    }
}
