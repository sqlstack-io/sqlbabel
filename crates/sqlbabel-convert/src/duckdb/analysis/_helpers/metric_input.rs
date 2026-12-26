//! Read a temporary metric input and the one-row metric query over it as one closed DuckDB query.

use serde_json::{Value, json};
use sqlbabel_syntax::Expression;

use crate::duckdb::analysis::_helpers::one_statement::one_statement;
use crate::duckdb::conversion::_helpers::expressions::casts::{decimal_text_value, target_type};
use crate::duckdb::conversion::_helpers::expressions::temporal::calendar_date;
use crate::duckdb::conversion::_helpers::support::tree::{
    COSMETIC_FIELDS, Payload, field, flag, identifier, list, node_kind, understood,
};
use crate::duckdb::conversion::models::DuckdbType;

/// The query `sql` over the temporary table `setup` creates from literal rows, as one query that reads those rows.
///
/// The table's rows replace each projection of it. A copy of its rows the query defines and never reads is dropped.
/// A scalar subquery that aggregates without grouping gives one row, so a query that only selects it becomes that subquery.
/// `CREATE TABLE AS` evaluates every cell, so each cell must be a value whose cast cannot fail.
pub(crate) fn metric_query(setup: &str, sql: &str) -> Option<Expression> {
    let setup = serde_json::to_value(one_statement(setup).ok()?).ok()?;
    let create = understood(
        setup.get("create_table")?,
        "create_table",
        &["temporary", "name", "as_select"],
    )
    .ok()?;
    let table = understood(field(create, "name"), "table", &["name"]).ok()?;
    let table = identifier(field(table, "name")).ok()?;
    if !flag(create, "temporary") {
        return None;
    }
    let body = field(create, "as_select");
    let rows = literal_rows(body)?;
    let mut query = serde_json::to_value(one_statement(sql).ok()?).ok()?;
    let select = query.get_mut("select")?.as_object_mut()?;
    drop_copies(select, body);
    lift(select)?;
    if !reads(&query, &table) {
        return None;
    }
    replace_reads(&mut query, &table, &rows)?;
    if reads(&query, &table) {
        return None;
    }
    serde_json::from_value(query).ok()
}

struct Rows<'a> {
    names: Vec<String>,
    cells: Vec<Vec<Value>>,
    source: &'a Value,
}

/// The names of the first row and every row's cells, with a star's REPLACE cast applied to each cell it names.
fn literal_rows(body: &Value) -> Option<Rows<'_>> {
    let mut source = body;
    let mut replaced = None;
    if let Some(("select", payload)) = node_kind(body)
        && let Ok(select) = understood(payload, "select", &["expressions", "from"])
        && let [item] = list(select, "expressions")
        && let Some(star) = item.get("star")
    {
        let star = understood(star, "star", &["replace"]).ok()?;
        let [replacement] = list(star, "replace") else {
            return None;
        };
        let alias = understood(replacement, "alias", &["this", "alias"]).ok()?;
        let cast = understood(field(alias, "this").get("cast")?, "cast", &["this", "to"]).ok()?;
        let column = understood(field(cast, "this").get("column")?, "column", &["name"]).ok()?;
        let name = identifier(field(column, "name")).ok()?;
        if !name.eq_ignore_ascii_case(&identifier(field(alias, "alias")).ok()?) {
            return None;
        }
        let from = understood(field(select, "from"), "from", &["expressions"]).ok()?;
        let [relation] = list(from, "expressions") else {
            return None;
        };
        let sub = understood(relation.get("subquery")?, "subquery", &["this"]).ok()?;
        source = field(sub, "this");
        replaced = Some((name, field(alias, "this")));
    }
    let mut branches = Vec::new();
    collect_branches(source, &mut branches)?;
    let mut names = Vec::new();
    let mut rows = Vec::new();
    for (index, branch) in branches.into_iter().enumerate() {
        let select = understood(branch.get("select")?, "select", &["expressions"]).ok()?;
        let mut cells = Vec::new();
        for item in list(select, "expressions") {
            let cell = match item.get("alias") {
                Some(alias) => {
                    let alias = understood(alias, "alias", &["this", "alias"]).ok()?;
                    if index == 0 {
                        let name = identifier(field(alias, "alias")).ok()?;
                        if names.iter().any(|n: &String| n.eq_ignore_ascii_case(&name)) {
                            return None;
                        }
                        names.push(name);
                    }
                    field(alias, "this").clone()
                }
                None if index > 0 => item.clone(),
                None => return None,
            };
            cells.push(cell);
        }
        if cells.len() != names.len() {
            return None;
        }
        if let Some((name, cast)) = &replaced {
            let at = names.iter().position(|n| n.eq_ignore_ascii_case(name))?;
            let cell = &mut cells[at];
            let mut replacement = (*cast).clone();
            replacement["cast"]["this"] = cell.take();
            *cell = replacement;
        }
        if !cells.iter().all(certain_value) {
            return None;
        }
        rows.push(cells);
    }
    Some(Rows {
        names,
        cells: rows,
        source,
    })
}

