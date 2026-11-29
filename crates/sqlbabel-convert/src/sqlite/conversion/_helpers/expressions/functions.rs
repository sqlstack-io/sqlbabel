//! SQLite's built-in scalar and math functions to DuckDB, each by the C function that implements it.

use serde_json::Value;
use sqlbabel_diagnostics::classification::models::{Construct, ConstructFamily};
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::sqlite::conversion::_helpers::expressions::dates::date_call;
use crate::sqlite::conversion::_helpers::expressions::expressions::{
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
    literal_emitted, reads_alike, single, text_sql,
};
use crate::sqlite::conversion::constants::{
    ASCII_LOWER, ASCII_UPPER, DATE_FUNCTIONS, DOUBLE_ONE, DOUBLE_ZERO, FUNCTION_RULE,
    JSON_FUNCTIONS, MAX_ZEROBLOB, ROUND_EXACT_LIMIT, SUBSTRING_LIMIT,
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
                .all(|value| matches!(value, Literal::Integer(integer) if integer.abs() <= limit))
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
        "substr" | "substring" => {
            let args = arity(name, args, &[2, 3])?;
            let text = texts(name, &args[..1])?.remove(0);
            let bounds = bounded_integers(name, &args[1..], SUBSTRING_LIMIT)?;
            if let Some(null) = null_of(std::slice::from_ref(&text)).or_else(|| null_of(&bounds)) {
                return Ok(null);
            }
            let rest: Vec<&str> = bounds.iter().map(|bound| bound.sql.as_str()).collect();
            Ok(Emitted::of(
                format!("substring({}, {})", text.sql, rest.join(", ")),
                StorageClass::Text,
            ))
        }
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
        "printf" | "format" => {
            let format = texts(name, arity(name, args, &[1])?)?.remove(0);
            let plain = format.class == StorageClass::Null
                || format.known().is_some_and(|values| {
                    values
                        .into_iter()
                        .all(|value| matches!(value, Literal::Text(text) if !text.contains('%')))
                });
            match plain {
                true => Ok(format),
                false => Err(outside(name, "no rule converts a format holding `%`")),
            }
        }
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
