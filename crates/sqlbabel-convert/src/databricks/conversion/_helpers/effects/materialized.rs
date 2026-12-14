//! Materialized views an effect case creates, schedules and refreshes: each a DuckDB table of the rows its query returned when created or last refreshed, which Databricks keeps until a refresh.

use std::collections::BTreeSet;

use serde_json::{Value, json};
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::databricks::conversion::_helpers::effects::catalog::{
    Catalog, Column, Relation, object_name, relation_sql, unqualified,
};
use crate::databricks::conversion::_helpers::effects::maintenance::valued;
use crate::databricks::conversion::_helpers::effects::masks::masked_column;
use crate::databricks::conversion::_helpers::effects::objects::view_query;
use crate::databricks::conversion::_helpers::support::tree::{
    field, identifier, node_kind, quoted, refused, refused_syntax, understood,
};
use crate::databricks::conversion::constants::{
    ALTER_COLUMN_OPTION, ALTER_MATERIALIZED_VIEW, ALTER_STREAMING_TABLE, CREATE_STREAMING_TABLE,
    DDL_RULE, INERT_STATEMENT, INSERT_KIND, MATERIALIZED_STATEMENTS, MATERIALIZED_VIEW_UTILITIES,
    REFRESH_MATERIALIZED_VIEW, REFRESH_POLICIES, REPLACE_MATERIALIZED_VIEW, SCHEDULE_UNITS,
    UTILITY_STATEMENT_KIND,
};
use crate::databricks::statement_keys::constants::MATERIALIZED_VIEW_KEY;

/// `CREATE [OR REPLACE] MATERIALIZED VIEW`, `ALTER MATERIALIZED VIEW`, `REFRESH MATERIALIZED VIEW`, `CREATE STREAMING TABLE` or `ALTER STREAMING TABLE`, written as the utility statement `kind`.
pub(crate) fn materialized_view(
    kind: &str,
    operands: &[Value],
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let _rule = log.rule(DDL_RULE);
    catalog.outside_transaction("utility_statement")?;
    let streaming = matches!(kind, CREATE_STREAMING_TABLE | ALTER_STREAMING_TABLE);
    match kind {
        ALTER_MATERIALIZED_VIEW | ALTER_STREAMING_TABLE
            if operands.get(1).and_then(words) == Some(ALTER_COLUMN_OPTION) =>
        {
            column_action((kind, streaming), operands, (catalog, log))
        }
        ALTER_MATERIALIZED_VIEW | ALTER_STREAMING_TABLE => {
            schedule((kind, streaming), operands, (catalog, log))
        }
        REFRESH_MATERIALIZED_VIEW => refresh(operands, (catalog, log)),
        _ => create(
            (kind, kind == REPLACE_MATERIALIZED_VIEW, streaming),
            operands,
            (catalog, log),
        ),
    }
}

/// The words a utility operand written as a property starts with.
fn words(operand: &Value) -> Option<&str> {
    operand
        .pointer("/property/this/var/this")
        .and_then(Value::as_str)
}

/// A refusal of a materialized-view statement no rule reads.
fn unread(statement: &str) -> Refusal {
    refused(
        "utility_statement",
        format!("no rule reads this {statement}"),
    )
}

/// The materialized view `name`, refused unless the case created it as a streaming table when `streaming`, and as a materialized view otherwise, as Databricks rejects the other.
fn materialized<'a>(
    name: &str,
    streaming: bool,
    catalog: &'a Catalog,
) -> Result<&'a Relation, Refusal> {
    let relation = catalog.relation(name)?;
    if !relation.materialized || relation.streaming != streaming {
        return Err(refused(
            "utility_statement",
            format!(
                "`{name}` is no {}, which Databricks rejects otherwise",
                if streaming {
                    "streaming table"
                } else {
                    "materialized view"
                }
            ),
        ));
    }
    Ok(relation)
}

