//! Read a temporary metric input and the one-row metric query over it as one closed DuckDB query.

use serde_json::{Value, json};
use sqlbabel_syntax::Expression;

use crate::duckdb::conversion::_helpers::expressions::casts::{decimal_text_value, target_type};
use crate::duckdb::conversion::_helpers::expressions::temporal::calendar_date;
use crate::duckdb::conversion::_helpers::support::tree::{
    COSMETIC_FIELDS, Payload, field, flag, identifier, list, node_kind, refused, understood,
};
use crate::duckdb::conversion::models::DuckdbType;
use sqlbabel_diagnostics::refusals::models::Refusal;

/// Aggregates that give one row over any input without GROUP BY.
const AGGREGATES: [&str; 8] = [
    "count",
    "sum",
    "avg",
    "min",
    "max",
    "stddev_samp",
    "var_samp",
    "median",
];

fn unsupported() -> Refusal {
    refused(
        "metric",
        "expected a closed aggregate over a temporary table of literal rows".to_owned(),
    )
}

/// Inline literal rows only when all setup cells and UNION coercions are safe to evaluate.
pub(crate) fn metric_query(setup: &Expression, sql: &Expression) -> Result<Expression, Refusal> {
    let setup = serde_json::to_value(setup).map_err(|e| refused("metric", e.to_string()))?;
    let create = understood(
        setup.get("create_table").ok_or_else(unsupported)?,
        "create_table",
        &["temporary", "name", "as_select"],
    )?;
    let table = understood(field(create, "name"), "table", &["name"])?;
    let table = identifier(field(table, "name"))?;
    if !flag(create, "temporary") {
        return Err(unsupported());
    }
    let body = field(create, "as_select");
    let rows = literal_rows(body)?;
    let mut query = serde_json::to_value(sql).map_err(|e| refused("metric", e.to_string()))?;
    let select = query["select"]
        .take()
        .as_object()
        .cloned()
        .ok_or_else(unsupported)?;
    query["select"] = Value::Object(lift(drop_copies(select, body))?);
    if !reads(&query, &table) {
        return Err(unsupported());
    }
    let query = replace_reads(query, &table, &rows)?;
    if reads(&query, &table) {
        return Err(unsupported());
    }
    serde_json::from_value(query).map_err(|e| refused("metric", e.to_string()))
}

struct Rows<'a> {
    names: Vec<String>,
    cells: Vec<Vec<Value>>,
    source: &'a Value,
}

/// The names of the first row and every row's cells, with a star's REPLACE cast applied to each cell it names.
fn literal_rows(body: &Value) -> Result<Rows<'_>, Refusal> {
    let mut source = body;
    let mut replaced = None;
    if let Some(("select", payload)) = node_kind(body)
        && let Ok(select) = understood(payload, "select", &["expressions", "from"])
        && let [item] = list(select, "expressions")
        && let Some(star) = item.get("star")
    {
        let star = understood(star, "star", &["replace"])?;
        let [replacement] = list(star, "replace") else {
            return Err(unsupported());
        };
        let alias = understood(replacement, "alias", &["this", "alias"])?;
        let cast = understood(
            field(alias, "this").get("cast").ok_or_else(unsupported)?,
            "cast",
            &["this", "to"],
        )?;
        let column = understood(
            field(cast, "this").get("column").ok_or_else(unsupported)?,
            "column",
            &["name"],
        )?;
        let name = identifier(field(column, "name"))?;
        if !name.eq_ignore_ascii_case(&identifier(field(alias, "alias"))?) {
            return Err(unsupported());
        }
        let from = understood(field(select, "from"), "from", &["expressions"])?;
        let [relation] = list(from, "expressions") else {
            return Err(unsupported());
        };
        let sub = understood(
            relation.get("subquery").ok_or_else(unsupported)?,
            "subquery",
            &["this"],
        )?;
        source = field(sub, "this");
        replaced = Some((name, field(alias, "this")));
    }
    let branches = collect_branches(source, Vec::new())?;
    let mut names: Vec<String> = Vec::new();
    let mut rows: Vec<Vec<Value>> = Vec::new();
    let mut types: Option<Vec<DuckdbType>> = None;
    for (index, branch) in branches.into_iter().enumerate() {
        let select = understood(
            branch.get("select").ok_or_else(unsupported)?,
            "select",
            &["expressions"],
        )?;
        let mut cells: Vec<Value> = Vec::new();
        for item in list(select, "expressions") {
            let cell = match item.get("alias") {
                Some(alias) => {
                    let alias = understood(alias, "alias", &["this", "alias"])?;
                    if index == 0 {
                        let name = identifier(field(alias, "alias"))?;
                        if names.iter().any(|n: &String| n.eq_ignore_ascii_case(&name)) {
                            return Err(unsupported());
                        }
                        names.push(name);
                    }
                    field(alias, "this").clone()
                }
                None if index > 0 => item.clone(),
                None => return Err(unsupported()),
            };
            cells.push(cell);
        }
        if cells.len() != names.len() {
            return Err(unsupported());
        }
        let branch = cells.iter().map(cell_type).collect::<Result<Vec<_>, _>>()?;
        if types.get_or_insert_with(|| branch.clone()) != &branch {
            return Err(unsupported());
        }
        if let Some((name, cast)) = &replaced {
            let at = names
                .iter()
                .position(|n| n.eq_ignore_ascii_case(name))
                .ok_or_else(unsupported)?;
            let cell = &mut cells[at];
            let mut replacement = (*cast).clone();
            replacement["cast"]["this"] = cell.take();
            cell_type(&replacement)?;
            *cell = replacement;
        }
        rows.push(cells);
    }
    Ok(Rows {
        names,
        cells: rows,
        source,
    })
}

