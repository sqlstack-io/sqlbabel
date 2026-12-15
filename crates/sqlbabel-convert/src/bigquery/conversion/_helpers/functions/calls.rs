//! Function calls: the mathematical, conditional and conversion functions, `SAFE.` calls and the `SAFE_` functions.

use serde_json::Value;
use sqlbabel_diagnostics::classification::models::{Construct, ConstructFamily};
use sqlbabel_diagnostics::failures::constants::USER_RAISED;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::bigquery::conversion::_helpers::expressions::casts::cast_value;
use crate::bigquery::conversion::_helpers::expressions::conditionals::{coalesce, if_call, nullif};
use crate::bigquery::conversion::_helpers::expressions::dispatch::{
    coerced, common_type, expression, int_constant, is_null, rendered,
};
use crate::bigquery::conversion::_helpers::expressions::operators::{
    arithmetic_of, bytes_bit_count, division_of, may_be_nan, negated, null_of,
};
use crate::bigquery::conversion::_helpers::functions::aggregates::plain_aggregate;
use crate::bigquery::conversion::_helpers::functions::arrays::array_call;
use crate::bigquery::conversion::_helpers::functions::buckets::bucket_call;
use crate::bigquery::conversion::_helpers::functions::collation::collate;
use crate::bigquery::conversion::_helpers::functions::dates::date_call;
use crate::bigquery::conversion::_helpers::functions::distances::distance_call;
use crate::bigquery::conversion::_helpers::functions::formats::format_call;
use crate::bigquery::conversion::_helpers::functions::geography::geography;
use crate::bigquery::conversion::_helpers::functions::intervals::interval_call;
use crate::bigquery::conversion::_helpers::functions::json::json_call;
use crate::bigquery::conversion::_helpers::functions::net::net_call;
use crate::bigquery::conversion::_helpers::functions::normalization::normalize_call;
use crate::bigquery::conversion::_helpers::functions::parses::parse_call;
use crate::bigquery::conversion::_helpers::functions::preprocessing::preprocess;
use crate::bigquery::conversion::_helpers::functions::ranges::range_call;
use crate::bigquery::conversion::_helpers::functions::strings::string_call;
use crate::bigquery::conversion::_helpers::functions::strings::utf8_replaced;
use crate::bigquery::conversion::_helpers::functions::structs::struct_call;
use crate::bigquery::conversion::_helpers::functions::user_functions::user_call;
use crate::bigquery::conversion::_helpers::queries::subqueries::{array_subquery, is_query};
use crate::bigquery::conversion::_helpers::support::guards::{
    conditions, finite_part, guarded, number_holds, part, typed,
};
use crate::bigquery::conversion::_helpers::support::scope::Site;
use crate::bigquery::conversion::_helpers::support::tree::{
    field, identifier, list, node_kind, outside_function, refused_function, understood,
};
use crate::bigquery::conversion::constants::{
    COLLATE_NAME, CONDITIONAL_RULE, DOMAIN_ERROR, DOUBLE_ONE, DOUBLE_ZERO, LEAST_NAME, MATH_RULE,
    ML_QUALIFIER, MOD_NAME, NAMED_ARGUMENTS, NET_QUALIFIER, NUMBER_TEXT_ERROR, NUMERIC_PATTERN,
    ROUND_EXTRA_ARGUMENTS, SAFE_PREFIX, SAFE_QUALIFIER, SAFE_RULE, SQRT_ERROR, STRING_RULE,
    STRUCT_NAME, TEXT_ANALYZE,
};
use crate::bigquery::conversion::models::{BigqueryType, Constant, Emitted};

