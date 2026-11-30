//! `INSERT`, `UPDATE` and `DELETE` of an effect case, each value stored by its column's affinity, and an upsert's `ON CONFLICT`.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::sqlite::conversion::_helpers::effects::catalog::{Catalog, Column, Key, Relation};
use crate::sqlite::conversion::_helpers::effects::storage::stored_value;
use crate::sqlite::conversion::_helpers::effects::tables::named_table;
use crate::sqlite::conversion::_helpers::expressions::dispatch::{expression, nullable, truth};
use crate::sqlite::conversion::_helpers::queries::query::{bare, query};
use crate::sqlite::conversion::_helpers::support::scope::{Read, Scope, Site};
use crate::sqlite::conversion::_helpers::support::tree::{
    Payload, field, flag, identifier, list, node_kind, outside, quoted, refused, understood,
};
use crate::sqlite::conversion::constants::{EXCLUDED_TABLE, WRITE_RULE};
use crate::sqlite::conversion::models::StorageClass;

/// The rows an `INSERT` writes: its DuckDB SQL after the column list, and whether each target column may receive NULL.
struct Written {
    sql: String,
    nulls: Vec<bool>,
    rows: Option<usize>,
}

/// `INSERT INTO table [(columns)] VALUES ... | query | DEFAULT VALUES [upsert]`, `REPLACE` into a table without keys or NOT NULL columns, where it is an `INSERT`; an `INTEGER PRIMARY KEY` or other key column left out or given NULL is refused, as SQLite assigns a rowid or admits the NULL.
pub(crate) fn insert(
    payload: &Value,
    source: &str,
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let insert = understood(
        payload,
        "insert",
        &[
            "table",
            "columns",
            "values",
            "query",
            "default_values",
            "is_replace",
            "conflict_action",
            "on_conflict",
        ],
    )?;
    let relation = named_table(
        understood(field(insert, "table"), "table", &["name", "schema"])?,
        catalog,
        "insert",
    )?
    .clone();
    let _rule = log.rule(WRITE_RULE);
    let keys = catalog.keys(&relation);
    let action = field(insert, "conflict_action")
        .as_str()
        .map(str::to_ascii_uppercase);
    let replace = match action.as_deref() {
        None | Some("ABORT") => flag(insert, "is_replace"),
        Some("REPLACE") => true,
        Some(other) => {
            return Err(refused(
                "insert",
                format!("no rule converts INSERT OR {other}"),
            ));
        }
    };
    if replace && (!keys.is_empty() || relation.columns.iter().any(|column| column.not_null)) {
        return Err(refused(
            "insert",
            "no rule converts REPLACE into a table with a key or a NOT NULL column, where SQLite deletes or fills rows".to_owned(),
        ));
    }
    let listed = list(insert, "columns");
    let targets = match flag(insert, "default_values") {
        true => Vec::new(),
        false => target_columns(&relation, listed)?,
    };
    let written = match (
        flag(insert, "default_values"),
        list(insert, "values"),
        field(insert, "query"),
    ) {
        (true, [], Value::Null) if listed.is_empty() => Written {
            sql: "DEFAULT VALUES".to_owned(),
            nulls: Vec::new(),
            rows: Some(1),
        },
        (false, rows @ [_, ..], Value::Null) => {
            values_rows(rows, &targets, (catalog, source), log)?
        }
        (false, [], node) if !node.is_null() => {
            selected_rows(node, &targets, (catalog, source), log)?
        }
        _ => {
            return Err(refused(
                "insert",
                "no rule converts this INSERT's rows".to_owned(),
            ));
        }
    };
    for key in keys.iter().filter(|key| key.primary) {
        for column in &key.columns {
            let given = targets
                .iter()
                .position(|target| target.name.eq_ignore_ascii_case(column));
            if given.is_none_or(|at| written.nulls[at]) {
                return Err(outside(
                    "insert",
                    format!(
                        "the primary key column `{column}` is left out or may be NULL, where SQLite assigns a rowid or admits the NULL"
                    ),
                ));
            }
        }
    }
    let (conflict, updated) = match field(insert, "on_conflict") {
        Value::Null => (String::new(), Vec::new()),
        node => upsert(
            node,
            (&relation, &keys, written.rows),
            (catalog, source),
            log,
        )?,
    };
    if relation.ignoring && !conflict.is_empty() {
        return Err(refused(
            "insert",
            "no rule converts an upsert into a table whose key skips conflicting rows".to_owned(),
        ));
    }
    if catalog.holds_constraints(&relation) {
        catalog.constrained("insert", log)?;
    }
    record_nulls(catalog, &relation, &targets, &written.nulls);
    if let Some(stored) = catalog.relation_mut(&relation.name) {
        for column in &mut stored.columns {
            column.nulls |= updated
                .iter()
                .any(|(name, nullable)| *nullable && name.eq_ignore_ascii_case(&column.name));
        }
    }
    let verb = match relation.ignoring {
        true => "INSERT OR IGNORE INTO",
        false => "INSERT INTO",
    };
    let columns = match listed.is_empty() {
        true => String::new(),
        false => {
            let names: Vec<String> = targets.iter().map(|column| quoted(&column.name)).collect();
            format!(" ({})", names.join(", "))
        }
    };
    Ok(format!(
        "{verb} {}{columns} {}{conflict}",
        quoted(&relation.name),
        written.sql
    ))
}

