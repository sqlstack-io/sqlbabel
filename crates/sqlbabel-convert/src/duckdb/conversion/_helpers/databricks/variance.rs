//! Exact six-place quotients for closed integer inputs with a verified helper.

use std::collections::BTreeSet;

use serde_json::{Value, json};
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::calendar_quotient::{
    calendar_input, calendar_quotient,
};
use crate::duckdb::conversion::_helpers::databricks::expressions::{
    bound_column, expression, name,
};
use crate::duckdb::conversion::_helpers::databricks::integer_quotient::integer_quotient;
use crate::duckdb::conversion::_helpers::databricks::moments::{
    matches_formula, partition, qualified,
};
use crate::duckdb::conversion::_helpers::databricks::query::{
    bind_input, order_and_limit, order_term,
};
use crate::duckdb::conversion::_helpers::expressions::casts::target_type;
use crate::duckdb::conversion::_helpers::support::recognition::same;
use crate::duckdb::conversion::_helpers::support::scope::Columns;
use crate::duckdb::conversion::_helpers::support::tree::{
    Payload, field, list, outside, understood,
};
use crate::duckdb::conversion::constants::{
    AGGREGATE_RULE, QUERY_RULE, QUOTIENT_SITE_DIGITS, VARIANCE_ROWS, WINDOW_RULE,
};
use crate::duckdb::conversion::models::{DatabricksInput as Input, DuckdbType};

fn invalid() -> Refusal {
    outside(
        "case",
        "expected a bounded exact quotient with its original guards".to_owned(),
    )
}

/// Fold only the reader's single-row NULL wrapper, preserving the common decimal type.
fn null_branch(row: &Value) -> Result<Value, Refusal> {
    let item = &row["select"]["expressions"][0];
    let cast = item.get("alias").map_or(item, |a| &a["this"]);
    let to = &cast["cast"]["to"];
    let DuckdbType::Decimal {
        precision,
        scale: 0,
    } = target_type(to)?
    else {
        return Err(invalid());
    };
    let alias = if item.get("alias").is_some() {
        format!(" AS \"{}\"", name(&item["alias"]["alias"])?)
    } else {
        String::new()
    };
    let sql = format!(
        "SELECT CAST(\"C1\" AS DECIMAL({precision},0)){alias} FROM (SELECT NULL) AS \"_BRANCH\"(\"C1\")"
    );
    let parsed = sqlbabel_parse::duckdb::parse(&sql).map_err(|_| invalid())?;
    let [statement] = parsed.statements.as_slice() else {
        return Err(invalid());
    };
    if !parsed.gaps.is_empty()
        || !same(
            row,
            &serde_json::to_value(statement).map_err(|_| invalid())?,
        )
    {
        return Err(invalid());
    }
    let mut result = row.clone();
    result["select"]["from"] = Value::Null;
    let cell = &mut result["select"]["expressions"][0];
    let value = if cell.get("alias").is_some() {
        &mut cell["alias"]["this"]
    } else {
        cell
    };
    value["cast"]["this"] = json!({"null":null});
    Ok(result)
}

/// Bind a one-column VALUES expansion through the same literal checks as a CTE.
fn inline(mut select: Payload, sub: &Value) -> Result<Payload, Refusal> {
    let fields = understood(sub, "subquery", &["this", "alias", "column_aliases"])?;
    let [column] = list(fields, "column_aliases") else {
        return Err(invalid());
    };
    let alias = field(fields, "alias");
    let mut rows = field(fields, "this").clone();
    let mut stack = vec![&mut rows];
    while let Some(row) = stack.pop() {
        if row.get("union").is_some() {
            for (key, branch) in row["union"].as_object_mut().into_iter().flatten() {
                if matches!(key.as_str(), "left" | "right") {
                    stack.push(branch);
                }
            }
        } else if !row["select"]["from"].is_null() {
            *row = null_branch(row)?;
        }
    }
    let mut first = &mut rows;
    while first.get("union").is_some() {
        first = &mut first["union"]["left"];
    }
    let [item] = first["select"]["expressions"]
        .as_array_mut()
        .ok_or_else(invalid)?
        .as_mut_slice()
    else {
        return Err(invalid());
    };
    let binding = understood(&item["alias"], "alias", &["this", "alias"])?;
    name(field(binding, "alias"))?;
    item["alias"]["alias"] = column.clone();
    select.insert("with".into(), json!({"ctes":[{"alias":alias,"this":rows}]}));
    select.insert(
        "from".into(),
        json!({"expressions":[{"table":{"name":alias}}]}),
    );
    Ok(select)
}

