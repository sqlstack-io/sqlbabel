//! Function calls: DuckDB's numeric and utility functions written as BigQuery computes them alike.

use serde_json::Value;
use sqlbabel_blocks::steps::constants::STEP_CALL;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::expressions::aggregates::{
    aggregate, is_aggregate, statistic,
};
use crate::duckdb::conversion::_helpers::expressions::casts::{attempted, converted};
use crate::duckdb::conversion::_helpers::expressions::conditionals::zero_signs_both;
use crate::duckdb::conversion::_helpers::expressions::date_functions::parsed;
use crate::duckdb::conversion::_helpers::expressions::datetimes::temporal_function;
use crate::duckdb::conversion::_helpers::expressions::dispatch::{constant, expression};
use crate::duckdb::conversion::_helpers::expressions::javascript::javascript_function;
use crate::duckdb::conversion::_helpers::expressions::json::json_function;
use crate::duckdb::conversion::_helpers::expressions::json_builders::json_builder;
use crate::duckdb::conversion::_helpers::expressions::lambdas::lambda_call;
use crate::duckdb::conversion::_helpers::expressions::list_functions::{
    distinct_within, equatable, list_function, sequence_length,
};
use crate::duckdb::conversion::_helpers::expressions::lists::equi_width_bins;
use crate::duckdb::conversion::_helpers::expressions::operators::{
    Arithmetic, apply, bitwise_pair, compare, computed, integer_type,
};
use crate::duckdb::conversion::_helpers::expressions::step_calls::step_call;
use crate::duckdb::conversion::_helpers::expressions::structs::{
    NAMED_ARGUMENT_FUNCTIONS, named_call, struct_function,
};
use crate::duckdb::conversion::_helpers::expressions::text::text_function;
use crate::duckdb::conversion::_helpers::support::guards::{
    doubled, float_raise, float_raise_unless_known, known_double, ranged,
};
use crate::duckdb::conversion::_helpers::support::scope::Site;
use crate::duckdb::conversion::_helpers::support::text::string_literal;
use crate::duckdb::conversion::_helpers::support::tree::{
    field, identifier, list, node_kind, outside_function, refused_function, understood,
};
use crate::duckdb::conversion::constants::{
    CONDITIONAL_RULE, FUNCTION_KIND, INT64_RAISE_DIVERGENCE, INTEGER_OVERFLOW_ERROR, MATH_RULE,
    NAN_SIGN_DIVERGENCE, NAN_SIGN_ERROR, POSITION_ARGUMENTS, POSITION_FUNCTION, POSITION_IN,
    TRY_FUNCTION, ZERO_SIGN_BRANCHES_REFUSAL,
};
use crate::duckdb::conversion::models::{Constant, DuckdbType, Emitted};

/// Functions over a DOUBLE that BigQuery computes with the same C library call and raises for outside their domain.
const DOUBLE_FUNCTIONS: &[(&str, &str)] = &[
    ("sqrt", "SQRT"),
    ("exp", "EXP"),
    ("ln", "LN"),
    ("log", "LOG10"),
    ("log10", "LOG10"),
    ("sin", "SIN"),
    ("cos", "COS"),
    ("tan", "TAN"),
    ("asin", "ASIN"),
    ("acos", "ACOS"),
    ("atan", "ATAN"),
    ("sinh", "SINH"),
    ("cosh", "COSH"),
    ("tanh", "TANH"),
    ("asinh", "ASINH"),
    ("acosh", "ACOSH"),
    ("atanh", "ATANH"),
];
/// The most decimal places `round_even` of a DOUBLE converts: 10^22 is the largest power of ten a double holds exactly.
const MAX_EXACT_POWER: i128 = 22;
/// The largest `x` whose factorial fits in INT64: 20! = 2432902008176640000.
const FACTORIAL_LIMIT: i128 = 20;
/// The largest `x` whose factorial DuckDB returns, 33!, the last below HUGEINT's limit.
pub(crate) const DUCKDB_FACTORIAL_LIMIT: i128 = 33;
/// The doubles DuckDB's `degrees` and `radians` multiply by: 180 / pi and pi / 180.
const DEGREES_PER_RADIAN: f64 = 180.0 / std::f64::consts::PI;
const RADIANS_PER_DEGREE: f64 = std::f64::consts::PI / 180.0;