/// The columns an `INSERT` writes: those it lists, or every column but the generated ones.
fn target_columns(relation: &Relation, listed: &[Value]) -> Result<Vec<Column>, Refusal> {
    if listed.is_empty() {
        return Ok(relation
            .columns
            .iter()
            .filter(|column| !column.generated)
            .cloned()
            .collect());
    }
    let mut targets: Vec<Column> = Vec::with_capacity(listed.len());
    for node in listed {
        let name = identifier(node)?;
        match relation.column(&name) {
            Some(column)
                if !column.generated
                    && !targets
                        .iter()
                        .any(|target| target.name.eq_ignore_ascii_case(&name)) =>
            {
                targets.push(column.clone());
            }
            _ => {
                return Err(refused(
                    "insert",
                    format!(
                        "`{name}` is no column of `{}` an INSERT may name once",
                        relation.name
                    ),
                ));
            }
        }
    }
    Ok(targets)
}

/// `VALUES` rows, each value stored by its target column's affinity.
fn values_rows(
    rows: &[Value],
    targets: &[Column],
    (catalog, source): (&Catalog, &str),
    log: &ProvenanceLog,
) -> Result<Written, Refusal> {
    let scope = catalog.query_scope(source);
    let site = Site { log, scope: &scope };
    let mut nulls = vec![false; targets.len()];
    let mut written: Vec<String> = Vec::with_capacity(rows.len());
    for row in rows {
        let cells = row.as_array().map_or(&[][..], Vec::as_slice);
        if cells.len() != targets.len() {
            return Err(refused(
                "insert",
                format!(
                    "a row has {} values for {} columns",
                    cells.len(),
                    targets.len()
                ),
            ));
        }
        let mut values: Vec<String> = Vec::with_capacity(cells.len());
        for (at, (cell, column)) in cells.iter().zip(targets).enumerate() {
            let value = stored_value(&expression(cell, site)?, column, "insert")?;
            nulls[at] |= value.nullable;
            values.push(value.sql);
        }
        written.push(format!("({})", values.join(", ")));
    }
    Ok(Written {
        sql: format!("VALUES {}", written.join(", ")),
        nulls,
        rows: Some(rows.len()),
    })
}