pub(crate) fn quotient_query(
    node: &Value,
    log: &ProvenanceLog,
) -> Result<(String, Columns), Refusal> {
    let _rule = log.rule(QUERY_RULE);
    let select = understood(
        &node["select"],
        "select",
        &[
            "with",
            "expressions",
            "from",
            "where_clause",
            "group_by",
            "order_by",
        ],
    )?;
    let from = understood(field(select, "from"), "from", &["expressions"])?;
    let [relation] = list(from, "expressions") else {
        return Err(invalid());
    };
    let normalized;
    let select = if let Some(sub) = relation.get("subquery") {
        if !field(select, "with").is_null() {
            return Err(invalid());
        }
        normalized = inline(select.clone(), sub)?;
        &normalized
    } else {
        understood(&relation["table"], "table", &["name"])?;
        let with = understood(field(select, "with"), "with", &["ctes"])?;
        if list(with, "ctes").len() != 1 {
            return Err(invalid());
        }
        select
    };
    let items = list(select, "expressions");
    let (last, prefix) = items.split_last().ok_or_else(invalid)?;
    let whens = &last["alias"]["this"]["paren"]["this"]["case"]["whens"];
    let calendar = whens[0][0]["paren"]["this"].get("or").is_some();
    let dates = calendar
        .then(|| calendar_input(select.clone()))
        .transpose()?;
    let (mut sql, from, input) = bind_input(dates.as_ref().unwrap_or(select), log)?;
    if !input.grouped
        && field(select, "where_clause").is_null()
        && let [item, label] = items
        && field(select, "order_by").is_null()
        && item["alias"]["this"].get("column").is_none()
    {
        let (projection, columns) = labeled_statistic(item, label, &input, log)?;
        return Ok((format!("{sql}SELECT {projection}{from}"), columns));
    }
    let alias = understood(&last["alias"], "alias", &["this", "alias"])?;
    let key = name(field(alias, "alias"))?;
    let node = field(alias, "this");
    let scalar = calendar || node.get("cast").is_some() || whens[1].is_array();
    let (value, ty) = if calendar {
        calendar_quotient(node, &input, log)?
    } else if scalar {
        integer_quotient(node, &input, log)?
    } else {
        variance(node, &input, log)?
    };
    let mut columns: Columns = Vec::new();
    sql.push_str("SELECT ");
    let mut group = String::new();
    if input.grouped {
        let keys = understood(field(select, "group_by"), "group_by", &["expressions"])?;
        let ([item], [term]) = (prefix, list(keys, "expressions")) else {
            return Err(invalid());
        };
        let binding = understood(&item["alias"], "alias", &["this", "alias"])?;
        let (column, kind) = bound_column(&term["column"], &input)?;
        if !same(term, field(binding, "this"))
            || name(field(binding, "alias"))? != column
            || column.eq_ignore_ascii_case(&key)
            || kind != DuckdbType::Varchar
        {
            return Err(invalid());
        }
        sql.push_str(&format!("`{column}` AS `{column}`, "));
        group = format!(" GROUP BY `{column}`");
        columns.push((column, kind));
    } else if scalar && let [item] = prefix {
        let binding = understood(&item["alias"], "alias", &["this", "alias"])?;
        let (column, kind) = bound_column(&field(binding, "this")["column"], &input)?;
        if name(field(binding, "alias"))? != column
            || column.eq_ignore_ascii_case(&key)
            || !matches!(
                kind,
                DuckdbType::Varchar | DuckdbType::Decimal { scale: 0, .. }
            )
        {
            return Err(invalid());
        }
        sql.push_str(&format!("`{column}` AS `{column}`, "));
        columns.push((column, kind));
    } else if !prefix.is_empty() {
        return Err(invalid());
    }
    sql.push_str(&format!("{value} AS `{key}`{from}"));
    columns.push((key, ty));
    if !field(select, "where_clause").is_null() {
        let predicate = understood(field(select, "where_clause"), "where", &["this"])?;
        let (filter, kind) = expression(field(predicate, "this"), &input, log)?;
        if kind != DuckdbType::Boolean {
            return Err(invalid());
        }
        sql.push_str(&format!(" WHERE {filter}"));
    }
    sql.push_str(&group);
    sql.push_str(&order_and_limit(select, &input, &columns, log)?);
    Ok((sql, columns))
}

