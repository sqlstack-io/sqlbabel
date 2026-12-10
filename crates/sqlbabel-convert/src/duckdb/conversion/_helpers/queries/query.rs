//! A query to BigQuery: the input fixture, one query block over it, and its clauses.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::expressions::dispatch::expression;
use crate::duckdb::conversion::_helpers::expressions::lists::returned;
use crate::duckdb::conversion::_helpers::support::scope::{Columns, Scope, Site};
use crate::duckdb::conversion::_helpers::support::text::{constant_sql, quoted};
use crate::duckdb::conversion::_helpers::support::tree::{
    field, flag, identifier, list, node_kind, outside, refused, understood,
};
use crate::duckdb::conversion::constants::{FIXTURE_RULE, QUERY_RULE};
use crate::duckdb::conversion::models::{Constant, DuckdbOptions, DuckdbType, Emitted, Field};

/// The BigQuery SQL of a statement and its result columns, or the refusal of its first unhandled part.
pub(crate) fn statement(
    node: &Value,
    log: &ProvenanceLog,
    options: DuckdbOptions,
) -> Result<(String, Columns), Refusal> {
    match node_kind(node) {
        Some(("select", payload)) => select(payload, log, options),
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

/// One query block: `[WITH input AS (...)] SELECT ... [FROM input] [WHERE ...] [ORDER BY ...]`.
fn select(
    payload: &Value,
    log: &ProvenanceLog,
    options: DuckdbOptions,
) -> Result<(String, Columns), Refusal> {
    let select = understood(
        payload,
        "select",
        &["expressions", "from", "where_clause", "order_by", "with"],
    )?;
    let _rule = log.rule(QUERY_RULE);
    let (prefix, fixture) = match field(select, "with") {
        Value::Null => (String::new(), None),
        with => {
            let (sql, fixture) = input_fixture(with, log, options)?;
            (sql, Some(fixture))
        }
    };
    let mut scope = match (field(select, "from"), fixture) {
        (Value::Null, _) => Scope::default(),
        (from, Some(fixture)) => {
            match reads(from, fixture.relation.as_deref().unwrap_or_default())? {
                Some(alias) => Scope { alias, ..fixture },
                None => {
                    return Err(refused(
                        "from",
                        "no rule reads a relation other than the input fixture".to_owned(),
                    ));
                }
            }
        }
        _ => {
            return Err(refused(
                "from",
                "no rule reads a relation other than the input fixture".to_owned(),
            ));
        }
    };
    let mut outputs: Vec<(String, Emitted)> = Vec::new();
    for item in list(select, "expressions") {
        if let Some(("star", star)) = node_kind(item) {
            understood(star, "star", &[])?;
            for (name, _) in &scope.columns {
                let read = scope.read(name).map_err(|reason| refused("star", reason))?;
                outputs.push((name.clone(), read));
            }
            continue;
        }
        let site = Site {
            log,
            scope: &scope,
            outputs: false,
            options,
        };
        let (name, value) = projected(item, site)?;
        outputs.push((name, returned(value, site)));
    }
    if outputs.is_empty() {
        return Err(refused("select", "the query projects nothing".to_owned()));
    }
    for (index, (name, _)) in outputs.iter().enumerate() {
        if outputs[..index]
            .iter()
            .any(|(other, _)| other.eq_ignore_ascii_case(name))
        {
            return Err(outside(
                "select",
                format!("the query names two results `{name}`, which BigQuery rejects"),
            ));
        }
    }
    let items: Vec<String> = outputs
        .iter()
        .map(|(name, emitted)| output(name, emitted))
        .collect();
    let mut sql = format!("{prefix}SELECT {}", items.join(", "));
    if let Some(relation) = &scope.relation {
        sql.push_str(&format!(" FROM {}", quoted(relation)));
    }
    let row = Site {
        log,
        scope: &scope,
        outputs: false,
        options,
    };
    if let Some(filter) = clause(select, "where_clause")? {
        let condition = expression(filter, row)?;
        match condition.data_type {
            DuckdbType::Boolean | DuckdbType::Null => {
                sql.push_str(&format!(" WHERE {}", condition.sql));
            }
            data_type => {
                return Err(outside(
                    "where",
                    format!(
                        "WHERE reads a BOOLEAN, and DuckDB casts the {} first",
                        data_type.name()
                    ),
                ));
            }
        }
    }
    let columns: Columns = outputs
        .iter()
        .map(|(name, emitted)| (name.clone(), result_type(emitted.data_type)))
        .collect();
    scope.outputs = outputs;
    if let Some(order_by) = select.get("order_by").filter(|order| !order.is_null()) {
        let ordering = Site {
            log,
            scope: &scope,
            outputs: true,
            options,
        };
        sql.push_str(&format!(" ORDER BY {}", order(order_by, ordering)?));
    }
    Ok((sql, columns))
}

/// A result column: `expression AS name`, or the column alone when it is read under its own name.
fn output(name: &str, emitted: &Emitted) -> String {
    let name = quoted(name);
    match (&emitted.constant, emitted.data_type) {
        (Some(Constant::Null), DuckdbType::Null) => format!("CAST(NULL AS INT64) AS {name}"),
        _ if emitted.sql == name => name,
        _ => format!("{} AS {name}", emitted.sql),
    }
}

/// The type DuckDB gives a result column: a bare NULL is its own type, which BigQuery returns as INT64.
fn result_type(data_type: DuckdbType) -> DuckdbType {
    data_type
}

/// A clause's expression, `None` when the clause is absent.
fn clause<'a>(
    select: &'a serde_json::Map<String, Value>,
    name: &str,
) -> Result<Option<&'a Value>, Refusal> {
    match field(select, name) {
        Value::Null => Ok(None),
        node => Ok(Some(field(understood(node, name, &["this"])?, "this"))),
    }
}

