//! Random draws without a seed, as DuckDB's generator draws them over the range Databricks documents; a seeded draw, which Databricks repeats per row, is refused.

use crate::databricks::conversion::_helpers::expressions::literals::typed;
use crate::databricks::conversion::_helpers::functions::rewrites::Rewrite;
use crate::databricks::conversion::constants::{
    LAMBDA_ELEMENT, RANDSTR_ALPHABET, RANDSTR_MAX_LENGTH, UNIFORM_MAX_RANGE,
};
use crate::databricks::conversion::models::{DatabricksType, Emitted, Literal};

/// The rewrite of the random function `name`, `None` when none handles it.
pub(crate) fn random_rewrite(name: &str) -> Option<Rewrite> {
    let rewrite: Rewrite = match name {
        "RAND" | "RANDOM" => rand,
        "RANDN" => randn,
        "RANDSTR" => randstr,
        "UNIFORM" => uniform,
        _ => return None,
    };
    Some(rewrite)
}

/// `RAND()` and `RANDOM()`: a DOUBLE in [0, 1).
fn rand(values: &[Emitted]) -> Option<Emitted> {
    values
        .is_empty()
        .then(|| typed("random()".to_owned(), DatabricksType::Double))
}

/// `RANDN()`: a DOUBLE from the standard normal distribution, by the Box-Muller transform of two draws.
fn randn(values: &[Emitted]) -> Option<Emitted> {
    values.is_empty().then(|| {
        typed(
            "(sqrt(-2 * ln(1 - random())) * cos(2 * pi() * random()))".to_owned(),
            DatabricksType::Double,
        )
    })
}

/// `RANDSTR(n)` of a constant length: `n` characters each drawn from 0-9, a-z and A-Z.
fn randstr(values: &[Emitted]) -> Option<Emitted> {
    let [length] = values else { return None };
    if !matches!(
        length.data_type,
        DatabricksType::TinyInt | DatabricksType::SmallInt | DatabricksType::Int
    ) {
        return None;
    }
    let length = integer(length)?;
    if !(0..=RANDSTR_MAX_LENGTH).contains(&length) {
        return None;
    }
    let e = LAMBDA_ELEMENT;
    let count = RANDSTR_ALPHABET.len();
    Some(typed(
        format!(
            "array_to_string(list_transform(range({length}), lambda {e}: \
             substr('{RANDSTR_ALPHABET}', CAST(floor(random() * {count}) AS INTEGER) + 1, 1)), '')"
        ),
        DatabricksType::String,
    ))
}

/// `UNIFORM(a, b)` of constant bounds: for integer bounds an integer of the wider type in the closed range between them, given in either order, each equally likely; for DOUBLE bounds, or one DOUBLE and one integer, `a + (b - a) * RAND()`.
fn uniform(values: &[Emitted]) -> Option<Emitted> {
    let [low, high] = values else { return None };
    if low.data_type.is_integral() && high.data_type.is_integral() {
        let (a, b) = (integer(low)?, integer(high)?);
        let (least, most) = (a.min(b), a.max(b));
        if least < -UNIFORM_MAX_RANGE || most > UNIFORM_MAX_RANGE {
            return None;
        }
        let data_type = match integer_rank(low.data_type) >= integer_rank(high.data_type) {
            true => low.data_type,
            false => high.data_type,
        };
        let size = i128::from(most) - i128::from(least) + 1;
        if size > i128::from(UNIFORM_MAX_RANGE) {
            return None;
        }
        return Some(typed(
            format!(
                "CAST(CAST({least} AS BIGINT) + CAST(floor(random() * {size}) AS BIGINT) AS {})",
                data_type.duckdb_name()
            ),
            data_type,
        ));
    }
    let numeric = |value: &Emitted| {
        constant_number(value).is_some()
            && (value.data_type == DatabricksType::Double || value.data_type.is_integral())
    };
    if !numeric(low) || !numeric(high) {
        return None;
    }
    let (a, b) = (
        format!("CAST({} AS DOUBLE)", low.sql),
        format!("CAST({} AS DOUBLE)", high.sql),
    );
    Some(typed(
        format!("({a} + ({b} - {a}) * random())"),
        DatabricksType::Double,
    ))
}

/// The integer a constant argument is, `None` for any other argument.
fn integer(value: &Emitted) -> Option<i64> {
    match constant_number(value)?.parse::<i64>() {
        Ok(number) => Some(number),
        Err(_) => None,
    }
}

/// The number a constant argument is: a numeric literal, or one under the casts a typed literal such as `20L` or `0.5D` converts to; `None` for any other argument.
fn constant_number(value: &Emitted) -> Option<String> {
    if let Some(Literal::Number(number)) = &value.literal {
        return Some(number.clone());
    }
    let mut sql = value.sql.as_str();
    while let Some(inner) = sql.strip_prefix("CAST(") {
        let inner = inner.strip_suffix(')')?;
        sql = &inner[..inner.rfind(" AS ")?];
    }
    let digits = sql.strip_prefix('-').unwrap_or(sql);
    let (whole, fraction) = digits.split_once('.').unwrap_or((digits, "0"));
    let decimal = |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
    (sql != value.sql && decimal(whole) && decimal(fraction)).then(|| sql.to_owned())
}

/// The order of an integer type by width, which UNIFORM's result takes the wider of.
fn integer_rank(data_type: DatabricksType) -> u8 {
    match data_type {
        DatabricksType::TinyInt => 1,
        DatabricksType::SmallInt => 2,
        DatabricksType::Int => 3,
        _ => 4,
    }
}
