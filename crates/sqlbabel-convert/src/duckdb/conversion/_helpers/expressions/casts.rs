//! `CAST`, `TRY_CAST` and `::` as BigQuery's `CAST` or `SAFE_CAST`, guarded, folded or refused.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::expressions::datetimes::temporal_cast;
use crate::duckdb::conversion::_helpers::expressions::dispatch::{constant, expression};
use crate::duckdb::conversion::_helpers::expressions::intervals::{
    interval_constant, interval_text,
};
use crate::duckdb::conversion::_helpers::expressions::json::parsed_json;
use crate::duckdb::conversion::_helpers::expressions::json_numbers::{
    number_condition, number_value_text, printed_double, printed_double_sql,
};
use crate::duckdb::conversion::_helpers::expressions::lists::{to_array, to_list};
use crate::duckdb::conversion::_helpers::expressions::literals::{
    decimal, fits, integer_value, numeric_fits,
};
use crate::duckdb::conversion::_helpers::expressions::operators::computed;
use crate::duckdb::conversion::_helpers::expressions::structs::struct_cast;
use crate::duckdb::conversion::_helpers::expressions::temporal::{
    temporal_text, unit_cast, unit_type, zoned_timestamp,
};
use crate::duckdb::conversion::_helpers::support::guards::{Bounds, Outside, bounded, doubled};
use crate::duckdb::conversion::_helpers::support::scope::Site;
use crate::duckdb::conversion::_helpers::support::text::string_literal;
use crate::duckdb::conversion::_helpers::support::tree::{
    field, node_kind, outside, refused, refused_function, understood,
};
use crate::duckdb::conversion::constants::{
    CAST_RULE, DOUBLE_TEXT_DIVERGENCE, DOUBLE_TEXT_ERROR, INTEGER_CAST_LIMIT,
    INTEGER_DIVISION_OPERATOR, INTEGER_OVERFLOW_ERROR, JSON_DECIMAL_MAX_SCALE,
    JSON_DECIMAL_RANGE_ERROR, JSON_EXPONENT_DIGITS, JSON_NUMBER_KIND_ERROR,
    JSON_NUMBER_RAISE_DIVERGENCE, MAX_ARRAY_SIZE, MAX_DECIMAL_PRECISION, MAX_INTEGER_TEXT_DIGITS,
    STRUCT_TYPE, TEXT_RAISE_DIVERGENCE, TRY_CAST_KIND, TRY_JSON_NUMBER_REFUSAL, TRY_TEXT_REFUSAL,
    TRY_WIDE_DECIMAL_REFUSAL, UUID_HEX_DIGITS,
};
use crate::duckdb::conversion::models::{Constant, DuckdbType, Element, Emitted};

/// The scale DuckDB gives a DECIMAL written without one, and the precision.
const DEFAULT_DECIMAL: (u8, u8) = (18, 3);
/// How a guard words text DuckDB cannot read as the target integer type: as BigQuery's own rejection, a NumberText error.
const INTEGER_TEXT_ERROR: &str = "Bad int64 value";
/// A guard's message where DuckDB raises on text it cannot read as a BLOB, worded as DuckDB's own error.
const BLOB_TEXT_ERROR: &str = "Conversion Error: Invalid hex escape code encountered in string -> blob conversion: the text holds a non-ASCII character or a backslash starting no \\xHH escape";
/// Why a guard raises on DECIMAL text DuckDB may read and BigQuery cannot read alike.
const UNREAD_DECIMAL_TEXT: &str = "DuckDB reads this DECIMAL text, with an underscore, 30 digits in a row or a number with an exponent, where BigQuery cannot read it alike";
/// The most digits after the point a NUMERIC holds.
const NUMERIC_SCALE: u8 = 9;
/// The most digits before the point a NUMERIC holds.
const NUMERIC_WHOLE_DIGITS: u8 = 29;

/// A whole decimal whose declared range does not fit NUMERIC.
pub(crate) fn wide_whole(data_type: DuckdbType) -> bool {
    matches!(data_type, DuckdbType::Decimal { precision, scale: 0 } if precision > NUMERIC_WHOLE_DIGITS)
}

/// A regular expression for number text DuckDB may read where BigQuery's BIGNUMERIC cannot, or can only by rounding twice: underscores between digits, a binary prefix for integers, 30 digits in a row, or an exponent: of two digits for integers, and any after a number for a DECIMAL, which DuckDB reads by rules of its own: it checks the width on the digits before the exponent applies, and can return a value past the width.
fn unread_text_pattern(integer: bool) -> &'static str {
    match integer {
        true => r"r'_|\A[ \t\n\v\f\r]*0[bB]|[0-9]{30}|[eE][+-]?0*[1-9][0-9]'",
        false => r"r'_|[0-9]{30}|[0-9.][eE]'",
    }
}

/// A `cast` or `try_cast` node.
pub(crate) fn cast(kind: &str, payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let node = understood(payload, kind, &["this", "to"])?;
    if let Some(unit) = unit_type(field(node, "to")) {
        let value = expression(field(node, "this"), site)?;
        let _rule = site.log.rule(CAST_RULE);
        return unit_cast(value, unit, kind == TRY_CAST_KIND, site);
    }
    if field(node, "to").get("data_type").and_then(Value::as_str) == Some(STRUCT_TYPE) {
        let value = expression(field(node, "this"), site)?;
        let _rule = site.log.rule(CAST_RULE);
        return struct_cast(value, field(node, "to"), kind == TRY_CAST_KIND, site);
    }
    let target = target_type(field(node, "to"))?;
    let value = expression(field(node, "this"), site)?;
    let _rule = site.log.rule(CAST_RULE);
    converted(value, target, kind == TRY_CAST_KIND, site)
}

