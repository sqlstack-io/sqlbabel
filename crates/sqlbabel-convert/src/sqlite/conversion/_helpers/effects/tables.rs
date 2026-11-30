//! `CREATE TABLE` of an effect case: its columns by affinity, with NOT NULL, DEFAULT, keys, CHECK and generated columns, or `AS` a query; and the names statements give tables.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::sqlite::conversion::_helpers::effects::catalog::{
    Catalog, Check, Column, Definition, Key, Relation,
};
use crate::sqlite::conversion::_helpers::effects::storage::{
    column_affinity, stored_literal, stored_value,
};
use crate::sqlite::conversion::_helpers::expressions::dispatch::{
    collation_named, expression, truth,
};
use crate::sqlite::conversion::_helpers::queries::query::{bare, query};
use crate::sqlite::conversion::_helpers::queries::relations::derived;
use crate::sqlite::conversion::_helpers::support::scope::Site;
use crate::sqlite::conversion::_helpers::support::tree::{
    Payload, field, flag, identifier, list, node_kind, quoted, refused, understood,
};
use crate::sqlite::conversion::_helpers::support::values::{literal_sql, single};
use crate::sqlite::conversion::constants::{DEFINITION_RULE, FUNCTION_KIND};
use crate::sqlite::conversion::models::{Collation, Literal, StorageClass};

/// A column definition as read: the column, its DuckDB SQL before its CHECKs, the key it declares, whether that key skips conflicting rows, its CHECK expressions and its generated expression.
struct ColumnDef<'a> {
    column: Column,
    sql: String,
    key: Option<Key>,
    ignoring: bool,
    checks: Vec<(Option<String>, &'a Value)>,
    generated: Option<&'a Value>,
    foreign: bool,
}

/// A table definition as read: its DuckDB column and constraint SQL, its relation, and its CHECK expressions with the column each belongs to and the name each has.
struct TableDef<'a> {
    parts: Vec<String>,
    relation: Relation,
    checks: Vec<(Option<usize>, Option<String>, &'a Value)>,
}

/// A table reference's name and the schema it names, `Some(true)` for temp and `Some(false)` for main; another schema is refused.
pub(crate) fn named(table: &Payload) -> Result<(String, Option<bool>), Refusal> {
    let name = identifier(field(table, "name"))?;
    let schema = match field(table, "schema") {
        Value::Null => None,
        schema => match identifier(schema)?.to_ascii_lowercase().as_str() {
            "main" => Some(false),
            "temp" => Some(true),
            other => {
                return Err(refused(
                    "table",
                    format!(
                        "no rule reads the schema `{other}`, which this script does not attach"
                    ),
                ));
            }
        },
    };
    Ok((name, schema))
}

/// The table a statement of `kind` names by `node`, in the schema the catalog holds it in.
pub(crate) fn named_table<'a>(
    table: &Payload,
    catalog: &'a Catalog,
    kind: &str,
) -> Result<&'a Relation, Refusal> {
    let (name, schema) = named(table)?;
    let relation = catalog.table(&name, kind)?;
    in_schema(relation, schema, kind)?;
    Ok(relation)
}

/// Refuses where `schema` is not the one `relation` lives in.
pub(crate) fn in_schema(
    relation: &Relation,
    schema: Option<bool>,
    kind: &str,
) -> Result<(), Refusal> {
    match schema.is_none_or(|temporary| temporary == relation.temporary) {
        true => Ok(()),
        false => Err(refused(
            kind,
            format!("`{}` lives in the other schema", relation.name),
        )),
    }
}

