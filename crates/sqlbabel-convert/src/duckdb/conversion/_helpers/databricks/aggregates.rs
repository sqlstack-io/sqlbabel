//! Grouped reductions and windows over typed inline rows.

use std::collections::BTreeSet;

use serde_json::Value;
use sqlbabel_blocks::steps::constants::STEP_CALL;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_policy::policy::constants::{
    APPROXIMATE_RESULT, SIGNED_INTEGER_RESULT, UNORDERED_PICK,
};

use crate::duckdb::conversion::_helpers::databricks::bits::bit_projection;
use crate::duckdb::conversion::_helpers::databricks::casts::{mixed_extreme, text_projection};
use crate::duckdb::conversion::_helpers::databricks::centered::centered;
use crate::duckdb::conversion::_helpers::databricks::collections::zipped;
use crate::duckdb::conversion::_helpers::databricks::expressions::{
    bound_column, expression, name as identifier,
};
use crate::duckdb::conversion::_helpers::databricks::functions::scalar;
use crate::duckdb::conversion::_helpers::databricks::geometry::point_projection;
use crate::duckdb::conversion::_helpers::databricks::grouped::{
    exact_integer_sum, filtered_sum, group_median, ordered_list, reduction, render_quantile,
    within_group,
};
use crate::duckdb::conversion::_helpers::databricks::inline_text::enum_projection;
use crate::duckdb::conversion::_helpers::databricks::lists::element_type;
use crate::duckdb::conversion::_helpers::databricks::maps::map_projection;
use crate::duckdb::conversion::_helpers::databricks::moments::{
    matches_formula, paired, unique_choice,
};
use crate::duckdb::conversion::_helpers::databricks::ordering::{
    event_count, guarded_median, guarded_mode,
};
use crate::duckdb::conversion::_helpers::databricks::query::order_term;
use crate::duckdb::conversion::_helpers::databricks::sketches::percentile;
use crate::duckdb::conversion::_helpers::databricks::spatial::shape_projection;
use crate::duckdb::conversion::_helpers::databricks::step_calls::{aggregate_call, step_call};
use crate::duckdb::conversion::_helpers::databricks::unions::union_projection;
use crate::duckdb::conversion::_helpers::databricks::variants::variant_projection;
use crate::duckdb::conversion::_helpers::expressions::casts::target_type;
use crate::duckdb::conversion::_helpers::support::tree::{
    Payload, field, flag, list, node_kind, outside, refused, understood,
};
use crate::duckdb::conversion::constants::{
    AGGREGATE_RULE, CAST_RULE, MAX_DECIMAL_PRECISION, WINDOW_RULE,
};
use crate::duckdb::conversion::models::{DatabricksInput as Input, DuckdbType};