/// `CREATE [OR REPLACE] MATERIALIZED VIEW [IF NOT EXISTS] name [REFRESH POLICY policy] AS query`: a DuckDB table of the query's rows, as Databricks computes them when it creates the view; the policy decides only how a later refresh runs. `CREATE STREAMING TABLE [IF NOT EXISTS] name AS query` likewise, its first build reading every row each `STREAM(table)` holds.
fn create(
    (statement, replace, streaming): (&str, bool, bool),
    operands: &[Value],
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let mut name: Option<String> = None;
    let mut if_not_exists = false;
    let mut query: Option<&Value> = None;
    let mut flow = None;
    for (index, operand) in operands.iter().enumerate() {
        match (node_kind(operand), words(operand)) {
            (Some(("table", _)), _) if name.is_none() => name = Some(object_name(operand)?),
            (_, Some("IF NOT EXISTS"))
                if name.is_none() && !replace && valued(operand).is_none() =>
            {
                if_not_exists = true;
            }
            (_, Some(policy))
                if !streaming
                    && REFRESH_POLICIES.contains(&policy)
                    && name.is_some()
                    && query.is_none()
                    && valued(operand).is_none() => {}
            (_, Some("AS")) if name.is_some() && query.is_none() => query = valued(operand),
            (_, Some("FLOW AUTO CDC FROM STREAM" | "FLOW AUTO CDC FROM SNAPSHOT"))
                if streaming && name.is_some() && query.is_none() =>
            {
                flow = Some(&operands[index..]);
                break;
            }
            _ => return Err(unread(statement)),
        }
    }
    let (query, keys) = match (query, streaming, flow) {
        (_, true, Some(flow)) => {
            let (query, key, sequence) = auto_cdc(flow, catalog)?;
            (query, Some((key, sequence)))
        }
        (Some(query), true, _) => (snapshot(query).ok_or_else(|| unread(statement))?, None),
        (Some(query), false, _) => (query.clone(), None),
        _ => return Err(unread(statement)),
    };
    let Some(name) = name else {
        return Err(unread(statement));
    };
    let query = &query;
    unqualified(&name, "utility_statement")?;
    catalog.unvolumed(&name, "utility_statement")?;
    match catalog.relation(&name) {
        Ok(existing) if existing.materialized && existing.streaming == streaming && replace => {}
        Ok(existing)
            if existing.materialized && existing.streaming == streaming && if_not_exists =>
        {
            return Ok(INERT_STATEMENT.to_owned());
        }
        Ok(_) => {
            return Err(refused(
                "utility_statement",
                format!("`{name}` exists, and Databricks raises an error DuckDB words otherwise"),
            ));
        }
        Err(_) => {}
    }
    let (sql, columns) = view_query(query, (&name, "utility_statement"), (catalog, log))?;
    let sql = match keys {
        Some((key, sequence)) => latest_rows(&sql, &columns, &key, sequence.as_deref())?,
        None => sql,
    };
    let sources = read_relations(query);
    catalog
        .relations
        .retain(|relation| !relation.name.eq_ignore_ascii_case(&name));
    catalog.relations.push(Relation {
        name: name.clone(),
        columns,
        materialized: true,
        streaming,
        materialized_query: sql.clone(),
        ..Relation::default()
    });
    catalog
        .materialized_sources
        .retain(|(view, _)| !view.eq_ignore_ascii_case(&name));
    catalog
        .stale_views
        .retain(|view| !view.eq_ignore_ascii_case(&name));
    catalog
        .materialized_sources
        .extend(sources.into_iter().map(|source| (name.clone(), source)));
    Ok(format!(
        "CREATE {}TABLE {} AS {sql}",
        if replace { "OR REPLACE " } else { "" },
        relation_sql(&name)
    ))
}

/// `REFRESH MATERIALIZED VIEW name [FULL]`: the view's query run again, replacing the rows it holds, as Databricks refreshes it before returning; `ASYNC`, which returns first, is refused.
fn refresh(
    operands: &[Value],
    (catalog, _): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let statement = "REFRESH MATERIALIZED VIEW";
    let table = match operands {
        [table] => table,
        [table, full] if words(full) == Some("FULL") && valued(full).is_none() => table,
        _ => return Err(unread(statement)),
    };
    let Some(("table", _)) = node_kind(table) else {
        return Err(unread(statement));
    };
    let name = object_name(table)?;
    let relation = materialized(&name, false, catalog)?;
    let sql = format!(
        "CREATE OR REPLACE TABLE {} AS {}",
        relation_sql(&relation.name),
        relation.materialized_query
    );
    catalog
        .stale_views
        .retain(|view| !view.eq_ignore_ascii_case(&name));
    Ok(sql)
}

