//! SQLite's built-in scalar and math functions to DuckDB, each by the C function that implements it.

use serde_json::Value;
use sqlbabel_diagnostics::classification::models::{Construct, ConstructFamily};
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::sqlite::conversion::_helpers::expressions::dates::date_call;
use crate::sqlite::conversion::_helpers::expressions::dispatch::{
    expression, integer_value, nullable, number_value, one_class, real_value, text_value, truth,
};
use crate::sqlite::conversion::_helpers::expressions::json::json_call;
use crate::sqlite::conversion::_helpers::expressions::operators::{equality, matched};
use crate::sqlite::conversion::_helpers::queries::aggregates::{
    AggregateCall, aggregate, is_aggregate,
};
use crate::sqlite::conversion::_helpers::support::numbers::{affinity_number, whole_number_sql};
use crate::sqlite::conversion::_helpers::support::scope::Site;
use crate::sqlite::conversion::_helpers::support::tree::{
    field, flag, list, outside_function, refused_function, understood,
};
use crate::sqlite::conversion::_helpers::support::values::{
    literal_emitted, reads_alike, real_text, single, text_sql,
};
use crate::sqlite::conversion::constants::{
    ASCII_LOWER, ASCII_UPPER, DATE_FUNCTIONS, DOUBLE_ONE, DOUBLE_ZERO, FUNCTION_RULE,
    JSON_FUNCTIONS, MAX_ZEROBLOB, PRINTF_LIMIT, REAL_TEXT_LENGTH, ROUND_EXACT_LIMIT,
    SUBSTRING_LIMIT,
};
use crate::sqlite::conversion::models::{Emitted, Literal, StorageClass};

/// A function call: `name(args)`, or one of the date and time keywords written without parentheses.
pub(crate) fn call(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let call = understood(
        payload,
        "function",
        &["name", "args", "set_quantifier", "no_parens"],
    )?;
    let name = field(call, "name")
        .as_str()
        .unwrap_or_default()
        .to_ascii_lowercase();
    if !matches!(field(call, "set_quantifier").as_str(), None | Some("none")) {
        return Err(refused_function(
            &name,
            "no rule converts DISTINCT or ALL in a scalar call".to_owned(),
        ));
    }
    if is_aggregate(&name, list(call, "args").len()) {
        return aggregate(
            AggregateCall {
                args: list(call, "args"),
                distinct: false,
                filter: None,
                order_by: &[],
                over: String::new(),
                name,
            },
            site,
        );
    }
    let args: Vec<Emitted> = list(call, "args")
        .iter()
        .map(|arg| expression(arg, site))
        .collect::<Result<_, _>>()?;
    let _rule = site.log.rule(FUNCTION_RULE);
    if flag(call, "no_parens") {
        return clock(&name);
    }
    function(&name, &args, site).map_err(|refusal| named_call(refusal, &name))
}

/// `refusal` naming the function `name` where a value reader it called named a node of that name.
fn named_call(refusal: Refusal, name: &str) -> Refusal {
    match &refusal.construct {
        Some(construct)
            if construct.family == ConstructFamily::Node
                && construct.name.eq_ignore_ascii_case(name) =>
        {
            Refusal {
                construct: Some(Construct::new(
                    ConstructFamily::Function,
                    name.to_ascii_uppercase(),
                )),
                ..refusal
            }
        }
        _ => refusal,
    }
}

/// `CURRENT_DATE`, `CURRENT_TIME` and `CURRENT_TIMESTAMP`: the statement's start in UTC, as SQLite's text.
fn clock(name: &str) -> Result<Emitted, Refusal> {
    let format = match name {
        "current_date" => "%Y-%m-%d",
        "current_time" => "%H:%M:%S",
        "current_timestamp" => "%Y-%m-%d %H:%M:%S",
        _ => {
            return Err(refused_function(
                name,
                format!("no rule converts `{name}` without parentheses"),
            ));
        }
    };
    Ok(Emitted::of(
        format!("strftime(current_timestamp AT TIME ZONE 'UTC', '{format}')"),
        StorageClass::Text,
    ))
}

/// The arguments of a call taking `counts` arguments.
fn arity<'a>(name: &str, args: &'a [Emitted], counts: &[usize]) -> Result<&'a [Emitted], Refusal> {
    match counts.contains(&args.len()) {
        true => Ok(args),
        false => Err(refused_function(
            name,
            format!("no rule converts {name} with {} arguments", args.len()),
        )),
    }
}

/// An argument outside a rule's storage classes or known values.
fn outside(name: &str, reason: &str) -> Refusal {
    outside_function(name, reason.to_owned())
}

/// A value as SQLite's `sqlite3_value_numeric_type` reads it: numbers as they are, text holding only a number as that number, other text as NULL.
fn numeric_value(value: &Emitted, name: &str, site: Site<'_>) -> Result<Emitted, Refusal> {
    if value.boolean || value.class != StorageClass::Text {
        return match value.class {
            StorageClass::Blob => Err(outside(name, "no rule reads a blob as a number")),
            _ => number_value(value, name, site),
        };
    }
    let texts: Option<Vec<&str>> = value.known().and_then(|values| {
        values
            .into_iter()
            .map(|value| match value {
                Literal::Text(text) if reads_alike(text) => Some(text.as_str()),
                _ => None,
            })
            .collect()
    });
    let texts = texts.ok_or_else(|| {
        outside(
            name,
            "no rule shows each text value reads as a number alike in both engines",
        )
    })?;
    let numbers: Vec<Literal> = texts
        .iter()
        .filter_map(|text| affinity_number(text))
        .collect();
    let classes: Vec<StorageClass> = numbers.iter().map(Literal::class).collect();
    let class = match classes.as_slice() {
        [] => StorageClass::Null,
        [first, rest @ ..] if rest.iter().all(|class| class == first) => *first,
        _ => {
            return Err(outside(
                name,
                "the text values read as numbers of several storage classes",
            ));
        }
    };
    let values: Option<Vec<Option<Literal>>> = value.values.as_deref().map(affinity_numbers);
    let sql = match class {
        StorageClass::Null => "CAST(NULL AS DOUBLE)".to_owned(),
        class => whole_number_sql(&value.sql, class == StorageClass::Real),
    };
    let emitted = Emitted::of(sql, class);
    Ok(match values {
        Some(values) => emitted.with_values(values),
        None => emitted,
    })
}

/// Known text values as `sqlite3_value_numeric_type` reads each, `None` for text that stays text; any other value unknown.
fn affinity_numbers(values: &[Option<Literal>]) -> Vec<Option<Literal>> {
    values
        .iter()
        .map(|value| match value {
            Some(Literal::Text(text)) => affinity_number(text),
            _ => None,
        })
        .collect()
}

/// The known values as doubles, `None` when unknown; NULLs are skipped.
fn doubles(value: &Emitted) -> Option<Vec<f64>> {
    let values = value.known()?;
    Some(
        values
            .into_iter()
            .filter_map(|value| match value {
                Literal::Integer(integer) => Some(*integer as f64),
                Literal::Real(real) => Some(*real),
                _ => None,
            })
            .collect(),
    )
}

/// Whether every one of `values` exceeds `floor`.
fn all_above(values: Vec<f64>, floor: f64) -> bool {
    values.into_iter().all(|value| value > floor)
}

/// A double value as DuckDB SQL: an integer converted.
fn as_double(value: &Emitted) -> String {
    match value.class {
        StorageClass::Integer => format!("CAST({} AS DOUBLE)", value.sql),
        _ => value.sql.clone(),
    }
}

/// `sql`, NULL where it is NaN, as SQLite stores a NaN result; bare when the known values show no NaN.
fn without_nan(sql: String, nan: bool) -> Emitted {
    let sql = match nan {
        true => format!("nullif({sql}, CAST('nan' AS DOUBLE))"),
        false => sql,
    };
    Emitted::of(sql, StorageClass::Real)
}

