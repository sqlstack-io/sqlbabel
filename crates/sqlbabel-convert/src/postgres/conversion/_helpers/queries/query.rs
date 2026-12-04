//! A query to DuckDB: the input fixture, one query block over it, and its clauses.

use serde_json::{Value, json};
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::postgres::conversion::_helpers::expressions::arrays::{array_text, labels_text};
use crate::postgres::conversion::_helpers::expressions::datetimes::interval_text;
use crate::postgres::conversion::_helpers::expressions::dispatch::expression;
use crate::postgres::conversion::_helpers::expressions::geometry::shape_text;
use crate::postgres::conversion::_helpers::expressions::json::jsonb_text;
use crate::postgres::conversion::_helpers::expressions::jsonpath::jsonpath_text;
use crate::postgres::conversion::_helpers::expressions::literals::quoted_text;
use crate::postgres::conversion::_helpers::expressions::money::money_text;
use crate::postgres::conversion::_helpers::expressions::network::network_text;
use crate::postgres::conversion::_helpers::expressions::operators::{
    boolean, coerced, common_type, json_compared,
};
use crate::postgres::conversion::_helpers::expressions::ranges::range_text;
use crate::postgres::conversion::_helpers::expressions::snapshots::snapshot_text;
use crate::postgres::conversion::_helpers::expressions::tsearch::tsearch_text;
use crate::postgres::conversion::_helpers::queries::joins::from_scope;
use crate::postgres::conversion::_helpers::queries::set_operations::set_operation;
use crate::postgres::conversion::_helpers::queries::sets::{lateral, position, set_call};
use crate::postgres::conversion::_helpers::support::scope::{Columns, Routine, Scope, Site};
use crate::postgres::conversion::_helpers::support::tree::{
    Payload, digits_value, field, flag, identifier, list, node_kind, outside, quoted, refused,
    understood,
};
use crate::postgres::conversion::constants::{
    AGGREGATE_NAMES, FIXTURE_RULE, GROUP_RULE, JSON_AGGREGATE_KINDS, MAX_DECIMAL_PRECISION,
    MERGED_KEY, ORDER_RULE, SELECT_RULE, SET_ROW, SUBQUERY_COLUMN,
};
use crate::postgres::conversion::models::{Emitted, Literal, PostgresType};

/// A common table expression: its name, its DuckDB definition and its columns.
pub(crate) struct Table {
    pub(crate) name: String,
    pub(crate) sql: String,
    pub(crate) columns: Columns,
}

