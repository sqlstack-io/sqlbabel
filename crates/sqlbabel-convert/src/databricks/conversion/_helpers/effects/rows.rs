//! The rows an effect case inserts, updates, merges, deletes and truncates, as DuckDB writes them.

use serde_json::Value;
use sqlbabel_blocks::blocks::main::merge_first_match::merge_first_match;
use sqlbabel_blocks::blocks::main::merge_match_guard::merge_match_guard;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::databricks::conversion::_helpers::effects::catalog::{
    Catalog, Relation, object_name, relation_sql, row_site, storable, stored,
};
use crate::databricks::conversion::_helpers::effects::statement_forms::insert_key;
use crate::databricks::conversion::_helpers::expressions::dispatch::{
    expression, reads_lower_case,
};
use crate::databricks::conversion::_helpers::expressions::operators::boolean;
use crate::databricks::conversion::_helpers::queries::query::{defined_query, last_part};
use crate::databricks::conversion::_helpers::support::scope::{
    Columns, Relation as Read, Scope, column_read,
};
use crate::databricks::conversion::_helpers::support::tree::{
    Payload, field, flag, identifier, list, node_kind, quoted, refused, refused_syntax, understood,
};
use crate::databricks::conversion::constants::{
    COUNT_COLUMN, DEFAULT_KEYWORD, DEFAULT_KEYWORD_KIND, DELETE_KEYWORD, DML_RULE,
    FILE_OUTPUT_REASON, FUNCTION_KIND, INSERT_KEYWORD, INSERTED_ROWS_VARIABLE, KEYWORD_KIND,
    LITERAL_KIND, LOWER_CASE_READ, POSITIONAL_COLUMN, REPLACE_SOURCE, SELECT_GENERATORS, STAR_KIND,
    TEMPORARY_WRITE_KIND,
};
use crate::databricks::conversion::models::{DatabricksType, Emitted};
use crate::databricks::statement_keys::constants::PARTITION_SPEC_KEY;

/// Whether `node` is the keyword `DEFAULT` in a value's place.
fn is_default(node: &Value) -> bool {
    node.as_object().is_some_and(serde_json::Map::is_empty)
        || node_kind(node).is_some_and(|(kind, _)| kind == DEFAULT_KEYWORD_KIND)
        || keyword(node) == Some(DEFAULT_KEYWORD)
}

/// The bare keyword `node` is, such as `DEFAULT` or `DELETE`.
fn keyword(node: &Value) -> Option<&str> {
    match node_kind(node) {
        Some((KEYWORD_KIND, payload)) => payload.get("this").and_then(Value::as_str),
        _ => None,
    }
}

/// A value of `data_type` that is no literal, to check a query's column against a target.
fn typed(data_type: DatabricksType) -> Emitted {
    Emitted {
        sql: String::new(),
        data_type,
        literal: None,
        srid: None,
    }
}

/// The table an INSERT, UPDATE, DELETE, MERGE or TRUNCATE writes, which a transaction may write only through the catalog.
fn written_table(catalog: &Catalog, node: &Value, kind: &str) -> Result<Relation, Refusal> {
    let name = object_name(node)?;
    let relation = catalog.table(&name, kind)?.clone();
    if kind != TEMPORARY_WRITE_KIND {
        catalog.lasting(&name, kind)?;
    }
    catalog.writable(&relation, kind)?;
    Ok(relation)
}

