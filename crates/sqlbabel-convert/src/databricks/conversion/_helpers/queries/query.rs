//! A query to DuckDB: the input fixture, one query block over it, and its clauses.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::databricks::conversion::_helpers::expressions::dispatch::expression;
use crate::databricks::conversion::_helpers::expressions::operators::{as_type, common_type};
use crate::databricks::conversion::_helpers::expressions::windows::{inlined_windows, spelled};
use crate::databricks::conversion::_helpers::functions::intervals::interval_text;
use crate::databricks::conversion::_helpers::support::scope::{Columns, Scope, Site};
use crate::databricks::conversion::_helpers::support::tree::{
    digits_value, field, flag, identifier, list, node_kind, outside, quoted, refused, understood,
};
use crate::databricks::conversion::constants::{
    CALENDAR_EQUALITY, CONTROL_CHARACTERS, CONTROL_ERROR, FIXTURE_RULE, FLOAT_ELEMENTS,
    LAMBDA_ELEMENT, ORDER_RULE, RENDERED_ELEMENTS, SELECT_RULE, WINDOW_KIND,
};
use crate::databricks::conversion::models::{DatabricksType, Element, Emitted};

/// A common table expression: its name as written, its DuckDB definition and its columns.
struct Table {
    name: String,
    sql: String,
    columns: Columns,
}