/// A function call.
pub(crate) fn call(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    if payload
        .get("name")
        .and_then(Value::as_str)
        .is_some_and(is_aggregate)
    {
        return aggregate(FUNCTION_KIND, payload, site);
    }
    let node = understood(
        payload,
        FUNCTION_KIND,
        &["name", "args", "set_quantifier", "qualified_name"],
    )?;
    if !matches!(field(node, "set_quantifier").as_str(), None | Some("none")) {
        return Err(refused_function(
            "function",
            "no rule converts DISTINCT or ALL in a call".to_owned(),
        ));
    }
    let mut name = field(node, "name")
        .as_str()
        .unwrap_or_default()
        .to_ascii_lowercase();
    let mut args: Vec<Emitted> = Vec::new();
    if let [receiver, method] = list(node, "qualified_name") {
        let receiver = identifier(receiver)?;
        if site.scope.read(&receiver).is_err() {
            return Err(refused_function(
                &name,
                "no rule converts a qualified function name".to_owned(),
            ));
        }
        args.push(
            site.scope
                .read(&receiver)
                .map_err(|reason| refused_function(&name, reason))?,
        );
        name = identifier(method)?.to_ascii_lowercase();
    } else if !list(node, "qualified_name").is_empty() {
        return Err(refused_function(
            &name,
            "no rule converts a qualified function name".to_owned(),
        ));
    }
    if args.is_empty() && name == STEP_CALL && site.options.steps {
        return step_call(list(node, "args"), None, site);
    }
    if matches!(
        name.as_str(),
        "json_serialize_sql" | "json_deserialize_sql" | "json_serialize_plan"
    ) {
        return Err(refused_function(
            &name,
            "BigQuery cannot read or write DuckDB's serialized SQL syntax trees or logical plans"
                .to_owned(),
        ));
    }
    if args.is_empty()
        && let Some(converted) = lambda_call(&name, list(node, "args"), site)
            .or_else(|| sequence_length(&name, list(node, "args"), site))
            .or_else(|| distinct_within(&name, list(node, "args"), site))
    {
        return converted;
    }
    if args.is_empty() && NAMED_ARGUMENT_FUNCTIONS.contains(&name.as_str()) {
        return named_call(&name, list(node, "args"), site);
    }
    if args.is_empty() && name == TRY_FUNCTION {
        return attempted(list(node, "args"), site);
    }
    if let ("strptime" | "try_strptime", [text, formats]) = (name.as_str(), list(node, "args"))
        && let Some(("array", array)) = node_kind(formats)
    {
        let formats = list(understood(array, "array", &["expressions"])?, "expressions")
            .iter()
            .map(|format| match expression(format, site)?.constant {
                Some(Constant::Text(format)) => Ok(format),
                _ => Err(refused_function(
                    &name,
                    "no rule reads a format known only when the query runs".to_owned(),
                )),
            })
            .collect::<Result<Vec<String>, Refusal>>()?;
        let text = expression(text, site)?;
        site.log
            .call(&name, vec![text.data_type.family(), "VARCHAR[]".to_owned()]);
        return parsed(&name, &text, &formats, site);
    }
    for argument in list(node, "args") {
        args.push(expression(argument, site)?);
    }
    site.log.call(
        &name,
        args.iter()
            .map(|argument| argument.data_type.family())
            .collect(),
    );
    if name == POSITION_FUNCTION {
        if field(node, "written_as").as_str() != Some(POSITION_IN)
            || args.len() != POSITION_ARGUMENTS
        {
            return Err(refused_function(
                &name,
                "no rule converts position other than position(needle IN text)".to_owned(),
            ));
        }
        args.swap(0, 1);
        return function("strpos", args, site);
    }
    function(&name, args, site)
}