/// `INSERT {INTO | OVERWRITE} [TABLE] t [(columns) | BY NAME] {VALUES ... | query}`; OVERWRITE replaces every row, as a DELETE then the INSERT.
pub(crate) fn insert(
    payload: &Value,
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    if payload
        .get("partition")
        .and_then(Value::as_array)
        .is_some_and(|spec| !spec.is_empty())
    {
        return partition_insert(payload, (catalog, log));
    }
    if payload
        .get("directory")
        .is_some_and(|directory| !directory.is_null())
    {
        return Err(refused_syntax(
            insert_key(payload),
            FILE_OUTPUT_REASON.to_owned(),
        ));
    }
    let insert = understood(
        payload,
        "insert",
        &[
            "table",
            "columns",
            "values",
            "query",
            "overwrite",
            "table_keyword",
            "by_name",
            "alias",
            "alias_explicit_as",
            "replace_on",
            "replace_using",
        ],
    )?;
    let _rule = log.rule(DML_RULE);
    let relation = written_table(catalog, field(insert, "table"), "insert")?;
    let replacing =
        !field(insert, "replace_on").is_null() || !list(insert, "replace_using").is_empty();
    if catalog.returning && (replacing || flag(insert, "overwrite")) {
        return Err(refused(
            "insert",
            "no rule returns the rows Databricks returns for INSERT OVERWRITE or REPLACE"
                .to_owned(),
        ));
    }
    if replacing || flag(insert, "overwrite") {
        catalog.lasting(&relation.name, "insert")?;
    }
    if replacing {
        return replace(insert, &relation, (catalog, log));
    }
    if !field(insert, "alias").is_null() {
        return Err(refused(
            "insert",
            "no rule converts a target alias outside REPLACE ON".to_owned(),
        ));
    }
    let named: Vec<String> = list(insert, "columns")
        .iter()
        .map(identifier)
        .collect::<Result<_, _>>()?;
    let mut targets: Vec<(String, DatabricksType)> = Vec::new();
    for column in &named {
        let found = relation.column(column)?;
        if targets.iter().any(|(existing, _)| *existing == found.name) {
            return Err(refused(
                "insert",
                format!("`{column}` is named twice, which Databricks rejects"),
            ));
        }
        targets.push((found.name.clone(), found.data_type));
    }
    if named.is_empty() {
        targets = relation.columns();
    }
    let table = relation_sql(&relation.name);
    let listed = match named.is_empty() {
        true => String::new(),
        false => {
            let names: Vec<String> = targets.iter().map(|(name, _)| quoted(name)).collect();
            format!(" ({})", names.join(", "))
        }
    };
    let by_name = flag(insert, "by_name");
    let variable_row = match by_name {
        true => None,
        false => variable_row(field(insert, "query"), catalog)?,
    };
    let counted: String;
    let rows = match (field(insert, "query"), list(insert, "values")) {
        (Value::Null, rows) if !by_name && !rows.is_empty() => {
            counted = rows.len().to_string();
            value_rows(rows, &targets, (catalog, log))?
        }
        (_, []) if let Some(row) = variable_row => {
            counted = "1".to_owned();
            value_rows(&[Value::Array(row)], &targets, (catalog, log))?
        }
        (query, []) if !query.is_null() => {
            let query = match by_name {
                true => query.clone(),
                false => positional(query),
            };
            let (sql, selected) = defined_query(&query, log, &catalog.readable())?;
            let matched: Vec<(String, DatabricksType)> = match by_name {
                true if named.is_empty() => by_name_targets(&selected, &relation)?,
                true => {
                    return Err(refused("insert", "BY NAME with a column list".to_owned()));
                }
                false => targets.clone(),
            };
            if selected.len() != matched.len() {
                return Err(refused(
                    "insert",
                    "the query selects another number of columns than the INSERT writes, which Databricks rejects"
                        .to_owned(),
                ));
            }
            for ((_, from), (_, to)) in selected.iter().zip(&matched) {
                stored(&typed(*from), *to)?;
            }
            counted = format!("(SELECT count(*) FROM ({sql}))");
            match by_name {
                true => format!("BY NAME {sql}"),
                false => sql,
            }
        }
        _ => {
            return Err(refused(
                "insert",
                "no rule converts an INSERT of no rows or of both rows and a query".to_owned(),
            ));
        }
    };
    let head = format!("INSERT INTO {table}{listed} {rows}");
    Ok(match (flag(insert, "overwrite"), catalog.returning) {
        (true, _) => format!("DELETE FROM {table}; {head}"),
        (false, true) => {
            let count = format!("CAST(getvariable('{INSERTED_ROWS_VARIABLE}') AS BIGINT)");
            format!(
                "SET VARIABLE {INSERTED_ROWS_VARIABLE} = {counted}; {head}; \
                 SELECT {count} AS \"num_affected_rows\", {count} AS \"num_inserted_rows\""
            )
        }
        (false, false) => head,
    })
}