/// `CREATE [TEMP] TABLE [IF NOT EXISTS] name (columns)` or `... AS query`: `STRICT` and `WITHOUT ROWID` dropped, as they change nothing a stored value conversion writes shows; a name already defined is refused unless `IF NOT EXISTS` names a table of the same schema.
pub(crate) fn create_table(
    payload: &Value,
    source: &str,
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let create = understood(
        payload,
        "create_table",
        &[
            "name",
            "columns",
            "constraints",
            "if_not_exists",
            "temporary",
            "temporary_spelling",
            "properties",
            "as_select",
        ],
    )?;
    let (name, schema) = named(understood(
        field(create, "name"),
        "table",
        &["name", "schema"],
    )?)?;
    let temporary = flag(create, "temporary") || schema == Some(true);
    for property in list(create, "properties") {
        table_option(property)?;
    }
    let _rule = log.rule(DEFINITION_RULE);
    let if_not_exists = flag(create, "if_not_exists");
    let exists = match catalog.relation(&name) {
        Some(existing) if if_not_exists && !existing.view && existing.temporary == temporary => {
            true
        }
        None if !catalog.taken(&name) => false,
        _ => {
            return Err(refused(
                "create_table",
                format!(
                    "`{name}` is already defined, which both engines refuse with errors of their own"
                ),
            ));
        }
    };
    let (body, relation) = match field(create, "as_select") {
        Value::Null => {
            let table = table_columns(create, &name, (catalog, source), log)?;
            let mut definition = Definition {
                parts: table.parts,
                checks: Vec::new(),
            };
            let site_relation = Relation {
                columns: table
                    .relation
                    .columns
                    .iter()
                    .filter(|column| !column.generated)
                    .cloned()
                    .collect(),
                ..table.relation.clone()
            };
            let scope = catalog.row_scope(&site_relation, &name, source);
            let site = Site { log, scope: &scope };
            for (column, name, check) in table.checks {
                definition.checks.push(Check {
                    name,
                    column,
                    sql: check_sql(check, site)?,
                });
            }
            (
                definition.body(),
                Relation {
                    definition: Some(definition),
                    ..table.relation
                },
            )
        }
        as_select => table_as(as_select, &name, (catalog, source), log)?,
    };
    if !exists {
        catalog.relations.push(Relation {
            temporary,
            ..relation
        });
    }
    let keyword = match temporary {
        true => "CREATE TEMP TABLE",
        false => "CREATE TABLE",
    };
    let guard = match if_not_exists {
        true => " IF NOT EXISTS",
        false => "",
    };
    Ok(format!("{keyword}{guard} {} {body}", quoted(&name)))
}

/// A table option: `STRICT` and `WITHOUT ROWID` are dropped, the values stored the same.
fn table_option(property: &Value) -> Result<(), Refusal> {
    let option = match node_kind(property) {
        Some(("tuple", tuple)) => {
            match list(understood(tuple, "tuple", &["expressions"])?, "expressions") {
                [option] => match node_kind(option) {
                    Some(("var", var)) => field(understood(var, "var", &["this"])?, "this")
                        .as_str()
                        .unwrap_or_default()
                        .to_ascii_uppercase(),
                    _ => String::new(),
                },
                _ => String::new(),
            }
        }
        _ => String::new(),
    };
    match option.as_str() {
        "STRICT" | "WITHOUT ROWID" => Ok(()),
        _ => Err(refused(
            "create_table",
            "no rule converts this table option".to_owned(),
        )),
    }
}

