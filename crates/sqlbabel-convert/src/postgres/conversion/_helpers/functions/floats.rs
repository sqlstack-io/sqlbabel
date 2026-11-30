//! The `float8` functions PostgreSQL computes with one C library call, and its degree-based trigonometry, their checks written out and folded for a constant.

use sqlbabel_diagnostics::failures::constants::ARGUMENT_REJECTED;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::postgres::conversion::_helpers::expressions::literals::{double_constant, typed};
use crate::postgres::conversion::_helpers::expressions::operators::{check_conditions, guarded};
use crate::postgres::conversion::_helpers::functions::maths::as_double;
use crate::postgres::conversion::_helpers::support::tree::{outside_function, refused_function};
use crate::postgres::conversion::constants::{
    ACOS_HALF_BITS, ARC_COSINE_DEGREES_FUNCTION, ARCSINE_SWITCH, ASIN_HALF_BITS, ATAN_ONE_BITS,
    COMPLEX_POWER_ERROR, COSINE_SWITCH_DEGREES, DOUBLE_ZERO, FLOAT_FUNCTIONS, FLOAT_OVERFLOW_ERROR,
    FLOAT_UNDERFLOW_ERROR, HALF_TURN, INPUT_RANGE_ERROR, LOG_NEGATIVE_ERROR, LOG_ZERO_ERROR,
    MAX_UNCHECKED_EXP, MAX_UNCHECKED_GAMMA, NATURAL_LOG_FUNCTION, NUMERIC_OVERLOADS,
    ONE_MINUS_COS_60_BITS, QUARTER_TURN, RADIANS_PER_DEGREE_BITS, SIN_30_BITS, SINE_SWITCH_DEGREES,
    THREE_QUARTER_TURN, UNIT_BOUND, ZERO_POWER_ERROR,
};
use crate::postgres::conversion::models::{Emitted, Literal, PostgresType};

/// A check: its conditions, `None` when it never fires, and the error it raises.
type Check = (Option<Vec<String>>, String);

/// A function of [`FLOAT_FUNCTIONS`] over its converted arguments; `None` for another name.
pub(crate) fn float_function(name: &str, args: &[Emitted]) -> Option<Result<Emitted, Refusal>> {
    if !FLOAT_FUNCTIONS.contains(&name) {
        return None;
    }
    let types = args
        .iter()
        .map(|value| value.data_type.name())
        .collect::<Vec<_>>()
        .join(", ");
    let number = |value: &Emitted| {
        value.data_type.is_exact()
            || value.data_type.is_float()
            || value.data_type == PostgresType::Null
    };
    if !args.iter().all(number) {
        return Some(Err(outside_function(
            name,
            format!("PostgreSQL has no {name} of {types}"),
        )));
    }
    let numeric = args.iter().any(|value| value.data_type.is_numeric())
        && !args.iter().any(|value| value.data_type.is_float());
    if numeric && NUMERIC_OVERLOADS.contains(&name) {
        return Some(Err(refused_function(
            name,
            format!(
                "PostgreSQL computes {name} of numeric in its own decimal arithmetic, to more digits than DuckDB's DOUBLE holds"
            ),
        )));
    }
    if matches!(name, "erf" | "erfc") {
        return Some(Err(refused_function(name, format!("DuckDB has no {name}"))));
    }
    let constants: Vec<Option<f64>> = args.iter().map(constant).collect();
    let converted = match (
        args.iter().map(as_double).collect::<Option<Vec<_>>>(),
        constants.as_slice(),
    ) {
        (Some(doubles), [c]) => one_argument(name, &doubles[0], *c),
        (Some(doubles), [a, b]) => two_arguments(name, (&doubles[0], &doubles[1]), (*a, *b)),
        _ => None,
    };
    Some(
        converted
            .ok_or_else(|| refused_function(name, format!("no rule converts {name} of {types}"))),
    )
}

/// A constant argument's value as `float8` reads it: a folded float, or digits read correctly rounded as PostgreSQL's cast reads them.
fn constant(value: &Emitted) -> Option<f64> {
    match &value.literal {
        Some(Literal::Float(bits)) => Some(f64::from_bits(*bits)),
        Some(Literal::Number(text)) => match text.parse::<f64>() {
            Ok(parsed) if parsed.is_finite() => Some(parsed),
            Ok(_) | Err(_) => None,
        },
        _ => None,
    }
}

/// A part of a check's conditions: always or never for a constant, by `holds`, else `sql`.
fn part(constant: Option<f64>, holds: impl Fn(f64) -> bool, sql: String) -> Option<String> {
    match constant {
        Some(value) if holds(value) => Some(String::new()),
        Some(_) => None,
        None => Some(sql),
    }
}