/// Only the selected result arm of a projected CASE is guaranteed to evaluate ERROR.
pub(crate) fn diagnostic_arm(arm: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    if let Some(("cast", payload)) = node_kind(arm)
        && let Some(message) = integer_error(&payload["this"])?
    {
        let node = understood(payload, "cast", &["this", "to"])?;
        let target = target_type(field(node, "to"))?;
        numeric_fits(target)?;
        let _rule = site.log.rule(CAST_RULE);
        let sql = format!(
            "IFNULL(CAST(NULL AS {}), ERROR({}))",
            target.bigquery_name(),
            string_literal(message)
        );
        return Ok(computed(sql, target, true));
    }
    expression(arm, site)
}

/// DuckDB's quoted NULL type in a diagnostic expression.
pub(crate) fn null_type(node: &Value) -> bool {
    matches!(node["data_type"].as_str(), Some("custom"))
        && matches!(node["name"].as_str(), Some("NULL"))
}

/// A diagnostic cast to INTEGER fails before the enclosing `"NULL"` cast can run.
fn integer_error(node: &Value) -> Result<Option<&str>, Refusal> {
    if let Some(("cast", null)) = node_kind(node)
        && null_type(&null["to"])
        && let Some(("cast", integer)) = node_kind(&null["this"])
        && matches!(integer["to"]["data_type"].as_str(), Some("int"))
        && let Some(("literal", text)) = node_kind(&integer["this"])
        && matches!(text["literal_type"].as_str(), Some("string"))
        && let Some(message) = text["value"].as_str()
        && message.starts_with(|c: char| c.is_ascii_alphabetic())
        && message.contains(':')
    {
        understood(null, "cast", &["this", "to"])?;
        understood(integer, "cast", &["this", "to"])?;
        understood(text, "literal", &["literal_type", "value"])?;
        target_type(&integer["to"])?;
        return Ok(Some(message));
    }
    Ok(None)
}

/// `TRY(expr)`, where the errors DuckDB turns into NULL are known to be the ones the BigQuery form turns into NULL: a cast of a column or literal to a scalar type other than a date or time, converted as `TRY_CAST` (a list, array or struct cast would turn each bad element into NULL, where TRY makes the whole value NULL); or an integer division of columns and literals, folded when both are known, else in BIGINT as `SAFE.DIV`, which returns NULL for a zero divisor and for the one quotient past BIGINT, the two DuckDB raises on.
pub(crate) fn attempted(args: &[Value], site: Site<'_>) -> Result<Emitted, Refusal> {
    let refusal = || {
        refused_function(
            "try",
            "no rule shows which errors of this expression TRY turns into NULL: TRY converts a cast or an integer division of columns and literals".to_owned(),
        )
    };
    let [argument] = args else {
        return Err(refusal());
    };
    match node_kind(argument) {
        Some(("cast", payload)) if plain(&payload["this"]) => {
            if payload["to"].get("data_type").and_then(Value::as_str) == Some(STRUCT_TYPE) {
                return Err(refusal());
            }
            let target = target_type(&payload["to"])?;
            if target.is_temporal()
                || matches!(target, DuckdbType::List(_) | DuckdbType::Array { .. })
            {
                return Err(refusal());
            }
            cast(TRY_CAST_KIND, payload, site)
        }
        Some(("operator", payload))
            if payload["operator"]["var"]["this"] == INTEGER_DIVISION_OPERATOR
                && plain(&payload["this"])
                && plain(&payload["expression"]) =>
        {
            let left = expression(&payload["this"], site)?;
            let right = expression(&payload["expression"], site)?;
            let quotient = expression(argument, site)?;
            match (
                left.constant.is_some() && right.constant.is_some(),
                left.data_type,
                right.data_type,
                quotient.data_type,
            ) {
                (_, left_type, right_type, _)
                    if !left_type.is_integer() || !right_type.is_integer() =>
                {
                    Err(refusal())
                }
                (true, ..) if quotient.constant.is_some() => Ok(quotient),
                (true, ..) => Ok(constant(Constant::Null, quotient.data_type)),
                (
                    false,
                    DuckdbType::Signed { .. },
                    DuckdbType::Signed { .. },
                    DuckdbType::BIGINT,
                ) => Ok(computed(
                    format!("SAFE.DIV({}, {})", left.sql, right.sql),
                    DuckdbType::BIGINT,
                    true,
                )),
                _ => Err(refusal()),
            }
        }
        _ => Err(refusal()),
    }
}

/// Whether `node` is a column or a literal, which raises no error of its own.
fn plain(node: &Value) -> bool {
    match node_kind(node) {
        Some(("column" | "literal" | "boolean" | "null", _)) => true,
        Some(("neg", payload)) => {
            matches!(node_kind(&payload["this"]), Some(("literal", _)))
        }
        _ => false,
    }
}

