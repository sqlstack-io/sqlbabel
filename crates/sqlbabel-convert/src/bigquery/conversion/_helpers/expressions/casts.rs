//! `CAST` and `SAFE_CAST` between BigQuery's scalar types, raising, or giving NULL, where BigQuery does.

use serde_json::Value;
use sqlbabel_diagnostics::classification::models::{Construct, ConstructFamily};
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::main::missing::missing;
use sqlbabel_diagnostics::refusals::main::outside_conditions::outside_conditions;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::bigquery::conversion::_helpers::expressions::dispatch::{
    coerced, expression, including_geography,
};
use crate::bigquery::conversion::_helpers::expressions::literals::{
    boolean, bytes, float, int, numeric, text_value,
};
use crate::bigquery::conversion::_helpers::expressions::operators::{may_be_nan, null_of};
use crate::bigquery::conversion::_helpers::expressions::temporal::{
    range_literal, temporal_literal,
};
use crate::bigquery::conversion::_helpers::expressions::texts::temporal_from_text;
use crate::bigquery::conversion::_helpers::functions::arrays::retyped;
use crate::bigquery::conversion::_helpers::functions::formats::{cast_formatted, cast_parsed};
use crate::bigquery::conversion::_helpers::functions::json::json_literal;
use crate::bigquery::conversion::_helpers::functions::strings::formatted;
use crate::bigquery::conversion::_helpers::functions::structs::struct_cast;
use crate::bigquery::conversion::_helpers::support::guards::{
    conditions, guarded, part, quoted_text, typed,
};
use crate::bigquery::conversion::_helpers::support::numbers::{
    Reading, numeric_text, read_numeric, rounded_int, scaled_int,
};
use crate::bigquery::conversion::_helpers::support::scope::Site;
use crate::bigquery::conversion::_helpers::support::tree::{
    field, flag, list, node_kind, refused, understood,
};
use crate::bigquery::conversion::constants::{
    BOOLEAN_TEXT_ERROR, CAST_FORMAT_CONSTRUCT, CAST_FORMAT_LENIENT_DIVERGENCE, CAST_FORMAT_SYNTAX,
    CAST_RULE, DOUBLE_ZERO, FLOAT_PATTERN, GENERAL_SCIENTIFIC_BELOW, JSON_CAST_KEY, JSON_TYPE_NAME,
    NONFINITE_ERROR, NUMBER_FORMAT_SYNTAX, NUMBER_TEXT_ERROR, NUMERIC_PATTERN, NUMERIC_SCALE,
    NUMERIC_WHOLE_DIGITS, SPACE_CLASS, TRY_CAST_KIND, UTF8_ERROR,
};
use crate::bigquery::conversion::models::{BigqueryType, Constant, Emitted, StructShape};

/// A DATETIME, TIME or TIMESTAMP as BigQuery writes it: a fraction of 3 digits when whole milliseconds, 6 otherwise, none when whole seconds; a TIMESTAMP in UTC with `+00`.
fn temporal_text(value: &Emitted) -> Emitted {
    if let Some(text) = folded_text(value) {
        return text_value(&text);
    }
    let x = &value.sql;
    let (stamp, pattern, zone) = match value.data_type {
        BigqueryType::Time => (format!("(DATE '2000-01-01' + {x})"), "%H:%M:%S", ""),
        BigqueryType::Timestamp => (format!("timezone('UTC', {x})"), "%Y-%m-%d %H:%M:%S", "+00"),
        _ => (x.clone(), "%Y-%m-%d %H:%M:%S", ""),
    };
    let micros = format!("strftime({stamp}, '%f')");
    typed(
        format!(
            "(strftime({stamp}, '{pattern}') || CASE {micros} WHEN '000000' THEN '' \
             ELSE '.' || CASE WHEN {micros} LIKE '%000' THEN strftime({stamp}, '%g') ELSE {micros} END END || '{zone}')"
        )
        .replace("|| '')", ")"),
        BigqueryType::String,
    )
}