/// The one-argument functions DuckDB computes with the C library call BigQuery makes, whose result is finite for every finite argument.
const TOTAL_FUNCTIONS: &[(&str, &str)] = &[
    ("SIN", "sin"),
    ("COS", "cos"),
    ("TAN", "tan"),
    ("ATAN", "atan"),
    ("ASINH", "asinh"),
    ("TANH", "tanh"),
];
/// The one-argument functions BigQuery computes with one C library call, raising where a finite argument gives no finite result.
const PARTIAL_FUNCTIONS: &[(&str, &str)] = &[
    ("ASIN", "asin"),
    ("ACOS", "acos"),
    ("ACOSH", "acosh"),
    ("ATANH", "atanh"),
    ("SINH", "sinh"),
    ("COSH", "cosh"),
    ("EXP", "exp"),
    ("LN", "ln"),
    ("LOG10", "log10"),
];
/// The reciprocal functions: BigQuery divides 1 by the C library call named, raising where a finite argument gives no finite result.
const RECIPROCAL_FUNCTIONS: &[(&str, &str)] = &[
    ("COT", "tan"),
    ("CSC", "sin"),
    ("SEC", "cos"),
    ("COTH", "tanh"),
    ("CSCH", "sinh"),
    ("SECH", "cosh"),
];

/// A function node: `F(args)`, or `SAFE.F(args)`, which gives NULL where `F` raises.
pub(crate) fn function(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let node = understood(
        payload,
        "function",
        &[
            "name",
            "args",
            "qualified_name",
            "set_quantifier",
            "use_bracket_syntax",
            "no_parens",
        ],
    )?;
    if field(node, "no_parens") == true {
        let name = field(node, "name").as_str().unwrap_or_default();
        if site.scope.binds_name(name) {
            return Err(outside_function(
                name,
                "a bare clock name could read a column".to_owned(),
            ));
        }
        return call(name, &[], false, site);
    }
    if !matches!(field(node, "set_quantifier").as_str(), None | Some("none")) {
        return Err(refused_function(
            field(node, "name").as_str().unwrap_or_default(),
            "no rule converts DISTINCT or ALL in a call".to_owned(),
        ));
    }
    if let Some(result) = user_call(node, site) {
        return result;
    }
    let qualified = list(node, "qualified_name");
    if qualified.is_empty()
        && field(node, "name")
            .as_str()
            .is_some_and(|name| name.eq_ignore_ascii_case("ARRAY"))
        && let [subquery] = list(node, "args")
        && is_query(subquery)
    {
        return array_subquery(subquery, site);
    }
    if qualified.is_empty()
        && let Some(result) = plain_aggregate(
            field(node, "name").as_str().unwrap_or_default(),
            list(node, "args"),
            site,
        )
    {
        return result;
    }
    let (name, safe) = match qualified {
        [] => (
            field(node, "name").as_str().unwrap_or_default().to_owned(),
            false,
        ),
        [qualifier, name] if identifier(qualifier)?.eq_ignore_ascii_case(SAFE_QUALIFIER) => {
            (identifier(name)?, true)
        }
        [qualifier, name] if identifier(qualifier)?.eq_ignore_ascii_case(NET_QUALIFIER) => {
            (format!("{NET_QUALIFIER}.{}", identifier(name)?), false)
        }
        [qualifier, name] if identifier(qualifier)?.eq_ignore_ascii_case(ML_QUALIFIER) => {
            (format!("{ML_QUALIFIER}.{}", identifier(name)?), false)
        }
        [safe, qualifier, name]
            if identifier(safe)?.eq_ignore_ascii_case(SAFE_QUALIFIER)
                && identifier(qualifier)?.eq_ignore_ascii_case(NET_QUALIFIER) =>
        {
            (format!("{NET_QUALIFIER}.{}", identifier(name)?), true)
        }
        _ => {
            return Err(refused_function(
                field(node, "name").as_str().unwrap_or_default(),
                "no rule calls a qualified function".to_owned(),
            ));
        }
    };
    let own = Construct::new(ConstructFamily::Function, name.to_ascii_uppercase());
    call(&name, list(node, "args"), safe, site).map_err(|refusal| match refusal.construct {
        Some(construct) if safe && construct == own => Refusal {
            construct: Some(Construct::new(
                ConstructFamily::Function,
                format!("{SAFE_QUALIFIER}.{}", own.name),
            )),
            ..refusal
        },
        construct => Refusal {
            construct,
            ..refusal
        },
    })
}