/// The DuckDB type a cast's `to` names, among those BigQuery holds.
pub(crate) fn target_type(to: &Value) -> Result<DuckdbType, Refusal> {
    let Some(name) = to.get("data_type").and_then(Value::as_str) else {
        return Err(refused("cast", "the cast names no type".to_owned()));
    };
    let length = |key: &str| to.get(key).and_then(Value::as_u64);
    let integer = |bits: u8| match length("length") {
        None => Ok(DuckdbType::Signed { bits }),
        Some(_) => Err(outside(
            "cast",
            format!("no rule converts an integer type with a length, as `{name}` is written"),
        )),
    };
    match name {
        "boolean" => Ok(DuckdbType::Boolean),
        "tiny_int" => integer(8),
        "small_int" => integer(16),
        "int" => integer(32),
        "big_int" => integer(64),
        "int128" => Ok(DuckdbType::Hugeint),
        "uint8" => Ok(DuckdbType::Unsigned { bits: 8 }),
        "uint16" => Ok(DuckdbType::Unsigned { bits: 16 }),
        "uint32" => Ok(DuckdbType::Unsigned { bits: 32 }),
        "uint64" => Ok(DuckdbType::Unsigned { bits: 64 }),
        "double" => Ok(DuckdbType::Double),
        "decimal" => {
            let precision = length("precision").map_or(DEFAULT_DECIMAL.0, |value| {
                u8::try_from(value).unwrap_or(u8::MAX)
            });
            let scale = match length("precision") {
                None => DEFAULT_DECIMAL.1,
                Some(_) => {
                    length("scale").map_or(0, |value| u8::try_from(value).unwrap_or(u8::MAX))
                }
            };
            match precision <= MAX_DECIMAL_PRECISION && scale <= precision && precision > 0 {
                true => Ok(DuckdbType::Decimal { precision, scale }),
                false => Err(outside(
                    "cast",
                    format!("DECIMAL({precision}, {scale}) is no DuckDB type"),
                )),
            }
        }
        "var_char" | "char" | "text" | "string" | "text_with_length" => Ok(DuckdbType::Varchar),
        "blob" | "binary" | "var_binary" => Ok(DuckdbType::Blob),
        "json" => Ok(DuckdbType::Json),
        "date" => Ok(DuckdbType::Date),
        "timestamp" | "time" if length("precision").is_some() => Err(outside(
            "cast",
            format!("no rule converts a {name} with a precision"),
        )),
        "timestamp" if zoned(to) => Ok(DuckdbType::TimestampTz),
        "timestamp" => Ok(DuckdbType::Timestamp),
        "time" if zoned(to) => Err(outside(
            "cast",
            "TIMETZ is a time of day with an offset, which BigQuery has no type for".to_owned(),
        )),
        "time" => Ok(DuckdbType::Time),
        "interval" => Ok(DuckdbType::Interval),
        "list" => match target_type(to.get("element_type").unwrap_or(&Value::Null))? {
            DuckdbType::List(_) => Err(outside(
                "cast",
                "BigQuery holds no array of arrays, which a list of lists needs".to_owned(),
            )),
            DuckdbType::Array { .. } => Err(outside(
                "cast",
                "BigQuery holds no array of arrays, which a list of arrays needs".to_owned(),
            )),
            element => Element::of(element).map(DuckdbType::List).ok_or_else(|| {
                outside(
                    "cast",
                    format!("no rule converts a list of {} elements", element.name()),
                )
            }),
        },
        "array" => {
            let element = target_type(to.get("element_type").unwrap_or(&Value::Null))?;
            match (Element::of(element), length("dimension")) {
                (Some(element), Some(size @ 1..=MAX_ARRAY_SIZE)) => Ok(DuckdbType::Array {
                    element,
                    size: size as u32,
                }),
                (None, _) => Err(outside(
                    "cast",
                    "BigQuery holds no array of arrays, which an array of lists or arrays needs"
                        .to_owned(),
                )),
                (Some(_), _) => Err(outside(
                    "cast",
                    format!(
                        "no rule converts an array of other than 1 to {MAX_ARRAY_SIZE} elements"
                    ),
                )),
            }
        }
        "uuid" => Ok(DuckdbType::Uuid),
        "float" => Err(outside(
            "cast",
            "FLOAT is a 32-bit float, which BigQuery has no type for".to_owned(),
        )),
        name => Err(outside(
            "cast",
            format!("no rule converts to the {name} type yet"),
        )),
    }
}

/// Whether a serialised `timestamp` or `time` type carries a zone.
fn zoned(to: &Value) -> bool {
    to.get("timezone").and_then(Value::as_bool).unwrap_or(false)
}