/// [`temporal_text`] of a known DATETIME or TIME, or a TIMESTAMP known in UTC.
fn folded_text(value: &Emitted) -> Option<std::string::String> {
    let Some(Constant::Temporal(canonical)) = &value.constant else {
        return None;
    };
    let (local, zone) = match value.data_type {
        BigqueryType::Timestamp => (canonical.strip_suffix("+00:00")?, "+00"),
        _ => (canonical.as_str(), ""),
    };
    let (whole, fraction) = local.split_once('.').unwrap_or((local, ""));
    let fraction = format!("{fraction:0<6}");
    let shown = match (fraction.as_str(), fraction.ends_with("000")) {
        ("000000", _) => std::string::String::new(),
        (_, true) => format!(".{}", &fraction[..3]),
        _ => format!(".{fraction}"),
    };
    Some(format!("{whole}{shown}{zone}"))
}

/// The literal kind text of `target` reads as, for the temporal types and ranges.
fn temporal_kind(target: BigqueryType) -> Option<&'static str> {
    match target {
        BigqueryType::Date => Some("date"),
        BigqueryType::Datetime => Some("datetime"),
        BigqueryType::Time => Some("time"),
        BigqueryType::Timestamp => Some("timestamp"),
        BigqueryType::RangeDate | BigqueryType::RangeDatetime | BigqueryType::RangeTimestamp => {
            Some("range")
        }
        _ => None,
    }
}

/// A FLOAT64's text as BigQuery's cast to STRING writes it: 15 significant digits where they read back as the same double, 17 otherwise, and `nan` where `nan` may hold.
pub(crate) fn float_text_sql(x: &str, nan: bool) -> std::string::String {
    let short = format!("printf('%.15g', {x})");
    let nan = match nan {
        true => format!("WHEN isnan({x}) THEN 'nan' "),
        false => std::string::String::new(),
    };
    format!(
        "(CASE {nan}WHEN CAST({short} AS DOUBLE) = {x} THEN {short} ELSE printf('%.17g', {x}) END)"
    )
}

/// Bind the operand once and keep its sign even when the displayed magnitude rounds to zero.
fn number_picture(value: &Emitted, picture: &str) -> Option<Emitted> {
    let body = if let Some(zeros) = picture
        .strip_prefix("S0.")
        .and_then(|p| p.strip_suffix("EEEE"))
    {
        if value.data_type != BigqueryType::Float64
            || zeros.is_empty()
            || !zeros.bytes().all(|b| b == b'0')
        {
            return None;
        }
        scientific_picture(zeros.len())?
    } else {
        let (whole, fraction) = picture.split_once('.')?;
        if whole.is_empty()
            || fraction.is_empty()
            || !whole.bytes().chain(fraction.bytes()).all(|b| b == b'9')
        {
            return None;
        }
        fixed_picture(value.data_type, whole.len(), fraction.len())?
    };
    Some(typed(
        format!("list_transform([{}], lambda num: {body})[1]", value.sql),
        BigqueryType::String,
    ))
}

/// Move only exact ties one binary step away from zero because DuckDB's printf rounds ties to even.
fn scientific_picture(scale: usize) -> Option<String> {
    if scale > NUMERIC_SCALE {
        return None;
    }
    let width = scale + 7;
    Some(format!(
        "CASE WHEN isnan(num) THEN lpad('NAN', {width}, ' ') \
         WHEN isinf(num) THEN lpad(if(signbit(num), '-INF', '+INF'), {width}, ' ') \
         ELSE printf('%+.{scale}E', CASE WHEN regexp_matches(printf('%.36E', num), '[.][0-9]{{{scale}}}50*E') \
         THEN nextafter(num, if(signbit(num), '-inf'::DOUBLE, 'inf'::DOUBLE)) ELSE num END) END"
    ))
}

/// Round through DECIMAL with guard digits for FLOAT64: a direct scaled cast turns 2.675 into a tie.
fn fixed_picture(kind: BigqueryType, whole: usize, scale: usize) -> Option<String> {
    let precision = whole + scale;
    if whole > NUMERIC_WHOLE_DIGITS || scale > NUMERIC_SCALE {
        return None;
    }
    let width = precision + 2;
    let overflow = format!("'{}.{}'", "#".repeat(whole), "#".repeat(scale));
    let (negative, source) = match kind {
        BigqueryType::Float64 => ("signbit(num) AND NOT isnan(num)", "printf('%.36f', num)"),
        _ => ("num < 0", "num"),
    };
    let rounded = format!("abs(try_cast({source} AS DECIMAL({precision},{scale})))");
    let digits = format!("coalesce(ltrim(CAST({rounded} AS VARCHAR), '0'), {overflow})");
    let magnitude = if kind == BigqueryType::Float64 && whole >= "INF".len() {
        let padding = " ".repeat(scale + 1);
        format!("if(isfinite(num), {digits}, if(isnan(num), 'NAN{padding}', 'INF{padding}'))")
    } else {
        digits
    };
    Some(format!(
        "CASE WHEN num IS NULL THEN NULL ELSE lpad(if({negative}, '-', '') || {magnitude}, {width}, ' ') END"
    ))
}

