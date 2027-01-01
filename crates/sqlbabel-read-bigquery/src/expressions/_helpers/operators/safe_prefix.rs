//! `SAFE.` before a function, which gives NULL where the function itself fails. A failure inside an argument still fails.

use sqlbabel_syntax::Expression;
use sqlbabel_syntax::expressions::functions::models::Function;
use sqlbabel_tree::operations::models::OnZero;

use crate::expressions::_helpers::functions::round::is_plain;

/// The prefix.
const SAFE: &str = "SAFE";
/// The functions that have an answer for every value they are read with, so the prefix changes nothing.
const NEVER_FAIL: [&str; 4] = ["FORMAT", "RANGE_BUCKET", "SEC", "TRUNC"];
/// The function that fails only for a divide by zero.
const REMAINDER: &str = "MOD";
/// The function that fails for a divide by zero, and for an answer too large.
const WHOLE_DIVIDE: &str = "DIV";
/// The function that fails only for the lowest whole number.
const ABSOLUTE: &str = "ABS";
/// The functions that fail only for an answer too large.
const ROUNDINGS: [&str; 4] = ["ROUND", "FLOOR", "CEIL", "CEILING"];
/// The functions for a power.
const POWERS: [&str; 2] = ["POWER", "POW"];
/// The function that fails for zero, and for an answer too large.
const COSECANT: &str = "CSC";
/// The function that fails only below zero.
const SQUARE_ROOT: &str = "SQRT";

/// What the prefix does to a function.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Prefixed {
    /// Nothing.
    Unchanged,
    /// Dividing does this on zero.
    OnZero(OnZero),
    /// A number whose size its type does not hold gives NULL.
    NullForLowest,
    /// A number below zero gives NULL.
    NullBelowZero,
    /// A cosecant gives NULL wherever it fails.
    NullCosecant,
    /// A power gives NULL wherever it fails.
    NullPower,
    /// An answer too large gives NULL.
    NullWhenLarge,
}

/// The call after the prefix, and what the prefix does to it. `None` for every other expression, and for a function that is not read with one.
pub(crate) fn safe_prefix(expression: &Expression) -> Option<(Prefixed, Expression)> {
    let Expression::Function(call) = expression else {
        return None;
    };
    let [prefix, name] = call.qualified_name.as_slice() else {
        return None;
    };
    if prefix.quoted || name.quoted || !prefix.name.eq_ignore_ascii_case(SAFE) {
        return None;
    }
    let plain = Function {
        qualified_name: Vec::new(),
        name: name.name.clone(),
        ..call.as_ref().clone()
    };
    let prefixed = if is_plain(&plain, REMAINDER) {
        Prefixed::OnZero(OnZero::Null)
    } else if is_plain(&plain, WHOLE_DIVIDE) {
        Prefixed::OnZero(OnZero::NullOrTooLarge)
    } else if is_plain(&plain, ABSOLUTE) {
        Prefixed::NullForLowest
    } else if is_plain(&plain, SQUARE_ROOT) {
        Prefixed::NullBelowZero
    } else if is_plain(&plain, COSECANT) {
        Prefixed::NullCosecant
    } else if POWERS.iter().any(|power| is_plain(&plain, power)) {
        Prefixed::NullPower
    } else if ROUNDINGS.iter().any(|round| is_plain(&plain, round)) {
        Prefixed::NullWhenLarge
    } else if NEVER_FAIL.iter().any(|never| is_plain(&plain, never)) {
        Prefixed::Unchanged
    } else {
        return None;
    };
    Some((prefixed, Expression::Function(Box::new(plain))))
}
