//! The original keeps intermediate results in single precision; these reproduce its store points.

const DOUBLE_FRACTION_BITS: u32 = 52;
const SINGLE_FRACTION_BITS: u32 = 23;
const DROPPED_BITS: u32 = DOUBLE_FRACTION_BITS - SINGLE_FRACTION_BITS;
// Difference between the exponent biases of double and single precision.
const BIAS_GAP: u64 = 1_023 - 127;
const INFINITE_EXPONENT: u64 = 0xff;

// Rounds to the nearest single, ties to even; magnitudes below the normal range become zero.
pub(super) fn to_single(value: f64) -> f32 {
    let bits = value.to_bits();
    let sign = (bits >> 63) << 31;
    let exponent = (bits >> DOUBLE_FRACTION_BITS) & 0x7ff;
    let fraction = bits & ((1 << DOUBLE_FRACTION_BITS) - 1);
    let narrowed = match exponent.checked_sub(BIAS_GAP) {
        None | Some(0) => 0,
        Some(narrow) if narrow >= INFINITE_EXPONENT => INFINITE_EXPONENT << SINGLE_FRACTION_BITS,
        Some(narrow) => (narrow << SINGLE_FRACTION_BITS) + rounded_fraction(fraction),
    };
    f32::from_bits(u32::try_from(sign | narrowed).unwrap_or(u32::MAX))
}

fn rounded_fraction(fraction: u64) -> u64 {
    let kept = fraction >> DROPPED_BITS;
    let rest = fraction & ((1 << DROPPED_BITS) - 1);
    let half = 1 << (DROPPED_BITS - 1);
    let up = rest > half || (rest == half && kept & 1 == 1);
    kept + u64::from(up)
}

// The workspace forbids `as`, so the integer part is found by bisection.
pub(super) fn truncate(value: f64) -> u32 {
    let (mut low, mut high) = (0_u32, u32::MAX);
    while low < high {
        let middle = low + (high - low).div_ceil(2);
        if f64::from(middle) <= value {
            low = middle;
        } else {
            high = middle - 1;
        }
    }
    low
}