/// The columns and table constraints of a `CREATE TABLE`, the CHECKs left to convert once every column is known.
fn table_columns<'a>(
    create: &'a Payload,
    name: &str,
    (catalog, source): (&Catalog, &str),
    log: &ProvenanceLog,
) -> Result<TableDef<'a>, Refusal> {
    let mut parts: Vec<String> = Vec::new();
    let mut columns: Vec<Column> = Vec::new();
    let mut keys: Vec<Key> = Vec::new();
    let mut checks: Vec<(Option<usize>, Option<String>, &Value)> = Vec::new();
    let mut generated: Vec<(usize, &Value)> = Vec::new();
    let mut ignoring = false;
    let mut foreign = false;
    for node in list(create, "columns") {
        let def = column_def(node, (catalog, source), log)?;
        let index = parts.len();
        checks.extend(
            def.checks
                .iter()
                .map(|(name, check)| (Some(index), name.clone(), *check)),
        );
        if let Some(expression) = def.generated {
            generated.push((index, expression));
        }
        keys.extend(def.key);
        ignoring |= def.ignoring;
        foreign |= def.foreign;
        parts.push(def.sql);
        columns.push(def.column);
    }
    for constraint in list(create, "constraints") {
        match node_kind(constraint) {
            Some((kind @ ("PrimaryKey" | "Unique"), key)) => {
                let key = understood(
                    key,
                    "constraint",
                    &[
                        "columns",
                        "columns_parenthesized",
                        "modifiers",
                        "name",
                        "has_constraint_keyword",
                    ],
                )?;
                ignoring |= conflict_ignores(field(key, "modifiers"), kind)?;
                let names: Vec<String> = list(key, "columns")
                    .iter()
                    .map(identifier)
                    .collect::<Result<_, _>>()?;
                let (primary, keyword) = match kind {
                    "PrimaryKey" => (true, "PRIMARY KEY"),
                    _ => (false, "UNIQUE"),
                };
                let quoted_names: Vec<String> = names.iter().map(|column| quoted(column)).collect();
                parts.push(format!("{keyword} ({})", quoted_names.join(", ")));
                keys.push(Key {
                    columns: names,
                    primary,
                });
            }
            Some(("Check", check)) => {
                let (name, check) = table_check(check)?;
                checks.push((None, name, check));
            }
            Some(("ForeignKey", _)) => foreign = true,
            other => {
                let kind = other.map_or("constraint", |(kind, _)| kind);
                return Err(refused(
                    "constraint",
                    format!("no rule converts a {kind} table constraint"),
                ));
            }
        }
    }
    if columns.iter().any(|column| column.collation.is_some())
        && (!checks.is_empty() || !generated.is_empty() || foreign)
    {
        return Err(refused(
            "column_collation",
            "no rule converts a CHECK, generated column or foreign key in a table with a collated column, whose collating sequence SQLite applies wherever the column is read".to_owned(),
        ));
    }
    for key in &keys {
        for column in &key.columns {
            match columns
                .iter()
                .find(|defined| defined.name.eq_ignore_ascii_case(column))
            {
                Some(defined)
                    if defined.affinity != StorageClass::Real && defined.collation.is_none() => {}
                _ => {
                    return Err(refused(
                        "constraint",
                        format!(
                            "no rule converts a key on `{column}`, no INTEGER or TEXT column of the table or one collated, whose equal values the engines may tell apart differently"
                        ),
                    ));
                }
            }
        }
    }
    if ignoring && keys.len() != 1 {
        return Err(refused(
            "constraint",
            "no rule converts ON CONFLICT IGNORE on a key unless it is the table's only one, which INSERT OR IGNORE then reproduces".to_owned(),
        ));
    }
    let relation = Relation {
        name: name.to_owned(),
        columns,
        keys,
        checked: !checks.is_empty(),
        ignoring,
        foreign,
        ..Relation::default()
    };
    let plain = Relation {
        columns: relation
            .columns
            .iter()
            .filter(|column| !column.generated)
            .cloned()
            .collect(),
        ..relation.clone()
    };
    let scope = catalog.row_scope(&plain, name, source);
    let site = Site { log, scope: &scope };
    let mut relation = relation;
    for (index, node) in generated {
        deterministic(node)?;
        let value = expression(node, site)?;
        let column = &mut relation.columns[index];
        let stored = stored_value(&value, column, "column_def")?;
        column.nulls = stored.nullable;
        parts[index] = format!(
            "{} {} GENERATED ALWAYS AS ({}) VIRTUAL",
            quoted(&column.name),
            column.affinity.duckdb_name(),
            bare(&stored.sql)
        );
    }
    Ok(TableDef {
        parts,
        relation,
        checks,
    })
}

/// A table-level CHECK's name and condition; a conflict clause other than the default is refused.
pub(crate) fn table_check(check: &Value) -> Result<(Option<String>, &Value), Refusal> {
    let check = understood(check, "constraint", &["expression", "modifiers", "name"])?;
    conflict_ignores(field(check, "modifiers"), "Check")?;
    let name = match field(check, "name") {
        Value::Null => None,
        name => Some(identifier(name)?),
    };
    Ok((name, field(check, "expression")))
}

/// A CHECK's condition as DuckDB SQL, read over the table's stored columns; one reading the clock is refused.
pub(crate) fn check_sql(check: &Value, site: Site<'_>) -> Result<String, Refusal> {
    deterministic(check)?;
    let condition = expression(check, site)?;
    Ok(bare(&truth(&condition, "check")?).to_owned())
}

/// Whether a constraint's conflict clause skips the conflicting row: `IGNORE` on a key; the default `ABORT` changes nothing, and any other clause is refused.
fn conflict_ignores(modifiers: &Value, kind: &str) -> Result<bool, Refusal> {
    if modifiers.is_null() {
        return Ok(false);
    }
    let modifiers = understood(modifiers, "constraint", &["on_conflict"])?;
    let clause = field(modifiers, "on_conflict")
        .as_str()
        .map(str::to_ascii_uppercase);
    match (clause.as_deref(), kind) {
        (None | Some("ABORT"), _) => Ok(false),
        (Some("IGNORE"), "PrimaryKey" | "Unique") => Ok(true),
        (Some(clause), _) => Err(refused(
            "conflict_clause",
            format!("no rule converts ON CONFLICT {clause} on this constraint"),
        )),
    }
}

