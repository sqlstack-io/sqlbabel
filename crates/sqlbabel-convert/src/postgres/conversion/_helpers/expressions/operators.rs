//! Operators: arithmetic, comparisons, boolean logic, null and truth tests, `BETWEEN`, `IN` and `CASE`.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::postgres::conversion::_helpers::expressions::datetimes::{
    date_arithmetic, interval_scaling, stamp_arithmetic,
};
use crate::postgres::conversion::_helpers::expressions::dispatch::expression;
use crate::postgres::conversion::_helpers::expressions::json::json_minus;
use crate::postgres::conversion::_helpers::expressions::literals::{
    cast_value, double_constant, quoted_text, typed,
};
use crate::postgres::conversion::_helpers::expressions::network::{network, ordering_key};
use crate::postgres::conversion::_helpers::expressions::ranges::ranges;
use crate::postgres::conversion::_helpers::expressions::shapes::geometric;
use crate::postgres::conversion::_helpers::expressions::snapshots::snapshots;
use crate::postgres::conversion::_helpers::expressions::tsearch::tsearch;
use crate::postgres::conversion::_helpers::functions::exact_numerics::{
    HELD, folded_quotient, quotient, unscaled,
};
use crate::postgres::conversion::_helpers::queries::subqueries::{in_subquery, row_comparison};
use crate::postgres::conversion::_helpers::support::scope::Site;
use crate::postgres::conversion::_helpers::support::tree::{
    field, flag, list, node_kind, outside, refused, understood,
};
use crate::postgres::conversion::_helpers::support::typing::{
    CastTarget, as_numeric, covering_numeric, wider_integer,
};
use crate::postgres::conversion::constants::{
    ARITHMETIC_RULE, BETWEEN_RULE, BOOLEAN_RULE, CASE_RULE, COMPARISON_RULE, DATETIME_OPERATORS,
    DIVISION_ERROR, DIVISION_RULE, DIVISION_SYMBOL, DOUBLE_EXACT_DIGITS, DOUBLE_ZERO,
    FLOAT_ARITHMETIC_RULE, FLOAT_OVERFLOW_ERROR, FLOAT_UNDERFLOW_ERROR, IN_LIST_RULE,
    MAX_DECIMAL_PRECISION, MIN_LISTED_CONSTANTS, MODULO_KIND, NARROW_PRODUCT_DIGITS,
    NULL_TEST_RULE, NUMERIC_DIGITS_DIVERGENCE,
};
use crate::postgres::conversion::models::{Emitted, Literal, Net, PostgresType, Subtype};

/// The binary comparisons that order their operands, as their kinds.
const COMPARISONS: &[&str] = &["lt", "lte", "gt", "gte"];

/// `+`, `-` or `*`: integers in the wider type, `numeric` exactly with a product's operands keeping their digits, floats raising as PostgreSQL does.
pub(crate) fn arithmetic(kind: &str, payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let (left, right) = operands(kind, payload, site)?;
    let symbol = match kind {
        "add" => "+",
        "sub" => "-",
        _ => "*",
    };
    if let Some(converted) = ranges(symbol, &[left.clone(), right.clone()], site)
        .or_else(|| tsearch(symbol, &[left.clone(), right.clone()], site))
        .or_else(|| snapshots(symbol, &[left.clone(), right.clone()], site))
        .or_else(|| network(symbol, &[left.clone(), right.clone()], site))
        .or_else(|| geometric(symbol, &[left.clone(), right.clone()], site))
    {
        return converted;
    }
    if matches!(kind, "sub")
        && let Some(converted) = json_minus(&left, &right, site)
    {
        return converted;
    }
    if let Some(converted) = date_arithmetic(kind, &left, &right, site) {
        return converted;
    }
    if let Some(converted) = interval_scaling(kind, &left, &right, site) {
        return converted;
    }
    if let Some(converted) = stamp_arithmetic(kind, &left, &right, site) {
        return converted;
    }
    let (left, right) = resolved(kind, left, right)?;
    let target = numeric_operands(kind, &left, &right)?;
    if target.is_float() {
        return float_arithmetic(symbol, (&left, &right), target, site);
    }
    let _rule = site.log.rule(ARITHMETIC_RULE);
    let result = match target {
        PostgresType::Numeric { .. } => {
            let ((left_precision, left_scale), (right_precision, right_scale)) = (
                as_numeric(left.data_type).unwrap_or((1, 0)),
                as_numeric(right.data_type).unwrap_or((1, 0)),
            );
            let (whole, scale) = match symbol {
                "*" => (
                    (left_precision - left_scale) + (right_precision - right_scale),
                    left_scale + right_scale,
                ),
                _ => (
                    (left_precision - left_scale).max(right_precision - right_scale) + 1,
                    left_scale.max(right_scale),
                ),
            };
            if whole + scale > MAX_DECIMAL_PRECISION {
                return Err(outside(
                    kind,
                    format!(
                        "the numeric result may need {} digits, beyond the 38 a DuckDB DECIMAL holds",
                        whole + scale
                    ),
                ));
            }
            PostgresType::Numeric {
                precision: whole + scale,
                scale,
                declared: false,
                uniform: false,
            }
        }
        integer => integer,
    };
    let wide = matches!(result, PostgresType::Numeric { precision, .. } if precision > NARROW_PRODUCT_DIGITS);
    let operand_type =
        |operand: &Emitted, widened: bool| match (symbol, as_numeric(operand.data_type)) {
            ("*", Some((precision, scale))) if target.is_numeric() => PostgresType::Numeric {
                precision: match widened && wide {
                    true => precision.max(NARROW_PRODUCT_DIGITS + 1),
                    false => precision,
                },
                scale,
                declared: true,
                uniform: false,
            },
            _ => target,
        };
    let (left_sql, right_sql) = (
        coerced(&left, operand_type(&left, true), kind)?,
        coerced(&right, operand_type(&right, false), kind)?,
    );
    Ok(typed(format!("({left_sql} {symbol} {right_sql})"), result))
}

