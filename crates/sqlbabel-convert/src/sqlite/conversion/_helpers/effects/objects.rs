//! Views, indexes, `DROP` and `ALTER TABLE` of an effect case.

use serde_json::Value;
use sqlbabel_diagnostics::failures::constants::CONSTRAINT_REJECTED;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::sqlite::conversion::_helpers::effects::catalog::{
    Catalog, Check, Column, Index, Relation,
};
use crate::sqlite::conversion::_helpers::effects::storage::column_affinity;
use crate::sqlite::conversion::_helpers::effects::tables::{
    check_sql, folded_default, named, named_table, table_check,
};
use crate::sqlite::conversion::_helpers::queries::query::query;
use crate::sqlite::conversion::_helpers::queries::relations::derived;
use crate::sqlite::conversion::_helpers::support::parameters::has_markers;
use crate::sqlite::conversion::_helpers::support::scope::Site;
use crate::sqlite::conversion::_helpers::support::tree::{
    Payload, field, flag, identifier, list, node_kind, quoted, refused, understood,
};
use crate::sqlite::conversion::_helpers::support::values::{literal_sql, text_sql};
use crate::sqlite::conversion::constants::{CHECK_REJECTED_ERROR, DEFINITION_RULE, REBUILT_SUFFIX};
use crate::sqlite::conversion::models::StorageClass;

/// `CREATE [TEMP] VIEW [IF NOT EXISTS] name [(columns)] AS query`; a view in main reading a temporary relation, which SQLite refuses, is refused.
pub(crate) fn create_view(
    payload: &Value,
    source: &str,
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let create = understood(
        payload,
        "create_view",
        &[
            "name",
            "columns",
            "query",
            "temporary",
            "temporary_spelling",
            "if_not_exists",
            "security_sql_style",
        ],
    )?;
    let (name, schema) = named(understood(
        field(create, "name"),
        "table",
        &["name", "schema"],
    )?)?;
    if has_markers(source) {
        return Err(refused(
            "create_view",
            "a view names a parameter, which SQLite refuses: parameters are not allowed in views"
                .to_owned(),
        ));
    }
    let temporary = flag(create, "temporary") || schema == Some(true);
    let if_not_exists = flag(create, "if_not_exists");
    let _rule = log.rule(DEFINITION_RULE);
    let exists = match catalog.relation(&name) {
        Some(existing) if if_not_exists && existing.view && existing.temporary == temporary => true,
        None if !catalog.taken(&name) => false,
        _ => {
            return Err(refused(
                "create_view",
                format!(
                    "`{name}` is already defined, which both engines refuse with errors of their own"
                ),
            ));
        }
    };
    let names: Vec<String> = list(create, "columns")
        .iter()
        .map(|column| identifier(field(understood(column, "view_column", &["name"])?, "name")))
        .collect::<Result<_, _>>()?;
    let node = field(create, "query");
    let mut reads: Vec<String> = Vec::new();
    for read in table_names(node) {
        if let Some(relation) = catalog.relation(&read) {
            if relation.temporary && !temporary {
                return Err(refused(
                    "create_view",
                    format!("a view in main reads the temporary `{read}`, which SQLite refuses"),
                ));
            }
            reads.extend(relation.reads.iter().cloned());
        }
        reads.push(read);
    }
    let block = query(node, &catalog.query_scope(source), log)?;
    let columns: Vec<Column> = derived(&block, &names, &name)?
        .into_iter()
        .map(|(column, value)| {
            let affinity = match value.affinity {
                true => value.class,
                false => StorageClass::Blob,
            };
            Column::of(column, affinity, value.class)
        })
        .collect();
    if !exists {
        catalog.relations.push(Relation {
            name: name.clone(),
            columns,
            view: true,
            temporary,
            reads,
            ..Relation::default()
        });
    }
    let keyword = match temporary {
        true => "CREATE TEMP VIEW",
        false => "CREATE VIEW",
    };
    let guard = match if_not_exists {
        true => " IF NOT EXISTS",
        false => "",
    };
    let listed = match names.is_empty() {
        true => String::new(),
        false => {
            let quoted_names: Vec<String> = names.iter().map(|name| quoted(name)).collect();
            format!(" ({})", quoted_names.join(", "))
        }
    };
    Ok(format!(
        "{keyword}{guard} {}{listed} AS {}",
        quoted(&name),
        block.sql
    ))
}