/// The SELECTs of a UNION ALL, left to right.
fn collect_branches<'a>(
    node: &'a Value,
    mut out: Vec<&'a Value>,
) -> Result<Vec<&'a Value>, Refusal> {
    match node_kind(node) {
        Some(("union", payload)) => {
            let union = understood(payload, "union", &["left", "right", "all"])?;
            if !flag(union, "all") {
                return Err(unsupported());
            }
            let out = collect_branches(field(union, "left"), out)?;
            collect_branches(field(union, "right"), out)
        }
        Some(("select", _)) => {
            out.push(node);
            Ok(out)
        }
        _ => Err(unsupported()),
    }
}

/// The exact type of a literal or a cast that cannot raise when the table is created.
fn cell_type(cell: &Value) -> Result<DuckdbType, Refusal> {
    let Some(("cast", payload)) = node_kind(cell) else {
        let (kind, text) = literal(cell).ok_or_else(unsupported)?;
        return match kind {
            "string" => Some(DuckdbType::Varchar),
            "boolean" => Some(DuckdbType::Boolean),
            "number" if text.parse::<i32>().is_ok_and(|n| n != i32::MIN) => {
                Some(DuckdbType::INTEGER)
            }
            _ => None,
        }
        .ok_or_else(unsupported);
    };
    let cast = understood(payload, "cast", &["this", "to"])?;
    let (kind, text) = literal(field(cast, "this")).ok_or_else(unsupported)?;
    let to = target_type(field(cast, "to"))?;
    match (kind, to) {
        ("null", _) => true,
        ("string", DuckdbType::Varchar) | ("boolean", DuckdbType::Boolean) => true,
        ("string", DuckdbType::Date) => calendar_date(&text).is_some(),
        ("number", DuckdbType::Double) => text.parse::<f64>().is_ok_and(f64::is_finite),
        ("number", DuckdbType::Decimal { precision, scale }) => decimal_text_value(&text, scale)
            .is_some_and(|n| n.unsigned_abs() < 10_u128.pow(u32::from(precision))),
        _ => false,
    }
    .then_some(to)
    .ok_or_else(unsupported)
}

/// The kind and text of a literal, a negated number or NULL.
fn literal(node: &Value) -> Option<(&'static str, String)> {
    match node_kind(node)? {
        ("null", _) => Some(("null", String::new())),
        ("boolean", _) => Some(("boolean", String::new())),
        ("neg", payload) => {
            let Ok(neg) = understood(payload, "neg", &["this"]) else {
                return None;
            };
            match literal(field(neg, "this"))? {
                ("number", text) if !text.starts_with('-') => Some(("number", format!("-{text}"))),
                _ => None,
            }
        }
        ("literal", payload) => {
            let kind = match payload.get("literal_type")?.as_str()? {
                "number" => "number",
                "string" => "string",
                _ => return None,
            };
            Some((kind, payload.get("value")?.as_str()?.to_owned()))
        }
        _ => None,
    }
}