/// The alias `FROM` gives the one relation `name` when it reads it, `Some(None)` when unaliased, `None` when it reads another.
fn reads(from: &Value, name: &str) -> Result<Option<Option<String>>, Refusal> {
    let from = understood(from, "from", &["expressions"])?;
    let [source] = list(from, "expressions") else {
        return Ok(None);
    };
    let Some(("table", table)) = node_kind(source) else {
        return Ok(None);
    };
    let table = understood(table, "table", &["name", "alias", "alias_explicit_as"])?;
    if !identifier(field(table, "name"))?.eq_ignore_ascii_case(name) {
        return Ok(None);
    }
    match field(table, "alias") {
        Value::Null => Ok(Some(None)),
        alias => Ok(Some(Some(identifier(alias)?))),
    }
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
            let name = identifier(field(understood(column, "column", &["name", "table"])?, "name"))?;
            Ok((name, expression(item, site)?))
        }
        _ => Err(refused(
            "select",
            "no rule names a select-list expression without an alias, which DuckDB names by its text".to_owned(),
        )),
    }
}

/// `ORDER BY` keys, NULLs last as DuckDB sorts them unless the key is never NULL.
fn order(order_by: &Value, site: Site<'_>) -> Result<String, Refusal> {
    let order_by = understood(order_by, "order_by", &["expressions"])?;
    let mut keys: Vec<String> = Vec::new();
    for ordered in list(order_by, "expressions") {
        let ordered = understood(ordered, "ordered", &["this", "desc", "nulls_first"])?;
        let key = expression(field(ordered, "this"), site)?;
        if key.data_type == DuckdbType::Double {
            return Err(outside(
                "ordered",
                "DuckDB sorts NaN above every DOUBLE and BigQuery below, so no rule orders DOUBLEs"
                    .to_owned(),
            ));
        }
        let nulls_first = match field(ordered, "nulls_first") {
            Value::Bool(first) => *first,
            _ => false,
        };
        let never_null = site
            .scope
            .never_null
            .iter()
            .any(|name| quoted(name) == key.sql);
        let mut text = key.sql.clone();
        if flag(ordered, "desc") {
            text.push_str(" DESC");
        }
        match (never_null, nulls_first, flag(ordered, "desc")) {
            (true, _, _) | (false, false, true) => {}
            (false, false, false) => text.push_str(" NULLS LAST"),
            (false, true, _) => text.push_str(" NULLS FIRST"),
        }
        keys.push(text);
    }
    Ok(keys.join(", "))
}