/// The names of the relations a query names in a `FROM`.
fn table_names(value: &Value) -> Vec<String> {
    match value {
        Value::Object(fields) => {
            let own = match node_kind(value) {
                Some(("table", table)) => table
                    .get("name")
                    .and_then(|name| name.get("name"))
                    .and_then(Value::as_str)
                    .map(str::to_owned),
                _ => None,
            };
            own.into_iter()
                .chain(fields.values().flat_map(table_names))
                .collect()
        }
        Value::Array(items) => items.iter().flat_map(table_names).collect(),
        _ => Vec::new(),
    }
}

/// `CREATE [UNIQUE] INDEX [IF NOT EXISTS] name ON table (column [ASC | DESC], ...)` on plain columns; an expression or partial index is refused, and so is a unique index on a REAL or generated column.
pub(crate) fn create_index(
    payload: &Value,
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let create = understood(
        payload,
        "create_index",
        &["name", "table", "columns", "unique", "if_not_exists"],
    )?;
    let name = identifier(field(create, "name"))?;
    let unique = flag(create, "unique");
    let if_not_exists = flag(create, "if_not_exists");
    let table = named_table(
        understood(field(create, "table"), "table", &["name", "schema"])?,
        catalog,
        "create_index",
    )?;
    if unique && table.ignoring {
        return Err(refused(
            "create_index",
            "no rule converts a unique index on a table whose key skips conflicting rows, which INSERT OR IGNORE would extend to the index".to_owned(),
        ));
    }
    let table_name = table.name.clone();
    let mut columns: Vec<String> = Vec::new();
    let mut written: Vec<String> = Vec::new();
    for indexed in list(create, "columns") {
        let indexed = understood(indexed, "indexed_column", &["column", "desc", "asc"])?;
        let column_name = identifier(field(indexed, "column"))?;
        let Some(column) = table.column(&column_name) else {
            return Err(refused(
                "create_index",
                format!("`{column_name}` is no column of `{table_name}`"),
            ));
        };
        if column.generated
            || (unique && (column.affinity == StorageClass::Real || column.collation.is_some()))
        {
            return Err(refused(
                "create_index",
                format!(
                    "no rule converts an index on `{column_name}`, a generated column or a REAL or collated one whose equal values the engines may tell apart differently"
                ),
            ));
        }
        let order = match (flag(indexed, "desc"), flag(indexed, "asc")) {
            (true, _) => " DESC",
            (false, true) => " ASC",
            (false, false) => "",
        };
        written.push(format!("{}{order}", quoted(&column.name)));
        columns.push(column.name.clone());
    }
    let _rule = log.rule(DEFINITION_RULE);
    let existing = catalog
        .indexes
        .iter()
        .any(|index| index.name.eq_ignore_ascii_case(&name));
    match (existing, if_not_exists) {
        (true, true) => {}
        (false, _) if !catalog.taken(&name) => {
            if unique {
                catalog.constrained("create_index", log)?;
                catalog.unsettled = Some(format!(
                    "the unique index `{name}` fails where rows repeat a key"
                ));
            }
            catalog.indexes.push(Index {
                name: name.clone(),
                table: table_name.clone(),
                unique,
                columns,
            });
        }
        _ => {
            return Err(refused(
                "create_index",
                format!(
                    "`{name}` is already defined, which both engines refuse with errors of their own"
                ),
            ));
        }
    }
    let keyword = match unique {
        true => "CREATE UNIQUE INDEX",
        false => "CREATE INDEX",
    };
    let guard = match if_not_exists {
        true => " IF NOT EXISTS",
        false => "",
    };
    Ok(format!(
        "{keyword}{guard} {} ON {} ({})",
        quoted(&name),
        quoted(&table_name),
        written.join(", ")
    ))
}

/// What a `DROP` names: the one name, whether it is guarded by `IF EXISTS`, and the schema it names.
fn dropped(payload: &Payload, field_name: &str) -> Result<(String, bool, Option<bool>), Refusal> {
    let node = match field(payload, field_name) {
        Value::Array(names) => match names.as_slice() {
            [name] => name,
            _ => {
                return Err(refused(
                    "drop",
                    "no rule converts a DROP of other than one name".to_owned(),
                ));
            }
        },
        name => name,
    };
    let (name, schema) = named(understood(node, "table", &["name", "schema"])?)?;
    Ok((name, flag(payload, "if_exists"), schema))
}