/// One column definition: its affinity, NOT NULL, DEFAULT folded by the affinity, PRIMARY KEY or UNIQUE, CHECKs and generated expression; `REFERENCES` dropped, SQLite enforcing no foreign key by default, and `COLLATE` only `BINARY`.
fn column_def<'a>(
    node: &'a Value,
    (catalog, source): (&Catalog, &str),
    log: &ProvenanceLog,
) -> Result<ColumnDef<'a>, Refusal> {
    let def = understood(
        node,
        "column_def",
        &[
            "name",
            "data_type",
            "constraint_order",
            "constraints",
            "default",
            "nullable",
            "primary_key",
            "unique",
            "constraint_names",
            "constraint_modifiers",
        ],
    )?;
    let name = identifier(field(def, "name"))?;
    let affinity = column_affinity(field(def, "data_type"), &name)?;
    let order = list(def, "constraint_order");
    let mut ignoring = false;
    for modifier in list(def, "constraint_modifiers") {
        let (index, modifiers) = match modifier.as_array().map(Vec::as_slice) {
            Some([index, modifiers]) => (index, modifiers),
            _ => {
                return Err(refused(
                    "column_def",
                    "a constraint's conflict clause belongs to no constraint".to_owned(),
                ));
            }
        };
        let kind = index
            .as_u64()
            .and_then(|index| usize::try_from(index).map_or(None, |index| order.get(index)))
            .and_then(Value::as_str)
            .unwrap_or_default();
        ignoring |= conflict_ignores(modifiers, kind)?;
    }
    let names = list(def, "constraint_names")
        .iter()
        .map(constraint_name)
        .collect::<Result<Vec<_>, _>>()?;
    let mut check_names = order
        .iter()
        .enumerate()
        .filter(|(_, kind)| kind.as_str() == Some("Check"))
        .map(|(index, _)| named_constraint(&names, index));
    let mut checks: Vec<(Option<String>, &Value)> = Vec::new();
    let mut generated: Option<&Value> = None;
    let mut foreign = false;
    let mut collation: Option<Collation> = None;
    for constraint in list(def, "constraints") {
        match node_kind(constraint) {
            Some(("Check", check)) => checks.push((check_names.next().flatten(), check)),
            Some(("Collate", collate)) => {
                let collate = understood(collate, "collation", &["name"])?;
                collation = Some(collation_named(
                    field(collate, "name").as_str().unwrap_or_default(),
                )?)
                .filter(|collation| *collation != Collation::Binary);
            }
            Some(("References", _)) => foreign = true,
            Some(("ComputedColumn", computed)) => {
                let computed = understood(
                    computed,
                    "generated",
                    &[
                        "expression",
                        "persisted",
                        "persistence_kind",
                        "generated_always",
                    ],
                )?;
                generated = Some(field(computed, "expression"));
            }
            other => {
                let kind = other.map_or("constraint", |(kind, _)| kind);
                return Err(refused(
                    "constraint",
                    format!("no rule converts a {kind} column constraint"),
                ));
            }
        }
    }
    let not_null = field(def, "nullable").as_bool() == Some(false);
    let primary = flag(def, "primary_key");
    let unique = flag(def, "unique");
    let default = match field(def, "default") {
        Value::Null => None,
        node => folded_default(node, (affinity, &name), (catalog, source), log)?,
    };
    if generated.is_some()
        && (not_null || primary || unique || default.is_some() || !checks.is_empty())
        || (primary && unique)
    {
        return Err(refused(
            "column_def",
            format!("no rule converts the constraints `{name}` combines"),
        ));
    }
    if collation.is_some() && (primary || unique || foreign || !checks.is_empty()) {
        return Err(refused(
            "column_collation",
            format!(
                "no rule converts a key, CHECK or reference on the column `{name}`, whose collating sequence SQLite applies to it"
            ),
        ));
    }
    let mut sql = format!("{} {}", quoted(&name), affinity.duckdb_name());
    if not_null {
        sql.push_str(" NOT NULL");
    }
    if let Some(default) = &default {
        sql.push_str(&format!(" DEFAULT {}", literal_sql(default)));
    }
    if primary {
        sql.push_str(" PRIMARY KEY");
    }
    if unique {
        sql.push_str(" UNIQUE");
    }
    let key = (primary || unique).then(|| Key {
        columns: vec![name.clone()],
        primary,
    });
    let column = Column {
        not_null,
        generated: generated.is_some(),
        default,
        nulls: false,
        collation,
        ..Column::of(name, affinity, affinity)
    };
    Ok(ColumnDef {
        column,
        sql,
        key,
        ignoring,
        checks,
        generated,
        foreign,
    })
}

