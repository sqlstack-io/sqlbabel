//! Operators: arithmetic, comparisons, boolean logic, null tests, `BETWEEN`, `IN`, `CASE` and `LIKE`.

use serde_json::Value;
use sqlbabel_diagnostics::failures::constants::TEXT_NOT_A_NUMBER;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::databricks::conversion::_helpers::expressions::dispatch::{
    collation, expression, operand,
};
use crate::databricks::conversion::_helpers::expressions::literals::{cast_value, typed};
use crate::databricks::conversion::_helpers::expressions::patterns::lower_cased;
use crate::databricks::conversion::_helpers::expressions::texts::beside_integer;
use crate::databricks::conversion::_helpers::functions::dates::{date_plus_days, rejected_days};
use crate::databricks::conversion::_helpers::functions::intervals::{
    date_difference, date_plus_interval, interval_product, interval_quotient,
};
use crate::databricks::conversion::_helpers::functions::numbers::{
    decimal_arithmetic, decimal_quotient, quotient, remainder,
};
use crate::databricks::conversion::_helpers::functions::structs::struct_type;
use crate::databricks::conversion::_helpers::queries::query::subquery;
use crate::databricks::conversion::_helpers::support::scope::Site;
use crate::databricks::conversion::_helpers::support::tree::{
    digits_value, field, flag, list, node_kind, outside, refused, understood,
};
use crate::databricks::conversion::_helpers::support::typing::wider_integer;
use crate::databricks::conversion::constants::{
    ARITHMETIC_RULE, BETWEEN_RULE, BINARY_COLLATION, BOOLEAN_RULE, CALENDAR_EQUALITY, CASE_RULE,
    COLLATION_KIND, COMPARISON_RULE, DIVISION_RULE, IN_LIST_RULE, IN_SUBQUERY_NEGATED,
    LOWER_CASE_COLLATION, MALFORMED_NUMBER_ERROR, MALFORMED_NUMBER_TEXT, NOT_NUMBER_CHARACTER,
    NULL_TEST_RULE, UNICODE_COLLATION, UNICODE_EQUALITY_ERROR, UNICODE_PLAIN_CHARACTERS,
    UNREAD_NUMBER_ERROR, WHOLE_NUMBER_TEXT,
};
use crate::databricks::conversion::models::{
    DatabricksType, Element, Emitted, Literal, StructField,
};

/// `+`, `-` or `*` on integers, both cast to the wider type as Databricks widens them, on a decimal and a decimal or an integer, an interval times an integer, or a date plus an interval or a number of days.
pub(crate) fn arithmetic(kind: &str, payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let (left, right) = beside_integer(operands(kind, payload, site)?, DatabricksType::BigInt);
    let _rule = site.log.rule(ARITHMETIC_RULE);
    let interval = match kind {
        "mul" => interval_product(&left, &right, false),
        "add" => date_plus_interval(&left, &right),
        "sub" => date_difference(&left, &right),
        _ => None,
    };
    if let Some(interval) = interval {
        return Ok(interval);
    }
    let (symbol, additive) = match kind {
        "add" => ("+", true),
        "sub" => ("-", true),
        _ => ("*", false),
    };
    if let Some(decimal) =
        decimal_arithmetic(symbol, &left, &right).or_else(|| date_plus_days(symbol, &left, &right))
    {
        return Ok(decimal);
    }
    if additive && rejected_days(&left, &right) {
        return Err(outside(
            kind,
            format!(
                "Databricks rejects {} {kind} {}",
                left.data_type.name(),
                right.data_type.name()
            ),
        ));
    }
    let Some(wider) = wider_integer(left.data_type, right.data_type) else {
        return Err(refused(
            kind,
            format!(
                "no rule shows DuckDB computes {} {kind} {} as Databricks does",
                left.data_type.name(),
                right.data_type.name()
            ),
        ));
    };
    Ok(typed(
        format!(
            "({} {symbol} {})",
            as_type(&left, wider),
            as_type(&right, wider)
        ),
        wider,
    ))
}

