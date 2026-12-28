//! String operators: `LIKE` and `NOT LIKE` against a constant pattern, `||`, `concat` and `toStringCutToZero`.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::clickhouse::conversion::_helpers::expressions::conversions::float_text;
use crate::clickhouse::conversion::_helpers::expressions::dispatch::expression;
use crate::clickhouse::conversion::_helpers::expressions::literals::{
    predicate, quoted_text, text_constant,
};
use crate::clickhouse::conversion::_helpers::support::scope::Site;
use crate::clickhouse::conversion::_helpers::support::tree::{
    field, flag, outside, outside_function, understood,
};
use crate::clickhouse::conversion::constants::{MAX_INTEGER_BITS, STRING_RULE};
use crate::clickhouse::conversion::models::{ClickHouseType, Emitted, Literal};

/// `x [NOT] LIKE 'pattern'` of a `String`: `%` and `_` match as in DuckDB, which also reads `_` as one character; a pattern with a backslash, which ClickHouse reads as an escape, is refused.
pub(crate) fn like(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let like = understood(payload, "like", &["left", "right", "negated"])?;
    let value = expression(field(like, "left"), site)?;
    let pattern = expression(field(like, "right"), site)?;
    let Some(Literal::Text(text)) = &pattern.literal else {
        return Err(outside(
            "like",
            "no rule matches a pattern that is no constant".to_owned(),
        ));
    };
    if value.data_type != ClickHouseType::String || text.contains('\\') {
        return Err(outside(
            "like",
            "no rule matches this text or a pattern with an escape".to_owned(),
        ));
    }
    let _rule = site.log.rule(STRING_RULE);
    let operator = match flag(like, "negated") {
        true => "NOT LIKE",
        false => "LIKE",
    };
    Ok(predicate(
        format!("({} {operator} {})", value.sql, quoted_text(text)),
        value.nullable,
    ))
}

/// `a || b` of two `String`s: NULL when either is.
pub(crate) fn concat(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let concat = understood(payload, "concat", &["left", "right"])?;
    let left = expression(field(concat, "left"), site)?;
    let right = expression(field(concat, "right"), site)?;
    if left.data_type != ClickHouseType::String || right.data_type != ClickHouseType::String {
        return Err(outside("concat", "no rule joins these types".to_owned()));
    }
    let _rule = site.log.rule(STRING_RULE);
    Ok(Emitted::typed(
        format!("({} || {})", left.sql, right.sql),
        ClickHouseType::String,
        left.nullable || right.nullable,
    ))
}

/// `concat(...)`: each value as ClickHouse writes it as text, joined; NULL when any is, `''` with none.
pub(crate) fn concat_call(
    name: &str,
    arguments: &[Emitted],
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let mut parts: Vec<String> = Vec::with_capacity(arguments.len());
    for value in arguments {
        parts.push(match value.data_type {
            ClickHouseType::String => value.sql.clone(),
            ClickHouseType::Float64 => float_text(value),
            ClickHouseType::Integer { bits, .. } if bits <= MAX_INTEGER_BITS => {
                format!("CAST({} AS VARCHAR)", value.sql)
            }
            ref data_type => {
                return Err(outside_function(
                    name,
                    format!("no rule writes {} as text here", data_type.written()),
                ));
            }
        });
    }
    let _rule = site.log.rule(STRING_RULE);
    let sql = match parts.as_slice() {
        [] => "''".to_owned(),
        [only] => only.clone(),
        _ => format!("({})", parts.join(" || ")),
    };
    Ok(Emitted::typed(
        sql,
        ClickHouseType::String,
        arguments.iter().any(|value| value.nullable),
    ))
}

/// `toStringCutToZero(s)`: a `String` or `FixedString` up to its first zero byte, as a `String`.
pub(crate) fn cut_to_zero(
    name: &str,
    arguments: &[Emitted],
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let [value] = arguments else {
        return Err(outside_function(
            name,
            "no rule takes these arguments".to_owned(),
        ));
    };
    if !value.data_type.is_text() {
        return Err(outside_function(
            name,
            format!("no rule cuts {} at a zero byte", value.data_type.written()),
        ));
    }
    let _rule = site.log.rule(STRING_RULE);
    if let Some(Literal::Text(text)) = &value.literal {
        return Ok(text_constant(text.split('\0').next().unwrap_or_default()));
    }
    Ok(Emitted::typed(
        format!("split_part({}, chr(0), 1)", value.sql),
        ClickHouseType::String,
        value.nullable,
    ))
}