/// The materialized views the statement `payload` of kind `kind` leaves stale, after the case created one; refused unless it leaves every view as created: a CREATE TABLE, an INSERT, UPDATE or DELETE, or a materialized-view statement, none replacing a table, and none reading a view a write left stale before a refresh. A write to a table a view read leaves that view stale.
pub(crate) fn after_materialized(
    kind: &str,
    payload: &Value,
    catalog: &Catalog,
) -> Result<Vec<String>, Refusal> {
    let refuse = |reason: &str| refused_syntax(MATERIALIZED_VIEW_KEY, reason.to_owned());
    let utility = payload.get("kind").and_then(Value::as_str);
    let kept = MATERIALIZED_STATEMENTS.contains(&kind)
        && payload.get("or_replace") != Some(&Value::Bool(true))
        && (kind != UTILITY_STATEMENT_KIND
            || utility.is_some_and(|utility| MATERIALIZED_VIEW_UTILITIES.contains(&utility)));
    if !kept {
        return Err(refuse(
            "no rule converts a statement after a materialized view or streaming table that may drop, replace, describe or refresh it otherwise, as a streaming table is held only as its first build",
        ));
    }
    let written = match (kind, payload.get("table")) {
        (INSERT_KIND | "update" | "delete", Some(table)) => Some(object_name(table)?),
        _ => None,
    };
    if utility != Some(REFRESH_MATERIALIZED_VIEW) {
        let mut read: Vec<String> = written.iter().cloned().collect();
        read.extend(read_relations(payload));
        if read.iter().any(|name| stale(catalog, name)) {
            return Err(refuse(
                "no rule converts a read of a materialized view or streaming table after a write to a table it read, before a refresh",
            ));
        }
    }
    let Some(written) = written else {
        return Ok(Vec::new());
    };
    Ok(catalog
        .materialized_sources
        .iter()
        .filter(|(view, source)| source.eq_ignore_ascii_case(&written) && !stale(catalog, view))
        .map(|(view, _)| view.clone())
        .collect())
}

/// Whether a write left the materialized view `name` stale since its last refresh, compared without case.
fn stale(catalog: &Catalog, name: &str) -> bool {
    catalog
        .stale_views
        .iter()
        .any(|view| view.eq_ignore_ascii_case(name))
}

/// A first AUTO CDC build reads either a snapshot query or all columns of a stream, with one key and, for a stream, one sequence column. Other clauses can change which values survive.
fn auto_cdc(flow: &[Value], catalog: &Catalog) -> Result<(Value, String, Option<String>), Refusal> {
    let unsupported = || unread(CREATE_STREAMING_TABLE);
    let [source, keys, rest @ ..] = flow else {
        return Err(unsupported());
    };
    let single = |operand: &Value| {
        let [value] = valued(operand)?
            .pointer("/tuple/expressions")?
            .as_array()?
            .as_slice()
        else {
            return None;
        };
        Some(value.clone())
    };
    let input = single(source).ok_or_else(unsupported)?;
    let key = single(keys).ok_or_else(unsupported)?;
    let (Some("KEYS"), Some(("identifier", key))) = (words(keys), node_kind(&key)) else {
        return Err(unsupported());
    };
    let key = identifier(key)?;
    match (words(source), node_kind(&input), rest) {
        (Some("FLOW AUTO CDC FROM SNAPSHOT"), Some(("select", _)), []) => Ok((input, key, None)),
        (Some("FLOW AUTO CDC FROM STREAM"), Some(("table", _)), [sequence])
            if words(sequence) == Some("SEQUENCE BY") =>
        {
            let name = object_name(&input)?;
            let table = catalog.table(&name, "utility_statement")?;
            if table.temporary || !table.masks.is_empty() {
                return Err(unsupported());
            }
            let Some(("column", column)) = valued(sequence).and_then(node_kind) else {
                return Err(unsupported());
            };
            let column = understood(column, "column", &["name"])?;
            let sequence = identifier(field(column, "name"))?;
            let query = json!({"select": {"expressions": [{"star": {}}], "from": {"expressions": [input]}}});
            Ok((query, key, Some(sequence)))
        }
        _ => Err(unsupported()),
    }
}