/// The function `name` applied to converted arguments.
fn function(name: &str, args: Vec<Emitted>, site: Site<'_>) -> Result<Emitted, Refusal> {
    if let Some(converted) =
        list_function(name, &args, site).or_else(|| struct_function(name, &args, site))
    {
        return converted;
    }
    if let Some(refusal) = statistic(name) {
        return Err(refusal);
    }
    if let Some(converted) = text_function(name, &args, site)
        .or_else(|| json_function(name, &args, site))
        .or_else(|| json_builder(name, &args, site))
        .or_else(|| temporal_function(name, &args, site))
        .or_else(|| javascript_function(name, &args, site))
    {
        return converted;
    }
    if let Some((_, bigquery)) = DOUBLE_FUNCTIONS.iter().find(|(duckdb, _)| *duckdb == name) {
        let [x] = one(name, &args)?;
        let _rule = site.log.rule(MATH_RULE);
        let x = doubled(name, x)?;
        let known = known_double(&x).map(|value| libm_value(name, value));
        float_raise_unless_known(site, name, known);
        return Ok(computed(
            format!("{bigquery}({})", x.sql),
            DuckdbType::Double,
            true,
        ));
    }
    match name {
        "add" => arithmetic_call(name, args, Arithmetic::Add, site),
        "subtract" => arithmetic_call(name, args, Arithmetic::Subtract, site),
        "multiply" => arithmetic_call(name, args, Arithmetic::Multiply, site),
        "divide" => arithmetic_call(name, args, Arithmetic::IntegerDivide, site),
        "pow" | "power" => arithmetic_call(name, args, Arithmetic::Power, site),
        "abs" | "@" => absolute(name, &args, site),
        "sign" => sign(name, &args, site),
        "ceil" | "ceiling" | "floor" | "trunc" => rounding(name, &args, site),
        "round" => round(name, &args, site),
        "cbrt" => Err(refused_function(
            name,
            "BigQuery's CBRT may differ from DuckDB's cbrt in the last place: C libraries' cube roots are off by up to 3.67 units".to_owned(),
        )),
        "round_even" | "roundbankers" => round_even(name, &args, site),
        "fmod" => fmod(name, &args, site),
        "even" => even(name, &args, site),
        "signbit" => {
            let [x] = one(name, &args)?;
            let _rule = site.log.rule(MATH_RULE);
            if let Some(Constant::Double(value)) = x.constant {
                return Ok(constant(Constant::Bool(value.is_sign_negative()), DuckdbType::Boolean));
            }
            let x = doubled(name, x)?;
            site.log.divergence(NAN_SIGN_DIVERGENCE, name);
            Ok(computed(
                format!(
                    "WITH(x AS {}, IF(IS_NAN(x), ERROR({}), x < 0 OR x = 0 AND IEEE_DIVIDE(1, x) < 0))",
                    x.sql,
                    string_literal(NAN_SIGN_ERROR)
                ),
                DuckdbType::Boolean,
                true,
            ))
        }
        "factorial" | "!" => factorial(name, &args, site),
        "gen_random_uuid" | "uuid" | "uuidv4" => {
            none(name, &args)?;
            Ok(computed("GENERATE_UUID()".to_owned(), DuckdbType::Uuid, true))
        }
        "uuid_extract_version" | "uuid_extract_timestamp" => {
            let [x] = one(name, &args)?;
            let x = converted(x.clone(), DuckdbType::Uuid, false, site)?;
            if let Some(Constant::Null) = x.constant {
                let result = match name {
                    "uuid_extract_version" => DuckdbType::Unsigned { bits: 32 },
                    _ => DuckdbType::TimestampTz,
                };
                return Ok(constant(Constant::Null, result));
            }
            let version = |uuid: &str| format!("CAST(CONCAT('0x', SUBSTR({uuid}, 15, 1)) AS INT64)");
            match name {
                "uuid_extract_version" => Ok(computed(
                    format!("UNICODE(LOWER(SUBSTR({}, 15, 1))) - {}", x.sql, u32::from(b'0')),
                    DuckdbType::Unsigned { bits: 32 },
                    true,
                )),
                _ => Ok(computed(
                    format!(
                        "WITH(u AS {}, v AS {}, CASE WHEN v = 7 THEN TIMESTAMP_MILLIS(CAST(CONCAT('0x', REPLACE(LEFT(u, 13), '-', '')) AS INT64)) WHEN v IS NOT NULL THEN ERROR(CONCAT('Invalid Input Error: Given UUID is with version ', v, ', not version 7.')) END)",
                        x.sql,
                        version("u")
                    ),
                    DuckdbType::TimestampTz,
                    true,
                )),
            }
        }
        "atan2" => {
            let [y, x] = two(name, &args)?;
            let _rule = site.log.rule(MATH_RULE);
            let (y, x) = (doubled(name, y)?, doubled(name, x)?);
            Ok(computed(
                format!("ATAN2({}, {})", y.sql, x.sql),
                DuckdbType::Double,
                true,
            ))
        }
        "cot" => {
            let [x] = one(name, &args)?;
            let _rule = site.log.rule(MATH_RULE);
            let x = doubled(name, x)?;
            Ok(computed(
                format!("IEEE_DIVIDE(1, TAN({}))", x.sql),
                DuckdbType::Double,
                true,
            ))
        }
        "degrees" | "radians" => {
            let [x] = one(name, &args)?;
            let _rule = site.log.rule(MATH_RULE);
            let x = doubled(name, x)?;
            let factor = match name {
                "degrees" => DEGREES_PER_RADIAN,
                _ => RADIANS_PER_DEGREE,
            };
            float_raise_unless_known(site, name, known_double(&x).map(|value| value * factor));
            Ok(computed(
                format!("{} * {factor:?}", x.operand()),
                DuckdbType::Double,
                false,
            ))
        }
        "pi" => {
            none(name, &args)?;
            Ok(constant(
                Constant::Double(std::f64::consts::PI),
                DuckdbType::Double,
            ))
        }
        "random" => {
            none(name, &args)?;
            Ok(computed("RAND()".to_owned(), DuckdbType::Double, true))
        }
        "isnan" | "isinf" | "isfinite" => {
            let [x] = one(name, &args)?;
            let _rule = site.log.rule(MATH_RULE);
            let x = doubled(name, x)?;
            let (sql, atomic) = match name {
                "isnan" => (format!("IS_NAN({})", x.sql), true),
                "isinf" => (format!("IS_INF({})", x.sql), true),
                _ => (format!("NOT IS_INF({0}) AND NOT IS_NAN({0})", x.sql), false),
            };
            Ok(computed(sql, DuckdbType::Boolean, atomic))
        }
        "fdiv" => {
            let [x, y] = two(name, &args)?;
            let _rule = site.log.rule(MATH_RULE);
            let (x, y) = (doubled(name, x)?, doubled(name, y)?);
            Ok(computed(
                format!("FLOOR(IEEE_DIVIDE({}, {}))", x.sql, y.sql),
                DuckdbType::Double,
                true,
            ))
        }
        "xor" => {
            let [x, y] = two(name, &args)?;
            bitwise_pair(name, "^", (x, y), site)
        }
        "bit_count" => bit_count(name, &args, site),
        "equi_width_bins" => equi_width_bins(name, &args, site),
        "lttb" => Err(refused_function(
            name,
            "lttb keeps one point per bucket, the one making the largest triangle with the point kept before it, so each pick depends on the last, which BigQuery computes only in a recursive query no rule writes".to_owned(),
        )),
        "coalesce" | "ifnull" => coalesce(name, &args, site),
        "nullif" => nullif(name, &args, site),
        "if" => conditional(name, &args, site),
        "greatest" | "least" => extreme(name, &args, site),
        "constant_or_null" => {
            let [value, test] = two(name, &args)?;
            let _rule = site.log.rule(CONDITIONAL_RULE);
            match &test.constant {
                Some(Constant::Null) => Ok(constant(Constant::Null, value.data_type)),
                Some(_) => Ok(value.clone()),
                None => Ok(computed(
                    format!("IF({} IS NULL, NULL, {})", test.operand(), value.sql),
                    value.data_type,
                    true,
                )),
            }
        }
        "cast_to_type" => {
            let [value, typed] = two(name, &args)?;
            converted(value.clone(), typed.data_type, false, site)
        }
        "error" => {
            let [message] = one(name, &args)?;
            match message.data_type {
                DuckdbType::Varchar => Ok(computed(
                    format!("ERROR({})", message.sql),
                    DuckdbType::Null,
                    true,
                )),
                other => Err(outside_function(
                    name,
                    format!("error reads a VARCHAR, not a {}", other.name()),
                )),
            }
        }
        name => Err(refused_function(name, format!("no rule converts {name}"))),
    }
}