/// `/` or `%`: by a nonzero integer constant directly, else raising on a zero divisor as Databricks does; an interval or a decimal `/` an integer rounds half up.
pub(crate) fn division(kind: &str, payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let (left, right) = beside_integer(operands(kind, payload, site)?, DatabricksType::BigInt);
    let _rule = site.log.rule(DIVISION_RULE);
    let interval = match kind {
        "div" => interval_quotient(&left, &right, false)
            .or_else(|| decimal_quotient(&left, &right, false)),
        _ => None,
    };
    if let Some(quotient) = interval {
        return Ok(quotient);
    }
    let divisor = match &right.literal {
        Some(Literal::Number(number)) => match number.strip_prefix('-') {
            Some(digits) => digits_value(digits).map(|value| (true, value)),
            None => digits_value(number).map(|value| (false, value)),
        },
        _ => None,
    };
    let safe = match (kind, divisor) {
        (_, None | Some((_, 0))) => false,
        ("div", Some(_)) => true,
        (_, Some((negative, _))) => !negative,
    };
    let wider = wider_integer(left.data_type, right.data_type);
    match (safe, wider, kind) {
        (true, Some(_), "div") => Ok(typed(
            format!(
                "({} / {})",
                as_type(&left, DatabricksType::Double),
                as_type(&right, DatabricksType::Double)
            ),
            DatabricksType::Double,
        )),
        (true, Some(wider), _) => Ok(typed(
            format!("({} % {})", as_type(&left, wider), as_type(&right, wider)),
            wider,
        )),
        _ => {
            let untyped = [&left, &right]
                .iter()
                .any(|value| value.data_type == DatabricksType::Null);
            let general = match (untyped, kind) {
                (true, _) => None,
                (false, "div") => quotient(&left, &right),
                (false, _) => remainder(&left, &right),
            };
            general.ok_or_else(|| {
                refused(
                    kind,
                    format!(
                        "no rule converts {} {kind} {}",
                        left.data_type.name(),
                        right.data_type.name()
                    ),
                )
            })
        }
    }
}

/// `=`, `<>`, `<`, `<=`, `>`, `>=` or `<=>` on values both engines compare the same way.
pub(crate) fn comparison(kind: &str, payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let operator = understood(payload, kind, &["left", "right"])?;
    let left = compared(field(operator, "left"), site)?;
    let right = compared(field(operator, "right"), site)?;
    let _rule = site.log.rule(COMPARISON_RULE);
    let named: Vec<String> = [field(operator, "left"), field(operator, "right")]
        .iter()
        .filter_map(|side| match node_kind(side) {
            Some((COLLATION_KIND, collated)) => collated
                .get("collation")
                .and_then(Value::as_str)
                .map(str::to_ascii_uppercase),
            _ => None,
        })
        .collect();
    if let [first, second] = named.as_slice()
        && first != second
    {
        return Err(refused(
            kind,
            "Databricks rejects a comparison under two different explicit collations".to_owned(),
        ));
    }
    if !named.is_empty()
        && [&left, &right]
            .iter()
            .any(|side| side.data_type == DatabricksType::LowerCaseString && side.literal.is_none())
    {
        return Err(refused(
            kind,
            "no rule compares a UTF8_LCASE column under an explicit COLLATE".to_owned(),
        ));
    }
    let (left, right) = match named.iter().any(|name| name == UNICODE_COLLATION) {
        true => unicode_equality(kind, (left, right))?,
        false => (left, right),
    };
    if let Some(compared) = lower_case_comparison(kind, &left, &right)? {
        return Ok(compared);
    }
    let symbol = match kind {
        "eq" => "=",
        "neq" => "<>",
        "lt" => "<",
        "lte" => "<=",
        "gt" => ">",
        "gte" => ">=",
        _ => "IS NOT DISTINCT FROM",
    };
    let (left_sql, right_sql) =
        comparable(&left, &right).ok_or_else(|| uncomparable(kind, &left, &right))?;
    Ok(typed(
        format!("({left_sql} {symbol} {right_sql})"),
        DatabricksType::Boolean,
    ))
}