/// Databricks keeps the last event of each key. Refuse ambiguous input at execution rather than let DuckDB pick between ties or duplicate snapshot keys.
fn latest_rows(
    sql: &str,
    columns: &[Column],
    key: &str,
    sequence: Option<&str>,
) -> Result<String, Refusal> {
    let mut names: BTreeSet<String> = BTreeSet::new();
    if columns
        .iter()
        .any(|column| !names.insert(column.name.to_ascii_lowercase()))
    {
        return Err(refused(
            "utility_statement",
            "AUTO CDC needs unique projected column names".to_owned(),
        ));
    }
    let integer = |name: &str| {
        columns
            .iter()
            .find(|column| {
                column.name.eq_ignore_ascii_case(name)
                    && column.data_type.integer_digits().is_some()
            })
            .map(|column| quoted(&column.name))
            .ok_or_else(|| unread(CREATE_STREAMING_TABLE))
    };
    let key = integer(key)?;
    let (partition, missing, keep) = match sequence {
        Some(sequence) => {
            let sequence = integer(sequence)?;
            (
                format!("{key}, {sequence}"),
                format!("{key} IS NULL OR {sequence} IS NULL"),
                format!("row_number() OVER (PARTITION BY {key} ORDER BY {sequence} DESC) = 1"),
            )
        }
        None => (key.clone(), format!("{key} IS NULL"), "TRUE".to_owned()),
    };
    Ok(format!(
        "SELECT * FROM ({sql}) QUALIFY CASE WHEN {missing} OR count(*) OVER (PARTITION BY {partition}) > 1 THEN error('AUTO CDC needs unique non-null event keys') ELSE {keep} END"
    ))
}

/// The query `query` of a streaming table with each `STREAM(table)` read as the table, as the table's first build reads every row it holds; `None` when it reads no stream, which no rule converts.
fn snapshot(query: &Value) -> Option<Value> {
    let (read, streams) = streamed(query);
    (streams > 0).then_some(read)
}

/// `value` with each `STREAM(table)` node replaced by its table, and how many it replaced.
fn streamed(value: &Value) -> (Value, usize) {
    if let Some(table) = value
        .pointer("/stream/this/paren/this")
        .filter(|table| matches!(node_kind(table), Some(("table", _))))
    {
        return (table.clone(), 1);
    }
    match value {
        Value::Object(fields) => {
            let read: Vec<(String, (Value, usize))> = fields
                .iter()
                .map(|(key, field)| (key.clone(), streamed(field)))
                .collect();
            let streams = read.iter().map(|(_, (_, streams))| streams).sum();
            let fields: serde_json::Map<String, Value> = read
                .into_iter()
                .map(|(key, (field, _))| (key, field))
                .collect();
            (Value::Object(fields), streams)
        }
        Value::Array(items) => {
            let (items, streams): (Vec<Value>, Vec<usize>) = items.iter().map(streamed).unzip();
            (Value::Array(items), streams.iter().sum())
        }
        other => (other.clone(), 0),
    }
}

/// The names of the tables and views `query` reads.
pub(crate) fn read_relations(query: &Value) -> Vec<String> {
    match query {
        Value::Object(fields) => {
            let mut read: Vec<String> = match node_kind(query) {
                Some(("table", _)) => object_name(query).into_iter().collect(),
                _ => Vec::new(),
            };
            read.extend(fields.values().flat_map(read_relations));
            read
        }
        Value::Array(items) => items.iter().flat_map(read_relations).collect(),
        _ => Vec::new(),
    }
}