/// The SELECTs of a UNION ALL, left to right.
fn collect_branches<'a>(node: &'a Value, out: &mut Vec<&'a Value>) -> Option<()> {
    match node_kind(node) {
        Some(("union", payload)) => {
            let union = understood(payload, "union", &["left", "right", "all"]).ok()?;
            if !flag(union, "all") {
                return None;
            }
            collect_branches(field(union, "left"), out)?;
            collect_branches(field(union, "right"), out)
        }
        Some(("select", _)) => {
            out.push(node);
            Some(())
        }
        _ => None,
    }
}

/// Whether evaluating `cell` gives a value without raising: a literal, or a cast of one the target type holds.
fn certain_value(cell: &Value) -> bool {
    let Some(("cast", payload)) = node_kind(cell) else {
        return literal(cell).is_some();
    };
    let Ok(cast) = understood(payload, "cast", &["this", "to"]) else {
        return false;
    };
    let Some((kind, text)) = literal(field(cast, "this")) else {
        return false;
    };
    let Ok(to) = target_type(field(cast, "to")) else {
        return false;
    };
    match (kind, to) {
        ("null", _) => true,
        ("string", DuckdbType::Varchar) | ("boolean", DuckdbType::Boolean) => true,
        ("string", DuckdbType::Date) => calendar_date(&text).is_some(),
        ("number", DuckdbType::Double) => text.parse::<f64>().is_ok_and(f64::is_finite),
        ("number", DuckdbType::Decimal { precision, scale }) => decimal_text_value(&text, scale)
            .is_some_and(|n| n.unsigned_abs() < 10_u128.pow(u32::from(precision))),
        _ => false,
    }
}