/// The DuckDB SQL of a statement and its result columns, or the refusal of its first unhandled part.
pub(crate) fn statement(
    node: &Value,
    log: &ProvenanceLog,
) -> Result<(String, Vec<(String, DatabricksType)>), Refusal> {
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

/// One query block: `[WITH input AS (...)] SELECT ... [FROM ...] [WHERE] [GROUP BY] [HAVING] ...`.
fn select(
    payload: &Value,
    log: &ProvenanceLog,
) -> Result<(String, Vec<(String, DatabricksType)>), Refusal> {
    let select = understood(
        payload,
        "select",
        &[
            "expressions",
            "from",
            "where_clause",
            "group_by",
            "having",
            "order_by",
            "limit",
            "distinct",
            "with",
            "qualify",
            "windows",
        ],
    )?;
    let inlined = inlined_windows(select)?;
    let select = inlined.as_ref().unwrap_or(select);
    let _rule = log.rule(SELECT_RULE);
    let sources_start = log.divergence_mark();
    let tables = match field(select, "with") {
        Value::Null => Vec::new(),
        with => common_tables(with, log)?,
    };
    let mut scope = from(field(select, "from"), &tables)?;
    let sources = sources_start..log.divergence_mark();
    let mut sql = String::new();
    if !tables.is_empty() {
        let definitions: Vec<&str> = tables.iter().map(|table| table.sql.as_str()).collect();
        sql.push_str(&format!("WITH {} ", definitions.join(", ")));
    }
    sql.push_str(match flag(select, "distinct") {
        true => "SELECT DISTINCT ",
        false => "SELECT ",
    });
    let windows = [field(select, "group_by"), field(select, "having")]
        .iter()
        .all(|clause| clause.is_null());
    let mut outputs: Vec<(String, Emitted)> = Vec::new();
    for item in list(select, "expressions") {
        let projection = Site {
            log,
            scope: &scope,
            aggregates: true,
            outputs: false,
            windows,
            order_free: false,
        };
        let mark = log.divergence_mark();
        let first = outputs.len();
        outputs.extend(projected(item, projection)?);
        for column in first..outputs.len() {
            log.column_divergences(mark..usize::MAX, column);
        }
    }
    for column in 0..outputs.len() {
        log.column_divergences(sources.clone(), column);
    }
    if outputs.is_empty() {
        return Err(refused("select", "the query projects nothing".to_owned()));
    }
    if flag(select, "distinct")
        && outputs
            .iter()
            .any(|(_, emitted)| emitted.data_type == DatabricksType::CalendarInterval)
    {
        return Err(refused("distinct", CALENDAR_EQUALITY.to_owned()));
    }
    let items: Vec<String> = outputs
        .iter()
        .map(|(name, emitted)| format!("{} AS {}", rendered(emitted), quoted(name)))
        .collect();
    sql.push_str(&items.join(", "));
    if let Some(relation) = &scope.relation {
        let table = tables
            .iter()
            .find(|table| table.name.eq_ignore_ascii_case(relation))
            .map_or(relation.as_str(), |table| table.name.as_str());
        sql.push_str(&format!(" FROM {}", quoted(table)));
        if table != relation {
            sql.push_str(&format!(" AS {}", quoted(relation)));
        }
    }
    let row = Site {
        log,
        scope: &scope,
        aggregates: false,
        outputs: false,
        windows: false,
        order_free: false,
    };
    if let Some(filter) = clause(select, "where_clause")? {
        sql.push_str(&format!(" WHERE {}", condition(filter, row, "where")?));
    }
    if let Some(group_by) = select.get("group_by").filter(|group| !group.is_null()) {
        let group = understood(group_by, "group_by", &["expressions"])?;
        let mut keys: Vec<String> = Vec::new();
        for key in list(group, "expressions") {
            let key = not_positional(expression(key, row)?, "group_by")?;
            if key.data_type == DatabricksType::CalendarInterval {
                return Err(refused("group_by", CALENDAR_EQUALITY.to_owned()));
            }
            if matches!(key.data_type, DatabricksType::Array(element) if element.is_float()) {
                return Err(refused("group_by", FLOAT_ELEMENTS.to_owned()));
            }
            if let DatabricksType::Map(..) = key.data_type {
                return Err(outside(
                    "group_by",
                    "Databricks rejects grouping by a map".to_owned(),
                ));
            }
            keys.push(key.sql);
        }
        sql.push_str(&format!(" GROUP BY {}", keys.join(", ")));
    }
    let aggregated = Site {
        aggregates: true,
        ..row
    };
    if let Some(having) = clause(select, "having")? {
        sql.push_str(&format!(
            " HAVING {}",
            condition(having, aggregated, "having")?
        ));
    }
    let columns: Vec<(String, DatabricksType)> = outputs
        .iter()
        .map(|(name, emitted)| (name.clone(), emitted.data_type))
        .collect();
    scope.outputs = outputs;
    if let Some(qualify) = clause(select, "qualify")? {
        let windowed = windowed(qualify) || list(select, "expressions").iter().any(windowed);
        if !windows || !windowed {
            return Err(refused(
                "qualify",
                "no rule converts QUALIFY without a window function, or in a block with GROUP BY or HAVING"
                    .to_owned(),
            ));
        }
        let filtering = Site {
            log,
            scope: &scope,
            aggregates: false,
            outputs: true,
            windows: true,
            order_free: false,
        };
        sql.push_str(&format!(
            " QUALIFY {}",
            condition(qualify, filtering, "qualify")?
        ));
    }
    if let Some(order_by) = select.get("order_by").filter(|order| !order.is_null()) {
        let ordering = Site {
            log,
            scope: &scope,
            aggregates: true,
            outputs: true,
            windows: false,
            order_free: false,
        };
        sql.push_str(&format!(" ORDER BY {}", order(order_by, ordering)?));
    }
    if let Some(limit) = select.get("limit").filter(|limit| !limit.is_null()) {
        sql.push_str(&format!(" LIMIT {}", row_limit(limit)?));
    }
    Ok((sql, columns))
}

/// A result column as Databricks returns it: an array as a JSON list of each element's text, an interval as its text.
fn rendered(emitted: &Emitted) -> String {
    if let Some(text) = interval_text(emitted) {
        return text;
    }
    match emitted.data_type {
        DatabricksType::Array(Element::String) => format!(
            "CASE WHEN list_bool_or(list_transform({x}, lambda {LAMBDA_ELEMENT}: \
             regexp_matches({LAMBDA_ELEMENT}, '{CONTROL_CHARACTERS}'))) THEN error('{CONTROL_ERROR}') \
             ELSE CAST(to_json({x}) AS VARCHAR) END",
            x = emitted.sql
        ),
        DatabricksType::Array(_) => format!(
            "CAST(to_json(list_transform({}, lambda {LAMBDA_ELEMENT}: CAST({LAMBDA_ELEMENT} AS VARCHAR))) AS VARCHAR)",
            emitted.sql
        ),
        DatabricksType::Map(key, value) => map_text(&emitted.sql, key, value),
        _ => emitted.sql.clone(),
    }
}

/// A map as Databricks returns it: a JSON object of each key's and value's text in insertion order, a NULL value as `null`.
fn map_text(map: &str, key: Element, value: Element) -> String {
    let e = LAMBDA_ELEMENT;
    let text = |part: &str| format!("to_json(CAST(struct_extract({e}, '{part}') AS VARCHAR))");
    let controlled = |element: Element, part: &str| match element {
        Element::String => Some(format!(
            "coalesce(regexp_matches(struct_extract({e}, '{part}'), '{CONTROL_CHARACTERS}'), FALSE)"
        )),
        _ => None,
    };
    let checks: Vec<String> = [controlled(key, "key"), controlled(value, "value")]
        .into_iter()
        .flatten()
        .collect();
    let written = format!(
        "CASE WHEN {map} IS NULL THEN NULL ELSE '{{' || array_to_string(list_transform(map_entries({map}), \
         lambda {e}: {} || ':' || coalesce({}, 'null')), ',') || '}}' END",
        text("key"),
        text("value")
    );
    match checks.is_empty() {
        true => written,
        false => format!(
            "CASE WHEN list_bool_or(list_transform(map_entries({map}), lambda {e}: {})) \
             THEN error('{CONTROL_ERROR}') ELSE {written} END",
            checks.join(" OR ")
        ),
    }
}

/// Whether `node` holds a window function anywhere in it.
fn windowed(node: &Value) -> bool {
    match node {
        Value::Object(fields) => fields
            .iter()
            .any(|(key, value)| key == WINDOW_KIND || windowed(value)),
        Value::Array(items) => items.iter().any(windowed),
        _ => false,
    }
}

/// A clause holding one expression, such as `WHERE` or `HAVING`.
fn clause<'a>(
    select: &'a serde_json::Map<String, Value>,
    name: &str,
) -> Result<Option<&'a Value>, Refusal> {
    match select.get(name).filter(|clause| !clause.is_null()) {
        None => Ok(None),
        Some(clause) => Ok(Some(field(understood(clause, name, &["this"])?, "this"))),
    }
}