/// `/` or `%`: integers truncating and raising on a zero divisor, `%` by -1 giving 0, floats raising as PostgreSQL does.
pub(crate) fn division(kind: &str, payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let (left, right) = operands(kind, payload, site)?;
    let symbol = match kind {
        "div" => "/",
        _ => "%",
    };
    if let Some(converted) = ranges(symbol, &[left.clone(), right.clone()], site)
        .or_else(|| tsearch(symbol, &[left.clone(), right.clone()], site))
        .or_else(|| snapshots(symbol, &[left.clone(), right.clone()], site))
        .or_else(|| network(symbol, &[left.clone(), right.clone()], site))
        .or_else(|| geometric(symbol, &[left.clone(), right.clone()], site))
    {
        return converted;
    }
    if let Some(converted) = interval_scaling(kind, &left, &right, site) {
        return converted;
    }
    divide(kind, left, right, site)
}

/// `left / right` or `left % right`, for `/`, `%` and `MOD`; PostgreSQL gives 0 for x % -1 where DuckDB overflows for the smallest x.
pub(crate) fn divide(
    kind: &str,
    left: Emitted,
    right: Emitted,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let (left, right) = resolved(kind, left, right)?;
    let target = numeric_operands(kind, &left, &right)?;
    if target.is_float() {
        if kind == MODULO_KIND {
            return Err(outside(kind, "PostgreSQL has no % for floats".to_owned()));
        }
        return float_arithmetic("/", (&left, &right), target, site);
    }
    let _rule = site.log.rule(DIVISION_RULE);
    let (left_sql, right_sql) = (
        coerced(&left, target, kind)?,
        coerced(&right, target, kind)?,
    );
    match (kind, target) {
        ("div", PostgresType::Numeric { .. }) => {
            if let Some(folded) = folded_quotient(&left, &right) {
                return Ok(folded);
            }
            match (left.data_type.value_scale(), right.data_type.value_scale()) {
                (Some(left_scale), Some(right_scale)) => {
                    site.log.divergence(NUMERIC_DIGITS_DIVERGENCE, "node:div");
                    Ok(typed(
                        quotient(
                            (&unscaled(&left.sql, left_scale), left_scale),
                            (&unscaled(&right.sql, right_scale), right_scale),
                        ),
                        HELD,
                    ))
                }
                _ => Err(refused(
                    kind,
                    "no rule gives a numeric quotient the scale PostgreSQL chooses for each value \
                     where an operand's values may each keep a scale of their own"
                        .to_owned(),
                )),
            }
        }
        ("div", integer) => Ok(typed(format!("({left_sql} // {right_sql})"), integer)),
        (_, PostgresType::Numeric { .. }) => {
            let ((left_precision, left_scale), (right_precision, right_scale)) = (
                as_numeric(left.data_type).unwrap_or((1, 0)),
                as_numeric(right.data_type).unwrap_or((1, 0)),
            );
            let scale = left_scale.max(right_scale);
            let whole = (left_precision - left_scale).min(right_precision - right_scale);
            Ok(typed(
                format!("({left_sql} % {right_sql})"),
                PostgresType::Numeric {
                    precision: (whole + scale).max(1),
                    scale,
                    declared: false,
                    uniform: false,
                },
            ))
        }
        (_, integer) => {
            let divisor = match &right.literal {
                Some(Literal::Number(text)) => Some(text.parse::<i128>()),
                _ => None,
            };
            let sql = match divisor {
                Some(Ok(-1)) => format!("({left_sql} * 0)"),
                Some(Ok(_)) => format!("({left_sql} % {right_sql})"),
                Some(Err(_)) | None => format!(
                    "(CASE WHEN {right_sql} = -1 THEN {left_sql} * 0 ELSE {left_sql} % {right_sql} END)"
                ),
            };
            Ok(typed(sql, integer))
        }
    }
}