/// Drop each CTE that copies `body` and nothing reads: the setup already evaluated the same rows.
fn drop_copies(mut select: Payload, body: &Value) -> Payload {
    let Some(ctes) = select
        .get("with")
        .and_then(|with| with.get("ctes"))
        .and_then(Value::as_array)
        .cloned()
    else {
        return select;
    };
    let mut kept: Vec<Value> = Vec::new();
    let mut names: std::collections::BTreeSet<String> = Default::default();
    for (index, cte) in ctes.iter().enumerate() {
        let Ok(name) = identifier(&cte["alias"]) else {
            return select;
        };
        if !names.insert(name.to_ascii_lowercase()) {
            return select;
        }
        let copy = same(&cte["this"], body) && cte["columns"].as_array().is_none_or(Vec::is_empty);
        let mut rest = Value::Object(select.clone());
        if let Some(others) = rest["with"]["ctes"].as_array_mut() {
            others.remove(index);
        }
        if !copy || reads(&rest, &name) {
            kept.push(cte.clone());
        }
    }
    if kept.is_empty() {
        select.remove("with");
    } else if let Some(with) = select.get_mut("with") {
        with["ctes"] = Value::Array(kept);
    }
    select
}

/// A query that only selects one ungrouped aggregate subquery becomes that subquery under the same name.
fn lift(mut select: Payload) -> Result<Payload, Refusal> {
    let outer = understood(&Value::Object(select.clone()), "select", &["expressions"])?.clone();
    let [item] = list(&outer, "expressions") else {
        return Err(unsupported());
    };
    let alias = understood(
        item.get("alias").ok_or_else(unsupported)?,
        "alias",
        &["this", "alias"],
    )?;
    let sub = understood(
        field(alias, "this")
            .get("subquery")
            .ok_or_else(unsupported)?,
        "subquery",
        &["this"],
    )?;
    let inner = understood(
        field(sub, "this").get("select").ok_or_else(unsupported)?,
        "select",
        &["expressions", "from", "where_clause"],
    )?;
    let [value] = list(inner, "expressions") else {
        return Err(unsupported());
    };
    let value = match value.get("alias") {
        Some(named) => field(understood(named, "alias", &["this", "alias"])?, "this").clone(),
        None => value.clone(),
    };
    if !aggregates(&value) {
        return Err(unsupported());
    }
    let lifted = json!({"alias": {"this": value, "alias": field(alias, "alias")}});
    select.insert("expressions".to_owned(), json!([lifted]));
    select.insert("from".to_owned(), field(inner, "from").clone());
    select.insert(
        "where_clause".to_owned(),
        field(inner, "where_clause").clone(),
    );
    Ok(select)
}

/// Whether `node` aggregates its input outside any window or subquery, so the query gives exactly one row.
fn aggregates(node: &Value) -> bool {
    if let Some(("function" | "aggregate_function", payload)) = node_kind(node)
        && payload["name"]
            .as_str()
            .is_some_and(|name| AGGREGATES.contains(&name.to_ascii_lowercase().as_str()))
    {
        return true;
    }
    match node {
        Value::Object(fields) => fields.iter().any(|(key, value)| {
            !matches!(key.as_str(), "window_function" | "subquery" | "select") && aggregates(value)
        }),
        Value::Array(items) => items.iter().any(aggregates),
        _ => false,
    }
}

/// Replace each subquery that projects columns of `table` with those columns of its rows.
fn replace_reads(mut node: Value, table: &str, rows: &Rows<'_>) -> Result<Value, Refusal> {
    if !node["with"].is_null() {
        return Err(unsupported());
    }
    if let Some(sub) = node.get_mut("subquery")
        && let Ok(projected) = projection(sub, table, rows)
    {
        sub["this"] = projected;
        sub["column_aliases"] = json!([]);
        return Ok(node);
    }
    let visit = |value: Value| replace_reads(value, table, rows);
    match node {
        Value::Object(fields) => Ok(Value::Object(
            fields
                .into_iter()
                .map(|(k, v)| Ok((k, visit(v)?)))
                .collect::<Result<Payload, Refusal>>()?,
        )),
        Value::Array(items) => Ok(Value::Array(
            items
                .into_iter()
                .map(visit)
                .collect::<Result<Vec<_>, _>>()?,
        )),
        _ => Ok(node),
    }
}