/// `CAST(x AS T)` or `SAFE_CAST(x AS T)`.
pub(crate) fn cast(kind: &str, payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let node = understood(payload, kind, &["this", "to", "format", "inferred_type"])?;
    let to = field(node, "to");
    let target = if to.get("data_type").and_then(Value::as_str) == Some("geography") {
        understood(to, "data_type", &["data_type"])?;
        BigqueryType::Geography
    } else {
        target_type(to)?
    };
    if !field(node, "inferred_type").is_null() && field(node, "inferred_type") != field(node, "to")
    {
        return Err(refused(
            "cast",
            "the literal's own type differs from the type it is cast to".to_owned(),
        ));
    }
    if matches!(target, BigqueryType::Struct(_)) {
        if !field(node, "format").is_null() || kind == TRY_CAST_KIND {
            return Err(refused(
                "cast",
                "no rule casts to a STRUCT with SAFE_CAST or a FORMAT clause".to_owned(),
            ));
        }
        return struct_cast(
            field(node, "this"),
            target,
            !field(node, "inferred_type").is_null(),
            site,
        );
    }
    if target == BigqueryType::Geography {
        let value = including_geography(field(node, "this"), site)?;
        if field(node, "format").is_null()
            && matches!(
                value.data_type,
                BigqueryType::Geography | BigqueryType::Null
            )
        {
            return cast_value(&value, target, false, (site.log, "cast:GEOGRAPHY"));
        }
        return Err(refused(
            "cast",
            "only a point or NULL can supply a GEOGRAPHY column".to_owned(),
        ));
    }
    let value = expression(field(node, "this"), site)?;
    if !field(node, "format").is_null() {
        let bytes_format = match node_kind(field(node, "format")) {
            Some(("literal", literal)) if kind != TRY_CAST_KIND => literal
                .get("value")
                .and_then(Value::as_str)
                .and_then(|format| formatted(&value, target, format)),
            _ => None,
        };
        if let Some(converted) = bytes_format {
            let _rule = site.log.rule(CAST_RULE);
            return Ok(converted);
        }
        let literal_format = match node_kind(field(node, "format")) {
            Some(("literal", literal)) => literal.get("value").and_then(Value::as_str),
            _ => None,
        };
        let temporal = matches!(
            value.data_type,
            BigqueryType::Date
                | BigqueryType::Datetime
                | BigqueryType::Time
                | BigqueryType::Timestamp
        );
        if let (Some(format), BigqueryType::String, BigqueryType::Date | BigqueryType::Datetime) =
            (literal_format, value.data_type, target)
            && kind != TRY_CAST_KIND
        {
            let _rule = site
                .log
                .rule(crate::bigquery::conversion::constants::TEMPORAL_RULE);
            let parsed = cast_parsed(&value, target, format).map_err(|element| {
                missing(
                    Construct::new(ConstructFamily::Syntax, CAST_FORMAT_SYNTAX),
                    format!("no rule converts CAST with a FORMAT clause of {element}"),
                )
            })?;
            site.log
                .divergence(CAST_FORMAT_LENIENT_DIVERGENCE, CAST_FORMAT_CONSTRUCT);
            return Ok(parsed);
        }
        if let (Some(format), true, BigqueryType::String) = (literal_format, temporal, target) {
            let _rule = site
                .log
                .rule(crate::bigquery::conversion::constants::TEMPORAL_RULE);
            return cast_formatted(&value, format).map_err(|element| {
                missing(
                    Construct::new(ConstructFamily::Syntax, CAST_FORMAT_SYNTAX),
                    format!("no rule converts CAST with a FORMAT clause of {element}"),
                )
            });
        }
        let numeric = matches!(
            value.data_type,
            BigqueryType::Int64 | BigqueryType::Float64 | BigqueryType::Numeric
        );
        if numeric
            && target == BigqueryType::String
            && kind != TRY_CAST_KIND
            && let Some(converted) =
                literal_format.and_then(|picture| number_picture(&value, picture))
        {
            let _rule = site.log.rule(CAST_RULE);
            return Ok(converted);
        }
        return Err(missing(
            Construct::new(
                ConstructFamily::Syntax,
                match numeric && target == BigqueryType::String {
                    true => NUMBER_FORMAT_SYNTAX,
                    false => CAST_FORMAT_SYNTAX,
                },
            ),
            "no rule converts CAST with a FORMAT clause".to_owned(),
        ));
    }
    if target == BigqueryType::Json
        && !matches!(value.data_type, BigqueryType::Json | BigqueryType::Null)
        && field(node, "inferred_type").is_null()
    {
        return Err(missing(
            Construct::new(ConstructFamily::Cast, JSON_CAST_KEY.to_owned()),
            format!("BigQuery casts no {} to JSON", value.data_type.name()),
        ));
    }
    let _rule = site.log.rule(CAST_RULE);
    cast_value(
        &value,
        target,
        kind == TRY_CAST_KIND,
        (site.log, "node:cast"),
    )
}