/// A type label must describe the immediately preceding aggregate, even on empty input.
fn labeled_statistic(
    item: &Value,
    label: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<(String, Columns), Refusal> {
    let alias = understood(&item["alias"], "alias", &["this", "alias"])?;
    let label = understood(&label["alias"], "alias", &["this", "alias"])?;
    let key = name(field(alias, "alias"))?;
    let tag = name(field(label, "alias"))?;
    let node = field(alias, "this");
    let inner = node.pointer("/function/args/0/cast/this").unwrap_or(node);
    if key.eq_ignore_ascii_case(&tag)
        || inner
            .pointer("/paren/this/case/whens/0/0/lt/left/window_function")
            .is_some()
    {
        return Err(invalid());
    }
    let (sql, ty) = variance(node, input, log)?;
    let text = match ty {
        DuckdbType::Decimal { scale, .. } => format!("NUMBER(38,{scale})[SB16]"),
        DuckdbType::Double => "FLOAT[DOUBLE]".to_owned(),
        _ => return Err(invalid()),
    };
    if !matches_formula(
        field(label, "this"),
        &format!("(CASE WHEN count(*) >= 0 THEN '{text}' END)"),
    )? {
        return Err(invalid());
    }
    Ok((
        format!("{sql} AS `{key}`, '{text}' AS `{tag}`"),
        vec![(key, ty), (tag, DuckdbType::Varchar)],
    ))
}

/// A ROWS frame needs a tie breaker. A single NULL is a distinct position too.
fn unique_positions(input: &Input, key: &str) -> bool {
    let Some((_, rows)) = input.cast_values.iter().find(|(k, _)| k == key) else {
        return false;
    };
    let mut seen: BTreeSet<Option<i32>> = BTreeSet::new();
    rows.iter().all(|value| match *value {
        None => seen.insert(None),
        Some(v) if v.abs() <= f64::from(i32::MAX) && v == v.trunc() => seen.insert(Some(v as i32)),
        _ => false,
    })
}

/// Reconstruct candidate frames for matches_formula to check on every count and sum.
fn variance_window(window: Option<&Value>, input: &Input) -> Result<(String, String), Refusal> {
    let Some(over) = window
        .map(|w| &w["over"])
        .filter(|o| o["order_by"][0].is_object())
    else {
        return partition(window, input);
    };
    if input.grouped {
        return Err(invalid());
    }
    let group = &over["partition_by"][0]["column"];
    let (key, DuckdbType::Varchar) = bound_column(group, input)? else {
        return Err(invalid());
    };
    let mut source: Vec<String> = Vec::new();
    let mut target: Vec<String> = Vec::new();
    let mut total = false;
    for term in over["order_by"].as_array().ok_or_else(invalid)? {
        let column = &term["this"]["column"];
        let (name, DuckdbType::Decimal { scale: 0, .. }) = bound_column(column, input)? else {
            return Err(invalid());
        };
        total |= unique_positions(input, &name);
        let desc = term["desc"] == true;
        let first = term["nulls_first"] == true;
        source.push(order_term(&qualified(column)?, desc, first));
        target.push(order_term(&format!("`{name}`"), desc, first));
    }
    let frame = &over["frame"];
    let suffix = if frame.is_null() {
        ""
    } else if !total {
        return Err(invalid());
    } else if matches!(frame["start"].as_str(), Some("UnboundedPreceding")) {
        " ROWS BETWEEN UNBOUNDED PRECEDING AND CURRENT ROW"
    } else {
        " ROWS BETWEEN 1 PRECEDING AND CURRENT ROW"
    };
    Ok((
        format!(
            " OVER (PARTITION BY {} ORDER BY {}{suffix})",
            qualified(group)?,
            source.join(", ")
        ),
        format!(
            " OVER (PARTITION BY `{key}` ORDER BY {}{suffix})",
            target.join(", ")
        ),
    ))
}

pub(super) fn bounded_integer(column: &Value, input: &Input) -> Result<String, Refusal> {
    let (key, kind) = bound_column(column, input)?;
    let (_, rows) = input
        .cast_values
        .iter()
        .find(|(k, _)| k == &key)
        .ok_or_else(invalid)?;
    if !matches!(kind, DuckdbType::Decimal { scale: 0, .. })
        || rows.len() > VARIANCE_ROWS
        || !rows
            .iter()
            .flatten()
            .all(|x| x.abs() <= f64::from(i32::MAX))
    {
        return Err(invalid());
    }
    Ok(key)
}

pub(super) fn quotient_site(value: &Value) -> Result<&str, Refusal> {
    let site = value["literal"]["value"]
        .as_str()
        .and_then(|v| v.strip_prefix('#'))
        .ok_or_else(invalid)?;
    if site.len() != QUOTIENT_SITE_DIGITS || !site.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(invalid());
    }
    Ok(site)
}

fn statistic_input(column: &Value, input: &Input, plain: bool) -> Result<(String, bool), Refusal> {
    let (key, kind) = bound_column(column, input)?;
    if plain
        && matches!(
            kind,
            DuckdbType::Decimal {
                precision: 10,
                scale: 2
            }
        )
        && input
            .cast_values
            .iter()
            .any(|(k, rows)| k == &key && rows.len() <= VARIANCE_ROWS)
    {
        return Ok((key, true));
    }
    Ok((bounded_integer(column, input)?, false))
}