/// Keep estimates and unordered choices out of downstream expressions.
pub(super) fn direct_aggregate(
    node: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<Option<(String, DuckdbType)>, Refusal> {
    let Ok((op, [arg, rest @ ..])) = scalar(&node["function"]) else {
        return Ok(None);
    };
    if matches!(op.as_str(), "regr_count")
        && input.generated.is_none()
        && let [other] = rest
    {
        let (y, left) = bound_column(&arg["column"], input)?;
        let (x, right) = bound_column(&other["column"], input)?;
        if ![left, right]
            .iter()
            .all(|ty| matches!(ty, DuckdbType::Double | DuckdbType::Signed { .. }))
            || !input
                .numeric_values
                .iter()
                .any(|(key, rows)| *key == y && rows.len() <= u32::MAX as usize)
        {
            return Ok(None);
        }
        let _rule = log.rule(AGGREGATE_RULE);
        log.divergence(SIGNED_INTEGER_RESULT, "fn:regr_count");
        return Ok(Some((format!("COUNT(`{y}`, `{x}`)"), DuckdbType::BIGINT)));
    }
    let pick = match (op.as_str(), rest) {
        ("first" | "arbitrary", []) => Some(("FIRST", false)),
        ("last", []) => Some(("LAST", false)),
        ("any_value", []) => Some(("FIRST", true)),
        _ => None,
    };
    if let Some((function, skip_null)) = pick {
        let (key, ty) = bound_column(&arg["column"], input)?;
        if !matches!(
            ty,
            DuckdbType::Signed { .. } | DuckdbType::Varchar | DuckdbType::Boolean
        ) {
            return Ok(None);
        }
        let _rule = log.rule(AGGREGATE_RULE);
        log.divergence(UNORDERED_PICK, &format!("fn:{op}"));
        return Ok(Some((format!("{function}(`{key}`, {skip_null})"), ty)));
    }
    if !matches!(
        op.as_str(),
        "approx_count_distinct" | "list_approx_count_distinct" | "approx_quantile" | "approx_top_k"
    ) {
        return Ok(None);
    }
    let (key, ty) = bound_column(&arg["column"], input)?;
    let invalid = || {
        outside(
            "aggregate",
            format!("{op} requires integer inputs and a constant percentile for quantiles"),
        )
    };
    let result = match (op.as_str(), rest) {
        ("approx_top_k", [k]) if ty == DuckdbType::INTEGER => {
            let literal = understood(&k["literal"], "literal", &["literal_type", "value"])?;
            let raw = field(literal, "value").as_str().ok_or_else(invalid)?;
            if !matches!(field(literal, "literal_type").as_str(), Some("number"))
                || !raw.parse::<u32>().is_ok_and(|n| (1..=10_000).contains(&n))
            {
                return Err(outside(
                    "aggregate",
                    "expected a top-k size from 1 to 10000".to_owned(),
                ));
            }
            (
                format!(
                    "IF(COUNT(`{key}`) = 0, NULL, TRANSFORM(APPROX_TOP_K(`{key}`, {raw}) FILTER (WHERE `{key}` IS NOT NULL), entry -> entry.item))"
                ),
                DuckdbType::list_of(ty),
            )
        }
        ("approx_count_distinct", []) if matches!(ty, DuckdbType::Signed { .. }) => (
            format!("APPROX_COUNT_DISTINCT(`{key}`)"),
            DuckdbType::BIGINT,
        ),
        ("list_approx_count_distinct", [])
            if matches!(element_type(ty)?, DuckdbType::Signed { .. }) =>
        {
            (
                format!("CAST(ARRAY_SIZE(ARRAY_DISTINCT(ARRAY_COMPACT(`{key}`))) AS BIGINT)"),
                DuckdbType::BIGINT,
            )
        }
        ("approx_quantile", [q]) if ty == DuckdbType::INTEGER => {
            let literal = understood(&q["literal"], "literal", &["literal_type", "value"])?;
            let raw = field(literal, "value").as_str().ok_or_else(invalid)?;
            if !matches!(field(literal, "literal_type").as_str(), Some("number"))
                || !raw.parse::<f64>().is_ok_and(|q| (0.0..=1.0).contains(&q))
            {
                return Err(invalid());
            }
            (
                format!("PERCENTILE_APPROX(`{key}`, CAST('{raw}' AS DOUBLE))"),
                ty,
            )
        }
        _ => return Err(invalid()),
    };
    let _rule = log.rule(AGGREGATE_RULE);
    log.divergence(APPROXIMATE_RESULT, &format!("fn:{op}"));
    Ok(Some(result))
}

fn distinct(node: &Value, index: usize, ty: DuckdbType) -> bool {
    let decimal = match ty {
        DuckdbType::Signed { .. } | DuckdbType::Varchar => false,
        DuckdbType::Decimal { scale: 0, .. } => true,
        _ => return false,
    };
    let mut seen: BTreeSet<i128> = BTreeSet::new();
    let mut strings: BTreeSet<Option<&str>> = BTreeSet::new();
    let mut remaining: Vec<&Value> = vec![node];
    while let Some(row) = remaining.pop() {
        if let Some(union) = row.get("union") {
            remaining.extend([&union["left"], &union["right"]]);
            continue;
        }
        let value = &row["select"]["expressions"][index]["alias"]["this"];
        if ty == DuckdbType::Varchar {
            let text = if value["cast"]["this"].get("null").is_some() {
                None
            } else if matches!(value["literal"]["literal_type"].as_str(), Some("string")) {
                value["literal"]["value"].as_str()
            } else {
                return false;
            };
            if !strings.insert(text) {
                return false;
            }
            continue;
        }
        let negative = decimal && value.get("neg").is_some();
        let value = if negative {
            &value["neg"]["this"]
        } else {
            value
        };
        let cell = if decimal {
            &value["cast"]["this"]["literal"]
        } else {
            &value["literal"]
        };
        let Ok(value) = cell["value"].as_str().unwrap_or_default().parse::<i64>() else {
            return false;
        };
        let value = if negative {
            -i128::from(value)
        } else {
            i128::from(value)
        };
        if !matches!(cell["literal_type"].as_str(), Some("number")) || !seen.insert(value) {
            return false;
        }
    }
    true
}

pub(super) fn distinct_keys(node: &Value, input: &Input) -> Vec<String> {
    let mut keys: Vec<String> = Vec::new();
    for (index, (name, ty)) in input.columns.iter().enumerate() {
        if distinct(node, index, *ty) {
            keys.push(name.clone());
        }
    }
    keys
}

pub(super) fn key(item: &Value, input: &Input) -> Result<String, Refusal> {
    if let Some((kind @ ("cube" | "rollup"), payload)) = node_kind(item) {
        let fields = understood(payload, kind, &["expressions"])?;
        let args = list(fields, "expressions");
        if matches!(args, [_] | [_, _]) && args.iter().all(|arg| arg.get("column").is_some()) {
            let columns = args
                .iter()
                .map(|arg| key(arg, input))
                .collect::<Result<Vec<_>, _>>()?;
            if columns.iter().collect::<BTreeSet<_>>().len() == columns.len() {
                return Ok(format!(
                    "{}({})",
                    kind.to_ascii_uppercase(),
                    columns.join(", ")
                ));
            }
        }
    }
    if item.get("column").is_none() {
        let written = match node_kind(item) {
            Some(("literal", _)) => "a select-list position".to_owned(),
            Some((kind, _)) => format!("a {kind} expression"),
            None => "an expression".to_owned(),
        };
        return Err(outside(
            "group_by",
            format!("grouping and ordering keys must name a column, not {written}"),
        ));
    }
    let (name, ty) = bound_column(&item["column"], input)?;
    if input.infinite.contains(&name) || matches!(ty, DuckdbType::Interval | DuckdbType::Double) {
        return Err(outside(
            "column",
            "unsupported grouping or ordering key".to_owned(),
        ));
    }
    Ok(format!("`{name}`"))
}

pub(super) fn grouping(
    node: &Value,
    items: &[Value],
    input: &Input,
    log: &ProvenanceLog,
) -> Result<String, Refusal> {
    let group = understood(node, "group_by", &["expressions", "all"])?;
    let invalid = || {
        outside(
            "group_by",
            "expected grouping columns or simple grouping sets".to_owned(),
        )
    };
    let keys = list(group, "expressions");
    if flag(group, "all") {
        let mut columns: Vec<String> = Vec::new();
        for item in items {
            if item.get("column").is_some() {
                columns.push(key(item, input)?);
            } else if !matches!(scalar(&item["alias"]["this"]["function"]), Ok((op, _)) if op == "count")
            {
                return Err(invalid());
            }
        }
        if !keys.is_empty() || columns.is_empty() {
            return Err(invalid());
        }
        return Ok(columns.join(", "));
    }
    if let [item] = keys
        && let Some(sets) = item.get("grouping_sets")
    {
        let fields = understood(sets, "grouping_sets", &["expressions"])?;
        let mut groups: Vec<String> = Vec::new();
        for set in list(fields, "expressions") {
            if let Some(tuple) = set.get("tuple") {
                understood(tuple, "tuple", &[])?;
                groups.push("()".to_owned());
                continue;
            }
            let paren = understood(&set["paren"], "paren", &["this"])?;
            let term = field(paren, "this");
            if !term["column"]["table"].is_null() {
                groups.push(format!("({})", key(term, input)?));
                continue;
            }
            let fields = understood(&term["column"], "column", &["name"])?;
            let alias = identifier(field(fields, "name"))?;
            let value = if input
                .columns
                .iter()
                .any(|(k, _)| k.eq_ignore_ascii_case(&alias))
            {
                key(term, input)?
            } else {
                let item = items
                    .iter()
                    .find(|x| x["alias"]["alias"]["name"].as_str() == Some(&alias))
                    .ok_or_else(invalid)?;
                let predicate = &item["alias"]["this"];
                if !matches!(node_kind(predicate), Some(("gt" | "lt" | "eq", p)) if p["left"].get("column").is_some() && p["right"].get("literal").is_some())
                {
                    return Err(invalid());
                }
                expression(predicate, input, log)?.0
            };
            groups.push(format!("({value})"));
        }
        if groups.is_empty() {
            return Err(invalid());
        }
        return Ok(format!("GROUPING SETS ({})", groups.join(", ")));
    }
    if keys.is_empty() {
        return Err(invalid());
    }
    Ok(keys
        .iter()
        .map(|item| key(item, input))
        .collect::<Result<Vec<_>, _>>()?
        .join(", "))
}

fn distinct_aggregate(
    call: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<(String, DuckdbType), Refusal> {
    let fields = understood(
        call,
        "aggregate_function",
        &["name", "args", "set_quantifier"],
    )?;
    if let [arg] = list(fields, "args") {
        if fields["name"]
            .as_str()
            .is_some_and(|name| name.eq_ignore_ascii_case("median"))
        {
            return group_median(arg, true, input);
        }
        if arg.get("column").is_none() {
            let (sql, ty) = expression(arg, input, log)?;
            if matches!(
                ty,
                DuckdbType::Signed { .. }
                    | DuckdbType::Varchar
                    | DuckdbType::Decimal { .. }
                    | DuckdbType::Boolean
            ) {
                return Ok((format!("COUNT(DISTINCT {sql})"), DuckdbType::BIGINT));
            }
        }
        let (item, ty) = bound_column(&arg["column"], input)?;
        if matches!(
            ty,
            DuckdbType::Signed { .. }
                | DuckdbType::Varchar
                | DuckdbType::Double
                | DuckdbType::Decimal { .. }
                | DuckdbType::Boolean
                | DuckdbType::Date
                | DuckdbType::Timestamp
                | DuckdbType::TimestampTz
        ) && !input.infinite.contains(&item)
        {
            return Ok((format!("COUNT(DISTINCT `{item}`)"), DuckdbType::BIGINT));
        }
    }
    Err(outside(
        "aggregate",
        "expected a distinct scalar column".to_owned(),
    ))
}

/// The first argument supplies the high bit, even when keys repeat or change order.
pub(super) fn grouping_mask(
    node: &Value,
    input: &Input,
) -> Result<Option<(String, DuckdbType)>, Refusal> {
    if !input.grouped {
        return Ok(None);
    }
    let Some(cast) = node.get("cast") else {
        return Ok(None);
    };
    let Ok((op, args)) = scalar(&cast["this"]["function"]) else {
        return Ok(None);
    };
    if !matches!(op.as_str(), "grouping_id" | "grouping") {
        return Ok(None);
    }
    understood(cast, "cast", &["this", "to"])?;
    let invalid = || {
        outside(
            "grouping_id",
            "expected grouping columns and a decimal wide enough for the mask".to_owned(),
        )
    };
    let target @ DuckdbType::Decimal {
        precision,
        scale: 0,
    } = target_type(&cast["to"])?
    else {
        return Err(invalid());
    };
    if args.is_empty()
        || args.len() >= i64::BITS as usize
        || ((1_u64 << args.len()) - 1).to_string().len() > usize::from(precision)
        || !args.iter().all(|arg| arg.get("column").is_some())
    {
        return Err(invalid());
    }
    let mut bits: Vec<String> = Vec::new();
    for (index, arg) in args.iter().enumerate() {
        let weight = 1_u64 << (args.len() - index - 1);
        let (name, _) = bound_column(&arg["column"], input)?;
        if !input.subtotal_keys.contains(&name) {
            return Err(invalid());
        }
        let column = key(arg, input)?;
        bits.push(format!("GROUPING({column}) * {weight}L"));
    }
    Ok(Some((
        format!("CAST({} AS DECIMAL({precision},0))", bits.join(" + ")),
        target,
    )))
}

pub(super) fn projection(
    node: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<(String, DuckdbType), Refusal> {
    if log.step_calls() && node.get("paren").is_some() && super::expressions::contains_window(node)
    {
        return expression(node, input, log);
    }
    if let Ok((name, args)) = scalar(&node["function"])
        && matches!(name.as_str(), "list_zip")
    {
        return zipped(args, input, log);
    }
    if let Some(sql) = percentile(node, input, log)? {
        return Ok((sql, DuckdbType::Double));
    }
    if let Some(sql) = event_count(node, input, log)? {
        return Ok((
            sql,
            DuckdbType::Decimal {
                precision: 18,
                scale: 0,
            },
        ));
    }
    if let Some(result) = bit_projection(node, input, log)? {
        return Ok(result);
    }
    if let Some(result) = enum_projection(node, input, log)? {
        if matches!(result.1, DuckdbType::Unsigned { .. }) {
            return Err(outside(
                "enum_code",
                "Databricks has no UTINYINT; project the code as SMALLINT".to_owned(),
            ));
        }
        return Ok(result);
    }
    let signed = matches!(node["cast"]["to"]["data_type"].as_str(), Some("big_int"));
    let inner = if signed { &node["cast"]["this"] } else { node };
    for project in [map_projection, variant_projection] {
        if let Some((sql, ty)) = project(inner, input, log)? {
            if matches!(ty, DuckdbType::Unsigned { bits: 64 }) {
                if !signed {
                    return Err(outside(
                        "cast",
                        "Databricks has no UBIGINT; project the count as BIGINT".to_owned(),
                    ));
                }
                understood(&node["cast"], "cast", &["this", "to"])?;
                return Ok((sql, DuckdbType::BIGINT));
            }
            if !signed {
                return Ok((sql, ty));
            }
        }
    }
    for project in [
        union_projection,
        point_projection,
        shape_projection,
        mixed_extreme,
        guarded_median,
        guarded_mode,
        centered,
        unique_choice,
    ] {
        if let Some(result) = project(node, input, log)? {
            return Ok(result);
        }
    }
    if let Some(sql) = paired(node, input, log)? {
        return Ok((sql, DuckdbType::Double));
    }
    if let Some(cast) = node.get("cast").or_else(|| node.get("try_cast"))
        && let Some(result) = text_projection(cast, node.get("try_cast").is_some(), input, log)?
    {
        return Ok(result);
    }
    if let Some(call) = node.get("function")
        && call["name"]
            .as_str()
            .is_some_and(|s| s.eq_ignore_ascii_case("try"))
        && let (_, [arg]) = scalar(call)?
        && let Some(cast) = arg.get("cast")
        && let Some(result) = text_projection(cast, true, input, log)?
    {
        return Ok(result);
    }
    if let Some(window) = node.get("window_function") {
        let _rule = log.rule(WINDOW_RULE);
        return analytic(window, input, log);
    }
    if let Some(cast) = node.get("cast")
        && let Some(call) = cast["this"].get("function")
        && call["name"]
            .as_str()
            .is_some_and(|op| op.eq_ignore_ascii_case("quantile_disc"))
        && let Ok(target @ DuckdbType::Decimal { .. }) = target_type(&cast["to"])
    {
        let _cast = log.rule(CAST_RULE);
        understood(cast, "cast", &["this", "to"])?;
        let result = aggregate_projection(&cast["this"], input, log)?;
        if result.1 == target {
            return Ok(result);
        }
    }
    if node["cast"]["this"].get("window_function").is_some() {
        return decimal_window(&node["cast"], input, log);
    }
    if !input.grouped
        && let Some(paren) = node.get("paren")
        && let Some(eq) = paren["this"].get("eq")
        && let Some(window) = eq["left"].get("window_function")
        && let Ok((op, [arg])) = scalar(&window["this"]["function"])
        && matches!(op.as_str(), "sum")
        && let Some(cast) = arg.get("cast")
        && target_type(&cast["to"])? == DuckdbType::Boolean
        && let (key, DuckdbType::Boolean) = bound_column(&cast["this"]["column"], input)?
        && matches!(
            eq["right"]["literal"]["literal_type"].as_str(),
            Some("number")
        )
        && matches!(eq["right"]["literal"]["value"].as_str(), Some("1"))
    {
        let _rule = log.rule(WINDOW_RULE);
        understood(paren, "paren", &["this"])?;
        understood(eq, "eq", &["left", "right"])?;
        understood(cast, "cast", &["this", "to"])?;
        let over = full_partition(window, input)?;
        return Ok((
            format!("(SUM(CAST(`{key}` AS BIGINT)) {over} = 1L)"),
            DuckdbType::Boolean,
        ));
    }
    if let Some(mask) = grouping_mask(node, input)? {
        let _cast = log.rule(CAST_RULE);
        let _aggregate = log.rule(AGGREGATE_RULE);
        return Ok(mask);
    }
    if input.grouped
        && let Some(cast) = node.get("cast")
        && let Ok((op, [arg])) = scalar(&cast["this"]["function"])
        && matches!(op.as_str(), "sum")
        && let Ok(
            target @ DuckdbType::Decimal {
                precision,
                scale: 0,
            },
        ) = target_type(&cast["to"])
        && let Ok((name, ty)) = bound_column(&arg["column"], input)
        && precision == MAX_DECIMAL_PRECISION
        && ty == target
        && input.int_decimals.contains(&name)
        && bounded_count(input, precision / 2)
    {
        let _cast = log.rule(CAST_RULE);
        let _aggregate = log.rule(AGGREGATE_RULE);
        understood(cast, "cast", &["this", "to"])?;
        return Ok((format!("SUM(`{name}`)"), target));
    }
    if let Some(cast) = node.get("cast")
        && let Some(("function" | "aggregate_function", call)) = node_kind(&cast["this"])
        && call["name"]
            .as_str()
            .is_some_and(|op| op.eq_ignore_ascii_case("count"))
        && let Ok(
            target @ DuckdbType::Decimal {
                precision,
                scale: 0,
            },
        ) = target_type(&cast["to"])
        && input.infinite.is_empty()
        && bounded_count(input, precision)
    {
        let _cast = log.rule(CAST_RULE);
        understood(cast, "cast", &["this", "to"])?;
        let (sql, DuckdbType::BIGINT) = aggregate_projection(&cast["this"], input, log)? else {
            return Err(outside("cast", "expected a count".to_owned()));
        };
        return Ok((format!("CAST({sql} AS DECIMAL({precision},0))"), target));
    }
    aggregate_projection(node, input, log)
}

fn aggregate_projection(
    node: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<(String, DuckdbType), Refusal> {
    use DuckdbType::{Boolean, Double, Interval, Signed};
    if let Some(call) = node["function"].as_object()
        && call.get("name").and_then(Value::as_str) == Some(STEP_CALL)
        && log.step_calls()
        && aggregate_call(list(call, "args"))
    {
        return step_call(list(call, "args"), Some(""), input, log);
    }
    if let Some(value) = node["paren"]["this"]["case"]["whens"][0][1]["literal"]["value"].as_str()
        && matches_formula(
            node,
            &format!(
                "(CASE WHEN count(*) >= 0 THEN '{}' END)",
                value.replace('\'', "''")
            ),
        )?
    {
        let _rule = log.rule(AGGREGATE_RULE);
        let (literal, ty) = expression(&node["paren"]["this"]["case"]["whens"][0][1], input, log)?;
        return Ok((format!("CASE WHEN COUNT(*) >= 0 THEN {literal} END"), ty));
    }
    if let Some(call) = node.get("within_group") {
        let _rule = log.rule(AGGREGATE_RULE);
        return within_group(call, input);
    }
    if let Some(call) = node.get("aggregate_function") {
        let _rule = log.rule(AGGREGATE_RULE);
        let op = call["name"].as_str().unwrap_or_default();
        if op.eq_ignore_ascii_case("sum") && !call["filter"].is_null() {
            return filtered_sum(call, input, log);
        }
        if (op.eq_ignore_ascii_case("count") || op.eq_ignore_ascii_case("median"))
            && matches!(call["set_quantifier"].as_str(), Some("distinct"))
        {
            return distinct_aggregate(call, input, log);
        }
        return ordered_list(call, input);
    }
    let Some(call) = node.get("function") else {
        return expression(node, input, log);
    };
    let name = call["name"]
        .as_str()
        .unwrap_or_default()
        .to_ascii_uppercase();
    let reason = match name.as_str() {
        "APPROX_COUNT_DISTINCT" | "LIST_APPROX_COUNT_DISTINCT" => {
            Some("HyperLogLog register precision and hashing differ between engines")
        }
        "APPROX_QUANTILE" => {
            Some("Databricks percentile sketches do not preserve DuckDB t-digest estimates")
        }
        "APPROX_TOP_K" => Some("frequency sketch eviction and tie order are engine-specific"),
        _ => None,
    };
    if let Some(reason) = reason {
        return Err(outside("aggregate", format!("{name}: {reason}")));
    }
    if let Some(result) = reduction(&name, call, input, log)? {
        return Ok(result);
    }
    if !matches!(
        name.as_str(),
        "COUNT" | "MIN" | "MAX" | "BIT_AND" | "BIT_OR" | "BIT_XOR" | "BOOL_AND" | "BOOL_OR"
    ) {
        return expression(node, input, log);
    }
    let _rule = log.rule(AGGREGATE_RULE);
    let fields = understood(call, "function", &["name", "args", "set_quantifier"])?;
    let invalid = || outside("aggregate", format!("unsupported arguments to {name}"));
    let [arg] = list(fields, "args") else {
        return Err(invalid());
    };
    if !matches!(field(fields, "set_quantifier").as_str(), Some("none")) {
        return Err(invalid());
    }
    if matches!(name.as_str(), "COUNT")
        && let Some(star) = arg.get("star")
    {
        understood(star, "star", &[])?;
        return Ok(("COUNT(*)".to_owned(), DuckdbType::BIGINT));
    }
    let (sql, ty) = expression(arg, input, log)?;
    let result = match (name.as_str(), ty) {
        ("COUNT", _) => DuckdbType::BIGINT,
        ("MIN" | "MAX", _) if !matches!(ty, Double | Interval) => ty,
        ("BIT_AND" | "BIT_OR" | "BIT_XOR", Signed { .. }) | ("BOOL_AND" | "BOOL_OR", Boolean) => ty,
        _ => return Err(invalid()),
    };
    Ok((format!("{name}({sql})"), result))
}

pub(super) fn qualify(node: &Value, input: &Input, log: &ProvenanceLog) -> Result<String, Refusal> {
    let _rule = log.rule(WINDOW_RULE);
    let invalid = || outside("qualify", "expected a window comparison".to_owned());
    let node = if let Some(paren) = node.get("paren") {
        field(understood(paren, "paren", &["this"])?, "this")
    } else {
        node
    };
    let (kind, payload) = node_kind(node).ok_or_else(invalid)?;
    let fields = understood(payload, kind, &["left", "right"])?;
    let left = field(fields, "left");
    let right = field(fields, "right");
    if matches!(kind, "eq" | "gte")
        && (left["cast"]["this"].get("window_function").is_some()
            || left.get("window_function").is_some())
        && right.get("cast").is_some()
    {
        let (sql, ty) = projection(left, input, log)?;
        let (value, other) = expression(right, input, log)?;
        if matches!(ty, DuckdbType::Decimal { scale: 0, .. })
            && matches!(other, DuckdbType::Decimal { scale: 0, .. })
        {
            let op = if matches!(kind, "eq") { "=" } else { ">=" };
            return Ok(format!("{sql} {op} {value}"));
        }
    }
    if matches!(kind, "eq")
        && let Some(window) = left.get("window_function")
    {
        let (sql, ty) = analytic(window, input, log)?;
        let (value, other) = expression(right, input, log)?;
        if ty == DuckdbType::BIGINT && other.is_integer() {
            return Ok(format!("{sql} = {value}"));
        }
    }
    if matches!(kind, "gt")
        && let Some(window) = right.get("window_function")
    {
        let fields = understood(window, "window_function", &["this", "over"])?;
        understood(field(fields, "over"), "over", &[])?;
        let (op, args) = scalar(&field(fields, "this")["function"])?;
        let (key, ty) = bound_column(&left["column"], input)?;
        if matches!(op.as_str(), "avg")
            && let [arg] = args
            && bound_column(&arg["column"], input)?.0 == key
            && matches!(ty, DuckdbType::Signed { .. })
            && exact_integer_sum(input, &key)
        {
            return Ok(format!("`{key}` > AVG(`{key}`) OVER ()"));
        }
    }
    Err(invalid())
}

/// Extrapolate a single endpoint using two equally spaced neighbours.
fn fill(
    arg: &Value,
    term: &Value,
    input: &Input,
    suffix: &str,
) -> Result<(String, DuckdbType), Refusal> {
    const MAX_MAGNITUDE: f64 = 1e9;
    const SCALE: f64 = 1024.0;
    const ZERO: f64 = 0.0;
    let invalid = || {
        outside(
            "fill",
            "exact extrapolation requires one trailing gap and evenly spaced integer keys"
                .to_owned(),
        )
    };
    let (order, kind) = bound_column(&term["this"]["column"], input)?;
    let (value, ty) = bound_column(&arg["column"], input)?;
    let rows = |key: &str| {
        input
            .numeric_values
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v)
            .ok_or_else(invalid)
    };
    let keys = rows(&order)?;
    let values = rows(&value)?;
    if kind != DuckdbType::INTEGER
        || !matches!(ty, DuckdbType::BIGINT | DuckdbType::Double)
        || !matches!(keys.as_slice(), [_, _, _, ..])
        || !keys
            .windows(2)
            .all(|pair| matches!(pair,[Some(a),Some(b)] if b-a==1.0))
        || !values.last().is_some_and(Option::is_none)
        || !values[..values.len() - 1]
            .iter()
            .all(|v| v.is_some_and(|x| x.abs() <= MAX_MAGNITUDE && (x * SCALE).fract() == ZERO))
    {
        return Err(invalid());
    }
    let offset = if term["desc"].as_bool().unwrap_or(false) {
        "LEAD"
    } else {
        "LAG"
    };
    Ok((
        format!(
            "COALESCE(`{value}`, 2 * {offset}(`{value}`, 1) {suffix} - {offset}(`{value}`, 2) {suffix})"
        ),
        ty,
    ))
}

pub(super) fn full_partition(window: &Value, input: &Input) -> Result<String, Refusal> {
    let fields = understood(window, "window_function", &["this", "over"])?;
    let over = understood(field(fields, "over"), "over", &["partition_by"])?;
    let mut keys: Vec<String> = Vec::new();
    for item in list(over, "partition_by") {
        if item.get("column").is_none() {
            return Err(outside(
                "window",
                "expected plain partition columns".to_owned(),
            ));
        }
        keys.push(key(item, input)?);
    }
    if keys.is_empty() {
        return Ok("OVER ()".to_owned());
    }
    Ok(format!("OVER (PARTITION BY {})", keys.join(", ")))
}

fn decimal_window(
    cast: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<(String, DuckdbType), Refusal> {
    let _cast = log.rule(CAST_RULE);
    let _window = log.rule(WINDOW_RULE);
    understood(cast, "cast", &["this", "to"])?;
    let target = target_type(&cast["to"])?;
    let window = &cast["this"]["window_function"];
    if let Ok((op, [arg, fraction])) = scalar(&window["this"]["function"])
        && matches!(op.as_str(), "quantile_disc")
        && fraction.get("literal").is_some()
        && !input.grouped
        && let (item, ty @ DuckdbType::Decimal { .. }) = bound_column(&arg["column"], input)?
        && ty == target
    {
        let over = full_partition(window, input)?;
        return render_quantile("QUANTILE_DISC", (&item, ty), fraction, &format!(" {over}"));
    }
    if let Ok((op, [arg])) = scalar(&window["this"]["function"])
        && matches!(op.as_str(), "bit_and" | "bit_or" | "bit_xor")
        && let Some(inner) = arg.get("cast")
        && target_type(&inner["to"])? == DuckdbType::Hugeint
        && let (key, ty) = bound_column(&inner["this"]["column"], input)?
        && matches!(
            target,
            DuckdbType::Decimal {
                precision: MAX_DECIMAL_PRECISION,
                scale: 0
            }
        )
        && ty == target
        && input.int_decimals.contains(&key)
        && !input.grouped
    {
        understood(inner, "cast", &["this", "to"])?;
        let over = full_partition(window, input)?;
        let function = op.to_ascii_uppercase();
        return Ok((
            format!("CAST({function}(CAST(`{key}` AS BIGINT)) {over} AS DECIMAL(38,0))"),
            target,
        ));
    }
    if let Ok((op, [arg])) = scalar(&window["this"]["function"])
        && matches!(op.as_str(), "count")
        && arg.get("case").is_some()
        && let DuckdbType::Decimal {
            precision,
            scale: 0,
        } = target
        && bounded_position(window, input, precision)
    {
        let over = full_partition(window, input)?;
        let (value, _) = expression(arg, input, log)?;
        return Ok((
            format!("CAST(COUNT({value}) {over} AS DECIMAL({precision},0))"),
            target,
        ));
    }
    let (sql, ty) = analytic(window, input, log)?;
    if let DuckdbType::Decimal {
        precision,
        scale: 0,
    } = target
        && ty == DuckdbType::BIGINT
        && bounded_position(window, input, precision)
    {
        return Ok((format!("CAST({sql} AS DECIMAL({precision},0))"), target));
    }
    Err(outside(
        "cast",
        "window result may exceed the decimal range".to_owned(),
    ))
}

fn bounded_position(window: &Value, input: &Input, digits: u8) -> bool {
    let Some((_, call)) = node_kind(&window["this"]) else {
        return false;
    };
    let name = call["name"]
        .as_str()
        .unwrap_or_default()
        .to_ascii_uppercase();
    matches!(
        name.as_str(),
        "COUNT" | "ROW_NUMBER" | "RANK" | "DENSE_RANK" | "NTILE"
    ) && !input.grouped
        && bounded_count(input, digits)
}

/// A unique DECIMAL(p,0) key bounds the row count by 2 × 10^p − 1, so p + 1 digits suffice.
pub(super) fn bounded_count(input: &Input, digits: u8) -> bool {
    const SERIES_COUNT_DIGITS: u8 = 10;
    if input.integer_series && input.generated.is_none() && input.outer.is_none() {
        return digits >= SERIES_COUNT_DIGITS;
    }
    input.generated.is_none()
        && input.outer.is_none()
        && input.columns.iter().any(|(key, ty)| {
            matches!(ty, DuckdbType::Decimal { precision, scale: 0 } if *precision < digits)
                && input.distinct.contains(key)
        })
}

struct WindowSpec<'a> {
    frame: &'a Value,
    order: &'a [Value],
    parts: Vec<String>,
    total: bool,
}

fn aggregate_window(
    name: &str,
    args: &[Value],
    input: &Input,
    spec: WindowSpec<'_>,
) -> Result<(String, DuckdbType), Refusal> {
    let WindowSpec {
        frame,
        order,
        mut parts,
        total,
    } = spec;
    let invalid = || outside("window", "unsupported aggregate window or frame".to_owned());
    let [arg] = args else { return Err(invalid()) };
    if matches!(name, "COUNT")
        && frame.is_null()
        && let Some(star) = arg.get("star")
    {
        understood(star, "star", &[])?;
        return Ok((
            format!("COUNT(*) OVER ({})", parts.join(" ")),
            DuckdbType::BIGINT,
        ));
    }
    let arg = if matches!(name, "BOOL_AND" | "BOOL_OR")
        && let Some(cast) = arg.get("cast")
    {
        let cast = understood(cast, "cast", &["this", "to"])?;
        if target_type(field(cast, "to"))? != DuckdbType::Boolean {
            return Err(invalid());
        }
        field(cast, "this")
    } else {
        arg
    };
    let (item, ty) = bound_column(&arg["column"], input)?;
    if input.infinite.contains(&item) {
        return Err(invalid());
    }
    if !frame.is_null() {
        let fields = understood(
            frame,
            "frame",
            &["kind", "kind_text", "start", "end", "exclude"],
        )?;
        let start = field(fields, "start");
        let end = field(fields, "end");
        let offset = |node: &Value| {
            let Ok(value) = node["literal"]["value"].as_str()?.parse::<u16>() else {
                return None;
            };
            Some(value)
        };
        let bounds = match (
            field(fields, "kind").as_str(),
            field(fields, "exclude").as_str(),
        ) {
            (Some("Rows"), Some("CurrentRow"))
                if total
                    && matches!(start.as_str(), Some("CurrentRow"))
                    && matches!(end.as_str(), Some("UnboundedFollowing")) =>
            {
                "ROWS BETWEEN 1 FOLLOWING AND UNBOUNDED FOLLOWING".to_owned()
            }
            (Some("Rows"), None)
                if matches!(start.as_str(), Some("UnboundedPreceding"))
                    && matches!(end.as_str(), Some("UnboundedFollowing")) =>
            {
                "ROWS BETWEEN UNBOUNDED PRECEDING AND UNBOUNDED FOLLOWING".to_owned()
            }
            (Some("Rows"), None) if total && matches!(end.as_str(), Some("CurrentRow")) => {
                let n = offset(&start["Preceding"]).ok_or_else(invalid)?;
                format!("ROWS BETWEEN {n} PRECEDING AND CURRENT ROW")
            }
            (Some("Range"), None)
                if let [term] = order
                    && let (key, DuckdbType::BIGINT) =
                        bound_column(&term["this"]["column"], input)?
                    && exact_integer_sum(input, &key) =>
            {
                let before = offset(&start["Preceding"]).ok_or_else(invalid)?;
                let after = offset(&end["Following"]).ok_or_else(invalid)?;
                format!("RANGE BETWEEN {before} PRECEDING AND {after} FOLLOWING")
            }
            _ => return Err(invalid()),
        };
        parts.push(bounds);
    }
    let suffix = format!("OVER ({})", parts.join(" "));
    match name {
        "COUNT" => Ok((format!("COUNT(`{item}`) {suffix}"), DuckdbType::BIGINT)),
        "SUM" if matches!(ty, DuckdbType::Signed { .. }) && exact_integer_sum(input, &item) => {
            Ok((
                format!("CAST(SUM(`{item}`) {suffix} AS DECIMAL(38,0))"),
                DuckdbType::Hugeint,
            ))
        }
        "BOOL_AND" | "BOOL_OR" if ty == DuckdbType::Boolean => {
            Ok((format!("{name}(`{item}`) {suffix}"), ty))
        }
        "MIN" | "MAX" if ordered_window_value(input, &item, ty) => {
            Ok((format!("{name}(`{item}`) {suffix}"), ty))
        }
        _ => Err(invalid()),
    }
}

/// Restrict doubles to normal values: opposite signed zeros may tie with different bits.
fn ordered_window_value(input: &Input, item: &str, ty: DuckdbType) -> bool {
    match ty {
        DuckdbType::Signed { .. }
        | DuckdbType::Decimal { .. }
        | DuckdbType::Varchar
        | DuckdbType::Date
        | DuckdbType::Timestamp
        | DuckdbType::TimestampTz
        | DuckdbType::Boolean => true,
        DuckdbType::Double => {
            let Some((_, values)) = input.numeric_values.iter().find(|(key, _)| key == item) else {
                return false;
            };
            values.iter().flatten().all(|v| v.is_normal())
        }
        _ => false,
    }
}

fn window_order(order: &[Value], input: &Input) -> Result<(Vec<String>, bool), Refusal> {
    let mut ordered: Vec<String> = Vec::new();
    let mut total = false;
    for item in order {
        let term = understood(item, "order_by", &["this", "desc", "nulls_first"])?;
        let sql = key(field(term, "this"), input)?;
        let alias = sql.trim_matches('`');
        total |= input.distinct.iter().any(|name| name == alias);
        ordered.push(order_term(
            &sql,
            flag(term, "desc"),
            flag(term, "nulls_first"),
        ));
    }
    Ok((ordered, total))
}

/// Check the grid and magnitude of each ordinary DOUBLE sum inside a stepped expression.
fn reduction_expression(
    (name, args): (&str, &[Value]),
    window: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<Option<(String, DuckdbType)>, Refusal> {
    use sqlbabel_blocks::floats::constants::FLOAT_SUM_ORDER;
    let [arg] = args else { return Ok(None) };
    if arg.get("case").is_none() || !matches!(name, "count" | "bool_and" | "max" | "sum") {
        return Ok(None);
    }
    if matches!(name, "max") {
        let case = &arg["case"];
        if !case["else_"].is_null()
            || !case["whens"].as_array().is_some_and(|branches| {
                branches.iter().all(|branch| {
                    scalar(&branch[1]["function"])
                        .is_ok_and(|(op, args)| matches!(op.as_str(), "abs") && args.len() == 1)
                })
            })
        {
            return Err(outside(
                name,
                "a DOUBLE maximum may tie on signed zero".to_owned(),
            ));
        }
    }
    let over = format!(" {}", full_partition(window, input)?);
    let _rule = log.rule(WINDOW_RULE);
    let (value, ty) = expression(arg, input, log)?;
    Ok(Some(match (name, ty) {
        ("count", _) => (format!("COUNT({value}){over}"), DuckdbType::BIGINT),
        ("bool_and", DuckdbType::Boolean) | ("max", DuckdbType::Double) => {
            (format!("{name}({value}){over}"), ty)
        }
        ("sum", DuckdbType::Double) => {
            log.divergence(FLOAT_SUM_ORDER, name);
            let error = format!("RAISE_ERROR('{FLOAT_SUM_ORDER}: inexact DOUBLE sum')");
            (super::moments::exact_sum(&value, &over, &error), ty)
        }
        _ => return Err(outside(name, "unsupported reduction operand".to_owned())),
    }))
}

pub(super) fn analytic(
    window: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<(String, DuckdbType), Refusal> {
    let invalid = || {
        outside(
            "window",
            "unsupported window function, arguments or frame".to_owned(),
        )
    };
    let fields = understood(window, "window_function", &["this", "over"])?;
    let Some((kind @ ("function" | "aggregate_function"), payload)) =
        node_kind(field(fields, "this"))
    else {
        return Err(invalid());
    };
    let call = understood(
        payload,
        kind,
        &["name", "args", "set_quantifier", "ignore_nulls"],
    )?;
    if !matches!(field(call, "set_quantifier").as_str(), Some("none")) {
        return Err(invalid());
    }
    let name = field(call, "name")
        .as_str()
        .unwrap_or_default()
        .to_ascii_uppercase();
    if log.step_calls()
        && field(call, "ignore_nulls").is_null()
        && let Some(result) = step_window(call, window, input, log)?
    {
        return Ok(result);
    }
    if !matches!(
        name.as_str(),
        "RANK"
            | "DENSE_RANK"
            | "PERCENT_RANK"
            | "CUME_DIST"
            | "ROW_NUMBER"
            | "NTILE"
            | "FIRST_VALUE"
            | "LAST_VALUE"
            | "NTH_VALUE"
            | "FILL"
            | "LAG"
            | "LEAD"
            | "COUNT"
            | "BOOL_AND"
            | "BOOL_OR"
            | "SUM"
            | "MIN"
            | "MAX"
    ) {
        return Err(refused(
            "window_function",
            format!("no Databricks window rule for {name}"),
        ));
    }
    let args = list(call, "args");
    let mut spec = field(fields, "over");
    if !spec["window_name"].is_null() {
        let reference = understood(spec, "over", &["window_name", "alias"])?;
        let wanted = identifier(field(reference, "window_name"))?;
        let (_, definition) = input
            .window
            .as_ref()
            .filter(|(key, _)| key.eq_ignore_ascii_case(&wanted))
            .ok_or_else(invalid)?;
        spec = definition;
    }
    let over = understood(spec, "over", &["partition_by", "order_by", "frame"])?;
    let mut parts: Vec<String> = Vec::new();
    let partitions = list(over, "partition_by")
        .iter()
        .map(|item| key(item, input))
        .collect::<Result<Vec<_>, _>>()?;
    if !partitions.is_empty() {
        parts.push(format!("PARTITION BY {}", partitions.join(", ")));
    }
    let (ordered, total) = window_order(list(over, "order_by"), input)?;
    let aggregate = matches!(
        name.as_str(),
        "COUNT" | "SUM" | "MIN" | "MAX" | "BOOL_AND" | "BOOL_OR"
    );
    if !ordered.is_empty() {
        parts.push(format!("ORDER BY {}", ordered.join(", ")));
    } else if !aggregate {
        return Err(invalid());
    }
    let frame = field(over, "frame");
    if aggregate {
        if flag(call, "ignore_nulls") {
            return Err(invalid());
        }
        let spec = WindowSpec {
            frame,
            order: list(over, "order_by"),
            parts,
            total,
        };
        return aggregate_window(&name, args, input, spec);
    }
    if !frame.is_null() {
        let frame = understood(frame, "frame", &["kind", "kind_text", "start", "end"])?;
        if !matches!(name.as_str(), "FIRST_VALUE" | "LAST_VALUE" | "NTH_VALUE")
            || !matches!(field(frame, "kind").as_str(), Some("Rows"))
            || !matches!(field(frame, "start").as_str(), Some("UnboundedPreceding"))
            || !matches!(field(frame, "end").as_str(), Some("UnboundedFollowing"))
        {
            return Err(invalid());
        }
        parts.push("ROWS BETWEEN UNBOUNDED PRECEDING AND UNBOUNDED FOLLOWING".to_owned());
    }
    let suffix = format!("OVER ({})", parts.join(" "));
    let ignore = flag(call, "ignore_nulls");
    if matches!(
        name.as_str(),
        "RANK" | "DENSE_RANK" | "PERCENT_RANK" | "CUME_DIST"
    ) && args.is_empty()
        && !ignore
    {
        let sql = format!("{name}() {suffix}");
        return Ok(if matches!(name.as_str(), "RANK" | "DENSE_RANK") {
            (format!("CAST({sql} AS BIGINT)"), DuckdbType::BIGINT)
        } else {
            (sql, DuckdbType::Double)
        });
    }
    if !total {
        return Err(outside(
            "window",
            "ordering may leave ties between input rows".to_owned(),
        ));
    }
    let positive = |arg: &Value| {
        let literal = &arg["literal"];
        if !matches!(literal["literal_type"].as_str(), Some("number")) {
            return Err(invalid());
        }
        match literal["value"].as_str().unwrap_or_default().parse::<i32>() {
            Ok(n) if n > 0 => Ok(n),
            _ => Err(invalid()),
        }
    };
    let nulls = if ignore { " IGNORE NULLS" } else { "" };
    match (name.as_str(), args) {
        ("FILL", [arg])
            if !ignore && !input.filtered && !input.grouped && partitions.is_empty() =>
        {
            let [term] = list(over, "order_by") else {
                return Err(invalid());
            };
            fill(arg, term, input, &suffix)
        }
        ("ROW_NUMBER", []) if !ignore => Ok((
            format!("CAST(ROW_NUMBER() {suffix} AS BIGINT)"),
            DuckdbType::BIGINT,
        )),
        ("NTILE", [n]) if !ignore => Ok((
            format!("CAST(NTILE({}) {suffix} AS BIGINT)", positive(n)?),
            DuckdbType::BIGINT,
        )),
        ("FIRST_VALUE" | "LAST_VALUE" | "LAG" | "LEAD", [x]) => {
            let (sql, ty) = expression(x, input, log)?;
            Ok((format!("{name}({sql}){nulls} {suffix}"), ty))
        }
        ("NTH_VALUE" | "LAG" | "LEAD", [x, n]) => {
            let (sql, ty) = expression(x, input, log)?;
            Ok((
                format!("{name}({sql}, {}){nulls} {suffix}", positive(n)?),
                ty,
            ))
        }
        ("LAG" | "LEAD", [x, n, default]) => {
            let (sql, ty) = expression(x, input, log)?;
            let (fallback, other) = expression(default, input, log)?;
            let fallback = if ty == DuckdbType::BIGINT
                && other == DuckdbType::INTEGER
                && matches!(node_kind(default), Some(("literal" | "neg", _)))
            {
                format!("CAST({fallback} AS BIGINT)")
            } else if ty == other
                && matches!(
                    node_kind(&default["cast"]["this"]),
                    Some(("column" | "null" | "literal" | "boolean", _))
                )
            {
                fallback
            } else {
                return Err(invalid());
            };
            Ok((
                format!(
                    "{name}({sql}, {}, {fallback}){nulls} {suffix}",
                    positive(n)?
                ),
                ty,
            ))
        }
        _ => Err(invalid()),
    }
}

/// Lower a partitioned aggregate step or a reduction in its enclosing expression.
fn step_window(
    call: &Payload,
    window: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<Option<(String, DuckdbType)>, Refusal> {
    let name = field(call, "name")
        .as_str()
        .unwrap_or_default()
        .to_ascii_lowercase();
    if name != STEP_CALL {
        return reduction_expression((&name, list(call, "args")), window, input, log);
    }
    let over = understood(
        &window["over"],
        "over",
        &["partition_by", "order_by", "frame"],
    )?;
    if !list(over, "order_by").is_empty() || !field(over, "frame").is_null() {
        return Err(outside(
            "window",
            "a step's window takes partitions only".to_owned(),
        ));
    }
    let mut keys: Vec<String> = Vec::new();
    for item in list(over, "partition_by") {
        keys.push(key(item, input)?);
    }
    let window = match keys.is_empty() {
        true => " OVER ()".to_owned(),
        false => format!(" OVER (PARTITION BY {})", keys.join(", ")),
    };
    step_call(list(call, "args"), Some(&window), input, log).map(Some)
}