/// `name` of a known argument, computed here only to tell whether the result is finite.
fn libm_value(name: &str, x: f64) -> f64 {
    match name {
        "sqrt" => x.sqrt(),
        "exp" => x.exp(),
        "ln" => x.ln(),
        "log" | "log10" => x.log10(),
        "sin" => x.sin(),
        "cos" => x.cos(),
        "tan" => x.tan(),
        "asin" => x.asin(),
        "acos" => x.acos(),
        "atan" => x.atan(),
        "sinh" => x.sinh(),
        "cosh" => x.cosh(),
        "tanh" => x.tanh(),
        "asinh" => x.asinh(),
        "acosh" => x.acosh(),
        "atanh" => x.atanh(),
        _ => f64::NAN,
    }
}

fn arithmetic_call(
    name: &str,
    args: Vec<Emitted>,
    operator: Arithmetic,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let [left, right] = two(name, &args)?;
    apply(name, operator, (left.clone(), right.clone()), site)
}

/// `abs(x)`: within its type, so the smallest value of a narrow signed type raises as in DuckDB.
fn absolute(name: &str, args: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let [x] = one(name, args)?;
    let _rule = site.log.rule(MATH_RULE);
    match (&x.constant, x.data_type) {
        (Some(Constant::Null), _) => Ok(x.clone()),
        (Some(Constant::Int(value)), data_type)
            if crate::duckdb::conversion::_helpers::expressions::literals::fits(
                value.abs(),
                data_type,
            ) =>
        {
            crate::duckdb::conversion::_helpers::expressions::literals::integer_value(
                value.abs(),
                data_type,
                site.limits,
            )
        }
        (Some(Constant::Decimal(value)), data_type @ DuckdbType::Decimal { .. }) => {
            crate::duckdb::conversion::_helpers::expressions::literals::decimal(
                value.abs(),
                data_type,
                site.limits,
            )
        }
        (Some(Constant::Double(value)), _) => {
            Ok(constant(Constant::Double(value.abs()), DuckdbType::Double))
        }
        (_, DuckdbType::Unsigned { .. }) => Ok(x.clone()),
        (_, data_type) if data_type.is_integer() => Ok(ranged(
            format!("ABS({})", x.sql),
            data_type,
            &format!("{} abs", data_type.physical_name()),
            site,
        )),
        (_, data_type) if data_type.is_numeric() => {
            Ok(computed(format!("ABS({})", x.sql), data_type, true))
        }
        (_, data_type) => Err(outside_function(
            name,
            format!("no rule takes abs of a {}", data_type.name()),
        )),
    }
}