/// `=` or `<>` where a side is a UTF8_LCASE column, against another or a string literal: both sides lowered as UTF8_LCASE lowers them, which raises for a character whose lowering was not seen to agree. Any other comparison of such a column is refused, as is one against a column of another collation, which Databricks rejects as of indeterminate collation. `None` when neither side is such a column.
fn lower_case_comparison(
    kind: &str,
    left: &Emitted,
    right: &Emitted,
) -> Result<Option<Emitted>, Refusal> {
    use DatabricksType as T;
    let collated = |value: &Emitted| value.data_type == T::LowerCaseString;
    if !collated(left) && !collated(right) {
        return Ok(None);
    }
    let symbol = match kind {
        "eq" => "=",
        "neq" => "<>",
        _ => {
            return Err(refused(
                kind,
                format!(
                    "no rule converts {kind} of a UTF8_LCASE column, which Databricks compares by its lower case"
                ),
            ));
        }
    };
    let beside = |value: &Emitted| {
        collated(value)
            || value.data_type == T::Null
            || matches!(value.literal, Some(Literal::Text(_)))
    };
    if !beside(left) || !beside(right) {
        return Err(refused(
            kind,
            format!(
                "no rule compares a UTF8_LCASE column with a {} that is no string literal",
                [left, right]
                    .iter()
                    .find(|value| !beside(value))
                    .map_or_else(String::new, |value| value.data_type.name())
            ),
        ));
    }
    let lowered = |value: &Emitted| match value.data_type {
        T::Null => value.sql.clone(),
        _ => {
            lower_cased(Emitted {
                data_type: T::String,
                ..value.clone()
            })
            .sql
        }
    };
    Ok(Some(typed(
        format!("({} {symbol} {})", lowered(left), lowered(right)),
        T::Boolean,
    )))
}

/// The sides of `=` or `<>` under UNICODE, each raising for a character outside UNICODE_PLAIN_CHARACTERS, over which UNICODE equality is byte equality; any other comparison under UNICODE orders by ICU's root order and is refused.
fn unicode_equality(
    kind: &str,
    (left, right): (Emitted, Emitted),
) -> Result<(Emitted, Emitted), Refusal> {
    if !matches!(kind, "eq" | "neq") {
        return Err(refused(
            kind,
            format!(
                "no rule converts {kind} under the collation {UNICODE_COLLATION}, which orders by ICU's root order"
            ),
        ));
    }
    let plain = |side: Emitted| Emitted {
        sql: format!(
            "(CASE WHEN regexp_matches({t}, '[^{UNICODE_PLAIN_CHARACTERS}]') \
             THEN CAST(error('{UNICODE_EQUALITY_ERROR}') AS VARCHAR) ELSE {t} END)",
            t = side.sql
        ),
        literal: None,
        ..side
    };
    Ok((plain(left), plain(right)))
}

/// One side of a comparison: `x COLLATE UTF8_BINARY` compares as `x`, byte by byte as every string without a collation does, and a string literal `COLLATE UTF8_LCASE` as a UTF8_LCASE string; another collation is refused.
fn compared(node: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let Some((COLLATION_KIND, payload)) = node_kind(node) else {
        return operand(node, site);
    };
    let (name, text) = collation(payload, site)?;
    match name.as_str() {
        BINARY_COLLATION | UNICODE_COLLATION => Ok(text),
        LOWER_CASE_COLLATION if matches!(text.literal, Some(Literal::Text(_))) => Ok(Emitted {
            data_type: DatabricksType::LowerCaseString,
            ..text
        }),
        _ => Err(refused(
            COLLATION_KIND,
            format!("no rule compares under the collation {name}"),
        )),
    }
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
        DatabricksType::Boolean,
    ))
}

/// `NOT` on a boolean.
pub(crate) fn not(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let not = understood(payload, "not", &["this"])?;
    if let Some(test) = subquery_test(field(not, "this")) {
        let test = understood(test, "in", &["this", "expressions", "not", "query"])?;
        if flag(test, "not") {
            return Err(refused("in", IN_SUBQUERY_NEGATED.to_owned()));
        }
        let operand = expression(field(test, "this"), site)?;
        return in_subquery(operand, field(test, "query"), true, site);
    }
    let operand = expression(field(not, "this"), site)?;
    let _rule = site.log.rule(BOOLEAN_RULE);
    Ok(typed(
        format!("(NOT {})", boolean(&operand, "not")?),
        DatabricksType::Boolean,
    ))
}

