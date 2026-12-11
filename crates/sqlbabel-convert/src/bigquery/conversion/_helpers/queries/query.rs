//! A query to DuckDB: the input fixture, one query block over it, and its clauses.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::bigquery::conversion::_helpers::expressions::dispatch::{
    coerced, common_type, expression, rendered,
};
use crate::bigquery::conversion::_helpers::functions::arrays::written;
use crate::bigquery::conversion::_helpers::functions::windows::specification;
use crate::bigquery::conversion::_helpers::queries::gap_fill::gap_fill;
use crate::bigquery::conversion::_helpers::queries::grouping::{
    group_by, groups_under_all, keyable,
};
use crate::bigquery::conversion::_helpers::support::scope::{Columns, Scope, Site};
use crate::bigquery::conversion::_helpers::support::tree::{
    Payload, field, flag, identifier, list, node_kind, outside, quoted, refused, understood,
};
use crate::bigquery::conversion::constants::{FIXTURE_RULE, QUERY_RULE};
use crate::bigquery::conversion::models::{BigqueryType, Emitted};

/// The DuckDB SQL of a statement and its result columns, or the refusal of its first unhandled part.
pub(crate) fn statement(node: &Value, log: &ProvenanceLog) -> Result<(String, Columns), Refusal> {
    match node_kind(node) {
        Some(("select", payload)) => select(payload, log),
        Some((kind, _)) => Err(refused(
            kind,
            format!("no rule converts a {kind} statement"),
        )),
        None => Err(refused(
            "statement",
            "the statement is no single node".to_owned(),
        )),
    }
}