/// A one-argument math function, SQLite's `math1Func`: the C function of the argument as a double, NULL for a non-number or a NaN.
fn math1(name: &str, value: &Emitted, site: Site<'_>) -> Result<Emitted, Refusal> {
    let value = numeric_value(value, name, site)?;
    if value.class == StorageClass::Null {
        return Ok(Emitted::of(
            "CAST(NULL AS DOUBLE)".to_owned(),
            StorageClass::Null,
        ));
    }
    let compute: fn(f64) -> f64 = match name {
        "acos" => f64::acos,
        "acosh" => f64::acosh,
        "asin" => f64::asin,
        "asinh" => f64::asinh,
        "atan" => f64::atan,
        "atanh" => f64::atanh,
        "cos" => f64::cos,
        "cosh" => f64::cosh,
        "sin" => f64::sin,
        "sinh" => f64::sinh,
        "tan" => f64::tan,
        "tanh" => f64::tanh,
        "exp" => f64::exp,
        "sqrt" => f64::sqrt,
        "degrees" => |x| x * (180.0 / std::f64::consts::PI),
        _ => |x| x * (std::f64::consts::PI / 180.0),
    };
    let nan = doubles(&value).is_none_or(|values| values.into_iter().any(|x| compute(x).is_nan()));
    if nan && single(&value).is_some() {
        return Ok(literal_emitted(None));
    }
    let x = as_double(&value);
    let sql = match name {
        "degrees" => format!("({x} * (180.0 / pi()))"),
        "radians" => format!("({x} * (pi() / 180.0))"),
        _ => format!("{name}({x})"),
    };
    Ok(without_nan(sql, nan))
}

/// `ln`, `log10`, `log2` and one-argument `log` (base 10), SQLite's `logFunc`: NULL for zero, a negative number or a non-number.
fn logarithm(name: &str, value: &Emitted, site: Site<'_>) -> Result<Emitted, Refusal> {
    let value = numeric_value(value, name, site)?;
    if value.class == StorageClass::Null {
        return Ok(Emitted::of(
            "CAST(NULL AS DOUBLE)".to_owned(),
            StorageClass::Null,
        ));
    }
    let function = match name {
        "ln" => "ln",
        "log2" => "log2",
        _ => "log10",
    };
    let x = as_double(&value);
    let positive = doubles(&value).is_some_and(|values| all_above(values, DOUBLE_ZERO));
    if !positive && single(&value).is_some() {
        return Ok(literal_emitted(None));
    }
    let sql = match positive {
        true => format!("{function}({x})"),
        false => format!("(CASE WHEN {x} > 0 THEN {function}({x}) END)"),
    };
    Ok(Emitted::of(sql, StorageClass::Real))
}

/// `ceil`, `ceiling`, `floor` and `trunc`, SQLite's `ceilingFunc`: an integer unchanged, a real by the C function, a non-number NULL.
fn rounding(name: &str, value: &Emitted, site: Site<'_>) -> Result<Emitted, Refusal> {
    let value = numeric_value(value, name, site)?;
    let function = match name {
        "floor" => "floor",
        "trunc" => "trunc",
        _ => "ceil",
    };
    Ok(match value.class {
        StorageClass::Real => Emitted::of(format!("{function}({})", value.sql), StorageClass::Real),
        _ => value,
    })
}

/// What SQLite's `roundFunc` gives for a double rounded to no digits: `(double)(i64)(r ± 0.5)`, or `r` past 2^52.
fn sqlite_round(value: f64) -> f64 {
    if value.abs() > ROUND_EXACT_LIMIT {
        return value;
    }
    let half = if value < DOUBLE_ZERO { -0.5 } else { 0.5 };
    ((value + half) as i64) as f64
}

/// One-argument `round`: SQLite rounds `r + 0.5` toward zero, DuckDB rounds half away from zero; the known values must round alike, bit for bit, `+ 0.0` making a zero positive as SQLite's integer conversion does.
fn round(value: &Emitted, site: Site<'_>) -> Result<Emitted, Refusal> {
    let _ = site;
    match value.class {
        StorageClass::Null => {
            return Ok(Emitted::of(
                "CAST(NULL AS DOUBLE)".to_owned(),
                StorageClass::Null,
            ));
        }
        StorageClass::Integer if !value.boolean => {
            return Ok(Emitted::of(
                format!("CAST({} AS DOUBLE)", value.sql),
                StorageClass::Real,
            ));
        }
        _ => {}
    }
    let real = real_value(value, "round")?;
    let alike = doubles(&real).is_some_and(|values| {
        values
            .into_iter()
            .all(|x| sqlite_round(x).to_bits() == (x.round() + 0.0).to_bits())
    });
    match alike {
        true => Ok(Emitted::of(
            format!("(round({}) + 0.0)", real.sql),
            StorageClass::Real,
        )),
        false => Err(outside(
            "round",
            "no rule shows each value rounds alike: SQLite adds 0.5 and truncates, and keeps a zero positive",
        )),
    }
}

/// A two-argument math function, SQLite's `math2Func`: `pow`, `power`, `atan2` and `mod`, NULL for a non-number or a NaN.
fn math2(name: &str, args: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let [x, y] = args else {
        return Err(refused_function(
            name,
            format!("{name} takes two arguments"),
        ));
    };
    let x = numeric_value(x, name, site)?;
    let y = numeric_value(y, name, site)?;
    if x.class == StorageClass::Null || y.class == StorageClass::Null {
        return Ok(Emitted::of(
            "CAST(NULL AS DOUBLE)".to_owned(),
            StorageClass::Null,
        ));
    }
    let compute: fn(f64, f64) -> f64 = match name {
        "atan2" => f64::atan2,
        "mod" => |a, b| a % b,
        _ => f64::powf,
    };
    let pairs = match (x.values.as_ref(), y.values.as_ref()) {
        (Some(xs), Some(ys)) if xs.len() == ys.len() || xs.len() == 1 || ys.len() == 1 => {
            let rows = xs.len().max(ys.len());
            let at = |values: &Vec<Option<Literal>>, row: usize| {
                values
                    .get(if values.len() == 1 { 0 } else { row })
                    .cloned()
                    .flatten()
            };
            Some(
                (0..rows)
                    .map(|row| (at(xs, row), at(ys, row)))
                    .collect::<Vec<_>>(),
            )
        }
        _ => None,
    };
    let number = |value: &Option<Literal>| match value {
        Some(Literal::Integer(integer)) => Some(*integer as f64),
        Some(Literal::Real(real)) => Some(*real),
        _ => None,
    };
    let nan = pairs.is_none_or(|pairs| {
        pairs.iter().any(|(a, b)| match (number(a), number(b)) {
            (Some(a), Some(b)) => compute(a, b).is_nan(),
            _ => false,
        })
    });
    if nan && single(&x).is_some() && single(&y).is_some() {
        return Ok(literal_emitted(None));
    }
    let (a, b) = (as_double(&x), as_double(&y));
    let sql = match name {
        "mod" => format!("({a} % {b})"),
        "atan2" => format!("atan2({a}, {b})"),
        _ => format!("pow({a}, {b})"),
    };
    Ok(without_nan(sql, nan))
}

/// Two-argument `log(b, x)`: `ln(x) / ln(b)`, NULL unless `b` is above 1 and `x` above 0.
fn logarithm_base(args: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let [base, value] = args else {
        return Err(refused_function(
            "log",
            "log takes one or two arguments".to_owned(),
        ));
    };
    let base = numeric_value(base, "log", site)?;
    let value = real_value(value, "log")?;
    if base.class == StorageClass::Null || value.class == StorageClass::Null {
        return Ok(Emitted::of(
            "CAST(NULL AS DOUBLE)".to_owned(),
            StorageClass::Null,
        ));
    }
    let in_domain = doubles(&base)
        .zip(doubles(&value))
        .map(|(bases, values)| all_above(bases, DOUBLE_ONE) && all_above(values, DOUBLE_ZERO));
    let (b, x) = (as_double(&base), value.sql.clone());
    let sql = match (
        in_domain,
        single(&base).is_some() && single(&value).is_some(),
    ) {
        (Some(true), _) => format!("(ln({x}) / ln({b}))"),
        (Some(false), true) => return Ok(literal_emitted(None)),
        _ => format!("(CASE WHEN {b} > 1 AND {x} > 0 THEN ln({x}) / ln({b}) END)"),
    };
    Ok(Emitted::of(sql, StorageClass::Real))
}

/// `abs`, SQLite's `absFunc`: an integer's magnitude, raising for -9223372036854775808 as DuckDB does; anything else by its double value, negated only below zero, so -0.0 stays -0.0.
fn abs(value: &Emitted) -> Result<Emitted, Refusal> {
    match value.class {
        StorageClass::Null => Ok(value.clone()),
        StorageClass::Integer if value.boolean => {
            Ok(Emitted::of(stored(value), StorageClass::Integer).bounded(1))
        }
        StorageClass::Integer => Ok(Emitted {
            bound: value.bound,
            ..Emitted::of(format!("abs({})", value.sql), StorageClass::Integer)
        }),
        _ => {
            let real = real_value(value, "abs")?;
            let negative_zero = real.known().is_none_or(|values| {
                values.into_iter().any(
                    |value| matches!(value, Literal::Real(real) if *real == 0.0 && real.is_sign_negative()),
                )
            });
            let sql = match negative_zero {
                true => format!("(CASE WHEN {x} < 0 THEN -{x} ELSE {x} END)", x = real.sql),
                false => format!("abs({})", real.sql),
            };
            Ok(Emitted::of(sql, StorageClass::Real))
        }
    }
}