/// The BigQuery type a cast names; a parameterized or other type is refused.
pub(crate) fn target_type(node: &Value) -> Result<BigqueryType, Refusal> {
    let data_type = understood(
        node,
        "data_type",
        &["data_type", "timezone", "element_type", "fields", "nested"],
    )?;
    match field(data_type, "data_type").as_str() {
        Some("struct") => {
            let fields = list(data_type, "fields")
                .iter()
                .map(|item| {
                    let item = understood(item, "struct_field", &["name", "data_type"])?;
                    let name = item.get("name").and_then(Value::as_str).map(str::to_owned);
                    Ok((name, target_type(field(item, "data_type"))?))
                })
                .collect::<Result<Vec<_>, Refusal>>()?;
            match fields.is_empty() {
                true => Err(refused("cast", "a STRUCT type without fields".to_owned())),
                false => Ok(StructShape::of(fields)),
            }
        }
        Some("date") => Ok(BigqueryType::Date),
        Some("time") => Ok(BigqueryType::Time),
        Some("timestamp") => Ok(match flag(data_type, "timezone") {
            true => BigqueryType::Timestamp,
            false => BigqueryType::Datetime,
        }),
        Some("interval") => Ok(BigqueryType::Interval),
        Some("range") => match target_type(field(data_type, "element_type"))? {
            BigqueryType::Date => Ok(BigqueryType::RangeDate),
            BigqueryType::Datetime => Ok(BigqueryType::RangeDatetime),
            BigqueryType::Timestamp => Ok(BigqueryType::RangeTimestamp),
            other => Err(refused(
                "cast",
                format!("no rule casts to a range of {}", other.name()),
            )),
        },
        Some("big_int") => Ok(BigqueryType::Int64),
        Some("double") => Ok(BigqueryType::Float64),
        Some("decimal") => Ok(BigqueryType::Numeric),
        Some("boolean") => Ok(BigqueryType::Bool),
        Some("string") => Ok(BigqueryType::String),
        Some("var_binary") => Ok(BigqueryType::Bytes),
        Some(JSON_TYPE_NAME) => Ok(BigqueryType::Json),
        Some("array") => {
            let element = target_type(field(data_type, "element_type"))?;
            BigqueryType::array_of(element).ok_or_else(|| {
                missing(
                    Construct::new(ConstructFamily::Cast, "ARRAY".to_owned()),
                    format!("no rule casts to an array of {}", element.name()),
                )
            })
        }
        other => {
            let name = other.unwrap_or_default();
            Err(missing(
                Construct::new(ConstructFamily::Cast, name.to_ascii_uppercase()),
                format!("no rule casts to `{name}`"),
            ))
        }
    }
}

