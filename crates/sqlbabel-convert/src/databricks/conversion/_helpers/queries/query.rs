//! A query to DuckDB: the input fixture, one query block over it, and its clauses.

use serde_json::Value;
use sqlbabel_diagnostics::classification::models::{Construct, ConstructFamily};
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_policy::policy::constants::ESTIMATE;

use crate::databricks::conversion::_helpers::expressions::dispatch::{
    collation, expression, operand,
};
use crate::databricks::conversion::_helpers::expressions::literals::typed;
use crate::databricks::conversion::_helpers::expressions::operators::{as_type, common_type};
use crate::databricks::conversion::_helpers::expressions::patterns::lower_cased;
use crate::databricks::conversion::_helpers::expressions::windows::{
    inlined_windows, spelled, spelled_item,
};
use crate::databricks::conversion::_helpers::functions::buckets::{
    WINDOW_COLUMN, WINDOW_NAME, window_calls, window_key,
};
use crate::databricks::conversion::_helpers::functions::geometries::geography_result;
use crate::databricks::conversion::_helpers::functions::intervals::interval_text;
use crate::databricks::conversion::_helpers::functions::numbers::java_digits_text;
use crate::databricks::conversion::_helpers::functions::sessions::{
    SESSION_COLUMN, SESSION_NAME, SessionRows, grouped_sessions, session_filter,
};
use crate::databricks::conversion::_helpers::functions::structs::{
    rendered_fields, struct_array_text, struct_text,
};
use crate::databricks::conversion::_helpers::functions::variants::{
    kept_read, text_kept, variant_text,
};
use crate::databricks::conversion::_helpers::queries::generators::{
    SelectGenerator, generated, select_generator, selected,
};
use crate::databricks::conversion::_helpers::queries::grouping::{
    aggregates, group_by, grouping_columns, not_positional, ungrouped_column,
};
use crate::databricks::conversion::_helpers::queries::joins::{Source, comma_lateral, joined};
use crate::databricks::conversion::_helpers::queries::partitioning::partitioning;
use crate::databricks::conversion::_helpers::queries::pivots::{pivoted, unpivoted};
use crate::databricks::conversion::_helpers::support::scope::{Columns, Scope, Site, column_read};
use crate::databricks::conversion::_helpers::support::tree::{
    Payload, constant_text, digits_value, field, flag, identifier, identifier_parts, list,
    node_kind, outside, quoted, refused, understood, unresolved_node,
};
use crate::databricks::conversion::constants::{
    ALL_KEYWORD, AUTO_SUBQUERY_NAME, BINARY_COLLATION, CALENDAR_EQUALITY, COLLATION_KIND,
    COLUMN_KIND, CONTROL_CHARACTERS, CONTROL_ERROR, FIXTURE_RULE, FLOAT_LEAST_NORMAL,
    FLOAT_TEXT_DIGITS, FLOAT_TEXT_ERROR, FUNCTION_KIND, IDENTIFIER_NAME, JAVA_FLOAT_TEXT_LIMIT,
    LAMBDA_ELEMENT, LOWER_CASE_COLLATION, LOWER_CASE_READ, ORDER_RULE, RENDERED_ELEMENTS,
    SELECT_RULE, SET_OPERATION_RULE, SHAPE_EQUALITY, SHAPE_RESULT_ERROR, SHAPE_TEXT_DIVERGENCE,
    UNION_KIND, VALUES_KIND, WINDOW_KIND,
};
use crate::databricks::conversion::models::{DatabricksType, Element, Emitted, Literal, Output};

/// A common table expression: its name as written, its DuckDB definition and its columns.
#[derive(Clone)]
struct Table {
    name: String,
    sql: String,
    columns: Columns,
    /// Whether its rows come from inline VALUES or a table, which Databricks evaluates expressions on.
    reads_values: bool,
    /// Whether a query defines it, so a column of it may read an expression: a common table no fixture defines, or a view.
    derived: bool,
    /// Whether it is a table an effect case stores, not a view, a common table or the fixture.
    stored: bool,
    /// Its VARIANT columns whose JSON is held as the text PARSE_JSON read, as [`text_kept`] keeps it.
    texts: Vec<String>,
}

/// The DuckDB SQL of a statement and its result columns, or the refusal of its first unhandled part.
pub(crate) fn statement(
    node: &Value,
    log: &ProvenanceLog,
) -> Result<(String, Vec<(String, DatabricksType)>), Refusal> {
    query(node, log, &[], Output::Written)
}

/// The DuckDB SQL of a query reading the tables and views an effect case defined, by name, columns and whether each is a view, and its columns; its values stay DuckDB values, for a statement to store.
pub(crate) fn defined_query(
    node: &Value,
    log: &ProvenanceLog,
    defined: &[(String, Columns, bool)],
) -> Result<(String, Columns), Refusal> {
    let outer: Vec<Table> = defined
        .iter()
        .map(|(name, columns, view)| Table {
            name: name.clone(),
            sql: String::new(),
            columns: columns.clone(),
            reads_values: true,
            derived: *view,
            stored: !*view,
            texts: Vec::new(),
        })
        .collect();
    query(node, log, &outer, Output::Kept)
}

/// The DuckDB SQL and columns of a subquery in an expression, which reads no table or column of the query around it; its columns name no result column for a divergence.
pub(crate) fn subquery(
    node: &Value,
    log: &ProvenanceLog,
) -> Result<(String, Vec<(String, DatabricksType)>), Refusal> {
    log.without_column_divergences(|| query(node, log, &[], Output::Kept))
}