/// An error message after the rejected-argument fragment, which DuckDB's kinds read as PostgreSQL's invalid-argument SQLSTATEs.
fn rejected(message: &str) -> String {
    format!("{ARGUMENT_REJECTED}: {message}")
}

/// `result` behind `checks`, a DOUBLE.
fn checked(checks: Vec<Check>, result: String) -> Emitted {
    guarded(
        checks
            .iter()
            .map(|(conditions, error)| (conditions.clone(), error.as_str()))
            .collect(),
        result,
        PostgresType::Double,
    )
}

/// A one-argument function: the C library call DuckDB makes too, behind the checks PostgreSQL makes before or after it.
fn one_argument(name: &str, x: &Emitted, c: Option<f64>) -> Option<Emitted> {
    let sql = &x.sql;
    let infinite = || part(c, f64::is_infinite, format!("isinf({sql})"));
    let finite = || part(c, f64::is_finite, format!("isfinite({sql})"));
    let unit = || {
        part(
            c,
            |value| value.abs() > UNIT_BOUND,
            format!("abs({sql}) > 1 AND NOT isnan({sql})"),
        )
    };
    let range = |conditions: Option<String>| {
        vec![(
            check_conditions(vec![conditions]),
            INPUT_RANGE_ERROR.to_owned(),
        )]
    };
    let call = |function: &str| format!("{function}({sql})");
    let unchecked = |lowest: f64, highest: f64| {
        c.is_some_and(|value| value.is_nan() || (lowest..=highest).contains(&value))
    };
    let emitted = match name {
        "sin" | "cos" | "tan" | "cot" => checked(range(infinite()), call(name)),
        "asin" | "acos" | "atanh" => checked(range(unit()), call(name)),
        "acosh" => checked(
            range(part(c, |value| value < UNIT_BOUND, format!("{sql} < 1"))),
            call(name),
        ),
        "atan" | "sinh" | "cosh" | "tanh" | "asinh" | "cbrt" => {
            typed(call(name), PostgresType::Double)
        }
        "||/" => typed(call("cbrt"), PostgresType::Double),
        "ln" | "log" | "log10" => checked(
            vec![
                (
                    check_conditions(vec![part(
                        c,
                        |value| value == DOUBLE_ZERO,
                        format!("{sql} = 0"),
                    )]),
                    rejected(LOG_ZERO_ERROR),
                ),
                (
                    check_conditions(vec![part(
                        c,
                        |value| value < DOUBLE_ZERO,
                        format!("{sql} < 0"),
                    )]),
                    rejected(LOG_NEGATIVE_ERROR),
                ),
            ],
            call(match name {
                NATURAL_LOG_FUNCTION => NATURAL_LOG_FUNCTION,
                _ => "log10",
            }),
        ),
        "exp" if unchecked(-MAX_UNCHECKED_EXP, MAX_UNCHECKED_EXP) => {
            typed(call(name), PostgresType::Double)
        }
        "exp" => {
            let result = call(name);
            checked(
                vec![
                    (
                        check_conditions(vec![Some(format!("isinf({result})")), finite()]),
                        FLOAT_OVERFLOW_ERROR.to_owned(),
                    ),
                    (
                        check_conditions(vec![Some(format!("{result} = 0")), finite()]),
                        FLOAT_UNDERFLOW_ERROR.to_owned(),
                    ),
                ],
                result,
            )
        }
        "gamma" | "lgamma" if unchecked(f64::MIN_POSITIVE, MAX_UNCHECKED_GAMMA) => {
            typed(call(name), PostgresType::Double)
        }
        "gamma" => {
            let result = call(name);
            checked(
                vec![
                    (
                        check_conditions(vec![
                            Some(format!("NOT isfinite({result})")),
                            part(
                                c,
                                |value| value < f64::INFINITY,
                                format!("{sql} < CAST('Infinity' AS DOUBLE)"),
                            ),
                        ]),
                        FLOAT_OVERFLOW_ERROR.to_owned(),
                    ),
                    (
                        check_conditions(vec![Some(format!("{result} = 0"))]),
                        FLOAT_UNDERFLOW_ERROR.to_owned(),
                    ),
                ],
                result,
            )
        }
        "lgamma" => {
            let result = call(name);
            checked(
                vec![(
                    check_conditions(vec![Some(format!("isinf({result})")), finite()]),
                    FLOAT_OVERFLOW_ERROR.to_owned(),
                )],
                result,
            )
        }
        "sind" | "cosd" | "tand" | "cotd" => reduced_degrees(name, x, c),
        "asind" | "acosd" => inverse_degrees(name, x, c),
        "atand" => typed(
            format!("atan({sql}) / {} * 45", bits_constant(ATAN_ONE_BITS)),
            PostgresType::Double,
        ),
        _ => return None,
    };
    Some(emitted)
}