/// `value` cast to `target`; with `safe`, NULL where BigQuery raises; a read of a region's rules relies on `zone_rules` at `at`.
pub(crate) fn cast_value(
    value: &Emitted,
    target: BigqueryType,
    safe: bool,
    at: (&ProvenanceLog, &str),
) -> Result<Emitted, Refusal> {
    use BigqueryType::{
        Bool, Bytes, Date, Datetime, Float64, Int64, Null, Numeric, String, Time, Timestamp,
    };
    if value.constant == Some(Constant::Null) {
        return Ok(null_of(target));
    }
    if value.data_type == target {
        return Ok(value.clone());
    }
    if target == BigqueryType::Json || value.data_type == BigqueryType::Json {
        return match (&value.constant, target) {
            (Some(Constant::Text(text)), BigqueryType::Json) => json_literal(text),
            _ => Err(missing(
                Construct::new(ConstructFamily::Cast, target.cast_key().to_owned()),
                format!(
                    "BigQuery casts no {} to {}",
                    value.data_type.name(),
                    target.name()
                ),
            )),
        };
    }
    if target.array_element().is_some() {
        return retyped(value, target).ok_or_else(|| {
            missing(
                Construct::new(ConstructFamily::Cast, "ARRAY".to_owned()),
                format!(
                    "no rule casts {} to {}",
                    value.data_type.name(),
                    target.name()
                ),
            )
        });
    }
    if let (Some(Constant::Text(text)), Some(kind)) = (&value.constant, temporal_kind(target)) {
        return match target.range_element() {
            Some(_) => range_literal(text, target, safe, at),
            None => temporal_literal(kind, text, at),
        };
    }
    if let Some(folded) = folded(value, target, safe) {
        return Ok(folded);
    }
    let x = &value.sql;
    let present = || part(value, |_| true, format!("{x} IS NOT NULL"));
    let plain = |duckdb: &str| typed(format!("CAST({x} AS {duckdb})"), target);
    let emitted = match (value.data_type, target) {
        (Int64 | Null, Float64 | Numeric | Bool | String) | (Numeric, Int64 | Float64) => {
            match (safe, target) {
                (true, Int64) => typed(format!("TRY_CAST({x} AS BIGINT)"), target),
                _ => coerced_cast(value, target),
            }
        }
        (Bool, Int64) => plain("BIGINT"),
        (Bool, String) => plain("VARCHAR"),
        (Float64, String) => typed(float_text_sql(x, may_be_nan(value)), target),
        (Numeric, String) => typed(
            format!("rtrim(rtrim(CAST({x} AS VARCHAR), '0'), '.')"),
            target,
        ),
        (Float64, Int64 | Numeric) => {
            let rounded = match target {
                Int64 => format!("round({x})"),
                _ => x.clone(),
            };
            let cast = match safe {
                true => format!("TRY_CAST({rounded} AS {})", target.duckdb_name()),
                false => format!("CAST({rounded} AS {})", target.duckdb_name()),
            };
            guarded(
                vec![(
                    conditions(vec![Some(format!("NOT isfinite({x})"))]),
                    NONFINITE_ERROR,
                )],
                cast,
                target,
                safe,
            )
        }
        (String, Int64) => integer_text(value, safe),
        (String, Float64 | Numeric) => {
            let cast = match safe {
                true => format!("TRY_CAST({x} AS {})", target.duckdb_name()),
                false => format!("CAST({x} AS {})", target.duckdb_name()),
            };
            let pattern = match target {
                Float64 => FLOAT_PATTERN,
                _ => NUMERIC_PATTERN,
            };
            guarded(
                vec![(
                    conditions(vec![
                        Some(format!("NOT regexp_full_match({x}, '{pattern}')")),
                        present(),
                    ]),
                    NUMBER_TEXT_ERROR,
                )],
                cast,
                target,
                safe,
            )
        }
        (String, Bool) => {
            let error = match safe {
                true => "NULL".to_owned(),
                false => format!("error({})", quoted_text(BOOLEAN_TEXT_ERROR)),
            };
            typed(
                format!(
                    "(CASE lower({x}) WHEN 'true' THEN TRUE WHEN 'false' THEN FALSE ELSE CASE WHEN {x} IS NOT NULL THEN {error} END END)"
                ),
                target,
            )
        }
        (String, Bytes) => typed(format!("encode({x})"), target),
        (Bytes, String) => guarded(
            vec![(
                conditions(vec![Some(format!("TRY(decode({x})) IS NULL")), present()]),
                UTF8_ERROR,
            )],
            format!("TRY(decode({x}))"),
            target,
            safe,
        ),
        (Datetime, Date) | (Date, Datetime) | (Datetime, Time) => plain(target.duckdb_name()),
        (Timestamp, Date | Datetime | Time) => typed(
            match target {
                Datetime => format!("timezone('UTC', {x})"),
                _ => format!("CAST(timezone('UTC', {x}) AS {})", target.duckdb_name()),
            },
            target,
        ),
        (Date, Timestamp) => typed(format!("timezone('UTC', CAST({x} AS TIMESTAMP))"), target),
        (Datetime, Timestamp) => typed(format!("timezone('UTC', {x})"), target),
        (Date, String) => plain("VARCHAR"),
        (Datetime | Time | Timestamp, String) => temporal_text(value),
        (String, to) if let Some(read) = temporal_from_text(value, to, safe, at) => read,
        (from, to) => {
            return Err(outside_conditions(
                Construct::new(ConstructFamily::Cast, to.cast_key()),
                format!("no rule casts {} to {}", from.name(), to.name()),
            ));
        }
    };
    Ok(emitted)
}