/// The DuckDB SQL of a statement and its result columns, or the refusal of its first unhandled part.
pub(crate) fn statement(
    node: &Value,
    log: &ProvenanceLog,
) -> Result<(String, Vec<(String, PostgresType)>), Refusal> {
    match node_kind(node) {
        Some(("select", payload)) => block(payload, log, (&[], &[]), true),
        Some(("union" | "intersect" | "except", _)) => set_operation(node, log),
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

/// Where a query block's results go.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Role {
    /// The statement's own block, whose results are written as the recording reads them.
    Statement,
    /// A branch of the statement's set operation, whose results stay DuckDB values; the first branch names them.
    Branch { first: bool },
    /// A subquery, whose results stay DuckDB values, its unnamed columns named by place and a bare NULL cast to text, as PostgreSQL types it.
    Subquery,
}

/// One query block: `[WITH input AS (...)] SELECT ... [FROM ...] [WHERE] [ORDER BY] [LIMIT]`, reading the relations `visible` names; the statement's own block when `top`, else a subquery.
pub(crate) fn block(
    payload: &Value,
    log: &ProvenanceLog,
    scopes: (&[(String, Columns)], &[Routine]),
    top: bool,
) -> Result<(String, Vec<(String, PostgresType)>), Refusal> {
    let role = match top {
        true => Role::Statement,
        false => Role::Subquery,
    };
    role_block(payload, log, scopes, role)
}

/// One query block in the role `role`, reading the relations `visible` names.
pub(crate) fn role_block(
    payload: &Value,
    log: &ProvenanceLog,
    (visible, routines): (&[(String, Columns)], &[Routine]),
    role: Role,
) -> Result<(String, Vec<(String, PostgresType)>), Refusal> {
    let top = role != Role::Subquery;
    let named = matches!(role, Role::Statement | Role::Branch { first: true });
    let select = understood(
        payload,
        "select",
        &[
            "expressions",
            "from",
            "where_clause",
            "order_by",
            "limit",
            "offset",
            "fetch",
            "distinct",
            "distinct_on",
            "with",
            "group_by",
            "having",
            "windows",
            "joins",
        ],
    )?;
    let _rule = log.rule(SELECT_RULE);
    let tables = match (field(select, "with"), role) {
        (Value::Null, _) => Vec::new(),
        (with, Role::Statement) => common_tables(with, log)?,
        (_, _) => {
            return Err(refused(
                "with",
                "no rule converts a WITH inside a subquery".to_owned(),
            ));
        }
    };
    let mut readable: Vec<(String, Columns)> = visible.to_vec();
    readable.extend(
        tables
            .iter()
            .map(|table| (table.name.clone(), table.columns.clone())),
    );
    let mut scope = from_scope(
        (field(select, "from"), field(select, "joins")),
        (&readable, routines),
        log,
    )?;
    scope.tables = readable;
    scope.top = top;
    scope.routines = routines.to_vec();
    let groups = group_keys(field(select, "group_by"), &scope)?;
    let aggregated = groups.is_some()
        || !field(select, "having").is_null()
        || ["expressions", "order_by"]
            .iter()
            .any(|clause| aggregates_in(field(select, clause)));
    if aggregated {
        let _rule = log.rule(GROUP_RULE);
        scope.groups = Some(groups.clone().unwrap_or_default());
    }
    scope.windows = named_windows(field(select, "windows"))?;
    let mut sql = String::new();
    if !tables.is_empty() {
        let definitions: Vec<&str> = tables.iter().map(|table| table.sql.as_str()).collect();
        sql.push_str(&format!("WITH {} ", definitions.join(", ")));
    }
    let distinct = flag(select, "distinct") && field(select, "distinct_on").is_null();
    let row = Site {
        log,
        scope: &scope,
        outputs: false,
        aggregates: false,
        windows: false,
        filter: false,
    };
    let projection = Site {
        aggregates: true,
        windows: true,
        ..row
    };
    let having = Site {
        windows: false,
        filter: true,
        ..projection
    };
    let set = set_item(select, row, aggregated)?;
    let mut outputs: Vec<(String, Emitted)> = Vec::new();
    for (index, item) in list(select, "expressions").iter().enumerate() {
        match &set {
            Some(item) if item.at == index => {
                outputs.push((item.name.clone(), item.element.clone()));
            }
            _ if named || matches!(node_kind(item), Some(("alias" | "star" | "column", _))) => {
                outputs.extend(projected(item, projection)?);
            }
            _ => outputs.push((
                format!("{SUBQUERY_COLUMN}{}", index + 1),
                expression(item, projection)?,
            )),
        }
    }
    if outputs.is_empty() {
        return Err(refused("select", "the query projects nothing".to_owned()));
    }
    distinct_names(outputs.iter().map(|(name, _)| name))?;
    if top
        && outputs
            .iter()
            .any(|(_, value)| matches!(value.data_type, PostgresType::Enum { .. }))
    {
        return Err(refused(
            "select",
            "no rule returns a value of an enum type the script created, whose type name the result carries".to_owned(),
        ));
    }
    if distinct {
        json_compared(
            "distinct",
            &outputs.iter().map(|(_, value)| value).collect::<Vec<_>>(),
        )?;
    }
    let items: Vec<String> = outputs
        .iter()
        .map(|(name, emitted)| match role {
            Role::Statement => format!("{} AS {}", rendered(emitted), quoted(name)),
            Role::Subquery if emitted.data_type == PostgresType::Null => {
                format!("CAST({} AS VARCHAR) AS {}", emitted.sql, quoted(name))
            }
            Role::Branch { first: false } => emitted.sql.clone(),
            _ => format!("{} AS {}", emitted.sql, quoted(name)),
        })
        .collect();
    let mut body = items.join(", ");
    match (&scope.from, &set, &scope.relation) {
        (Some(from), Some(_), Some(relation)) => body.push_str(&format!(
            " FROM (SELECT *, row_number() OVER () AS {} FROM {from}) AS {}",
            quoted(SET_ROW),
            quoted(relation)
        )),
        (Some(from), _, _) => body.push_str(&format!(" FROM {from}")),
        (None, _, _) => {}
    }
    if let Some(item) = &set {
        body.push_str(&format!(", {}", lateral(&item.source)));
    }
    if let Some(filter) = clause(select, "where_clause")? {
        let condition = expression(
            filter,
            Site {
                filter: true,
                ..row
            },
        )?;
        body.push_str(&format!(" WHERE {}", boolean(&condition, "where")?));
    }
    if let Some(groups) = &groups {
        let keys: Vec<String> = groups.iter().map(|key| group_key(key, &scope)).collect();
        body.push_str(&format!(" GROUP BY {}", keys.join(", ")));
    }
    let having_site = having;
    if let Some(having) = clause(select, "having")? {
        let condition = expression(having, having_site)?;
        body.push_str(&format!(" HAVING {}", boolean(&condition, "having")?));
    }
    let columns: Vec<(String, PostgresType)> = outputs
        .iter()
        .map(|(name, emitted)| (name.clone(), emitted.data_type))
        .collect();
    scope.outputs = outputs;
    let ordering = Site {
        log,
        scope: &scope,
        outputs: true,
        aggregates: true,
        windows: true,
        filter: false,
    };
    let sorted = match select.get("order_by").filter(|order| !order.is_null()) {
        Some(order_by) => Some(order(order_by, ordering, distinct)?),
        None => None,
    };
    sql.push_str(&match field(select, "distinct_on") {
        Value::Null if distinct => "SELECT DISTINCT ".to_owned(),
        Value::Null => "SELECT ".to_owned(),
        keys => format!(
            "SELECT DISTINCT ON ({}) ",
            distinct_keys(keys, sorted.as_deref(), ordering)?
        ),
    });
    sql.push_str(&body);
    sql.push_str(&ordered_rows(
        select,
        sorted.as_deref(),
        set.is_some().then_some(scope.relation.as_deref()).flatten(),
    )?);
    Ok((sql, columns))
}

/// The block's `WITH TIES`, `ORDER BY` and row limits: the rows ranked within a `WITH TIES` count, then the order, its set-returning rows kept together by the input row `relation` names, then `LIMIT` and `OFFSET`.
fn ordered_rows(
    select: &Payload,
    sorted: Option<&[Sorted]>,
    set_relation: Option<&str>,
) -> Result<String, Refusal> {
    let mut sql = String::new();
    let (limits, ties) = row_clauses(select)?;
    if let Some(count) = ties {
        let Some(sorted) = sorted else {
            return Err(outside(
                "fetch",
                "WITH TIES cannot be specified without ORDER BY clause".to_owned(),
            ));
        };
        if flag(select, "distinct") || set_relation.is_some() {
            return Err(refused(
                "fetch",
                "no rule converts FETCH ... WITH TIES beside DISTINCT or a set-returning call"
                    .to_owned(),
            ));
        }
        let inline: Vec<String> = sorted
            .iter()
            .map(|item| format!("{}{}", item.inline, item.direction))
            .collect();
        sql.push_str(&tied(&inline, &count));
    }
    if let Some(sorted) = sorted {
        let keys: Vec<String> = sorted
            .iter()
            .map(|item| format!("{}{}", item.key, item.direction))
            .collect();
        sql.push_str(&format!(" ORDER BY {}", keys.join(", ")));
        if let Some(relation) = set_relation {
            sql.push_str(&format!(
                ", {}.{}, {}",
                quoted(relation),
                quoted(SET_ROW),
                position()
            ));
        }
    }
    sql.push_str(&limits);
    Ok(sql)
}

/// The `DISTINCT ON` keys, which must be the leading `ORDER BY` keys in some order, as PostgreSQL requires and as picks the row it keeps: each key's DuckDB SQL with an output's expression in place of its name.
fn distinct_keys(
    keys: &Value,
    sorted: Option<&[Sorted]>,
    site: Site<'_>,
) -> Result<String, Refusal> {
    let mut inline: Vec<String> = Vec::new();
    for key in keys.as_array().map(Vec::as_slice).unwrap_or_default() {
        let (emitted, written) = sort_key(key, site, false)?;
        equality_type("distinct_on", emitted.data_type)?;
        inline.push(written);
    }
    let leading = sorted.and_then(|sorted| sorted.get(..inline.len()));
    let mut wanted: Vec<&str> = inline.iter().map(String::as_str).collect();
    let mut found: Vec<&str> = leading
        .unwrap_or_default()
        .iter()
        .map(|item| item.inline.as_str())
        .collect();
    wanted.sort_unstable();
    found.sort_unstable();
    if inline.is_empty() || wanted != found {
        return Err(refused(
            "distinct_on",
            "no rule converts DISTINCT ON unless ORDER BY leads with its expressions, which pick the row it keeps".to_owned(),
        ));
    }
    Ok(inline.join(", "))
}

/// A refusal when two names differ only in ASCII case, which DuckDB resolves as one name.
fn distinct_names<'a>(names: impl Iterator<Item = &'a String>) -> Result<(), Refusal> {
    let mut seen: Vec<&String> = Vec::new();
    for name in names {
        if seen
            .iter()
            .any(|other| *other != name && other.eq_ignore_ascii_case(name))
        {
            return Err(refused(
                "identifier",
                format!(
                    "no rule tells `{name}` from a name differing only in case, as DuckDB does not"
                ),
            ));
        }
        seen.push(name);
    }
    Ok(())
}