/// A query: one block or a set operation of blocks, reading the common tables `outer` defines; its results written as Databricks returns them when `output` is the statement's, else kept as DuckDB values.
fn query(
    node: &Value,
    log: &ProvenanceLog,
    outer: &[Table],
    output: Output,
) -> Result<(String, Vec<(String, DatabricksType)>), Refusal> {
    match node_kind(node) {
        Some(("select", payload)) => select(payload, log, outer, output),
        Some((kind @ ("union" | "intersect" | "except"), payload)) => {
            set_operation(kind, payload, log, (outer, output))
        }
        Some((VALUES_KIND, payload)) => {
            let values = understood(payload, VALUES_KIND, &["expressions"])?;
            let _rule = log.rule(FIXTURE_RULE);
            let (columns, rows, _) =
                value_rows(list(values, "expressions"), (&[], false), VALUES_KIND, log)?;
            let items: Vec<String> = columns
                .iter()
                .map(|(name, data_type)| {
                    let value = column_read(None, name, *data_type);
                    let value = match output {
                        Output::Written => rendered(&value, log),
                        Output::Read | Output::Kept => value.sql,
                    };
                    format!("{value} AS {}", quoted(name))
                })
                .collect();
            Ok((format!("SELECT {} FROM {rows}", items.join(", ")), columns))
        }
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
    outer: &[Table],
    output: Output,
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
            "joins",
            "offset",
            "distribute_by",
            "sort_by",
            "cluster_by",
            "hint",
            "lateral_views",
            "from_first",
            "table_statement",
            "pipe_operators",
        ],
    )?;
    let inlined = inlined_windows(select)?;
    let select = inlined.as_ref().unwrap_or(select);
    let _rule = log.rule(SELECT_RULE);
    let sources_start = log.divergence_mark();
    let own = match field(select, "with") {
        Value::Null => Vec::new(),
        with => common_tables(with, log, outer)?,
    };
    let tables: Vec<Table> = outer.iter().chain(&own).cloned().collect();
    let (grouped, mut scope, source) = sessioned_from(select, &tables, log)?;
    let select = grouped.as_ref().unwrap_or(select);
    let items = list(select, "expressions");
    if field(select, "group_by").is_null() && ungrouped_column(items) {
        return Err(outside(
            "select",
            "an aggregate beside a column read outside any aggregate, without GROUP BY, which Databricks rejects"
                .to_owned(),
        ));
    }
    let (calls, sessions) = block_calls(select)?;
    let generator = select_generator(items)?;
    let (source, mut generated_columns, tie) =
        generator_source(select, generator, source, (&scope, log))?;
    let sources = sources_start..log.divergence_mark();
    let mut sql = with_clause(&own);
    sql.push_str(match flag(select, "distinct") {
        true => "SELECT DISTINCT ",
        false => "SELECT ",
    });
    if let Some(group) = select.get("group_by").filter(|group| !group.is_null()) {
        scope = grouped_scope(group, scope, log)?;
    }
    let windows = [field(select, "group_by"), field(select, "having")]
        .iter()
        .all(|clause| clause.is_null());
    let mut outputs: Vec<(String, Emitted)> = Vec::new();
    let mut aggregated: Vec<bool> = Vec::new();
    for (position, item) in items.iter().enumerate() {
        let projection = Site {
            log,
            scope: &scope,
            aggregates: generator.is_none(),
            outputs: false,
            windows: windows && generator.is_none(),
            order_free: false,
        };
        let mark = log.divergence_mark();
        let first = outputs.len();
        match generator {
            Some((at, ..)) if at == position => {
                outputs.extend(generated_columns.take().unwrap_or_default());
            }
            _ => outputs.extend(projected(item, projection)?),
        }
        aggregated.resize(outputs.len(), aggregates(item));
        for column in first..outputs.len() {
            log.column_divergences(mark..usize::MAX, column);
        }
    }
    for column in 0..outputs.len() {
        log.column_divergences(sources.clone(), column);
    }
    written_outputs(&outputs, output, flag(select, "distinct"))?;
    estimates_written(&outputs, output, log)?;
    if flag(select, "distinct")
        && let Some(reason) = outputs
            .iter()
            .find_map(|(_, emitted)| match emitted.data_type {
                DatabricksType::CalendarInterval => Some(CALENDAR_EQUALITY),
                DatabricksType::LowerCaseString => Some(LOWER_CASE_READ),
                shape if shape.is_shape() => Some(SHAPE_EQUALITY),
                _ => None,
            })
    {
        return Err(refused("distinct", reason.to_owned()));
    }
    let items: Vec<String> = outputs
        .iter()
        .map(|(name, emitted)| {
            let value = match output {
                Output::Written => rendered(emitted, log),
                Output::Read | Output::Kept => emitted.sql.clone(),
            };
            format!("{value} AS {}", quoted(name))
        })
        .collect();
    sql.push_str(&items.join(", "));
    if let Some(source) = source {
        sql.push_str(&format!(" FROM {source}"));
    }
    let row = Site {
        log,
        scope: &scope,
        aggregates: false,
        outputs: false,
        windows: false,
        order_free: false,
    };
    partitioning(select, row)?;
    sql.push_str(&where_clause(select, (&calls, &sessions), row)?);
    if let Some(group) = select.get("group_by").filter(|group| !group.is_null()) {
        let keyed: Vec<(&Emitted, bool)> = outputs
            .iter()
            .zip(&aggregated)
            .map(|((_, output), aggregated)| (output, *aggregated))
            .collect();
        if let Some(clause) = group_by(group, &keyed, row)? {
            sql.push_str(&clause);
        }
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
        if let Some(tie) = tie.filter(|_| !flag(select, "distinct")) {
            sql.push_str(&format!(", {tie} ASC"));
        }
    }
    if let Some(limit) = select
        .get("limit")
        .filter(|limit| !limit.is_null() && !limits_all(limit))
    {
        sql.push_str(&format!(" LIMIT {}", row_count(limit, "limit")?));
    }
    if let Some(offset) = select.get("offset").filter(|offset| !offset.is_null()) {
        sql.push_str(&format!(" OFFSET {}", row_count(offset, "offset")?));
    }
    Ok((sql, columns))
}

/// The arguments of the block's calls of the time window function `name`, in its SELECT list and GROUP BY; refused for one elsewhere, or for two windows unalike, which Databricks rejects.
fn block_windows<'a>(select: &'a Payload, name: &str) -> Result<Vec<&'a [Value]>, Refusal> {
    let calls: Vec<&[Value]> = list(select, "expressions")
        .iter()
        .chain([field(select, "group_by")])
        .flat_map(|node| window_calls(node, name))
        .collect();
    let elsewhere = ["where_clause", "having", "order_by", "qualify"]
        .iter()
        .any(|clause| !window_calls(field(select, clause), name).is_empty());
    match elsewhere || calls.iter().any(|call| *call != calls[0]) {
        true => Err(refused(
            "select",
            format!(
                "no rule converts {name} outside the SELECT list and GROUP BY, or two windows in one block"
            ),
        )),
        false => Ok(calls),
    }
}

/// The arguments of a block's WINDOW calls, then of its SESSION_WINDOW calls read per row.
type BlockCalls<'a> = (Vec<&'a [Value]>, Vec<&'a [Value]>);

/// The arguments of the block's WINDOW calls and of its SESSION_WINDOW calls read per row, as [`block_windows`] finds them; refused for SESSION_WINDOW beside WINDOW or a GROUP BY, which a grouped SESSION_WINDOW has already been rewritten out of.
fn block_calls(select: &Payload) -> Result<BlockCalls<'_>, Refusal> {
    let calls = block_windows(select, WINDOW_NAME)?;
    let sessions = block_windows(select, SESSION_NAME)?;
    match !sessions.is_empty() && (!calls.is_empty() || !field(select, "group_by").is_null()) {
        true => Err(refused(
            "select",
            "no rule converts SESSION_WINDOW beside WINDOW, or in a block whose GROUP BY is not that SESSION_WINDOW"
                .to_owned(),
        )),
        false => Ok((calls, sessions)),
    }
}