/// A two-argument function: `atan2`, `atan2d` or `power`, the latter behind PostgreSQL's checks.
fn two_arguments(
    name: &str,
    (x, y): (&Emitted, &Emitted),
    (cx, cy): (Option<f64>, Option<f64>),
) -> Option<Emitted> {
    let (a, b) = (&x.sql, &y.sql);
    let emitted = match name {
        "atan2" => typed(format!("atan2({a}, {b})"), PostgresType::Double),
        "atan2d" => typed(
            format!("atan2({a}, {b}) / {} * 45", bits_constant(ATAN_ONE_BITS)),
            PostgresType::Double,
        ),
        "power" | "pow" => {
            let result = format!("pow({a}, {b})");
            let finite_x = || part(cx, f64::is_finite, format!("isfinite({a})"));
            let finite_y = || part(cy, f64::is_finite, format!("isfinite({b})"));
            checked(
                vec![
                    (
                        check_conditions(vec![
                            part(cx, |value| value == DOUBLE_ZERO, format!("{a} = 0")),
                            part(cy, |value| value < DOUBLE_ZERO, format!("{b} < 0")),
                        ]),
                        rejected(ZERO_POWER_ERROR),
                    ),
                    (
                        check_conditions(vec![
                            part(cx, |value| value < DOUBLE_ZERO, format!("{a} < 0")),
                            part(
                                cy,
                                |value| !value.is_nan() && value != value.floor(),
                                format!("{b} <> floor({b})"),
                            ),
                        ]),
                        rejected(COMPLEX_POWER_ERROR),
                    ),
                    (
                        check_conditions(vec![
                            Some(format!("isinf({result})")),
                            finite_x(),
                            finite_y(),
                        ]),
                        FLOAT_OVERFLOW_ERROR.to_owned(),
                    ),
                    (
                        check_conditions(vec![
                            Some(format!("{result} = 0")),
                            part(cx, |value| value != 0.0, format!("{a} <> 0")),
                            finite_x(),
                            finite_y(),
                        ]),
                        FLOAT_UNDERFLOW_ERROR.to_owned(),
                    ),
                ],
                result,
            )
        }
        _ => return None,
    };
    Some(emitted)
}

/// The DOUBLE constant with these bits, as SQL.
fn bits_constant(bits: u64) -> String {
    double_constant(f64::from_bits(bits)).sql
}

/// PostgreSQL's `sind_q1(a)` of an angle from 0 to 90: `sin` scaled to give exactly 0.5 at 30, or `1 - cos` of the complement scaled to give exactly 0.5 at 60; the branch chosen now for a known angle.
fn sine_quadrant(a: &str, known: Option<f64>) -> String {
    let (low, high) = (sine_to_30(a), cosine_to_60(&format!("(90 - {a})")));
    match known {
        Some(angle) if angle <= SINE_SWITCH_DEGREES => low,
        Some(_) => high,
        None => format!("CASE WHEN {a} <= 30 THEN {low} ELSE {high} END"),
    }
}

/// PostgreSQL's `cosd_q1(a)`, as [`sine_quadrant`].
fn cosine_quadrant(a: &str, known: Option<f64>) -> String {
    let (low, high) = (cosine_to_60(a), sine_to_30(&format!("(90 - {a})")));
    match known {
        Some(angle) if angle <= COSINE_SWITCH_DEGREES => low,
        Some(_) => high,
        None => format!("CASE WHEN {a} <= 60 THEN {low} ELSE {high} END"),
    }
}

/// PostgreSQL's `sind_0_to_30(x)`.
fn sine_to_30(x: &str) -> String {
    let radians = RADIANS_PER_DEGREE_BITS;
    format!(
        "sin({x} * {}) / {} / 2",
        bits_constant(radians),
        bits_constant(SIN_30_BITS)
    )
}

/// PostgreSQL's `cosd_0_to_60(x)`.
fn cosine_to_60(x: &str) -> String {
    let radians = RADIANS_PER_DEGREE_BITS;
    format!(
        "1 - (1 - cos({x} * {})) / {} / 2",
        bits_constant(radians),
        bits_constant(ONE_MINUS_COS_60_BITS)
    )
}