/// `name(arguments)`; with `safe`, NULL where BigQuery raises.
pub(crate) fn call(
    name: &str,
    arguments: &[Value],
    safe: bool,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let name = name.to_ascii_uppercase();
    if !safe
        && matches!(
            name.as_str(),
            "ST_ASTEXT" | "ST_GEOGPOINT" | "ST_GEOGFROM" | "ST_GEOGFROMTEXT"
        )
    {
        return geography(&name, arguments, site);
    }
    if let Some(result) = date_call(&name, arguments, safe, site) {
        return result;
    }
    if let Some(result) = interval_call(&name, arguments, safe, site) {
        return result;
    }
    if let Some(result) = bucket_call(&name, arguments, safe, site) {
        return result;
    }
    if let Some(result) = net_call(&name, arguments, safe, site) {
        return result;
    }
    if let Some(result) = json_call(&name, arguments, safe, site) {
        return result;
    }
    if let Some(result) = format_call(&name, arguments, safe, site) {
        return result;
    }
    if let Some(result) = parse_call(&name, arguments, safe, site) {
        return result;
    }
    if let Some(result) = normalize_call(&name, arguments, safe, site) {
        return result;
    }
    if name == COLLATE_NAME {
        return collate(arguments, safe, false, site);
    }
    if name == STRUCT_NAME && !safe {
        return struct_call(arguments, site, false);
    }
    if name == TEXT_ANALYZE
        && let [_, analyzer] = arguments
        && node_kind(analyzer).map(|(kind, _)| kind) != Some("named_argument")
    {
        return Err(outside_function(
            &name,
            "analyzer must be a named argument".to_owned(),
        ));
    }
    let values: Vec<Emitted> = arguments
        .iter()
        .enumerate()
        .map(|(index, argument)| match (name.as_str(), index) {
            ("IF", 1 | 2) => branch(argument, site),
            _ => expression(positional(&name, index, argument), site),
        })
        .collect::<Result<_, _>>()?;
    let _safe_rule = safe.then(|| site.log.rule(SAFE_RULE));
    if let Some(plain) = name.strip_prefix(SAFE_PREFIX) {
        let _rule = site.log.rule(SAFE_RULE);
        return safe_function(plain, &values, site);
    }
    match name.as_str() {
        "IF" | "COALESCE" | "IFNULL" | "NULLIF" => {
            let _rule = site.log.rule(CONDITIONAL_RULE);
            if safe {
                return Err(refused_function(
                    &name,
                    format!("{name} takes no SAFE. prefix"),
                ));
            }
            match name.as_str() {
                "IF" => if_call(&values),
                "NULLIF" => nullif(&values),
                _ => coalesce(&name, &values),
            }
        }
        _ => {
            if let Some(result) = string_call(&name, &values, site) {
                return result;
            }
            if let Some(result) = range_call(&name, &values, safe, site) {
                return result;
            }
            if let Some(result) = array_call(&name, &values, site) {
                return result;
            }
            let _rule = site.log.rule(MATH_RULE);
            if let Some(result) = distance_call(&name, &values) {
                return result;
            }
            if !safe && let Some(result) = preprocess(&name, &values) {
                return Ok(result);
            }
            maths(&name, &values, safe, site.log)
        }
    }
}

/// ERROR has no value type. Only a chosen IF arm evaluates it, with the other arm's type.
fn branch(node: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let Some(("function", payload)) = node_kind(node) else {
        return expression(node, site);
    };
    if !payload
        .get("name")
        .and_then(Value::as_str)
        .is_some_and(|name| name.eq_ignore_ascii_case("ERROR"))
    {
        return expression(node, site);
    }
    let call = understood(payload, "function", &["name", "args", "set_quantifier"])?;
    if let Some(result) = user_call(call, site) {
        return result;
    }
    let [message] = list(call, "args") else {
        return Err(outside_function(
            "ERROR",
            "ERROR takes one message".to_owned(),
        ));
    };
    let value = expression(message, site)?;
    if !matches!(field(call, "set_quantifier").as_str(), None | Some("none"))
        || !matches!(value.data_type, BigqueryType::String | BigqueryType::Null)
    {
        return Err(outside_function(
            "ERROR",
            "ERROR needs one STRING message".to_owned(),
        ));
    }
    Ok(typed(
        format!(
            "error('{USER_RAISED}: ' || coalesce({}, 'Input to ERROR function must not be NULL'))",
            value.sql
        ),
        BigqueryType::Null,
    ))
}