/// A float operation with PostgreSQL's checks: raising on overflow, on underflow to zero and on a zero divisor.
pub(crate) fn float_arithmetic(
    symbol: &str,
    (left, right): (&Emitted, &Emitted),
    target: PostgresType,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.log.rule(FLOAT_ARITHMETIC_RULE);
    let kind = match symbol {
        "+" => "add",
        "-" => "sub",
        "*" => "mul",
        _ => "div",
    };
    if let (PostgresType::Double, Some(x), Some(y)) =
        (target, float_literal(left), float_literal(right))
    {
        return Ok(folded_float(symbol, x, y));
    }
    let (a, b) = (coerced(left, target, kind)?, coerced(right, target, kind)?);
    let result = format!("({a} {symbol} {b})");
    let finite = |value: &Emitted, sql: &str| match float_literal(value) {
        Some(constant) => constant.is_finite().then(String::new),
        None => Some(format!("isfinite({sql})")),
    };
    let nonzero = |value: &Emitted, sql: &str| match float_literal(value) {
        Some(constant) => (constant != DOUBLE_ZERO).then(String::new),
        None => Some(format!("{sql} <> 0")),
    };
    let not_nan = |value: &Emitted, sql: &str| match float_literal(value) {
        Some(constant) => (!constant.is_nan()).then(String::new),
        None => Some(format!("NOT isnan({sql})")),
    };
    let zero = |value: &Emitted, sql: &str| match float_literal(value) {
        Some(constant) => (constant == DOUBLE_ZERO).then(String::new),
        None => Some(format!("{sql} = 0")),
    };
    let mut checks: Vec<(Option<Vec<String>>, &str)> = Vec::new();
    if symbol == DIVISION_SYMBOL {
        checks.push((
            check_conditions(vec![zero(right, &b), not_nan(left, &a)]),
            DIVISION_ERROR,
        ));
    }
    let overflow = match symbol {
        "/" => check_conditions(vec![Some(format!("isinf({result})")), finite(left, &a)]),
        _ => check_conditions(vec![
            Some(format!("isinf({result})")),
            finite(left, &a),
            finite(right, &b),
        ]),
    };
    checks.push((overflow, FLOAT_OVERFLOW_ERROR));
    match symbol {
        "*" => checks.push((
            check_conditions(vec![
                Some(format!("{result} = 0")),
                nonzero(left, &a),
                nonzero(right, &b),
            ]),
            FLOAT_UNDERFLOW_ERROR,
        )),
        "/" => checks.push((
            check_conditions(vec![
                Some(format!("{result} = 0")),
                nonzero(left, &a),
                finite(right, &b),
            ]),
            FLOAT_UNDERFLOW_ERROR,
        )),
        _ => {}
    }
    Ok(guarded(checks, result, target))
}

/// `result` behind checks taken in order, each raising its error where all its conditions hold: the error alone when one always holds.
pub(crate) fn guarded(
    checks: Vec<(Option<Vec<String>>, &str)>,
    result: String,
    target: PostgresType,
) -> Emitted {
    let mut whens: Vec<String> = Vec::new();
    for (conditions, error) in checks {
        let Some(conditions) = conditions else {
            continue;
        };
        if conditions.is_empty() {
            return typed(
                format!(
                    "CAST(error({}) AS {})",
                    quoted_text(error),
                    target.duckdb_name()
                ),
                target,
            );
        }
        whens.push(format!(
            "WHEN {} THEN error({})",
            conditions.join(" AND "),
            quoted_text(error)
        ));
    }
    let sql = match whens.is_empty() {
        true => result,
        false => format!("(CASE {} ELSE {result} END)", whens.join(" ")),
    };
    typed(sql, target)
}

/// The conditions of a check, `None` when one part can never hold, so the check never fires; an empty list always fires.
pub(crate) fn check_conditions(parts: Vec<Option<String>>) -> Option<Vec<String>> {
    let parts: Vec<String> = parts.into_iter().collect::<Option<Vec<String>>>()?;
    Some(parts.into_iter().filter(|part| !part.is_empty()).collect())
}

/// `x <symbol> y` of two DOUBLE constants, folded as IEEE 754 computes it in both engines, or the error PostgreSQL raises, in its order.
fn folded_float(symbol: &str, x: f64, y: f64) -> Emitted {
    let result = match symbol {
        "+" => x + y,
        "-" => x - y,
        "*" => x * y,
        _ => x / y,
    };
    let finite_operands = x.is_finite() && (symbol == DIVISION_SYMBOL || y.is_finite());
    let error = match symbol {
        "/" if y == DOUBLE_ZERO && !x.is_nan() => Some(DIVISION_ERROR),
        _ if result.is_infinite() && finite_operands => Some(FLOAT_OVERFLOW_ERROR),
        "*" if result == DOUBLE_ZERO && x != DOUBLE_ZERO && y != DOUBLE_ZERO => {
            Some(FLOAT_UNDERFLOW_ERROR)
        }
        "/" if result == DOUBLE_ZERO && x != DOUBLE_ZERO && y.is_finite() => {
            Some(FLOAT_UNDERFLOW_ERROR)
        }
        _ => None,
    };
    match error {
        Some(error) => typed(
            format!("CAST(error({}) AS DOUBLE)", quoted_text(error)),
            PostgresType::Double,
        ),
        None => double_constant(result),
    }
}