/// `DROP TABLE [IF EXISTS] name` and its indexes; a table a view reads, which SQLite keeps the view of and DuckDB too until it is read, is refused, and so is a missing name without `IF EXISTS`.
pub(crate) fn drop_table(
    payload: &Value,
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let drop = understood(payload, "drop_table", &["names", "if_exists"])?;
    let (name, if_exists, schema) = dropped(drop, "names")?;
    let _rule = log.rule(DEFINITION_RULE);
    catalog.drop_relation((&name, schema), (false, if_exists))?;
    let guard = match if_exists {
        true => " IF EXISTS",
        false => "",
    };
    Ok(format!("DROP TABLE{guard} {}", quoted(&name)))
}

/// `DROP VIEW [IF EXISTS] name`; a view another view reads is refused.
pub(crate) fn drop_view(
    payload: &Value,
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let drop = understood(payload, "drop_view", &["name", "if_exists"])?;
    let (name, if_exists, schema) = dropped(drop, "name")?;
    let _rule = log.rule(DEFINITION_RULE);
    catalog.drop_relation((&name, schema), (true, if_exists))?;
    let guard = match if_exists {
        true => " IF EXISTS",
        false => "",
    };
    Ok(format!("DROP VIEW{guard} {}", quoted(&name)))
}

/// `DROP INDEX [IF EXISTS] name`.
pub(crate) fn drop_index(
    payload: &Value,
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let drop = understood(payload, "drop_index", &["name", "if_exists"])?;
    let (name, if_exists, schema) = dropped(drop, "name")?;
    if schema.is_some() {
        return Err(refused(
            "drop_index",
            "no rule converts an index name with a schema".to_owned(),
        ));
    }
    let _rule = log.rule(DEFINITION_RULE);
    let exists = catalog
        .indexes
        .iter()
        .any(|index| index.name.eq_ignore_ascii_case(&name));
    match (exists, if_exists && catalog.relation(&name).is_none()) {
        (true, _) => catalog
            .indexes
            .retain(|index| !index.name.eq_ignore_ascii_case(&name)),
        (false, true) => {}
        (false, false) => {
            return Err(refused(
                "drop_index",
                format!("`{name}` is no index, which both engines refuse with errors of their own"),
            ));
        }
    }
    let guard = match if_exists {
        true => " IF EXISTS",
        false => "",
    };
    Ok(format!("DROP INDEX{guard} {}", quoted(&name)))
}