/// `sign(x)`: a TINYINT, 0 for NaN as DuckDB gives it.
fn sign(name: &str, args: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let [x] = one(name, args)?;
    let _rule = site.log.rule(MATH_RULE);
    let tiny = DuckdbType::Signed { bits: 8 };
    let sql = match x.data_type {
        DuckdbType::Double => format!("IF(IS_NAN({0}), 0, CAST(SIGN({0}) AS INT64))", x.sql),
        data_type if data_type.is_integer() => format!("SIGN({})", x.sql),
        data_type if data_type.is_numeric() => format!("CAST(SIGN({}) AS INT64)", x.sql),
        DuckdbType::Null => return Ok(constant(Constant::Null, tiny)),
        data_type => {
            return Err(outside_function(
                name,
                format!("no rule takes the sign of a {}", data_type.name()),
            ));
        }
    };
    Ok(computed(sql, tiny, true))
}

/// `ceil`, `floor` and `trunc`: a DOUBLE of an integer for `ceil` and `floor`, the integer itself for `trunc`, DECIMAL(p, 0) of a DECIMAL.
fn rounding(name: &str, args: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let [x] = one(name, args)?;
    let _rule = site.log.rule(MATH_RULE);
    let (bigquery, keeps_integers) = match name {
        "ceil" | "ceiling" => ("CEIL", false),
        "floor" => ("FLOOR", false),
        _ => ("TRUNC", true),
    };
    match x.data_type {
        data_type if data_type.is_integer() && keeps_integers => Ok(x.clone()),
        data_type if data_type.is_integer() => {
            let x = doubled(name, x)?;
            Ok(computed(
                format!("{bigquery}({})", x.sql),
                DuckdbType::Double,
                true,
            ))
        }
        DuckdbType::Decimal { precision, .. } => Ok(computed(
            format!("{bigquery}({})", x.sql),
            DuckdbType::Decimal {
                precision,
                scale: 0,
            },
            true,
        )),
        DuckdbType::Double => Ok(computed(
            format!("{bigquery}({})", x.sql),
            DuckdbType::Double,
            true,
        )),
        data_type => Err(outside_function(
            name,
            format!("no rule takes {name} of a {}", data_type.name()),
        )),
    }
}

/// `round(x [, digits])`: a DOUBLE rounded as DuckDB computes it, scaling by a power of ten and back.
fn round(name: &str, args: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let _rule = site.log.rule(MATH_RULE);
    let (x, digits) = match args {
        [x] => (x, 0),
        [x, digits] => match digits.constant {
            Some(Constant::Int(value)) if (-30..=30).contains(&value) => (x, value as i32),
            _ => {
                return Err(refused_function(
                    name,
                    "round's digits must be a known integer".to_owned(),
                ));
            }
        },
        _ => return Err(arity(name, args.len())),
    };
    match x.data_type {
        DuckdbType::Double => {
            float_raise(site, name);
            let factor = 10f64.powi(digits.abs());
            Ok(match digits {
                0 => computed(format!("ROUND({})", x.sql), DuckdbType::Double, true),
                positive if positive > 0 => computed(
                    format!("ROUND({} * {factor:?}) / {factor:?}", x.operand()),
                    DuckdbType::Double,
                    false,
                ),
                _ => {
                    return Err(outside_function(
                        name,
                        "DuckDB rounds a negative DOUBLE that reaches zero at tens or beyond to -0.0, and BigQuery to 0.0 for some, such as ROUND(-0.4, -1)"
                            .to_owned(),
                    ));
                }
            })
        }
        DuckdbType::Decimal { precision, scale } if digits >= 0 => {
            let kept = u8::try_from(digits).unwrap_or(u8::MAX).min(scale);
            Ok(computed(
                format!("ROUND({}, {kept})", x.sql),
                DuckdbType::Decimal {
                    precision,
                    scale: kept,
                },
                true,
            ))
        }
        data_type if data_type.is_integer() && digits >= 0 => Ok(x.clone()),
        data_type => Err(outside_function(
            name,
            format!("no rule rounds a {} to {digits} digits", data_type.name()),
        )),
    }
}