/// `INSERT ... query`: each result column already of its target column's class, or NULL.
fn selected_rows(
    node: &Value,
    targets: &[Column],
    (catalog, source): (&Catalog, &str),
    log: &ProvenanceLog,
) -> Result<Written, Refusal> {
    let block = query(node, &catalog.query_scope(source), log)?;
    if block.outputs.len() != targets.len() {
        return Err(refused(
            "insert",
            format!(
                "the query has {} columns for {} target columns",
                block.outputs.len(),
                targets.len()
            ),
        ));
    }
    let mut nulls: Vec<bool> = Vec::with_capacity(targets.len());
    for ((name, value), column) in block.outputs.iter().zip(targets) {
        if value.class != column.affinity && value.class != StorageClass::Null {
            return Err(outside(
                "insert",
                format!(
                    "the result column `{name}` holds {} values, which the {} column `{}` converts",
                    value.class.name(),
                    column.affinity.name(),
                    column.name
                ),
            ));
        }
        nulls.push(nullable(value));
    }
    Ok(Written {
        sql: block.sql,
        nulls,
        rows: None,
    })
}

/// Marks the columns a write may have left NULL: a target given NULL, or a column left out without a DEFAULT.
fn record_nulls(catalog: &mut Catalog, relation: &Relation, targets: &[Column], nulls: &[bool]) {
    let Some(stored) = catalog.relation_mut(&relation.name) else {
        return;
    };
    for column in &mut stored.columns {
        let target = targets
            .iter()
            .position(|target| target.name.eq_ignore_ascii_case(&column.name));
        column.nulls |= match target {
            Some(at) => nulls[at],
            None => !column.generated && column.default.is_none(),
        };
    }
}

/// An upsert of one `VALUES` row: `ON CONFLICT [(key)] DO NOTHING`, or `ON CONFLICT (key) DO UPDATE SET ... [WHERE]` reading the row by its table's name and the row it would have inserted as `excluded`; the target must be a key exactly, and a key column is never assigned. Also each column DO UPDATE assigns, and whether the value may be NULL.
fn upsert(
    node: &Value,
    (relation, keys, rows): (&Relation, &[Key], Option<usize>),
    (catalog, source): (&Catalog, &str),
    log: &ProvenanceLog,
) -> Result<(String, Vec<(String, bool)>), Refusal> {
    let Some(("on_conflict", clause)) = node_kind(node) else {
        return Err(refused(
            "on_conflict",
            "the upsert is no single node".to_owned(),
        ));
    };
    let clause = understood(
        clause,
        "on_conflict",
        &["action", "conflict_keys", "where_"],
    )?;
    if rows != Some(1) || keys.is_empty() {
        return Err(refused(
            "on_conflict",
            "no rule converts an upsert of other than one VALUES row into a table with a key, as SQLite resolves each row before the next and DuckDB the statement at once".to_owned(),
        ));
    }
    let target = conflict_target(field(clause, "conflict_keys"), keys)?;
    let target_sql = match &target {
        None => String::new(),
        Some(columns) => {
            let names: Vec<String> = columns.iter().map(|column| quoted(column)).collect();
            format!(" ({})", names.join(", "))
        }
    };
    let action = field(clause, "action");
    if let Some(("identifier", word)) = node_kind(action) {
        let word = identifier(word)?;
        if word.eq_ignore_ascii_case("NOTHING") && field(clause, "where_").is_null() {
            return Ok((format!(" ON CONFLICT{target_sql} DO NOTHING"), Vec::new()));
        }
    }
    let Some(("tuple", assignments)) = node_kind(action) else {
        return Err(refused(
            "on_conflict",
            "no rule converts this upsert action".to_owned(),
        ));
    };
    if target.is_none() {
        return Err(refused(
            "on_conflict",
            "no rule converts DO UPDATE without a conflict target".to_owned(),
        ));
    }
    let scope = Scope {
        reads: [relation.name.as_str(), EXCLUDED_TABLE]
            .into_iter()
            .map(|name| Read {
                name: Some(name.to_owned()),
                columns: relation.read_columns(),
                hidden: Vec::new(),
            })
            .collect(),
        rows: None,
        ..catalog.query_scope(source)
    };
    let site = Site { log, scope: &scope };
    let mut set: Vec<String> = Vec::new();
    let mut assigned: Vec<(String, bool)> = Vec::new();
    for assignment in list(
        understood(assignments, "tuple", &["expressions"])?,
        "expressions",
    ) {
        let Some(("eq", pair)) = node_kind(assignment) else {
            return Err(refused(
                "on_conflict",
                "no rule converts this DO UPDATE assignment".to_owned(),
            ));
        };
        let pair = understood(pair, "eq", &["left", "right"])?;
        let name = match node_kind(field(pair, "left")) {
            Some(("identifier", name)) => identifier(name)?,
            _ => {
                return Err(refused(
                    "on_conflict",
                    "no rule converts a DO UPDATE assignment to other than one column".to_owned(),
                ));
            }
        };
        let column = assigned_column(relation, keys, &name, "on_conflict")?;
        let value = stored_value(
            &expression(field(pair, "right"), site)?,
            &column,
            "on_conflict",
        )?;
        set.push(format!("{} = {}", quoted(&column.name), value.sql));
        assigned.push((column.name.clone(), value.nullable));
    }
    let condition = match field(clause, "where_") {
        Value::Null => String::new(),
        node => format!(
            " WHERE {}",
            bare(&truth(&expression(node, site)?, "where")?)
        ),
    };
    Ok((
        format!(
            " ON CONFLICT{target_sql} DO UPDATE SET {}{condition}",
            set.join(", ")
        ),
        assigned,
    ))
}