/// Text as `case` folds it: SQLite's `lower` and `upper` change only the 26 ASCII letters.
fn case_folded(name: &str, value: &Emitted) -> Result<Emitted, Refusal> {
    let text = text_value(value, name)?;
    if text.class == StorageClass::Null {
        return Ok(text);
    }
    let ascii = text.known().is_some_and(|values| {
        values
            .into_iter()
            .all(|value| matches!(value, Literal::Text(text) if text.is_ascii()))
    });
    let sql = match (ascii, name) {
        (true, _) => format!("{name}({})", text.sql),
        (false, "lower") => format!("translate({}, '{ASCII_UPPER}', '{ASCII_LOWER}')", text.sql),
        (false, _) => format!("translate({}, '{ASCII_LOWER}', '{ASCII_UPPER}')", text.sql),
    };
    Ok(Emitted::of(sql, StorageClass::Text))
}

/// Whether known text holds no NUL, which SQLite's text functions stop at.
fn no_nul(value: &Emitted) -> bool {
    value.known().is_none_or(|values| {
        values
            .into_iter()
            .all(|value| !matches!(value, Literal::Text(text) if text.contains('\0')))
    })
}

/// Text arguments as SQLite's text functions read them, refusing text with NUL.
fn texts(name: &str, args: &[Emitted]) -> Result<Vec<Emitted>, Refusal> {
    args.iter()
        .map(|arg| {
            let text = text_value(arg, name)?;
            match no_nul(&text) {
                true => Ok(text),
                false => Err(outside(name, "no rule converts text holding NUL")),
            }
        })
        .collect()
}

/// A result NULL when any of `args` is: NULL at once when one is always NULL.
fn null_of(args: &[Emitted]) -> Option<Emitted> {
    args.iter()
        .any(|arg| arg.class == StorageClass::Null)
        .then(|| Emitted::of("NULL".to_owned(), StorageClass::Null))
}

/// Whether an integer is always NULL or its known values lie within `limit` of zero.
fn within_limit(integer: &Emitted, limit: i64) -> bool {
    integer.class == StorageClass::Null
        || integer.known().is_some_and(|values| {
            values
                .into_iter()
                .all(|value| matches!(value, Literal::Integer(integer) if integer.unsigned_abs() <= limit.unsigned_abs()))
        })
}

/// Integer arguments whose known values lie within `limit` of zero.
fn bounded_integers(name: &str, args: &[Emitted], limit: i64) -> Result<Vec<Emitted>, Refusal> {
    args.iter()
        .map(|arg| {
            let integer = integer_value(arg, name)?;
            let within = within_limit(&integer, limit);
            match within {
                true => Ok(integer),
                false => Err(outside(
                    name,
                    "no rule shows each integer argument lies within DuckDB's range for it",
                )),
            }
        })
        .collect()
}

/// The value of known values at `row`, a constant's one value beside every row; `None` when the rows do not line up.
fn row_value(values: &[Option<Literal>], row: usize) -> Option<Option<&Literal>> {
    match values {
        [value] => Some(value.as_ref()),
        values => values.get(row).map(Option::as_ref),
    }
}

/// Known reals as `sqlite3RealToI64` reads each, truncated toward zero and saturating at 64 bits as Rust's `as` does; any other value unknown.
fn truncated(values: &[Option<Literal>]) -> Vec<Option<Literal>> {
    values
        .iter()
        .map(|value| match value {
            Some(Literal::Real(real)) => Some(Literal::Integer(*real as i64)),
            _ => None,
        })
        .collect()
}

/// A `substr` bound as `sqlite3_value_int64` reads it, with its known values, and its DuckDB SQL clamped to `SUBSTRING_LIMIT`: a real truncated toward zero, saturating at 64 bits as `sqlite3RealToI64` does; text by its leading digits.
fn substring_bound(name: &str, bound: &Emitted) -> Result<(Emitted, String), Refusal> {
    let limit = SUBSTRING_LIMIT;
    let (integer, clamped) = match (bound.class, bound.boolean) {
        (StorageClass::Real, false) => {
            let integer = Emitted::of(
                format!("CAST(trunc({}) AS BIGINT)", bound.sql),
                StorageClass::Integer,
            );
            let values: Option<Vec<Option<Literal>>> = bound.values.as_deref().map(truncated);
            let clamped = format!(
                "CAST(trunc(least(greatest({}, -{limit}), {limit})) AS BIGINT)",
                bound.sql
            );
            match values {
                Some(values) => (integer.derived(bound).with_values(values), clamped),
                None => (integer, clamped),
            }
        }
        _ => {
            let integer = integer_value(bound, name)?;
            let clamped = format!("least(greatest({}, -{limit}), {limit})", integer.sql);
            (integer, clamped)
        }
    };
    let clamped = match (single(&integer), nullable(&integer)) {
        (Some(Literal::Integer(value)), _) => (*value).clamp(-limit, limit).to_string(),
        (_, true) => format!("(CASE WHEN {} IS NOT NULL THEN {clamped} END)", bound.sql),
        (_, false) => clamped,
    };
    Ok((integer, clamped))
}

/// The characters `substrFunc` takes from text of `length` characters, as the range it starts and ends at, `(0, 0)` for none.
fn substring_span(length: i64, start: i64, count: Option<i64>) -> (i64, i64) {
    let (mut p1, mut p2) = (start, count.unwrap_or(i64::MAX));
    if p1 < 0 {
        p1 += length;
        if p1 < 0 {
            p2 = if p2 < 0 { 0 } else { p2 + p1 };
            p1 = 0;
        }
    } else if p1 > 0 {
        p1 -= 1;
    } else if p2 > 0 {
        p2 -= 1;
    }
    if p2 < 0 {
        p2 = if p2 < -p1 { p1 } else { -p2 };
        p1 -= p2;
    }
    let from = p1.min(length);
    let to = p1.saturating_add(p2).min(length);
    match from < to {
        true => (from, to),
        false => (0, 0),
    }
}

/// Whether every row takes the same characters with its bounds clamped to `SUBSTRING_LIMIT`; where the text is a real whose text the engines may write apart, `any_text`, the bounds must take nothing from any text a real writes.
fn spans_alike(text: &Emitted, any_text: bool, bounds: &[Emitted]) -> bool {
    let known: Option<Vec<&[Option<Literal>]>> =
        bounds.iter().map(|bound| bound.values.as_deref()).collect();
    let (Some(known), Some(texts)) = (
        known,
        text.values.as_deref().or(any_text.then_some(&[None][..])),
    ) else {
        return false;
    };
    let rows = known
        .iter()
        .map(|values| values.len())
        .chain([texts.len()])
        .max()
        .unwrap_or(0);
    (0..rows).all(|row| row_spans_alike(&known, texts, any_text, row))
}

/// A bound's integer at `row`: `Some(None)` for NULL, `None` for a value that is no integer.
fn row_integer(values: &[Option<Literal>], row: usize) -> Option<Option<i64>> {
    match row_value(values, row) {
        Some(Some(Literal::Integer(integer))) => Some(Some(*integer)),
        Some(None) => Some(None),
        _ => None,
    }
}

/// Whether text of `length` characters gives the same characters with the bounds clamped to `SUBSTRING_LIMIT`, and none at all where `any_text`.
fn span_alike(length: i64, (start, count): (i64, Option<i64>), any_text: bool) -> bool {
    let limit = SUBSTRING_LIMIT;
    let clamp = |value: i64| value.clamp(-limit, limit);
    let taken = substring_span(length, start, count);
    taken == substring_span(length, clamp(start), count.map(clamp))
        && (!any_text || taken == (0, 0))
}

/// Whether `row` takes the same characters with its bounds clamped, as `spans_alike` asks of every row.
fn row_spans_alike(
    known: &[&[Option<Literal>]],
    texts: &[Option<Literal>],
    any_text: bool,
    row: usize,
) -> bool {
    let start = match row_integer(known[0], row) {
        Some(Some(start)) => start,
        Some(None) => return true,
        None => return false,
    };
    let count = match known.get(1).map(|values| row_integer(values, row)) {
        None => None,
        Some(Some(Some(count))) => Some(count),
        Some(Some(None)) => return true,
        Some(None) => return false,
    };
    match (any_text, row_value(texts, row)) {
        (true, _) => (0..=REAL_TEXT_LENGTH).all(|length| span_alike(length, (start, count), true)),
        (false, Some(Some(Literal::Text(text)))) => {
            span_alike(text.chars().count() as i64, (start, count), false)
        }
        (false, Some(None)) => true,
        _ => false,
    }
}

