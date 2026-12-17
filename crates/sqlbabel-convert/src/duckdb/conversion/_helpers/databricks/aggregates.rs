//! Grouped reductions and windows over typed inline rows.

use std::collections::BTreeSet;

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::casts::text_projection;
use crate::duckdb::conversion::_helpers::databricks::expressions::{column, expression};
use crate::duckdb::conversion::_helpers::databricks::query::order_term;
use crate::duckdb::conversion::_helpers::support::tree::{
    field, flag, list, node_kind, outside, refused, understood,
};
use crate::duckdb::conversion::constants::{AGGREGATE_RULE, WINDOW_RULE};
use crate::duckdb::conversion::models::{DatabricksInput as Input, DuckdbType};

fn distinct(node: &Value, index: usize) -> bool {
    let mut seen: BTreeSet<i64> = BTreeSet::new();
    let mut remaining: Vec<&Value> = vec![node];
    while let Some(row) = remaining.pop() {
        if let Some(union) = row.get("union") {
            remaining.extend([&union["left"], &union["right"]]);
            continue;
        }
        let cell = &row["select"]["expressions"][index]["alias"]["this"]["literal"];
        let Ok(value) = cell["value"].as_str().unwrap_or_default().parse::<i64>() else {
            return false;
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
        if matches!(ty, DuckdbType::Signed { .. }) && distinct(node, index) {
            keys.push(name.clone());
        }
    }
    keys
}

pub(super) fn key(item: &Value, input: &Input) -> Result<String, Refusal> {
    let (name, ty) = column(&item["column"], &input.columns)?;
    if input.infinite.contains(&name) || matches!(ty, DuckdbType::Interval | DuckdbType::Double) {
        return Err(outside(
            "column",
            "unsupported grouping or ordering key".to_owned(),
        ));
    }
    Ok(format!("`{name}`"))
}

pub(super) fn projection(
    node: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<(String, DuckdbType), Refusal> {
    use DuckdbType::{Boolean, Double, Interval, Signed};
    if let Some(cast) = node.get("cast")
        && let Some(result) = text_projection(cast, input, log)?
    {
        return Ok(result);
    }
    if let Some(window) = node.get("window_function") {
        let _rule = log.rule(WINDOW_RULE);
        return analytic(window, input, log);
    }
    let Some(call) = node.get("function") else {
        return expression(node, input, log);
    };
    let name = call["name"]
        .as_str()
        .unwrap_or_default()
        .to_ascii_uppercase();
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

fn analytic(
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
            | "LAG"
            | "LEAD"
    ) {
        return Err(refused(
            "window_function",
            format!("no Databricks window rule for {name}"),
        ));
    }
    let args = list(call, "args");
    let over = understood(
        field(fields, "over"),
        "over",
        &["partition_by", "order_by", "frame"],
    )?;
    let mut parts: Vec<String> = Vec::new();
    let partitions = list(over, "partition_by")
        .iter()
        .map(|item| key(item, input))
        .collect::<Result<Vec<_>, _>>()?;
    if !partitions.is_empty() {
        parts.push(format!("PARTITION BY {}", partitions.join(", ")));
    }
    let mut ordered: Vec<String> = Vec::new();
    let mut total = false;
    for item in list(over, "order_by") {
        let term = understood(item, "order_by", &["this", "desc", "nulls_first"])?;
        let sql = key(field(term, "this"), input)?;
        let alias = sql.trim_matches('`');
        total |= input.distinct.iter().any(|name| name == alias);
        ordered.push(order_term(
            alias,
            flag(term, "desc"),
            flag(term, "nulls_first"),
        ));
    }
    if ordered.is_empty() {
        return Err(invalid());
    }
    parts.push(format!("ORDER BY {}", ordered.join(", ")));
    let frame = field(over, "frame");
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
            if ty != DuckdbType::BIGINT
                || other != DuckdbType::INTEGER
                || !matches!(node_kind(default), Some(("literal" | "neg", _)))
            {
                return Err(invalid());
            }
            Ok((
                format!(
                    "{name}({sql}, {}, CAST({fallback} AS BIGINT)){nulls} {suffix}",
                    positive(n)?
                ),
                ty,
            ))
        }
        _ => Err(invalid()),
    }
}