/// `SAFE_ADD`, `SAFE_SUBTRACT`, `SAFE_MULTIPLY`, `SAFE_DIVIDE` and `SAFE_NEGATE`.
fn safe_function(name: &str, values: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let function = format!("{SAFE_PREFIX}{name}");
    inert(&function, values)?;
    let converted = match (name, values) {
        ("ADD", [left, right]) => arithmetic_of("add", left, right, true),
        ("SUBTRACT", [left, right]) => arithmetic_of("sub", left, right, true),
        ("MULTIPLY", [left, right]) => arithmetic_of("mul", left, right, true),
        ("DIVIDE", [left, right]) => division_of(left, right, true),
        ("NEGATE", [value]) => negated(value.clone(), site, true),
        ("CONVERT_BYTES_TO_STRING", [value])
            if matches!(value.data_type, BigqueryType::Bytes | BigqueryType::Null) =>
        {
            let _rule = site.log.rule(STRING_RULE);
            Ok(match is_null(value) {
                true => null_of(BigqueryType::String),
                false => utf8_replaced(value),
            })
        }
        _ => {
            return Err(refused_function(
                &function,
                format!(
                    "no rule converts {function} with {} arguments",
                    values.len()
                ),
            ));
        }
    };
    converted.map_err(|refusal| Refusal {
        construct: Some(Construct::new(ConstructFamily::Function, &function)),
        ..refusal
    })
}

/// Whether DuckDB's `TRY` around a call catches only the call's own error: each argument is a column, a variable or a constant.
fn inert(name: &str, values: &[Emitted]) -> Result<(), Refusal> {
    let plain = |value: &Emitted| {
        value.constant.is_some()
            || (value.sql.starts_with('"') && value.sql.ends_with('"') && value.sql.len() > 1)
            || value.sql.starts_with('(') && !value.sql.contains("error(")
    };
    match values.iter().all(plain) {
        true => Ok(()),
        false => Err(outside_function(
            name,
            "a NULL-on-error call needs arguments that cannot raise themselves".to_owned(),
        )),
    }
}

/// A number argument as FLOAT64; another type is refused.
fn float_argument(name: &str, value: &Emitted) -> Result<Emitted, Refusal> {
    match value.data_type {
        BigqueryType::Int64 | BigqueryType::Float64 | BigqueryType::Null => {
            Ok(coerced(value, BigqueryType::Float64))
        }
        BigqueryType::Numeric => Err(outside_function(
            name,
            format!(
                "BigQuery computes {name} of a NUMERIC in decimal, rounding to 9 digits, which DuckDB does not"
            ),
        )),
        data_type => Err(outside_function(
            name,
            format!("{name} takes a number, not {}", data_type.name()),
        )),
    }
}

/// `result` raising, or NULL with `safe`, where it is not finite though every one of `inputs` is.
fn finite_result(result: String, inputs: &[&Emitted], message: &str, safe: bool) -> Emitted {
    let mut parts = vec![Some(format!("NOT isfinite({result})"))];
    parts.extend(inputs.iter().map(|input| finite_part(input)));
    guarded(
        vec![(conditions(parts), message)],
        result,
        BigqueryType::Float64,
        safe,
    )
}

