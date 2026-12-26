//! DuckDB aggregates and window functions over a ClickHouse input.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::expressions::casts::target_type;
use crate::duckdb::conversion::_helpers::expressions::temporal::naive_instant;
use crate::duckdb::conversion::_helpers::queries::clickhouse::{
    Input, column_of, literal, order_key, predicate, quoted, scalar, temporal_text, typed,
    unsupported,
};
use crate::duckdb::conversion::_helpers::queries::clickhouse_bits::bit_aggregate;
use crate::duckdb::conversion::_helpers::support::scope::Scope;
use crate::duckdb::conversion::_helpers::support::tree::{
    Payload, field, flag, list, node_kind, understood,
};
use crate::duckdb::conversion::constants::{
    AGGREGATE_RULE, CLICKHOUSE_DECIMAL_PRECISION, CURRENT_ROW_BOUND, DOUBLE_ZERO,
    UNBOUNDED_FOLLOWING, UNBOUNDED_PRECEDING, WINDOW_RULE,
};
use crate::duckdb::conversion::models::{Constant, DuckdbType, Emitted, ListNull};

/// The prefix of the column each aggregate's result takes inside an expression over aggregates.
const AGGREGATE_RESULT: &str = "__sqlbabel_aggregate_";

/// The most combinations of aggregate values an expression over aggregates is checked against.
const MAX_RESULT_COMBINATIONS: usize = 4096;

/// Half a value, the one weight besides 0 and 1 a continuous quantile at an exact level applies.
const HALF: f64 = 0.5;

/// The continuous quantile levels whose interpolation weights are 0, 0.5 or 1, so each weighted product is exact.
const EXACT_WEIGHT_LEVELS: [f64; 3] = [0.0, HALF, 1.0];

/// The DuckDB aggregate names the writer converts.
pub(crate) const AGGREGATES: [&str; 32] = [
    "count",
    "sum",
    "min",
    "max",
    "arg_max",
    "arg_min",
    "arg_max_null",
    "arg_min_null",
    "arg_max_nulls_last",
    "arg_min_nulls_last",
    "bit_and",
    "bit_or",
    "bit_xor",
    "bool_and",
    "bool_or",
    "countif",
    "count_if",
    "any_value",
    "first",
    "last",
    "arbitrary",
    "string_agg",
    "listagg",
    "group_concat",
    "quantile",
    "quantile_disc",
    "quantile_cont",
    "median",
    "regr_count",
    "list",
    "array_agg",
    "bitstring_agg",
];

/// Whether `node` calls one of the aggregates the writer converts.
pub(crate) fn is_aggregate(node: &Value) -> bool {
    matches!(node_kind(node), Some(("function" | "aggregate_function", payload))
        if payload["name"].as_str().is_some_and(|n| AGGREGATES.contains(&n.to_ascii_lowercase().as_str())))
}