/// `value` converted to `target` as DuckDB's `CAST` converts it, or as `TRY_CAST` does when `try_cast`.
pub(crate) fn converted(
    value: Emitted,
    target: DuckdbType,
    try_cast: bool,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    if wide_whole(target) {
        let whole = match &value.constant {
            Some(Constant::Null) => return Ok(constant(Constant::Null, target)),
            Some(Constant::Int(n)) => Some(*n),
            Some(Constant::Text(text)) => integer_text(text),
            _ => None,
        };
        if let Some(n) = whole
            && n.unsigned_abs() < 10u128.pow(u32::from(NUMERIC_WHOLE_DIGITS))
        {
            return Ok(constant(Constant::Decimal(n), target));
        }
    }
    numeric_fits(target)?;
    let source = value.data_type;
    if let Some(Constant::Null) = value.constant {
        return Ok(constant(Constant::Null, target));
    }
    if source == target {
        return Ok(value);
    }
    if let Some((read, query)) = &value.json_read
        && *read == value.sql
        && matches!(target, DuckdbType::Double | DuckdbType::Decimal { .. })
    {
        return json_number(query, target, try_cast, site);
    }
    match (source, target) {
        (DuckdbType::List(_) | DuckdbType::Array { .. }, DuckdbType::List(_)) => {
            to_list(value, target, try_cast, site)
        }
        (DuckdbType::List(_) | DuckdbType::Array { .. }, DuckdbType::Array { .. }) => {
            to_array(value, target, try_cast, site)
        }
        (_, target) if target.is_integer() => to_integer(value, target, try_cast, site),
        (_, DuckdbType::Double) => to_double(value, try_cast, site),
        (_, DuckdbType::Decimal { .. }) => to_decimal(value, target, try_cast, site),
        (DuckdbType::Varchar, DuckdbType::Uuid) => to_uuid(value, try_cast),
        (DuckdbType::Uuid, DuckdbType::Varchar) => Ok(retyped(value, target)),
        (DuckdbType::Json, DuckdbType::Varchar) => Ok(Emitted {
            data_type: DuckdbType::Varchar,
            ..value
        }),
        (_, DuckdbType::Varchar) => to_text(value, site),
        (DuckdbType::Varchar, DuckdbType::Json) if try_cast && value.constant.is_none() => {
            Err(refused("try_cast", TRY_TEXT_REFUSAL.to_owned()))
        }
        (DuckdbType::Varchar, DuckdbType::Json) => parsed_json(value, site),
        (_, DuckdbType::Boolean) => to_boolean(value, try_cast, site),
        (DuckdbType::Varchar | DuckdbType::Blob, DuckdbType::Blob) => to_blob(value, try_cast),
        (DuckdbType::Varchar, DuckdbType::Interval) => match &value.constant {
            Some(Constant::Text(text)) => match interval_text(text) {
                Some(span) => Ok(interval_constant(span, "cast", site)),
                None => Err(refused(
                    "cast",
                    format!("no rule reads `{text}` as an interval as DuckDB does"),
                )),
            },
            None if !try_cast => {
                site.log.divergence(TEXT_RAISE_DIVERGENCE, "cast");
                site.log.divergence(
                    crate::duckdb::conversion::constants::TEMPORAL_RANGE_DIVERGENCE,
                    "cast",
                );
                let sql = format!(
                    r"WITH(t AS LOWER({}), n AS CAST(REGEXP_EXTRACT(t, r'^-?[0-9]+') AS INT64), u AS REGEXP_EXTRACT(t, r'^-?[0-9]+ (month|day|hour|minute|second)s?$'), CASE WHEN t IS NULL THEN NULL WHEN u = 'month' THEN INTERVAL n MONTH WHEN u = 'day' THEN INTERVAL n DAY WHEN u = 'hour' THEN INTERVAL n HOUR WHEN u = 'minute' THEN INTERVAL n MINUTE WHEN u = 'second' THEN INTERVAL n SECOND ELSE ERROR('Invalid interval text') END)",
                    value.sql
                );
                Ok(computed(sql, target, true))
            }
            _ => Err(unconverted(source, target)),
        },
        (DuckdbType::Varchar, target) if target.is_temporal() => match &value.constant {
            Some(Constant::Text(text)) => temporal_text(text, target, try_cast, site),
            _ if try_cast => Err(refused("try_cast", TRY_TEXT_REFUSAL.to_owned())),
            _ if target == DuckdbType::TimestampTz => Ok(zoned_timestamp(&value.sql, false, site)),
            _ => {
                site.log.divergence(TEXT_RAISE_DIVERGENCE, &target.name());
                Ok(computed(
                    format!("CAST({} AS {})", value.sql, target.bigquery_name()),
                    target,
                    true,
                ))
            }
        },
        (source, target) if source.is_temporal() && target.is_temporal() => {
            temporal_cast(value, target, site)
        }
        (source, target) => Err(unconverted(source, target)),
    }
}

/// A JSON value read, cast to a DOUBLE or DECIMAL from the JSON text `query` gives of it, as DuckDB reads the number it prints: NULL for a JSON null, a raise for a string, boolean, array or object, and a raise for a real DuckDB prints in exponent form past the DECIMAL's range, which DuckDB casts unbounded by the precision.
fn json_number(
    query: &str,
    target: DuckdbType,
    try_cast: bool,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    if try_cast {
        return Err(refused("try_cast", TRY_JSON_NUMBER_REFUSAL.to_owned()));
    }
    site.log.divergence(JSON_NUMBER_RAISE_DIVERGENCE, "cast");
    let number = |value: &str| {
        format!(
            "WITH(q AS {query}, CASE WHEN q IS NULL OR q = 'null' THEN NULL WHEN {number} THEN {value} ELSE ERROR({kind}) END)",
            number = number_condition("q"),
            kind = string_literal(JSON_NUMBER_KIND_ERROR),
        )
    };
    let DuckdbType::Decimal { precision, scale } = target else {
        return Ok(computed(
            number("IF(q = '-0', 0.0, CAST(q AS FLOAT64))"),
            DuckdbType::Double,
            true,
        ));
    };
    if scale > JSON_DECIMAL_MAX_SCALE {
        return Err(outside(
            "cast",
            format!(
                "no rule rounds a JSON number to a scale past {JSON_DECIMAL_MAX_SCALE}, where BigQuery's BIGNUMERIC would round it twice"
            ),
        ));
    }
    let cast = match try_cast {
        true => "SAFE_CAST",
        false => "CAST",
    };
    let past = precision.saturating_sub(scale).max(JSON_EXPONENT_DIGITS);
    let value = number(&format!(
        "IF(REGEXP_CONTAINS(q, r'[.eE]') AND ABS(CAST(q AS FLOAT64)) >= 1e{past}, ERROR({range}), \
         ROUND({cast}({} AS BIGNUMERIC), {scale}))",
        number_value_text("q"),
        range = string_literal(JSON_DECIMAL_RANGE_ERROR),
    ));
    let message = format!("numeric overflow casting to {}", target.name());
    let outcome = match try_cast {
        true => Outside::Null,
        false => Outside::Raise(&message),
    };
    let guarded = limited(
        value,
        target,
        10i128.pow(u32::from(precision - scale)),
        outcome,
    );
    Ok(computed(
        format!("CAST({} AS NUMERIC)", guarded.sql),
        target,
        true,
    ))
}