/// A boolean condition's SQL.
fn condition(node: &Value, site: Site<'_>, kind: &str) -> Result<String, Refusal> {
    let condition = expression(node, site)?;
    match condition.data_type {
        DatabricksType::Boolean | DatabricksType::Null => Ok(condition.sql),
        other => Err(refused(
            kind,
            format!("no rule reads a {} as a condition", other.name()),
        )),
    }
}

/// An expression that is no literal: a literal number in `GROUP BY` or `ORDER BY` is a position.
fn not_positional(emitted: Emitted, kind: &str) -> Result<Emitted, Refusal> {
    match emitted.literal {
        Some(_) => Err(refused(
            kind,
            format!("no rule converts a literal in {kind}, which may name a position"),
        )),
        None => Ok(emitted),
    }
}

/// The `WITH` list: only the input fixture, `input AS (SELECT * FROM VALUES ... AS input(...))`.
fn common_tables(with: &Value, log: &ProvenanceLog) -> Result<Vec<Table>, Refusal> {
    let with = understood(with, "with", &["ctes"])?;
    let mut tables: Vec<Table> = Vec::new();
    for cte in list(with, "ctes") {
        let cte = understood(cte, "cte", &["alias", "this"])?;
        let name = identifier(field(cte, "alias"))?;
        if tables
            .iter()
            .any(|table| table.name.eq_ignore_ascii_case(&name))
        {
            return Err(refused("cte", format!("`{name}` is defined twice")));
        }
        tables.push(fixture(&name, field(cte, "this"), log)?);
    }
    Ok(tables)
}