/// The kind and text of a literal, a negated number or NULL.
fn literal(node: &Value) -> Option<(&'static str, String)> {
    match node_kind(node)? {
        ("null", _) => Some(("null", String::new())),
        ("boolean", _) => Some(("boolean", String::new())),
        ("neg", payload) => {
            let neg = understood(payload, "neg", &["this"]).ok()?;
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
fn drop_copies(select: &mut Payload, body: &Value) {
    let Some(ctes) = select
        .get("with")
        .and_then(|with| with.get("ctes"))
        .and_then(Value::as_array)
        .cloned()
    else {
        return;
    };
    let mut kept = Vec::new();
    for (index, cte) in ctes.iter().enumerate() {
        let copy = same(&cte["this"], body) && cte["columns"].as_array().is_none_or(Vec::is_empty);
        let read = identifier(&cte["alias"]).map_or(true, |name| {
            let mut rest = Value::Object(select.clone());
            if let Some(others) = rest["with"]["ctes"].as_array_mut() {
                others.remove(index);
            }
            reads(&rest, &name)
        });
        if !copy || read {
            kept.push(cte.clone());
        }
    }
    if kept.is_empty() {
        select.remove("with");
    } else if let Some(with) = select.get_mut("with") {
        with["ctes"] = Value::Array(kept);
    }
}

/// A query that only selects one ungrouped aggregate subquery becomes that subquery under the same name.
fn lift(select: &mut Payload) -> Option<()> {
    let outer = understood(&Value::Object(select.clone()), "select", &["expressions"])
        .ok()?
        .clone();
    let [item] = list(&outer, "expressions") else {
        return None;
    };
    let alias = understood(item.get("alias")?, "alias", &["this", "alias"]).ok()?;
    let sub = understood(field(alias, "this").get("subquery")?, "subquery", &["this"]).ok()?;
    let inner = understood(
        field(sub, "this").get("select")?,
        "select",
        &["expressions", "from", "where_clause"],
    )
    .ok()?;
    let [value] = list(inner, "expressions") else {
        return None;
    };
    let value = match value.get("alias") {
        Some(named) => field(understood(named, "alias", &["this", "alias"]).ok()?, "this").clone(),
        None => value.clone(),
    };
    if !aggregates(&value) {
        return None;
    }
    let lifted = json!({"alias": {"this": value, "alias": field(alias, "alias")}});
    select.insert("expressions".to_owned(), json!([lifted]));
    select.insert("from".to_owned(), field(inner, "from").clone());
    select.insert(
        "where_clause".to_owned(),
        field(inner, "where_clause").clone(),
    );
    Some(())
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

/// Replace each subquery that projects columns of `table` with those columns of its rows.
fn replace_reads(node: &mut Value, table: &str, rows: &Rows<'_>) -> Option<()> {
    if !node["with"].is_null() {
        return None;
    }
    if let Some(sub) = node.get_mut("subquery")
        && let Some(projected) = projection(sub, table, rows)
    {
        sub["this"] = projected;
        sub["column_aliases"] = json!([]);
        return Some(());
    }
    match node {
        Value::Object(fields) => fields
            .values_mut()
            .try_for_each(|value| replace_reads(value, table, rows)),
        Value::Array(items) => items
            .iter_mut()
            .try_for_each(|value| replace_reads(value, table, rows)),
        _ => Some(()),
    }
}

/// The rows of `SELECT t.a AS a, ... FROM t`, as a UNION ALL of literal rows with those names.
fn projection(sub: &Value, table: &str, rows: &Rows<'_>) -> Option<Value> {
    let aliases = sub["column_aliases"].as_array()?;
    let select = understood(
        sub["this"].get("select")?,
        "select",
        &["expressions", "from"],
    )
    .ok()?;
    let from = understood(field(select, "from"), "from", &["expressions"]).ok()?;
    let [relation] = list(from, "expressions") else {
        return None;
    };
    let read = understood(relation.get("table")?, "table", &["name"]).ok()?;
    if !identifier(field(read, "name"))
        .ok()?
        .eq_ignore_ascii_case(table)
    {
        return None;
    }
    let mut picked = Vec::new();
    for item in list(select, "expressions") {
        let alias = understood(item.get("alias")?, "alias", &["this", "alias"]).ok()?;
        let column = understood(
            field(alias, "this").get("column")?,
            "column",
            &["name", "table"],
        )
        .ok()?;
        if let Ok(qualifier) = identifier(field(column, "table"))
            && !qualifier.eq_ignore_ascii_case(table)
        {
            return None;
        }
        let name = identifier(field(column, "name")).ok()?;
        let at = rows
            .names
            .iter()
            .position(|n| n.eq_ignore_ascii_case(&name))?;
        let output = aliases
            .get(picked.len())
            .unwrap_or_else(|| field(alias, "alias"));
        picked.push((at, output.clone()));
    }
    if aliases.len() > picked.len() {
        return None;
    }
    let mut out = rows.source.clone();
    project_rows(&mut out, &picked, &mut rows.cells.iter().enumerate())?;
    Some(out)
}

/// Keep the original UNION nesting, since each pair of branches finds its own common type.
fn project_rows(
    branch: &mut Value,
    picked: &[(usize, Value)],
    rows: &mut std::iter::Enumerate<std::slice::Iter<'_, Vec<Value>>>,
) -> Option<()> {
    if let Some(union) = branch.get_mut("union") {
        project_rows(&mut union["left"], picked, rows)?;
        return project_rows(&mut union["right"], picked, rows);
    }
    let (index, row) = rows.next()?;
    branch["select"]["expressions"] = Value::Array(
        picked
            .iter()
            .map(|(at, alias)| match index {
                0 => json!({"alias": {"this": row[*at], "alias": alias}}),
                _ => row[*at].clone(),
            })
            .collect(),
    );
    Some(())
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