/// A result column as the recording reads it: a UUID as its lower-case text, a time with time zone as its text, which keeps the offset DuckDB's Arrow output drops, an interval or an array as PostgreSQL's text, a bit string as its digits, an unconstrained numeric as a 38-digit decimal of its scale, a constant's digits cast once.
pub(crate) fn rendered(emitted: &Emitted) -> String {
    if let Some(Literal::Labels(labels)) = &emitted.literal {
        return quoted_text(&labels_text(labels));
    }
    match emitted.data_type {
        PostgresType::Uuid | PostgresType::Bit { .. } | PostgresType::Timetz => {
            format!("CAST({} AS VARCHAR)", emitted.sql)
        }
        PostgresType::Interval => interval_text(&emitted.sql),
        PostgresType::IntegerArray | PostgresType::TextArray | PostgresType::NameArray => {
            array_text(&emitted.sql, emitted.data_type)
        }
        PostgresType::Json => format!("CAST({} AS VARCHAR)", emitted.sql),
        PostgresType::Jsonb => jsonb_text(&emitted.sql),
        PostgresType::JsonPath => jsonpath_text(&emitted.sql),
        PostgresType::Geometric(shape) => shape_text(emitted, shape),
        PostgresType::Money => money_text(emitted),
        PostgresType::Network(net) => network_text(emitted, net),
        PostgresType::Range(_) | PostgresType::Multirange(_) => range_text(emitted),
        PostgresType::Lsn | PostgresType::Xid8 | PostgresType::Snapshot { .. } => {
            snapshot_text(emitted).unwrap_or_default()
        }
        PostgresType::TsVector | PostgresType::TsQuery => tsearch_text(emitted).unwrap_or_default(),
        PostgresType::Numeric {
            scale,
            declared: false,
            ..
        } => {
            let value = match &emitted.literal {
                Some(Literal::Number(digits)) => digits,
                _ => &emitted.sql,
            };
            format!("CAST({value} AS DECIMAL({MAX_DECIMAL_PRECISION}, {scale}))")
        }
        _ => emitted.sql.clone(),
    }
}