/// `substr` and `substring`, SQLite's `substrFunc` over text, counting characters as DuckDB's `substring` does for bounds within `SUBSTRING_LIMIT`: a bound past it is clamped where every row shows that takes the same characters.
fn substring(name: &str, args: &[Emitted]) -> Result<Emitted, Refusal> {
    let bounds: Vec<(Emitted, String)> = args[1..]
        .iter()
        .map(|bound| substring_bound(name, bound))
        .collect::<Result<_, _>>()?;
    let subject = &args[0];
    let (text, any_text) = match texts(name, std::slice::from_ref(subject)) {
        Ok(mut text) => (text.remove(0), false),
        Err(_) if subject.class == StorageClass::Real && !subject.boolean => (
            Emitted::of(
                format!("CAST({} AS VARCHAR)", subject.sql),
                StorageClass::Text,
            ),
            true,
        ),
        Err(refusal) => return Err(refusal),
    };
    let integers: Vec<Emitted> = bounds.iter().map(|(integer, _)| integer.clone()).collect();
    if let Some(null) = null_of(std::slice::from_ref(&text)).or_else(|| null_of(&integers)) {
        return Ok(null);
    }
    let within: Vec<bool> = integers
        .iter()
        .map(|integer| within_limit(integer, SUBSTRING_LIMIT))
        .collect();
    if (any_text || within.contains(&false)) && !spans_alike(&text, any_text, &integers) {
        return Err(outside(
            name,
            "no rule shows each row takes the same characters with its bounds within DuckDB's range for them",
        ));
    }
    let rest: Vec<&str> = bounds
        .iter()
        .zip(&within)
        .map(|((integer, clamped), within)| match within {
            true => integer.sql.as_str(),
            false => clamped.as_str(),
        })
        .collect();
    Ok(Emitted::of(
        format!("substring({}, {})", text.sql, rest.join(", ")),
        StorageClass::Text,
    ))
}

/// The built-in scalar and math functions, by family: the math functions here, the rest by the families after.
fn function(name: &str, args: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    match name {
        _ if JSON_FUNCTIONS.contains(&name) => json_call(name, args, site),
        _ if DATE_FUNCTIONS.contains(&name) => date_call(name, args, site),
        "acos" | "acosh" | "asin" | "asinh" | "atan" | "atanh" | "cos" | "cosh" | "sin"
        | "sinh" | "tan" | "tanh" | "exp" | "sqrt" | "degrees" | "radians" => {
            math1(name, &arity(name, args, &[1])?[0], site)
        }
        "ln" | "log10" | "log2" => logarithm(name, &arity(name, args, &[1])?[0], site),
        "log" => match arity(name, args, &[1, 2])? {
            [value] => logarithm(name, value, site),
            two => logarithm_base(two, site),
        },
        "ceil" | "ceiling" | "floor" | "trunc" => {
            rounding(name, &arity(name, args, &[1])?[0], site)
        }
        "pow" | "power" | "atan2" | "mod" => math2(name, arity(name, args, &[2])?, site),
        "pi" => {
            arity(name, args, &[0])?;
            Ok(Emitted::of("pi()".to_owned(), StorageClass::Real))
        }
        "abs" => abs(&arity(name, args, &[1])?[0]),
        "sign" => {
            let value = numeric_value(&arity(name, args, &[1])?[0], name, site)?;
            match value.class {
                StorageClass::Null => Ok(value),
                _ => Ok(Emitted {
                    narrow: true,
                    ..Emitted::of(format!("sign({})", value.sql), StorageClass::Integer)
                }
                .bounded(1)),
            }
        }
        "round" => match arity(name, args, &[1, 2])? {
            [value] => round(value, site),
            [value, digits] if single(digits) == Some(&Literal::Integer(0)) => round(value, site),
            _ => Err(outside(
                name,
                "no rule rounds to digits: SQLite rounds through its own decimal printing",
            )),
        },
        _ => text_function(name, args, site),
    }
}

/// The text functions: case folding, length, trimming, `replace`, `instr`, `substr`, `hex`, `unhex` and `unicode`.
fn text_function(name: &str, args: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    match name {
        "lower" | "upper" => case_folded(name, &arity(name, args, &[1])?[0]),
        "length" | "octet_length" => length(name, &arity(name, args, &[1])?[0]),
        "ltrim" | "rtrim" | "trim" => {
            let args = texts(name, arity(name, args, &[1, 2])?)?;
            if let Some(null) = null_of(&args) {
                return Ok(null);
            }
            let characters = match args.get(1) {
                Some(characters) => characters.sql.clone(),
                None => "' '".to_owned(),
            };
            Ok(Emitted::of(
                format!("{name}({}, {characters})", args[0].sql),
                StorageClass::Text,
            ))
        }
        "replace" => {
            let args = texts(name, arity(name, args, &[3])?)?;
            if let Some(null) = null_of(&args) {
                return Ok(null);
            }
            let empty_pattern = args[1].known().is_none_or(|values| {
                values
                    .into_iter()
                    .any(|value| matches!(value, Literal::Text(text) if text.is_empty()))
            });
            if empty_pattern && nullable(&args[2]) {
                return Err(outside(
                    name,
                    "SQLite returns the text unchanged for an empty pattern even beside a NULL replacement",
                ));
            }
            Ok(Emitted::of(
                format!("replace({}, {}, {})", args[0].sql, args[1].sql, args[2].sql),
                StorageClass::Text,
            ))
        }
        "instr" => {
            let args = texts(name, arity(name, args, &[2])?)?;
            if let Some(null) = null_of(&args) {
                return Ok(null);
            }
            Ok(Emitted::of(
                format!("instr({}, {})", args[0].sql, args[1].sql),
                StorageClass::Integer,
            ))
        }
        "substr" | "substring" => substring(name, arity(name, args, &[2, 3])?),
        "hex" => hex(&arity(name, args, &[1])?[0]),
        "unhex" => {
            let text = texts(name, arity(name, args, &[1])?)?.remove(0);
            if text.class == StorageClass::Null {
                return Ok(Emitted::of(
                    "CAST(NULL AS BLOB)".to_owned(),
                    StorageClass::Null,
                ));
            }
            let valid = text.known().is_some_and(|values| {
                values.into_iter().all(|value| {
                    matches!(value, Literal::Text(text) if text.len() % 2 == 0 && text.bytes().all(|byte| byte.is_ascii_hexdigit()))
                })
            });
            let sql = match valid {
                true => format!("from_hex({})", text.sql),
                false => format!(
                    "(CASE WHEN regexp_full_match({x}, '([0-9A-Fa-f]{{2}})*') THEN from_hex({x}) END)",
                    x = text.sql
                ),
            };
            Ok(Emitted::of(sql, StorageClass::Blob))
        }
        "unicode" => {
            let text = texts(name, arity(name, args, &[1])?)?.remove(0);
            if text.class == StorageClass::Null {
                return Ok(text);
            }
            let empty = text.known().is_none_or(|values| {
                values
                    .into_iter()
                    .any(|value| matches!(value, Literal::Text(text) if text.is_empty()))
            });
            let sql = match empty {
                true => format!("nullif(unicode({}), -1)", text.sql),
                false => format!("unicode({})", text.sql),
            };
            Ok(Emitted {
                narrow: true,
                ..Emitted::of(sql, StorageClass::Integer)
            })
        }
        _ => choice_function(name, args, site),
    }
}

/// The functions choosing among their arguments: `char`, `coalesce`, `ifnull`, `nullif`, `iif`, `if`, `max` and `min`.
fn choice_function(name: &str, args: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    match name {
        "char" => character(args),
        "coalesce" | "ifnull" => {
            let counts: &[usize] = match name {
                "ifnull" => &[2],
                _ => &[2, 3, 4, 5, 6, 7, 8],
            };
            let args = arity(name, args, counts)?;
            let class = one_class(&args.iter().collect::<Vec<_>>(), name)?;
            let items: Vec<String> = args.iter().map(stored).collect();
            Ok(Emitted {
                narrow: args.iter().any(|arg| arg.narrow),
                ..Emitted::of(format!("coalesce({})", items.join(", ")), class)
            })
        }
        "nullif" => {
            let [left, right] = arity(name, args, &[2])? else {
                return Err(refused_function(
                    name,
                    "nullif takes two arguments".to_owned(),
                ));
            };
            if left.collation.is_some() || right.collation.is_some() {
                return Err(outside(
                    name,
                    "no rule converts nullif under a collating sequence",
                ));
            }
            let equal = equality(left, right, site)?;
            Ok(Emitted {
                narrow: left.narrow,
                ..Emitted::of(
                    format!("(CASE WHEN {equal} THEN NULL ELSE {} END)", stored(left)),
                    left.class,
                )
            })
        }
        "iif" | "if" => {
            let args = arity(name, args, &[2, 3])?;
            let condition = truth(&args[0], name)?;
            let class = one_class(&args[1..].iter().collect::<Vec<_>>(), name)?;
            let sql = match &args[1..] {
                [then] => format!("(CASE WHEN {condition} THEN {} END)", stored(then)),
                [then, otherwise, ..] => format!(
                    "(CASE WHEN {condition} THEN {} ELSE {} END)",
                    stored(then),
                    stored(otherwise)
                ),
                [] => return Err(refused_function(name, format!("{name} needs a result"))),
            };
            Ok(Emitted {
                narrow: args[1..].iter().any(|arg| arg.narrow),
                ..Emitted::of(sql, class)
            })
        }
        "max" | "min" => extreme(name, args),
        _ => other_function(name, args, site),
    }
}