/// `IS [NOT] NULL`.
pub(crate) fn null_test(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let test = understood(payload, "is_null", &["this", "not", "postfix_form"])?;
    let operand = operand(field(test, "this"), site)?;
    let _rule = site.log.rule(NULL_TEST_RULE);
    let not = match flag(test, "not") {
        true => " NOT",
        false => "",
    };
    Ok(typed(
        format!("({} IS{not} NULL)", operand.sql),
        DatabricksType::Boolean,
    ))
}

/// `[NOT] BETWEEN`, which Databricks reads as `x >= low AND x <= high`.
pub(crate) fn between(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let between = understood(payload, "between", &["this", "low", "high", "not"])?;
    let operand = expression(field(between, "this"), site)?;
    let low = expression(field(between, "low"), site)?;
    let high = expression(field(between, "high"), site)?;
    let _rule = site.log.rule(BETWEEN_RULE);
    let (above, low) =
        comparable(&operand, &low).ok_or_else(|| uncomparable("between", &operand, &low))?;
    let (below, high) =
        comparable(&operand, &high).ok_or_else(|| uncomparable("between", &operand, &high))?;
    let range = format!("({above} >= {low} AND {below} <= {high})");
    let sql = match flag(between, "not") {
        true => format!("(NOT {range})"),
        false => range,
    };
    Ok(typed(sql, DatabricksType::Boolean))
}

/// `[NOT] IN` a list whose values share the operand's type, integers widened to the widest.
pub(crate) fn in_list(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let test = understood(payload, "in", &["this", "expressions", "not", "query"])?;
    let operand = expression(field(test, "this"), site)?;
    if let Some(query) = test.get("query").filter(|query| !query.is_null()) {
        return in_subquery(operand, query, flag(test, "not"), site);
    }
    let mut values = vec![operand];
    for item in list(test, "expressions") {
        values.push(expression(item, site)?);
    }
    let _rule = site.log.rule(IN_LIST_RULE);
    membership(&values, flag(test, "not"))
}

/// The `[NOT] IN` a subquery `node` is inside its parentheses, `None` for anything else.
fn subquery_test(node: &Value) -> Option<&Value> {
    match node_kind(node) {
        Some(("paren", payload)) => payload.get("this").and_then(subquery_test),
        Some(("in", payload)) if payload.get("query").is_some_and(|query| !query.is_null()) => {
            Some(payload)
        }
        _ => None,
    }
}

/// `IN`, or with `negated` `NOT IN`, a subquery that reads nothing of the query around it, whose one column has the operand's type: the SQL test with a NULL answer read as FALSE, as Databricks answers both in a filter and in the select list.
fn in_subquery(
    operand: Emitted,
    query: &Value,
    negated: bool,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let query = match node_kind(query) {
        Some(("subquery", payload)) => field(understood(payload, "subquery", &["this"])?, "this"),
        _ => query,
    };
    let (sql, columns) = subquery(query, site.log)?;
    let [(_, column_type)] = columns.as_slice() else {
        return Err(refused(
            "in",
            "no rule converts IN a subquery of other than one column".to_owned(),
        ));
    };
    if *column_type != operand.data_type || operand.data_type == DatabricksType::CalendarInterval {
        return Err(refused(
            "in",
            format!(
                "no rule converts a {} IN a subquery of a {} column",
                operand.data_type.name(),
                column_type.name()
            ),
        ));
    }
    let _rule = site.log.rule(IN_LIST_RULE);
    Ok(typed(
        format!(
            "coalesce({}{} IN ({sql}), false)",
            operand.sql,
            match negated {
                true => " NOT",
                false => "",
            }
        ),
        DatabricksType::Boolean,
    ))
}