fn to_integer(
    value: Emitted,
    target: DuckdbType,
    try_cast: bool,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let (low, high) = target.integer_range().unwrap_or((i128::MIN, i128::MAX));
    let overflow = format!(
        "{INTEGER_OVERFLOW_ERROR} casting to {}",
        target.physical_name()
    );
    let outcome = match try_cast {
        true => Outside::Null,
        false => Outside::Raise(&overflow),
    };
    let known = match (&value.constant, value.data_type) {
        (Some(Constant::Int(number)), _) => Some(*number),
        (Some(Constant::Bool(flag)), _) => Some(i128::from(*flag)),
        (Some(Constant::Decimal(unscaled)), DuckdbType::Decimal { scale, .. }) => {
            Some(rounded_away(*unscaled, scale))
        }
        (Some(Constant::Double(number)), _)
            if number.is_finite() && number.abs() < INTEGER_CAST_LIMIT =>
        {
            Some(number.round_ties_even() as i128)
        }
        (Some(Constant::Text(text)), _) if spaced_negative_zero(text, low) => {
            if try_cast {
                return Ok(constant(Constant::Null, target));
            }
            None
        }
        (Some(Constant::Text(text)), _) => integer_text(text),
        _ => None,
    };
    if let Some(number) = known.filter(|number| fits(*number, target)) {
        return integer_value(number, target);
    }
    if try_cast && known.is_some() {
        return Ok(constant(Constant::Null, target));
    }
    match value.data_type {
        source if source.is_integer() => {
            let (from, to) = source.integer_range().unwrap_or((i128::MIN, i128::MAX));
            match from >= low && to <= high {
                true => Ok(retyped(value, target)),
                false => Ok(bounded(value.sql, target, Bounds { low, high, outside: outcome }, site)),
            }
        }
        DuckdbType::Boolean => Ok(computed(format!("CAST({} AS INT64)", value.sql), target, true)),
        DuckdbType::Decimal { precision, scale } => {
            let whole = 10i128.pow(u32::from(precision - scale));
            if try_cast && whole > i128::from(i64::MAX) && high > i128::from(i64::MAX) {
                return Err(refused("try_cast", TRY_WIDE_DECIMAL_REFUSAL.to_owned()));
            }
            let cast = if try_cast { "SAFE_CAST" } else { "CAST" };
            let sql = format!("{cast}({} AS INT64)", value.sql);
            match -whole >= low && whole <= high {
                true => Ok(computed(sql, target, true)),
                false => Ok(bounded(sql, target, Bounds { low, high, outside: outcome }, site)),
            }
        }
        DuckdbType::Varchar if !try_cast => {
            site.log.divergence(TEXT_RAISE_DIVERGENCE, &target.name());
            let message = format!("{INTEGER_TEXT_ERROR}: the text is outside {}", target.physical_name());
            let bounds = Bounds {
                low,
                high,
                outside: Outside::Raise(&message),
            };
            Ok(bounded(format!("CAST({} AS INT64)", value.sql), target, bounds, site))
        }
        DuckdbType::Varchar => Err(refused("try_cast", TRY_TEXT_REFUSAL.to_owned())),
        DuckdbType::Double => Err(outside(
            "cast",
            "DuckDB rounds a DOUBLE half to even when casting it to an integer and BigQuery half away from zero, and they raise different errors for NaN and infinities".to_owned(),
        )),
        source => Err(unconverted(source, target)),
    }
}

fn to_double(value: Emitted, try_cast: bool, site: Site<'_>) -> Result<Emitted, Refusal> {
    match (&value.constant, value.data_type) {
        (Some(Constant::Text(text)), _) => match double_text(text) {
            Some(number) => Ok(constant(Constant::Double(number), DuckdbType::Double)),
            None => text_to_double(value, try_cast, site),
        },
        (Some(Constant::Bool(flag)), _) => Ok(constant(
            Constant::Double(f64::from(u8::from(*flag))),
            DuckdbType::Double,
        )),
        (_, DuckdbType::Varchar) => text_to_double(value, try_cast, site),
        (_, source) if source.is_numeric() => doubled("cast", &value),
        (_, source) => Err(unconverted(source, DuckdbType::Double)),
    }
}

/// Text read as a DOUBLE: BigQuery also reads hexadecimal, which DuckDB rejects, so a guard rejects it.
fn text_to_double(value: Emitted, try_cast: bool, site: Site<'_>) -> Result<Emitted, Refusal> {
    if try_cast {
        return Err(outside(
            "try_cast",
            "DuckDB's TRY_CAST reads text such as '1_000' as a DOUBLE where BigQuery's SAFE_CAST gives NULL".to_owned(),
        ));
    }
    site.log.divergence(TEXT_RAISE_DIVERGENCE, "DOUBLE");
    let message = string_literal(&format!(
        "{DOUBLE_TEXT_ERROR}: DuckDB reads no hexadecimal DOUBLE"
    ));
    Ok(computed(
        format!(
            "IF(REGEXP_CONTAINS({}, r'^\\s*[+-]?0[xX]'), ERROR({message}), CAST({} AS FLOAT64))",
            value.sql, value.sql
        ),
        DuckdbType::Double,
        true,
    ))
}