/// One query block: `[WITH input AS (...)] SELECT ... [FROM input]` and its filter, grouping, ordering and row-count clauses.
fn select(payload: &Value, log: &ProvenanceLog) -> Result<(String, Columns), Refusal> {
    let select = understood(
        payload,
        "select",
        &[
            "expressions",
            "from",
            "where_clause",
            "group_by",
            "having",
            "qualify",
            "order_by",
            "limit",
            "offset",
            "distinct",
            "with",
            "windows",
        ],
    )?;
    let _rule = log.rule(QUERY_RULE);
    let (prefix, fixture) = match field(select, "with") {
        Value::Null => (String::new(), None),
        with => {
            let (sql, name, columns) = input_fixture(with, log)?;
            (sql, Some((name, columns)))
        }
    };
    let (columns, source) = match (field(select, "from"), &fixture) {
        (Value::Null, _) => (Vec::new(), None),
        (from, Some((name, columns))) if reads(from, name)? => {
            (columns.clone(), Some(quoted(name)))
        }
        (from, Some((name, columns))) => match gap_fill(from, (name, columns), log)? {
            Some((sql, columns)) => (columns, Some(sql)),
            None => return Err(other_relation()),
        },
        _ => return Err(other_relation()),
    };
    let mut scope = Scope {
        columns,
        ..Scope::default()
    };
    for window in list(select, "windows") {
        let window = understood(window, "window", &["name", "spec"])?;
        scope.windows.push((
            identifier(field(window, "name"))?,
            field(window, "spec").clone(),
        ));
    }
    let mut outputs: Vec<(String, Emitted)> = Vec::new();
    let mut keyed: Vec<bool> = Vec::new();
    for item in list(select, "expressions") {
        if let Some(("star", star)) = node_kind(item) {
            understood(star, "star", &[])?;
            outputs.extend(scope.columns.iter().map(column_output));
            keyed.resize(outputs.len(), true);
            continue;
        }
        keyed.push(groups_under_all(item));
        let site = Site {
            log,
            scope: &scope,
            outputs: false,
        };
        outputs.push(projected(item, site)?);
    }
    if outputs.is_empty() {
        return Err(refused("select", "the query projects nothing".to_owned()));
    }
    let items: Vec<String> = outputs
        .iter()
        .map(|(name, emitted)| format!("{} AS {}", output(emitted), quoted(name)))
        .collect();
    let distinct = flag(select, "distinct");
    if distinct {
        for (_, emitted) in &outputs {
            keyable(emitted.data_type)?;
        }
    }
    let mut sql = format!(
        "{prefix}SELECT {}{}",
        ["", "DISTINCT "][usize::from(distinct)],
        items.join(", ")
    );
    if let Some(source) = source {
        sql.push_str(&format!(" FROM {source}"));
    }
    let row = Site {
        log,
        scope: &scope,
        outputs: false,
    };
    if let Some(filter) = clause(select, "where_clause")? {
        let condition = expression(filter, row)?;
        match condition.data_type {
            BigqueryType::Bool | BigqueryType::Null => {
                sql.push_str(&format!(" WHERE {}", condition.sql));
            }
            data_type => {
                return Err(outside(
                    "where",
                    format!("WHERE reads a BOOL, not {}", data_type.name()),
                ));
            }
        }
    }
    if let Some(keys) = select.get("group_by").filter(|keys| !keys.is_null()) {
        sql.push_str(&format!(
            " GROUP BY {}",
            group_by(keys, &outputs, &keyed, row)?
        ));
    }
    if let Some((name, emitted)) = outputs
        .iter()
        .find(|(_, emitted)| emitted.data_type.range_element().is_some())
    {
        return Err(outside(
            "select",
            format!(
                "`{name}` is a {}: DuckDB has no range type, so no DuckDB value compares with it",
                emitted.data_type.name()
            ),
        ));
    }
    let columns: Columns = outputs
        .iter()
        .map(|(name, emitted)| (name.clone(), result_type(emitted.data_type)))
        .collect();
    let shadowed = shadowing(&outputs, &scope.columns);
    scope.outputs = outputs;
    let named = Site {
        log,
        scope: &scope,
        outputs: true,
    };
    let rows = Site {
        log,
        scope: &scope,
        outputs: false,
    };
    let mut windows: Vec<String> = Vec::new();
    for (name, spec) in &scope.windows {
        windows.push(format!(
            "{} AS {}",
            quoted(name),
            specification(spec, rows)?.sql
        ));
    }
    for (name, keyword) in [("having", "HAVING"), ("qualify", "QUALIFY")] {
        if matches!(name, "qualify") && !windows.is_empty() {
            sql.push_str(&format!(" WINDOW {}", windows.join(", ")));
        }
        if let Some(filter) = clause(select, name)? {
            if let Some(output) = &shadowed {
                return Err(outside(
                    name,
                    format!(
                        "the select item `{output}` shares its name with a column {keyword} could read"
                    ),
                ));
            }
            let condition = expression(filter, named)?;
            if !matches!(condition.data_type, BigqueryType::Bool | BigqueryType::Null) {
                return Err(outside(
                    name,
                    format!("{keyword} reads a BOOL, not {}", condition.data_type.name()),
                ));
            }
            sql.push_str(&format!(" {keyword} {}", condition.sql));
        }
    }
    if let Some(order_by) = select.get("order_by").filter(|order| !order.is_null()) {
        sql.push_str(&format!(" ORDER BY {}", order(order_by, named)?));
    }
    for (name, keyword) in [("limit", "LIMIT"), ("offset", "OFFSET")] {
        if let Some(count) = clause(select, name)? {
            sql.push_str(&format!(" {keyword} {}", row_count(count, name)?));
        }
    }
    Ok((sql, columns))
}

/// A select item whose name is also a column's but which is not that column, so a bare name could mean either.
fn shadowing(outputs: &[(String, Emitted)], columns: &Columns) -> Option<String> {
    for (name, emitted) in outputs {
        for (column, _) in columns.iter() {
            if column.eq_ignore_ascii_case(name) && emitted.sql != quoted(column) {
                return Some(name.clone());
            }
        }
    }
    None
}

/// An aggregate's or a window's ORDER BY keys as [`order`] writes them, refused when one is a constant.
pub(crate) fn key_order(keys: &Value, site: Site<'_>) -> Result<String, Refusal> {
    let constant = keys.as_array().is_some_and(|keys| {
        keys.iter()
            .any(|key| matches!(node_kind(&key["this"]), Some(("literal", _))))
    });
    match constant {
        true => Err(outside(
            "ordered",
            "no rule orders by a constant, which BigQuery and DuckDB need not read alike"
                .to_owned(),
        )),
        false => order(&serde_json::json!({ "expressions": keys }), site),
    }
}

/// A LIMIT or OFFSET count, which BigQuery takes as a non-negative integer literal.
fn row_count(count: &Value, name: &str) -> Result<String, Refusal> {
    match node_kind(count) {
        Some(("literal", literal))
            if literal.get("literal_type").and_then(Value::as_str) == Some("number") =>
        {
            match literal.get("value").and_then(Value::as_str) {
                Some(digits)
                    if !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit()) =>
                {
                    Ok(digits.to_owned())
                }
                _ => Err(refused(name, format!("no rule converts this {name} count"))),
            }
        }
        _ => Err(refused(
            name,
            format!("no rule converts a {name} count other than an integer literal"),
        )),
    }
}