/// The key an upsert's conflict target names, `None` without a target; refused unless it names a key's columns exactly.
fn conflict_target(node: &Value, keys: &[Key]) -> Result<Option<Vec<String>>, Refusal> {
    if node.is_null() {
        return Ok(None);
    }
    let Some(("tuple", tuple)) = node_kind(node) else {
        return Err(refused(
            "on_conflict",
            "no rule reads this conflict target".to_owned(),
        ));
    };
    let mut names: Vec<String> = Vec::new();
    for ordered in list(understood(tuple, "tuple", &["expressions"])?, "expressions") {
        let key = match node_kind(ordered) {
            Some(("ordered", ordered)) => field(understood(ordered, "ordered", &["this"])?, "this"),
            _ => ordered,
        };
        let Some(("column", column)) = node_kind(key) else {
            return Err(refused(
                "on_conflict",
                "no rule converts a conflict target other than columns".to_owned(),
            ));
        };
        names.push(identifier(field(
            understood(column, "column", &["name"])?,
            "name",
        ))?);
    }
    match keys.iter().find(|key| key.is(&names)) {
        Some(key) => Ok(Some(key.columns.clone())),
        None => Err(refused(
            "on_conflict",
            "the conflict target names no key of the table exactly".to_owned(),
        )),
    }
}

/// The column `name` an `UPDATE` or `DO UPDATE` assigns: no generated column, and no key column, which SQLite checks row by row and DuckDB at the end of the statement.
fn assigned_column(
    relation: &Relation,
    keys: &[Key],
    name: &str,
    kind: &str,
) -> Result<Column, Refusal> {
    match relation.column(name) {
        Some(column) if !column.generated && !keys.iter().any(|key| key.holds(name)) => {
            Ok(column.clone())
        }
        Some(_) => Err(refused(
            kind,
            format!(
                "no rule converts assigning `{name}`, a generated or key column, whose uniqueness SQLite checks row by row and DuckDB per statement"
            ),
        )),
        None => Err(refused(
            kind,
            format!("`{name}` is no column of `{}`", relation.name),
        )),
    }
}

/// The table an `UPDATE` or `DELETE` writes and the name its expressions call it by.
fn written_table<'a>(
    table: &Payload,
    alias: &Value,
    catalog: &'a Catalog,
    kind: &str,
) -> Result<(&'a Relation, Option<String>), Refusal> {
    let relation = named_table(table, catalog, kind)?;
    let alias = match alias {
        Value::Null => None,
        alias => Some(identifier(alias)?),
    };
    Ok((relation, alias))
}

