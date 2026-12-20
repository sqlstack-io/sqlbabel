//! Constant DECFLOAT readers cannot pass through DOUBLE without losing significant digits.

use num_bigint::BigUint;
use sqlbabel_semantics::snowflake::typing::constants::MAX_PRECISION;

/// Fixed fractional places, including guard digits for cancellation near LN(1).
const PLACES: u32 = 96;
const LIMIT: u32 = 32;

/// Evaluate exp(x / 32) on [0,1], then undo the reduction by squaring.
fn exponential(x: BigUint, one: &BigUint) -> BigUint {
    let reduced = x / LIMIT;
    let mut term = one.clone();
    let mut sum = one.clone();
    for n in 1_u32.. {
        term = term * &reduced / one / n;
        if term == BigUint::ZERO {
            break;
        }
        sum += &term;
    }
    for _ in 0..LIMIT.trailing_zeros() {
        sum = &sum * &sum / one;
    }
    sum
}

/// Four square roots keep z = (x - 1) / (x + 1) small in the odd-power series for 2 atanh(z).
fn logarithm(mut x: BigUint, one: &BigUint) -> BigUint {
    for _ in 0..4 {
        x = (x * one).sqrt();
    }
    let z = (&x - one) * one / (x + one);
    let square = &z * &z / one;
    let mut power = z.clone();
    let mut sum = z;
    for n in (3_u32..).step_by(2) {
        power = power * &square / one;
        if power == BigUint::ZERO {
            break;
        }
        sum += &power / n;
    }
    sum * 32_u32
}

/// Use ordinary notation when the whole part (including a leading zero) and fraction fit.
fn render(value: BigUint, negative: bool) -> Option<String> {
    if value == BigUint::ZERO {
        return Some(String::from("0"));
    }
    let precision = usize::from(MAX_PRECISION);
    let raw = value.to_string();
    let (kept, tail) = raw.split_at_checked(precision)?;
    let Ok(coefficient) = kept.parse::<u128>() else {
        return None;
    };
    let mut digits = (coefficient + u128::from(*tail.as_bytes().first()? >= b'5')).to_string();
    let length = raw.len() + usize::from(digits.len() > precision);
    digits.truncate(digits.trim_end_matches('0').len());
    let sign = if negative { "-" } else { "" };
    if length <= PLACES as usize {
        let zeros = PLACES as usize - length;
        if digits.len() + zeros < precision {
            return Some(format!("{sign}0.{}{digits}", "0".repeat(zeros)));
        }
        if digits.len() > 1 {
            digits.insert(1, '.');
        }
        return Some(format!("{sign}{digits}e-{}", zeros + 1));
    }
    let whole = length - PLACES as usize;
    if whole < digits.len() {
        digits.insert(whole, '.');
    } else {
        digits.push_str(&"0".repeat(whole - digits.len()));
    }
    Some(format!("{sign}{digits}"))
}

pub(super) fn evaluate(op: &str, raw: &str) -> Option<String> {
    let digits = raw.strip_prefix('-').unwrap_or(raw);
    let scale = digits.split_once('.').map_or(0, |(_, f)| f.len());
    if digits.len() - usize::from(digits.contains('.')) > usize::from(MAX_PRECISION) {
        return None;
    }
    let ten = BigUint::from(10_u32);
    let one = ten.pow(PLACES);
    let Ok(scale) = u32::try_from(scale) else {
        return None;
    };
    let coefficient = BigUint::parse_bytes(digits.replace('.', "").as_bytes(), 10)?;
    let x = coefficient * ten.pow(PLACES - scale);
    let negative = raw.starts_with('-') && x != BigUint::ZERO;
    match op {
        "SQRT" if !negative => render((x * one).sqrt(), false),
        "LN" if !negative && x >= &one / 100_u32 && x <= &one * LIMIT => {
            let reciprocal = x < one;
            let magnitude = if reciprocal { &one * &one / x } else { x };
            render(logarithm(magnitude, &one), reciprocal)
        }
        "EXP" if x <= &one * LIMIT => {
            let result = exponential(x, &one);
            render(
                if negative {
                    &one * &one / result
                } else {
                    result
                },
                false,
            )
        }
        _ => None,
    }
}