/// The text-building, pattern, planner-hint, type, quoting and blob functions, the last family `function` dispatches to.
fn other_function(name: &str, args: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    match name {
        "concat" => {
            let args = texts(name, arity(name, args, &[1, 2, 3, 4, 5, 6, 7, 8])?)?;
            let items: Vec<&str> = args.iter().map(|arg| arg.sql.as_str()).collect();
            Ok(Emitted::of(
                format!("concat({})", items.join(", ")),
                StorageClass::Text,
            ))
        }
        "concat_ws" => {
            let args = texts(name, arity(name, args, &[2, 3, 4, 5, 6, 7, 8])?)?;
            let items: Vec<&str> = args.iter().map(|arg| arg.sql.as_str()).collect();
            Ok(Emitted::of(
                format!("concat_ws({})", items.join(", ")),
                StorageClass::Text,
            ))
        }
        "printf" | "format" => printf(name, args),
        "like" | "glob" => {
            let args = arity(name, args, &[2, 3])?;
            matched(name, (&args[1], &args[0], args.get(2)), false, site)
        }
        "likely" | "unlikely" => Ok(arity(name, args, &[1])?[0].clone()),
        "likelihood" => {
            let [value, probability] = arity(name, args, &[2])? else {
                return Err(refused_function(
                    name,
                    "likelihood takes two arguments".to_owned(),
                ));
            };
            match single(probability) {
                Some(Literal::Real(real)) if (0.0..=1.0).contains(real) => Ok(value.clone()),
                _ => Err(outside(
                    name,
                    "SQLite requires a literal probability between 0.0 and 1.0",
                )),
            }
        }
        "typeof" => {
            let value = &arity(name, args, &[1])?[0];
            let written = value.class.name().to_ascii_lowercase();
            let sql = match (value.class, nullable(value)) {
                (StorageClass::Null, _) => "'null'".to_owned(),
                (_, false) => format!("'{written}'"),
                (_, true) => format!(
                    "(CASE WHEN {} IS NULL THEN 'null' ELSE '{written}' END)",
                    value.sql
                ),
            };
            Ok(Emitted::of(sql, StorageClass::Text))
        }
        "quote" | "unistr_quote" => quote(name, &arity(name, args, &[1])?[0]),
        "unistr" => {
            let text = texts(name, arity(name, args, &[1])?)?.remove(0);
            let plain = text.class == StorageClass::Null
                || text.known().is_some_and(|values| {
                    values
                        .into_iter()
                        .all(|value| matches!(value, Literal::Text(text) if !text.contains('\\')))
                });
            match plain {
                true => Ok(text),
                false => Err(outside(name, "no rule reads a backslash escape")),
            }
        }
        "zeroblob" => {
            let count = bounded_integers(name, arity(name, args, &[1])?, MAX_ZEROBLOB)?.remove(0);
            let sql = match count.class {
                StorageClass::Null => "from_hex('')".to_owned(),
                _ => format!("repeat(from_hex('00'), greatest({}, 0))", count.sql),
            };
            Ok(Emitted::of(sql, StorageClass::Blob))
        }
        _ => Err(refused_function(
            name,
            format!("no rule converts the function {name}"),
        )),
    }
}

/// An argument's SQL as a value of its storage class: a boolean as its integer.
fn stored(value: &Emitted) -> String {
    match value.boolean {
        true => format!("CAST({} AS BIGINT)", value.sql),
        false => value.sql.clone(),
    }
}

/// `length` and `octet_length`: characters or bytes of text, bytes of a blob, of a number's text.
fn length(name: &str, value: &Emitted) -> Result<Emitted, Refusal> {
    let sql = match value.class {
        StorageClass::Null => return Ok(value.clone()),
        StorageClass::Blob => format!("octet_length({})", value.sql),
        _ => {
            let text = texts(name, std::slice::from_ref(value))?.remove(0);
            match name {
                "length" => format!("length({})", text.sql),
                _ => format!("strlen({})", text.sql),
            }
        }
    };
    Ok(Emitted::of(sql, StorageClass::Integer))
}

/// `hex`: upper-case hexadecimal of the value's bytes, of a number's text; NULL gives empty text.
fn hex(value: &Emitted) -> Result<Emitted, Refusal> {
    let bytes = match value.class {
        StorageClass::Null => return Ok(literal_emitted(Some(Literal::Text(String::new())))),
        StorageClass::Blob => value.clone(),
        _ => texts("hex", std::slice::from_ref(value))?.remove(0),
    };
    let sql = match nullable(&bytes) {
        true => format!("coalesce(hex({}), '')", bytes.sql),
        false => format!("hex({})", bytes.sql),
    };
    Ok(Emitted::of(sql, StorageClass::Text))
}

/// `char(...)`: the characters of the code points given, NULL read as 0 and a value outside Unicode as U+FFFD, as SQLite's `charFunc` does; surrogates are refused.
fn character(args: &[Emitted]) -> Result<Emitted, Refusal> {
    let mut parts: Vec<String> = Vec::with_capacity(args.len());
    for arg in args {
        let point = integer_value(arg, "char")?;
        let Some(values) = point.values.as_ref() else {
            return Err(outside(
                "char",
                "no rule converts a code point conversion does not know",
            ));
        };
        let surrogate = values.iter().flatten().any(|value| {
            matches!(value, Literal::Integer(integer) if (0xD800..=0xDFFF).contains(integer))
        });
        if surrogate {
            return Err(outside(
                "char",
                "SQLite writes a surrogate code point as invalid UTF-8",
            ));
        }
        let plain = values.iter().all(|value| {
            matches!(value, Some(Literal::Integer(integer)) if (0..=0x10FFFF).contains(integer))
        });
        let code = match (plain, point.class) {
            (true, _) => point.sql.clone(),
            (false, StorageClass::Null) => "0".to_owned(),
            (false, _) => format!(
                "CASE WHEN {x} IS NULL THEN 0 WHEN {x} BETWEEN 0 AND 1114111 THEN {x} ELSE 65533 END",
                x = point.sql
            ),
        };
        parts.push(format!("chr(CAST({code} AS INTEGER))"));
    }
    let sql = match parts.is_empty() {
        true => "''".to_owned(),
        false => parts.join(" || "),
    };
    Ok(Emitted::of(sql, StorageClass::Text))
}

/// Whether an argument's value at `row`, a literal's one value beside every row, is a zero, and then whether it is -0.0; `None` when its values are unknown.
fn zero_sign(arg: &Emitted, row: usize) -> Option<Option<bool>> {
    let values = arg.values.as_ref()?;
    match values.get(if values.len() == 1 { 0 } else { row }) {
        Some(Some(Literal::Real(real))) if *real == DOUBLE_ZERO => {
            Some(Some(real.is_sign_negative()))
        }
        _ => Some(None),
    }
}

/// Whether the arguments may hold both 0.0 and -0.0 at `row`: unknown values may.
fn mixed_zero_row(args: &[Emitted], row: usize) -> bool {
    let signs: Option<Vec<Option<bool>>> = args.iter().map(|arg| zero_sign(arg, row)).collect();
    match signs {
        None => true,
        Some(signs) => {
            let mut zeros = signs.into_iter().flatten();
            match zeros.next() {
                Some(first) => zeros.any(|sign| sign != first),
                None => false,
            }
        }
    }
}