/// A `WHERE` over one row of the table, as DuckDB SQL after the keyword, empty without one.
fn row_condition(clause: &Value, site: Site<'_>) -> Result<String, Refusal> {
    match clause {
        Value::Null => Ok(String::new()),
        clause => {
            let condition = field(understood(clause, "where", &["this"])?, "this");
            Ok(format!(
                " WHERE {}",
                bare(&truth(&expression(condition, site)?, "where")?)
            ))
        }
    }
}

/// `UPDATE table [AS alias] SET column = value, ... [WHERE condition]`, each value stored by its column's affinity; `UPDATE ... FROM` and assigning a key column are refused.
pub(crate) fn update(
    payload: &Value,
    source: &str,
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let update = understood(payload, "update", &["table", "set", "where_clause"])?;
    let table = understood(
        field(update, "table"),
        "table",
        &["name", "schema", "alias", "alias_explicit_as"],
    )?;
    let (relation, alias) = written_table(table, field(table, "alias"), catalog, "update")?;
    let relation = relation.clone();
    let _rule = log.rule(WRITE_RULE);
    let keys = catalog.keys(&relation);
    let called = alias.clone().unwrap_or_else(|| relation.name.clone());
    let scope = catalog.row_scope(&relation, &called, source);
    let site = Site { log, scope: &scope };
    let mut set: Vec<String> = Vec::new();
    let mut targets: Vec<Column> = Vec::new();
    let mut nulls: Vec<bool> = Vec::new();
    for pair in list(update, "set") {
        let Some([name, value]) = pair.as_array().map(Vec::as_slice) else {
            return Err(refused(
                "update",
                "no rule converts this SET assignment".to_owned(),
            ));
        };
        let name = identifier(name)?;
        if targets
            .iter()
            .any(|target| target.name.eq_ignore_ascii_case(&name))
        {
            return Err(refused("update", format!("`{name}` is assigned twice")));
        }
        let column = assigned_column(&relation, &keys, &name, "update")?;
        let value = stored_value(&expression(value, site)?, &column, "update")?;
        set.push(format!("{} = {}", quoted(&column.name), value.sql));
        nulls.push(value.nullable);
        targets.push(column);
    }
    if set.is_empty() {
        return Err(refused("update", "an UPDATE assigns no column".to_owned()));
    }
    let condition = row_condition(field(update, "where_clause"), site)?;
    if catalog.holds_constraints(&relation) {
        catalog.constrained("update", log)?;
    }
    if let Some(stored) = catalog.relation_mut(&relation.name) {
        for column in &mut stored.columns {
            if let Some(at) = targets
                .iter()
                .position(|target| target.name.eq_ignore_ascii_case(&column.name))
            {
                column.nulls |= nulls[at];
            }
        }
    }
    let alias = alias.map_or_else(String::new, |alias| format!(" AS {}", quoted(&alias)));
    Ok(format!(
        "UPDATE {}{alias} SET {}{condition}",
        quoted(&relation.name),
        set.join(", ")
    ))
}

/// `DELETE FROM table [AS alias] [WHERE condition]`.
pub(crate) fn delete(
    payload: &Value,
    source: &str,
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let delete = understood(
        payload,
        "delete",
        &["table", "where_clause", "alias", "alias_explicit_as"],
    )?;
    let table = understood(field(delete, "table"), "table", &["name", "schema"])?;
    let (relation, alias) = written_table(table, field(delete, "alias"), catalog, "delete")?;
    let _rule = log.rule(WRITE_RULE);
    let called = alias.clone().unwrap_or_else(|| relation.name.clone());
    let scope = catalog.row_scope(relation, &called, source);
    let condition = row_condition(field(delete, "where_clause"), Site { log, scope: &scope })?;
    let alias = alias.map_or_else(String::new, |alias| format!(" AS {}", quoted(&alias)));
    Ok(format!(
        "DELETE FROM {}{alias}{condition}",
        quoted(&relation.name)
    ))
}