fn to_decimal(
    value: Emitted,
    target: DuckdbType,
    try_cast: bool,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let DuckdbType::Decimal { precision, scale } = target else {
        return Err(unconverted(value.data_type, target));
    };
    let limit = 10i128.pow(u32::from(precision));
    let known = match (&value.constant, value.data_type) {
        (Some(Constant::Int(number)), _) => number.checked_mul(10i128.pow(u32::from(scale))),
        (Some(Constant::Bool(flag)), _) => Some(i128::from(*flag) * 10i128.pow(u32::from(scale))),
        (Some(Constant::Decimal(unscaled)), DuckdbType::Decimal { scale: from, .. }) => {
            rescaled(*unscaled, from, scale)
        }
        (Some(Constant::Text(text)), _) => decimal_text_value(text, scale),
        _ => None,
    };
    if let Some(unscaled) = known {
        return match (unscaled.abs() < limit, try_cast) {
            (true, _) => decimal(unscaled, target),
            (false, true) => Ok(constant(Constant::Null, target)),
            (false, false) => Err(refused(
                "cast",
                format!(
                    "the value is outside {}, so DuckDB raises when converting",
                    target.name()
                ),
            )),
        };
    }
    let whole = 10i128.pow(u32::from(precision - scale));
    let message = format!("numeric overflow casting to {}", target.name());
    let outcome = match try_cast {
        true => Outside::Null,
        false => Outside::Raise(&message),
    };
    match value.data_type {
        source if source.is_integer() => {
            let (from, to) = source.integer_range().unwrap_or((i128::MIN, i128::MAX));
            let sql = format!("CAST({} AS NUMERIC)", value.sql);
            match from > -whole && to < whole {
                true => Ok(computed(sql, target, true)),
                false => Ok(bounded(
                    sql,
                    target,
                    Bounds {
                        low: 1 - whole,
                        high: whole - 1,
                        outside: outcome,
                    },
                    site,
                )),
            }
        }
        DuckdbType::Decimal {
            precision: from_precision,
            scale: from_scale,
        } => {
            let sql = match from_scale > scale {
                true => format!("ROUND({}, {scale})", value.sql),
                false => value.sql.clone(),
            };
            match from_precision - from_scale < precision - scale {
                true => Ok(computed(sql, target, from_scale > scale || value.atomic)),
                false => Ok(limited(sql, target, whole, outcome)),
            }
        }
        DuckdbType::Varchar if try_cast => Err(refused("try_cast", TRY_TEXT_REFUSAL.to_owned())),
        DuckdbType::Varchar
            if scale <= NUMERIC_SCALE && precision - scale <= NUMERIC_WHOLE_DIGITS =>
        {
            site.log.divergence(TEXT_RAISE_DIVERGENCE, &target.name());
            let x = &value.sql;
            let sql = format!(
                "IF(REGEXP_CONTAINS({x}, {}), ERROR({}), ROUND(CAST({x} AS BIGNUMERIC), {scale}))",
                unread_text_pattern(false),
                string_literal(&format!("Bad BIGNUMERIC value: {UNREAD_DECIMAL_TEXT}"))
            );
            let guarded = limited(sql, target, whole, outcome);
            Ok(computed(
                format!("CAST({} AS NUMERIC)", guarded.sql),
                target,
                true,
            ))
        }
        source => Err(outside(
            "cast",
            format!(
                "no rule shows BigQuery rounds a {} to {} as DuckDB does",
                source.name(),
                target.name()
            ),
        )),
    }
}

fn to_text(value: Emitted, site: Site<'_>) -> Result<Emitted, Refusal> {
    let text = match (&value.constant, value.data_type) {
        (Some(Constant::Int(number)), _) => Some(number.to_string()),
        (Some(Constant::Double(number)), _) => Some(printed_double(*number).ok_or_else(|| {
            outside(
                "cast",
                "cannot reproduce DuckDB's DOUBLE text for this value".to_owned(),
            )
        })?),
        (Some(Constant::Bool(flag)), _) => Some(flag.to_string()),
        (Some(Constant::Decimal(unscaled)), DuckdbType::Decimal { scale, .. }) => {
            Some(crate::duckdb::conversion::_helpers::support::text::decimal_text(*unscaled, scale))
        }
        _ => None,
    };
    if let Some(text) = text {
        return Ok(constant(Constant::Text(text), DuckdbType::Varchar));
    }
    match value.data_type {
        source if source.is_integer() || source == DuckdbType::Boolean => Ok(computed(
            format!("CAST({} AS STRING)", value.sql),
            DuckdbType::Varchar,
            true,
        )),
        DuckdbType::Decimal { scale: 0, .. } => Ok(computed(
            format!("CAST({} AS STRING)", value.sql),
            DuckdbType::Varchar,
            true,
        )),
        DuckdbType::Decimal { scale, .. } => Ok(computed(
            format!("FORMAT('%.{scale}f', {})", value.sql),
            DuckdbType::Varchar,
            true,
        )),
        DuckdbType::Double => {
            site.log.divergence(DOUBLE_TEXT_DIVERGENCE, "cast");
            Ok(computed(
                printed_double_sql(&value.sql),
                DuckdbType::Varchar,
                true,
            ))
        }
        source => Err(outside(
            "cast",
            format!(
                "DuckDB writes a {} as text in a way no rule shows BigQuery writes alike",
                source.name()
            ),
        )),
    }
}