/// `ALTER TABLE name` with one action: `ADD [COLUMN]`, `DROP [COLUMN]`, `RENAME [COLUMN]`, `RENAME TO`, `ALTER [COLUMN] ... SET NOT NULL` or `DROP NOT NULL`, or `ADD CHECK` and `DROP CONSTRAINT`, which rebuild the table. A table a view reads is refused, as SQLite rewrites the view and DuckDB does not, and so is one with an index, which DuckDB will not alter.
pub(crate) fn alter_table(
    payload: &Value,
    source: &str,
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let alter = understood(payload, "alter_table", &["name", "actions"])?;
    let relation = named_table(
        understood(field(alter, "name"), "table", &["name", "schema"])?,
        catalog,
        "alter_table",
    )?
    .clone();
    let [action] = list(alter, "actions") else {
        return Err(refused(
            "alter_table",
            "no rule converts ALTER TABLE of other than one action".to_owned(),
        ));
    };
    let Some((kind, action)) = node_kind(action) else {
        return Err(refused(
            "alter_table",
            "the action is no single node".to_owned(),
        ));
    };
    catalog.unviewed(&relation.name, "alter_table")?;
    if !catalog.indexes_on(&relation.name).is_empty() {
        return Err(refused(
            "alter_table",
            format!(
                "`{}` has an index, which DuckDB refuses to alter the table under",
                relation.name
            ),
        ));
    }
    if let "AddConstraint" | "DropConstraint" = kind {
        return rebuilt((kind, action), &relation, (catalog, source), log);
    }
    let _rule = log.rule(DEFINITION_RULE);
    let table = quoted(&relation.name);
    let (sql, changed) = match kind {
        "AddColumn" => add_column(action, &relation, (catalog, source), log)?,
        "DropColumn" => {
            let action = understood(action, "alter_table", &["name", "column_keyword"])?;
            let column = altered_column(&relation, field(action, "name"))?;
            let keyed = catalog
                .keys(&relation)
                .iter()
                .any(|key| key.holds(&column.name));
            if keyed
                || relation.checked
                || relation.foreign
                || relation.generates()
                || relation.columns.len() == 1
            {
                return Err(refused(
                    "alter_table",
                    format!(
                        "no rule converts dropping `{}` from a table with a key on it, a CHECK, a foreign key, a generated column or no other column, which the engines refuse alike or not",
                        column.name
                    ),
                ));
            }
            let mut changed = relation.clone();
            changed
                .columns
                .retain(|kept| !kept.name.eq_ignore_ascii_case(&column.name));
            (
                format!("ALTER TABLE {table} DROP COLUMN {}", quoted(&column.name)),
                changed,
            )
        }
        "RenameColumn" => {
            let action = understood(action, "alter_table", &["old_name", "new_name"])?;
            let column = altered_column(&relation, field(action, "old_name"))?;
            let new_name = identifier(field(action, "new_name"))?;
            if relation.column(&new_name).is_some() {
                return Err(refused(
                    "alter_table",
                    format!("`{new_name}` is already a column of `{}`", relation.name),
                ));
            }
            let mut changed = relation.clone();
            for renamed in &mut changed.columns {
                if renamed.name.eq_ignore_ascii_case(&column.name) {
                    renamed.name.clone_from(&new_name);
                }
            }
            for key in &mut changed.keys {
                for renamed in &mut key.columns {
                    if renamed.eq_ignore_ascii_case(&column.name) {
                        renamed.clone_from(&new_name);
                    }
                }
            }
            (
                format!(
                    "ALTER TABLE {table} RENAME COLUMN {} TO {}",
                    quoted(&column.name),
                    quoted(&new_name)
                ),
                changed,
            )
        }
        "RenameTable" => {
            let action = understood(action, "alter_table", &["name"])?;
            let new_name = identifier(field(action, "name"))?;
            if catalog.taken(&new_name) {
                return Err(refused(
                    "alter_table",
                    format!("`{new_name}` is already defined"),
                ));
            }
            let changed = Relation {
                name: new_name.clone(),
                ..relation.clone()
            };
            (
                format!("ALTER TABLE {table} RENAME TO {}", quoted(&new_name)),
                changed,
            )
        }
        "AlterColumn" => {
            let action = understood(action, "alter_table", &["name", "action", "column_keyword"])?;
            let column = altered_column(&relation, field(action, "name"))?;
            let primary = relation
                .keys
                .iter()
                .any(|key| key.primary && key.holds(&column.name));
            let (not_null, words) = match field(action, "action").as_str() {
                Some("SetNotNull") if !column.nulls && !column.generated => (true, "SET NOT NULL"),
                Some("DropNotNull") if !primary && !column.generated => (false, "DROP NOT NULL"),
                _ => {
                    return Err(refused(
                        "alter_table",
                        format!(
                            "no rule converts this change to `{}`: SET NOT NULL where a row may hold NULL, which SQLite refuses with a bare constraint error, or a primary key or generated column",
                            column.name
                        ),
                    ));
                }
            };
            let mut changed = relation.clone();
            for altered in &mut changed.columns {
                if altered.name.eq_ignore_ascii_case(&column.name) {
                    altered.not_null = not_null;
                }
            }
            (
                format!(
                    "ALTER TABLE {table} ALTER COLUMN {} {words}",
                    quoted(&column.name)
                ),
                changed,
            )
        }
        other => {
            return Err(refused(
                "alter_table",
                format!("no rule converts the ALTER TABLE action {other}"),
            ));
        }
    };
    if let Some(stored) = catalog.relation_mut(&relation.name) {
        *stored = Relation {
            definition: None,
            ..changed
        };
    }
    Ok(sql)
}