/// The value of a float constant folded at convert time.
pub(crate) fn float_literal(value: &Emitted) -> Option<f64> {
    match value.literal {
        Some(Literal::Float(bits)) => Some(f64::from_bits(bits)),
        _ => None,
    }
}

/// The type PostgreSQL computes two numbers in: the wider integer, `numeric`, `real` only between two reals, or `double precision`.
fn numeric_operands(kind: &str, left: &Emitted, right: &Emitted) -> Result<PostgresType, Refusal> {
    let number = |value: &Emitted| value.data_type.is_exact() || value.data_type.is_float();
    let untyped = |value: &Emitted| value.data_type == PostgresType::Null;
    match (left, right) {
        (left, right) if untyped(left) || untyped(right) => Err(refused(
            kind,
            "no rule types an operation on a bare NULL as PostgreSQL does".to_owned(),
        )),
        (left, right) if !number(left) || !number(right) => {
            let (left, right) = (left.data_type.name(), right.data_type.name());
            match DATETIME_OPERATORS.contains(&(kind, left.as_str(), right.as_str())) {
                true => Err(refused(
                    kind,
                    format!("no rule converts the {kind} of {left} and {right}"),
                )),
                false => Err(outside(
                    kind,
                    format!("PostgreSQL has no {kind} of {left} and {right}"),
                )),
            }
        }
        _ if (left.data_type == PostgresType::Real) != (right.data_type == PostgresType::Real) => {
            Ok(PostgresType::Double)
        }
        _ => unified(&[left.data_type, right.data_type]).ok_or_else(|| {
            refused(
                kind,
                format!(
                    "no rule computes {} {kind} {} as PostgreSQL does",
                    left.data_type.name(),
                    right.data_type.name()
                ),
            )
        }),
    }
}

/// `=`, `<>`, `<`, `<=`, `>`, `>=` and `IS [NOT] DISTINCT FROM` on values both engines compare the same way.
pub(crate) fn comparison(kind: &str, payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    if let Some(rows) = row_comparison(kind, payload, site) {
        return rows;
    }
    let (left, right) = operands(kind, payload, site)?;
    let _rule = site.log.rule(COMPARISON_RULE);
    let symbol = match kind {
        "eq" => "=",
        "neq" => "<>",
        "lt" => "<",
        "lte" => "<=",
        "gt" => ">",
        "gte" => ">=",
        "null_safe_eq" => "IS NOT DISTINCT FROM",
        _ => "IS DISTINCT FROM",
    };
    let (left_sql, right_sql) = comparable(kind, &left, &right)?;
    Ok(typed(
        format!("({left_sql} {symbol} {right_sql})"),
        PostgresType::Boolean,
    ))
}

/// `AND` or `OR` on booleans.
pub(crate) fn logical(kind: &str, payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let (left, right) = operands(kind, payload, site)?;
    let _rule = site.log.rule(BOOLEAN_RULE);
    let word = match kind {
        "and" => "AND",
        _ => "OR",
    };
    Ok(typed(
        format!(
            "({} {word} {})",
            boolean(&left, kind)?,
            boolean(&right, kind)?
        ),
        PostgresType::Boolean,
    ))
}

/// `NOT` on a boolean.
pub(crate) fn not(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let not = understood(payload, "not", &["this"])?;
    let operand = expression(field(not, "this"), site)?;
    let _rule = site.log.rule(BOOLEAN_RULE);
    Ok(typed(
        format!("(NOT {})", boolean(&operand, "not")?),
        PostgresType::Boolean,
    ))
}

/// `IS [NOT] NULL`, `ISNULL` and `NOTNULL`.
pub(crate) fn null_test(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let test = understood(payload, "is_null", &["this", "not", "postfix_form"])?;
    let operand = expression(field(test, "this"), site)?;
    let _rule = site.log.rule(NULL_TEST_RULE);
    let not = match flag(test, "not") {
        true => " NOT",
        false => "",
    };
    Ok(typed(
        format!("({} IS{not} NULL)", operand.sql),
        PostgresType::Boolean,
    ))
}

/// `IS [NOT] TRUE` and `IS [NOT] FALSE` on a boolean.
pub(crate) fn truth_test(kind: &str, payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let test = understood(payload, kind, &["this", "not"])?;
    let operand = expression(field(test, "this"), site)?;
    let _rule = site.log.rule(BOOLEAN_RULE);
    let not = match flag(test, "not") {
        true => " NOT",
        false => "",
    };
    let value = match kind {
        "is_true" => "TRUE",
        _ => "FALSE",
    };
    Ok(typed(
        format!("({} IS{not} {value})", boolean(&operand, kind)?),
        PostgresType::Boolean,
    ))
}

