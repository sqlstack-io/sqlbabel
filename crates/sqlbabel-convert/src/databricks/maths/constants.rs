//! The floating-point functions' divergences and the arguments Databricks casts to DOUBLE for them.

use crate::databricks::conversion::models::DatabricksType;

/// The divergence of the functions whose last digits may differ from Databricks's by more than the bound under 1 ulp each `*_last_place` divergence rests on.
pub(crate) const MATH_LAST_DIGITS: &str = "math_last_digits";

/// Each floating-point function and the divergence it relies on whenever it converts: a DOUBLE that may differ in its last digits.
pub(crate) const LAST_PLACE_DIVERGENCES: &[(&str, &str)] = &[
    ("SIN", "sin_last_place"),
    ("COS", "cos_last_place"),
    ("ASIN", "asin_last_place"),
    ("ATAN", "atan_last_place"),
    ("POW", "pow_last_place"),
    ("POWER", "pow_last_place"),
    ("LN", "ln_last_place"),
    ("LOG", "ln_last_place"),
    ("ACOS", MATH_LAST_DIGITS),
    ("ACOSH", MATH_LAST_DIGITS),
    ("ASINH", MATH_LAST_DIGITS),
    ("ATANH", MATH_LAST_DIGITS),
    ("ATAN2", MATH_LAST_DIGITS),
    ("CBRT", MATH_LAST_DIGITS),
    ("COSH", MATH_LAST_DIGITS),
    ("COT", MATH_LAST_DIGITS),
    ("CSC", MATH_LAST_DIGITS),
    ("EXP", MATH_LAST_DIGITS),
    ("EXPM1", MATH_LAST_DIGITS),
    ("HYPOT", MATH_LAST_DIGITS),
    ("LOG10", MATH_LAST_DIGITS),
    ("LOG1P", MATH_LAST_DIGITS),
    ("LOG2", MATH_LAST_DIGITS),
    ("SEC", MATH_LAST_DIGITS),
    ("SINH", MATH_LAST_DIGITS),
    ("TAN", MATH_LAST_DIGITS),
    ("TANH", MATH_LAST_DIGITS),
];

/// The floating-point functions whose STRING arguments Databricks casts to DOUBLE, and the argument positions it casts.
pub(crate) const MATH_TEXT_READINGS: &[(&str, DatabricksType, &[usize])] = &[
    ("DEGREES", DatabricksType::Double, &[0]),
    ("RADIANS", DatabricksType::Double, &[0]),
    ("SIN", DatabricksType::Double, &[0]),
    ("COS", DatabricksType::Double, &[0]),
    ("ASIN", DatabricksType::Double, &[0]),
    ("ATAN", DatabricksType::Double, &[0]),
    ("RINT", DatabricksType::Double, &[0]),
    ("LN", DatabricksType::Double, &[0]),
    ("LOG", DatabricksType::Double, &[0]),
    ("POW", DatabricksType::Double, &[0, 1]),
    ("POWER", DatabricksType::Double, &[0, 1]),
    ("ACOS", DatabricksType::Double, &[0]),
    ("ACOSH", DatabricksType::Double, &[0]),
    ("ASINH", DatabricksType::Double, &[0]),
    ("ATANH", DatabricksType::Double, &[0]),
    ("ATAN2", DatabricksType::Double, &[0, 1]),
    ("CBRT", DatabricksType::Double, &[0]),
    ("COSH", DatabricksType::Double, &[0]),
    ("COT", DatabricksType::Double, &[0]),
    ("CSC", DatabricksType::Double, &[0]),
    ("EXP", DatabricksType::Double, &[0]),
    ("EXPM1", DatabricksType::Double, &[0]),
    ("HYPOT", DatabricksType::Double, &[0, 1]),
    ("LOG10", DatabricksType::Double, &[0]),
    ("LOG1P", DatabricksType::Double, &[0]),
    ("LOG2", DatabricksType::Double, &[0]),
    ("SEC", DatabricksType::Double, &[0]),
    ("SINH", DatabricksType::Double, &[0]),
    ("TAN", DatabricksType::Double, &[0]),
    ("TANH", DatabricksType::Double, &[0]),
];

/// The name a value read several times by one formula is bound to, so it is evaluated once.
pub(crate) const MATH_BOUND: &str = "math_x";
/// The magnitudes between which HYPOT sums two squares directly, as neither overflows nor underflows; outside them it scales by the larger.
pub(crate) const HYPOT_DIRECT: (&str, &str) = ("1e-150", "1e150");
/// Above this, exp(x) - 1 rounds to exp(x), as exp(40) exceeds 2^54.
pub(crate) const EXPM1_WHOLE: u8 = 40;
/// Below this magnitude SINH reads expm1 as fdlibm does for small x.
pub(crate) const SINH_SMALL: u8 = 1;
/// Below this magnitude, and from SINH_SMALL, SINH reads expm1 as fdlibm does for larger x; from it, exp alone.
pub(crate) const SINH_EXPM1: u8 = 22;
/// The magnitude above which exp(|x|) overflows while sinh(x) does not, so SINH multiplies two halves.
pub(crate) const SINH_HALVED: &str = "709.7";