/// `ADD [CONSTRAINT name] CHECK (condition)` and `DROP CONSTRAINT name` of a CHECK, which DuckDB lacks: the table rebuilt from its definition with the CHECK added or dropped, its rows copied. `ADD CHECK` first raises where a row breaks the condition, before anything changes, as SQLite does; whether it did is unknown, so the table's definition is too after it. A temporary table, one with a generated or collated column or without a definition, and a name naming no one CHECK, which SQLite refuses with errors of its own, are refused.
fn rebuilt(
    (kind, action): (&str, &Value),
    relation: &Relation,
    (catalog, source): (&mut Catalog, &str),
    log: &ProvenanceLog,
) -> Result<String, Refusal> {
    let rebuilt_name = format!("{}{REBUILT_SUFFIX}", relation.name);
    let definition = relation.definition.clone().filter(|_| {
        !relation.temporary
            && !relation.generates()
            && !relation.collates()
            && !catalog.taken(&rebuilt_name)
    });
    let Some(mut definition) = definition else {
        return Err(refused(
            "alter_table",
            format!(
                "no rule rebuilds `{}`: a temporary table, one with a generated or collated column, or one whose definition a query, another ALTER TABLE or an ADD CHECK that may have failed gave",
                relation.name
            ),
        ));
    };
    let _rule = log.rule(DEFINITION_RULE);
    let table = quoted(&relation.name);
    let mut statements: Vec<String> = Vec::new();
    let settled = match (kind, node_kind(action)) {
        ("AddConstraint", Some(("Check", check))) => {
            let (name, condition) = table_check(check)?;
            let scope = catalog.row_scope(relation, &relation.name, source);
            let sql = check_sql(condition, Site { log, scope: &scope })?;
            catalog.constrained("alter_table", log)?;
            statements.push(format!(
                "SELECT error({}) FROM {table} WHERE NOT ({sql})",
                text_sql(&format!("{CONSTRAINT_REJECTED}: {CHECK_REJECTED_ERROR}"))
            ));
            definition.checks.push(Check {
                name,
                column: None,
                sql,
            });
            false
        }
        ("DropConstraint", _) => {
            let action = understood(action, "alter_table", &["name", "if_exists"])?;
            let name = identifier(field(action, "name"))?;
            let named: Vec<usize> = definition
                .checks
                .iter()
                .enumerate()
                .filter(|(_, check)| {
                    check
                        .name
                        .as_ref()
                        .is_some_and(|named| named.eq_ignore_ascii_case(&name))
                })
                .map(|(index, _)| index)
                .collect();
            let [at] = named.as_slice() else {
                return Err(refused(
                    "alter_table",
                    format!(
                        "`{name}` names no one CHECK of `{}`; SQLite refuses dropping another constraint or an unknown one with errors of its own",
                        relation.name
                    ),
                ));
            };
            definition.checks.remove(*at);
            true
        }
        _ => {
            return Err(refused(
                "alter_table",
                "no rule converts adding a constraint other than CHECK".to_owned(),
            ));
        }
    };
    let rebuilt = quoted(&rebuilt_name);
    statements.extend([
        format!("CREATE TABLE {rebuilt} {}", definition.body()),
        format!("INSERT INTO {rebuilt} SELECT * FROM {table}"),
        format!("DROP TABLE {table}"),
        format!("ALTER TABLE {rebuilt} RENAME TO {table}"),
    ]);
    if let Some(stored) = catalog.relation_mut(&relation.name) {
        stored.checked = !definition.checks.is_empty() || !settled;
        stored.definition = settled.then_some(definition);
    }
    Ok(statements.join("; "))
}

/// The column of `relation` an action names.
fn altered_column(relation: &Relation, name: &Value) -> Result<Column, Refusal> {
    let name = identifier(name)?;
    relation.column(&name).cloned().ok_or_else(|| {
        refused(
            "alter_table",
            format!("`{name}` is no column of `{}`", relation.name),
        )
    })
}

/// `ADD [COLUMN] name type [DEFAULT literal]`: the existing rows take the default; a key, NOT NULL, CHECK or generated column added is refused.
fn add_column(
    action: &Value,
    relation: &Relation,
    (catalog, source): (&Catalog, &str),
    log: &ProvenanceLog,
) -> Result<(String, Relation), Refusal> {
    let action = understood(action, "alter_table", &["column", "column_keyword"])?;
    let column = understood(
        field(action, "column"),
        "column_def",
        &["name", "data_type", "constraint_order", "default"],
    )?;
    let name = identifier(field(column, "name"))?;
    if relation.column(&name).is_some() {
        return Err(refused(
            "alter_table",
            format!("`{name}` is already a column of `{}`", relation.name),
        ));
    }
    let affinity = column_affinity(field(column, "data_type"), &name)?;
    let constraints: Vec<&str> = list(column, "constraint_order")
        .iter()
        .filter_map(Value::as_str)
        .collect();
    if !constraints
        .iter()
        .all(|constraint| matches!(*constraint, "Default"))
    {
        return Err(refused(
            "alter_table",
            format!("no rule converts ADD COLUMN `{name}` with constraints other than DEFAULT"),
        ));
    }
    let default = match field(column, "default") {
        Value::Null => None,
        node => folded_default(node, (affinity, &name), (catalog, source), log)?,
    };
    let mut sql = format!(
        "ALTER TABLE {} ADD COLUMN {} {}",
        quoted(&relation.name),
        quoted(&name),
        affinity.duckdb_name()
    );
    if let Some(default) = &default {
        sql.push_str(&format!(" DEFAULT {}", literal_sql(default)));
    }
    let mut changed = relation.clone();
    changed.columns.push(Column {
        nulls: default.is_none(),
        default,
        ..Column::of(name, affinity, affinity)
    });
    Ok((sql, changed))
}