/// A cast DuckDB computes as BigQuery does: INT64 to FLOAT64, NUMERIC or STRING, NUMERIC to INT64 or FLOAT64, and a number to BOOL.
fn coerced_cast(value: &Emitted, target: BigqueryType) -> Emitted {
    match target {
        BigqueryType::Bool => typed(format!("({} <> 0)", value.sql), target),
        BigqueryType::Float64 | BigqueryType::Numeric => coerced(value, target),
        _ => typed(
            format!("CAST({} AS {})", value.sql, target.duckdb_name()),
            target,
        ),
    }
}

/// STRING to INT64: decimal digits or `0x` and hexadecimal digits, signed, spaces around either; DuckDB casts decimal text itself and hexadecimal through its digits, as it reads no sign or space beside them.
fn integer_text(value: &Emitted, safe: bool) -> Emitted {
    let x = &value.sql;
    let integer = format!("{SPACE_CLASS}*[+-]?([0-9]+|0[xX][0-9a-fA-F]+){SPACE_CLASS}*");
    let cast = |text: &str, duckdb: &str| match safe {
        true => format!("TRY_CAST({text} AS {duckdb})"),
        false => format!("CAST({text} AS {duckdb})"),
    };
    let hex = cast(
        &format!(
            "(CASE WHEN contains({x}, '-') THEN -1 ELSE 1 END) * {}",
            cast(
                &format!("regexp_replace({x}, '[^0-9a-fA-FxX]', '', 'g')"),
                "HUGEINT"
            )
        ),
        "BIGINT",
    );
    let invalid = match safe {
        true => "NULL".to_owned(),
        false => format!("error({})", quoted_text(NUMBER_TEXT_ERROR)),
    };
    typed(
        format!(
            "(CASE WHEN NOT regexp_full_match({x}, '{integer}') THEN {invalid} WHEN contains(lower({x}), 'x') THEN {hex} ELSE {} END)",
            cast(x, "BIGINT")
        ),
        BigqueryType::Int64,
    )
}

/// FLOAT64 as BigQuery writes it: C's `%.15g`, or `%.17g` where that does not read back as the same number, and `nan`, `inf` or `-inf`.
pub(crate) fn float_string(number: f64) -> std::string::String {
    match number {
        number if number.is_nan() => "nan".to_owned(),
        number if number.is_infinite() && number > DOUBLE_ZERO => "inf".to_owned(),
        number if number.is_infinite() => "-inf".to_owned(),
        number => {
            let short = general(number, 15);
            match short.parse::<f64>() == Ok(number) {
                true => short,
                false => general(number, 17),
            }
        }
    }
}

/// C's `%.<precision>g` of a finite number: scientific where the exponent is below -4 or at least `precision`, fixed otherwise, trailing zeros dropped.
fn general(number: f64, precision: usize) -> std::string::String {
    let trimmed = |text: &str| match text.contains('.') {
        true => text.trim_end_matches('0').trim_end_matches('.').to_owned(),
        false => text.to_owned(),
    };
    let scientific = format!("{number:.*e}", precision - 1);
    let Some((mantissa, exponent)) = scientific.split_once('e') else {
        return scientific;
    };
    let Ok(exponent) = exponent.parse::<i64>() else {
        return scientific;
    };
    match exponent < GENERAL_SCIENTIFIC_BELOW || exponent >= precision as i64 {
        true => format!(
            "{}e{}{:02}",
            trimmed(mantissa),
            if exponent < 0 { '-' } else { '+' },
            exponent.abs()
        ),
        false => trimmed(&format!(
            "{number:.*}",
            (precision as i64 - 1 - exponent) as usize
        )),
    }
}