/// The select list's one set-returning item.
struct SetItem {
    /// Its place in the select list.
    at: usize,
    /// Its output name.
    name: String,
    /// The lateral source of its rows.
    source: String,
    /// Each row's element.
    element: Emitted,
}

/// The select list's one set-returning item; it needs `ORDER BY` and a relation, and no aggregate or `DISTINCT`.
fn set_item(
    select: &Payload,
    site: Site<'_>,
    aggregated: bool,
) -> Result<Option<SetItem>, Refusal> {
    let mut found: Option<SetItem> = None;
    for (index, item) in list(select, "expressions").iter().enumerate() {
        let Some(call) = set_call(item, site) else {
            continue;
        };
        let (source, element) = call?;
        let name = match node_kind(item) {
            Some(("alias", alias)) => identifier(field(
                understood(alias, "alias", &["this", "alias"])?,
                "alias",
            ))?,
            _ => String::new(),
        };
        if found.is_some() {
            return Err(refused(
                "select",
                "no rule converts several set-returning calls in one select list".to_owned(),
            ));
        }
        found = Some(SetItem {
            at: index,
            name,
            source,
            element,
        });
    }
    let ordered = select.get("order_by").is_some_and(|order| !order.is_null());
    if found.is_some()
        && (aggregated || flag(select, "distinct") || !ordered || site.scope.relation.is_none())
    {
        return Err(refused(
            "select",
            "no rule converts a set-returning call without ORDER BY and a relation, or beside an aggregate or DISTINCT"
                .to_owned(),
        ));
    }
    Ok(found)
}

/// A clause holding one expression, such as `WHERE`.
fn clause<'a>(
    select: &'a serde_json::Map<String, Value>,
    name: &str,
) -> Result<Option<&'a Value>, Refusal> {
    match select.get(name).filter(|clause| !clause.is_null()) {
        None => Ok(None),
        Some(clause) => Ok(Some(field(understood(clause, name, &["this"])?, "this"))),
    }
}

/// The `WITH` list: only the input fixture, `input AS (SELECT * FROM (VALUES ...) AS input(...))`.
pub(crate) fn common_tables(with: &Value, log: &ProvenanceLog) -> Result<Vec<Table>, Refusal> {
    let with = understood(with, "with", &["ctes"])?;
    let mut tables: Vec<Table> = Vec::new();
    for cte in list(with, "ctes") {
        let cte = understood(cte, "cte", &["alias", "this"])?;
        let name = identifier(field(cte, "alias"))?;
        if tables.iter().any(|table| table.name == name) {
            return Err(refused("cte", format!("`{name}` is defined twice")));
        }
        tables.push(fixture(&name, field(cte, "this"), log)?);
    }
    Ok(tables)
}