/// The mathematical functions, `BIT_COUNT` and `PARSE_NUMERIC`.
fn maths(
    name: &str,
    values: &[Emitted],
    safe: bool,
    log: &ProvenanceLog,
) -> Result<Emitted, Refusal> {
    let unknown = || refused_function(name, format!("no rule converts {name}"));
    let arity = || {
        outside_function(
            name,
            format!("no rule converts {name} with {} arguments", values.len()),
        )
    };
    if values.iter().any(is_null) && !matches!(name, "GREATEST" | "LEAST") {
        return Ok(null_of(result_type(name, values)));
    }
    if let Some((_, duckdb)) = TOTAL_FUNCTIONS
        .iter()
        .find(|(function, _)| *function == name)
    {
        let [x] = values else { return Err(arity()) };
        let x = float_argument(name, x)?;
        return Ok(typed(format!("{duckdb}({})", x.sql), BigqueryType::Float64));
    }
    if let Some((_, duckdb)) = PARTIAL_FUNCTIONS
        .iter()
        .find(|(function, _)| *function == name)
    {
        let [x] = values else { return Err(arity()) };
        let argument = float_argument(name, x)?;
        return Ok(finite_result(
            format!("{duckdb}({})", argument.sql),
            &[x],
            DOMAIN_ERROR,
            safe,
        ));
    }
    if let Some((_, duckdb)) = RECIPROCAL_FUNCTIONS
        .iter()
        .find(|(function, _)| *function == name)
    {
        let [x] = values else { return Err(arity()) };
        let argument = float_argument(name, x)?;
        let result = format!("(1 / {duckdb}({}))", argument.sql);
        return Ok(match name {
            "SEC" | "SECH" => typed(result, BigqueryType::Float64),
            _ => finite_result(result, &[x], DOMAIN_ERROR, safe),
        });
    }
    match (name, values) {
        ("ABS", [x]) => absolute(x, safe),
        ("SIGN", [x]) => Ok(sign(x)),
        ("CEIL" | "CEILING" | "FLOOR", [x]) => {
            let duckdb = match name {
                "FLOOR" => "floor",
                _ => "ceil",
            };
            whole(duckdb, x, None, safe)
        }
        ("ROUND" | "TRUNC", [x, rest @ ..]) if rest.len() <= ROUND_EXTRA_ARGUMENTS => {
            let duckdb = match (name, rest.get(1).and_then(text_constant)) {
                ("TRUNC", None) => "trunc",
                ("ROUND", None) => "round",
                ("ROUND", Some(mode)) if mode.eq_ignore_ascii_case("ROUND_HALF_AWAY_FROM_ZERO") => {
                    "round"
                }
                ("ROUND", Some(mode))
                    if mode.eq_ignore_ascii_case("ROUND_HALF_EVEN")
                        && x.data_type == BigqueryType::Numeric =>
                {
                    "round_even"
                }
                _ => {
                    return Err(outside_function(
                        name,
                        "no rule converts this rounding mode or argument".to_owned(),
                    ));
                }
            };
            whole(duckdb, x, rest.first(), safe)
        }
        ("SQRT", [x]) => {
            let argument = float_argument(name, x)?;
            Ok(guarded(
                vec![(
                    conditions(vec![part(
                        &argument,
                        |constant| number_holds(constant, |value| value < DOUBLE_ZERO),
                        format!("{} < 0", argument.sql),
                    )]),
                    SQRT_ERROR,
                )],
                format!("sqrt({})", argument.sql),
                BigqueryType::Float64,
                safe,
            ))
        }
        ("LOG", [x]) => {
            float_argument(name, x)?;
            maths("LN", values, safe, log)
        }
        ("LOG", [x, base]) => {
            let (a, b) = (float_argument(name, x)?, float_argument(name, base)?);
            let below = |value: &Emitted| {
                part(
                    value,
                    |constant| number_holds(constant, |number| number <= DOUBLE_ZERO),
                    format!("{} <= 0", value.sql),
                )
            };
            let result = format!("(ln({}) / ln({}))", a.sql, b.sql);
            let mut finite = vec![Some(format!("NOT isfinite({result})"))];
            finite.extend([finite_part(x), finite_part(base)]);
            Ok(guarded(
                vec![
                    (conditions(vec![below(&a), finite_part(x)]), DOMAIN_ERROR),
                    (conditions(vec![below(&b), finite_part(base)]), DOMAIN_ERROR),
                    (
                        conditions(vec![part(
                            &b,
                            |constant| number_holds(constant, |number| number == DOUBLE_ONE),
                            format!("{} = 1", b.sql),
                        )]),
                        DOMAIN_ERROR,
                    ),
                    (conditions(finite), DOMAIN_ERROR),
                ],
                result,
                BigqueryType::Float64,
                safe,
            ))
        }
        ("POW" | "POWER", [x, y]) => {
            let (a, b) = (float_argument(name, x)?, float_argument(name, y)?);
            Ok(finite_result(
                format!("pow({}, {})", a.sql, b.sql),
                &[x, y],
                DOMAIN_ERROR,
                safe,
            ))
        }
        ("ATAN2", [y, x]) => {
            let (a, b) = (float_argument(name, y)?, float_argument(name, x)?);
            Ok(typed(
                format!("atan2({}, {})", a.sql, b.sql),
                BigqueryType::Float64,
            ))
        }
        ("CBRT", [_]) => Err(outside_function(
            name,
            "DuckDB's cbrt is not correctly rounded where BigQuery's is (CBRT(0.125) gives 0.49999999999999994), and the C libraries' published cbrt errors exceed 1 ulp, so no ULP limit applies"
                .to_owned(),
        )),
        ("IEEE_DIVIDE", [x, y]) => {
            let (a, b) = (float_argument(name, x)?, float_argument(name, y)?);
            Ok(typed(format!("({} / {})", a.sql, b.sql), BigqueryType::Float64))
        }
        ("IS_INF" | "IS_NAN", [x]) => {
            let argument = float_argument(name, x)?;
            let duckdb = match name {
                "IS_INF" => "isinf",
                _ => "isnan",
            };
            Ok(typed(format!("{duckdb}({})", argument.sql), BigqueryType::Bool))
        }
        ("DIV" | "MOD", [x, y]) => integer_division(name, x, y, safe),
        ("GREATEST" | "LEAST", _) if !values.is_empty() => extreme(name, values),
        ("BIT_COUNT", [x]) => match x.data_type {
            BigqueryType::Int64 => Ok(typed(
                format!("CAST(bit_count({}) AS BIGINT)", x.sql),
                BigqueryType::Int64,
            )),
            BigqueryType::Bytes => Ok(bytes_bit_count(x)),
            data_type => Err(outside_function(
                name,
                format!("no rule counts the bits of {}", data_type.name()),
            )),
        },
        ("PARSE_NUMERIC", [text]) if text.data_type == BigqueryType::String => {
            match &text.constant {
                Some(Constant::Text(_)) => {
                    cast_value(text, BigqueryType::Numeric, safe, (log, "fn:PARSE_NUMERIC"))
                }
                _ => Ok(guarded(
                    vec![(
                        conditions(vec![Some(format!(
                            "NOT regexp_full_match({}, '{NUMERIC_PATTERN}')",
                            text.sql
                        ))]),
                        NUMBER_TEXT_ERROR,
                    )],
                    format!("CAST({} AS DECIMAL(38, 9))", text.sql),
                    BigqueryType::Numeric,
                    safe,
                )),
            }
        }
        (
            "ABS" | "SIGN" | "CEIL" | "CEILING" | "FLOOR" | "ROUND" | "TRUNC" | "SQRT" | "LOG"
            | "POW" | "POWER" | "ATAN2" | "CBRT" | "IEEE_DIVIDE" | "IS_INF" | "IS_NAN" | "DIV"
            | "MOD" | "BIT_COUNT" | "PARSE_NUMERIC",
            _,
        ) => Err(arity()),
        _ => Err(unknown()),
    }
}