/// `round_even(x, digits)` of a DECIMAL: BigQuery's ROUND with ROUND_HALF_EVEN.
fn round_even(name: &str, args: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let [x, digits] = two(name, args)?;
    let _rule = site.log.rule(MATH_RULE);
    match (x.data_type, &digits.constant) {
        (DuckdbType::Double, Some(Constant::Int(places)))
            if (0..=MAX_EXACT_POWER).contains(places) =>
        {
            let power = 10f64.powi(i32::try_from(*places).unwrap_or_default());
            match x.constant {
                Some(Constant::Double(value)) => {
                    let rounded = (value * power).round_ties_even() / power;
                    let kept = match rounded.is_finite() {
                        true => rounded,
                        false => value,
                    };
                    Ok(constant(Constant::Double(kept), DuckdbType::Double))
                }
                _ => Ok(double_round_even(&x.sql, *places)),
            }
        }
        (DuckdbType::Decimal { precision, scale }, Some(Constant::Int(value)))
            if (0..=i128::from(scale)).contains(value) =>
        {
            Ok(computed(
                format!("ROUND({}, {value}, 'ROUND_HALF_EVEN')", x.sql),
                DuckdbType::Decimal {
                    precision,
                    scale: u8::try_from(*value).unwrap_or(scale),
                },
                true,
            ))
        }
        (data_type, _) => Err(outside_function(
            name,
            format!(
                "no rule rounds a {} half to even but a DECIMAL to known digits",
                data_type.name()
            ),
        )),
    }
}

/// DuckDB's `round_even(x, places)` of a DOUBLE: `x * 10^places` rounded half to even and divided back, or `x` itself where the product overflows. BigQuery raises on that overflow, so the SQL scales only magnitudes whose product stays finite, worked out here, and returns `x` above them.
fn double_round_even(x: &str, places: i128) -> Emitted {
    let power = 10f64.powi(i32::try_from(places).unwrap_or_default());
    let mut low = 0f64.to_bits();
    let mut high = f64::MAX.to_bits();
    while low < high {
        let middle = low + (high - low).div_ceil(2);
        match (f64::from_bits(middle) * power).is_finite() {
            true => low = middle,
            false => high = middle - 1,
        }
    }
    let limit = f64::from_bits(low);
    let scaled = match places {
        0 => "x".to_owned(),
        _ => format!("IF(ABS(x) > {limit:?}, 0, x) * {power:?}"),
    };
    let divided = match places {
        0 => String::new(),
        _ => format!(" / {power:?}"),
    };
    let sql = format!(
        "WITH(x AS {x}, y AS {scaled}, r AS IF(ABS(y - TRUNC(y)) = 0.5, 2 * ROUND(y / 2), ROUND(y)){divided}, \
         IF(ABS(x) > {limit:?} OR IS_NAN(r), x, r))"
    );
    computed(sql, DuckdbType::Double, true)
}

/// `factorial(x)` and `x!`: DuckDB's HUGEINT product, raising for a negative `x`; BigQuery holds it only up to 20!, so the SQL raises past that, relying on int64_raise.
fn factorial(name: &str, args: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let [x] = one(name, args)?;
    let _rule = site.log.rule(MATH_RULE);
    if !x.data_type.is_integer() && x.data_type != DuckdbType::Null {
        return Err(outside_function(
            name,
            format!("no rule converts {name} of a {}", x.data_type.name()),
        ));
    }
    if let Some(Constant::Int(value)) = x.constant {
        if !(0..=DUCKDB_FACTORIAL_LIMIT).contains(&value) {
            return Err(refused_function(
                name,
                format!("DuckDB raises for the factorial of {value}"),
            ));
        }
        return crate::duckdb::conversion::_helpers::expressions::literals::integer_value(
            (1..=value).product(),
            DuckdbType::Hugeint,
            site.limits,
        );
    }
    site.log.divergence(INT64_RAISE_DIVERGENCE, name);
    let products: Vec<String> = (1..=FACTORIAL_LIMIT)
        .scan(1i128, |product, k| {
            *product *= k;
            Some(product.to_string())
        })
        .collect();
    Ok(computed(
        format!(
            "WITH(x AS {}, CASE WHEN x < 0 THEN ERROR({}) WHEN x > {FACTORIAL_LIMIT} THEN ERROR({}) ELSE [1, {}][OFFSET(x)] END)",
            x.sql,
            string_literal("Out of Range Error: factorial of a negative number is undefined"),
            string_literal(&format!("{INTEGER_OVERFLOW_ERROR} in factorial")),
            products.join(", ")
        ),
        DuckdbType::Hugeint,
        true,
    ))
}