/// The fixture's rows as a DuckDB `VALUES` list, each column cast to its one PostgreSQL type.
fn fixture(name: &str, node: &Value, log: &ProvenanceLog) -> Result<Table, Refusal> {
    let not_fixture = || {
        refused(
            "cte",
            format!(
                "no rule converts `{name}` unless it is `SELECT * FROM (VALUES ...) AS {name}(...)`"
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
    let Some(("subquery", subquery)) = node_kind(source) else {
        return Err(not_fixture());
    };
    let subquery = understood(subquery, "subquery", &["this", "alias", "column_aliases"])?;
    let Some(("values", values)) = node_kind(field(subquery, "this")) else {
        return Err(not_fixture());
    };
    let values = understood(values, "values", &["expressions"])?;
    if identifier(field(subquery, "alias"))? != name {
        return Err(not_fixture());
    }
    let names: Vec<String> = list(subquery, "column_aliases")
        .iter()
        .map(identifier)
        .collect::<Result<_, _>>()?;
    distinct_names(names.iter())?;
    let _rule = log.rule(FIXTURE_RULE);
    let (rows_sql, columns) = values_rows(values, &names, (log, false))?;
    let quoted_names: Vec<String> = names.iter().map(|name| quoted(name)).collect();
    Ok(Table {
        name: name.to_owned(),
        sql: format!(
            "{} AS (SELECT * FROM (VALUES {}) AS {}({}))",
            quoted(name),
            rows_sql,
            quoted(name),
            quoted_names.join(", ")
        ),
        columns,
    })
}

/// The rows of a `VALUES` list as DuckDB SQL and its columns, typed as PostgreSQL types them: each column the common type of its values, a NULL cast to it. Where `untyped_text`, a column of only untyped string literals and NULLs is `text`, as PostgreSQL resolves it; any other untyped string literal is refused.
pub(crate) fn values_rows(
    values: &Payload,
    names: &[String],
    (log, untyped_text): (&ProvenanceLog, bool),
) -> Result<(String, Columns), Refusal> {
    let empty = Scope::default();
    let site = Site {
        log,
        scope: &empty,
        outputs: false,
        aggregates: false,
        windows: false,
        filter: false,
    };
    let mut rows: Vec<Vec<Emitted>> = Vec::new();
    let mut width = None;
    for tuple in list(values, "expressions") {
        let tuple = understood(tuple, "tuple", &["expressions"])?;
        let cells = list(tuple, "expressions");
        if *width.get_or_insert(cells.len()) != cells.len() {
            return Err(outside(
                "values",
                "VALUES lists must all be the same length".to_owned(),
            ));
        }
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
        return Err(refused(
            "values",
            "no rule converts a VALUES list without rows or columns".to_owned(),
        ));
    }
    let mut columns: Columns = Vec::new();
    for (index, column) in names.iter().enumerate() {
        let cells: Vec<Emitted> = rows.iter().map(|row| row[index].clone()).collect();
        let untyped = cells
            .iter()
            .any(|cell| matches!(cell.literal, Some(Literal::Text(_))));
        let text = untyped_text
            && cells.iter().all(|cell| {
                matches!(cell.literal, Some(Literal::Text(_)))
                    || cell.data_type == PostgresType::Null
            });
        match common_type("values", &cells) {
            _ if text => columns.push((column.clone(), PostgresType::Text)),
            Ok(data_type) if !untyped => columns.push((column.clone(), data_type)),
            Err(rejection) if !untyped => return Err(rejection),
            _ => {
                return Err(refused(
                    "values",
                    format!("no rule types the input column `{column}` as PostgreSQL does"),
                ));
            }
        }
    }
    let mut rows_sql: Vec<String> = Vec::with_capacity(rows.len());
    for row in &rows {
        let mut cells: Vec<String> = Vec::with_capacity(row.len());
        for (cell, (_, data_type)) in row.iter().zip(&columns) {
            cells.push(match cell.data_type {
                PostgresType::Null => {
                    format!("CAST({} AS {})", cell.sql, data_type.duckdb_name())
                }
                _ => coerced(cell, *data_type, "values")?,
            });
        }
        rows_sql.push(format!("({})", cells.join(", ")));
    }
    Ok((rows_sql.join(", "), columns))
}

/// The block's named windows by name: `WINDOW w AS (...)`.
fn named_windows(node: &Value) -> Result<Vec<(String, Value)>, Refusal> {
    let mut windows: Vec<(String, Value)> = Vec::new();
    for window in node.as_array().map(Vec::as_slice).unwrap_or_default() {
        let window = understood(window, "window", &["name", "spec"])?;
        windows.push((
            identifier(field(window, "name"))?,
            field(window, "spec").clone(),
        ));
    }
    Ok(windows)
}

/// The input columns `GROUP BY` names, `None` without the clause: only columns whose equal values PostgreSQL and DuckDB group alike and write alike.
fn group_keys(node: &Value, scope: &Scope) -> Result<Option<Vec<String>>, Refusal> {
    if node.is_null() {
        return Ok(None);
    }
    let group_by = understood(node, "group_by", &["expressions"])?;
    let mut names: Vec<String> = Vec::new();
    for key in list(group_by, "expressions") {
        let column = match node_kind(key) {
            Some(("column", column)) if !scope.joined.is_empty() => {
                understood(column, "column", &["name", "table"])?
            }
            Some(("column", column)) => understood(column, "column", &["name"])?,
            _ => {
                return Err(refused(
                    "group_by",
                    "no rule converts a GROUP BY key that is not an input column".to_owned(),
                ));
            }
        };
        let name = identifier(field(column, "name"))?;
        let qualifier = match field(column, "table") {
            Value::Null => None,
            table => Some(identifier(table)?),
        };
        let found = match &qualifier {
            Some(qualifier) => scope.qualified(qualifier, &name).flatten(),
            None => scope.column(&name),
        };
        let identity = match scope.joined.is_empty() {
            true => found.map(|(written, _)| written.clone()),
            false => scope.identity(qualifier.as_deref(), &name),
        };
        let (Some((_, data_type)), Some(written)) = (found, identity) else {
            return Err(refused(
                "group_by",
                format!("`{name}` names no input column, and no rule reads it as an output name"),
            ));
        };
        grouped_type("group_by", *data_type)?;
        if !names.contains(&written) {
            names.push(written);
        }
    }
    Ok(Some(names))
}

/// A refusal, under `kind`, for a type whose equal values PostgreSQL cannot group, or may write differently than DuckDB keeps them.
fn grouped_type(kind: &str, data_type: PostgresType) -> Result<(), Refusal> {
    if matches!(data_type, PostgresType::Xml | PostgresType::Snapshot { .. }) {
        return Err(outside(
            kind,
            format!(
                "PostgreSQL has no equality for {} to group by",
                data_type.name().to_lowercase()
            ),
        ));
    }
    if data_type.is_float()
        || matches!(
            data_type,
            PostgresType::Json
                | PostgresType::JsonText
                | PostgresType::JsonPath
                | PostgresType::Record
        )
        || matches!(
            data_type,
            PostgresType::Numeric {
                declared: false,
                ..
            }
        )
    {
        return Err(refused(
            kind,
            format!(
                "no rule groups {} values, whose equal values PostgreSQL may write differently",
                data_type.name()
            ),
        ));
    }
    Ok(())
}

/// A refusal, under `kind`, for a type whose equal values PostgreSQL cannot compare, or may write differently: as for grouping, and an interval, equal to another written in other units, and the geometric types, which have no equality.
pub(crate) fn equality_type(kind: &str, data_type: PostgresType) -> Result<(), Refusal> {
    grouped_type(kind, data_type)?;
    match data_type {
        PostgresType::Geometric(_) => Err(outside(
            kind,
            format!(
                "PostgreSQL could not identify an equality operator for type {}",
                data_type.name().to_lowercase()
            ),
        )),
        PostgresType::Interval => Err(refused(
            kind,
            "no rule compares intervals, whose equal values PostgreSQL may write differently"
                .to_owned(),
        )),
        _ => Ok(()),
    }
}

/// Whether a window call holds an aggregate in its call's arguments or its window, but not as its call itself.
fn window_aggregates(window: &serde_json::Map<String, Value>) -> bool {
    window.iter().any(|(part, inner)| match part.as_str() {
        "this" => node_kind(inner)
            .and_then(|(_, call)| call.get("args"))
            .is_some_and(aggregates_in),
        _ => aggregates_in(inner),
    })
}

/// Whether `node` holds an aggregate call that makes its block aggregate, leaving out window calls but not their arguments, and subqueries, whose aggregates belong to their own block.
fn aggregates_in(node: &Value) -> bool {
    match node {
        Value::Object(fields) => fields.iter().any(|(key, value)| match key.as_str() {
            "aggregate_function" | "within_group" => true,
            "function"
                if value
                    .get("name")
                    .and_then(Value::as_str)
                    .is_some_and(|name| AGGREGATE_NAMES.contains(&name)) =>
            {
                true
            }
            "keyword_call"
                if value
                    .get("kind")
                    .and_then(Value::as_str)
                    .is_some_and(|kind| JSON_AGGREGATE_KINDS.contains(&kind)) =>
            {
                true
            }
            "window_function" => value.as_object().is_some_and(window_aggregates),
            "select" | "subquery" | "query" => false,
            _ => aggregates_in(value),
        }),
        Value::Array(items) => items.iter().any(aggregates_in),
        _ => false,
    }
}

/// A projection item's result columns: an aliased expression, a column, a function call named as PostgreSQL names it, or `*`.
fn projected(item: &Value, site: Site<'_>) -> Result<Vec<(String, Emitted)>, Refusal> {
    let unnamed = || {
        refused(
            "select",
            "no rule names an unaliased result column that is no column or unqualified function call"
                .to_owned(),
        )
    };
    let named = match node_kind(item) {
        Some(("alias", payload)) => {
            let alias = understood(payload, "alias", &["this", "alias"])?;
            let name = identifier(field(alias, "alias"))?;
            vec![(name, expression(field(alias, "this"), site)?)]
        }
        Some(("star", payload)) if !site.scope.row.is_empty() => {
            understood(payload, "star", &[])?;
            site.scope.row.clone()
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
            let name = identifier(field(column, "name"))?;
            vec![(name, expression(item, site)?)]
        }
        Some(("function", call)) => {
            let name = called_name(call).ok_or_else(unnamed)?;
            vec![(name, expression(item, site)?)]
        }
        _ => return Err(unnamed()),
    };
    if let Some((name, _)) = named
        .iter()
        .find(|(_, emitted)| emitted.data_type == PostgresType::Null)
    {
        return Err(refused(
            "select",
            format!("no rule types the bare NULL result column `{name}` as PostgreSQL does"),
        ));
    }
    Ok(named)
}

/// An `ORDER BY` item in DuckDB.
struct Sorted {
    /// The key as `ORDER BY` reads it, an output by its name.
    key: String,
    /// The key with an output's expression in place of its name, as a window or `DISTINCT ON` reads it.
    inline: String,
    /// The direction with the null ordering written out.
    direction: String,
}

/// `ORDER BY` with each item's null ordering written out: PostgreSQL sorts NULLs as larger than every value.
fn order(order_by: &Value, site: Site<'_>, distinct: bool) -> Result<Vec<Sorted>, Refusal> {
    let order_by = understood(order_by, "order_by", &["expressions"])?;
    let _rule = site.log.rule(ORDER_RULE);
    let mut items: Vec<Sorted> = Vec::new();
    for ordered in list(order_by, "expressions") {
        let ordered = understood(ordered, "ordered", &["this", "desc", "nulls_first"])?;
        let (key, inline) = sort_key(field(ordered, "this"), site, distinct)?;
        items.push(Sorted {
            key: key.sql,
            inline,
            direction: direction(ordered),
        });
    }
    Ok(items)
}

/// An `ORDER BY` item's direction as DuckDB writes it, the null ordering written out: PostgreSQL sorts NULLs as larger than every value.
pub(crate) fn direction(ordered: &Payload) -> String {
    let desc = flag(ordered, "desc");
    let nulls_first = field(ordered, "nulls_first").as_bool().unwrap_or(desc);
    format!(
        "{}{}",
        match desc {
            true => " DESC",
            false => " ASC",
        },
        match nulls_first {
            true => " NULLS FIRST",
            false => " NULLS LAST",
        }
    )
}

/// An `ORDER BY` or `DISTINCT ON` key, read as PostgreSQL reads it: a position or a bare output name names an output, anything else reads the input. The key as `ORDER BY` reads it, and its SQL with an output's expression in place of its name.
pub(crate) fn sort_key(
    node: &Value,
    site: Site<'_>,
    distinct: bool,
) -> Result<(Emitted, String), Refusal> {
    let by_position = output_at(node, site)?;
    let key_node = by_position.as_ref().unwrap_or(node);
    let output = output_name(key_node, site);
    if output.is_none()
        && let Some(name) = case_shadowed_column(key_node, site)
    {
        return Err(refused(
            "order_by",
            format!(
                "no rule tells `{name}` from an output name differing only in case, as DuckDB does not"
            ),
        ));
    }
    if distinct && output.is_none() {
        return Err(refused(
            "order_by",
            "no rule converts a SELECT DISTINCT key that is not an output name".to_owned(),
        ));
    }
    let key_site = Site {
        outputs: site.outputs && matches!(node_kind(key_node), Some(("column", _))),
        ..site
    };
    let key = expression(key_node, key_site)?;
    json_compared("order_by", &[&key])?;
    if key.literal.is_some() {
        return Err(refused(
            "order_by",
            "no rule converts an ORDER BY key that is a constant other than a position".to_owned(),
        ));
    }
    let inline = match output.as_deref().and_then(|name| site.scope.output(name)) {
        Some((_, emitted)) => emitted.sql.clone(),
        None => key.sql.clone(),
    };
    Ok((key, inline))
}

/// The output a key names: PostgreSQL reads an output name only as a whole bare key, and under DISTINCT sorts only by outputs.
fn output_name(key: &Value, site: Site<'_>) -> Option<String> {
    match node_kind(key) {
        Some(("column", column)) => column
            .as_object()
            .filter(|column| field(column, "table").is_null())
            .and_then(column_name)
            .filter(|name| site.scope.output(name).is_some()),
        _ => None,
    }
}

/// The output an `ORDER BY` position names, as a reference to its name, `None` for a key that is no integer literal: PostgreSQL rejects a position outside the select list, and no rule tells apart outputs sharing the name.
fn output_at(key: &Value, site: Site<'_>) -> Result<Option<Value>, Refusal> {
    let Some(("literal", literal)) = node_kind(key) else {
        return Ok(None);
    };
    let literal = understood(literal, "literal", &["literal_type", "value"])?;
    let Some(position) = field(literal, "value")
        .as_str()
        .filter(|_| field(literal, "literal_type").as_str() == Some("number"))
        .and_then(digits_value)
    else {
        return Ok(None);
    };
    let outputs = &site.scope.outputs;
    let Some((name, _)) = outputs
        .iter()
        .zip(1_u64..)
        .find(|(_, number)| *number == position)
        .map(|(output, _)| output)
    else {
        return Err(outside(
            "order_by",
            format!("ORDER BY position {position} is not in the select list"),
        ));
    };
    if outputs.iter().filter(|(output, _)| output == name).count() > 1 {
        return Err(refused(
            "order_by",
            format!("no rule orders by the position of `{name}`, which another output shares"),
        ));
    }
    Ok(Some(
        json!({ "column": { "name": { "name": name, "quoted": true } } }),
    ))
}

/// A column key's name when an output's differs from it only in case: DuckDB reads that output, PostgreSQL the input column.
fn case_shadowed_column(key: &Value, site: Site<'_>) -> Option<String> {
    let Some(("column", column)) = node_kind(key) else {
        return None;
    };
    if !site.scope.joined.is_empty() {
        return None;
    }
    let name = column.as_object().and_then(column_name)?;
    site.scope
        .outputs
        .iter()
        .any(|(output, _)| output.eq_ignore_ascii_case(&name))
        .then_some(name)
}

/// The name of a column reference, `None` when it is no identifier conversion reads.
fn column_name(column: &Payload) -> Option<String> {
    let Ok(name) = identifier(field(column, "name")) else {
        return None;
    };
    Some(name)
}

/// `LIMIT`, `FETCH FIRST ... ROWS ONLY` and `OFFSET`, each a non-negative integer literal, as DuckDB's `LIMIT` and `OFFSET`: `LIMIT ALL`, which PostgreSQL reads as `LIMIT NULL`, limits nothing, and a `FETCH` without a count takes one row. `FETCH ... WITH TIES` writes no `LIMIT`: its count comes back, for the block to keep the rows ranked within it.
fn row_clauses(
    select: &serde_json::Map<String, Value>,
) -> Result<(String, Option<String>), Refusal> {
    let present = |key: &str| select.get(key).filter(|clause| !clause.is_null());
    let mut sql = String::new();
    let mut ties = None;
    match (present("limit"), present("fetch")) {
        (Some(_), Some(_)) => {
            return Err(refused(
                "fetch",
                "no rule converts both LIMIT and FETCH".to_owned(),
            ));
        }
        (Some(limit), None)
            if matches!(
                node_kind(field(understood(limit, "limit", &["this"])?, "this")),
                Some(("null", _))
            ) => {}
        (Some(limit), None) => sql.push_str(&format!(" LIMIT {}", row_limit(limit)?)),
        (None, Some(fetch)) => {
            let fetch = understood(fetch, "fetch", &["count", "direction", "rows", "with_ties"])?;
            let count = match field(fetch, "count") {
                Value::Null => "1".to_owned(),
                count => row_count(count, "fetch")?,
            };
            match flag(fetch, "with_ties") {
                true => ties = Some(count),
                false => sql.push_str(&format!(" LIMIT {count}")),
            }
        }
        (None, None) => {}
    }
    if let Some(offset) = present("offset") {
        if ties.is_some() {
            return Err(refused(
                "fetch",
                "no rule converts FETCH ... WITH TIES after an OFFSET".to_owned(),
            ));
        }
        let offset = understood(offset, "offset", &["this", "rows"])?;
        sql.push_str(&format!(
            " OFFSET {}",
            row_count(field(offset, "this"), "offset")?
        ));
    }
    Ok((sql, ties))
}

/// The DuckDB clause keeping the rows that rank within `count` by the `ORDER BY` items, `FETCH FIRST count ROWS WITH TIES`: a row ties with the last one PostgreSQL takes exactly when its rank is within the count.
pub(crate) fn tied(inline: &[String], count: &str) -> String {
    format!(
        " QUALIFY rank() OVER (ORDER BY {}) <= {count}",
        inline.join(", ")
    )
}

/// A `LIMIT` of a non-negative integer literal.
pub(crate) fn row_limit(limit: &Value) -> Result<String, Refusal> {
    let limit = understood(limit, "limit", &["this"])?;
    row_count(field(limit, "this"), "limit")
}

/// The row count `node` of the clause `kind`, a non-negative integer literal.
pub(crate) fn row_count(node: &Value, kind: &str) -> Result<String, Refusal> {
    let count = match node_kind(node) {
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
            kind,
            format!(
                "no rule converts a {} other than a non-negative integer",
                kind.to_ascii_uppercase()
            ),
        )),
    }
}

/// The DuckDB SQL of the `GROUP BY` key `key`: a column a join merged reads the merged value, as PostgreSQL groups it.
fn group_key(key: &str, scope: &Scope) -> String {
    match key.strip_prefix(MERGED_KEY) {
        _ if scope.joined.is_empty() => quoted(key),
        Some(name) => scope
            .row
            .iter()
            .find(|(column, _)| column == name)
            .map_or_else(|| quoted(name), |(_, emitted)| emitted.sql.clone()),
        None => key.to_owned(),
    }
}

/// The column name PostgreSQL gives an unaliased call of an unqualified function: its name, folded to lower case unless quoted; `None` for a qualified name.
fn called_name(call: &Value) -> Option<String> {
    let name = call.get("name").and_then(Value::as_str)?;
    let quoted = call.get("quoted").and_then(Value::as_bool) == Some(true);
    match (name.contains('.'), quoted) {
        (true, _) => None,
        (false, true) => Some(name.to_owned()),
        (false, false) => Some(name.to_ascii_lowercase()),
    }
}