/// The type a function returns when an argument is a NULL.
fn result_type(name: &str, values: &[Emitted]) -> BigqueryType {
    let first = values
        .iter()
        .map(|value| value.data_type)
        .find(|data_type| *data_type != BigqueryType::Null)
        .unwrap_or(BigqueryType::Int64);
    match name {
        "IS_INF" | "IS_NAN" => BigqueryType::Bool,
        "ABS" | "SIGN" | "DIV" | "MOD" => match first {
            BigqueryType::Null => BigqueryType::Int64,
            data_type => data_type,
        },
        "BIT_COUNT" => BigqueryType::Int64,
        "PARSE_NUMERIC" => BigqueryType::Numeric,
        "CEIL" | "CEILING" | "FLOOR" | "ROUND" | "TRUNC" if first == BigqueryType::Numeric => {
            BigqueryType::Numeric
        }
        _ => BigqueryType::Float64,
    }
}

/// The text of a known STRING.
fn text_constant(value: &Emitted) -> Option<&str> {
    match &value.constant {
        Some(Constant::Text(text)) => Some(text),
        _ => None,
    }
}

/// `ABS(x)`: the smallest INT64 raises, as it does in DuckDB.
fn absolute(x: &Emitted, safe: bool) -> Result<Emitted, Refusal> {
    match x.data_type {
        BigqueryType::Int64 | BigqueryType::Numeric | BigqueryType::Float64 => {
            if safe && x.data_type == BigqueryType::Int64 {
                inert("ABS", std::slice::from_ref(x))?;
            }
            let sql = format!("abs({})", rendered(x));
            Ok(typed(
                match safe && x.data_type == BigqueryType::Int64 {
                    true => format!("TRY({sql})"),
                    false => sql,
                },
                x.data_type,
            ))
        }
        data_type => Err(outside_function(
            "ABS",
            format!("ABS takes a number, not {}", data_type.name()),
        )),
    }
}