/// `IS [NOT] UNKNOWN` on a boolean, which is `IS [NOT] NULL`.
pub(crate) fn unknown_test(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let test = understood(payload, "is", &["left", "right"])?;
    let not = match node_kind(field(test, "right")) {
        Some(("var", var)) => match field(understood(var, "var", &["this"])?, "this").as_str() {
            Some("UNKNOWN") => "",
            Some("NOT UNKNOWN") => " NOT",
            _ => return Err(refused("is", "no rule reads this IS test".to_owned())),
        },
        _ => return Err(refused("is", "no rule reads this IS test".to_owned())),
    };
    let operand = expression(field(test, "left"), site)?;
    let _rule = site.log.rule(BOOLEAN_RULE);
    Ok(typed(
        format!("({} IS{not} NULL)", boolean(&operand, "is")?),
        PostgresType::Boolean,
    ))
}

/// `[NOT] BETWEEN [SYMMETRIC]`: `x >= low AND x <= high`, either order when symmetric; each bound compares on its own, as in `=`.
pub(crate) fn between(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let between = understood(
        payload,
        "between",
        &["this", "low", "high", "not", "symmetric"],
    )?;
    let operand = expression(field(between, "this"), site)?;
    let low = expression(field(between, "low"), site)?;
    let high = expression(field(between, "high"), site)?;
    let _rule = site.log.rule(BETWEEN_RULE);
    if mixed_real(&[&operand, &low, &high]) {
        return Err(real_refusal("between"));
    }
    json_compared("between", &[&operand, &low, &high])?;
    let common = common_type("between", &[operand.clone(), low.clone(), high.clone()])?;
    let [x, low, high] = [&operand, &low, &high].map(|value| coerced(value, common, "between"));
    let (x, low, high) = (x?, low?, high?);
    let range = match flag(between, "symmetric") {
        true => format!("({x} BETWEEN {low} AND {high} OR {x} BETWEEN {high} AND {low})"),
        false => format!("({x} BETWEEN {low} AND {high})"),
    };
    let sql = match flag(between, "not") {
        true => format!("(NOT {range})"),
        false => range,
    };
    Ok(typed(sql, PostgresType::Boolean))
}

/// `[NOT] IN` a list, every value coerced to the type PostgreSQL compares them in, even listed reals as DOUBLE beside a non-real.
pub(crate) fn in_list(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let test = understood(payload, "in", &["this", "expressions", "not", "query"])?;
    if !field(test, "query").is_null() {
        return in_subquery(test, site);
    }
    let mut values = vec![expression(field(test, "this"), site)?];
    for item in list(test, "expressions") {
        values.push(expression(item, site)?);
    }
    let _rule = site.log.rule(IN_LIST_RULE);
    let constants = values[1..]
        .iter()
        .filter(|value| value.literal.is_some() || value.data_type == PostgresType::Null)
        .count();
    let unlisted = constants < MIN_LISTED_CONSTANTS || constants < values.len() - 1;
    if mixed_real(&values.iter().collect::<Vec<_>>())
        && (unlisted || values[0].data_type != PostgresType::Real)
    {
        return Err(real_refusal("in"));
    }
    json_compared("in", &values.iter().collect::<Vec<_>>())?;
    let common = common_type("in", &values)?;
    let sqls: Vec<String> = values
        .iter()
        .map(|value| coerced(value, common, "in"))
        .collect::<Result<_, _>>()?;
    let not = match flag(test, "not") {
        true => " NOT",
        false => "",
    };
    Ok(typed(
        format!("({}{not} IN ({}))", sqls[0], sqls[1..].join(", ")),
        PostgresType::Boolean,
    ))
}

/// A `CASE`, simple or searched, whose results share one type.
pub(crate) fn case(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let case = understood(payload, "case", &["operand", "whens", "else_"])?;
    let operand = match field(case, "operand") {
        Value::Null => None,
        node => Some(expression(node, site)?),
    };
    let mut conditions: Vec<String> = Vec::new();
    let mut results: Vec<Emitted> = Vec::new();
    for when in list(case, "whens") {
        let [condition, result] = when.as_array().map_or(&[][..], Vec::as_slice) else {
            return Err(refused(
                "case",
                "a WHEN is not a condition and a result".to_owned(),
            ));
        };
        let condition = expression(condition, site)?;
        conditions.push(match &operand {
            Some(operand) => {
                let (left, right) = comparable("case", operand, &condition)?;
                format!("{left} = {right}")
            }
            None => boolean(&condition, "case")?,
        });
        results.push(expression(result, site)?);
    }
    let otherwise = match field(case, "else_") {
        Value::Null => None,
        node => Some(expression(node, site)?),
    };
    let _rule = site.log.rule(CASE_RULE);
    let all: Vec<Emitted> = results.iter().chain(&otherwise).cloned().collect();
    let common = common_type("case", &all)?;
    let mut sql = "CASE".to_owned();
    for (condition, result) in conditions.iter().zip(&results) {
        sql.push_str(&format!(
            " WHEN {condition} THEN {}",
            coerced(result, common, "case")?
        ));
    }
    if let Some(otherwise) = &otherwise {
        sql.push_str(&format!(" ELSE {}", coerced(otherwise, common, "case")?));
    }
    sql.push_str(" END");
    Ok(typed(sql, common))
}