/// The scope and source [`from`] reads for the block; and for a block grouped by a bare SESSION_WINDOW call, the block with that call, wherever it appears, read as the column [`SESSION_COLUMN`], which the scope gains, and its WHERE clause moved under the sessions, as Databricks filters rows before it places them, over the source with each row's session.
fn sessioned_from(
    select: &Payload,
    tables: &[Table],
    log: &ProvenanceLog,
) -> Result<(Option<Payload>, Scope, Option<String>), Refusal> {
    let (mut scope, source) = from(select, tables, log)?;
    let group = match field(select, "group_by") {
        Value::Null => return Ok((None, scope, source)),
        group => understood(group, "group_by", &["expressions", "all", "with_modifier"])?,
    };
    let items = list(group, "expressions");
    let Some(key) = items.iter().find(|item| window_key(item, SESSION_NAME)) else {
        return Ok((None, scope, source));
    };
    let blocked = flag(group, "all")
        || !field(group, "with_modifier").is_null()
        || scope.qualified()
        || scope.names_column(SESSION_COLUMN)
        || !list(select, "lateral_views").is_empty();
    let (Some(source), false) = (source.as_deref(), blocked) else {
        return Err(refused(
            "group_by",
            "no rule converts a GROUP BY of SESSION_WINDOW without FROM, beside ALL or a modifier, over a join or a lateral view, or over a column named session_window"
                .to_owned(),
        ));
    };
    let row = Site {
        log,
        scope: &scope,
        aggregates: false,
        outputs: false,
        windows: false,
        order_free: false,
    };
    let own = match clause(select, "where_clause")? {
        Some(filter) => Some(condition(filter, row, "where")?),
        None => None,
    };
    let keys = items
        .iter()
        .filter(|item| *item != key)
        .map(|item| Ok(not_positional(expression(item, row)?, "group_by")?.sql))
        .collect::<Result<Vec<String>, Refusal>>()?;
    let args = match node_kind(key) {
        Some((_, call)) => call
            .get("args")
            .and_then(Value::as_array)
            .map_or(&[][..], Vec::as_slice),
        None => &[],
    };
    let rows = SessionRows {
        keys: &keys,
        source,
        own,
    };
    let (sessioned, column) = grouped_sessions(args, rows, row)?;
    let read = serde_json::json!({ (COLUMN_KIND): { "name": { "name": SESSION_COLUMN, "quoted": false } } });
    let mut rewritten = select.clone();
    rewritten.remove("where_clause");
    for clause in ["expressions", "group_by", "having", "order_by", "qualify"] {
        if let Some(node) = rewritten.get_mut(clause) {
            *node = replaced(node, key, &read);
        }
    }
    scope.visible.push((SESSION_COLUMN.to_owned(), column));
    Ok((Some(rewritten), scope, Some(sessioned)))
}

/// `node` with every node equal to `target` outside any subquery replaced by `with`.
fn replaced(node: &Value, target: &Value, with: &Value) -> Value {
    if node == target {
        return with.clone();
    }
    match node {
        Value::Object(fields) => Value::Object(
            fields
                .iter()
                .map(|(kind, value)| match kind.as_str() {
                    "subquery" | "select" => (kind.clone(), value.clone()),
                    _ => (kind.clone(), replaced(value, target, with)),
                })
                .collect(),
        ),
        Value::Array(items) => Value::Array(
            items
                .iter()
                .map(|item| replaced(item, target, with))
                .collect(),
        ),
        other => other.clone(),
    }
}

/// `scope` grouped by `group`, returned: the grouping columns GROUPING reads, and the window a `GROUP BY` of WINDOW names [`WINDOW_COLUMN`].
fn grouped_scope(group: &Value, mut scope: Scope, log: &ProvenanceLog) -> Result<Scope, Refusal> {
    let keys = Site {
        log,
        scope: &scope,
        aggregates: false,
        outputs: false,
        windows: false,
        order_free: false,
    };
    let window = grouped_window(group, keys)?;
    let grouping = grouping_columns(group, keys)?;
    scope.grouping = grouping;
    if let Some(window) = window {
        scope.visible.push((WINDOW_COLUMN.to_owned(), window));
    }
    Ok(scope)
}

/// The window a `GROUP BY` of a bare WINDOW call groups by, which the block reads as [`WINDOW_COLUMN`] unless a column has that name; `None` without one.
fn grouped_window(group: &Value, keys: Site<'_>) -> Result<Option<Emitted>, Refusal> {
    let group = understood(group, "group_by", &["expressions", "all", "with_modifier"])?;
    match list(group, "expressions")
        .iter()
        .find(|item| window_key(item, WINDOW_NAME))
    {
        Some(item) if !keys.scope.names_column(WINDOW_COLUMN) => Ok(Some(expression(item, keys)?)),
        _ => Ok(None),
    }
}

/// The block's WHERE clause: its own condition, a WINDOW's time not NULL, as Databricks drops the rows a window cannot place, and the rows a SESSION_WINDOW keeps.
fn where_clause(
    select: &Payload,
    (calls, sessions): (&[&[Value]], &[&[Value]]),
    row: Site<'_>,
) -> Result<String, Refusal> {
    let mut filters: Vec<String> = Vec::new();
    if let Some(filter) = clause(select, "where_clause")? {
        filters.push(condition(filter, row, "where")?);
    }
    if let Some(time) = calls.first().and_then(|call| call.first()) {
        filters.push(format!("({}) IS NOT NULL", expression(time, row)?.sql));
    }
    if let Some(session) = sessions.first() {
        filters.push(session_filter(session, row)?);
    }
    Ok(match filters.as_slice() {
        [] => String::new(),
        [filter] => format!(" WHERE {filter}"),
        filters => {
            let filters: Vec<String> = filters.iter().map(|filter| format!("({filter})")).collect();
            format!(" WHERE {}", filters.join(" AND "))
        }
    })
}

/// A block's FROM clause, its SELECT list generator's columns and its row-order key, as [`generator_source`] gives them.
type GeneratorSource = (
    Option<String>,
    Option<Vec<(String, Emitted)>>,
    Option<String>,
);

/// The block's FROM clause with its SELECT list generator joined, the generator's columns and its row-order key; `source` alone without one. No rule converts a generator in a block with GROUP BY, HAVING or QUALIFY.
fn generator_source(
    select: &Payload,
    generator: Option<SelectGenerator<'_>>,
    source: Option<String>,
    (scope, log): (&Scope, &ProvenanceLog),
) -> Result<GeneratorSource, Refusal> {
    let Some((_, call, aliases)) = generator else {
        return Ok((source, None, None));
    };
    let grouped = ["group_by", "having", "qualify"]
        .iter()
        .any(|clause| !field(select, clause).is_null());
    if grouped {
        return Err(refused(
            "select",
            "no rule converts a SELECT list generator in a block with GROUP BY, HAVING or QUALIFY"
                .to_owned(),
        ));
    }
    let site = Site {
        log,
        scope,
        aggregates: false,
        outputs: false,
        windows: false,
        order_free: false,
    };
    let (from, columns, tie) = selected(call, aliases, source, site)?;
    Ok((Some(from), Some(columns), tie))
}