fn to_boolean(value: Emitted, try_cast: bool, site: Site<'_>) -> Result<Emitted, Refusal> {
    match (&value.constant, value.data_type) {
        (Some(Constant::Int(number)), _) => {
            return Ok(constant(Constant::Bool(*number != 0), DuckdbType::Boolean));
        }
        (Some(Constant::Text(text)), _)
            if text.eq_ignore_ascii_case("true") || text.eq_ignore_ascii_case("false") =>
        {
            return Ok(constant(
                Constant::Bool(text.eq_ignore_ascii_case("true")),
                DuckdbType::Boolean,
            ));
        }
        _ => {}
    }
    match value.data_type {
        source if source.is_integer() => Ok(computed(
            format!("CAST({} AS BOOL)", value.sql),
            DuckdbType::Boolean,
            true,
        )),
        DuckdbType::Varchar if !try_cast => {
            site.log.divergence(TEXT_RAISE_DIVERGENCE, "BOOLEAN");
            Ok(computed(
                format!("CAST({} AS BOOL)", value.sql),
                DuckdbType::Boolean,
                true,
            ))
        }
        source => Err(unconverted(source, DuckdbType::Boolean)),
    }
}

/// Text or bytes cast to a BLOB: DuckDB reads ASCII text whose every backslash starts a `\xHH` escape, and raises on other text, or gives NULL under TRY_CAST.
fn to_blob(value: Emitted, try_cast: bool) -> Result<Emitted, Refusal> {
    let bytes = match &value.constant {
        Some(Constant::Bytes(bytes)) => Some(bytes.clone()),
        Some(Constant::Text(text)) => blob_text(text),
        _ => None,
    };
    if let Some(bytes) = bytes {
        return Ok(constant(Constant::Bytes(bytes), DuckdbType::Blob));
    }
    if value.data_type != DuckdbType::Varchar || value.constant.is_some() {
        return Err(outside(
            "cast",
            "no rule converts known text DuckDB cannot read as a BLOB".to_owned(),
        ));
    }
    let x = &value.sql;
    let valid =
        format!(r"REGEXP_CONTAINS({x}, r'\A(?:[\x00-\x5b\x5d-\x7f]|\\x[0-9a-fA-F]{{2}})*\z')");
    let decoded = format!(
        r"IFNULL((SELECT STRING_AGG(IF(STARTS_WITH(t, '\\'), FROM_HEX(SUBSTR(t, 3)), CAST(t AS BYTES)), b'' ORDER BY o) FROM UNNEST(REGEXP_EXTRACT_ALL({x}, r'\\x[0-9a-fA-F]{{2}}|[^\\]+')) AS t WITH OFFSET AS o), b'')"
    );
    let sql = match try_cast {
        true => format!("IF({valid}, {decoded}, NULL)"),
        false => format!(
            "CASE WHEN {valid} THEN {decoded} WHEN {x} IS NOT NULL THEN ERROR({}) END",
            string_literal(BLOB_TEXT_ERROR)
        ),
    };
    Ok(computed(sql, DuckdbType::Blob, true))
}

/// Known text as a BLOB, read as DuckDB reads it: ASCII as written and `\xHH` as one byte.
pub(crate) fn blob_text(text: &str) -> Option<Vec<u8>> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'\\' => {
                let hex = text.get(index + 2..index + 4)?;
                (bytes.get(index + 1) == Some(&b'x')).then_some(())?;
                let Ok(byte) = u8::from_str_radix(hex, 16) else {
                    return None;
                };
                out.push(byte);
                index += 4;
            }
            byte if byte.is_ascii() => {
                out.push(byte);
                index += 1;
            }
            _ => return None,
        }
    }
    Some(out)
}

/// The value of `sql` as `target`, its absolute value kept below `whole` by the guard, which names a `whole` past INT64 as BIGNUMERIC since BigQuery reads no longer integer literal.
fn limited(sql: String, target: DuckdbType, whole: i128, outcome: Outside<'_>) -> Emitted {
    let otherwise = match outcome {
        Outside::Raise(message) => format!("ERROR({})", string_literal(message)),
        Outside::Null => "NULL".to_owned(),
    };
    let whole = match i64::try_from(whole) {
        Ok(whole) => whole.to_string(),
        Err(_) => format!("BIGNUMERIC '{whole}'"),
    };
    computed(
        format!("WITH(v AS {sql}, IF(ABS(v) >= {whole}, {otherwise}, v))"),
        target,
        true,
    )
}

fn retyped(value: Emitted, target: DuckdbType) -> Emitted {
    Emitted {
        data_type: target,
        integer_literal: false,
        ..value
    }
}

/// `unscaled / 10^scale` rounded half away from zero, as DuckDB and BigQuery round a DECIMAL to an integer.
fn rounded_away(unscaled: i128, scale: u8) -> i128 {
    let unit = 10i128.pow(u32::from(scale));
    let (quotient, remainder) = (unscaled / unit, unscaled % unit);
    match remainder.abs() * 2 >= unit && unit > 1 {
        true => quotient + unscaled.signum(),
        false => quotient,
    }
}