/// `INSERT INTO t [BY NAME] REPLACE USING (c, ...) query` and `INSERT INTO t [AS x] [BY NAME] REPLACE ON condition {(query) [AS y] | query}`, which Databricks writes atomically: it deletes the table's rows that match a row of the query, then inserts the query's rows, counting the rows it inserts. DuckDB deletes, then inserts, in one transaction, so a failing insert keeps the deleted rows, and reports the count DuckDB reports for an insert; inside a transaction the case opened it is refused. The query is read three times; a query that reads the table, or a view that may, is refused, as its second reading would see the delete. USING matches with `=`, so a NULL matches nothing; ON matches by its condition.
fn replace(
    insert: &Payload,
    relation: &Relation,
    (catalog, log): (&Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let unread = |reason: &str| refused("insert", reason.to_owned());
    if catalog.in_transaction {
        return Err(unread(
            "no rule replaces rows inside a transaction the case opened, as the delete and the insert run in a transaction of their own",
        ));
    }
    if flag(insert, "overwrite") || !list(insert, "values").is_empty() {
        return Err(unread("no rule converts REPLACE with OVERWRITE or VALUES"));
    }
    if !list(insert, "columns").is_empty() {
        return Err(unread(
            "no receipt shows Databricks accepting REPLACE with a column list",
        ));
    }
    let using = list(insert, "replace_using");
    let on = field(insert, "replace_on");
    if !using.is_empty() && !on.is_null() {
        return Err(unread("REPLACE USING with REPLACE ON"));
    }
    let (source, query) = replace_query(field(insert, "query"), on.is_null())?;
    if reads_written(query, &relation.name, catalog) {
        return Err(unread(
            "no rule replaces rows with a query that reads the table or a view, which the delete changes before the insert reads it",
        ));
    }
    let (sql, columns) = defined_query(query, log, &catalog.readable())?;
    for (index, (name, _)) in columns.iter().enumerate() {
        if columns[..index]
            .iter()
            .any(|(earlier, _)| earlier.eq_ignore_ascii_case(name))
        {
            return Err(unread(
                "no rule matches rows of a query that names two columns alike",
            ));
        }
    }
    let by_name = flag(insert, "by_name");
    let written = match by_name {
        true => by_name_targets(&columns, relation)?,
        false => relation.columns(),
    };
    if columns.len() != written.len() {
        return Err(unread(
            "the query selects another number of columns than the INSERT writes, which Databricks rejects",
        ));
    }
    for ((_, from), (_, to)) in columns.iter().zip(&written) {
        stored(&typed(*from), *to)?;
    }
    let target = match field(insert, "alias") {
        Value::Null => relation
            .name
            .rsplit('.')
            .next()
            .unwrap_or(&relation.name)
            .to_owned(),
        alias => identifier(alias)?,
    };
    let source = source.unwrap_or_else(|| REPLACE_SOURCE.to_owned());
    if source.eq_ignore_ascii_case(&target) {
        return Err(unread("the table and the query go by one name"));
    }
    let scope = merge_scope(
        (&target, &relation.columns()),
        (&source, &columns, true),
        (true, true),
    );
    let condition = match on.is_null() {
        false => on.clone(),
        true => using_condition(using, &columns, &written, (&target, &source))?,
    };
    if reads_lower_case(&condition, &scope) {
        return Err(refused("insert", LOWER_CASE_READ.to_owned()));
    }
    let condition = expression(&condition, row_site(&scope, log))?;
    let table = relation_sql(&relation.name);
    let order = match by_name {
        true => " BY NAME",
        false => "",
    };
    let count = format!("CAST(getvariable('{INSERTED_ROWS_VARIABLE}') AS BIGINT)");
    Ok(format!(
        "BEGIN TRANSACTION; \
         DELETE FROM {table} AS {} WHERE EXISTS (SELECT 1 FROM ({sql}) AS {} WHERE {}); \
         SET VARIABLE {INSERTED_ROWS_VARIABLE} = (SELECT count(*) FROM ({sql})); \
         INSERT INTO {table}{order} {sql}; COMMIT; SELECT {count} AS \"{COUNT_COLUMN}\"",
        quoted(&target),
        quoted(&source),
        boolean(&condition, "insert")?,
    ))
}

/// Whether `query` reads the table `name` or any view, which may read it, by name.
fn reads_written(query: &Value, name: &str, catalog: &Catalog) -> bool {
    match query {
        Value::Object(fields) => {
            let read = match node_kind(query) {
                Some(("table", table)) => {
                    let part = |key: &str| {
                        table
                            .get(key)
                            .filter(|part| !part.is_null())
                            .map(identifier)
                            .transpose()
                    };
                    let read = match (part("schema"), part("name")) {
                        (Ok(Some(schema)), Ok(Some(table))) => Some(format!("{schema}.{table}")),
                        (Ok(None), Ok(table)) => table,
                        _ => None,
                    };
                    read.is_none_or(|read| {
                        read.eq_ignore_ascii_case(name)
                            || catalog.relation(&read).is_ok_and(|relation| relation.view)
                    })
                }
                _ => false,
            };
            read || fields
                .values()
                .any(|value| reads_written(value, name, catalog))
        }
        Value::Array(items) => items.iter().any(|item| reads_written(item, name, catalog)),
        _ => false,
    }
}

/// The query a REPLACE writes and the name its ON condition reads it by: the alias of `(query) AS y`, or, for ON, the one relation a `SELECT` of its columns reads, as Databricks lets the condition name it. Any other query is refused for ON, where no receipt shows which rows such a name reads.
fn replace_query(query: &Value, using: bool) -> Result<(Option<String>, &Value), Refusal> {
    let unread = |reason: &str| refused("insert", reason.to_owned());
    let query = match node_kind(query) {
        None => return Err(unread("the REPLACE has no query")),
        Some(("subquery", subquery)) => {
            let subquery = understood(
                subquery,
                "subquery",
                &["this", "alias", "alias_explicit_as"],
            )?;
            match field(subquery, "alias") {
                Value::Null => field(subquery, "this"),
                alias => return Ok((Some(identifier(alias)?), field(subquery, "this"))),
            }
        }
        Some(_) => query,
    };
    if using {
        return Ok((None, query));
    }
    let plain = || {
        unread(
            "no rule shows which rows REPLACE ON names when the query is more than a SELECT of one relation's columns",
        )
    };
    let Some(("select", select)) = node_kind(query) else {
        return Err(plain());
    };
    let select = understood(select, "select", &["expressions", "from"]).map_err(|_| plain())?;
    let from = understood(field(select, "from"), "from", &["expressions"]).map_err(|_| plain())?;
    let [item] = list(from, "expressions") else {
        return Err(plain());
    };
    let named = match node_kind(item) {
        Some((_, payload))
            if let Some(alias) = payload.get("alias").filter(|alias| !alias.is_null()) =>
        {
            identifier(alias)?
        }
        Some(("table", _)) => {
            let name = object_name(item)?;
            name.rsplit('.').next().unwrap_or(&name).to_owned()
        }
        _ => return Err(plain()),
    };
    for selected in list(select, "expressions") {
        let qualifier = match node_kind(selected) {
            Some((STAR_KIND | "column", payload)) => payload.get("table").unwrap_or(&Value::Null),
            _ => return Err(plain()),
        };
        if !qualifier.is_null() && !identifier(qualifier)?.eq_ignore_ascii_case(&named) {
            return Err(plain());
        }
    }
    Ok((Some(named), query))
}

/// `REPLACE USING (c, ...)` as the condition `target.c = source.c AND ...`, each `c` a column of the table that the query's column of that name writes.
fn using_condition(
    using: &[Value],
    columns: &Columns,
    written: &[(String, DatabricksType)],
    (target, source): (&str, &str),
) -> Result<Value, Refusal> {
    let mut condition: Option<Value> = None;
    let mut seen: Vec<String> = Vec::new();
    for name in using {
        let name = identifier(name)?;
        let position = columns
            .iter()
            .position(|(column, _)| column.eq_ignore_ascii_case(&name));
        let Some(position) = position.filter(|&at| written[at].0.eq_ignore_ascii_case(&name))
        else {
            return Err(refused(
                "insert",
                format!(
                    "`{name}` is no column of the query that writes the table's column of that name"
                ),
            ));
        };
        if seen
            .iter()
            .any(|earlier| earlier.eq_ignore_ascii_case(&name))
        {
            return Err(refused(
                "insert",
                format!("`{name}` is named twice in USING"),
            ));
        }
        seen.push(name);
        let column = |table: &str| {
            serde_json::json!({ "column": {
                "name": { "name": written[position].0, "quoted": true },
                "table": { "name": table, "quoted": true },
            }})
        };
        let equal =
            serde_json::json!({ "eq": { "left": column(target), "right": column(source) } });
        condition = Some(match condition {
            None => equal,
            Some(earlier) => serde_json::json!({ "and": { "left": earlier, "right": equal } }),
        });
    }
    condition.ok_or_else(|| refused("insert", "REPLACE USING names no column".to_owned()))
}

/// `query` with each unaliased item of its SELECT list that is no column, `*` or generator, whose columns go by their own names, named by its position: an INSERT writes the query's columns in order, so Databricks reads no name of them.
fn positional(query: &Value) -> Value {
    let mut query = query.clone();
    let Some(items) = query
        .pointer_mut("/select/expressions")
        .and_then(Value::as_array_mut)
    else {
        return query;
    };
    for (position, item) in items.iter_mut().enumerate() {
        let generator = item
            .pointer(&format!("/{FUNCTION_KIND}/name"))
            .and_then(Value::as_str)
            .is_some_and(|name| SELECT_GENERATORS.contains(&name.to_ascii_uppercase().as_str()));
        if !generator && !matches!(node_kind(item), Some(("alias" | "column" | STAR_KIND, _))) {
            *item = serde_json::json!({ "alias": {
                "this": item.clone(),
                "alias": { "name": format!("{POSITIONAL_COLUMN}{position}"), "quoted": true },
            }});
        }
    }
    query
}

/// The values of `query` when it is a `SELECT value, ...` without FROM that reads a declared variable: one row, which Databricks stores as it stores a VALUES row; such a SELECT with any other clause is refused.
fn variable_row(query: &Value, catalog: &Catalog) -> Result<Option<Vec<Value>>, Refusal> {
    let Some(("select", payload)) = node_kind(query) else {
        return Ok(None);
    };
    let from = payload.get("from").unwrap_or(&Value::Null);
    if !from.is_null() || !names_variable(payload, catalog) {
        return Ok(None);
    }
    let select = understood(payload, "select", &["expressions"])?;
    let mut row: Vec<Value> = Vec::new();
    for item in list(select, "expressions") {
        row.push(match node_kind(item) {
            Some(("alias", alias)) => {
                field(understood(alias, "alias", &["this", "alias"])?, "this").clone()
            }
            _ => item.clone(),
        });
    }
    Ok(Some(row))
}

/// Whether `node` holds an unqualified column naming a declared variable.
fn names_variable(node: &Value, catalog: &Catalog) -> bool {
    match node {
        Value::Object(fields) => {
            let named = match node_kind(node) {
                Some(("column", column)) => {
                    understood(column, "column", &["name"]).is_ok_and(|column| {
                        identifier(field(column, "name"))
                            .is_ok_and(|name| catalog.variable(&name).is_some())
                    })
                }
                _ => false,
            };
            named || fields.values().any(|value| names_variable(value, catalog))
        }
        Value::Array(items) => items.iter().any(|item| names_variable(item, catalog)),
        _ => false,
    }
}

/// The table's columns a BY NAME query writes, one per column it selects, by name.
fn by_name_targets(
    selected: &Columns,
    relation: &Relation,
) -> Result<Vec<(String, DatabricksType)>, Refusal> {
    let mut targets: Vec<(String, DatabricksType)> = Vec::new();
    for (name, _) in selected {
        let column = relation.column(name)?;
        targets.push((column.name.clone(), column.data_type));
    }
    Ok(targets)
}

/// `VALUES (...), ...`, each value stored as its column's type; `DEFAULT` stores the column's default, NULL for a column without one, which Databricks also writes on a table without the column defaults feature, as its recording shows.
fn value_rows(
    rows: &[Value],
    targets: &[(String, DatabricksType)],
    (catalog, log): (&Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let scope = Scope {
        reads_values: true,
        ..catalog.variable_scope()
    };
    let mut written: Vec<String> = Vec::new();
    for row in rows {
        let cells = row.as_array().map(Vec::as_slice).unwrap_or_default();
        if cells.len() != targets.len() {
            return Err(refused(
                "values",
                "a row of another number of values than the INSERT writes, which Databricks rejects"
                    .to_owned(),
            ));
        }
        let mut values: Vec<String> = Vec::new();
        for (cell, (_, target)) in cells.iter().zip(targets) {
            values.push(match is_default(cell) {
                true => DEFAULT_KEYWORD.to_owned(),
                false => stored(&expression(cell, row_site(&scope, log))?, *target)?,
            });
        }
        written.push(format!("({})", values.join(", ")));
    }
    match written.is_empty() {
        true => Err(refused("insert", "the INSERT has no rows".to_owned())),
        false => Ok(format!("VALUES {}", written.join(", "))),
    }
}

/// `INSERT {INTO | OVERWRITE} [TABLE] t PARTITION (c = literal, ...) VALUES ...` of a table the case partitioned, the spec naming each partition column once: each row's values fill the other columns in order and the spec's literals the partition columns, as an INSERT of whole rows; OVERWRITE first deletes the rows of that partition alone, as Databricks replaces only it. A partition column without a value, a column list, a query or another clause, which no recording shows, is refused.
fn partition_insert(
    payload: &Value,
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let refuse = |reason: &str| refused_syntax(PARTITION_SPEC_KEY, reason.to_owned());
    let insert = understood(
        payload,
        "insert",
        &["table", "values", "overwrite", "table_keyword", "partition"],
    )
    .map_err(|refusal| refuse(&refusal.reason))?;
    let relation = written_table(catalog, field(insert, "table"), "insert")?;
    let mut spec: Vec<(String, Value)> = Vec::new();
    for item in list(insert, "partition") {
        let (column, value) = match item.as_array().map(Vec::as_slice) {
            Some([column, value]) if value.get(LITERAL_KIND).is_some() => {
                (identifier(column)?.to_lowercase(), value)
            }
            _ => {
                return Err(refuse(
                    "no rule converts a partition spec of other than literal values",
                ));
            }
        };
        if !relation.partitioned
            || !relation.layout.contains(&column)
            || spec.iter().any(|(named, _)| *named == column)
        {
            return Err(refuse(
                "no rule converts a partition spec naming other than each partition column of a table the case partitioned once",
            ));
        }
        spec.push((column, value.clone()));
    }
    if spec.len() != relation.layout.len() {
        return Err(refuse(
            "no rule converts a partition spec leaving a partition column without a value",
        ));
    }
    let overwrite = flag(insert, "overwrite");
    if overwrite && catalog.returning {
        return Err(refused(
            "insert",
            "no rule returns the rows Databricks returns for INSERT OVERWRITE".to_owned(),
        ));
    }
    let mut rows: Vec<Value> = Vec::new();
    for row in list(insert, "values") {
        let cells = row.as_array().map(Vec::as_slice).unwrap_or_default();
        if cells.len() + spec.len() != relation.columns.len() {
            return Err(refused(
                "values",
                "a row of another number of values than the INSERT writes, which Databricks rejects"
                    .to_owned(),
            ));
        }
        rows.push(Value::Array(whole_row(&relation, &spec, cells)));
    }
    let mut whole = payload.clone();
    whole["partition"] = Value::Array(Vec::new());
    whole["overwrite"] = Value::Bool(false);
    whole["values"] = Value::Array(rows);
    let written = self::insert(&whole, (catalog, log))?;
    if !overwrite {
        return Ok(written);
    }
    let mut targets: Vec<(String, DatabricksType)> = Vec::new();
    for (named, _) in &spec {
        let column = relation.column(named)?;
        targets.push((column.name.clone(), column.data_type));
    }
    let values: Vec<Value> = spec.into_iter().map(|(_, value)| value).collect();
    let names: Vec<String> = targets.iter().map(|(name, _)| quoted(name)).collect();
    Ok(format!(
        "DELETE FROM {} WHERE ({}) IN (SELECT * FROM ({})); {written}",
        relation_sql(&relation.name),
        names.join(", "),
        value_rows(&[Value::Array(values)], &targets, (catalog, log))?
    ))
}

/// A row of an INSERT into a partition spec in `relation`'s column order: each partition column the spec's value for it, each other column the next of `cells`.
fn whole_row(relation: &Relation, spec: &[(String, Value)], cells: &[Value]) -> Vec<Value> {
    let mut cells = cells.iter();
    let mut whole: Vec<Value> = Vec::with_capacity(relation.columns.len());
    for column in &relation.columns {
        match spec.iter().find(|(named, _)| *named == column.name) {
            Some((_, value)) => whole.push(value.clone()),
            None => whole.extend(cells.next().cloned()),
        }
    }
    whole
}

/// `DEFAULT`, on a table whose columns may have defaults.
fn defaulted(relation: &Relation) -> Result<String, Refusal> {
    match relation.defaults {
        true => Ok(DEFAULT_KEYWORD.to_owned()),
        false => Err(refused(
            "default_keyword",
            "no rule shows what Databricks writes for DEFAULT on a table without column defaults"
                .to_owned(),
        )),
    }
}

/// The scope reading `relation` by `name`: unqualified, or qualified when `qualified`, as several relations are; its rows are a table's, which Databricks evaluates expressions on.
fn reading(name: &str, columns: Columns) -> Scope {
    Scope {
        reads_values: true,
        ..Scope::reading(Some(name.to_owned()), columns)
    }
}

/// The name a statement calls its table by: its alias, or the last part of its own name.
fn alias_or_name(node: &Value, name: &str) -> Result<String, Refusal> {
    let table = match node_kind(node) {
        Some(("table", payload)) => payload,
        _ => node,
    };
    match table.get("alias").filter(|alias| !alias.is_null()) {
        Some(alias) => identifier(alias),
        None => Ok(last_part(name).to_owned()),
    }
}

/// A `WHERE` condition read over `scope`.
fn filter(
    payload: &serde_json::Map<String, Value>,
    scope: &Scope,
    log: &ProvenanceLog,
) -> Result<String, Refusal> {
    match payload
        .get("where_clause")
        .filter(|clause| !clause.is_null())
    {
        None => Ok(String::new()),
        Some(clause) => {
            let clause = understood(clause, "where", &["this"])?;
            let condition = expression(field(clause, "this"), row_site(scope, log))?;
            Ok(format!(" WHERE {}", boolean(&condition, "where")?))
        }
    }
}

/// `UPDATE t [alias] SET c = value | DEFAULT, ... [WHERE condition]`, each value read from the row before the update.
pub(crate) fn update(
    payload: &Value,
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let update = understood(payload, "update", &["table", "set", "where_clause"])?;
    let _rule = log.rule(DML_RULE);
    let relation = written_table(catalog, field(update, "table"), "update")?;
    let called = alias_or_name(field(update, "table"), &relation.name)?;
    let scope = reading(&called, relation.columns());
    let mut assignments: Vec<String> = Vec::new();
    for pair in list(update, "set") {
        let [target, assigned] = pair.as_array().map(Vec::as_slice).unwrap_or_default() else {
            return Err(refused("set", "no rule reads this assignment".to_owned()));
        };
        let target = identifier(target)?;
        let column = match target.split_once('.') {
            None => target.as_str(),
            Some((qualifier, column)) if qualifier.eq_ignore_ascii_case(&called) => column,
            Some(_) => {
                return Err(refused(
                    "set",
                    format!("`{target}` names no column of the table updated"),
                ));
            }
        };
        let column = relation.column(column)?;
        let written = match is_default(assigned) {
            true => defaulted(&relation)?,
            false => stored(
                &expression(assigned, row_site(&scope, log))?,
                column.data_type,
            )?,
        };
        assignments.push(format!("{} = {written}", quoted(&column.name)));
    }
    if assignments.is_empty() {
        return Err(refused("update", "the UPDATE sets nothing".to_owned()));
    }
    Ok(format!(
        "UPDATE {} SET {}{}",
        relation_sql(&relation.name),
        assignments.join(", "),
        filter(update, &scope, log)?
    ))
}

/// `DELETE FROM t [alias] [WHERE condition]`.
pub(crate) fn delete(
    payload: &Value,
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let delete = understood(
        payload,
        "delete",
        &["table", "alias", "alias_explicit_as", "where_clause"],
    )?;
    let _rule = log.rule(DML_RULE);
    let relation = written_table(catalog, field(delete, "table"), "delete")?;
    let called = match field(delete, "alias") {
        Value::Null => last_part(&relation.name).to_owned(),
        alias => identifier(alias)?,
    };
    let scope = reading(&called, relation.columns());
    Ok(format!(
        "DELETE FROM {}{}",
        relation_sql(&relation.name),
        filter(delete, &scope, log)?
    ))
}

/// `TRUNCATE TABLE t`.
pub(crate) fn truncate(
    payload: &Value,
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let truncate = understood(payload, "truncate", &["table", "target"])?;
    let _rule = log.rule(DML_RULE);
    if field(truncate, "target").as_str() != Some("Table") {
        return Err(refused(
            "truncate",
            "no rule converts TRUNCATE of anything but a table".to_owned(),
        ));
    }
    catalog.outside_transaction("truncate")?;
    let relation = written_table(catalog, field(truncate, "table"), "truncate")?;
    Ok(format!("TRUNCATE {}", relation_sql(&relation.name)))
}

/// The scope of a MERGE clause: both relations read qualified, the columns of a relation the clause may not read left out, so naming one is refused. A source column may read an expression when the source is `derived`: a subquery or a view.
fn merge_scope(
    target: (&str, &Columns),
    source: (&str, &Columns, bool),
    reads: (bool, bool),
) -> Scope {
    let (source, derived) = ((source.0, source.1), source.2);
    let mut scope = Scope {
        reads_values: true,
        derived: derived && reads.1,
        ..Scope::default()
    };
    for ((name, columns), readable) in [(target, reads.0), (source, reads.1)] {
        let columns: Columns = match readable {
            true => columns.clone(),
            false => Vec::new(),
        };
        scope
            .visible
            .extend(columns.iter().map(|(column, data_type)| {
                (column.clone(), column_read(Some(name), column, *data_type))
            }));
        scope.relations.push(Read {
            name: Some(name.to_owned()),
            columns,
        });
    }
    scope
}

/// `MERGE INTO t [alias] USING source [alias] ON condition WHEN ...`, each clause reading the relations Databricks lets it read: a matched clause both, a not-matched one the source, a not-matched-by-source one the target. Databricks rejects a target row that more than one source row meets the ON condition and some WHEN MATCHED condition for, unless the only matched clause is an unconditional DELETE; DuckDB 2.0.1 applies every match, so a guard in the ON condition raises there instead. That DELETE deletes and counts such a row once, where DuckDB counts each match, so it acts on the match with the first source row only, which only a table source identifies; a view or subquery source is refused.
pub(crate) fn merge(
    payload: &Value,
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let merge = understood(payload, "merge", &["this", "using", "on", "whens"])?;
    let _rule = log.rule(DML_RULE);
    let relation = written_table(catalog, field(merge, "this"), "merge")?;
    let target_name = alias_or_name(field(merge, "this"), &relation.name)?;
    let target_columns = relation.columns();
    let (source_name, source_sql, source_columns) =
        merge_source(field(merge, "using"), (catalog, log))?;
    if source_name.eq_ignore_ascii_case(&target_name) {
        return Err(refused(
            "merge",
            "the target and the source go by one name".to_owned(),
        ));
    }
    let derived = match node_kind(field(merge, "using")) {
        Some(("table", _)) => catalog.relation(&object_name(field(merge, "using"))?)?.view,
        _ => true,
    };
    let target = (target_name.as_str(), &target_columns);
    let source = (source_name.as_str(), &source_columns, derived);
    let both = merge_scope(target, source, (true, true));
    if reads_lower_case(field(merge, "on"), &both) {
        return Err(refused("merge", LOWER_CASE_READ.to_owned()));
    }
    let on = expression(field(merge, "on"), row_site(&both, log))?;
    let on = boolean(&on, "merge")?;
    let mut target_sql = relation_sql(&relation.name);
    if target_name != relation.name {
        target_sql.push_str(&format!(" AS {}", quoted(&target_name)));
    }
    let mut sql = String::new();
    let mut matched_clauses: Vec<(Option<String>, bool)> = Vec::new();
    let mut matched_at = 0;
    let whens = field(merge, "whens")
        .pointer("/whens/expressions")
        .and_then(Value::as_array)
        .map_or(&[][..], Vec::as_slice);
    if whens.is_empty() {
        return Err(refused("merge", "the MERGE has no WHEN clause".to_owned()));
    }
    for when in whens {
        let Some(("when", when)) = node_kind(when) else {
            return Err(refused(
                "merge",
                "no rule reads this WHEN clause".to_owned(),
            ));
        };
        let when = understood(when, "when", &["matched", "source", "condition", "then"])?;
        let truth = |name: &str| {
            when.get(name)
                .and_then(|value| value.pointer("/boolean/value"))
                .and_then(Value::as_bool)
                == Some(true)
        };
        let (matched, by_source) = (truth("matched"), truth("source"));
        let (keyword, scope) = match (matched, by_source) {
            (true, _) => ("WHEN MATCHED", both.clone()),
            (false, false) => (
                "WHEN NOT MATCHED",
                merge_scope(target, source, (false, true)),
            ),
            (false, true) => (
                "WHEN NOT MATCHED BY SOURCE",
                merge_scope(target, source, (true, false)),
            ),
        };
        sql.push_str(&format!(" {keyword}"));
        if matched {
            matched_at = sql.len();
        }
        let condition = when
            .get("condition")
            .filter(|condition| !condition.is_null());
        let condition = match condition {
            Some(condition) => {
                let condition = expression(condition, row_site(&scope, log))?;
                let condition = boolean(&condition, "merge")?;
                sql.push_str(&format!(" AND {condition}"));
                Some(condition)
            }
            None => None,
        };
        let action = merge_action(
            field(when, "then"),
            (&relation, &target_name, &source_columns),
            (&scope, !matched && !by_source, log),
        )?;
        if matched {
            matched_clauses.push((condition, action == "DELETE"));
        }
        sql.push_str(&format!(" THEN {action}"));
    }
    let on = match matched_clauses.as_slice() {
        [] => on,
        [(None, true)] => {
            if derived {
                return Err(refused(
                    "merge",
                    "no rule deletes a target row once when a view or subquery source matches it twice, as DuckDB counts each match and only a table source has the row identity to keep one".to_owned(),
                ));
            }
            let first = merge_first_match(
                (
                    (&target_sql, &quoted(&target_name)),
                    (&source_sql, &quoted(&source_name)),
                ),
                relation
                    .columns
                    .iter()
                    .map(|column| column.name.as_str())
                    .chain(source_columns.iter().map(|(name, _)| name.as_str())),
                &on,
                log,
            )
            .map_err(|reason| refused("merge", reason.to_owned()))?;
            sql.insert_str(matched_at, &format!(" AND {first}"));
            on
        }
        _ => {
            // A match counts where some MATCHED clause's condition holds for it; every match where one has none.
            let counted: Option<String> = matched_clauses
                .iter()
                .map(|(condition, _)| condition.as_ref().map(|condition| format!("({condition})")))
                .collect::<Option<Vec<String>>>()
                .map(|conditions| conditions.join(" OR "));
            let guard = merge_match_guard(
                (
                    &target_sql,
                    &quoted(&target_name),
                    relation.columns.iter().map(|column| column.name.as_str()),
                ),
                &source_sql,
                (&on, counted.as_deref()),
                log,
            )
            .map_err(|reason| refused("merge", reason.to_owned()))?;
            format!("({on}) AND {guard}")
        }
    };
    Ok(format!(
        "MERGE INTO {target_sql} USING {source_sql} ON {on}{sql}"
    ))
}

/// The source of a MERGE: a table the case defined or an aliased subquery, its name, DuckDB SQL and columns.
fn merge_source(
    node: &Value,
    (catalog, log): (&Catalog, &ProvenanceLog),
) -> Result<(String, String, Columns), Refusal> {
    match node_kind(node) {
        Some(("table", _)) => {
            let name = object_name(node)?;
            let relation = catalog.relation(&name)?;
            let called = alias_or_name(node, &relation.name)?;
            let sql = match called == relation.name {
                true => relation_sql(&relation.name),
                false => format!("{} AS {}", relation_sql(&relation.name), quoted(&called)),
            };
            Ok((called, sql, relation.columns()))
        }
        Some(("subquery", subquery)) => {
            let subquery = understood(
                subquery,
                "subquery",
                &["this", "alias", "alias_explicit_as"],
            )?;
            let alias = match field(subquery, "alias") {
                Value::Null => {
                    return Err(refused(
                        "merge",
                        "no rule converts a MERGE source subquery without an alias".to_owned(),
                    ));
                }
                alias => identifier(alias)?,
            };
            let (sql, columns) = defined_query(field(subquery, "this"), log, &catalog.readable())?;
            Ok((
                alias.clone(),
                format!("({sql}) AS {}", quoted(&alias)),
                columns,
            ))
        }
        _ => Err(refused(
            "merge",
            "no rule converts a MERGE source other than a table or a subquery".to_owned(),
        )),
    }
}

/// One clause's action: `DELETE`, `UPDATE SET c = value, ... | *`, or `INSERT (columns) VALUES (values) | *`, an insert only where `inserts`.
fn merge_action(
    then: &Value,
    (relation, called, source): (&Relation, &str, &Columns),
    (scope, inserts, log): (&Scope, bool, &ProvenanceLog),
) -> Result<String, Refusal> {
    let unread = || refused("merge", "no rule converts this MERGE action".to_owned());
    if keyword(then) == Some(DELETE_KEYWORD) {
        return match inserts {
            true => Err(unread()),
            false => Ok("DELETE".to_owned()),
        };
    }
    let Some(("tuple", tuple)) = node_kind(then) else {
        return Err(unread());
    };
    let parts = list(understood(tuple, "tuple", &["expressions"])?, "expressions");
    let verb = parts
        .first()
        .and_then(|part| part.pointer("/var/this"))
        .and_then(Value::as_str);
    let starred = |part: &Value| node_kind(part).is_some_and(|(kind, _)| kind == STAR_KIND);
    match (verb, &parts[1..], inserts) {
        (Some("UPDATE" | "INSERT"), [star], _) if starred(star) => {
            let same = source.len() == relation.columns.len()
                && source
                    .iter()
                    .zip(&relation.columns)
                    .all(|((name, data_type), column)| {
                        name.eq_ignore_ascii_case(&column.name)
                            && storable(&typed(*data_type), column.data_type)
                    });
            match (same, verb == Some(INSERT_KEYWORD)) {
                (false, _) => Err(refused(
                    "merge",
                    "no rule converts `*` unless the source has the target's columns in order"
                        .to_owned(),
                )),
                (true, true) if inserts => Ok("INSERT *".to_owned()),
                (true, false) if !inserts => Ok("UPDATE SET *".to_owned()),
                _ => Err(unread()),
            }
        }
        (Some("UPDATE"), [assignments], false) => {
            let Some(("tuple", assignments)) = node_kind(assignments) else {
                return Err(unread());
            };
            let mut written: Vec<String> = Vec::new();
            for assignment in list(
                understood(assignments, "tuple", &["expressions"])?,
                "expressions",
            ) {
                let Some(("eq", pair)) = node_kind(assignment) else {
                    return Err(unread());
                };
                let pair = understood(pair, "eq", &["left", "right"])?;
                let column = target_column(field(pair, "left"), (relation, called))?;
                let assigned = field(pair, "right");
                let value = match is_default(assigned) {
                    true => defaulted(relation)?,
                    false => stored(&expression(assigned, row_site(scope, log))?, column.1)?,
                };
                written.push(format!("{} = {value}", quoted(&column.0)));
            }
            Ok(format!("UPDATE SET {}", written.join(", ")))
        }
        (Some("INSERT"), [columns, values], true) => {
            let (Some(("tuple", columns)), Some(("tuple", values))) =
                (node_kind(columns), node_kind(values))
            else {
                return Err(unread());
            };
            let columns = list(
                understood(columns, "tuple", &["expressions"])?,
                "expressions",
            );
            let values = list(
                understood(values, "tuple", &["expressions"])?,
                "expressions",
            );
            if columns.len() != values.len() || columns.is_empty() {
                return Err(unread());
            }
            let (mut names, mut written): (Vec<String>, Vec<String>) = (Vec::new(), Vec::new());
            for (column, assigned) in columns.iter().zip(values) {
                let column = target_column(column, (relation, called))?;
                written.push(match is_default(assigned) {
                    true => defaulted(relation)?,
                    false => stored(&expression(assigned, row_site(scope, log))?, column.1)?,
                });
                names.push(quoted(&column.0));
            }
            Ok(format!(
                "INSERT ({}) VALUES ({})",
                names.join(", "),
                written.join(", ")
            ))
        }
        _ => Err(unread()),
    }
}

/// The target column a MERGE assignment or insert names, unqualified or qualified by the name the MERGE calls the target.
fn target_column(
    node: &Value,
    (relation, called): (&Relation, &str),
) -> Result<(String, DatabricksType), Refusal> {
    let Some(("column", column)) = node_kind(node) else {
        return Err(refused("merge", "the MERGE assigns no column".to_owned()));
    };
    let column = understood(column, "column", &["name", "table"])?;
    if let Value::Object(_) = field(column, "table") {
        let qualifier = identifier(field(column, "table"))?;
        if !qualifier.eq_ignore_ascii_case(called) {
            return Err(refused(
                "merge",
                format!("`{qualifier}` names no target the MERGE assigns"),
            ));
        }
    }
    let found = relation.column(&identifier(field(column, "name"))?)?;
    Ok((found.name.clone(), found.data_type))
}