/// The input fixture `WITH input AS (SELECT 1 AS ordinal, CAST(v AS T) AS x1 UNION ALL ...)`, as BigQuery reads it.
fn input_fixture(
    with: &Value,
    log: &ProvenanceLog,
    options: DuckdbOptions,
) -> Result<(String, Scope), Refusal> {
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
        options,
    };
    let mut names: Vec<String> = Vec::new();
    let mut rows: Vec<Vec<Emitted>> = Vec::new();
    for (index, select) in selects.iter().enumerate() {
        let select = understood(select, "select", &["expressions"])?;
        let mut row: Vec<Emitted> = Vec::new();
        for item in list(select, "expressions") {
            let value = match node_kind(item) {
                Some(("alias", alias)) => {
                    let alias = understood(alias, "alias", &["this", "alias"])?;
                    if index == 0 {
                        names.push(identifier(field(alias, "alias"))?);
                    }
                    expression(field(alias, "this"), site)?
                }
                _ if index == 0 => return Err(not_fixture(&name)),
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
    let mut never_null: Vec<String> = Vec::new();
    let mut structs: Vec<(String, Vec<Field>)> = Vec::new();
    for (index, column) in names.iter().enumerate() {
        let mut types = rows
            .iter()
            .map(|row| row[index].data_type)
            .filter(|data_type| *data_type != DuckdbType::Null);
        let data_type = types.next().ok_or_else(|| not_fixture(&name))?;
        if types.any(|other| other != data_type) {
            return Err(not_fixture(&name));
        }
        if data_type == DuckdbType::Struct {
            structs.push((
                column.clone(),
                struct_layout(&rows, index).ok_or_else(|| not_fixture(&name))?,
            ));
        }
        if rows
            .iter()
            .all(|row| row[index].constant != Some(Constant::Null))
        {
            never_null.push(column.clone());
        }
        columns.push((column.clone(), data_type));
    }
    let selects: Vec<String> = rows
        .iter()
        .enumerate()
        .map(|(index, row)| fixture_select(index, row, &columns))
        .collect();
    let scope = Scope {
        columns,
        relation: Some(name.clone()),
        alias: None,
        outputs: Vec::new(),
        never_null,
        bound: Vec::new(),
        aliases: Vec::new(),
        structs,
    };
    Ok((
        format!(
            "WITH {} AS ({}) ",
            quoted(&name),
            selects.join(" UNION ALL ")
        ),
        scope,
    ))
}

/// The `SELECT`s a `UNION ALL` chain joins, in order.
fn union_rows(node: &Value) -> Result<Vec<&Value>, Refusal> {
    match node_kind(node) {
        Some(("select", select)) => Ok(vec![select]),
        Some(("union", union)) => {
            let union = understood(union, "union", &["left", "right", "all"])?;
            if !flag(union, "all") {
                return Err(refused(
                    "union",
                    "the input fixture joins its rows with UNION ALL".to_owned(),
                ));
            }
            let mut rows = union_rows(field(union, "left"))?;
            rows.extend(union_rows(field(union, "right"))?);
            Ok(rows)
        }
        _ => Err(refused(
            "with",
            "the input fixture is a UNION ALL of one-row SELECTs".to_owned(),
        )),
    }
}

/// One fixture row as a `SELECT` of its constants, the first row naming the columns.
fn fixture_select(index: usize, row: &[Emitted], columns: &Columns) -> String {
    let cells: Vec<String> = row
        .iter()
        .zip(columns)
        .map(|(cell, (column, data_type))| {
            let value = match data_type {
                DuckdbType::Struct => cell.sql.clone(),
                _ => constant_sql(
                    cell.constant.as_ref().unwrap_or(&Constant::Null),
                    *data_type,
                ),
            };
            match index {
                0 => format!("{value} AS {}", quoted(column)),
                _ => value,
            }
        })
        .collect();
    format!("SELECT {}", cells.join(", "))
}

/// The fields every STRUCT cell of column `index` has, with no SQL; `None` where two differ or a field holds no type.
fn struct_layout(rows: &[Vec<Emitted>], index: usize) -> Option<Vec<Field>> {
    let layouts: Vec<Vec<Field>> = rows.iter().map(|row| layout(&row[index].fields)).collect();
    let first = layouts.first()?;
    let typed = !first.is_empty()
        && first
            .iter()
            .all(|member| member.data_type != DuckdbType::Null);
    (typed && layouts.iter().all(|layout| layout == first)).then(|| first.clone())
}

/// `fields` with no SQL: their names and types.
fn layout(fields: &[Field]) -> Vec<Field> {
    fields
        .iter()
        .map(|member| Field {
            sql: String::new(),
            ..member.clone()
        })
        .collect()
}

fn not_fixture(name: &str) -> Refusal {
    refused(
        "with",
        format!(
            "`{name}` is no input fixture: one-row SELECTs of typed constants, each column of one type"
        ),
    )
}