/// An unscaled value moved from one scale to another, rounding half away from zero when it shrinks.
fn rescaled(unscaled: i128, from: u8, to: u8) -> Option<i128> {
    match to >= from {
        true => unscaled.checked_mul(10i128.checked_pow(u32::from(to - from))?),
        false => Some(rounded_away(unscaled, from - to)),
    }
}

/// Whether `text` is a minus zero followed by a space, which DuckDB reads as no value of an unsigned type whose `low` is 0, though it reads `-0` alone as 0.
fn spaced_negative_zero(text: &str, low: i128) -> bool {
    low == 0
        && integer_text(text) == Some(0)
        && text.trim_ascii_start().starts_with('-')
        && text.trim_ascii_end() != text
}

/// Text both engines read alike as an integer: optional spaces, an optional sign and decimal digits.
pub(crate) fn integer_text(text: &str) -> Option<i128> {
    let trimmed = text.trim_ascii();
    let digits = trimmed.strip_prefix(['+', '-']).unwrap_or(trimmed);
    if digits.is_empty()
        || !digits.bytes().all(|byte| byte.is_ascii_digit())
        || digits.len() > MAX_INTEGER_TEXT_DIGITS
    {
        return None;
    }
    let Ok(value) = trimmed.parse::<i128>() else {
        return None;
    };
    Some(value)
}

/// Text both engines read alike as a DOUBLE: a plain decimal number or a named non-finite value.
fn double_text(text: &str) -> Option<f64> {
    let unsigned = text.strip_prefix(['+', '-']).unwrap_or(text);
    let named = ["nan", "inf", "infinity"]
        .iter()
        .any(|name| unsigned.eq_ignore_ascii_case(name));
    let plain = !unsigned.is_empty()
        && unsigned
            .bytes()
            .all(|byte| byte.is_ascii_digit() || matches!(byte, b'.' | b'e' | b'E' | b'+' | b'-'))
        && unsigned
            .bytes()
            .next()
            .is_some_and(|byte| byte.is_ascii_digit() || byte == b'.');
    match (named || plain, text.parse::<f64>()) {
        (true, Ok(value)) => Some(value),
        _ => None,
    }
}

/// Plain decimal text as an unscaled value at `scale`, rounded half away from zero.
pub(crate) fn decimal_text_value(text: &str, scale: u8) -> Option<i128> {
    let text = text.trim_ascii();
    let (negative, unsigned) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text.strip_prefix('+').unwrap_or(text)),
    };
    let (whole, fraction) = unsigned.split_once('.').unwrap_or((unsigned, ""));
    if whole.len() + fraction.len() == 0
        || whole.len() > usize::from(MAX_DECIMAL_PRECISION)
        || fraction.len() > usize::from(MAX_DECIMAL_PRECISION)
        || !whole
            .bytes()
            .chain(fraction.bytes())
            .all(|byte| byte.is_ascii_digit())
    {
        return None;
    }
    let (Ok(digits), Ok(from)) = (
        format!("{whole}{fraction}").parse::<i128>(),
        u8::try_from(fraction.len()),
    ) else {
        return None;
    };
    let value = rescaled(digits, from, scale)?;
    Some(if negative { -value } else { value })
}

fn unconverted(source: DuckdbType, target: DuckdbType) -> Refusal {
    outside(
        "cast",
        format!("no rule converts a {} to {}", source.name(), target.name()),
    )
}

/// Text cast to a UUID: DuckDB reads 32 hexadecimal digits with hyphens anywhere, inside braces or not, and writes them lowercase as 8-4-4-4-12; it raises on other text, or gives NULL under TRY_CAST.
fn to_uuid(value: Emitted, try_cast: bool) -> Result<Emitted, Refusal> {
    if let Some(Constant::Text(text)) = &value.constant {
        return match uuid_text(text) {
            Some(uuid) => Ok(constant(Constant::Text(uuid), DuckdbType::Uuid)),
            None if try_cast => Ok(constant(Constant::Null, DuckdbType::Uuid)),
            None => Err(refused(
                "cast",
                format!("DuckDB cannot read `{text}` as a UUID and raises"),
            )),
        };
    }
    let x = &value.sql;
    let otherwise = match try_cast {
        true => String::new(),
        false => format!(
            " WHEN {x} IS NOT NULL THEN ERROR(CONCAT('Conversion Error: Could not convert string \\'', {x}, '\\' to UUID'))"
        ),
    };
    Ok(computed(
        format!(
            r"WITH(h AS LOWER(REPLACE(REGEXP_REPLACE({x}, r'\A\{{(.*)\}}\z', r'\1'), '-', '')), CASE WHEN REGEXP_CONTAINS(h, r'\A[0-9a-f]{{32}}\z') THEN CONCAT(SUBSTR(h, 1, 8), '-', SUBSTR(h, 9, 4), '-', SUBSTR(h, 13, 4), '-', SUBSTR(h, 17, 4), '-', SUBSTR(h, 21)){otherwise} END)"
        ),
        DuckdbType::Uuid,
        true,
    ))
}

/// DuckDB's text of the UUID `text` reads as; `None` where DuckDB cannot read it.
pub(crate) fn uuid_text(text: &str) -> Option<String> {
    let inner = text
        .strip_prefix('{')
        .and_then(|rest| rest.strip_suffix('}'))
        .unwrap_or(text);
    let hex: String = inner
        .chars()
        .filter(|c| *c != '-')
        .collect::<String>()
        .to_ascii_lowercase();
    if hex.len() != UUID_HEX_DIGITS || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    Some(format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    ))
}