/// `SIGN(x)` in `x`'s own type; NaN stays NaN.
fn sign(x: &Emitted) -> Emitted {
    match x.data_type {
        BigqueryType::Float64 if may_be_nan(x) => typed(
            format!(
                "(CASE WHEN isnan({x}) THEN {x} ELSE CAST(sign({x}) AS DOUBLE) END)",
                x = x.sql
            ),
            BigqueryType::Float64,
        ),
        data_type => typed(
            format!("CAST(sign({}) AS {})", x.sql, data_type.duckdb_name()),
            data_type,
        ),
    }
}

/// `CEIL`, `FLOOR`, `ROUND` and `TRUNC`: of an INT64 or a FLOAT64 a FLOAT64, of a NUMERIC a NUMERIC, rounding to `digits` when given.
fn whole(
    duckdb: &str,
    x: &Emitted,
    digits: Option<&Emitted>,
    safe: bool,
) -> Result<Emitted, Refusal> {
    let name = duckdb.to_ascii_uppercase();
    let digits_sql = match digits {
        None => None,
        Some(digits) if digits.data_type == BigqueryType::Int64 => {
            Some(match int_constant(digits) {
                Some(count) => count.to_string(),
                None => format!("CAST({} AS INTEGER)", digits.sql),
            })
        }
        Some(_) => {
            return Err(outside_function(
                &name,
                "the digits to round to are an INT64".to_owned(),
            ));
        }
    };
    let call = |value: &str| match &digits_sql {
        Some(digits) => format!("{duckdb}({value}, {digits})"),
        None => format!("{duckdb}({value})"),
    };
    match x.data_type {
        BigqueryType::Numeric => {
            if digits.is_some_and(|digits| int_constant(digits).is_none()) {
                return Err(outside_function(
                    &name,
                    "DuckDB rounds a DECIMAL only to a constant number of digits".to_owned(),
                ));
            }
            Ok(guarded(
                Vec::new(),
                format!("CAST({} AS DECIMAL(38, 9))", call(&x.sql)),
                BigqueryType::Numeric,
                safe,
            ))
        }
        BigqueryType::Int64 | BigqueryType::Float64 => {
            let argument = coerced(x, BigqueryType::Float64);
            let result = match (duckdb, &digits_sql) {
                (_, None) if x.data_type == BigqueryType::Int64 => argument.sql,
                _ => call(&argument.sql),
            };
            let shrinking =
                digits.is_none_or(|digits| int_constant(digits).is_some_and(|count| count >= 0));
            Ok(match shrinking {
                true => typed(result, BigqueryType::Float64),
                false => finite_result(result, &[x], DOMAIN_ERROR, safe),
            })
        }
        data_type => Err(outside_function(
            &name,
            format!("{name} takes a number, not {}", data_type.name()),
        )),
    }
}