/// `left UNION|INTERSECT|EXCEPT [ALL|DISTINCT] right`, with its own common tables, ORDER BY and LIMIT; the branches must give the same types, as no rule widens them.
fn set_operation(
    kind: &str,
    payload: &Value,
    log: &ProvenanceLog,
    (outer, output): (&[Table], Output),
) -> Result<(String, Vec<(String, DatabricksType)>), Refusal> {
    let operation = understood(
        payload,
        kind,
        &[
            "left", "right", "all", "distinct", "keyword", "with", "order_by", "limit",
        ],
    )?;
    let _rule = log.rule(SET_OPERATION_RULE);
    let own = match field(operation, "with") {
        Value::Null => Vec::new(),
        with => common_tables(with, log, outer)?,
    };
    let tables: Vec<Table> = outer.iter().chain(&own).cloned().collect();
    let mark = log.divergence_mark();
    let branches_output = match output {
        Output::Read => Output::Kept,
        output => output,
    };
    let (left, columns) = query(field(operation, "left"), log, &tables, branches_output)?;
    let (right, right_columns) = query(field(operation, "right"), log, &tables, branches_output)?;
    let branches = mark..log.divergence_mark();
    let types = |columns: &[(String, DatabricksType)]| -> Vec<DatabricksType> {
        columns.iter().map(|(_, data_type)| *data_type).collect()
    };
    if types(&columns) != types(&right_columns) {
        return Err(refused(
            kind,
            "no rule widens the branches of a set operation to a common type".to_owned(),
        ));
    }
    let all = flag(operation, "all");
    if (!all || kind != UNION_KIND)
        && columns
            .iter()
            .any(|(_, data_type)| *data_type == DatabricksType::LowerCaseString)
    {
        return Err(refused(kind, LOWER_CASE_READ.to_owned()));
    }
    if !all
        && columns.iter().any(|(_, data_type)| {
            matches!(
                data_type,
                DatabricksType::Float
                    | DatabricksType::Double
                    | DatabricksType::CalendarInterval
                    | DatabricksType::Map(..)
                    | DatabricksType::Struct(_)
                    | DatabricksType::StructArray(_)
                    | DatabricksType::Variant
            ) || data_type.is_shape()
                || matches!(data_type, DatabricksType::Array(element) if element.is_float())
        })
    {
        return Err(refused(
            kind,
            "no rule shows Databricks and DuckDB compare floating-point, interval or map rows alike when a set operation removes duplicates"
                .to_owned(),
        ));
    }
    for column in 0..columns.len() {
        log.column_divergences(branches.clone(), column);
    }
    let mut sql = with_clause(&own);
    sql.push_str(&format!(
        "({left}) {} {}({right})",
        kind.to_ascii_uppercase(),
        if all { "ALL " } else { "" }
    ));
    let scope = Scope {
        reads_values: reads_rows(field(operation, "left"), &tables)
            || reads_rows(field(operation, "right"), &tables),
        derived: true,
        ..Scope::reading(None, columns.clone())
    };
    if let Some(order_by) = operation.get("order_by").filter(|order| !order.is_null()) {
        if output == Output::Written && columns.iter().any(|(_, data_type)| data_type.is_interval())
        {
            return Err(refused(
                "order_by",
                "no rule orders a set operation returning an interval, which its result writes as text"
                    .to_owned(),
            ));
        }
        let ordering = Site {
            log,
            scope: &scope,
            aggregates: false,
            outputs: false,
            windows: false,
            order_free: false,
        };
        sql.push_str(&format!(" ORDER BY {}", order(order_by, ordering)?));
    }
    if let Some(limit) = operation.get("limit").filter(|limit| !limit.is_null()) {
        sql.push_str(&format!(" LIMIT {}", limit_count(limit, "limit")?));
    }
    Ok((sql, columns))
}

/// A result column as Databricks returns it: an array as a JSON list of each element's text, an array of structs as a JSON list of their objects, a FLOAT's as Java writes it, an interval as its text, VOID as text NULLs.
fn rendered(emitted: &Emitted, log: &ProvenanceLog) -> String {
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
        DatabricksType::NestedArray(Element::String) => format!(
            "CASE WHEN list_bool_or(list_transform(flatten({x}), lambda {LAMBDA_ELEMENT}: \
             regexp_matches({LAMBDA_ELEMENT}, '{CONTROL_CHARACTERS}'))) THEN error('{CONTROL_ERROR}') \
             ELSE CAST(to_json({x}) AS VARCHAR) END",
            x = emitted.sql
        ),
        DatabricksType::NestedArray(_) => format!(
            "CAST(to_json(list_transform({}, lambda {LAMBDA_ELEMENT}_list: list_transform({LAMBDA_ELEMENT}_list, \
             lambda {LAMBDA_ELEMENT}: CAST({LAMBDA_ELEMENT} AS VARCHAR)))) AS VARCHAR)",
            emitted.sql
        ),
        DatabricksType::Array(Element::Float) => format!(
            "CAST(to_json(list_transform({}, lambda {LAMBDA_ELEMENT}: {})) AS VARCHAR)",
            emitted.sql,
            float_text(LAMBDA_ELEMENT)
        ),
        DatabricksType::Array(_) => format!(
            "CAST(to_json(list_transform({}, lambda {LAMBDA_ELEMENT}: CAST({LAMBDA_ELEMENT} AS VARCHAR))) AS VARCHAR)",
            emitted.sql
        ),
        DatabricksType::Map(key, value) => map_text(&emitted.sql, key, value),
        DatabricksType::Struct(fields) => struct_text(&emitted.sql, fields),
        DatabricksType::StructArray(fields) => struct_array_text(&emitted.sql, fields),
        DatabricksType::Variant => variant_text(&emitted.sql, log),
        shape @ DatabricksType::Geography(_) => {
            log.divergence(SHAPE_TEXT_DIVERGENCE, &shape_key(shape));
            geography_result(&emitted.sql)
        }
        shape if shape.is_shape() => {
            log.divergence(SHAPE_TEXT_DIVERGENCE, &shape_key(shape));
            format!(
                "(CASE WHEN {} IS NULL THEN NULL ELSE CAST(error('{SHAPE_RESULT_ERROR}') AS VARCHAR) END)",
                emitted.sql
            )
        }
        DatabricksType::Null => format!("CAST({} AS VARCHAR)", emitted.sql),
        _ => emitted.sql.clone(),
    }
}

