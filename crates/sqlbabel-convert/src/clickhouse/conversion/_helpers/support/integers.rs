//! Integer values: their ranges, the DuckDB type an exact result needs, and wrapping into a narrower type as ClickHouse does.

use crate::clickhouse::conversion::models::{ClickHouseType, Emitted, Literal};

/// The least and greatest value `value` may have: its known bounds, else its integer type's range.
pub(crate) fn range_of(value: &Emitted) -> Option<(i128, i128)> {
    value
        .data_type
        .range()
        .map(|range| value.bounds.unwrap_or(range))
}

/// The integer constant `value` is, if it is one.
pub(crate) fn integer_literal(value: &Emitted) -> Option<i128> {
    match value.literal {
        Some(Literal::Integer(number)) => Some(number),
        _ => None,
    }
}

/// The smallest DuckDB integer type name holding every value in `range`, `None` past 128 bits.
pub(crate) fn holding_type(range: (i128, i128)) -> Option<&'static str> {
    let (low, high) = range;
    [
        ("BIGINT", i128::from(i64::MIN), i128::from(i64::MAX)),
        ("HUGEINT", i128::MIN, i128::MAX),
    ]
    .into_iter()
    .find(|(_, min, max)| *min <= low && high <= *max)
    .map(|(name, _, _)| name)
}

/// `value` as DuckDB SQL of the type `name`, an integer constant as its digits.
pub(crate) fn as_duckdb(value: &Emitted, name: &str) -> String {
    match integer_literal(value) {
        Some(number) if number < 0 => format!("({number})"),
        Some(number) => number.to_string(),
        None if value.data_type.duckdb_name() == name => value.sql.clone(),
        None => format!("CAST({} AS {name})", value.sql),
    }
}

/// `wide`, an integer of the DuckDB type `wide_type` whose values lie in `range`, as `target` holds it: as it is when every value fits, else wrapped modulo 2^bits as ClickHouse narrows an integer.
pub(crate) fn narrowed(
    (wide, wide_type): (&str, &str),
    range: (i128, i128),
    target: &ClickHouseType,
) -> Option<String> {
    let (low, high) = target.range()?;
    let duckdb = target.duckdb_name();
    if low <= range.0 && range.1 <= high {
        return Some(match wide_type == duckdb {
            true => wide.to_owned(),
            false => format!("CAST({wide} AS {duckdb})"),
        });
    }
    let bits = u32::from(target.bits()?);
    let mask = (1u128 << bits) - 1;
    let half = match target.signed()? {
        true => 1i128 << (bits - 1),
        false => 0,
    };
    let working = holding_type((range.0.min(range.0 + half), range.1 + half))?;
    let wide = match wide_type == working {
        true => wide.to_owned(),
        false => format!("CAST({wide} AS {working})"),
    };
    Some(match half {
        0 => format!("CAST({wide} & {mask} AS {duckdb})"),
        _ => format!("CAST((({wide} + {half}) & {mask}) - {half} AS {duckdb})"),
    })
}

/// The constant `value` wrapped into `target` as ClickHouse narrows an integer.
pub(crate) fn wrapped_constant(value: i128, target: &ClickHouseType) -> Option<i128> {
    let bits = u32::from(target.bits()?);
    let modulus = 1i128.checked_shl(bits)?;
    let reduced = value.rem_euclid(modulus);
    Some(match target.signed()? && reduced >= modulus / 2 {
        true => reduced - modulus,
        false => reduced,
    })
}