/// `ALTER {MATERIALIZED VIEW | STREAMING TABLE} name ALTER COLUMN c COMMENT 'text'` or `SET MASK f`, written as the utility statement `statement`, of one the case created, which DuckDB holds as a table: the comment as DuckDB's COMMENT ON COLUMN, and the mask kept in the catalog, so each later read applies it, as for a table. A mask on one another materialized view reads, whose refresh would read it masked, and any other column action are refused.
fn column_action(
    (statement, streaming): (&str, bool),
    operands: &[Value],
    (catalog, _): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let [table, alter, action] = operands else {
        return Err(unread(statement));
    };
    let (Some(("table", _)), Some(column)) = (node_kind(table), valued(alter)) else {
        return Err(unread(statement));
    };
    let name = object_name(table)?;
    let relation = materialized(&name, streaming, catalog)?;
    let column = relation.column(&object_name(column)?)?.name.clone();
    match (words(action), valued(action)) {
        (Some("COMMENT"), Some(text)) => {
            let Some(text) = text
                .pointer("/literal/value")
                .and_then(Value::as_str)
                .filter(|_| text.pointer("/literal/literal_type") == Some(&Value::from("string")))
            else {
                return Err(unread(statement));
            };
            let sql = format!(
                "COMMENT ON COLUMN {}.{} IS '{}'",
                relation_sql(&relation.name),
                quoted(&column),
                text.replace('\'', "''")
            );
            if let Some(commented) = catalog
                .relation_mut(&name)?
                .columns
                .iter_mut()
                .find(|commented| commented.name == column)
            {
                commented.comment = Some(text.to_owned());
            }
            Ok(sql)
        }
        (Some("SET MASK"), Some(function)) => {
            if catalog
                .materialized_sources
                .iter()
                .any(|(_, source)| source.eq_ignore_ascii_case(&name))
            {
                return Err(refused(
                    "utility_statement",
                    format!(
                        "another materialized view reads `{name}`, and no recording shows whether its refresh reads the mask"
                    ),
                ));
            }
            catalog.unviewed("utility_statement", None)?;
            let function = object_name(function)?;
            masked_column("utility_statement", (&name, &column, &function), catalog)
        }
        _ => Err(unread(statement)),
    }
}

/// `ALTER {MATERIALIZED VIEW | STREAMING TABLE} name {ADD | ALTER} SCHEDULE EVERY n unit` or `DROP SCHEDULE`, written as the utility statement `statement`, of one the case created: a schedule refreshes it only once its interval passes, which no case waits for, so nothing. ADD of one with a schedule, ALTER or DROP of one without, and an interval Databricks rejects are refused.
fn schedule(
    (statement, streaming): (&str, bool),
    operands: &[Value],
    (catalog, _): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let Some((table, rest)) = operands.split_first() else {
        return Err(unread(statement));
    };
    let Some(("table", _)) = node_kind(table) else {
        return Err(unread(statement));
    };
    let name = object_name(table)?;
    materialized(&name, streaming, catalog)?;
    let relation = catalog.relation_mut(&name)?;
    let scheduled = match rest {
        [action] if words(action) == Some("DROP SCHEDULE") && valued(action).is_none() => {
            if !relation.scheduled {
                return Err(refused(
                    "utility_statement",
                    format!("`{name}` has no schedule to drop, which Databricks rejects otherwise"),
                ));
            }
            false
        }
        [every, unit]
            if matches!(
                words(every),
                Some("ADD SCHEDULE EVERY" | "ALTER SCHEDULE EVERY")
            ) && valued(unit).is_none() =>
        {
            let count = match valued(every)
                .and_then(|value| value.pointer("/literal/value"))
                .and_then(Value::as_str)
                .map(str::parse::<u64>)
            {
                Some(Ok(count)) => Some(count),
                _ => None,
            };
            let most = words(unit).and_then(|unit| {
                SCHEDULE_UNITS
                    .iter()
                    .find(|(known, _)| *known == unit)
                    .map(|(_, most)| *most)
            });
            match (count, most) {
                (Some(count), Some(most)) if (1..=most).contains(&count) => {}
                _ => {
                    return Err(refused(
                        "utility_statement",
                        "no rule converts a schedule interval Databricks may reject".to_owned(),
                    ));
                }
            }
            let adding = words(every) == Some("ADD SCHEDULE EVERY");
            if adding == relation.scheduled {
                return Err(refused(
                    "utility_statement",
                    format!(
                        "`{name}` {} a schedule, which Databricks rejects otherwise",
                        if adding { "has" } else { "has no" }
                    ),
                ));
            }
            true
        }
        _ => return Err(unread(statement)),
    };
    relation.scheduled = scheduled;
    Ok(INERT_STATEMENT.to_owned())
}