/// A column's DEFAULT folded by its affinity, `None` for NULL; a default other than a literal, or one the affinity leaves in another class, is refused.
pub(crate) fn folded_default(
    node: &Value,
    (affinity, name): (StorageClass, &str),
    (catalog, source): (&Catalog, &str),
    log: &ProvenanceLog,
) -> Result<Option<Literal>, Refusal> {
    let scope = catalog.query_scope(source);
    let value = expression(node, Site { log, scope: &scope })?;
    if value.class == StorageClass::Null && value.constant {
        return Ok(None);
    }
    single(&value)
        .and_then(|literal| stored_literal(literal, affinity))
        .map(Some)
        .ok_or_else(|| {
            refused(
                "default",
                format!(
                    "no rule converts the DEFAULT of `{name}`, which is no literal its affinity stores unchanged"
                ),
            )
        })
}

/// `CREATE TABLE ... AS query`: each column declared by its expression's affinity, which must be INTEGER, REAL or TEXT, as SQLite declares a column a query reads from a table.
fn table_as(
    node: &Value,
    name: &str,
    (catalog, source): (&Catalog, &str),
    log: &ProvenanceLog,
) -> Result<(String, Relation), Refusal> {
    if holds_kind(node, "cast") {
        return Err(refused(
            "create_table",
            "no rule declares the column a CAST gives CREATE TABLE ... AS".to_owned(),
        ));
    }
    let block = query(node, &catalog.query_scope(source), log)?;
    let mut columns: Vec<Column> = Vec::new();
    for (column, value) in derived(&block, &[], name)? {
        match value.class {
            StorageClass::Integer | StorageClass::Real | StorageClass::Text if value.affinity => {
                columns.push(Column::of(column, value.class, value.class));
            }
            _ => {
                return Err(refused(
                    "create_table",
                    format!(
                        "the column `{column}` of CREATE TABLE ... AS reads no INTEGER, REAL or TEXT column, so SQLite declares it without the affinity conversion knows"
                    ),
                ));
            }
        }
    }
    Ok((
        format!("AS {}", block.sql),
        Relation {
            name: name.to_owned(),
            columns,
            ..Relation::default()
        },
    ))
}

/// Refuses a CHECK or generated expression reading the clock, which SQLite rejects there as non-deterministic.
fn deterministic(node: &Value) -> Result<(), Refusal> {
    let clock = |value: &Value| {
        node_kind(value).is_some_and(|(kind, call)| {
            kind == FUNCTION_KIND && call.as_object().is_some_and(|call| flag(call, "no_parens"))
        })
    };
    match holds(node, &clock) {
        true => Err(refused(
            "constraint",
            "a CHECK or generated column reads the clock, which SQLite refuses as non-deterministic".to_owned(),
        )),
        false => Ok(()),
    }
}

/// Whether a node satisfying `test` is anywhere in `value`.
fn holds(value: &Value, test: &dyn Fn(&Value) -> bool) -> bool {
    match value {
        Value::Object(fields) => test(value) || fields.values().any(|field| holds(field, test)),
        Value::Array(items) => items.iter().any(|item| holds(item, test)),
        _ => false,
    }
}

/// Whether a node of `kind` is anywhere in `value`.
fn holds_kind(value: &Value, kind: &str) -> bool {
    holds(value, &|node: &Value| {
        node_kind(node).is_some_and(|(found, _)| found == kind)
    })
}

/// A `CONSTRAINT name` of a column: the index of the constraint it names, and the name.
fn constraint_name(named: &Value) -> Result<(usize, String), Refusal> {
    let unnamed = || {
        refused(
            "column_def",
            "a constraint name belongs to no constraint".to_owned(),
        )
    };
    let Some([index, name]) = named.as_array().map(Vec::as_slice) else {
        return Err(unnamed());
    };
    let index = index.as_u64().ok_or_else(unnamed)?;
    let index = usize::try_from(index).map_err(|_| unnamed())?;
    Ok((index, identifier(name)?))
}

/// The name `CONSTRAINT` gives the column's constraint at `index`, if any.
fn named_constraint(names: &[(usize, String)], index: usize) -> Option<String> {
    names
        .iter()
        .find(|(named, _)| *named == index)
        .map(|(_, name)| name.clone())
}