/// The refusal of FROM reading anything but the input fixture or GAP_FILL over it.
fn other_relation() -> Refusal {
    refused(
        "from",
        "no rule reads a relation other than the input fixture".to_owned(),
    )
}

/// A column `SELECT *` projects, read by its name.
fn column_output((name, data_type): &(String, BigqueryType)) -> (String, Emitted) {
    (
        name.clone(),
        Emitted {
            sql: quoted(name),
            data_type: *data_type,
            constant: None,
        },
    )
}

/// The type a result column has: a bare NULL is INT64.
fn result_type(data_type: BigqueryType) -> BigqueryType {
    match data_type {
        BigqueryType::Null => BigqueryType::Int64,
        data_type => data_type,
    }
}

/// A result column's DuckDB SQL, typed as BigQuery types the column.
fn output(emitted: &Emitted) -> String {
    let data_type = result_type(emitted.data_type);
    match (emitted.data_type, emitted.constant.is_some()) {
        (BigqueryType::Null, _) => format!("CAST(NULL AS {})", data_type.duckdb_name()),
        (array, _) if array.array_element().is_some() => written(emitted),
        (_, true) => rendered(emitted),
        _ => emitted.sql.clone(),
    }
}

/// A clause's expression, `None` when the clause is absent.
fn clause<'a>(select: &'a Payload, name: &str) -> Result<Option<&'a Value>, Refusal> {
    match field(select, name) {
        Value::Null => Ok(None),
        node => Ok(Some(field(understood(node, name, &["this"])?, "this"))),
    }
}

/// Whether `FROM` reads the one relation `name`, unaliased.
fn reads(from: &Value, name: &str) -> Result<bool, Refusal> {
    let from = understood(from, "from", &["expressions"])?;
    let [source] = list(from, "expressions") else {
        return Ok(false);
    };
    let Some(("table", table)) = node_kind(source) else {
        return Ok(false);
    };
    let table = understood(table, "table", &["name"])?;
    Ok(identifier(field(table, "name"))?.eq_ignore_ascii_case(name))
}

/// One select-list item: `expression AS name`, or a column read by its name.
fn projected(item: &Value, site: Site<'_>) -> Result<(String, Emitted), Refusal> {
    match node_kind(item) {
        Some(("alias", alias)) => {
            let alias = understood(alias, "alias", &["this", "alias"])?;
            Ok((
                identifier(field(alias, "alias"))?,
                expression(field(alias, "this"), site)?,
            ))
        }
        Some(("column", column)) => {
            let name = identifier(field(understood(column, "column", &["name"])?, "name"))?;
            Ok((name, expression(item, site)?))
        }
        _ => Err(refused(
            "select",
            "no rule names a select-list expression without an alias".to_owned(),
        )),
    }
}

/// `ORDER BY` keys, each with its direction; NULLs sort as the session's null order puts them, which the policy pins to BigQuery's.
pub(crate) fn order(order_by: &Value, site: Site<'_>) -> Result<String, Refusal> {
    let order_by = understood(order_by, "order_by", &["expressions"])?;
    let mut keys: Vec<String> = Vec::new();
    for ordered in list(order_by, "expressions") {
        let ordered = understood(ordered, "ordered", &["this", "desc", "nulls_first"])?;
        let nulls = match field(ordered, "nulls_first").as_bool() {
            Some(true) => " NULLS FIRST",
            Some(false) => " NULLS LAST",
            None => "",
        };
        let key = expression(field(ordered, "this"), site)?;
        if key.data_type == BigqueryType::Float64 {
            return Err(outside(
                "ordered",
                "no rule orders FLOAT64 values, which may be NaN".to_owned(),
            ));
        }
        let direction = ["", " DESC"][usize::from(flag(ordered, "desc"))];
        keys.push(format!("{}{direction}{nulls}", key.sql));
    }
    Ok(keys.join(", "))
}