/// Whether the first of `values` is [not] among the rest, as `x IN (...)` and the function `in(x, ...)` test it.
pub(crate) fn membership(values: &[Emitted], not: bool) -> Result<Emitted, Refusal> {
    if common_type(values).is_none() {
        return mixed_in_list(values, not);
    }
    let common = common_type(values).ok_or_else(|| {
        refused(
            "in",
            "no rule shows DuckDB compares the IN list's values as Databricks does".to_owned(),
        )
    })?;
    if common == DatabricksType::CalendarInterval {
        return Err(refused("in", CALENDAR_EQUALITY.to_owned()));
    }
    let mut sqls = values.iter().map(|value| as_type(value, common));
    let operand_sql = sqls.next().unwrap_or_default();
    let not = match not {
        true => " NOT",
        false => "",
    };
    Ok(typed(
        format!(
            "({operand_sql}{not} IN ({}))",
            sqls.collect::<Vec<_>>().join(", ")
        ),
        DatabricksType::Boolean,
    ))
}

/// `[NOT] IN` a list whose values Databricks compares with the operand by casting, such as text with integers: one equality each, which keeps IN's NULLs.
fn mixed_in_list(values: &[Emitted], not: bool) -> Result<Emitted, Refusal> {
    let [operand, items @ ..] = values else {
        return Err(refused("in", "an IN list holds no values".to_owned()));
    };
    let text = |value: &Emitted| value.data_type == DatabricksType::String;
    let inexact = |value: &Emitted| {
        matches!(
            value.data_type,
            DatabricksType::Float | DatabricksType::Double | DatabricksType::Decimal { .. }
        )
    };
    if text(operand) && items.iter().any(text) {
        return Err(refused(
            "in",
            "Databricks compares a text operand and text items as numbers when the IN list also holds a number".to_owned(),
        ));
    }
    if values.iter().any(text) && values.iter().any(inexact) {
        return Err(refused(
            "in",
            "Databricks compares text with every value as DOUBLE when the IN list holds a fraction"
                .to_owned(),
        ));
    }
    let mut tests: Vec<String> = Vec::new();
    for item in items {
        let (left, right) = comparable(operand, item).ok_or_else(|| {
            refused(
                "in",
                "no rule shows DuckDB compares the IN list's values as Databricks does".to_owned(),
            )
        })?;
        tests.push(format!("({left} = {right})"));
    }
    let any = format!("({})", tests.join(" OR "));
    Ok(typed(
        match not {
            true => format!("(NOT {any})"),
            false => any,
        },
        DatabricksType::Boolean,
    ))
}

/// A `CASE`, simple or searched, whose results share one type, integers widened to the widest.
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
                let (left, right) = comparable(operand, &condition)
                    .ok_or_else(|| uncomparable("case", operand, &condition))?;
                format!("({left} = {right})")
            }
            None if condition.data_type == DatabricksType::String => {
                return Err(outside(
                    "case",
                    "no rule reads a STRING condition, which Databricks rejects".to_owned(),
                ));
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
    let common = common_type(&all).filter(|common| *common != DatabricksType::Null);
    let Some(common) = common else {
        return Err(refused(
            "case",
            "no rule shows the CASE results share one type in both engines".to_owned(),
        ));
    };
    let mut sql = "CASE".to_owned();
    for (condition, result) in conditions.iter().zip(&results) {
        sql.push_str(&format!(
            " WHEN {condition} THEN {}",
            as_type(result, common)
        ));
    }
    if let Some(otherwise) = &otherwise {
        sql.push_str(&format!(" ELSE {}", as_type(otherwise, common)));
    }
    sql.push_str(" END");
    Ok(typed(sql, common))
}