/// A cast of a known value, computed as BigQuery computes it; `None` when no rule folds it.
fn folded(value: &Emitted, target: BigqueryType, safe: bool) -> Option<Emitted> {
    use BigqueryType::{Bool, Bytes, Float64, Int64, Numeric, String};
    let raise = |message: &str| {
        guarded(
            vec![(Some(Vec::new()), message)],
            std::string::String::new(),
            target,
            safe,
        )
    };
    let constant = value.constant.as_ref()?;
    let emitted = match (constant, target) {
        (Constant::Text(text), Int64) => match integer(text) {
            Some(number) => int(number),
            None => raise(NUMBER_TEXT_ERROR),
        },
        (Constant::Text(text), Numeric) => match read_numeric(text) {
            Reading::Value(scaled) => numeric(numeric_text(scaled)),
            Reading::Overflow | Reading::Invalid => raise(NUMBER_TEXT_ERROR),
        },
        (Constant::Text(text), Float64) => match float_text(text) {
            Some(number) => float(number),
            None => raise(NUMBER_TEXT_ERROR),
        },
        (Constant::Text(text), Bool) => match text.to_ascii_lowercase().as_str() {
            "true" => boolean(true),
            "false" => boolean(false),
            _ => raise(BOOLEAN_TEXT_ERROR),
        },
        (Constant::Text(text), Bytes) => bytes(text.as_bytes().to_vec()),
        (Constant::Bytes(read), String) => match std::str::from_utf8(read) {
            Ok(text) => text_value(text),
            Err(_) => raise(UTF8_ERROR),
        },
        (Constant::Int(number), Numeric) => numeric(numeric_text(scaled_int(*number))),
        (Constant::Int(number), String) => text_value(&number.to_string()),
        (Constant::Int(number), Bool) => boolean(*number != 0),
        (Constant::Numeric(text), Int64) => match read_numeric(text) {
            Reading::Value(scaled) => int(rounded_int(scaled)?),
            _ => return None,
        },
        (Constant::Numeric(text), String) => text_value(text),
        (Constant::Bool(flag), Int64) => int(i64::from(*flag)),
        (Constant::Bool(flag), String) => text_value(if *flag { "true" } else { "false" }),
        (Constant::Float(number), String) => text_value(&float_string(*number)),
        (Constant::Float(number), Int64) if !number.is_finite() => raise(NONFINITE_ERROR),
        (Constant::Float(number), Int64) => {
            let rounded = number.round();
            match (-9.223_372_036_854_776e18..9.223_372_036_854_776e18).contains(&rounded) {
                true => int(rounded as i64),
                false => return None,
            }
        }
        _ => return None,
    };
    Some(emitted)
}

/// Text BigQuery reads as an INT64: a signed decimal or hexadecimal integer between spaces.
fn integer(text: &str) -> Option<i64> {
    let text = text.trim_matches(|character: char| character.is_ascii_whitespace());
    let (negative, unsigned) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text.strip_prefix('+').unwrap_or(text)),
    };
    let magnitude = match unsigned
        .strip_prefix("0x")
        .or_else(|| unsigned.strip_prefix("0X"))
    {
        Some(hex) if !hex.is_empty() && hex.bytes().all(|byte| byte.is_ascii_hexdigit()) => {
            u64::from_str_radix(hex, 16)
        }
        Some(_) => return None,
        None if !unsigned.is_empty() && unsigned.bytes().all(|byte| byte.is_ascii_digit()) => {
            unsigned.parse::<u64>()
        }
        None => return None,
    };
    let Ok(magnitude) = magnitude else {
        return None;
    };
    match negative {
        true => 0i64.checked_sub_unsigned(magnitude),
        false => 0i64.checked_add_unsigned(magnitude),
    }
}

/// Text BigQuery reads as a FLOAT64: a decimal number, or `inf`, `infinity` or `nan` in any case, signed, between spaces.
fn float_text(text: &str) -> Option<f64> {
    let text = text.trim_matches(|character: char| character.is_ascii_whitespace());
    let unsigned = text.trim_start_matches(['+', '-']);
    if unsigned.len() + 1 < text.len() {
        return None;
    }
    let special = matches!(
        unsigned.to_ascii_lowercase().as_str(),
        "inf" | "infinity" | "nan"
    );
    let decimal = !unsigned.is_empty()
        && unsigned
            .bytes()
            .all(|byte| byte.is_ascii_digit() || matches!(byte, b'.' | b'e' | b'E' | b'+' | b'-'));
    match (special || decimal, text.parse::<f64>()) {
        (true, Ok(value)) if value.is_finite() || special => Some(value),
        _ => None,
    }
}