/// `fmod(x, y)`: DuckDB's is `x - y * floor(x / y)` in DOUBLE steps, unlike C's fmod, so `fmod(-7, 2)` is 1.
fn fmod(name: &str, args: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let [x, y] = two(name, args)?;
    let _rule = site.log.rule(MATH_RULE);
    let (x, y) = (doubled(name, x)?, doubled(name, y)?);
    if let (Some(x), Some(y)) = (known_double(&x), known_double(&y)) {
        return Ok(constant(
            Constant::Double(x - y * (x / y).floor()),
            DuckdbType::Double,
        ));
    }
    Ok(computed(
        format!(
            "WITH(x AS {}, y AS {}, x - y * FLOOR(IEEE_DIVIDE(x, y)))",
            x.sql, y.sql
        ),
        DuckdbType::Double,
        true,
    ))
}

/// `even(x)`: x rounded away from zero to the next even integer.
fn even(name: &str, args: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let [x] = one(name, args)?;
    let _rule = site.log.rule(MATH_RULE);
    let x = doubled(name, x)?;
    if let Some(value) = known_double(&x) {
        let even = ((value.abs() / 2.0).ceil() * 2.0).copysign(value);
        return Ok(constant(Constant::Double(even), DuckdbType::Double));
    }
    Ok(computed(
        format!(
            "WITH(x AS {}, IF(x >= 0, CEIL(CEIL(x) / 2) * 2, FLOOR(FLOOR(x) / 2) * 2))",
            x.sql
        ),
        DuckdbType::Double,
        true,
    ))
}

/// `bit_count(x)`: the set bits of x within its type's width.
fn bit_count(name: &str, args: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let [x] = one(name, args)?;
    let _rule = site.log.rule(MATH_RULE);
    let tiny = DuckdbType::Signed { bits: 8 };
    match x.data_type {
        DuckdbType::Signed { bits: 64 } | DuckdbType::Unsigned { .. } => {
            Ok(computed(format!("BIT_COUNT({})", x.sql), tiny, true))
        }
        DuckdbType::Signed { bits } => {
            let mask = (1i128 << bits) - 1;
            Ok(computed(
                format!("BIT_COUNT({} & {mask})", x.operand()),
                tiny,
                true,
            ))
        }
        data_type => Err(outside_function(
            name,
            format!("no rule counts the bits of a {}", data_type.name()),
        )),
    }
}

/// `coalesce(...)` and `ifnull(a, b)` over arguments of one type.
fn coalesce(name: &str, args: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let (bigquery, arity_fits) = match (name, args) {
        (_, []) => ("COALESCE", false),
        ("ifnull", [_, _]) => ("IFNULL", true),
        ("ifnull", _) => ("IFNULL", false),
        _ => ("COALESCE", true),
    };
    if !arity_fits {
        return Err(arity(name, args.len()));
    }
    let _rule = site.log.rule(CONDITIONAL_RULE);
    let data_type = shared_type(name, args)?;
    let sql: Vec<&str> = args.iter().map(|arg| arg.sql.as_str()).collect();
    Ok(computed(
        format!("{bigquery}({})", sql.join(", ")),
        data_type,
        true,
    ))
}

/// `nullif(a, b)`, where DuckDB's NaN equals NaN, so DOUBLEs convert only with a known non-NaN `b`.
fn nullif(name: &str, args: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let [a, b] = two(name, args)?;
    let _rule = site.log.rule(CONDITIONAL_RULE);
    let data_type = equatable(name, shared_type(name, args)?)?;
    let nan_safe = data_type != DuckdbType::Double
        || matches!(b.constant, Some(Constant::Double(value)) if !value.is_nan());
    if !nan_safe {
        return Ok(computed(
            format!(
                "WITH(a AS {}, b AS {}, IF(a = b OR IS_NAN(a) AND IS_NAN(b), NULL, a))",
                a.sql, b.sql
            ),
            data_type,
            true,
        ));
    }
    Ok(computed(
        format!("NULLIF({}, {})", a.sql, b.sql),
        data_type,
        true,
    ))
}

/// `if(condition, then, else)`.
fn conditional(name: &str, args: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let [condition, then, otherwise] = three(name, args)?;
    let _rule = site.log.rule(CONDITIONAL_RULE);
    crate::duckdb::conversion::_helpers::expressions::operators::boolean(name, condition)?;
    let data_type = shared_type(name, &[then.clone(), otherwise.clone()])?;
    if zero_signs_both(&[then.clone(), otherwise.clone()]) {
        return Err(outside_function(
            name,
            ZERO_SIGN_BRANCHES_REFUSAL.to_owned(),
        ));
    }
    Ok(computed(
        format!("IF({}, {}, {})", condition.sql, then.sql, otherwise.sql),
        data_type,
        true,
    ))
}