/// `IF(test, then, otherwise)` and `IFF`: a CASE on a boolean test; a STRING result beside a BOOLEAN one is cast to BOOLEAN, as Databricks coerces it.
pub(crate) fn conditional(values: &[Emitted]) -> Option<Emitted> {
    let [test, then, otherwise] = values else {
        return None;
    };
    if !matches!(
        test.data_type,
        DatabricksType::Boolean | DatabricksType::Null
    ) {
        return None;
    }
    let results = [then.clone(), otherwise.clone()];
    let common = common_type(&results).filter(|common| *common != DatabricksType::Null);
    let (then, otherwise) = match common {
        Some(common) => (as_type(then, common), as_type(otherwise, common)),
        None => {
            let text_or_truth = |value: &Emitted| match value.data_type {
                DatabricksType::Boolean => Some(value.sql.clone()),
                DatabricksType::String => {
                    cast_value(value, DatabricksType::Boolean).map(|cast| cast.sql)
                }
                _ => None,
            };
            (text_or_truth(then)?, text_or_truth(otherwise)?)
        }
    };
    Some(typed(
        format!("(CASE WHEN {} THEN {then} ELSE {otherwise} END)", test.sql),
        common.unwrap_or(DatabricksType::Boolean),
    ))
}

/// `DECODE(x, key, result, ..., [default])` as a CASE on `x IS NOT DISTINCT FROM key`, a NULL key matching a NULL `x`: keys of `x`'s type, and STRING results, or integer literals without a default, which Databricks widens to BIGINT beside the STRING NULL it defaults to; NULL where no key matches and no default is given.
pub(crate) fn decoded(values: &[Emitted]) -> Option<Emitted> {
    let (value, rest) = values.split_first()?;
    if matches!(rest, [] | [_]) || value.data_type == DatabricksType::Null {
        return None;
    }
    let (pairs, default) = match rest.len() % 2 {
        0 => (rest, None),
        _ => rest
            .split_last()
            .map(|(default, pairs)| (pairs, Some(default)))?,
    };
    let results: Vec<&Emitted> = pairs
        .chunks(2)
        .filter_map(|pair| pair.get(1))
        .chain(default)
        .collect();
    let null = |result: &Emitted| result.data_type == DatabricksType::Null;
    let integer_literal = |result: &Emitted| {
        result.data_type.is_integral() && matches!(result.literal, Some(Literal::Number(_)))
    };
    let target = if results.iter().all(|result| null(result)) {
        return None;
    } else if results
        .iter()
        .all(|result| null(result) || result.data_type == DatabricksType::String)
    {
        DatabricksType::String
    } else if default.is_none()
        && results
            .iter()
            .all(|result| null(result) || integer_literal(result))
    {
        DatabricksType::BigInt
    } else {
        return None;
    };
    let mut sql = "(CASE".to_owned();
    for pair in pairs.chunks(2) {
        let [key, result] = pair else {
            return None;
        };
        if key.data_type != value.data_type && !null(key) {
            return None;
        }
        sql.push_str(&format!(
            " WHEN {} IS NOT DISTINCT FROM {} THEN {}",
            value.sql,
            key.sql,
            as_type(result, target)
        ));
    }
    if let Some(default) = default {
        sql.push_str(&format!(" ELSE {}", as_type(default, target)));
    }
    sql.push_str(" END)");
    Some(typed(sql, target))
}

/// The type a list of values compares or unifies as: one shared type, the widest integer, or DOUBLE for integers beside a DOUBLE.
pub(crate) fn common_type(values: &[Emitted]) -> Option<DatabricksType> {
    use DatabricksType as T;
    let mut common = T::Null;
    for value in values {
        common = match (common, value.data_type) {
            (common, T::Null) => common,
            (T::Null, data_type) => data_type,
            (common, data_type) if common == data_type => common,
            (T::Double, data_type) | (data_type, T::Double) if data_type.is_integral() => T::Double,
            (T::Struct(common), T::Struct(fields)) => common_struct(common, fields)?,
            (T::Array(Element::Null), T::Array(element))
            | (T::Array(element), T::Array(Element::Null)) => T::Array(element),
            (common, data_type) => wider_integer(common, data_type)?,
        };
    }
    Some(common)
}

/// The struct both shapes widen to: the same field names in order, each field's one type or the other's where one is VOID; `None` otherwise.
fn common_struct(left: &[StructField], right: &[StructField]) -> Option<DatabricksType> {
    if left.len() != right.len() {
        return None;
    }
    let fields: Option<Vec<(String, DatabricksType)>> = left
        .iter()
        .zip(right)
        .map(|(left, right)| {
            let data_type = match (left.data_type, right.data_type) {
                (data_type, DatabricksType::Null) | (DatabricksType::Null, data_type) => data_type,
                (left_type, right_type) if left_type == right_type => left_type,
                _ => return None,
            };
            (left.name == right.name).then(|| (left.name.to_owned(), data_type))
        })
        .collect();
    Some(struct_type(&fields?))
}