/// Multi-argument `max` and `min`: NULL when any argument is, else the greatest or least value, every argument of one storage class.
fn extreme(name: &str, args: &[Emitted]) -> Result<Emitted, Refusal> {
    if args
        .iter()
        .any(|arg| arg.collation.is_some() || arg.class == StorageClass::Blob)
    {
        return Err(outside(
            name,
            "no rule converts it under a collating sequence or of blobs",
        ));
    }
    let class = one_class(&args.iter().collect::<Vec<_>>(), name)?;
    let rows = args
        .iter()
        .map(|arg| arg.values.as_ref().map_or(1, Vec::len))
        .max()
        .unwrap_or(1);
    let mixed_zero = class == StorageClass::Real && (0..rows).any(|row| mixed_zero_row(args, row));
    if mixed_zero {
        return Err(outside(
            name,
            "no rule shows which of 0.0 and -0.0 SQLite returns when a row holds both",
        ));
    }
    if args.iter().any(|arg| arg.class == StorageClass::Null) {
        return Ok(Emitted::of("NULL".to_owned(), StorageClass::Null));
    }
    let items: Vec<String> = args.iter().map(stored).collect();
    let function = match name {
        "max" => "greatest",
        _ => "least",
    };
    let call = format!("{function}({})", items.join(", "));
    let nulls: Vec<String> = args
        .iter()
        .filter(|arg| nullable(arg))
        .map(|arg| format!("{} IS NULL", arg.sql))
        .collect();
    let sql = match nulls.is_empty() {
        true => call,
        false => format!(
            "(CASE WHEN {} THEN NULL ELSE {call} END)",
            nulls.join(" OR ")
        ),
    };
    Ok(Emitted {
        narrow: args.iter().any(|arg| arg.narrow),
        ..Emitted::of(sql, class)
    })
}

/// `quote` and `unistr_quote`, SQLite's `sqlite3QuoteValue`: an integer's digits, a real as its text, text in single quotes with each quote doubled, a blob as `X'..'`, NULL as `NULL`; `unistr_quote` escapes a backslash and control characters, which no rule writes.
fn quote(name: &str, value: &Emitted) -> Result<Emitted, Refusal> {
    let sql = match value.class {
        StorageClass::Null => return Ok(literal_emitted(Some(Literal::Text("NULL".to_owned())))),
        StorageClass::Integer => format!("CAST({} AS VARCHAR)", stored(value)),
        StorageClass::Real => text_value(value, name)?.sql,
        StorageClass::Blob => format!("('X''' || hex({}) || '''')", value.sql),
        StorageClass::Text => {
            let escaped = |text: &str| match name {
                "unistr_quote" => text.contains('\\') || text.chars().any(char::is_control),
                _ => text.contains('\0'),
            };
            let plain = value.known().is_some_and(|values| {
                values
                    .into_iter()
                    .all(|value| matches!(value, Literal::Text(text) if !escaped(text)))
            });
            if !plain {
                return Err(outside(
                    name,
                    "no rule writes the escapes SQLite writes for a backslash, a control character or NUL",
                ));
            }
            format!("('''' || replace({}, '''', '''''') || '''')", value.sql)
        }
    };
    let sql = match nullable(value) {
        true => format!("coalesce({sql}, {})", text_sql("NULL")),
        false => sql,
    };
    Ok(Emitted::of(sql, StorageClass::Text))
}

/// A field width or precision as a `printf` format gives it: digits, or `*` taking the next argument.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Count {
    Fixed(i64),
    Star,
}

/// One `%` conversion of a `printf` format, with the flags `sqlite3_str_vappendf` reads before its letter.
#[derive(Clone, Debug, Default)]
struct Conversion {
    /// The conversion as written, from `%` to its letter.
    written: String,
    /// `-`: padded on the right.
    left: bool,
    /// `+` or space: the sign written before a positive number.
    prefix: Option<u8>,
    /// `#`: the alternate form.
    alternate: bool,
    /// `!`: widths and precisions of text in characters.
    characters: bool,
    /// `0`: padded with zeros.
    zero: bool,
    /// `,`: thousands separated.
    thousands: bool,
    width: Option<Count>,
    precision: Option<Count>,
    letter: u8,
}

impl Conversion {
    /// The arguments the conversion takes: a `*` width, a `*` precision and its value.
    fn arguments(&self) -> usize {
        let stars = [self.width, self.precision]
            .iter()
            .filter(|count| **count == Some(Count::Star))
            .count();
        let value = !matches!(self.letter, b'%' | b'n');
        stars + usize::from(value)
    }

    /// Whether it has no flag, width or precision.
    fn plain(&self) -> bool {
        !(self.left || self.alternate || self.characters || self.zero || self.thousands)
            && self.prefix.is_none()
            && self.width.is_none()
            && self.precision.is_none()
    }
}

/// A piece of a `printf` format: text written as it is, a conversion, or where SQLite stops writing.
#[derive(Clone, Debug)]
enum Piece {
    Text(String),
    Conversion(Conversion),
}

/// The digits from `i`, read as `sqlite3_str_vappendf` reads a width or precision: wrapping, kept to 31 bits; and the index after them.
fn count_at(z: &[u8], mut i: usize) -> (i64, usize) {
    let mut value: u32 = 0;
    while let Some(digit) = z.get(i).filter(|byte| byte.is_ascii_digit()) {
        value = value.wrapping_mul(10).wrapping_add(u32::from(digit - b'0'));
        i += 1;
    }
    (i64::from(value & 0x7fff_ffff), i)
}

/// The conversion whose `%` is at `start`, its flags, width, precision and letter as `sqlite3_str_vappendf` reads them, and the index of its letter.
fn conversion_at(format: &str, start: usize) -> (Conversion, usize) {
    let z = format.as_bytes();
    let at = |index: usize| z.get(index).copied().unwrap_or(0);
    let mut conversion = Conversion::default();
    let mut i = start + 1;
    let mut c = at(i);
    loop {
        match c {
            b'-' => conversion.left = true,
            b'+' | b' ' => conversion.prefix = Some(c),
            b'#' => conversion.alternate = true,
            b'!' => conversion.characters = true,
            b'0' => conversion.zero = true,
            b',' => conversion.thousands = true,
            b'l' => {
                i += 1 + usize::from(at(i + 1) == b'l');
                c = at(i);
                break;
            }
            b'1'..=b'9' => {
                let (width, next) = count_at(z, i);
                conversion.width = Some(Count::Fixed(width));
                i = next;
                c = at(i);
                if c != b'.' && c != b'l' {
                    break;
                }
                i -= 1;
            }
            b'*' => {
                conversion.width = Some(Count::Star);
                if at(i + 1) != b'.' && at(i + 1) != b'l' {
                    i += 1;
                    c = at(i);
                    break;
                }
            }
            b'.' => {
                i += 1;
                if at(i) == b'*' {
                    conversion.precision = Some(Count::Star);
                    i += 1;
                } else {
                    let (precision, next) = count_at(z, i);
                    conversion.precision = Some(Count::Fixed(precision));
                    i = next;
                }
                c = at(i);
                if c != b'l' {
                    break;
                }
                i -= 1;
            }
            _ => break,
        }
        i += 1;
        c = at(i);
        if c == 0 {
            break;
        }
    }
    conversion.letter = c;
    conversion.written = format
        .get(start..=i.min(z.len() - 1))
        .unwrap_or("")
        .to_owned();
    (conversion, i)
}

/// A `printf` format split into its pieces as `sqlite3_str_vappendf` reads it: a `%` ending the format is written as it is, and SQLite stops at a conversion it does not know.
fn printf_pieces(format: &str) -> Vec<Piece> {
    let mut pieces: Vec<Piece> = Vec::new();
    let mut text = String::new();
    let mut i = 0;
    while i < format.len() {
        let next = format[i..]
            .find('%')
            .map_or(format.len(), |offset| i + offset);
        text.push_str(&format[i..next]);
        if next + 1 >= format.len() {
            if next < format.len() {
                text.push('%');
            }
            break;
        }
        if !text.is_empty() {
            pieces.push(Piece::Text(std::mem::take(&mut text)));
        }
        let (conversion, letter) = conversion_at(format, next);
        let known = conversion.letter.is_ascii_alphabetic() || conversion.letter == b'%';
        pieces.push(Piece::Conversion(conversion));
        if !known {
            return pieces;
        }
        i = letter + 1;
    }
    if !text.is_empty() {
        pieces.push(Piece::Text(text));
    }
    pieces
}

/// The arguments a `printf` call passes, as `PrintfArguments` hands them out: one past the last is missing.
struct Arguments<'a> {
    values: &'a [Option<Literal>],
    used: usize,
}