/// The rows of `SELECT t.a AS a, ... FROM t`, as a UNION ALL of literal rows with those names.
fn projection(sub: &Value, table: &str, rows: &Rows<'_>) -> Result<Value, Refusal> {
    let aliases = sub["column_aliases"].as_array().ok_or_else(unsupported)?;
    let select = understood(
        sub["this"].get("select").ok_or_else(unsupported)?,
        "select",
        &["expressions", "from"],
    )?;
    let from = understood(field(select, "from"), "from", &["expressions"])?;
    let [relation] = list(from, "expressions") else {
        return Err(unsupported());
    };
    let read = understood(
        relation.get("table").ok_or_else(unsupported)?,
        "table",
        &["name"],
    )?;
    if !identifier(field(read, "name"))?.eq_ignore_ascii_case(table) {
        return Err(unsupported());
    }
    let mut picked: Vec<(usize, Value)> = Vec::new();
    for item in list(select, "expressions") {
        let alias = understood(
            item.get("alias").ok_or_else(unsupported)?,
            "alias",
            &["this", "alias"],
        )?;
        let column = understood(
            field(alias, "this").get("column").ok_or_else(unsupported)?,
            "column",
            &["name", "table"],
        )?;
        if let Ok(qualifier) = identifier(field(column, "table"))
            && !qualifier.eq_ignore_ascii_case(table)
        {
            return Err(unsupported());
        }
        let name = identifier(field(column, "name"))?;
        let at = rows
            .names
            .iter()
            .position(|n| n.eq_ignore_ascii_case(&name))
            .ok_or_else(unsupported)?;
        let output = aliases
            .get(picked.len())
            .unwrap_or_else(|| field(alias, "alias"));
        picked.push((at, output.clone()));
    }
    if aliases.len() > picked.len() {
        return Err(unsupported());
    }
    let mut cells = rows.cells.iter().enumerate();
    let next = || {
        let (index, row) = cells.next().ok_or_else(unsupported)?;
        Ok(Value::Array(
            picked
                .iter()
                .map(|(at, alias)| match index {
                    0 => json!({"alias":{"this":row[*at],"alias":alias}}),
                    _ => row[*at].clone(),
                })
                .collect(),
        ))
    };
    project_rows(rows.source.clone(), next).map(|(out, _)| out)
}

/// Preserve UNION nesting while giving each branch its projected cells.
fn project_rows<F: FnMut() -> Result<Value, Refusal>>(
    mut branch: Value,
    mut next: F,
) -> Result<(Value, F), Refusal> {
    if let Some(union) = branch.get_mut("union") {
        let (left, next) = project_rows(union["left"].take(), next)?;
        let (right, next) = project_rows(union["right"].take(), next)?;
        union["left"] = left;
        union["right"] = right;
        return Ok((branch, next));
    }
    branch["select"]["expressions"] = next()?;
    Ok((branch, next))
}

/// Whether `node` names the relation `name` anywhere.
fn reads(node: &Value, name: &str) -> bool {
    if let Some(table) = node.get("table")
        && identifier(&table["name"]).is_ok_and(|n| n.eq_ignore_ascii_case(name))
    {
        return true;
    }
    match node {
        Value::Object(fields) => fields.values().any(|value| reads(value, name)),
        Value::Array(items) => items.iter().any(|value| reads(value, name)),
        _ => false,
    }
}

/// Whether two trees are equal apart from how the source was spelled or where it was.
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            let kept = |fields: &serde_json::Map<String, Value>| {
                fields
                    .iter()
                    .filter(|(k, _)| !COSMETIC_FIELDS.contains(&k.as_str()))
                    .count()
            };
            kept(x) == kept(y)
                && x.iter()
                    .filter(|(k, _)| !COSMETIC_FIELDS.contains(&k.as_str()))
                    .all(|(k, v)| y.get(k).is_some_and(|w| same(v, w)))
        }
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(v, w)| same(v, w))
        }
        _ => a == b,
    }
}