/// `value`'s SQL, cast to `data_type` when its own type differs and is not NULL.
pub(crate) fn as_type(value: &Emitted, data_type: DatabricksType) -> String {
    match value.data_type == data_type || value.data_type == DatabricksType::Null {
        true => value.sql.clone(),
        false => format!("CAST({} AS {})", value.sql, data_type.duckdb_name()),
    }
}

/// Both sides as DuckDB compares them as Databricks does: exact numbers by value, DOUBLE as DOUBLE.
pub(crate) fn comparable(left: &Emitted, right: &Emitted) -> Option<(String, String)> {
    use DatabricksType as T;
    let exact = |data_type: T| data_type.is_integral() || matches!(data_type, T::Decimal { .. });
    match (left.data_type, right.data_type) {
        (T::Array(_) | T::Map(..) | T::Struct(_) | T::Variant, _)
        | (_, T::Array(_) | T::Map(..) | T::Struct(_) | T::Variant) => None,
        (T::LowerCaseString, _) | (_, T::LowerCaseString) => None,
        (T::CalendarInterval, _) | (_, T::CalendarInterval) => None,
        (T::Null, _) | (_, T::Null) => Some((left.sql.clone(), right.sql.clone())),
        (left_type, right_type) if left_type == right_type => {
            Some((left.sql.clone(), right.sql.clone()))
        }
        (T::String, T::Int | T::BigInt) => Some((whole_text(&left.sql), as_type(right, T::BigInt))),
        (T::Int | T::BigInt, T::String) => Some((as_type(left, T::BigInt), whole_text(&right.sql))),
        (left_type, right_type) if left_type.is_integral() && right_type.is_integral() => {
            let wider = wider_integer(left_type, right_type)?;
            Some((as_type(left, wider), as_type(right, wider)))
        }
        (left_type, right_type)
            if (exact(left_type) || left_type == T::Double)
                && (exact(right_type) || right_type == T::Double) =>
        {
            Some((left.sql.clone(), right.sql.clone()))
        }
        _ => None,
    }
}

/// Text read as BIGINT as Databricks reads it against an integer: NULL stays NULL, signed digits between spaces convert, and other text raises.
pub(crate) fn whole_text(text: &str) -> String {
    format!(
        "(CASE WHEN {text} IS NULL THEN CAST(NULL AS BIGINT) \
         WHEN regexp_full_match({text}, '{WHOLE_NUMBER_TEXT}') THEN CAST(trim({text}, ' ') AS BIGINT) \
         WHEN {text} = '' OR regexp_matches({text}, '{NOT_NUMBER_CHARACTER}') \
         OR regexp_full_match({text}, '{MALFORMED_NUMBER_TEXT}') \
         THEN CAST(error('{TEXT_NOT_A_NUMBER}: {MALFORMED_NUMBER_ERROR}') AS BIGINT) \
         ELSE CAST(error('{UNREAD_NUMBER_ERROR}') AS BIGINT) END)"
    )
}

pub(crate) fn uncomparable(kind: &str, left: &Emitted, right: &Emitted) -> Refusal {
    refused(
        kind,
        format!(
            "no rule shows DuckDB compares {} with {} as Databricks does",
            left.data_type.name(),
            right.data_type.name()
        ),
    )
}

/// A boolean operand's SQL, refusing any other type: a string, which no rule shows Databricks reads here, or a type Databricks reads as no boolean.
pub(crate) fn boolean(operand: &Emitted, kind: &str) -> Result<String, Refusal> {
    let reason =
        |data_type: DatabricksType| format!("no rule reads a {} as a boolean", data_type.name());
    match operand.data_type {
        DatabricksType::Boolean | DatabricksType::Null => Ok(operand.sql.clone()),
        DatabricksType::String => Err(refused(kind, reason(DatabricksType::String))),
        other => Err(outside(kind, reason(other))),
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