impl Arguments<'_> {
    /// The next argument, `None` when it is missing and `Some(None)` when it is NULL.
    fn next(&mut self) -> Option<Option<&Literal>> {
        let value = self.values.get(self.used).map(Option::as_ref);
        self.used += 1;
        value
    }

    /// `getIntArg`: 0 for a missing or NULL argument, a real truncated toward zero and saturated.
    fn integer(&mut self, name: &str) -> Result<i64, Refusal> {
        match self.next() {
            None | Some(None) => Ok(0),
            Some(Some(Literal::Integer(integer))) => Ok(*integer),
            Some(Some(Literal::Real(real))) => Ok(*real as i64),
            Some(Some(Literal::Text(text))) => match affinity_number(text) {
                Some(Literal::Integer(integer)) => Ok(integer),
                _ => Err(outside(name, "no rule reads this text as a printf integer")),
            },
            Some(Some(Literal::Blob(_))) => {
                Err(outside(name, "no rule reads a blob as a printf integer"))
            }
        }
    }

    /// `getDoubleArg`: 0.0 for a missing or NULL argument; only a zero, whose digits SQLite writes exactly, is admitted.
    fn zero(&mut self, name: &str) -> Result<(), Refusal> {
        match self.next() {
            None | Some(None) => Ok(()),
            Some(Some(Literal::Integer(0))) => Ok(()),
            Some(Some(Literal::Real(real))) if *real == DOUBLE_ZERO => Ok(()),
            _ => Err(outside(
                name,
                "no rule writes a nonzero number with %f, %e or %g as SQLite's printf rounds it",
            )),
        }
    }

    /// `getTextArg`: `None` for a missing or NULL argument, a number's text.
    fn text(&mut self, name: &str) -> Result<Option<String>, Refusal> {
        match self.next() {
            None | Some(None) => Ok(None),
            Some(Some(Literal::Integer(integer))) => Ok(Some(integer.to_string())),
            Some(Some(Literal::Real(real))) => match real_text(*real) {
                Some(text) => Ok(Some(text)),
                None => Err(outside(
                    name,
                    "no rule shows the real is written as SQLite writes it",
                )),
            },
            Some(Some(Literal::Text(text))) if !text.contains('\0') => Ok(Some(text.clone())),
            Some(Some(_)) => Err(outside(
                name,
                "no rule writes a blob or text holding NUL with printf",
            )),
        }
    }
}

/// `text` padded with spaces to `width` bytes, on the right when `left`.
fn padded(text: String, width: i64, left: bool) -> String {
    let pad = " ".repeat(usize::try_from(width - text.len() as i64).unwrap_or(0));
    match left {
        true => text + &pad,
        false => pad + &text,
    }
}

/// The bytes of `text` before `limit` bytes, or before `limit` characters when `characters`; `None` where the bytes would split a character.
fn text_prefix(text: &str, limit: i64, characters: bool) -> Option<&str> {
    let Ok(limit) = usize::try_from(limit) else {
        return Some(text);
    };
    match characters {
        true => Some(
            text.char_indices()
                .nth(limit)
                .map_or(text, |(at, _)| &text[..at]),
        ),
        false => text.get(..limit.min(text.len())),
    }
}

/// An unsigned number's digits in `base`, upper case when `upper`.
fn radix_digits(mut value: u64, base: u64, upper: bool) -> String {
    let set: &[u8] = if upper {
        b"0123456789ABCDEF"
    } else {
        b"0123456789abcdef"
    };
    let mut digits: Vec<u8> = Vec::new();
    loop {
        digits.push(set[(value % base) as usize]);
        value /= base;
        if value == 0 {
            break;
        }
    }
    digits.reverse();
    String::from_utf8(digits).unwrap_or_default()
}

/// An integer conversion, `%d`, `%i`, `%u`, `%o`, `%x`, `%X`, `%p` and `%r`, as `sqlite3_str_vappendf` writes it.
fn integer_text(conversion: &Conversion, value: i64, width: i64, precision: i64) -> String {
    let letter = conversion.letter;
    let (prefix, magnitude) = match letter {
        b'd' | b'i' | b'r' if value < 0 => (Some(b'-'), value.unsigned_abs()),
        b'd' | b'i' | b'r' => (conversion.prefix, value.unsigned_abs()),
        _ => (None, value as u64),
    };
    let (base, upper, marker) = match letter {
        b'o' => (8, false, "0"),
        b'x' => (16, false, "0x"),
        b'X' => (16, true, "0X"),
        b'p' => (16, true, "0x"),
        _ => (10, false, ""),
    };
    let alternate = conversion.alternate && magnitude != 0;
    let mut precision = precision;
    let signed = i64::from(prefix.is_some());
    if conversion.zero && precision < width - signed {
        precision = width - signed;
    }
    let mut digits = radix_digits(magnitude, base, upper);
    if letter == b'r' {
        let last = magnitude % 10;
        let suffix = match (last, (magnitude / 10) % 10) {
            (_, 1) | (4.., _) | (0, _) => "th",
            (1, _) => "st",
            (2, _) => "nd",
            _ => "rd",
        };
        digits.push_str(suffix);
    }
    let length = digits.len() as i64;
    if precision > length {
        digits = "0".repeat((precision - length) as usize) + &digits;
    }
    if conversion.thousands && matches!(letter, b'd' | b'i' | b'u') {
        let bytes = digits.as_bytes();
        let mut grouped = String::with_capacity(bytes.len() * 4 / 3 + 1);
        for (index, digit) in bytes.iter().enumerate() {
            if index > 0 && (bytes.len() - index).is_multiple_of(3) {
                grouped.push(',');
            }
            grouped.push(char::from(*digit));
        }
        digits = grouped;
    }
    let mut out = String::new();
    if alternate {
        out.push_str(marker);
    }
    if let Some(prefix) = prefix {
        out.insert(0, char::from(prefix));
    }
    out.push_str(&digits);
    padded(out, width, conversion.left)
}

/// A floating-point conversion, `%f`, `%e`, `%E`, `%g` and `%G`, of zero, the one double whose digits `sqlite3FpDecode` gives exactly at every precision.
fn zero_text(conversion: &Conversion, width: i64, precision: i64) -> String {
    let letter = conversion.letter;
    let mut precision = if precision < 0 { 6 } else { precision };
    let generic = matches!(letter, b'g' | b'G');
    let exponent = matches!(letter, b'e' | b'E');
    let trim = match generic {
        true => {
            precision = precision.max(1) - 1;
            !conversion.alternate
        }
        false => conversion.characters,
    };
    let point = precision > 0 || conversion.alternate || conversion.characters;
    let mut out = String::from("0");
    if point {
        out.push('.');
    }
    if precision > 0 && !trim {
        out.push_str(&"0".repeat(precision as usize));
    }
    if trim && point {
        while out.ends_with('0') && out.len() > 1 {
            out.pop();
        }
        if out.ends_with('.') {
            match conversion.characters {
                true => out.push('0'),
                false => {
                    out.pop();
                }
            }
        }
    }
    if exponent {
        out.push_str(if letter == b'E' { "E+00" } else { "e+00" });
    }
    let sign = conversion.prefix.map(char::from);
    let length = out.len() as i64 + i64::from(sign.is_some());
    let pad = usize::try_from(width - length).unwrap_or(0);
    let sign = sign.map(String::from).unwrap_or_default();
    match (conversion.left, conversion.zero) {
        (true, _) => sign + &out + &" ".repeat(pad),
        (false, false) => " ".repeat(pad) + &sign + &out,
        (false, true) => sign + &"0".repeat(pad) + &out,
    }
}

/// `%q`, `%Q` and `%w`: the text with each quote doubled, `%Q` in quotes, NULL as `(NULL)` or `NULL`.
fn escaped_text(
    conversion: &Conversion,
    text: Option<String>,
    precision: i64,
    name: &str,
) -> Result<String, Refusal> {
    let letter = conversion.letter;
    if conversion.alternate && letter != b'w' {
        return Err(outside(
            name,
            "no rule writes the backslash escapes of %#q and %#Q",
        ));
    }
    let quote = if letter == b'w' { '"' } else { '\'' };
    let (text, quoted) = match text {
        None if letter == b'Q' => ("NULL".to_owned(), false),
        None => ("(NULL)".to_owned(), false),
        Some(text) => (text, letter == b'Q'),
    };
    let Some(kept) = text_prefix(&text, precision, conversion.characters) else {
        return Err(outside(name, "the precision splits a character"));
    };
    let doubled = kept.replace(quote, &format!("{quote}{quote}"));
    Ok(match quoted {
        true => format!("'{doubled}'"),
        false => doubled,
    })
}