/// The input fixture `WITH input AS (SELECT 1 AS ordinal, CAST(v AS T) AS x1 UNION ALL SELECT 2, ...)` as DuckDB `VALUES`, each column of its one BigQuery type.
fn input_fixture(with: &Value, log: &ProvenanceLog) -> Result<(String, String, Columns), Refusal> {
    let with = understood(with, "with", &["ctes", "alias_first"])?;
    let [cte] = list(with, "ctes") else {
        return Err(refused(
            "with",
            "no rule converts a WITH clause other than the input fixture".to_owned(),
        ));
    };
    let cte = understood(cte, "cte", &["alias", "this", "alias_first"])?;
    let name = identifier(field(cte, "alias"))?;
    let _rule = log.rule(FIXTURE_RULE);
    let selects = union_rows(field(cte, "this"))?;
    let cells = Scope::default();
    let site = Site {
        log,
        scope: &cells,
        outputs: false,
    };
    let mut names: Vec<String> = Vec::new();
    let mut rows: Vec<Vec<Emitted>> = Vec::new();
    for (index, select) in selects.iter().enumerate() {
        let select = understood(select, "select", &["expressions"])?;
        let mut row: Vec<Emitted> = Vec::new();
        for item in list(select, "expressions") {
            let value = match (index, node_kind(item)) {
                (0, Some(("alias", alias))) => {
                    let alias = understood(alias, "alias", &["this", "alias"])?;
                    names.push(identifier(field(alias, "alias"))?);
                    expression(field(alias, "this"), site)?
                }
                (0, _) => return Err(not_fixture(&name)),
                _ => expression(item, site)?,
            };
            if value.constant.is_none() {
                return Err(not_fixture(&name));
            }
            row.push(value);
        }
        rows.push(row);
    }
    let width = names.len();
    if width == 0 || rows.iter().any(|row| row.len() != width) {
        return Err(not_fixture(&name));
    }
    let mut columns: Columns = Vec::new();
    for (index, column) in names.iter().enumerate() {
        let cells: Vec<Emitted> = rows.iter().map(|row| row[index].clone()).collect();
        match common_type(&cells) {
            Some(data_type) if data_type != BigqueryType::Null => {
                columns.push((column.clone(), data_type));
            }
            _ => return Err(not_fixture(&name)),
        }
    }
    let values: Vec<String> = rows
        .iter()
        .enumerate()
        .map(|(index, row)| fixture_row(index, row, &columns))
        .collect();
    let quoted_names: Vec<String> = names.iter().map(|column| quoted(column)).collect();
    Ok((
        format!(
            "WITH {}({}) AS (VALUES {}) ",
            quoted(&name),
            quoted_names.join(", "),
            values.join(", ")
        ),
        name,
        columns,
    ))
}

/// A fixture row as a `VALUES` tuple, the first row's cells typed.
fn fixture_row(index: usize, row: &[Emitted], columns: &Columns) -> String {
    let mut cells: Vec<String> = Vec::new();
    for (cell, (_, data_type)) in row.iter().zip(columns) {
        let cell = coerced(cell, *data_type);
        cells.push(match index {
            0 => typed_cell(&cell, *data_type),
            _ => cell.sql,
        });
    }
    format!("({})", cells.join(", "))
}

/// A fixture cell of the first row, cast so DuckDB types the column as BigQuery does; the later rows take that type.
fn typed_cell(cell: &Emitted, data_type: BigqueryType) -> String {
    let duckdb = data_type.duckdb_name();
    match cell.sql.starts_with("CAST(") && cell.sql.ends_with(&format!(" AS {duckdb})")) {
        true => cell.sql.clone(),
        false => format!("CAST({} AS {duckdb})", cell.sql),
    }
}

/// The one-row `SELECT`s of a `UNION ALL` chain, left to right.
fn union_rows(node: &Value) -> Result<Vec<&Value>, Refusal> {
    match node_kind(node) {
        Some(("select", select)) => Ok(vec![select]),
        Some(("union", union)) => {
            let union = understood(union, "union", &["left", "right", "all"])?;
            if !flag(union, "all") {
                return Err(refused(
                    "union",
                    "the input fixture is a UNION ALL".to_owned(),
                ));
            }
            let mut rows = union_rows(field(union, "left"))?;
            rows.extend(union_rows(field(union, "right"))?);
            Ok(rows)
        }
        _ => Err(refused(
            "cte",
            "no rule converts a common table other than the input fixture".to_owned(),
        )),
    }
}

fn not_fixture(name: &str) -> Refusal {
    refused(
        "cte",
        format!("no rule converts `{name}` unless each row selects named constants"),
    )
}