fn variance(
    node: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<(String, DuckdbType), Refusal> {
    let root = node.get("function").is_some();
    let inner = if root {
        &node["function"]["args"][0]["cast"]["this"]
    } else {
        node
    };
    let case = &inner["paren"]["this"]["case"];
    let guard = &case["whens"][0][0]["lt"];
    let sample = matches!(guard["right"]["literal"]["value"].as_str(), Some("2"));
    let count = &guard["left"];
    let window = count.get("window_function");
    let _rule = log.rule(if window.is_some() {
        WINDOW_RULE
    } else {
        AGGREGATE_RULE
    });
    let (source, target) = variance_window(window, input)?;
    let function = window.map_or(count, |w| &w["this"]);
    let distinct = function.get("aggregate_function").is_some();
    let call = if distinct {
        &function["aggregate_function"]
    } else {
        &function["function"]
    };
    let column = &call["args"][0]["column"];
    let (key, cents) = statistic_input(column, input, !distinct && window.is_none())?;
    let call = &case["else_"]["cast"]["this"]["mul"]["left"]["cast"]["this"]["function"];
    let site = quotient_site(&call["args"][0])?;
    let x = qualified(column)?;
    let argument = if distinct { format!("DISTINCT {x}") } else { x };
    let n = format!("count({argument}){source}");
    let (scale, product, result_scale, unit) = if cents {
        (2, 4, 10, "0.0000000001")
    } else {
        (0, 0, 6, "0.000001")
    };
    let total = format!("CAST(sum({argument}){source} AS DECIMAL(38,{scale}))");
    let squares = if distinct {
        format!(
            "CAST(list_sum(list_transform(list({argument}){source}, lambda __sqlbabel_squared: CAST(__sqlbabel_squared AS DECIMAL(38,0)) * CAST(__sqlbabel_squared AS DECIMAL(38,0)))) AS DECIMAL(38,0))"
        )
    } else {
        let square = format!("CAST({argument} AS DECIMAL(38,{scale}))");
        format!("CAST(sum({square} * {square}){source} AS DECIMAL(38,{product}))")
    };
    let pairs = if sample {
        format!("{n} * ({n} - 1)")
    } else {
        format!("{n} * {n}")
    };
    let min = if sample { 2 } else { 1 };
    let numerator = format!(
        "CAST(CAST({n} AS DECIMAL(38,0)) * {squares} - {total} * {total} AS DECIMAL(38,{product}))"
    );
    let operand = if cents {
        format!(
            "list_transform([CAST({numerator} AS DECIMAL(38,4))], lambda quotient_operand: (CAST(trunc(quotient_operand) AS HUGEINT) * 10000 + CAST((quotient_operand - trunc(quotient_operand)) * 10000 AS HUGEINT)))[1]"
        )
    } else {
        format!("CAST({numerator} AS HUGEINT)")
    };
    let expected = format!(
        "(CASE WHEN {n} < {min} THEN NULL ELSE CAST(CAST(sqlbabel.decimal_quotient_v2('#{site}', {operand}, CAST(CAST({pairs} AS DECIMAL(38,0)) AS HUGEINT), 6, true) AS DECIMAL(38,0)) * {unit} AS DECIMAL(38,{result_scale})) END)"
    );
    let expected = if root {
        format!("sqrt(CAST({expected} AS DOUBLE))")
    } else {
        expected
    };
    if !matches_formula(node, &expected)? {
        return Err(invalid());
    }
    let x = format!("CAST(`{key}` AS DECIMAL(38,{scale}))");
    let (n, total, squares) = if distinct {
        let values = format!("COLLECT_SET({x}){target}");
        (
            format!("SIZE({values})"),
            format!("AGGREGATE({values}, CAST(0 AS DECIMAL(38,0)), (s, v) -> s + v)"),
            format!("AGGREGATE({values}, CAST(0 AS DECIMAL(38,0)), (s, v) -> s + v * v)"),
        )
    } else {
        (
            format!("COUNT(`{key}`){target}"),
            format!("SUM({x}){target}"),
            format!("SUM({x} * {x}){target}"),
        )
    };
    let d = if sample {
        format!("({n} - 1)")
    } else {
        n.clone()
    };
    let numerator = format!("(CAST({n} AS DECIMAL(38,0)) * {squares} - {total} * {total})");
    let numerator = if cents {
        format!("CAST({numerator} AS DECIMAL(32,4))")
    } else {
        numerator
    };
    let result = format!(
        "CASE WHEN {n} < {min} THEN NULL ELSE CAST({numerator} / CAST(({n} * {d}) AS DECIMAL(38,0)) AS DECIMAL(38,{result_scale})) END"
    );
    if root {
        Ok((
            format!("SQRT(CAST(({result}) AS DOUBLE))"),
            DuckdbType::Double,
        ))
    } else {
        Ok((
            result,
            DuckdbType::Decimal {
                precision: 38,
                scale: result_scale,
            },
        ))
    }
}