/// `greatest` and `least`, which skip NULLs in DuckDB and return NULL for any in BigQuery.
fn extreme(name: &str, args: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    if let [] | [_] = args {
        return Err(arity(name, args.len()));
    }
    let _rule = site.log.rule(CONDITIONAL_RULE);
    let data_type = shared_type(name, args)?;
    if let (DuckdbType::Double, "least") = (data_type, name) {
        let [x, y] = args else {
            return Err(outside_function(
                name,
                "no rule skips NaN as DuckDB's least does among more than two values".to_owned(),
            ));
        };
        compare("lt", x, y, site)?;
        if let (Some(Constant::Double(a)), Some(Constant::Double(b))) = (&x.constant, &y.constant) {
            let least = match a.is_nan() || b < a {
                true => *b,
                false => *a,
            };
            return Ok(constant(Constant::Double(least), data_type));
        }
        return Ok(computed(
            format!(
                "WITH(a AS IFNULL({0}, {1}), b AS IFNULL({1}, {0}), IF(IS_NAN(a) OR b < a, b, a))",
                x.sql, y.sql
            ),
            data_type,
            true,
        ));
    }
    for (left, right) in args.iter().zip(args.iter().skip(1)) {
        compare("lt", left, right, site)?;
    }
    let bigquery = name.to_ascii_uppercase();
    let nullable = args
        .iter()
        .any(|arg| !matches!(arg.constant, Some(ref value) if *value != Constant::Null));
    let sql = match (nullable, args) {
        (false, _) => {
            let sql: Vec<&str> = args.iter().map(|arg| arg.sql.as_str()).collect();
            format!("{bigquery}({})", sql.join(", "))
        }
        (true, [a, b]) => format!(
            "{bigquery}(IFNULL({0}, {1}), IFNULL({1}, {0}))",
            a.sql, b.sql
        ),
        (true, _) if data_type == DuckdbType::Double => {
            return Err(outside_function(
                name,
                "no rule shows BigQuery's MAX orders NaN as DuckDB's greatest does".to_owned(),
            ));
        }
        (true, _) => {
            let sql: Vec<&str> = args.iter().map(|arg| arg.sql.as_str()).collect();
            let aggregate = match name {
                "greatest" => "MAX",
                _ => "MIN",
            };
            format!(
                "(SELECT {aggregate}(v) FROM UNNEST([{}]) AS v)",
                sql.join(", ")
            )
        }
    };
    Ok(computed(sql, data_type, true))
}

/// The one type arguments share, integers of different widths meeting as DuckDB widens them.
pub(crate) fn shared_type(name: &str, args: &[Emitted]) -> Result<DuckdbType, Refusal> {
    let mut shared = DuckdbType::Null;
    let mut first: Option<&Emitted> = None;
    for arg in args {
        shared = match (shared, arg.data_type, first) {
            (DuckdbType::Null, data_type, _) => data_type,
            (_, DuckdbType::Null, _) => shared,
            (a, b, _) if a == b => a,
            (a, b, Some(previous)) if a.is_integer() && b.is_integer() => {
                integer_type(previous, arg)
            }
            (a, b, _) => {
                return Err(outside_function(
                    name,
                    format!(
                        "DuckDB casts {} and {} to a common type first, which no rule writes",
                        a.name(),
                        b.name()
                    ),
                ));
            }
        };
        if arg.data_type != DuckdbType::Null {
            first = Some(arg);
        }
    }
    Ok(shared)
}

fn none(name: &str, args: &[Emitted]) -> Result<(), Refusal> {
    match args {
        [] => Ok(()),
        _ => Err(arity(name, args.len())),
    }
}

fn one<'a>(name: &str, args: &'a [Emitted]) -> Result<[&'a Emitted; 1], Refusal> {
    match args {
        [x] => Ok([x]),
        _ => Err(arity(name, args.len())),
    }
}

fn two<'a>(name: &str, args: &'a [Emitted]) -> Result<[&'a Emitted; 2], Refusal> {
    match args {
        [x, y] => Ok([x, y]),
        _ => Err(arity(name, args.len())),
    }
}

fn three<'a>(name: &str, args: &'a [Emitted]) -> Result<[&'a Emitted; 3], Refusal> {
    match args {
        [x, y, z] => Ok([x, y, z]),
        _ => Err(arity(name, args.len())),
    }
}

fn arity(name: &str, count: usize) -> Refusal {
    refused_function(
        name,
        format!("no rule converts {name} with {count} arguments"),
    )
}