/// A VARCHAR cast of an aggregate's BIT, the text it already holds; `None` when `node` casts no aggregate.
pub(crate) fn cast_aggregate(
    node: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<Option<(String, DuckdbType)>, Refusal> {
    let Some(("cast", payload)) = node_kind(node) else {
        return Ok(None);
    };
    if !is_aggregate(&payload["this"]) {
        return Ok(None);
    }
    if target_type(&payload["to"])? != DuckdbType::Varchar {
        return Ok(None);
    }
    let (sql, ty) = aggregate(&payload["this"], input, log, "")?;
    if ty != DuckdbType::Bit {
        return Ok(None);
    }
    Ok(Some((
        typed(&sql, DuckdbType::Varchar)?,
        DuckdbType::Varchar,
    )))
}

/// Whether `node` holds an aggregate of the input outside any window or subquery.
pub(crate) fn holds_aggregate(node: &Value) -> bool {
    if is_aggregate(node) {
        return true;
    }
    match node {
        Value::Object(fields) => fields.iter().any(|(key, value)| {
            !matches!(key.as_str(), "window_function" | "subquery" | "select")
                && holds_aggregate(value)
        }),
        Value::Array(items) => items.iter().any(holds_aggregate),
        _ => false,
    }
}

/// An expression over aggregates of the input: each aggregate converted alone, then the expression over their results as typed values the writer does not know.
pub(crate) fn aggregate_expression(
    node: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<(String, DuckdbType), Refusal> {
    let mut tree = node.clone();
    let mut results: Vec<AggregateResult> = Vec::new();
    aggregate_results(&mut tree, input, log, &mut results)?;
    // Each row is one combination of values the aggregates can take, so a check over every row holds for the one result row.
    let mut rows: Vec<Vec<Emitted>> = vec![Vec::new()];
    for result in &results {
        let options = result.values.as_deref().unwrap_or(&[]);
        let combinations = rows.len() * options.len().max(1);
        if combinations > MAX_RESULT_COMBINATIONS {
            return Err(unsupported("aggregate values"));
        }
        let mut next = Vec::with_capacity(combinations);
        for row in &rows {
            let mut cells = vec![unknown(&result.sql, result.ty)];
            if !options.is_empty() {
                cells = options
                    .iter()
                    .map(|value| Emitted {
                        constant: Some(value.clone()),
                        ..unknown(&result.sql, result.ty)
                    })
                    .collect();
            }
            for cell in cells {
                let mut row = row.clone();
                row.push(cell);
                next.push(row);
            }
        }
        rows = next;
    }
    let after = Input {
        scope: Scope {
            columns: results.iter().map(|r| (r.name.clone(), r.ty)).collect(),
            ..Scope::default()
        },
        rows,
        bare: true,
        ..Input::default()
    };
    let (mut sql, ty) = scalar(&tree, &after, log)?;
    for AggregateResult {
        name,
        sql: aggregate_sql,
        ..
    } in &results
    {
        sql = sql.replace(&quoted(name)?, &format!("({aggregate_sql})"));
    }
    Ok((sql, ty))
}

/// A value of type `ty` the writer reads as `sql` and knows nothing more about.
fn unknown(sql: &str, ty: DuckdbType) -> Emitted {
    Emitted {
        sql: sql.to_owned(),
        data_type: ty,
        constant: None,
        atomic: false,
        integer_literal: false,
        json_read: None,
        list_null: ListNull::Unknown,
        fields: Vec::new(),
    }
}

/// When a counted CASE is not NULL: some WHEN holds, for a CASE whose every branch is a non-NULL literal and that has no ELSE.
fn counted_case(
    arg: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<Option<String>, Refusal> {
    let Some(("case", payload)) = node_kind(arg) else {
        return Ok(None);
    };
    let Ok(case) = understood(payload, "case", &["whens"]) else {
        return Ok(None);
    };
    let mut tests = Vec::new();
    for when in list(case, "whens") {
        let Some([condition, result]) = when.as_array().map(Vec::as_slice) else {
            return Ok(None);
        };
        let literal_value = match node_kind(result) {
            Some(("neg", negated)) => node_kind(&negated["this"]),
            kind => kind,
        };
        if !matches!(literal_value, Some(("literal" | "boolean", _))) {
            return Ok(None);
        }
        tests.push(format!("({})", predicate(condition, input, log)?));
    }
    Ok((!tests.is_empty()).then(|| format!("({})", tests.join(" OR "))))
}

/// One aggregate inside an expression: the column standing for it, its SQL and type, and every value it can take when those are known.
struct AggregateResult {
    name: String,
    sql: String,
    ty: DuckdbType,
    values: Option<Vec<Constant>>,
}

/// The values a count can take over the input: exactly the rows it counts, or with a filter or an expression argument any number up to the rows.
fn count_values(
    node: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<Option<Vec<Constant>>, Refusal> {
    let Some(payload) = node_kind(node).and_then(|(_, payload)| payload.as_object()) else {
        return Ok(None);
    };
    let name = field(payload, "name").as_str().unwrap_or_default();
    if !name.eq_ignore_ascii_case("count") || field(payload, "set_quantifier") != "none" {
        return Ok(None);
    }
    let [arg] = list(payload, "args") else {
        return Ok(None);
    };
    let (counted, exact) = if arg.get("star").is_some() {
        (input.rows.len(), true)
    } else if arg.get("column").is_some() {
        let values = input.values(arg, log)?;
        (
            values.iter().filter(|v| **v != Constant::Null).count(),
            true,
        )
    } else {
        (input.rows.len(), false)
    };
    let counted = i128::try_from(counted).map_err(|_| unsupported("count"))?;
    Ok(Some(if exact && field(payload, "filter").is_null() {
        vec![Constant::Int(counted)]
    } else {
        (0..=counted).map(Constant::Int).collect()
    }))
}

/// Replace each aggregate in `node` with a column naming its converted result.
fn aggregate_results(
    node: &mut Value,
    input: &Input,
    log: &ProvenanceLog,
    results: &mut Vec<AggregateResult>,
) -> Result<(), Refusal> {
    if is_aggregate(node) {
        let (sql, ty) = aggregate(node, input, log, "")?;
        let values = count_values(node, input, log)?;
        let name = format!("{AGGREGATE_RESULT}{}", results.len());
        if input
            .scope
            .columns
            .iter()
            .any(|(column, _)| column.eq_ignore_ascii_case(&name))
        {
            return Err(unsupported("aggregate result name"));
        }
        *node = serde_json::json!({"column": {"name": {"name": name, "quoted": true}}});
        results.push(AggregateResult {
            name,
            sql,
            ty,
            values,
        });
        return Ok(());
    }
    match node {
        Value::Object(fields) => {
            for (key, value) in fields.iter_mut() {
                if !matches!(key.as_str(), "window_function" | "subquery" | "select") {
                    aggregate_results(value, input, log, results)?;
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                aggregate_results(item, input, log, results)?;
            }
        }
        _ => {}
    }
    Ok(())
}

pub(crate) fn aggregate(
    node: &Value,
    input: &Input,
    log: &ProvenanceLog,
    over: &str,
) -> Result<(String, DuckdbType), Refusal> {
    let _rule = log.rule(AGGREGATE_RULE);
    let Some((kind @ ("function" | "aggregate_function"), payload)) = node_kind(node) else {
        return Err(unsupported("aggregate"));
    };
    let call = understood(
        payload,
        kind,
        &["name", "args", "set_quantifier", "filter", "order_by"],
    )?;
    let lower = field(call, "name")
        .as_str()
        .unwrap_or_default()
        .to_ascii_lowercase();
    let name = lower.as_str();
    let distinct = match field(call, "set_quantifier").as_str() {
        Some("none") => false,
        Some("distinct") if matches!(name, "count") && over.is_empty() => true,
        _ => return Err(unsupported(name)),
    };
    let filter = match field(call, "filter") {
        Value::Null => None,
        test => Some(predicate(test, input, log)?),
    };
    if matches!(name, "string_agg" | "listagg" | "group_concat") && over.is_empty() {
        return joined_text(call, filter.as_deref(), input, log);
    }
    if matches!(name, "list" | "array_agg") && over.is_empty() && filter.is_none() && !distinct {
        return ordered_list(call, input, log);
    }
    if !list(call, "order_by").is_empty() {
        return Err(unsupported(name));
    }
    if matches!(
        name,
        "quantile" | "quantile_disc" | "quantile_cont" | "median" | "regr_count"
    ) {
        if !over.is_empty() || filter.is_some() || distinct {
            return Err(unsupported(name));
        }
        return order_statistic((name, false), list(call, "args"), input, log);
    }
    if let Some(converted) = bit_aggregate(name, list(call, "args"), input, log)? {
        if !over.is_empty() || filter.is_some() || distinct {
            return Err(unsupported(name));
        }
        return Ok(converted);
    }
    if let [arg, val] = list(call, "args") {
        let extreme = arg_extreme(name, (arg, val), input, log)?;
        if !over.is_empty() || filter.is_some() {
            return Err(unsupported("windowed arg extreme"));
        }
        return Ok(extreme);
    }
    let [arg] = list(call, "args") else {
        return Err(unsupported(name));
    };
    if matches!(name, "countif" | "count_if") {
        if filter.is_some() {
            return Err(unsupported(name));
        }
        let test = predicate(arg, input, log)?;
        return Ok((
            format!(
                "if(countIf(({test}) IS NOT NULL){over} = 0, NULL, toInt128(countIf({test}){over}))"
            ),
            DuckdbType::Hugeint,
        ));
    }
    if let Some(star) = arg.get("star")
        && matches!(name, "count")
        && !distinct
    {
        understood(star, "star", &[])?;
        let count = match &filter {
            Some(test) => format!("countIf({test})"),
            None => "count(*)".to_owned(),
        };
        return Ok((format!("toInt64({count}{over})"), DuckdbType::BIGINT));
    }
    if name == "count" && arg.get("column").is_none() && !distinct {
        let present = match counted_case(arg, input, log)? {
            Some(test) => test,
            None => format!("({}) IS NOT NULL", scalar(arg, input, log)?.0),
        };
        let test = match &filter {
            Some(test) => format!("({test}) AND {present}"),
            None => present,
        };
        return Ok((
            format!("toInt64(countIf({test}){over})"),
            DuckdbType::BIGINT,
        ));
    }
    let (column, ty) = column_of(arg, &input.scope, unsupported)?;
    let mut sql = format!("`src`.{}", quoted(column)?);
    if let Some(test) = &filter {
        sql = format!("if({test}, {sql}, NULL)");
    }
    if distinct {
        let signed_zero = |value: &Constant| matches!(value, Constant::Double(n) if *n == DOUBLE_ZERO && n.is_sign_negative());
        let doubles = *ty == DuckdbType::Double && !input.values(arg, log)?.iter().any(signed_zero);
        if !orderable(ty) && !doubles {
            return Err(unsupported(name));
        }
        return Ok((format!("toInt64(uniqExact({sql}))"), DuckdbType::BIGINT));
    }
    if matches!(name, "any_value" | "first" | "last" | "arbitrary") {
        let skip_nulls = matches!(name, "any_value");
        let mut candidates = input
            .values(arg, log)?
            .into_iter()
            .filter(|value| !skip_nulls || *value != Constant::Null);
        let first = candidates.next();
        if !over.is_empty() || !orderable(ty) || candidates.any(|value| Some(value) != first) {
            return Err(unsupported("order-dependent pick"));
        }
        return Ok((typed(&format!("any({sql})"), *ty)?, *ty));
    }
    match name {
        "count" => Ok((format!("toInt64(count({sql}){over})"), DuckdbType::BIGINT)),
        "min" | "max"
            if *ty == DuckdbType::Double
                && input.values(arg, log).is_ok_and(|values| {
                    values
                        .iter()
                        .any(|value| matches!(value, Constant::Double(n) if n.is_nan()))
                }) =>
        {
            Ok((nan_greatest(name, &sql, over), *ty))
        }
        "min" => Ok((format!("minOrNull({sql}){over}"), *ty)),
        "max" => Ok((format!("maxOrNull({sql}){over}"), *ty)),
        "bit_and" | "bit_or" | "bit_xor" if matches!(ty, DuckdbType::Signed { .. }) => {
            let func = match name {
                "bit_and" => "groupBitAndOrNull",
                "bit_or" => "groupBitOrOrNull",
                _ => "groupBitXorOrNull",
            };
            Ok((format!("{func}({sql}){over}"), *ty))
        }
        "bool_and" if *ty == DuckdbType::Boolean => Ok((format!("minOrNull({sql}){over}"), *ty)),
        "bool_or" if *ty == DuckdbType::Boolean => Ok((format!("maxOrNull({sql}){over}"), *ty)),
        "sum" => match ty {
            DuckdbType::Signed { .. } => Ok((
                format!("sumOrNull(toInt128({sql})){over}"),
                DuckdbType::Hugeint,
            )),
            DuckdbType::Decimal { precision, scale }
                if *precision <= CLICKHOUSE_DECIMAL_PRECISION =>
            {
                Ok((
                    format!("sumOrNull(toDecimal128({sql}, {scale})){over}"),
                    DuckdbType::Decimal {
                        precision: 38,
                        scale: *scale,
                    },
                ))
            }
            _ => Err(unsupported(name)),
        },
        _ => Err(unsupported(name)),
    }
}

/// Whether both engines compare and order values of `ty` alike; DOUBLE is left out, since ClickHouse hashes -0 and 0 apart where DuckDB counts them once.
fn orderable(ty: &DuckdbType) -> bool {
    matches!(
        ty,
        DuckdbType::Signed { .. }
            | DuckdbType::Decimal { .. }
            | DuckdbType::Boolean
            | DuckdbType::Varchar
            | DuckdbType::Date
            | DuckdbType::Timestamp
    )
}

/// DuckDB's `min` or `max` of a DOUBLE `sql` holding NaN, which DuckDB orders above every other value; ClickHouse keeps whichever NaN it meets first.
fn nan_greatest(name: &str, sql: &str, over: &str) -> String {
    let nans = format!("countIf(isNaN({sql})){over}");
    match name {
        "max" => format!("if({nans} > 0, nan, maxOrNull({sql}){over})"),
        _ => format!(
            "if(countIf(NOT isNaN({sql})){over} = 0 AND {nans} > 0, nan, minOrNull(if(isNaN({sql}), NULL, {sql})){over})"
        ),
    }
}

/// Whether any of `values` is a DOUBLE -0, which ClickHouse hashes and sorts apart from 0 where DuckDB does not.
fn negative_zero(values: &[Constant]) -> bool {
    values.iter().any(
        |value| matches!(value, Constant::Double(n) if *n == DOUBLE_ZERO && n.is_sign_negative()),
    )
}

/// `percentile_cont(q)` and `percentile_disc(q) WITHIN GROUP (ORDER BY x)`: DuckDB's quantile_cont and quantile_disc of `x`, ranked from the largest where the key is DESC.
pub(crate) fn within_group(
    node: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<(String, DuckdbType), Refusal> {
    let _rule = log.rule(AGGREGATE_RULE);
    let Some(("within_group", group)) = node_kind(node) else {
        return Err(unsupported("within_group"));
    };
    let group = understood(group, "within_group", &["this", "order_by"])?;
    let Some((kind @ ("function" | "aggregate_function"), call)) = node_kind(field(group, "this"))
    else {
        return Err(unsupported("within_group"));
    };
    let call = understood(
        call,
        kind,
        &["name", "args", "set_quantifier", "filter", "order_by"],
    )?;
    let name = field(call, "name")
        .as_str()
        .unwrap_or_default()
        .to_ascii_lowercase();
    let quantile = match name.as_str() {
        "percentile_cont" => "quantile_cont",
        "percentile_disc" => "quantile_disc",
        _ => return Err(unsupported(&name)),
    };
    let ([key], [level]) = (list(group, "order_by"), list(call, "args")) else {
        return Err(unsupported(&name));
    };
    if field(call, "set_quantifier").as_str() != Some("none")
        || !field(call, "filter").is_null()
        || !list(call, "order_by").is_empty()
    {
        return Err(unsupported(&name));
    }
    let key = understood(key, "ordered", &["this", "desc", "nulls_first"])?;
    let args = [field(key, "this").clone(), level.clone()];
    order_statistic((quantile, flag(key, "desc")), &args, input, log)
}

/// DuckDB's order statistics over the sorted present values: a discrete quantile picks the value DuckDB's index max(1, n - floor(n * (1 - q))) names, in integers for a DECIMAL level, a continuous one at a level of 0, 0.5 or 1 weighs the neighbours of (n - 1) * q, and regr_count counts rows with both values; ranking from the largest where `descending` takes the quantile at 1 - q, exact at each of those levels. DuckDB fuses the weighting into one multiply-add, which ClickHouse lacks; halves and wholes keep both products exact, so the two agree only at those levels.
fn order_statistic(
    (name, descending): (&str, bool),
    args: &[Value],
    input: &Input,
    log: &ProvenanceLog,
) -> Result<(String, DuckdbType), Refusal> {
    let column = |node: &Value| -> Result<(String, DuckdbType), Refusal> {
        let (column, ty) = column_of(node, &input.scope, unsupported)?;
        Ok((format!("`src`.{}", quoted(column)?), *ty))
    };
    if let ("regr_count", [y, x]) = (name, args) {
        let ((y, y_ty), (x, x_ty)) = (column(y)?, column(x)?);
        let number = |ty: DuckdbType| matches!(ty, DuckdbType::Signed { .. } | DuckdbType::Double);
        if !number(y_ty) || !number(x_ty) {
            return Err(unsupported(name));
        }
        return Ok((
            format!("toUInt32(countIf({y} IS NOT NULL AND {x} IS NOT NULL))"),
            DuckdbType::Unsigned { bits: 32 },
        ));
    }
    let (arg, level) = match (name, args) {
        ("median", [arg]) => (arg, None),
        ("quantile" | "quantile_disc" | "quantile_cont", [arg, q]) => (arg, Some(literal(q, log)?)),
        _ => return Err(unsupported(name)),
    };
    let (sql, ty) = column(arg)?;
    let count = format!("count({sql})");
    let (q, index) = match level
        .as_ref()
        .map(|level| (&level.constant, level.data_type))
    {
        None => (0.5, String::new()),
        Some((Some(Constant::Double(q)), _)) if (0.0..=1.0).contains(q) => (
            *q,
            format!("greatest(1, {count} - toUInt64(floor({count} - {count} * {q:?})))"),
        ),
        Some((Some(Constant::Int(integral)), _)) if (0..=1).contains(integral) => (
            *integral as f64,
            format!(
                "greatest(1, {count} - intDiv({count} * {}, 1))",
                1 - integral
            ),
        ),
        Some((Some(Constant::Decimal(integral)), DuckdbType::Decimal { scale, .. })) => {
            let scaling = 10_i128
                .checked_pow(u32::from(scale))
                .ok_or_else(|| unsupported("quantile level"))?;
            if !(0..=scaling).contains(integral) {
                return Err(unsupported("quantile level"));
            }
            (
                *integral as f64 / scaling as f64,
                format!(
                    "greatest(1, {count} - intDiv({count} * {}, {scaling}))",
                    scaling - integral
                ),
            )
        }
        _ => return Err(unsupported("quantile level")),
    };
    let q = if descending { 1.0 - q } else { q };
    let signed_zero = negative_zero(&input.values(arg, log)?);
    let continuous = matches!(name, "median" | "quantile_cont");
    let tiny = input
        .values(arg, log)?
        .iter()
        .any(|value| matches!(value, Constant::Double(n) if (n * HALF).is_subnormal()));
    if continuous && (!EXACT_WEIGHT_LEVELS.contains(&q) || tiny) {
        return Err(unsupported("inexact quantile weights"));
    }
    let numeric = matches!(ty, DuckdbType::Signed { .. } | DuckdbType::Double);
    if signed_zero || (continuous && !numeric) || (!continuous && !numeric && !orderable(&ty)) {
        return Err(unsupported(name));
    }
    let sort = if descending && !continuous {
        "arrayReverseSort"
    } else {
        "arraySort"
    };
    let sorted = format!("{sort}(groupArray({sql}))");
    if !continuous {
        let pick = format!("if({count} = 0, NULL, arrayElement({sorted}, {index}))");
        return Ok((typed(&pick, ty)?, ty));
    }
    let rank = format!("((greatest({count}, 1) - 1) * {q:?})");
    let at =
        |edge: &str| format!("toFloat64(arrayElement({sorted}, toUInt64({edge}({rank})) + 1))");
    let (lo, hi) = (at("floor"), at("ceil"));
    let t = format!("({rank} - floor({rank}))");
    let value = format!(
        "if({count} = 0, NULL, if(floor({rank}) = ceil({rank}), {lo}, {lo} * (1 - {t}) + {hi} * {t}))"
    );
    Ok((typed(&value, DuckdbType::Double)?, DuckdbType::Double))
}

/// DuckDB's string_agg, listagg and group_concat over a VARCHAR column sorted on one key, refused unless the key is the column or holds no NULL or repeated value.
fn joined_text(
    call: &Payload,
    filter: Option<&str>,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<(String, DuckdbType), Refusal> {
    let (arg, separator) = match list(call, "args") {
        [arg] => (arg, "','".to_owned()),
        [arg, separator] => match literal(separator, log)? {
            sep if matches!(sep.constant, Some(Constant::Text(_))) => (arg, sep.sql),
            _ => return Err(unsupported("separator")),
        },
        _ => return Err(unsupported("string_agg")),
    };
    let (column, ty) = column_of(arg, &input.scope, unsupported)?;
    let [entry] = list(call, "order_by") else {
        return Err(unsupported("unordered string_agg"));
    };
    let entry = understood(entry, "order_by", &["this", "desc", "nulls_first"])?;
    let (key, key_ty) = column_of(field(entry, "this"), &input.scope, unsupported)?;
    if *ty != DuckdbType::Varchar || !orderable(key_ty) {
        return Err(unsupported("string_agg"));
    }
    if key != column {
        let mut seen: Vec<String> = Vec::new();
        for value in input.values(field(entry, "this"), log)? {
            match order_value(&value)? {
                Some(k) if !seen.contains(&k) => seen.push(k),
                _ => return Err(unsupported("tied string_agg key")),
            }
        }
    }
    let mut text = format!("`src`.{}", quoted(column)?);
    if let Some(test) = filter {
        text = format!("if({test}, {text}, NULL)");
    }
    let sort = match field(entry, "desc").as_bool() {
        Some(true) => "arrayReverseSort",
        _ => "arraySort",
    };
    let pairs = format!(
        "groupArrayIf(tuple(`src`.{}, assumeNotNull({text})), {text} IS NOT NULL)",
        quoted(key)?
    );
    let sql = format!(
        "if(count({text}) = 0, NULL, arrayStringConcat(arrayMap(pair -> tupleElement(pair, 2), {sort}({pairs})), {separator}))"
    );
    Ok((typed(&sql, DuckdbType::Varchar)?, DuckdbType::Varchar))
}

/// DuckDB's list and array_agg sorted on one key, NULL elements kept, refused unless the key is the column or holds no NULL or repeated value, and over no rows, where DuckDB gives NULL and ClickHouse has no NULL array.
fn ordered_list(
    call: &Payload,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<(String, DuckdbType), Refusal> {
    let [arg] = list(call, "args") else {
        return Err(unsupported("list"));
    };
    let (column, ty) = column_of(arg, &input.scope, unsupported)?;
    let [entry] = list(call, "order_by") else {
        return Err(unsupported("unordered list"));
    };
    let entry = understood(entry, "order_by", &["this", "desc", "nulls_first"])?;
    let (key, key_ty) = column_of(field(entry, "this"), &input.scope, unsupported)?;
    if matches!(ty, DuckdbType::List(_) | DuckdbType::Struct)
        || !orderable(key_ty)
        || input.rows.is_empty()
        || flag(entry, "desc")
        || flag(entry, "nulls_first")
    {
        return Err(unsupported("list"));
    }
    if key != column {
        let mut seen: Vec<String> = Vec::new();
        for value in input.values(field(entry, "this"), log)? {
            match order_value(&value)? {
                Some(k) if !seen.contains(&k) => seen.push(k),
                _ => return Err(unsupported("tied list key")),
            }
        }
    }
    let pairs = format!(
        "groupArray(tuple(`src`.{}, `src`.{}))",
        quoted(key)?,
        quoted(column)?
    );
    let ty = DuckdbType::list_of(*ty);
    let sql = format!("arrayMap(pair -> tupleElement(pair, 2), arraySort({pairs}))");
    Ok((typed(&sql, ty)?, ty))
}

/// Which rows an arg_min or arg_max variant reads: rows with both values, rows with a value, or every row with NULL values ranked last.
#[derive(Clone, Copy)]
enum Ties {
    Plain,
    NullArgs,
    NullValues,
}

/// A value's ordering key, equal exactly where DuckDB compares the values equal; `None` for NULL.
fn order_value(value: &Constant) -> Result<Option<String>, Refusal> {
    Ok(Some(match value {
        Constant::Null => return Ok(None),
        Constant::Int(n) | Constant::Decimal(n) => n.to_string(),
        Constant::Double(n) if *n == DOUBLE_ZERO => "0".to_owned(),
        Constant::Double(n) => n.to_string(),
        Constant::Bool(b) => b.to_string(),
        Constant::Text(s) => s.clone(),
        Constant::Temporal(text) => naive_instant(temporal_text(text)?)
            .ok_or_else(|| unsupported("arg value"))?
            .to_string(),
        _ => return Err(unsupported("arg value")),
    }))
}

/// DuckDB's arg_min and arg_max variants, refused when rows the variant reads tie on the value with different arguments, since either engine may pick either row.
fn arg_extreme(
    name: &str,
    (arg, val): (&Value, &Value),
    input: &Input,
    log: &ProvenanceLog,
) -> Result<(String, DuckdbType), Refusal> {
    let (func, variant) = match name {
        "arg_max" => ("argMax", Ties::Plain),
        "arg_min" => ("argMin", Ties::Plain),
        "arg_max_null" => ("argMax", Ties::NullArgs),
        "arg_min_null" => ("argMin", Ties::NullArgs),
        "arg_max_nulls_last" => ("argMax", Ties::NullValues),
        "arg_min_nulls_last" => ("argMin", Ties::NullValues),
        _ => return Err(unsupported(name)),
    };
    let (a, a_ty) = column_of(arg, &input.scope, unsupported)?;
    let (v, v_ty) = column_of(val, &input.scope, unsupported)?;
    let scalar = |ty: &DuckdbType| {
        matches!(
            ty,
            DuckdbType::Signed { .. }
                | DuckdbType::Double
                | DuckdbType::Decimal { .. }
                | DuckdbType::Boolean
                | DuckdbType::Varchar
                | DuckdbType::Date
                | DuckdbType::Timestamp
        )
    };
    if !scalar(a_ty) || !scalar(v_ty) {
        return Err(unsupported(name));
    }
    let mut read: Vec<(Constant, Option<String>)> = Vec::new();
    for (a_value, v_value) in input
        .values(arg, log)?
        .into_iter()
        .zip(input.values(val, log)?)
    {
        let key = order_value(&v_value)?;
        let skipped = match variant {
            Ties::Plain => a_value == Constant::Null || key.is_none(),
            Ties::NullArgs => key.is_none(),
            Ties::NullValues => false,
        };
        if skipped {
            continue;
        }
        if read.iter().any(|(seen, k)| *k == key && *seen != a_value) {
            return Err(unsupported("tied arg"));
        }
        read.push((a_value, key));
    }
    let (a, v) = (
        format!("`src`.{}", quoted(a)?),
        format!("`src`.{}", quoted(v)?),
    );
    let sql = match variant {
        Ties::Plain => format!("{func}({a}, {v})"),
        Ties::NullArgs => {
            format!("if(count({v}) = 0, NULL, tupleElement({func}(tuple({a}), {v}), 1))")
        }
        Ties::NullValues => {
            let rank = if name.starts_with("arg_max") {
                "IS NOT NULL"
            } else {
                "IS NULL"
            };
            format!(
                "if(count() = 0, NULL, tupleElement({func}(tuple({a}), tuple({v} {rank}, {v})), 1))"
            )
        }
    };
    Ok((typed(&sql, *a_ty)?, *a_ty))
}

/// Where a ROWS frame bound sits: the partition's first row, a signed offset from the current row, or its last row.
#[derive(Clone, Copy, PartialEq, PartialOrd)]
enum Edge {
    First,
    Offset(i64),
    Last,
}

/// A ROWS frame bound's SQL and position.
fn frame_bound(bound: &Value, log: &ProvenanceLog) -> Result<(String, Edge), Refusal> {
    let offset = |node: &Value| match literal(node, log)?.constant {
        Some(Constant::Int(n)) => match i64::try_from(n) {
            Ok(n) if n >= 0 => Ok(n),
            _ => Err(unsupported("window frame")),
        },
        _ => Err(unsupported("window frame")),
    };
    Ok(match bound {
        Value::String(text) if text == CURRENT_ROW_BOUND => {
            ("CURRENT ROW".to_owned(), Edge::Offset(0))
        }
        Value::String(text) if text == UNBOUNDED_PRECEDING => {
            ("UNBOUNDED PRECEDING".to_owned(), Edge::First)
        }
        Value::String(text) if text == UNBOUNDED_FOLLOWING => {
            ("UNBOUNDED FOLLOWING".to_owned(), Edge::Last)
        }
        _ if bound.get("Preceding").is_some() => {
            let n = offset(&bound["Preceding"])?;
            (format!("{n} PRECEDING"), Edge::Offset(-n))
        }
        _ if bound.get("Following").is_some() => {
            let n = offset(&bound["Following"])?;
            (format!("{n} FOLLOWING"), Edge::Offset(n))
        }
        _ => return Err(unsupported("window frame")),
    })
}

/// A ROWS frame over a unique order, refused when it starts after it ends, which ClickHouse rejects and DuckDB reads as empty.
fn frame(frame: &Value, log: &ProvenanceLog) -> Result<String, Refusal> {
    let frame = understood(
        frame,
        "frame",
        &[
            "kind",
            "start",
            "end",
            "kind_text",
            "start_side_text",
            "end_side_text",
        ],
    )?;
    if !matches!(field(frame, "kind").as_str(), Some("Rows")) {
        return Err(unsupported("window frame"));
    }
    let end = match field(frame, "end") {
        Value::Null => Value::String(CURRENT_ROW_BOUND.to_owned()),
        end => end.clone(),
    };
    let (start, from) = frame_bound(field(frame, "start"), log)?;
    let (end, to) = frame_bound(&end, log)?;
    if from == Edge::Last || to == Edge::First || from > to {
        return Err(unsupported("window frame"));
    }
    Ok(format!("ROWS BETWEEN {start} AND {end}"))
}

pub(crate) fn window(
    payload: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<(String, DuckdbType), Refusal> {
    let _rule = log.rule(WINDOW_RULE);
    let scope = &input.scope;
    let node = understood(payload, "window_function", &["this", "over"])?;
    let spec = understood(
        field(node, "over"),
        "over",
        &["partition_by", "order_by", "frame"],
    )?;
    let mut parts: Vec<String> = Vec::new();
    let mut partition: Vec<String> = Vec::new();
    for col in list(spec, "partition_by") {
        let (name, _) = column_of(col, scope, unsupported)?;
        partition.push(format!("`src`.{}", quoted(name)?));
    }
    if !partition.is_empty() {
        parts.push(format!("PARTITION BY {}", partition.join(", ")));
    }
    let order = list(spec, "order_by");
    let mut unique = false;
    if !order.is_empty() {
        let mut keys: Vec<String> = Vec::new();
        for entry in order {
            let (name, sql) = order_key(entry, scope)?;
            unique |= scope.distinct.contains(&name);
            keys.push(sql);
        }
        parts.push(format!("ORDER BY {}", keys.join(", ")));
    }
    let this = field(node, "this");
    let Some((kind @ ("function" | "aggregate_function"), call)) = node_kind(this) else {
        return Err(unsupported("window"));
    };
    let call = understood(call, kind, &["name", "args", "set_quantifier"])?;
    let name = field(call, "name")
        .as_str()
        .unwrap_or_default()
        .to_ascii_lowercase();
    let args = list(call, "args");
    let plain = matches!(field(call, "set_quantifier").as_str(), Some("none"));
    let spec_frame = field(spec, "frame");
    if matches!(name.as_str(), "row_number" | "rank" | "dense_rank") {
        if order.is_empty()
            || (matches!(name.as_str(), "row_number") && !unique)
            || !spec_frame.is_null()
            || !args.is_empty()
            || !plain
        {
            return Err(unsupported("window rank"));
        }
        return Ok((
            format!("toInt64({name}() OVER ({}))", parts.join(" ")),
            DuckdbType::BIGINT,
        ));
    }
    if matches!(name.as_str(), "cume_dist" | "percent_rank" | "ntile") {
        let buckets = match (name.as_str(), args) {
            ("ntile", [n]) => match literal(n, log)?.constant {
                Some(Constant::Int(n)) if (1..=i128::from(i32::MAX)).contains(&n) => n.to_string(),
                _ => return Err(unsupported(&name)),
            },
            ("cume_dist" | "percent_rank", []) => String::new(),
            _ => return Err(unsupported(&name)),
        };
        if order.is_empty() || !spec_frame.is_null() || !plain || (!buckets.is_empty() && !unique) {
            return Err(unsupported(&name));
        }
        let sql = format!("{name}({buckets}) OVER ({})", parts.join(" "));
        return Ok(if buckets.is_empty() {
            (format!("toFloat64({sql})"), DuckdbType::Double)
        } else {
            (format!("toInt64({sql})"), DuckdbType::BIGINT)
        });
    }
    if !spec_frame.is_null() {
        if !unique {
            return Err(unsupported("window frame"));
        }
        parts.push(frame(spec_frame, log)?);
    } else if !order.is_empty() && !unique {
        return Err(unsupported("window order"));
    }
    if matches!(name.as_str(), "lag" | "lead") {
        if !plain || !spec_frame.is_null() || order.is_empty() {
            return Err(unsupported(&name));
        }
        return shifted_value((&name, args), &parts, input, log);
    }
    if matches!(name.as_str(), "first_value" | "last_value" | "nth_value") {
        let (column, ty) = match args {
            [arg] | [arg, _] if plain => column_of(arg, scope, unsupported)?,
            _ => return Err(unsupported(&name)),
        };
        let column = format!("`src`.{}", quoted(column)?);
        let call = match (name.as_str(), args) {
            ("nth_value", [_, n]) => match literal(n, log)?.constant {
                Some(Constant::Int(n)) if (1..=i128::from(i32::MAX)).contains(&n) => {
                    format!("nth_value({column}, {n})")
                }
                _ => return Err(unsupported(&name)),
            },
            ("first_value" | "last_value", [_]) => format!("{name}_respect_nulls({column})"),
            _ => return Err(unsupported(&name)),
        };
        let sql = format!("{call} OVER ({})", parts.join(" "));
        return Ok((typed(&sql, *ty)?, *ty));
    }
    aggregate(this, input, log, &format!(" OVER ({})", parts.join(" ")))
}

/// DuckDB's lag or lead with a literal offset and default, read over the whole partition as lagInFrame and leadInFrame need.
fn shifted_value(
    (name, args): (&str, &[Value]),
    parts: &[String],
    input: &Input,
    log: &ProvenanceLog,
) -> Result<(String, DuckdbType), Refusal> {
    let (arg, offset, default) = match args {
        [arg] => (arg, None, None),
        [arg, n] => (arg, Some(n), None),
        [arg, n, d] => (arg, Some(n), Some(d)),
        _ => return Err(unsupported(name)),
    };
    let (column, ty) = column_of(arg, &input.scope, unsupported)?;
    let mut extra = String::new();
    if let Some(n) = offset {
        match literal(n, log)?.constant {
            Some(Constant::Int(n)) if (0..=i128::from(i32::MAX)).contains(&n) => {
                extra.push_str(&format!(", {n}"));
            }
            _ => return Err(unsupported(name)),
        }
    }
    if let Some(default) = default {
        let value = literal(default, log)?;
        let fits = match (&value.constant, value.data_type, *ty) {
            (Some(Constant::Null), _, _) => true,
            (_, from, to) if from == to => true,
            (Some(Constant::Int(n)), DuckdbType::Signed { .. }, DuckdbType::Signed { bits }) => {
                let limit = 1_i128 << (bits - 1);
                (-limit..limit).contains(n)
            }
            _ => false,
        };
        if !fits {
            return Err(unsupported(name));
        }
        extra.push_str(&format!(", {}", typed(&value.sql, *ty)?));
    }
    let func = if matches!(name, "lag") {
        "lagInFrame"
    } else {
        "leadInFrame"
    };
    let sql = format!(
        "{func}(`src`.{}{extra}) OVER ({} ROWS BETWEEN UNBOUNDED PRECEDING AND UNBOUNDED FOLLOWING)",
        quoted(column)?,
        parts.join(" ")
    );
    Ok((typed(&sql, *ty)?, *ty))
}