/// `DIV(x, y)` and `MOD(x, y)` of INT64s, truncating toward zero; `MOD(x, -1)` is 0, which DuckDB raises on for the smallest INT64.
fn integer_division(name: &str, x: &Emitted, y: &Emitted, safe: bool) -> Result<Emitted, Refusal> {
    let data_type = match common_type(&[x.clone(), y.clone()]) {
        Some(BigqueryType::Int64) => BigqueryType::Int64,
        Some(BigqueryType::Numeric) if name == MOD_NAME => BigqueryType::Numeric,
        _ => {
            return Err(outside_function(
                name,
                format!(
                    "no rule converts {name} of {} and {}",
                    x.data_type.name(),
                    y.data_type.name()
                ),
            ));
        }
    };
    if safe {
        inert(name, &[x.clone(), y.clone()])?;
    }
    let (a, b) = (coerced(x, data_type), coerced(y, data_type));
    let sql = match (name, data_type) {
        ("DIV", _) => format!("({} // {})", a.sql, b.sql),
        ("MOD", BigqueryType::Int64) if int_constant(&b).is_none_or(|divisor| divisor == -1) => {
            format!(
                "(CASE WHEN {divisor} = -1 THEN {dividend} * 0 ELSE {dividend} % {divisor} END)",
                dividend = a.sql,
                divisor = b.sql
            )
        }
        _ => format!("({} % {})", a.sql, b.sql),
    };
    Ok(typed(
        match safe {
            true => format!("TRY({sql})"),
            false => sql,
        },
        data_type,
    ))
}

/// `GREATEST` and `LEAST`: NULL when any argument is NULL, NaN when any is NaN, as in BigQuery.
fn extreme(name: &str, values: &[Emitted]) -> Result<Emitted, Refusal> {
    let data_type = match common_type(values) {
        Some(BigqueryType::Null) => return Ok(null_of(BigqueryType::Int64)),
        Some(data_type)
            if matches!(
                data_type,
                BigqueryType::Int64
                    | BigqueryType::Float64
                    | BigqueryType::Numeric
                    | BigqueryType::String
                    | BigqueryType::Bool
            ) =>
        {
            data_type
        }
        _ => {
            return Err(outside_function(
                name,
                format!("no rule converts {name} of these types"),
            ));
        }
    };
    if values.iter().any(is_null) {
        return Ok(null_of(data_type));
    }
    let arguments: Vec<Emitted> = values
        .iter()
        .map(|value| coerced(value, data_type))
        .collect();
    let duckdb = name.to_ascii_lowercase();
    let items: Vec<String> = arguments.iter().map(rendered).collect();
    let result = format!("{duckdb}({})", items.join(", "));
    let mut whens: Vec<String> = Vec::new();
    let nullable: Vec<String> = arguments
        .iter()
        .filter(|argument| argument.constant.is_none())
        .map(|argument| format!("{} IS NULL", argument.sql))
        .collect();
    if !nullable.is_empty() && arguments.len() > 1 {
        whens.push(format!("WHEN {} THEN NULL", nullable.join(" OR ")));
    }
    let nans: Vec<String> = arguments
        .iter()
        .filter(|argument| may_be_nan(argument))
        .map(|argument| format!("isnan({})", argument.sql))
        .collect();
    if name == LEAST_NAME && !nans.is_empty() {
        whens.push(format!(
            "WHEN {} THEN CAST('NaN' AS DOUBLE)",
            nans.join(" OR ")
        ));
    }
    Ok(typed(
        match whens.is_empty() {
            true => result,
            false => format!("(CASE {} ELSE {result} END)", whens.join(" ")),
        },
        data_type,
    ))
}

/// The value of a named argument `name` takes at `index`, or `argument` itself.
fn positional<'a>(name: &str, index: usize, argument: &'a Value) -> &'a Value {
    let Some(("named_argument", named)) = node_kind(argument) else {
        return argument;
    };
    let parameter = named
        .get("name")
        .and_then(|name| name.get("name"))
        .and_then(Value::as_str)
        .unwrap_or_default();
    match NAMED_ARGUMENTS.contains(&(name, parameter, index)) {
        true => named.get("value").unwrap_or(argument),
        false => argument,
    }
}