/// The fixture's rows as a DuckDB `VALUES` list, each column cast to its one Databricks type.
fn fixture(name: &str, node: &Value, log: &ProvenanceLog) -> Result<Table, Refusal> {
    let not_fixture = || {
        refused(
            "cte",
            format!(
                "no rule converts `{name}` unless it is `SELECT * FROM VALUES ... AS {name}(...)`"
            ),
        )
    };
    let Some(("select", payload)) = node_kind(node) else {
        return Err(not_fixture());
    };
    let select = understood(payload, "select", &["expressions", "from"])?;
    match list(select, "expressions") {
        [star] => match node_kind(star) {
            Some(("star", star)) => understood(star, "star", &[]).map(drop)?,
            _ => return Err(not_fixture()),
        },
        _ => return Err(not_fixture()),
    }
    let from = understood(field(select, "from"), "from", &["expressions"])?;
    let [source] = list(from, "expressions") else {
        return Err(not_fixture());
    };
    let Some(("values", values)) = node_kind(source) else {
        return Err(not_fixture());
    };
    let values = understood(
        values,
        "values",
        &["expressions", "alias", "column_aliases"],
    )?;
    let alias = identifier(field(values, "alias"))?;
    if !alias.eq_ignore_ascii_case(name) {
        return Err(not_fixture());
    }
    let names: Vec<String> = list(values, "column_aliases")
        .iter()
        .map(identifier)
        .collect::<Result<_, _>>()?;
    let _rule = log.rule(FIXTURE_RULE);
    let empty = Scope::default();
    let site = Site {
        log,
        scope: &empty,
        aggregates: false,
        outputs: false,
        windows: false,
        order_free: false,
    };
    let mut rows: Vec<Vec<Emitted>> = Vec::new();
    for tuple in list(values, "expressions") {
        let tuple = understood(tuple, "tuple", &["expressions"])?;
        let cells = list(tuple, "expressions");
        if cells.len() != names.len() {
            return Err(refused(
                "values",
                format!(
                    "a row has {} values for {} columns",
                    cells.len(),
                    names.len()
                ),
            ));
        }
        rows.push(
            cells
                .iter()
                .map(|cell| expression(cell, site))
                .collect::<Result<_, _>>()?,
        );
    }
    if rows.is_empty() || names.is_empty() {
        return Err(not_fixture());
    }
    let mut columns: Columns = Vec::new();
    for (index, column) in names.iter().enumerate() {
        let cells: Vec<Emitted> = rows.iter().map(|row| row[index].clone()).collect();
        match common_type(&cells) {
            Some(data_type) if data_type != DatabricksType::Null => {
                columns.push((column.clone(), data_type));
            }
            _ => {
                return Err(refused(
                    "values",
                    format!("no rule types the input column `{column}` as both engines do"),
                ));
            }
        }
    }
    let rows_sql: Vec<String> = rows.iter().map(|row| typed_row(row, &columns)).collect();
    let quoted_names: Vec<String> = names.iter().map(|name| quoted(name)).collect();
    Ok(Table {
        name: name.to_owned(),
        sql: format!(
            "{} AS (SELECT * FROM (VALUES {}) AS {}({}))",
            quoted(name),
            rows_sql.join(", "),
            quoted(name),
            quoted_names.join(", ")
        ),
        columns,
    })
}

/// One fixture row, each value cast to its column's type, NULLs included.
fn typed_row(row: &[Emitted], columns: &Columns) -> String {
    let mut cells: Vec<String> = Vec::with_capacity(row.len());
    for (cell, (_, data_type)) in row.iter().zip(columns) {
        cells.push(match cell.data_type {
            DatabricksType::Null => format!("CAST({} AS {})", cell.sql, data_type.duckdb_name()),
            _ => as_type(cell, *data_type),
        });
    }
    format!("({})", cells.join(", "))
}

/// The relation the block reads: none, or one common table by name.
fn from(node: &Value, tables: &[Table]) -> Result<Scope, Refusal> {
    if node.is_null() {
        return Ok(Scope::default());
    }
    let from = understood(node, "from", &["expressions"])?;
    let [source] = list(from, "expressions") else {
        return Err(refused(
            "from",
            "no rule converts a FROM of several relations".to_owned(),
        ));
    };
    let Some(("table", table)) = node_kind(source) else {
        let kind = node_kind(source).map_or("from", |(kind, _)| kind);
        return Err(refused(kind, format!("no rule reads FROM a {kind}")));
    };
    let table = understood(table, "table", &["name", "alias"])?;
    let name = identifier(field(table, "name"))?;
    let Some(defined) = tables
        .iter()
        .find(|table| table.name.eq_ignore_ascii_case(&name))
    else {
        return Err(refused(
            "table",
            format!("`{name}` is no relation the statement defines"),
        ));
    };
    let relation = match field(table, "alias") {
        Value::Null => defined.name.clone(),
        alias => identifier(alias)?,
    };
    Ok(Scope {
        relation: Some(relation),
        columns: defined.columns.clone(),
        outputs: Vec::new(),
        parameters: Vec::new(),
    })
}