/// `sind`, `cosd`, `tand` or `cotd` as PostgreSQL computes it: the angle reduced into 0 to 90 by exact steps with a sign, then the quadrant function; reduced now for a constant.
fn reduced_degrees(name: &str, x: &Emitted, c: Option<f64>) -> Emitted {
    let body = |a: &str, known: Option<f64>| match name {
        "sind" => sine_quadrant(a, known),
        "cosd" => cosine_quadrant(a, known),
        "tand" => format!(
            "({}) / ({})",
            sine_quadrant(a, known),
            cosine_quadrant(a, known)
        ),
        _ => format!(
            "({}) / ({})",
            cosine_quadrant(a, known),
            sine_quadrant(a, known)
        ),
    };
    let zeroed = |sql: String| match name {
        "tand" | "cotd" => format!("{sql} + 0"),
        _ => sql,
    };
    let result = match c {
        Some(value) if value.is_nan() => return double_constant(value),
        Some(value) if value.is_finite() => {
            let r = value % 360.0;
            let a = r.abs();
            let angle = match a {
                a if a > THREE_QUARTER_TURN => 360.0 - a,
                a if a > HALF_TURN => a - HALF_TURN,
                a if a > QUARTER_TURN => HALF_TURN - a,
                a => a,
            };
            let negative = match name {
                "sind" => r.is_sign_negative() != (a > HALF_TURN),
                "cosd" => a > QUARTER_TURN && a < THREE_QUARTER_TURN,
                _ => {
                    r.is_sign_negative()
                        != ((a > QUARTER_TURN && a <= HALF_TURN) || a >= THREE_QUARTER_TURN)
                }
            };
            let quadrant = body(&double_constant(angle).sql, Some(angle));
            zeroed(match negative {
                true => format!("-({quadrant})"),
                false => quadrant,
            })
        }
        _ => {
            let negative = match name {
                "sind" => "signbit(r) <> (abs(r) > 180)",
                "cosd" => "abs(r) > 90 AND abs(r) < 270",
                _ => "signbit(r) <> (abs(r) > 90 AND abs(r) <= 180 OR abs(r) >= 270)",
            };
            zeroed(format!(
                "list_apply([{} % 360], lambda r: CASE WHEN {negative} THEN -1 ELSE 1 END * \
                 list_apply([CASE WHEN abs(r) > 270 THEN 360 - abs(r) WHEN abs(r) > 180 THEN abs(r) - 180 \
                 WHEN abs(r) > 90 THEN 180 - abs(r) ELSE abs(r) END], lambda a: {})[1])[1]",
                x.sql,
                body("a", None)
            ))
        }
    };
    let infinite = part(c, f64::is_infinite, format!("isinf({})", x.sql));
    checked(
        vec![(
            check_conditions(vec![infinite]),
            INPUT_RANGE_ERROR.to_owned(),
        )],
        result,
    )
}

/// PostgreSQL's `asind_q1(x)` of a value from 0 to 1: `asin` scaled to give exactly 30 at 0.5, or 90 less `acos` scaled to give exactly 60 there; `acosd_q1(x)`, its complement, when `complement`.
fn arcsine_quadrant(v: &str, known: Option<f64>, complement: bool) -> String {
    let (half, whole) = (bits_constant(ASIN_HALF_BITS), bits_constant(ACOS_HALF_BITS));
    let (low, high) = match complement {
        false => (
            format!("asin({v}) / {half} * 30"),
            format!("90 - acos({v}) / {whole} * 60"),
        ),
        true => (
            format!("90 - asin({v}) / {half} * 30"),
            format!("acos({v}) / {whole} * 60"),
        ),
    };
    match known {
        Some(value) if value <= ARCSINE_SWITCH => low,
        Some(_) => high,
        None => format!("CASE WHEN {v} <= 0.5 THEN {low} ELSE {high} END"),
    }
}

/// `asind` or `acosd` as PostgreSQL computes it: raising outside -1 to 1, a negative value through its positive; the branch chosen now for a constant.
fn inverse_degrees(name: &str, x: &Emitted, c: Option<f64>) -> Emitted {
    let complement = name == ARC_COSINE_DEGREES_FUNCTION;
    let branches = |v: &str, negated: &str, known: Option<f64>| {
        let positive = arcsine_quadrant(v, known, complement);
        let negative = arcsine_quadrant(negated, known.map(|value| -value), false);
        let negative = match complement {
            true => format!("90 + ({negative})"),
            false => format!("-({negative})"),
        };
        match known {
            Some(value) if value >= DOUBLE_ZERO => positive,
            Some(_) => negative,
            None => format!("CASE WHEN {v} >= 0 THEN {positive} ELSE {negative} END"),
        }
    };
    let result = match c {
        Some(value) if value.is_nan() => return double_constant(value),
        Some(value) if value.abs() <= UNIT_BOUND => branches(
            &double_constant(value).sql,
            &double_constant(-value).sql,
            Some(value),
        ),
        Some(_) => String::new(),
        None => format!(
            "list_apply([{}], lambda v: {})[1]",
            x.sql,
            branches("v", "(-v)", None)
        ),
    };
    let outside = part(
        c,
        |value| value.abs() > UNIT_BOUND,
        format!("abs({sql}) > 1 AND NOT isnan({sql})", sql = x.sql),
    );
    checked(
        vec![(
            check_conditions(vec![outside]),
            INPUT_RANGE_ERROR.to_owned(),
        )],
        result,
    )
}