/// A conversion as `sqlite3_str_vappendf` writes it with `args`, `None` where SQLite stops writing; a refusal where no rule shows the text.
fn conversion_text(
    conversion: &Conversion,
    args: &mut Arguments<'_>,
    name: &str,
) -> Result<Option<String>, Refusal> {
    let mut width = match conversion.width {
        None => 0,
        Some(Count::Fixed(width)) => width,
        Some(Count::Star) => i64::from(args.integer(name)? as i32),
    };
    let mut left = conversion.left;
    if width < 0 {
        left = true;
        width = if width >= -i64::from(i32::MAX) {
            -width
        } else {
            0
        };
    }
    let precision = match conversion.precision {
        None => -1,
        Some(Count::Fixed(precision)) => precision,
        Some(Count::Star) => match i64::from(args.integer(name)? as i32) {
            precision if precision < -i64::from(i32::MAX) => -1,
            precision => precision.abs(),
        },
    };
    if width > PRINTF_LIMIT || precision > PRINTF_LIMIT {
        return Err(outside(
            name,
            "no rule writes so wide or long a printf field",
        ));
    }
    let conversion = &Conversion {
        left,
        ..conversion.clone()
    };
    let utf8_width = |text: &str| match conversion.characters && width > 0 {
        true => width + (text.len() - text.chars().count()) as i64,
        false => width,
    };
    Ok(Some(match conversion.letter {
        b'd' | b'i' | b'u' | b'o' | b'x' | b'X' | b'p' | b'r' => {
            let value = args.integer(name)?;
            integer_text(conversion, value, width, precision)
        }
        b'f' | b'e' | b'E' | b'g' | b'G' => {
            args.zero(name)?;
            zero_text(conversion, width, precision)
        }
        b's' | b'z' => {
            let text = args.text(name)?.unwrap_or_default();
            let Some(kept) = text_prefix(&text, precision, conversion.characters) else {
                return Err(outside(name, "the precision splits a character"));
            };
            let width = utf8_width(kept);
            padded(kept.to_owned(), width, left)
        }
        b'q' | b'Q' | b'w' => {
            let text = escaped_text(conversion, args.text(name)?, precision, name)?;
            let width = utf8_width(&text);
            padded(text, width, left)
        }
        b'j' | b'J' => match args.text(name)? {
            None => {
                let text = if conversion.letter == b'J' {
                    "null"
                } else {
                    ""
                };
                padded(text.to_owned(), width, left || text.is_empty())
            }
            Some(_) => {
                return Err(outside(
                    name,
                    "no rule writes the JSON escapes of %j and %J",
                ));
            }
        },
        b'%' => padded("%".to_owned(), width, left),
        b'n' => String::new(),
        b'c' => return Err(outside(name, "no rule writes %c, which can write NUL")),
        _ => return Ok(None),
    }))
}

/// SQLite's `printf` of a format with known arguments.
fn printf_text(format: &str, values: &[Option<Literal>], name: &str) -> Result<String, Refusal> {
    let mut args = Arguments { values, used: 0 };
    let mut out = String::new();
    for piece in printf_pieces(format) {
        match piece {
            Piece::Text(text) => out.push_str(&text),
            Piece::Conversion(conversion) => match conversion_text(&conversion, &mut args, name)? {
                Some(text) => out.push_str(&text),
                None => break,
            },
        }
    }
    Ok(out)
}

/// A conversion whose value is a fixture column, as DuckDB SQL: only `%d`, `%i`, `%s`, `%z`, `%q`, `%Q` and `%w` with no flag, width or precision, a NULL written as SQLite writes it.
fn conversion_sql(conversion: &Conversion, value: &Emitted, name: &str) -> Result<String, Refusal> {
    if !conversion.plain() {
        return Err(outside(
            name,
            "no rule writes a printf flag, width or precision over a value that is not a constant",
        ));
    }
    if matches!(conversion.letter, b'd' | b'i') {
        let integer = integer_value(value, name)?;
        return Ok(match (integer.class, nullable(&integer)) {
            (StorageClass::Null, _) => text_sql("0"),
            (_, true) => format!("coalesce(CAST({} AS VARCHAR), '0')", stored(&integer)),
            (_, false) => format!("CAST({} AS VARCHAR)", stored(&integer)),
        });
    }
    let text = texts(name, std::slice::from_ref(value))?.remove(0);
    let x = &text.sql;
    let null = match conversion.letter {
        b's' | b'z' => "",
        b'Q' => "NULL",
        b'q' | b'w' => "(NULL)",
        _ => {
            return Err(outside(
                name,
                &format!(
                    "no rule writes {} over a value that is not a constant",
                    conversion.written
                ),
            ));
        }
    };
    let sql = match conversion.letter {
        b's' | b'z' => x.clone(),
        b'Q' => format!("('''' || replace({x}, '''', '''''') || '''')"),
        b'q' => format!("replace({x}, '''', '''''')"),
        _ => format!("replace({x}, '\"', '\"\"')"),
    };
    Ok(match nullable(&text) {
        true => format!("coalesce({sql}, {})", text_sql(null)),
        false => sql,
    })
}

/// `printf` and `format`, SQLite's own `sqlite3_str_vappendf`: a constant format's conversions written one by one, each folded when its arguments are constants; a fixture column of formats with no arguments has each conversion replaced by its text, which every row shows gives SQLite's.
fn printf(name: &str, args: &[Emitted]) -> Result<Emitted, Refusal> {
    let Some((format, rest)) = args.split_first() else {
        return Ok(literal_emitted(None));
    };
    let format = texts(name, std::slice::from_ref(format))?.remove(0);
    if format.class == StorageClass::Null {
        return Ok(literal_emitted(None));
    }
    let Some(Literal::Text(text)) = single(&format) else {
        return match rest.is_empty() {
            true => printf_column(name, &format),
            false => Err(outside(
                name,
                "no rule converts a format that is not a constant with arguments",
            )),
        };
    };
    let constant = |arg: &Emitted| match (arg.constant, arg.values.as_deref()) {
        (true, Some([value])) => Some(value.clone()),
        _ => None,
    };
    let mut parts: Vec<String> = Vec::new();
    let mut written = String::new();
    let mut args = rest.iter();
    for piece in printf_pieces(text) {
        let conversion = match piece {
            Piece::Text(text) => {
                written.push_str(&text);
                continue;
            }
            Piece::Conversion(conversion) => conversion,
        };
        let taken: Vec<&Emitted> = args.by_ref().take(conversion.arguments()).collect();
        let values: Option<Vec<Option<Literal>>> = taken.iter().map(|arg| constant(arg)).collect();
        let sql = match (values, taken.as_slice()) {
            (Some(values), _) => {
                let mut known = Arguments {
                    values: &values,
                    used: 0,
                };
                match conversion_text(&conversion, &mut known, name)? {
                    Some(text) => {
                        written.push_str(&text);
                        continue;
                    }
                    None => break,
                }
            }
            (None, [value]) => conversion_sql(&conversion, value, name)?,
            (None, _) => {
                return Err(outside(
                    name,
                    "no rule writes a * width or precision that is not a constant",
                ));
            }
        };
        if !written.is_empty() {
            parts.push(text_sql(&std::mem::take(&mut written)));
        }
        parts.push(sql);
    }
    if parts.is_empty() {
        return Ok(literal_emitted(Some(Literal::Text(written))));
    }
    if !written.is_empty() {
        parts.push(text_sql(&written));
    }
    Ok(Emitted::of(parts.join(" || "), StorageClass::Text))
}

/// `printf` of a fixture column of formats and no arguments: each conversion the formats hold replaced in turn by the text it writes with no argument, which every row shows gives SQLite's text.
fn printf_column(name: &str, format: &Emitted) -> Result<Emitted, Refusal> {
    let unknown = || {
        outside(
            name,
            "no rule shows each format row by row writes as SQLite's printf",
        )
    };
    let values = format.values.as_deref().ok_or_else(unknown)?;
    let mut replacements: Vec<(String, String)> = Vec::new();
    for value in values.iter().flatten() {
        let Literal::Text(text) = value else {
            return Err(unknown());
        };
        for piece in printf_pieces(text) {
            if let Piece::Conversion(conversion) = piece {
                let mut none = Arguments {
                    values: &[],
                    used: 0,
                };
                let Some(written) = conversion_text(&conversion, &mut none, name)? else {
                    break;
                };
                if !replacements
                    .iter()
                    .any(|(seen, _)| *seen == conversion.written)
                {
                    replacements.push((conversion.written, written));
                }
            }
        }
    }
    replacements
        .sort_by_key(|(written, text)| (text.contains('%'), std::cmp::Reverse(written.len())));
    for value in values.iter().flatten() {
        let Literal::Text(text) = value else {
            return Err(unknown());
        };
        let replaced = replacements
            .iter()
            .fold(text.clone(), |text, (written, by)| {
                text.replace(written.as_str(), by)
            });
        if replaced != printf_text(text, &[], name)? {
            return Err(unknown());
        }
    }
    let sql = replacements
        .iter()
        .fold(format.sql.clone(), |sql, (written, by)| {
            format!("replace({sql}, {}, {})", text_sql(written), text_sql(by))
        });
    Ok(Emitted::of(sql, StorageClass::Text))
}