/// A projection item's result columns: an aliased expression, a column, or `*`.
fn projected(item: &Value, site: Site<'_>) -> Result<Vec<(String, Emitted)>, Refusal> {
    let named = match node_kind(item) {
        Some(("alias", payload)) => {
            let alias = understood(payload, "alias", &["this", "alias"])?;
            let name = identifier(field(alias, "alias"))?;
            vec![(name, expression(field(alias, "this"), site)?)]
        }
        Some(("star", payload)) => {
            understood(payload, "star", &[])?;
            site.scope
                .columns
                .iter()
                .map(|(name, data_type)| {
                    (
                        name.clone(),
                        Emitted {
                            sql: quoted(name),
                            data_type: *data_type,
                            literal: None,
                        },
                    )
                })
                .collect()
        }
        Some(("column", payload)) => {
            let column = understood(payload, "column", &["name", "table"])?;
            let written = identifier(field(column, "name"))?;
            let emitted = expression(item, site)?;
            let defined = site.scope.column(&written).map(|(name, _)| name.as_str());
            match defined == Some(written.as_str()) {
                true => vec![(written, emitted)],
                false => {
                    return Err(refused(
                        "column",
                        format!(
                            "no rule names the result of `{written}`, spelled unlike its column"
                        ),
                    ));
                }
            }
        }
        Some(("window_function", _)) => match spelled(item, site.scope)? {
            Some(name) => vec![(name, expression(item, site)?)],
            None => {
                return Err(refused(
                    "window_function",
                    "no rule names an unaliased window column as Databricks does".to_owned(),
                ));
            }
        },
        _ => {
            return Err(refused(
                "select",
                "no rule names an unaliased result column that is no column".to_owned(),
            ));
        }
    };
    let untyped = named.iter().find(|(_, emitted)| match emitted.data_type {
        DatabricksType::Null => true,
        DatabricksType::Array(element) => !RENDERED_ELEMENTS.contains(&element),
        DatabricksType::Map(Element::Null, Element::Null) => false,
        DatabricksType::Map(key, value) => {
            !RENDERED_ELEMENTS.contains(&key) || !RENDERED_ELEMENTS.contains(&value)
        }
        _ => false,
    });
    match untyped {
        Some((name, emitted)) => Err(refused(
            "select",
            format!(
                "no rule writes the {} result column `{name}` as Databricks returns it",
                emitted.data_type.name()
            ),
        )),
        None => Ok(named),
    }
}

/// `ORDER BY` with each item's null ordering written out as Databricks applies it.
fn order(order_by: &Value, site: Site<'_>) -> Result<String, Refusal> {
    let order_by = understood(order_by, "order_by", &["expressions"])?;
    ordering(list(order_by, "expressions"), site)
}

/// Ordering items, each with its null ordering written out as Databricks applies it.
pub(crate) fn ordering(orders: &[Value], site: Site<'_>) -> Result<String, Refusal> {
    let _rule = site.log.rule(ORDER_RULE);
    let mut items: Vec<String> = Vec::new();
    for ordered in orders {
        let ordered = understood(ordered, "ordered", &["this", "desc", "nulls_first"])?;
        let key = not_positional(expression(field(ordered, "this"), site)?, "order_by")?;
        if let DatabricksType::Array(_) = key.data_type {
            return Err(refused(
                "order_by",
                "no rule orders by an array as Databricks does".to_owned(),
            ));
        }
        if let DatabricksType::Map(..) = key.data_type {
            return Err(outside(
                "order_by",
                "Databricks rejects ordering by a map".to_owned(),
            ));
        }
        if key.data_type == DatabricksType::CalendarInterval {
            return Err(refused(
                "order_by",
                "Databricks does not order an INTERVAL of months, days and microseconds".to_owned(),
            ));
        }
        let desc = flag(ordered, "desc");
        let nulls_first = field(ordered, "nulls_first").as_bool().unwrap_or(!desc);
        items.push(format!(
            "{}{}{}",
            key.sql,
            match desc {
                true => " DESC",
                false => " ASC",
            },
            match nulls_first {
                true => " NULLS FIRST",
                false => " NULLS LAST",
            }
        ));
    }
    Ok(items.join(", "))
}

/// A `LIMIT` of a non-negative integer literal.
fn row_limit(limit: &Value) -> Result<String, Refusal> {
    let limit = understood(limit, "limit", &["this"])?;
    let count = match node_kind(field(limit, "this")) {
        Some(("literal", literal)) => {
            let literal = understood(literal, "literal", &["literal_type", "value"])?;
            match field(literal, "literal_type").as_str() {
                Some("number") => field(literal, "value").as_str().and_then(digits_value),
                _ => None,
            }
        }
        _ => None,
    };
    match count {
        Some(count) => Ok(count.to_string()),
        None => Err(refused(
            "limit",
            "no rule converts a LIMIT other than a non-negative integer".to_owned(),
        )),
    }
}