/// The FLOAT `f` as Java's Float.toString writes it, its shortest digits plain from 10^-3 to 10^7 else as `d.dE<n>`; raising where Java can keep more digits (from 2^24, for subnormals and for powers of two below 10^-3) and for NaN, infinities and -0.0, which no recording shows in an array.
fn float_text(f: &str) -> String {
    let text = java_digits_text(f, "FLOAT", FLOAT_TEXT_DIGITS);
    format!(
        "(CASE WHEN {f} IS NULL THEN NULL \
         WHEN NOT isfinite({f}) OR abs({f}) >= {JAVA_FLOAT_TEXT_LIMIT} OR ({f} = 0 AND signbit({f})) \
         OR ({f} <> 0 AND (abs({f}) < {FLOAT_LEAST_NORMAL} \
         OR (abs({f}) < 1e-3 AND CAST(abs({f}) AS DOUBLE) = power(2.0, round(log2(abs({f}))))))) \
         THEN CAST(error('{FLOAT_TEXT_ERROR}') AS VARCHAR) \
         WHEN {f} = 0 THEN '0.0' \
         ELSE (CASE WHEN {f} < 0 THEN '-' ELSE '' END) || ({text}) END)"
    )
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

/// The `WITH` list: only the input fixture, `input AS (SELECT * FROM VALUES ... AS input(...))`.
fn common_tables(
    with: &Value,
    log: &ProvenanceLog,
    outer: &[Table],
) -> Result<Vec<Table>, Refusal> {
    let with = understood(with, "with", &["ctes", "alias_first"])?;
    let mut tables: Vec<Table> = Vec::new();
    for cte in list(with, "ctes") {
        let cte = understood(cte, "cte", &["alias", "this", "alias_first"])?;
        let name = identifier(field(cte, "alias"))?;
        if tables
            .iter()
            .chain(outer)
            .any(|table| table.name.eq_ignore_ascii_case(&name))
        {
            return Err(refused(
                "cte",
                format!("no rule shows how Databricks reads `{name}` defined twice"),
            ));
        }
        let body = field(cte, "this");
        let table = match reads_values(body) {
            true => fixture(&name, body, log)?,
            false => {
                let visible: Vec<Table> = outer.iter().chain(&tables).cloned().collect();
                let (sql, columns) = query(body, log, &visible, Output::Read)?;
                Table {
                    sql: format!("{} AS ({sql})", quoted(&name)),
                    name,
                    columns,
                    reads_values: reads_rows(body, &visible),
                    derived: true,
                    stored: false,
                    texts: Vec::new(),
                }
            }
        };
        tables.push(table);
    }
    Ok(tables)
}

/// Whether `node` is a block reading `FROM VALUES`, which only the fixture's shape converts.
fn reads_values(node: &Value) -> bool {
    node_kind(node)
        .and_then(|(_, select)| select.get("from"))
        .and_then(|from| from.get("expressions"))
        .and_then(Value::as_array)
        .is_some_and(|sources| {
            sources
                .iter()
                .any(|source| node_kind(source).is_some_and(|(kind, _)| kind == VALUES_KIND))
        })
}

/// Whether `node` reads rows Databricks evaluates expressions on before folding a NULL operand: inline VALUES anywhere in it, or a table that is not one of `tables` read from constants.
fn reads_rows(node: &Value, tables: &[Table]) -> bool {
    match node {
        Value::Object(fields) => fields.iter().any(|(kind, payload)| match kind.as_str() {
            VALUES_KIND if fields.len() == 1 => true,
            "table" if fields.len() == 1 => {
                match identifier(payload.get("name").unwrap_or(&Value::Null)) {
                    Ok(name) => named_rows(&name, tables),
                    Err(_) => true,
                }
            }
            _ => reads_rows(payload, tables),
        }),
        Value::Array(items) => items.iter().any(|item| reads_rows(item, tables)),
        _ => false,
    }
}

/// Whether the table `name` reads rows Databricks evaluates expressions on: one of `tables` defined from such rows, or none of them.
fn named_rows(name: &str, tables: &[Table]) -> bool {
    let defined = tables
        .iter()
        .rev()
        .find(|table| table.name.eq_ignore_ascii_case(name));
    defined.is_none_or(|table| table.reads_values)
}

/// `WITH` and the definitions of `tables`, or nothing when there are none.
fn with_clause(tables: &[Table]) -> String {
    match tables.is_empty() {
        true => String::new(),
        false => {
            let definitions: Vec<&str> = tables.iter().map(|table| table.sql.as_str()).collect();
            format!("WITH {} ", definitions.join(", "))
        }
    }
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
    if names.is_empty() {
        return Err(not_fixture());
    }
    let (columns, rows, texts) =
        value_rows(list(values, "expressions"), (&names, true), name, log)?;
    Ok(Table {
        name: name.to_owned(),
        sql: format!("{} AS (SELECT * FROM {rows})", quoted(name)),
        columns,
        reads_values: true,
        derived: false,
        stored: false,
        texts,
    })
}

/// `VALUES` rows as a DuckDB relation called `name`, each column typed as Databricks types an inline table: the rows' common type. Columns are named `names`, or `col1`, `col2` and so on. Where `keeps`, as for the fixture, also the VARIANT columns whose every value is PARSE_JSON of valid JSON text or NULL, each held as that text by [`text_kept`], which every read of the column guards.
fn value_rows(
    tuples: &[Value],
    (names, keeps): (&[String], bool),
    name: &str,
    log: &ProvenanceLog,
) -> Result<(Columns, String, Vec<String>), Refusal> {
    let cells = Scope {
        reads_values: true,
        ..Scope::default()
    };
    let site = Site {
        log,
        scope: &cells,
        aggregates: false,
        outputs: false,
        windows: false,
        order_free: false,
    };
    let mut rows: Vec<Vec<Emitted>> = Vec::new();
    let mut nodes: Vec<&[Value]> = Vec::new();
    for tuple in tuples {
        let cells = list(understood(tuple, "tuple", &["expressions"])?, "expressions");
        nodes.push(cells);
        rows.push(
            cells
                .iter()
                .map(|cell| expression(cell, site))
                .collect::<Result<_, _>>()?,
        );
    }
    let width = rows.first().map_or(0, Vec::len);
    if rows.is_empty() || width == 0 || rows.iter().any(|row| row.len() != width) {
        return Err(refused(
            "values",
            "no rule converts VALUES without rows of one width".to_owned(),
        ));
    }
    let names: Vec<String> = match names.is_empty() {
        true => (1..=width).map(|index| format!("col{index}")).collect(),
        false if names.len() == width => names.to_vec(),
        false => {
            return Err(refused(
                "values",
                format!("a row has {width} values for {} columns", names.len()),
            ));
        }
    };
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
    let mut texts: Vec<String> = Vec::new();
    for (index, (column, data_type)) in columns.iter().enumerate() {
        if !keeps || *data_type != DatabricksType::Variant {
            continue;
        }
        let kept: Option<Vec<String>> =
            nodes.iter().map(|cells| text_kept(&cells[index])).collect();
        if let Some(kept) = kept {
            for (row, sql) in rows.iter_mut().zip(kept) {
                row[index] = typed(sql, DatabricksType::Variant);
            }
            texts.push(column.clone());
        }
    }
    let rows_sql: Vec<String> = rows.iter().map(|row| typed_row(row, &columns)).collect();
    let quoted_names: Vec<String> = names.iter().map(|name| quoted(name)).collect();
    Ok((
        columns,
        format!(
            "(VALUES {}) AS {}({})",
            rows_sql.join(", "),
            quoted(name),
            quoted_names.join(", ")
        ),
        texts,
    ))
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

/// The relations the block reads, joined: none, common tables by name, or aliased subqueries.
fn from(
    select: &Payload,
    tables: &[Table],
    log: &ProvenanceLog,
) -> Result<(Scope, Option<String>), Refusal> {
    let joins = list(select, "joins");
    let node = field(select, "from");
    if node.is_null() {
        return match joins.is_empty() {
            true => Ok((Scope::default(), None)),
            false => Err(refused(
                "join",
                "no rule converts a join without FROM".to_owned(),
            )),
        };
    }
    let from = understood(node, "from", &["expressions"])?;
    let (first, commas) = match list(from, "expressions") {
        [first, commas @ ..] if commas.is_empty() || joins.is_empty() => (first, commas),
        [] => {
            return Err(refused("from", "no rule reads FROM no relation".to_owned()));
        }
        _ => {
            return Err(refused(
                "from",
                "no rule converts a FROM list of several relations that also joins".to_owned(),
            ));
        }
    };
    let mut rest: Vec<(Source, Option<&Value>)> = Vec::new();
    let mut views: Vec<Value> = Vec::new();
    for comma in commas {
        match comma_lateral(comma)? {
            Some(view) => views.push(view),
            None if !views.is_empty() => {
                return Err(refused(
                    "lateral",
                    "no rule converts a relation after a LATERAL one in a FROM list".to_owned(),
                ));
            }
            None => rest.push((source(comma, tables, log)?, None)),
        }
    }
    for join in joins {
        let Some(payload) = join.as_object() else {
            return Err(refused("join", "the join node has no fields".to_owned()));
        };
        rest.push((source(field(payload, "this"), tables, log)?, Some(join)));
    }
    views.extend(list(select, "lateral_views").iter().cloned());
    let reads_values = reads_rows(node, tables)
        || joins
            .iter()
            .chain(&views)
            .any(|item| reads_rows(item, tables));
    let derived = std::iter::once(first)
        .chain(commas)
        .chain(
            joins
                .iter()
                .filter_map(Value::as_object)
                .map(|join| field(join, "this")),
        )
        .any(|source| derived_source(source, tables));
    let folds_null = !rest.is_empty() || stored_source(first, tables);
    let mut held: Vec<(String, String)> = Vec::new();
    let joined_nodes = joins
        .iter()
        .filter_map(Value::as_object)
        .map(|join| field(join, "this"));
    for node in std::iter::once(first).chain(commas).chain(joined_nodes) {
        held.extend(kept_texts(node, tables)?);
    }
    let (mut scope, sql) = joined(
        source(first, tables, log)?,
        rest,
        &views,
        (
            log,
            Scope {
                reads_values,
                derived,
                folds_null,
                ..Scope::default()
            },
        ),
    )?;
    let qualified = scope.qualified();
    let texts: Vec<(String, String)> = held
        .iter()
        .map(|(relation, column)| {
            let table = qualified.then_some(relation.as_str());
            let read = column_read(table, column, DatabricksType::Variant).sql;
            let guarded = kept_read(&read, log);
            (read, guarded)
        })
        .collect();
    for (_, read) in &mut scope.visible {
        if let Some((_, guarded)) = texts.iter().find(|(held, _)| *held == read.sql) {
            read.sql.clone_from(guarded);
        }
    }
    scope.texts = texts;
    Ok((scope, Some(sql)))
}

/// The name a `FROM` table node reads: `schema.name` when qualified, as the catalog keeps a table of a schema the case created.
fn table_name(table: &Value) -> Result<String, Refusal> {
    let name = identifier(table.get("name").unwrap_or(&Value::Null))?;
    match table.get("schema").filter(|schema| !schema.is_null()) {
        None => Ok(name),
        Some(schema) => Ok(format!("{}.{name}", identifier(schema)?)),
    }
}

/// The part of `name` after its last dot: what a query calls a qualified table it reads unaliased.
pub(crate) fn last_part(name: &str) -> &str {
    name.rsplit('.').next().unwrap_or(name)
}

/// Whether a column of the relation `node` may read an expression a query defines: a subquery, a PIVOT or UNPIVOT, or a common table or view a query defines.
fn derived_source(node: &Value, tables: &[Table]) -> bool {
    match node_kind(node) {
        Some(("subquery" | "pivot" | "unpivot", _)) => true,
        Some(("table", table)) => match table_name(table) {
            Ok(name) => tables
                .iter()
                .rev()
                .find(|table| table.name.eq_ignore_ascii_case(&name))
                .is_some_and(|table| table.derived),
            Err(_) => false,
        },
        _ => false,
    }
}

/// The columns of the relation `node` held as the JSON text PARSE_JSON read, by the name the block calls the relation and the column: those of a fixture read by name.
fn kept_texts(node: &Value, tables: &[Table]) -> Result<Vec<(String, String)>, Refusal> {
    let Some(("table", table)) = node_kind(node) else {
        return Ok(Vec::new());
    };
    let name = table_name(table)?;
    let Some(defined) = tables
        .iter()
        .rev()
        .find(|table| table.name.eq_ignore_ascii_case(&name))
    else {
        return Ok(Vec::new());
    };
    let relation = match table.get("alias").filter(|alias| !alias.is_null()) {
        None => last_part(&defined.name).to_owned(),
        Some(alias) => identifier(alias)?,
    };
    let mut renamed: Vec<String> = Vec::new();
    for alias in table
        .get("column_aliases")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default()
    {
        renamed.push(identifier(alias)?);
    }
    Ok(defined
        .columns
        .iter()
        .enumerate()
        .filter(|(_, (column, _))| defined.texts.contains(column))
        .map(|(index, (column, _))| {
            let name = renamed.get(index).unwrap_or(column);
            (relation.clone(), name.clone())
        })
        .collect())
}

/// Whether the relation `node` is a table an effect case stores, read by name.
fn stored_source(node: &Value, tables: &[Table]) -> bool {
    let Some(("table", table)) = node_kind(node) else {
        return false;
    };
    table_name(table).is_ok_and(|name| {
        tables
            .iter()
            .rev()
            .find(|table| table.name.eq_ignore_ascii_case(&name))
            .is_some_and(|table| table.stored)
    })
}

/// One relation of `FROM`: a common table by name, or an aliased subquery. A PIVOT converts only when every aggregate is a number or BOOLEAN, the only case where Databricks pivots in two phases and gives NULL for a value a group has no rows of; otherwise each aggregate returns its own result for no rows, such as 0 or [].
fn source(node: &Value, tables: &[Table], log: &ProvenanceLog) -> Result<Source, Refusal> {
    match node_kind(node) {
        Some(("table", payload)) => {
            let table = understood(
                payload,
                "table",
                &[
                    "name",
                    "schema",
                    "alias",
                    "alias_explicit_as",
                    "column_aliases",
                ],
            )?;
            let name = table_name(payload)?;
            let Some(defined) = tables
                .iter()
                .rev()
                .find(|table| table.name.eq_ignore_ascii_case(&name))
            else {
                return Err(unresolved_node(
                    "table",
                    format!("`{name}` is no relation the statement defines"),
                ));
            };
            let relation = match field(table, "alias") {
                Value::Null => last_part(&defined.name).to_owned(),
                alias => identifier(alias)?,
            };
            let parts: Vec<String> = defined.name.split('.').map(quoted).collect();
            let mut sql = parts.join(".");
            let aliases: Vec<String> = list(table, "column_aliases")
                .iter()
                .map(identifier)
                .collect::<Result<_, _>>()?;
            let columns = match aliases.as_slice() {
                [] => defined.columns.clone(),
                renamed if renamed.len() == defined.columns.len() => {
                    let names: Vec<String> = renamed.iter().map(|name| quoted(name)).collect();
                    sql.push_str(&format!(" AS {}({})", quoted(&relation), names.join(", ")));
                    renamed
                        .iter()
                        .zip(&defined.columns)
                        .map(|(name, (_, data_type))| (name.clone(), *data_type))
                        .collect()
                }
                _ => {
                    return Err(refused(
                        "table",
                        format!(
                            "no rule shows how Databricks names `{name}`'s columns by a list of another length"
                        ),
                    ));
                }
            };
            if relation != defined.name && aliases.is_empty() {
                sql.push_str(&format!(" AS {}", quoted(&relation)));
            }
            Ok(Source {
                name: relation,
                columns,
                sql,
            })
        }
        Some(("subquery", subquery)) => {
            let subquery = understood(
                subquery,
                "subquery",
                &["this", "alias", "alias_explicit_as"],
            )?;
            let relation = match field(subquery, "alias") {
                Value::Null => AUTO_SUBQUERY_NAME.to_owned(),
                alias => identifier(alias)?,
            };
            let (sql, columns) = query(field(subquery, "this"), log, tables, Output::Read)?;
            let sql = format!("({sql}) AS {}", quoted(&relation));
            Ok(Source {
                name: relation,
                columns,
                sql,
            })
        }
        Some((VALUES_KIND, values)) => {
            let values = understood(
                values,
                VALUES_KIND,
                &[
                    "expressions",
                    "alias",
                    "alias_explicit_as",
                    "column_aliases",
                ],
            )?;
            let name = match field(values, "alias") {
                Value::Null => VALUES_KIND.to_owned(),
                alias => identifier(alias)?,
            };
            let names: Vec<String> = list(values, "column_aliases")
                .iter()
                .map(identifier)
                .collect::<Result<_, _>>()?;
            let _rule = log.rule(FIXTURE_RULE);
            let (columns, sql, _) =
                value_rows(list(values, "expressions"), (&names, false), &name, log)?;
            Ok(Source { name, columns, sql })
        }
        Some(("pivot", pivot)) => {
            let inner = source(pivot.get("this").unwrap_or(&Value::Null), tables, log)?;
            let (select, name, grouped) = pivoted(pivot, &inner, log)?;
            let (sql, columns) = query(&select, log, tables, Output::Kept)?;
            let two_phase = columns[grouped..].iter().all(|(_, data_type)| {
                data_type.is_numeric() || *data_type == DatabricksType::Boolean
            });
            if !two_phase {
                return Err(refused(
                    "pivot",
                    "no rule converts a PIVOT of an aggregate that is no number or BOOLEAN"
                        .to_owned(),
                ));
            }
            Ok(Source {
                sql: format!("({sql}) AS {}", quoted(&name)),
                name,
                columns,
            })
        }
        Some(("unpivot", unpivot)) => {
            let inner = source(unpivot.get("this").unwrap_or(&Value::Null), tables, log)?;
            unpivoted(unpivot, inner, log)
        }
        Some(("alias", alias)) => {
            let alias = understood(
                alias,
                "alias",
                &["this", "alias", "alias_explicit_as", "column_aliases"],
            )?;
            let name = identifier(field(alias, "alias"))?;
            table_function(
                field(alias, "this"),
                name,
                list(alias, "column_aliases"),
                log,
            )
        }
        Some((FUNCTION_KIND, call))
            if call
                .get("name")
                .and_then(Value::as_str)
                .is_some_and(|name| name.eq_ignore_ascii_case(IDENTIFIER_NAME)) =>
        {
            let text = match call
                .get("args")
                .and_then(Value::as_array)
                .map(Vec::as_slice)
            {
                Some([text]) => constant_text(text),
                _ => None,
            };
            match text.as_deref().and_then(identifier_parts).as_deref() {
                Some([name]) => source(
                    &serde_json::json!({ "table": { "name": { "name": name, "quoted": true } } }),
                    tables,
                    log,
                ),
                _ => Err(refused(
                    "identifier",
                    "no rule converts IDENTIFIER in FROM of anything but a table's name as a constant string"
                        .to_owned(),
                )),
            }
        }
        Some((FUNCTION_KIND, call)) => {
            let name = call
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_ascii_lowercase();
            table_function(node, name, &[], log)
        }
        Some((kind, _)) => Err(refused(kind, format!("no rule reads FROM a {kind}"))),
        None => Err(refused(
            "from",
            "no rule reads FROM a relation of no kind".to_owned(),
        )),
    }
}

/// A generator read as a table in `FROM`, named `name`, its columns renamed by `aliases` when given.
fn table_function(
    node: &Value,
    name: String,
    aliases: &[Value],
    log: &ProvenanceLog,
) -> Result<Source, Refusal> {
    let empty = Scope::default();
    let site = Site {
        log,
        scope: &empty,
        aggregates: false,
        outputs: false,
        windows: false,
        order_free: false,
    };
    let generated = generated(node, aliases, site)?;
    if generated.outer {
        return Err(refused(
            "from",
            "no rule converts an _OUTER generator read as a table".to_owned(),
        ));
    }
    Ok(Source {
        sql: format!("({}) AS {}", generated.sql, quoted(&name)),
        name,
        columns: generated.columns,
    })
}

/// A projection item's result columns: an aliased expression, a column, or `*`.
fn projected(item: &Value, site: Site<'_>) -> Result<Vec<(String, Emitted)>, Refusal> {
    let named = match node_kind(item) {
        Some(("alias", payload)) => {
            let alias = understood(payload, "alias", &["this", "alias"])?;
            let name = identifier(field(alias, "alias"))?;
            vec![(name, operand(field(alias, "this"), site)?)]
        }
        Some(("star", payload)) => {
            let star = understood(payload, "star", &["except", "table"])?;
            let except: Vec<String> = list(star, "except")
                .iter()
                .map(identifier)
                .collect::<Result<_, _>>()?;
            match field(star, "table") {
                Value::Null => starred(&site.scope.visible, &except)?,
                table => starred(&relation_columns(site.scope, &identifier(table)?)?, &except)?,
            }
        }
        Some(("column", payload)) => {
            let column = understood(payload, "column", &["name", "table"])?;
            let written = identifier(field(column, "name"))?;
            let qualifier = match field(column, "table") {
                Value::Null => None,
                table => Some(identifier(table)?),
            };
            let emitted = operand(item, site)?;
            let spelled = match site.scope.read(qualifier.as_deref(), &written) {
                Ok((defined, _)) => defined == written,
                Err(_) => false,
            };
            match spelled {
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
        _ => match spelled_item(item, site.scope)? {
            Some(name) => vec![(name, expression(item, site)?)],
            None => {
                return Err(refused(
                    "select",
                    "no rule names an unaliased result column that is no column".to_owned(),
                ));
            }
        },
    };
    Ok(named)
}

/// Refuses a block projecting nothing, and a column of `outputs` no rule writes as Databricks returns it, unless a query around reads it, which keeps it a DuckDB value, without DISTINCT comparing it.
fn written_outputs(
    outputs: &[(String, Emitted)],
    output: Output,
    distinct: bool,
) -> Result<(), Refusal> {
    if outputs.is_empty() {
        return Err(refused("select", "the query projects nothing".to_owned()));
    }
    let Some((name, emitted)) = outputs
        .iter()
        .find(|(_, emitted)| unwritten(emitted.data_type))
    else {
        return Ok(());
    };
    let kind = emitted.data_type.name();
    match (output, distinct) {
        (Output::Read, false) => Ok(()),
        (Output::Read, true) => Err(refused(
            "select",
            format!("no rule compares the {kind} column `{name}` for DISTINCT as Databricks does"),
        )),
        (Output::Written | Output::Kept, _) => Err(refused(
            "select",
            format!("no rule writes the {kind} result column `{name}` as Databricks returns it"),
        )),
    }
}

/// Refuses an ARRAY<STRUCT> column of `outputs` holding an estimate, such as APPROX_TOP_K's, when it is written: its text would compare the exact values with Databricks's estimates exactly, where only a query reading its elements compares them within their bound.
fn estimates_written(
    outputs: &[(String, Emitted)],
    output: Output,
    log: &ProvenanceLog,
) -> Result<(), Refusal> {
    if output == Output::Read
        || !outputs
            .iter()
            .any(|(_, emitted)| matches!(emitted.data_type, DatabricksType::StructArray(_)))
    {
        return Ok(());
    }
    let estimated = log
        .snapshot()
        .column_divergences
        .remove(ESTIMATE)
        .unwrap_or_default();
    match outputs.iter().enumerate().find(|(column, (_, emitted))| {
        matches!(emitted.data_type, DatabricksType::StructArray(_)) && estimated.contains(column)
    }) {
        Some((_, (name, emitted))) => Err(refused(
            "select",
            format!(
                "no rule writes the {} result column `{name}` holding an estimate as Databricks returns it",
                emitted.data_type.name()
            ),
        )),
        None => Ok(()),
    }
}

/// Whether no rule writes a column of `data_type` as Databricks returns it.
fn unwritten(data_type: DatabricksType) -> bool {
    match data_type {
        DatabricksType::Array(element) => {
            element != Element::Float && !RENDERED_ELEMENTS.contains(&element)
        }
        DatabricksType::Map(Element::Null, Element::Null) => false,
        DatabricksType::Map(key, value) => {
            !RENDERED_ELEMENTS.contains(&key) || !RENDERED_ELEMENTS.contains(&value)
        }
        DatabricksType::Struct(fields) => !rendered_fields(fields),
        DatabricksType::StructArray(fields) => !rendered_fields(fields),
        _ => false,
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
        for key in keys(field(ordered, "this"), orders.len() == 1, site)? {
            items.push(item(key, ordered)?);
        }
    }
    Ok(items.join(", "))
}

/// The keys one ordering item names: in a block's ORDER BY, a lone unquoted `ALL` names every output and an INTEGER literal one output by its position.
fn keys(this: &Value, alone: bool, site: Site<'_>) -> Result<Vec<Emitted>, Refusal> {
    let outputs = &site.scope.outputs;
    if site.outputs && alone && bare_all(this)? {
        let named = |name: &String| name.eq_ignore_ascii_case(ALL_KEYWORD);
        if site.scope.visible.iter().any(|(name, _)| named(name))
            || outputs.iter().any(|(name, _)| named(name))
        {
            return Err(refused(
                "order_by",
                "`ALL` also names a column, which no recording shows Databricks choosing between"
                    .to_owned(),
            ));
        }
        return (1..=outputs.len())
            .map(|position| positioned(site.scope, position))
            .collect();
    }
    if let Some((COLLATION_KIND, collation)) = node_kind(this) {
        return Ok(vec![collated(collation, site)?]);
    }
    let key = expression(this, site)?;
    match (&key.literal, key.data_type) {
        (Some(Literal::Number(text)), DatabricksType::Int) if site.outputs => {
            match digits_value(text)
                .filter(|position| (1..=outputs.len() as u64).contains(position))
            {
                Some(position) => Ok(vec![positioned(site.scope, position as usize)?]),
                None => Err(outside(
                    "order_by",
                    format!(
                        "position {text} is outside the {} columns the query returns, which Databricks rejects",
                        outputs.len()
                    ),
                )),
            }
        }
        _ => Ok(vec![not_positional(key, "order_by")?]),
    }
}

/// A STRING key under a collation: as itself under UTF8_BINARY, by its lower case, one code point at a time, under UTF8_LCASE, raising for a character outside those whose lowering was seen to agree.
fn collated(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let (name, key) = collation(payload, site)?;
    match name.as_str() {
        BINARY_COLLATION => Ok(key),
        LOWER_CASE_COLLATION => Ok(lower_cased(key)),
        _ => Err(refused(
            COLLATION_KIND,
            format!("no rule orders by the collation {name}"),
        )),
    }
}

/// Whether `this` is the unquoted, unqualified word `ALL`.
fn bare_all(this: &Value) -> Result<bool, Refusal> {
    let Some(("column", payload)) = node_kind(this) else {
        return Ok(false);
    };
    let column = understood(payload, "column", &["name", "table"])?;
    let name = field(column, "name");
    Ok(field(column, "table").is_null()
        && name.pointer("/identifier/quoted").and_then(Value::as_bool) != Some(true)
        && identifier(name)?.eq_ignore_ascii_case(ALL_KEYWORD))
}

/// The output at `position`, counted from 1, as DuckDB's positional key, refused when the query returns it as text.
fn positioned(scope: &Scope, position: usize) -> Result<Emitted, Refusal> {
    let (name, output) = &scope.outputs[position - 1];
    if output.data_type.is_interval() {
        return Err(refused(
            "order_by",
            format!("`{name}` is an interval output, which the query returns as Databricks's text"),
        ));
    }
    Ok(Emitted {
        sql: position.to_string(),
        literal: None,
        srid: None,
        ..output.clone()
    })
}

/// One ordering item of `key`, with its null ordering written out as Databricks applies it.
fn item(key: Emitted, ordered: &Payload) -> Result<String, Refusal> {
    let unordered = match key.data_type {
        DatabricksType::Struct(_) | DatabricksType::Variant => {
            Some("no rule orders by a struct or VARIANT as Databricks does")
        }
        DatabricksType::LowerCaseString => Some(LOWER_CASE_READ),
        _ => None,
    };
    if let Some(reason) = unordered {
        return Err(refused("order_by", reason.to_owned()));
    }
    if let DatabricksType::Array(_) | DatabricksType::StructArray(_) = key.data_type {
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
    if key.data_type.is_shape() {
        return Err(refused("order_by", SHAPE_EQUALITY.to_owned()));
    }
    if key.data_type == DatabricksType::CalendarInterval {
        return Err(refused(
            "order_by",
            "Databricks does not order an INTERVAL of months, days and microseconds".to_owned(),
        ));
    }
    let desc = flag(ordered, "desc");
    let nulls_first = field(ordered, "nulls_first").as_bool().unwrap_or(!desc);
    Ok(format!(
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
    ))
}

/// Whether a `LIMIT` clause is `LIMIT ALL`, which keeps every row.
fn limits_all(clause: &Value) -> bool {
    clause
        .get("this")
        .and_then(|count| count.get("var"))
        .and_then(|var| var.get("this"))
        .and_then(Value::as_str)
        .is_some_and(|word| word.eq_ignore_ascii_case(ALL_KEYWORD))
}

/// A `LIMIT` or `OFFSET` clause's row count.
fn row_count(clause: &Value, kind: &str) -> Result<String, Refusal> {
    let clause = understood(clause, kind, &["this"])?;
    limit_count(field(clause, "this"), kind)
}

/// A `LIMIT` or `OFFSET` row count, which must be a non-negative integer literal.
fn limit_count(count: &Value, kind: &str) -> Result<String, Refusal> {
    let count = match node_kind(count) {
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

/// The columns `*` returns: every visible column but those `except` names, each of which must name one.
fn starred(
    visible: &[(String, Emitted)],
    except: &[String],
) -> Result<Vec<(String, Emitted)>, Refusal> {
    for (index, name) in except.iter().enumerate() {
        let named = visible
            .iter()
            .filter(|(column, _)| column.eq_ignore_ascii_case(name))
            .count();
        let repeated = listed(&except[..index], name);
        if named != 1 || repeated {
            return Err(refused(
                "star",
                format!("`{name}` in * EXCEPT names no one column * returns"),
            ));
        }
    }
    Ok(visible
        .iter()
        .filter(|(column, _)| !listed(except, column))
        .cloned()
        .collect())
}

/// The columns `relation.*` returns: every column of the one relation `relation` names, read qualified.
fn relation_columns(scope: &Scope, relation: &str) -> Result<Vec<(String, Emitted)>, Refusal> {
    let Some(read) = scope.relations.iter().find(|read| {
        read.name
            .as_deref()
            .is_some_and(|name| name.eq_ignore_ascii_case(relation))
    }) else {
        return Err(refused(
            "star",
            format!("`{relation}.*` names no relation the query reads"),
        ));
    };
    read.columns
        .iter()
        .map(|(column, _)| {
            scope
                .read(Some(relation), column)
                .map_err(|reason| refused("star", reason))
        })
        .collect()
}

/// Whether `names` holds `name`, compared without case.
fn listed(names: &[String], name: &str) -> bool {
    names.iter().any(|listed| listed.eq_ignore_ascii_case(name))
}

/// The cast key of the shape type `shape`, GEOMETRY or GEOGRAPHY, whose result column raises.
fn shape_key(shape: DatabricksType) -> String {
    let name = match shape {
        DatabricksType::Geography(_) => "GEOGRAPHY",
        _ => "GEOMETRY",
    };
    Construct::new(ConstructFamily::Cast, name).key()
}