/// Whether any of the `lengths` of N'...' constants differs from `length`.
fn other_length(lengths: &[usize], length: usize) -> bool {
    lengths.iter().any(|each| *each != length)
}

/// The type PostgreSQL resolves values to, as for `CASE`, `IN` and `COALESCE`: their one category's widest type.
pub(crate) fn common_type(kind: &str, values: &[Emitted]) -> Result<PostgresType, Refusal> {
    let typed_values: Vec<PostgresType> = values
        .iter()
        .filter(|value| {
            value.data_type != PostgresType::Null
                && !matches!(value.literal, Some(Literal::Text(_)))
        })
        .map(|value| value.data_type)
        .collect();
    let untyped_text = values
        .iter()
        .any(|value| matches!(value.literal, Some(Literal::Text(_))));
    let unpadded: Vec<usize> = values
        .iter()
        .filter_map(|value| match &value.literal {
            Some(Literal::Unpadded(text)) => Some(text.chars().count()),
            _ => None,
        })
        .collect();
    if !unpadded.is_empty()
        && values.iter().any(|value| match &value.literal {
            Some(Literal::Text(text)) => {
                text.ends_with(' ') || other_length(&unpadded, text.chars().count())
            }
            Some(Literal::Unpadded(text)) => text.ends_with(' '),
            _ => false,
        })
    {
        return Err(refused(
            kind,
            "no rule resolves a string beside N'...' to PostgreSQL's character type with no \
             length, which neither pads nor truncates it and orders it without trailing spaces"
                .to_owned(),
        ));
    }
    if typed_values.is_empty() {
        return match untyped_text {
            true => Ok(PostgresType::Text),
            false => Err(refused(
                kind,
                "no rule types values that are all bare NULLs as PostgreSQL does".to_owned(),
            )),
        };
    }
    let unresolved = |typed_values: &[PostgresType]| {
        outside(
            kind,
            format!(
                "PostgreSQL resolves no one type for {}",
                typed_values
                    .iter()
                    .map(|data_type| data_type.name())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        )
    };
    let common = unified(&typed_values).ok_or_else(|| unresolved(&typed_values))?;
    if !common.is_numeric() || !untyped_text {
        return Ok(common);
    }
    let mut widened = typed_values;
    widened.extend(values.iter().filter_map(text_numeric_type));
    unified(&widened).ok_or_else(|| unresolved(&widened))
}

/// The type a string beside a `numeric` reads as, plain `numeric` keeping its own digits; `None` for any other value.
fn text_numeric_type(value: &Emitted) -> Option<PostgresType> {
    match value.literal {
        Some(Literal::Text(_)) => {
            cast_value(value, CastTarget::Numeric).map(|number| number.data_type)
        }
        _ => None,
    }
}

/// The type a string literal beside a value of `data_type` reads as: plain `numeric` beside any `numeric`, as PostgreSQL drops the precision.
fn unknown_target(data_type: PostgresType) -> CastTarget {
    match data_type.is_numeric() {
        true => CastTarget::Numeric,
        false => CastTarget::Exact(data_type),
    }
}

/// The one type values resolve to, `varchar` beside `text` as `text`, `cidr` beside `inet` as `inet`, bit strings of one kind keeping only a length all share; `None` across categories or beyond a DECIMAL.
pub(crate) fn unified(types: &[PostgresType]) -> Option<PostgresType> {
    let rank = |data_type: PostgresType| match data_type {
        PostgresType::SmallInt => Some(0),
        PostgresType::Integer => Some(1),
        PostgresType::BigInt => Some(2),
        PostgresType::Numeric { .. } => Some(3),
        PostgresType::Real => Some(4),
        PostgresType::Double => Some(5),
        _ => None,
    };
    let mut common = *types.first()?;
    for &data_type in &types[1..] {
        common = match (rank(common), rank(data_type)) {
            _ if common == data_type => common,
            _ if matches!(
                (common, data_type),
                (PostgresType::Text, PostgresType::Varchar)
                    | (PostgresType::Varchar, PostgresType::Text)
            ) =>
            {
                PostgresType::Text
            }
            _ if matches!(
                (common, data_type),
                (
                    PostgresType::Network(Net::Inet),
                    PostgresType::Network(Net::Cidr)
                ) | (
                    PostgresType::Network(Net::Cidr),
                    PostgresType::Network(Net::Inet)
                )
            ) =>
            {
                PostgresType::Network(Net::Inet)
            }
            _ if let (
                PostgresType::Bit { varying, .. },
                PostgresType::Bit {
                    varying: other_varying,
                    ..
                },
            ) = (common, data_type) =>
            {
                match varying == other_varying {
                    true => PostgresType::Bit {
                        varying,
                        length: None,
                    },
                    false => return None,
                }
            }
            (Some(_), Some(_)) if common.is_exact() && data_type.is_exact() => {
                match wider_integer(common, data_type) {
                    Some(wider) => wider,
                    None => covering_numeric(common, data_type)?,
                }
            }
            (Some(left), Some(right)) if left >= right => common,
            (Some(_), Some(_)) => data_type,
            _ => return None,
        };
    }
    Some(common)
}

/// `value`'s SQL as `target`, the type it resolves to implicitly, unchanged for varchar to text, for cidr to inet, which share their struct, and for a bit string's length; a refusal where DuckDB converts differently.
pub(crate) fn coerced(
    value: &Emitted,
    target: PostgresType,
    kind: &str,
) -> Result<String, Refusal> {
    use PostgresType as T;
    let unconverted = || {
        refused(
            kind,
            format!(
                "no rule shows DuckDB converts {} to {} as PostgreSQL does",
                value.data_type.name(),
                target.name()
            ),
        )
    };
    if value.data_type == target || value.data_type == T::Null {
        return Ok(value.sql.clone());
    }
    if matches!(
        (value.data_type, target),
        (T::Varchar, T::Text) | (T::Network(Net::Cidr), T::Network(Net::Inet))
    ) {
        return Ok(value.sql.clone());
    }
    if let (
        T::Bit { varying, .. },
        T::Bit {
            varying: to,
            length: None,
        },
    ) = (value.data_type, target)
        && varying == to
    {
        return Ok(value.sql.clone());
    }
    if matches!(value.literal, Some(Literal::Text(_))) && target.is_numeric() {
        let number = cast_value(value, CastTarget::Numeric).ok_or_else(unconverted)?;
        return coerced(&number, target, kind);
    }
    if value.literal.is_some() {
        let target_cast = match target {
            T::Numeric {
                precision, scale, ..
            } => CastTarget::Exact(T::Numeric {
                precision,
                scale,
                declared: true,
                uniform: true,
            }),
            other => CastTarget::Exact(other),
        };
        return cast_value(value, target_cast)
            .map(|folded| folded.sql)
            .ok_or_else(unconverted);
    }
    let convertible = match (value.data_type, target) {
        (from, to) if from.is_integral() && to.is_integral() => true,
        (from, T::Numeric { .. }) if from.is_exact() => true,
        (from, T::Double) if from.is_integral() => true,
        (T::Numeric { precision, .. }, T::Double) => usize::from(precision) <= DOUBLE_EXACT_DIGITS,
        (T::Real, T::Double) => true,
        (T::SmallInt | T::Integer | T::BigInt, T::Real) => true,
        _ => false,
    };
    match convertible {
        true => Ok(format!("CAST({} AS {})", value.sql, target.duckdb_name())),
        false => Err(unconverted()),
    }
}

/// Both sides as DuckDB compares them as PostgreSQL does, a string literal read as the other side's type.
pub(crate) fn comparable(
    kind: &str,
    left: &Emitted,
    right: &Emitted,
) -> Result<(String, String), Refusal> {
    if mixed_real(&[left, right]) {
        return Err(real_refusal(kind));
    }
    json_compared(kind, &[left, right])?;
    if let Some(constants) = unpadded_constants(left, right) {
        return Ok(constants);
    }
    let common = common_type(kind, &[left.clone(), right.clone()])?;
    if matches!(common, PostgresType::Network(Net::Inet | Net::Cidr)) && COMPARISONS.contains(&kind)
    {
        return Ok((ordering_key(left), ordering_key(right)));
    }
    Ok((coerced(left, common, kind)?, coerced(right, common, kind)?))
}

/// Two string constants, one of them `N'...'`, as PostgreSQL compares them as `character`: each without its trailing spaces, whatever its length.
fn unpadded_constants(left: &Emitted, right: &Emitted) -> Option<(String, String)> {
    let trimmed = |value: &Emitted| match &value.literal {
        Some(Literal::Unpadded(text) | Literal::Text(text)) => {
            Some(quoted_text(text.trim_end_matches(' ')))
        }
        _ => None,
    };
    match [left, right]
        .iter()
        .any(|value| matches!(value.literal, Some(Literal::Unpadded(_))))
    {
        true => Some((trimmed(left)?, trimmed(right)?)),
        false => None,
    }
}

/// Refuses comparing `json` and `jsonpath`, which PostgreSQL cannot, comparing a record, which PostgreSQL compares field by field by each field's own type rather than as its text, and ordering `jsonb`, which PostgreSQL orders by its own rules, not as text; `jsonb` equality is kept, since equal held values are written alike.
pub(crate) fn json_compared(kind: &str, values: &[&Emitted]) -> Result<(), Refusal> {
    let ordering = matches!(
        kind,
        "lt" | "lte" | "gt" | "gte" | "between" | "greatest" | "least" | "order_by"
    );
    let json =
        |value: &&Emitted| matches!(value.data_type, PostgresType::Json | PostgresType::JsonText);
    if values.iter().any(json) {
        return Err(outside(
            kind,
            "PostgreSQL has no comparison for json".to_owned(),
        ));
    }
    if values
        .iter()
        .any(|value| value.data_type == PostgresType::JsonPath)
    {
        return Err(outside(
            kind,
            "PostgreSQL has no comparison for jsonpath".to_owned(),
        ));
    }
    if values
        .iter()
        .any(|value| value.data_type == PostgresType::Record)
    {
        return Err(refused(
            kind,
            "no rule compares records field by field as PostgreSQL does".to_owned(),
        ));
    }
    if values
        .iter()
        .any(|value| value.data_type == PostgresType::Void)
    {
        return Err(outside(
            kind,
            "PostgreSQL has no comparison for void".to_owned(),
        ));
    }
    if values.iter().any(|value| {
        matches!(
            value.data_type,
            PostgresType::TsVector | PostgresType::TsQuery
        )
    }) {
        return Err(refused(
            kind,
            "no rule compares tsvector or tsquery values as PostgreSQL does".to_owned(),
        ));
    }
    if values
        .iter()
        .any(|value| value.data_type == PostgresType::Xml)
    {
        return Err(outside(
            kind,
            "PostgreSQL has no comparison for xml".to_owned(),
        ));
    }
    if let Some(value) = values
        .iter()
        .find(|value| matches!(value.data_type, PostgresType::Snapshot { .. }))
    {
        return Err(outside(
            kind,
            format!(
                "PostgreSQL has no comparison for {}",
                value.data_type.name().to_lowercase()
            ),
        ));
    }
    if values.iter().any(|value| {
        matches!(
            value.data_type,
            PostgresType::Range(Subtype::Num) | PostgresType::Multirange(Subtype::Num)
        )
    }) {
        return Err(refused(
            kind,
            "no rule compares numranges, whose bounds keep scales PostgreSQL ignores in comparing"
                .to_owned(),
        ));
    }
    let network = |value: &&Emitted| {
        matches!(
            value.data_type,
            PostgresType::Network(Net::Inet | Net::Cidr)
        )
    };
    if ordering
        && values.iter().any(|value| {
            matches!(
                value.data_type,
                PostgresType::Range(_) | PostgresType::Multirange(_)
            ) || (network(value) && !COMPARISONS.contains(&kind))
        })
    {
        return Err(refused(
            kind,
            "no rule orders ranges or network addresses as PostgreSQL does".to_owned(),
        ));
    }
    if ordering
        && values
            .iter()
            .any(|value| value.data_type == PostgresType::Jsonb)
    {
        return Err(refused(
            kind,
            "no rule orders jsonb as PostgreSQL does".to_owned(),
        ));
    }
    Ok(())
}

/// Whether the values are numbers, some `real` and some another number type.
fn mixed_real(values: &[&Emitted]) -> bool {
    let numbers: Vec<bool> = values
        .iter()
        .filter(|value| value.data_type.is_exact() || value.data_type.is_float())
        .map(|value| value.data_type == PostgresType::Real)
        .collect();
    numbers.contains(&true) && numbers.contains(&false)
}

/// The refusal of comparing a real with another number type.
fn real_refusal(kind: &str) -> Refusal {
    refused(
        kind,
        "no rule shows which float type PostgreSQL compares a real with another number in"
            .to_owned(),
    )
}

/// Both operands with a string literal resolved as the other operand's type, as PostgreSQL resolves an unknown.
fn resolved(kind: &str, left: Emitted, right: Emitted) -> Result<(Emitted, Emitted), Refusal> {
    let text = |value: &Emitted| matches!(value.literal, Some(Literal::Text(_)));
    let resolve = |value: Emitted, other: &Emitted| -> Result<Emitted, Refusal> {
        match (text(&value), text(other)) {
            (true, false) if other.data_type != PostgresType::Null => {
                cast_value(&value, unknown_target(other.data_type)).ok_or_else(|| {
                    refused(
                        kind,
                        format!(
                            "no rule reads the string as a {} as PostgreSQL does",
                            other.data_type.name()
                        ),
                    )
                })
            }
            _ => Ok(value),
        }
    };
    let left_resolved = resolve(left, &right)?;
    let right_resolved = resolve(right, &left_resolved)?;
    Ok((left_resolved, right_resolved))
}

/// A boolean operand's SQL; a string literal reads as a boolean, any other type is outside the rule.
pub(crate) fn boolean(operand: &Emitted, kind: &str) -> Result<String, Refusal> {
    match (operand.data_type, &operand.literal) {
        (PostgresType::Boolean | PostgresType::Null, _) => Ok(operand.sql.clone()),
        (_, Some(Literal::Text(_))) => {
            cast_value(operand, CastTarget::Exact(PostgresType::Boolean))
                .map(|folded| folded.sql)
                .ok_or_else(|| {
                    refused(
                        kind,
                        "no rule reads the string as a boolean as PostgreSQL does".to_owned(),
                    )
                })
        }
        (other, _) => Err(outside(
            kind,
            format!("PostgreSQL reads no {} as a boolean", other.name()),
        )),
    }
}

/// The two operands of a binary operator.
pub(crate) fn operands(
    kind: &str,
    payload: &Value,
    site: Site<'_>,
) -> Result<(Emitted, Emitted), Refusal> {
    let operator = understood(payload, kind, &["left", "right"])?;
    Ok((
        expression(field(operator, "left"), site)?,
        expression(field(operator, "right"), site)?,
    ))
}
