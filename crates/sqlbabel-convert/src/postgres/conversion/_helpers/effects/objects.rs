//! Tables, views, schemas, sequences and indexes an effect case creates, alters and drops.

use serde_json::{Value, json};
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::{Refusal, RefusalCategory};
use sqlbabel_semantics::postgres::profile::main::postgres_builtin_function::postgres_builtin_function;

use crate::postgres::conversion::_helpers::effects::catalog::{
    Catalog, Index, Relation, assignable, column_type, keyword_tuple, literal_text, object_name,
    row_site, written_name, written_object,
};
use crate::postgres::conversion::_helpers::effects::collations::{
    alter_collation, create_collation, drop_collation,
};
use crate::postgres::conversion::_helpers::effects::domains::{
    alter_domain, create_domain, domain_base, drop_domain,
};
use crate::postgres::conversion::_helpers::effects::range_types::{
    created_subtype, multirange_name,
};
use crate::postgres::conversion::_helpers::effects::relocations::relocate;
use crate::postgres::conversion::_helpers::effects::routines::{
    alter_routine, drop_routine, kept_aliases,
};
use crate::postgres::conversion::_helpers::effects::sequences::advancing_view;
use crate::postgres::conversion::_helpers::effects::session::skipped;
use crate::postgres::conversion::_helpers::effects::type_alterations::alter_type;
use crate::postgres::conversion::_helpers::effects::typed_tables::{create_typed, untyped_tables};
use crate::postgres::conversion::_helpers::expressions::dispatch::expression;
use crate::postgres::conversion::_helpers::expressions::literals::quoted_text;
use crate::postgres::conversion::_helpers::queries::query::block;
use crate::postgres::conversion::_helpers::support::scope::{Columns, Scope};
use crate::postgres::conversion::_helpers::support::tree::{
    Payload, digits_value, field, flag, identifier, list, node_kind, of_statement, outside, quoted,
    refused, understood,
};
use crate::postgres::conversion::_helpers::support::typing::{CastTarget, cast_target};
use crate::postgres::conversion::constants::{
    BTREE_METHOD, COLLATION_KIND, COMPOSITE_ATTRIBUTES, CONSTRAINT_RULE, CUSTOM_TYPE, DDL_RULE,
    DOMAIN_KIND, DROP_COLLATION_SYNTAX, DROP_DOMAIN_SYNTAX, DROPPED_KINDS, INDEX_KIND,
    MATERIALIZED_KIND, MAX_NAME_BYTES, NOT_NULL, PRIMARY_KEY, PUBLIC_SCHEMA, ROUTINE_KINDS,
    ROW_SECURITY_OFF, SCHEMA_KIND, SEQUENCE_KIND, SERIAL_RULE, TYPE_KIND, UNIQUE_KEY, USING_INDEX,
    VIEW_KIND, WIDENED_TYPES,
};
use crate::postgres::conversion::models::{PostgresType, Subtype};

/// `CREATE TABLE` with column definitions, or `CREATE TABLE ... AS` a query.
pub(crate) fn create_table(
    payload: &Value,
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let table = understood(
        payload,
        "create_table",
        &[
            "name",
            "columns",
            "as_select",
            "if_not_exists",
            "properties",
        ],
    )?;
    let _rule = log.rule(DDL_RULE);
    let name = object_name(field(table, "name"))?;
    let name = match &catalog.search_path {
        None => name,
        Some(path) => {
            if !field(table, "as_select").is_null()
                || !catalog.types.is_empty()
                || !catalog.composites.is_empty()
            {
                return Err(refused(
                    "create_table",
                    "no rule converts CREATE TABLE AS, or a table in a script that created a type, under a changed search path, which PostgreSQL resolves their names by".to_owned(),
                ));
            }
            match (path.first().map(String::as_str), name.contains('.')) {
                (Some(PUBLIC_SCHEMA), _) | (_, true) => name,
                (Some(schema), false) => format!("{schema}.{name}"),
                (None, false) => {
                    return Err(refused(
                        "create_table",
                        "PostgreSQL has no schema to create the table in under an empty search path".to_owned(),
                    ));
                }
            }
        }
    };
    if !list(table, "properties").is_empty() {
        let (sql, relation) = create_typed(&name, table, catalog)?;
        catalog.add(relation)?;
        return Ok(sql);
    }
    let if_not_exists = match flag(table, "if_not_exists") {
        true => "IF NOT EXISTS ",
        false => "",
    };
    if !field(table, "as_select").is_null() {
        if !if_not_exists.is_empty() {
            return Err(refused(
                "create_table",
                "no rule converts CREATE TABLE IF NOT EXISTS ... AS".to_owned(),
            ));
        }
        let (sql, columns) = query(field(table, "as_select"), (catalog, log))?;
        catalog.add(Relation {
            name: name.clone(),
            columns,
            view: false,
            serials: Vec::new(),
            commented: false,
            ..Relation::default()
        })?;
        return Ok(format!("CREATE TABLE {} AS {sql}", written_name(&name)));
    }
    let mut columns: Columns = Vec::new();
    let mut serials: Vec<(String, String)> = Vec::new();
    let mut written: Vec<String> = Vec::new();
    let mut constrained: Vec<(bool, Vec<String>)> = Vec::new();
    let mut not_null: Vec<String> = Vec::new();
    let mut defined = false;
    for column in list(table, "columns") {
        let sequences = catalog.serial_sequences.len();
        let (definition, (column_name, data_type), constraints) =
            column_definition(column, (&name, true), (catalog, log))?;
        defined |= definition != format!("{} {}", quoted(&column_name), data_type.duckdb_name());
        if catalog.serial_sequences.len() > sequences
            && let Some(sequence) = catalog.serial_sequences.last()
        {
            serials.push((column_name.clone(), sequence.clone()));
        }
        for constraint in constraints {
            if constraint != UNIQUE_KEY {
                not_null.push(column_name.clone());
            }
            if constraint != NOT_NULL {
                constrained.push((constraint == PRIMARY_KEY, vec![column_name.clone()]));
            }
        }
        written.push(definition);
        columns.push((column_name, data_type));
    }
    let distinct: std::collections::BTreeSet<&String> =
        columns.iter().map(|(column, _)| column).collect();
    let repeated = distinct.len() < columns.len();
    let keys = written
        .iter()
        .filter(|definition| definition.contains(PRIMARY_KEY))
        .count();
    if !serials.is_empty() && catalog.search_path.is_some() {
        return Err(refused(
            "create_table",
            "no rule converts a serial column under a changed search path, which PostgreSQL resolves its sequence by".to_owned(),
        ));
    }
    if !serials.is_empty()
        && (!if_not_exists.is_empty()
            || repeated
            || keys > 1
            || catalog
                .relations
                .iter()
                .any(|relation| relation.name == name))
    {
        return Err(refused(
            "create_table",
            "DuckDB creates a serial column's sequence even where the table exists or the definition fails, which PostgreSQL then skips or rolls back"
                .to_owned(),
        ));
    }
    if columns.is_empty() {
        return Err(refused(
            "create_table",
            "DuckDB keeps no table without columns".to_owned(),
        ));
    }
    catalog.add(Relation {
        name: name.clone(),
        columns,
        view: false,
        serials,
        keys: constrained,
        not_null,
        defined,
        ..Relation::default()
    })?;
    Ok(format!(
        "CREATE TABLE {if_not_exists}{} ({})",
        written_name(&name),
        written.join(", ")
    ))
}

/// `CREATE [OR REPLACE] VIEW name AS` a query; a replacement must start with the view's columns, which PostgreSQL requires and DuckDB does not.
pub(crate) fn create_view(
    payload: &Value,
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let view = understood(
        payload,
        "create_view",
        &[
            "name",
            "query",
            "security_sql_style",
            "or_replace",
            "materialized",
        ],
    )?;
    let _rule = log.rule(DDL_RULE);
    let name = object_name(field(view, "name"))?;
    let (sql, columns) = query(field(view, "query"), (catalog, log))?;
    if flag(view, "materialized") {
        catalog.add(Relation {
            name: name.clone(),
            columns,
            materialized: Some(sql.clone()),
            ..Relation::default()
        })?;
        catalog.materialized_views = true;
        return Ok(format!("CREATE TABLE {} AS {sql}", written_name(&name)));
    }
    let or_replace = flag(view, "or_replace");
    if or_replace && let Ok(existing) = catalog.relation(&name) {
        if !existing.view || !columns.starts_with(&existing.columns) {
            return Err(refused(
                "create_view",
                "CREATE OR REPLACE VIEW changes the view's columns, which PostgreSQL refuses and DuckDB allows"
                    .to_owned(),
            ));
        }
        if existing.commented {
            return Err(refused(
                "create_view",
                "CREATE OR REPLACE VIEW of a view holding a comment, which DuckDB's new view drops and PostgreSQL's keeps"
                    .to_owned(),
            ));
        }
        catalog.relations.retain(|relation| relation.name != name);
    }
    let advancing = advancing_view(field(view, "query"), catalog);
    catalog.add(Relation {
        name: name.clone(),
        columns,
        view: true,
        advancing,
        query: Some(sql.clone()),
        ..Relation::default()
    })?;
    let replace = match or_replace {
        true => "OR REPLACE ",
        false => "",
    };
    Ok(format!(
        "CREATE {replace}VIEW {} AS {sql}",
        written_name(&name)
    ))
}

/// A query over the case's relations as DuckDB SQL and its columns, each named.
pub(crate) fn query(
    node: &Value,
    (catalog, log): (&Catalog, &ProvenanceLog),
) -> Result<(String, Columns), Refusal> {
    let Some(("select", select)) = node_kind(node) else {
        return Err(refused("query", "no rule converts this query".to_owned()));
    };
    block(select, log, (&catalog.visible(), &catalog.routines), false)
}

/// A statement's own query as DuckDB SQL, its result columns written as a query case's are, since an effect case compares the rows it returns as the recording read them.
pub(crate) fn returned_query(
    node: &Value,
    (catalog, log): (&Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let Some(("select", select)) = node_kind(node) else {
        return Err(refused("query", "no rule converts this query".to_owned()));
    };
    block(select, log, (&catalog.visible(), &catalog.routines), true).map(|(sql, _)| sql)
}

/// A column definition as DuckDB SQL, the column's name and type, and the `NOT NULL`, `PRIMARY KEY` and `UNIQUE` constraints it declares.
type ColumnDefinition = (String, (String, PostgresType), Vec<String>);

/// One column definition as DuckDB SQL, the column, and the constraints it declares: its type, `NOT NULL`, `NULL`, `PRIMARY KEY`, `UNIQUE` and a constant `DEFAULT`; constraints only in `CREATE TABLE`.
fn column_definition(
    node: &Value,
    (table, constraints): (&str, bool),
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<ColumnDefinition, Refusal> {
    let node = match node_kind(node) {
        Some(("column_def", payload)) => payload,
        _ => node,
    };
    let column = understood(node, "column_def", &["name", "data_type", "options"])?;
    let name = identifier(field(column, "name"))?;
    let (data_type, serial) = match domain_base(field(column, "data_type"), catalog) {
        Some(index) => {
            catalog.domains[index].used = true;
            (catalog.domains[index].base, false)
        }
        None => column_type(field(column, "data_type"))?,
    };
    let mut parts: Vec<String> = vec![quoted(&name), data_type.duckdb_name()];
    let mut declared: Vec<String> = Vec::new();
    if serial {
        if !constraints {
            return Err(refused(
                "serial",
                "a serial added to a filled table numbers its rows in an order no rule fixes"
                    .to_owned(),
            ));
        }
        let _rule = log.rule(SERIAL_RULE);
        let sequence = format!("{}_{name}_seq", table.rsplit('.').next().unwrap_or(table));
        if catalog
            .relations
            .iter()
            .any(|relation| names_sequence(relation, &sequence))
        {
            return Err(refused(
                "serial",
                format!(
                    "a relation or a serial's sequence is already named `{sequence}`, so PostgreSQL names the serial's sequence otherwise and DuckDB does not"
                ),
            ));
        }
        parts.push(format!("NOT NULL DEFAULT nextval('{sequence}')"));
        catalog.serial_sequences.push(sequence);
    }
    for option in list(column, "options") {
        let (keyword, rest) = keyword_tuple(option)?;
        let written = match (keyword.as_str(), rest) {
            ("DEFAULT", [value]) if !serial => constant_default(value, data_type, log)?,
            ("NULL", []) => "NULL".to_owned(),
            (keyword @ ("NOT NULL" | "PRIMARY KEY" | "UNIQUE"), []) if constraints => {
                declared.push(keyword.to_owned());
                keyword.to_owned()
            }
            (keyword, _) => {
                return Err(refused(
                    "column_def",
                    format!("no rule converts the column option {keyword} here"),
                ));
            }
        };
        parts.push(written);
    }
    Ok((parts.join(" "), (name, data_type), declared))
}

/// `DEFAULT` a constant stored as written; a default PostgreSQL evaluates per row is refused.
fn constant_default(
    value: &Value,
    data_type: PostgresType,
    log: &ProvenanceLog,
) -> Result<String, Refusal> {
    let scope = Scope::default();
    let value = expression(value, row_site(&scope, log))?;
    if value.literal.is_none() && value.data_type != PostgresType::Null {
        return Err(refused(
            "default",
            "a default other than a constant may be volatile, and PostgreSQL evaluates it per row"
                .to_owned(),
        ));
    }
    assignable(&value, data_type)?;
    Ok(format!("DEFAULT {}", value.sql))
}

/// `ALTER TABLE` or `ALTER VIEW`: rename it, or one column change.
pub(crate) fn alter(
    payload: &Value,
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let alter = understood(
        payload,
        "alter_object",
        &["kind", "name", "action", "operands"],
    )?;
    let _rule = log.rule(DDL_RULE);
    let kind = field(alter, "kind").as_str().unwrap_or_default();
    if ROUTINE_KINDS.contains(&kind) {
        let (sql, (index, routine)) = alter_routine(alter, catalog)?;
        catalog.aliases = kept_aliases((&catalog.routines[index].name, &routine.name), catalog);
        catalog.routines[index] = routine;
        return Ok(sql);
    }
    let name = object_name(field(alter, "name"))?;
    if kind == COLLATION_KIND {
        let (sql, collations) = alter_collation(&name, alter, catalog)?;
        catalog.collations = collations;
        return Ok(sql);
    }
    if kind == DOMAIN_KIND {
        let (sql, domains) = alter_domain(&name, alter, catalog)?;
        catalog.domains = domains;
        return Ok(sql);
    }
    if kind == TYPE_KIND {
        let (sql, (types, composites)) = alter_type(&name, alter, catalog)?;
        catalog.types = types;
        catalog.composites = composites;
        return Ok(sql);
    }
    if let Some((sql, changed)) = relocate((kind, &name), alter, catalog)? {
        *catalog = changed;
        return Ok(sql);
    }
    let view = match kind {
        "TABLE" | MATERIALIZED_KIND => false,
        "VIEW" => true,
        kind => {
            return Err(refused(
                "alter_object",
                format!("no rule converts ALTER {kind}"),
            ));
        }
    };
    let materialized = kind == MATERIALIZED_KIND;
    let relation = catalog.relation(&name)?;
    if relation.view != view || relation.materialized.is_some() != materialized {
        return Err(refused(
            "alter_object",
            format!("`{name}` is no {}", kind.to_ascii_lowercase()),
        ));
    }
    let head = format!(
        "ALTER {} {}",
        [kind, "TABLE"][usize::from(materialized)],
        written_name(&name)
    );
    let operands = list(alter, "operands");
    if matches!(
        field(alter, "action").as_str(),
        Some("RENAME" | "RENAME COLUMN")
    ) {
        catalog.unviewed(
            &name,
            "a view may read the relation, which follows a rename in PostgreSQL and breaks in DuckDB",
        )?;
    }
    match (field(alter, "action").as_str(), operands) {
        (Some("RENAME"), [new]) => {
            let new = identifier(node_kind(new).map_or(new, |(_, payload)| payload))?;
            let renamed = match name.rsplit_once('.') {
                Some((schema, _)) => format!("{schema}.{new}"),
                None => new.clone(),
            };
            catalog.untyped(&renamed)?;
            catalog.unindexed(&name, None)?;
            for index in catalog
                .indexes
                .iter_mut()
                .filter(|index| index.table == name)
            {
                index.table.clone_from(&renamed);
            }
            catalog.relation_mut(&name)?.name = renamed;
            Ok(format!("{head} RENAME TO {}", quoted(&new)))
        }
        (Some("RENAME COLUMN"), [old, new]) if !view => {
            let old = identifier(node_kind(old).map_or(old, |(_, payload)| payload))?;
            let new = identifier(node_kind(new).map_or(new, |(_, payload)| payload))?;
            catalog.unindexed(&name, None)?;
            for key in catalog
                .indexes
                .iter_mut()
                .filter(|index| index.table == name)
                .flat_map(|index| &mut index.keys)
                .filter(|key| **key == old)
            {
                key.clone_from(&new);
            }
            let relation = catalog.relation_mut(&name)?;
            let column = relation
                .columns
                .iter_mut()
                .find(|(column, _)| *column == old)
                .ok_or_else(|| refused("column", format!("`{old}` is no column of `{name}`")))?;
            column.0 = new.clone();
            let named = relation
                .serials
                .iter_mut()
                .map(|(column, _)| column)
                .chain(&mut relation.not_null)
                .chain(relation.keys.iter_mut().flat_map(|(_, keys)| keys));
            for column in named.filter(|column| **column == old) {
                *column = new.clone();
            }
            Ok(format!(
                "{head} RENAME COLUMN {} TO {}",
                quoted(&old),
                quoted(&new)
            ))
        }
        (None, [operand]) if !view && !materialized => {
            if let Ok((ROW_SECURITY_OFF, [])) = keyword_tuple(operand)
                .as_ref()
                .map(|(keyword, rest)| (keyword.as_str(), *rest))
            {
                catalog.relation(&name)?;
                return Ok(skipped(&format!("ALTER TABLE {ROW_SECURITY_OFF}")));
            }
            if let Ok(("ADD", [constraint])) = keyword_tuple(operand)
                .as_ref()
                .map(|(keyword, rest)| (keyword.as_str(), *rest))
            {
                let (sql, relation, indexes) = add_constraint(constraint, (&name, &head), catalog)?;
                drop(log.rule(CONSTRAINT_RULE));
                *catalog.relation_mut(&name)? = relation;
                catalog.indexes = indexes;
                return Ok(sql);
            }
            let change = column_change(operand, &name, (catalog, log))?;
            Ok(format!("{head} {change}"))
        }
        _ => Err(refused(
            "alter_object",
            format!("no rule converts this ALTER {kind}"),
        )),
    }
}

/// `ADD [CONSTRAINT name] UNIQUE | PRIMARY KEY (columns)`, or the same `USING INDEX` a unique index on the table: DuckDB alters no table an index depends on, so the index is dropped, the constraint added on its columns, and the index created again under the name PostgreSQL leaves it, the constraint's where one is given. CHECK and FOREIGN KEY are refused with DuckDB's reason. Also the table and the indexes after it.
fn add_constraint(
    constraint: &Value,
    (name, head): (&str, &str),
    catalog: &Catalog,
) -> Result<(String, Relation, Vec<Index>), Refusal> {
    let Some(("tuple", tuple)) = node_kind(constraint) else {
        return Err(refused(
            "alter_table",
            "no rule reads this constraint".to_owned(),
        ));
    };
    let mut parts = list(understood(tuple, "tuple", &["expressions"])?, "expressions").iter();
    let mut part = parts.next();
    let mut named: Option<String> = None;
    if part.and_then(word) == Some("CONSTRAINT") {
        let written = parts.next().unwrap_or(&Value::Null);
        named = Some(identifier(
            node_kind(written).map_or(written, |(_, payload)| payload),
        )?);
        part = parts.next();
    }
    let primary = match part.and_then(word) {
        Some("UNIQUE") => false,
        Some("PRIMARY KEY") => true,
        Some(kind @ ("CHECK" | "FOREIGN KEY")) => {
            return Err(refused(
                "alter_table",
                format!(
                    "DuckDB adds no {kind} constraint with ALTER TABLE (\"No support for adding {} constraints with ALTER TABLE\")",
                    kind.replace(' ', "_")
                ),
            ));
        }
        _ => {
            return Err(refused(
                "alter_table",
                "no rule converts this ALTER TABLE ... ADD constraint".to_owned(),
            ));
        }
    };
    let columns = &catalog.relation(name)?.columns;
    let mut keys: Vec<String> = Vec::new();
    let mut using: Option<Index> = None;
    for part in parts {
        let used = match keyword_tuple(part) {
            Ok((keyword, [index])) if keyword.as_str() == USING_INDEX => Some(index),
            Ok(_) | Err(_) => None,
        };
        let open = keys.is_empty() && using.is_none();
        match (word(part), used, node_kind(part)) {
            (Some("NOT DEFERRABLE" | "INITIALLY IMMEDIATE"), _, _) => {}
            (None, Some(index), _) if open => {
                let index = identifier(node_kind(index).map_or(index, |(_, payload)| payload))?;
                using = Some(used_index(&index, (name, primary), catalog)?);
            }
            (None, None, Some(("tuple", written))) if open => {
                for column in list(
                    understood(written, "tuple", &["expressions"])?,
                    "expressions",
                ) {
                    let column =
                        identifier(node_kind(column).map_or(column, |(_, payload)| payload))?;
                    if keys.contains(&column) || !columns.iter().any(|(known, _)| *known == column)
                    {
                        return Err(refused(
                            "alter_table",
                            format!(
                                "`{column}` is repeated or no column of `{name}`, which PostgreSQL refuses with another error"
                            ),
                        ));
                    }
                    keys.push(column);
                }
            }
            _ => {
                return Err(refused(
                    "alter_table",
                    "no rule converts this constraint's NULLS, INCLUDE, WITH, tablespace, WITHOUT OVERLAPS or deferral clause"
                        .to_owned(),
                ));
            }
        }
    }
    if let Some(index) = &using {
        keys.clone_from(&index.keys);
    }
    if keys.is_empty() {
        return Err(refused(
            "alter_table",
            "the constraint names no column".to_owned(),
        ));
    }
    catalog.unindexed(name, using.as_ref().map(|index| index.name.as_str()))?;
    let mut relation = catalog.relation(name)?.clone();
    if relation
        .keys
        .iter()
        .any(|(was_primary, known)| (primary && *was_primary) || (!primary && *known == keys))
    {
        return Err(refused(
            "alter_table",
            "the table already holds this constraint or a primary key, which PostgreSQL and DuckDB refuse with other errors or PostgreSQL adds again"
                .to_owned(),
        ));
    }
    relation.keys.push((primary, keys.clone()));
    if primary {
        for key in &keys {
            if !relation.not_null.contains(key) {
                relation.not_null.push(key.clone());
            }
        }
    }
    let index_name = named.unwrap_or_else(|| match (&using, primary) {
        (Some(index), _) => index.name.clone(),
        (None, true) => format!("{}_pkey", unqualified(name)),
        (None, false) => format!("{}_{}_key", unqualified(name), keys.join("_")),
    });
    let taken = catalog.indexes.iter().any(|index| {
        index.name == index_name && using.as_ref().is_none_or(|used| used.name != index.name)
    });
    if taken || catalog.holds_relation(&index_name) || index_name.len() > MAX_NAME_BYTES {
        return Err(refused(
            "alter_table",
            format!(
                "PostgreSQL names the constraint's index `{index_name}`, which another relation holds or which is over long, and DuckDB names it otherwise"
            ),
        ));
    }
    let mut indexes = catalog.indexes.clone();
    indexes.retain(|index| using.as_ref().is_none_or(|used| used.name != index.name));
    indexes.push(Index {
        name: index_name.clone(),
        table: name.to_owned(),
        keys: keys.clone(),
        unique: true,
        constraint: true,
        held: using.is_some(),
    });
    let added = format!(
        "{head} ADD {} ({})",
        [UNIQUE_KEY, PRIMARY_KEY][usize::from(primary)],
        key_list(&keys)
    );
    let sql = match using {
        Some(index) => format!(
            "DROP INDEX {}; {added}; CREATE UNIQUE INDEX {} ON {} ({})",
            written_name(&index.name),
            quoted(&index_name),
            written_name(name),
            key_list(&keys)
        ),
        None => added,
    };
    Ok((sql, relation, indexes))
}

/// The unique index `index` on table `name` a constraint takes over, refused where PostgreSQL refuses it or DuckDB could fail after dropping it.
fn used_index(
    index: &str,
    (name, primary): (&str, bool),
    catalog: &Catalog,
) -> Result<Index, Refusal> {
    let Some(found) = catalog.indexes.iter().find(|known| known.name == index) else {
        return Err(refused(
            "alter_table",
            format!("this script doesn't define index `{index}`"),
        ));
    };
    if found.table != name || !found.unique || found.constraint || name.contains('.') {
        return Err(refused(
            "alter_table",
            "the index is on another table, not unique or already a constraint's, which PostgreSQL refuses, or is in another schema".to_owned(),
        ));
    }
    let relation = catalog.relation(name)?;
    if primary && !found.keys.iter().all(|key| relation.not_null.contains(key)) {
        return Err(refused(
            "alter_table",
            "a key column may hold NULL, on which DuckDB fails after the index is dropped"
                .to_owned(),
        ));
    }
    Ok(found.clone())
}

/// A relation's name without its schema.
fn unqualified(name: &str) -> &str {
    name.rsplit('.').next().unwrap_or(name)
}

/// The keyword a `var` node holds.
fn word(node: &Value) -> Option<&str> {
    match node_kind(node) {
        Some(("var", var)) => var.get("this").and_then(Value::as_str),
        _ => None,
    }
}

/// Columns written as a DuckDB key list.
fn key_list(keys: &[String]) -> String {
    keys.iter()
        .map(|key| quoted(key))
        .collect::<Vec<_>>()
        .join(", ")
}

/// One `ADD COLUMN`, `DROP COLUMN` or `ALTER COLUMN` change to table `name`.
fn column_change(
    operand: &Value,
    name: &str,
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let (keyword, rest) = keyword_tuple(operand)?;
    match (keyword.as_str(), rest) {
        ("ADD COLUMN", [column]) => {
            let (definition, added, _) = column_definition(column, (name, false), (catalog, log))?;
            let relation = catalog.relation_mut(name)?;
            relation.defined |=
                definition != format!("{} {}", quoted(&added.0), added.1.duckdb_name());
            relation.columns.push(added);
            Ok(format!("ADD COLUMN {definition}"))
        }
        ("DROP COLUMN", [column]) => {
            catalog.unviewed(
                name,
                "a view may read the column, which PostgreSQL then refuses to drop and DuckDB drops",
            )?;
            let column = identifier(node_kind(column).map_or(column, |(_, payload)| payload))?;
            catalog.unindexed(name, None)?;
            let relation = catalog.relation_mut(name)?;
            if relation.keys.iter().any(|(_, keys)| keys.contains(&column)) {
                return Err(refused(
                    "drop_column",
                    "PostgreSQL drops the UNIQUE or PRIMARY KEY constraint on the column with it, which DuckDB refuses to do"
                        .to_owned(),
                ));
            }
            relation.not_null.retain(|known| *known != column);
            let Some(position) = relation
                .columns
                .iter()
                .position(|(existing, _)| *existing == column)
            else {
                return Err(refused(
                    "column",
                    format!("`{column}` is no column of `{name}`"),
                ));
            };
            if relation.serials.iter().any(|(serial, _)| *serial == column) {
                return Err(refused(
                    "drop_column",
                    "PostgreSQL drops the sequence a serial column owns, which DuckDB keeps"
                        .to_owned(),
                ));
            }
            if let [_] = relation.columns.as_slice() {
                return Err(refused(
                    "drop_column",
                    "PostgreSQL keeps a table without columns, DuckDB refuses to make one"
                        .to_owned(),
                ));
            }
            relation.columns.remove(position);
            Ok(format!("DROP COLUMN {}", quoted(&column)))
        }
        ("ALTER COLUMN", [column, change]) => {
            catalog.unviewed(
                name,
                "a view may read the column, which PostgreSQL then refuses to change and DuckDB changes",
            )?;
            let column = identifier(node_kind(column).map_or(column, |(_, payload)| payload))?;
            let (keyword, rest) = keyword_tuple(change)?;
            let keyed: Vec<bool> = catalog
                .relation(name)?
                .keys
                .iter()
                .filter(|(_, keys)| keys.contains(&column))
                .map(|(primary, _)| *primary)
                .collect();
            if !matches!(keyword.as_str(), "SET DEFAULT" | "DROP DEFAULT") {
                catalog.unindexed(name, None)?;
            }
            let relation = catalog.relation_mut(name)?;
            let entry = relation
                .columns
                .iter_mut()
                .find(|(existing, _)| *existing == column)
                .ok_or_else(|| refused("column", format!("`{column}` is no column of `{name}`")))?;
            relation.defined |= matches!(keyword.as_str(), "SET DEFAULT" | "SET NOT NULL");
            let written = match (keyword.as_str(), rest) {
                ("SET DEFAULT", [value]) => {
                    constant_default(value, entry.1, log)?.replacen("DEFAULT", "SET DEFAULT", 1)
                }
                ("DROP DEFAULT", []) => "DROP DEFAULT".to_owned(),
                ("SET NOT NULL", []) => "SET NOT NULL".to_owned(),
                ("DROP NOT NULL", []) if !keyed.contains(&true) => {
                    relation.not_null.retain(|known| *known != column);
                    "DROP NOT NULL".to_owned()
                }
                ("SET DATA TYPE", [data_type]) => {
                    let data_type = match node_kind(data_type) {
                        Some(("data_type", payload)) => payload,
                        _ => data_type,
                    };
                    let (to, _) = column_type(data_type)?;
                    if entry.1 != to && !keyed.is_empty() {
                        return Err(refused(
                            "alter_type",
                            "PostgreSQL changes the type of a UNIQUE or PRIMARY KEY column, which DuckDB refuses to do"
                                .to_owned(),
                        ));
                    }
                    if entry.1 != to && !WIDENED_TYPES.contains(&(entry.1, to)) {
                        return Err(refused(
                            "alter_type",
                            format!(
                                "changing a {} column to {} converts its values in ways no rule reproduces",
                                entry.1.name(),
                                to.name()
                            ),
                        ));
                    }
                    entry.1 = to;
                    format!("SET DATA TYPE {}", to.duckdb_name())
                }
                (keyword, _) => {
                    return Err(refused(
                        "alter_column",
                        format!("no rule converts ALTER COLUMN ... {keyword}"),
                    ));
                }
            };
            Ok(format!("ALTER COLUMN {} {written}", quoted(&column)))
        }
        (keyword, _) => Err(refused(
            "alter_table",
            format!("no rule converts ALTER TABLE ... {keyword}"),
        )),
    }
}

/// `CREATE SCHEMA`, `CREATE SEQUENCE` with a start and an increment, and `CREATE [UNIQUE] INDEX` on plain columns.
pub(crate) fn create_object(
    payload: &Value,
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    if payload.get("kind").and_then(Value::as_str) == Some(COLLATION_KIND) {
        let _rule = log.rule(DDL_RULE);
        let (sql, collation) = create_collation(payload, catalog)?;
        catalog.collations.extend(collation);
        return Ok(sql);
    }
    let object = understood(
        payload,
        "create_object",
        &[
            "kind",
            "name",
            "if_not_exists",
            "operands",
            "modifier",
            "source",
            "properties",
        ],
    )?;
    if !list(object, "properties").is_empty()
        && field(object, "source").as_str() != Some("AS RANGE")
    {
        return Err(refused(
            "create_object",
            "no rule handles `properties` set on create_object".to_owned(),
        ));
    }
    let source = field(object, "source").as_str();
    let _rule = log.rule(DDL_RULE);
    let if_not_exists = match flag(object, "if_not_exists") {
        true => "IF NOT EXISTS ",
        false => "",
    };
    let name = written_object(field(object, "name"))?;
    let operands = list(object, "operands");
    let modifier = field(object, "modifier").as_str();
    match (field(object, "kind").as_str(), modifier) {
        (Some("SCHEMA"), None) if operands.is_empty() => {
            let schema = object_name(field(object, "name"))?;
            if !catalog.schemas.contains(&schema) {
                catalog.schemas.push(schema);
            }
            Ok(format!("CREATE SCHEMA {if_not_exists}{name}"))
        }
        (Some("SEQUENCE"), None) => {
            let mut options: Vec<String> = Vec::new();
            for operand in operands {
                let (keyword, rest) = keyword_tuple(operand)?;
                let value = match rest {
                    [value] => whole_number(value)?,
                    _ => return Err(refused("sequence", format!("{keyword} takes one number"))),
                };
                options.push(match keyword.as_str() {
                    "START" => format!("START WITH {value}"),
                    "INCREMENT" => format!("INCREMENT BY {value}"),
                    keyword => {
                        return Err(refused(
                            "sequence",
                            format!("no rule converts the sequence option {keyword}"),
                        ));
                    }
                });
            }
            let options = options
                .iter()
                .map(|option| format!(" {option}"))
                .collect::<String>();
            let created = object_name(field(object, "name"))?;
            if !catalog.sequences.contains(&created) {
                catalog.sequences.push(created);
            }
            Ok(format!("CREATE SEQUENCE {if_not_exists}{name}{options}"))
        }
        (Some("TYPE"), None) if source == Some("AS ENUM") && if_not_exists.is_empty() => {
            let (sql, enum_type) = enum_type(field(object, "name"), operands, catalog)?;
            catalog.types.push(enum_type);
            Ok(sql)
        }
        (Some("TYPE"), None) if source == Some("AS RANGE") && if_not_exists.is_empty() => {
            let range = range_type(object, catalog)?;
            catalog.ranges.push(range);
            Ok(skipped("CREATE TYPE AS RANGE"))
        }
        (Some("TYPE"), None) if source == Some("AS") && if_not_exists.is_empty() => {
            let (sql, composite) = composite_type(field(object, "name"), operands, catalog)?;
            catalog.composites.push(composite);
            Ok(sql)
        }
        (Some(DOMAIN_KIND), None) if if_not_exists.is_empty() => {
            let (sql, domain) = create_domain(object, catalog)?;
            catalog.domains.push(domain);
            Ok(sql)
        }
        (Some("INDEX"), None | Some("UNIQUE")) => {
            let (table, keys) = index(operands, catalog)?;
            if let Ok(index) = object_name(field(object, "name"))
                && catalog
                    .indexes
                    .iter()
                    .any(|known| known.name == index && known.constraint)
            {
                return Err(refused(
                    "index",
                    format!(
                        "a constraint's index is named `{index}`, which PostgreSQL holds as a relation and DuckDB does not"
                    ),
                ));
            }
            let unique = modifier.map_or(String::new(), |unique| format!("{unique} "));
            let sql = format!(
                "CREATE {unique}INDEX {if_not_exists}{name} ON {} ({})",
                written_name(&table),
                key_list(&keys)
            );
            if let Ok(index) = object_name(field(object, "name"))
                && !catalog.indexes.iter().any(|known| known.name == index)
            {
                catalog.indexes.push(Index {
                    name: index,
                    table,
                    keys,
                    unique: modifier.is_some(),
                    constraint: false,
                    held: true,
                });
            }
            Ok(sql)
        }
        (kind, _) => Err(refused(
            "create_object",
            format!("no rule converts CREATE {}", kind.unwrap_or("this object")),
        )),
    }
}

/// `CREATE TYPE name AS ENUM (labels)` in `public`, its labels distinct and no longer than PostgreSQL's names; refused where PostgreSQL would raise, since DuckDB raises differently, and where a relation has the name, whose row type PostgreSQL already holds. Also the type the catalog gains: its name and labels in order.
fn enum_type(
    name: &Value,
    labels: &[Value],
    catalog: &Catalog,
) -> Result<(String, (String, Vec<String>)), Refusal> {
    let name = object_name(name)?;
    if name.contains('.') {
        return Err(refused(
            "create_object",
            "no rule converts a type outside the public schema".to_owned(),
        ));
    }
    unnamed_type(&name, catalog)?;
    let mut written: Vec<String> = Vec::new();
    let mut texts: Vec<String> = Vec::new();
    for label in labels {
        let Some(text) = literal_text(label) else {
            return Err(refused(
                "create_object",
                "an enum label is no string literal".to_owned(),
            ));
        };
        let quoted_label = quoted_text(text);
        if text.len() > MAX_NAME_BYTES || written.contains(&quoted_label) {
            return Err(refused(
                "create_object",
                "PostgreSQL refuses a repeated or overlong enum label with an error DuckDB does not give"
                    .to_owned(),
            ));
        }
        written.push(quoted_label);
        texts.push(text.to_owned());
    }
    let sql = format!(
        "CREATE TYPE {} AS ENUM ({})",
        written_name(&name),
        written.join(", ")
    );
    Ok((sql, (name, texts)))
}

/// `CREATE TYPE name AS RANGE (subtype = float8 | integer [, subtype_diff = ...])` in `public`: nothing runs on DuckDB, which holds the type's values as it holds the built-in ranges'. Refused where PostgreSQL resolves the name, or its multirange's, to a type it already has, a type or relation the script created, or a built-in type, which `pg_catalog` holds ahead of `public`. Also the type the catalog gains: its name and subtype.
fn range_type(object: &Payload, catalog: &Catalog) -> Result<(String, Subtype), Refusal> {
    let name = object_name(field(object, "name"))?;
    if name.contains('.') {
        return Err(refused(
            "create_object",
            "no rule converts a type outside the public schema".to_owned(),
        ));
    }
    let multirange = multirange_name(&name);
    for type_name in [&name, &multirange] {
        unnamed_type(type_name, catalog)?;
        let built_in = match cast_target(&json!({ "data_type": CUSTOM_TYPE, "name": type_name })) {
            Ok(_) => true,
            Err(refusal) if refusal.category == RefusalCategory::MissingRule => false,
            Err(refusal) => return Err(refusal),
        };
        if built_in || type_name.len() > MAX_NAME_BYTES || postgres_builtin_function(type_name) {
            return Err(refused(
                "create_object",
                format!(
                    "PostgreSQL holds a built-in type or function, or truncates the name, where the script names `{type_name}`"
                ),
            ));
        }
    }
    let id = u8::try_from(catalog.ranges.len()).map_err(|_| {
        refused(
            "create_object",
            "no rule tells apart more than 256 range types".to_owned(),
        )
    })?;
    let subtype = created_subtype(list(object, "properties"), id)?;
    Ok((name, subtype))
}

/// Refused where a type or relation is already called `name`, whose type PostgreSQL holds and refuses a second of with an error DuckDB does not give.
fn unnamed_type(name: &str, catalog: &Catalog) -> Result<(), Refusal> {
    match catalog.holds_type(name) || catalog.holds_relation(name) {
        true => Err(refused(
            "create_object",
            format!(
                "PostgreSQL refuses a second type named `{name}` with an error DuckDB does not give"
            ),
        )),
        false => Ok(()),
    }
}

/// `CREATE TYPE name AS (attribute type, ...)` in `public`, as a DuckDB struct type of the same attributes in order; each attribute name distinct and no longer than PostgreSQL's names, and each type one the types probe reads back from DuckDB as PostgreSQL writes it. Also the type the catalog gains: its name and attributes.
fn composite_type(
    name: &Value,
    attributes: &[Value],
    catalog: &Catalog,
) -> Result<(String, (String, Columns)), Refusal> {
    let name = object_name(name)?;
    if name.contains('.') {
        return Err(refused(
            "create_object",
            "no rule converts a type outside the public schema".to_owned(),
        ));
    }
    unnamed_type(&name, catalog)?;
    if attributes.is_empty() {
        return Err(refused(
            "create_object",
            "no rule converts a composite type without attributes, which DuckDB's struct cannot hold"
                .to_owned(),
        ));
    }
    let mut columns: Columns = Vec::new();
    for attribute in attributes {
        let parts = match node_kind(attribute) {
            Some(("tuple", tuple)) => tuple
                .get("expressions")
                .and_then(Value::as_array)
                .map_or(&[][..], Vec::as_slice),
            _ => &[][..],
        };
        let [column, data_type] = parts else {
            return Err(refused(
                "create_object",
                "no rule converts this attribute of a composite type".to_owned(),
            ));
        };
        let column = identifier(node_kind(column).map_or(column, |(_, payload)| payload))?;
        let data_type = attribute_type(data_type)?;
        if column.len() > MAX_NAME_BYTES || columns.iter().any(|(existing, _)| *existing == column)
        {
            return Err(refused(
                "create_object",
                "PostgreSQL refuses a repeated or overlong attribute name with an error DuckDB does not give"
                    .to_owned(),
            ));
        }
        columns.push((column, data_type));
    }
    let fields: Vec<String> = columns
        .iter()
        .map(|(column, data_type)| format!("{} {}", quoted(column), data_type.duckdb_name()))
        .collect();
    let sql = format!(
        "CREATE TYPE {} AS STRUCT({})",
        written_name(&name),
        fields.join(", ")
    );
    Ok((sql, (name, columns)))
}

/// A composite attribute's type: one the types probe reads back from DuckDB's struct as PostgreSQL writes it.
pub(crate) fn attribute_type(node: &Value) -> Result<PostgresType, Refusal> {
    match cast_target(node_kind(node).map_or(node, |(_, payload)| payload))? {
        CastTarget::Exact(data_type @ PostgresType::Numeric { declared: true, .. }) => {
            Ok(data_type)
        }
        CastTarget::Exact(data_type)
            if COMPOSITE_ATTRIBUTES
                .iter()
                .any(|(held, _, _)| *held == data_type) =>
        {
            Ok(data_type)
        }
        target => Err(refused(
            "create_object",
            format!(
                "no rule holds a composite attribute of {}, which DuckDB's struct would not read back as PostgreSQL writes it",
                target.name()
            ),
        )),
    }
}

/// An index's table and its key columns, which must be plain columns of a B-tree index.
fn index(operands: &[Value], catalog: &Catalog) -> Result<(String, Vec<String>), Refusal> {
    let mut table: Option<String> = None;
    let mut keys: Vec<String> = Vec::new();
    for operand in operands {
        let (keyword, rest) = keyword_tuple(operand)?;
        match (keyword.as_str(), rest) {
            ("ON", [target]) => {
                let Some(("table", target)) = node_kind(target) else {
                    return Err(refused("index", "the index is on no table".to_owned()));
                };
                let name = object_name(target)?;
                catalog.relation(&name)?;
                table = Some(name);
            }
            ("USING", [method]) => {
                let method = identifier(node_kind(method).map_or(method, |(_, payload)| payload))?;
                if method != BTREE_METHOD {
                    return Err(refused(
                        "index",
                        format!("no rule converts a {method} index"),
                    ));
                }
            }
            ("KEYS", columns) => {
                for key in columns {
                    let Some(("tuple", tuple)) = node_kind(key) else {
                        return Err(refused("index", "no rule reads this index key".to_owned()));
                    };
                    let tuple = understood(tuple, "tuple", &["expressions"])?;
                    let [column] = list(tuple, "expressions") else {
                        return Err(refused(
                            "index",
                            "no rule converts an index key with an order or an operator class"
                                .to_owned(),
                        ));
                    };
                    let column =
                        identifier(node_kind(column).map_or(column, |(_, payload)| payload))?;
                    keys.push(column);
                }
            }
            (keyword, _) => {
                return Err(refused(
                    "index",
                    format!("no rule converts the index option {keyword}"),
                ));
            }
        }
    }
    match (table, keys.is_empty()) {
        (Some(table), false) => Ok((table, keys)),
        _ => Err(refused(
            "index",
            "the index names no table or no key".to_owned(),
        )),
    }
}

/// A non-negative whole number literal, as written.
fn whole_number(node: &Value) -> Result<String, Refusal> {
    let value = literal_text(node).unwrap_or_default();
    digits_value(value)
        .map(|number| number.to_string())
        .ok_or_else(|| {
            refused(
                "sequence",
                format!("`{value}` is no whole number a rule reads"),
            )
        })
}

/// `DROP TABLE`, `VIEW`, `SEQUENCE`, `SCHEMA` or `INDEX`, `IF EXISTS` kept; a list of tables or views becomes one DuckDB `DROP` each, and `CASCADE` only drops a schema.
pub(crate) fn drop_object(
    payload: &Value,
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let object = understood(
        payload,
        "drop_object",
        &["kind", "name", "if_exists", "objects", "cascade"],
    )?;
    let _rule = log.rule(DDL_RULE);
    let kind = field(object, "kind").as_str().unwrap_or_default();
    if ROUTINE_KINDS.contains(&kind) {
        let (sql, index) = drop_routine(object, catalog)?;
        let dropped = catalog.routines.remove(index).name;
        catalog.aliases.retain(|(_, current)| *current != dropped);
        return Ok(sql);
    }
    if kind == COLLATION_KIND {
        let (sql, collations) = drop_collation(object, catalog)
            .map_err(|refusal| of_statement(refusal, DROP_COLLATION_SYNTAX))?;
        catalog.collations = collations;
        return Ok(sql);
    }
    if kind == DOMAIN_KIND {
        let (sql, domains) = drop_domain(object, catalog)
            .map_err(|refusal| of_statement(refusal, DROP_DOMAIN_SYNTAX))?;
        catalog.domains = domains;
        return Ok(sql);
    }
    if !DROPPED_KINDS.contains(&kind) {
        return Err(refused(
            "drop_object",
            format!("no rule converts DROP {kind}"),
        ));
    }
    if kind == TYPE_KIND {
        let (sql, name) = drop_type(object, catalog)?;
        catalog.types.retain(|(existing, _)| *existing != name);
        catalog.composites.retain(|(existing, _)| *existing != name);
        return Ok(sql);
    }
    let relations = matches!(kind, "TABLE" | "VIEW" | MATERIALIZED_KIND);
    let names: Vec<String> = match list(object, "objects") {
        [] => vec![object_name(field(object, "name"))?],
        listed if relations => listed.iter().map(listed_name).collect::<Result<_, _>>()?,
        _ => {
            return Err(refused(
                "drop_object",
                format!(
                    "DuckDB drops one {kind} at a time, and a failing one would leave the others dropped"
                ),
            ));
        }
    };
    let if_exists = flag(object, "if_exists");
    let cascade = flag(object, "cascade");
    let mut written: Vec<String> = Vec::new();
    for name in &names {
        if relations
            && let Ok(relation) = catalog.relation(name)
            && relation.materialized.is_some() != (kind == MATERIALIZED_KIND)
        {
            return Err(refused(
                "drop_object",
                format!("PostgreSQL refuses DROP {kind} of `{name}`, which is of another kind"),
            ));
        }
        if relations {
            catalog.drop_relation(name, (names.len(), if_exists))?;
        }
        if kind == INDEX_KIND {
            if catalog
                .indexes
                .iter()
                .any(|index| index.name == *name && index.constraint)
            {
                return Err(refused(
                    "drop_object",
                    "PostgreSQL refuses to drop the index a constraint uses, which DuckDB drops"
                        .to_owned(),
                ));
            }
            catalog.indexes.retain(|index| index.name != *name);
        }
        if kind == SEQUENCE_KIND {
            catalog.sequences.retain(|sequence| sequence != name);
        }
        if cascade {
            catalog.drop_schema(kind, name)?;
        }
        if kind == SCHEMA_KIND && !cascade {
            catalog.drop_routine_schema(name)?;
        }
        written.push(format!(
            "DROP {} {}{}{}",
            [kind, "TABLE"][usize::from(kind == MATERIALIZED_KIND)],
            ["", "IF EXISTS "][usize::from(if_exists)],
            written_name(name),
            ["", " CASCADE"][usize::from(cascade)]
        ));
    }
    Ok(written.join("; "))
}

/// `DROP TYPE [IF EXISTS] name` of one enum type the case created; refused for a list, which DuckDB drops one at a time, for `CASCADE`, and for a type the case did not create without `IF EXISTS`, where PostgreSQL raises an error DuckDB does not give. Also the type name the catalog loses.
fn drop_type(
    object: &serde_json::Map<String, Value>,
    catalog: &Catalog,
) -> Result<(String, String), Refusal> {
    let [listed] = list(object, "objects") else {
        return Err(refused(
            "drop_object",
            "no rule drops a list of types, which DuckDB drops one at a time".to_owned(),
        ));
    };
    let name = match node_kind(listed) {
        Some(("data_type", data_type)) => data_type
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        _ => String::new(),
    };
    let if_exists = flag(object, "if_exists");
    untyped_tables(&name, catalog)?;
    let known = catalog.holds_type(&name);
    if flag(object, "cascade") || name.is_empty() || name.contains('.') || !(known || if_exists) {
        return Err(refused(
            "drop_object",
            "no rule drops this type as PostgreSQL does: only an enum or composite type the script created, without CASCADE"
                .to_owned(),
        ));
    }
    let sql = format!(
        "DROP TYPE {}{}",
        ["", "IF EXISTS "][usize::from(if_exists)],
        written_name(&name)
    );
    Ok((sql, name))
}

/// A name in a `DROP` list, `schema.name` or `name`, each part a lower-case identifier.
fn listed_name(node: &Value) -> Result<String, Refusal> {
    let name = identifier(node_kind(node).map_or(node, |(_, payload)| payload))?;
    let parts: Vec<&str> = name.split('.').collect();
    let plain = |part: &&str| {
        part.chars()
            .next()
            .is_some_and(|first| first.is_ascii_lowercase() || first == '_')
            && part.chars().all(|character| {
                character.is_ascii_lowercase() || character.is_ascii_digit() || character == '_'
            })
    };
    match parts.as_slice() {
        [_] | [_, _] if parts.iter().all(plain) => Ok(name
            .strip_prefix("public.")
            .map_or_else(|| name.clone(), str::to_owned)),
        _ => Err(refused(
            "drop_object",
            format!("no rule reads the name `{name}` in a DROP list"),
        )),
    }
}

/// `COMMENT ON TABLE, VIEW or COLUMN ... IS text`, on a relation the case defined; PostgreSQL removes the comment for an empty text, as DuckDB does only for `NULL`.
pub(crate) fn comment(
    payload: &Value,
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let comment = understood(payload, "comment", &["this", "kind", "expression"])?;
    let _rule = log.rule(DDL_RULE);
    let kind = field(comment, "kind").as_str().unwrap_or_default();
    let mut parts = dotted(field(comment, "this"))?;
    let column = match kind {
        "COLUMN" => parts.pop(),
        "TABLE" | "VIEW" => None,
        kind => {
            return Err(refused(
                "comment",
                format!("no rule converts COMMENT ON {kind}"),
            ));
        }
    };
    let name = match parts.as_slice() {
        [name] => name.clone(),
        [schema, name] if schema == PUBLIC_SCHEMA => name.clone(),
        [schema, name] => format!("{schema}.{name}"),
        _ => {
            return Err(refused(
                "comment",
                "no rule converts a comment on an object of another database".to_owned(),
            ));
        }
    };
    let relation = catalog.relation(&name)?;
    relation.unmaterialized("comment")?;
    if column.is_none() && relation.view != (kind == VIEW_KIND) {
        return Err(outside(
            "comment",
            format!(
                "PostgreSQL refuses COMMENT ON {kind} for `{name}`, which is no {}",
                kind.to_ascii_lowercase()
            ),
        ));
    }
    let target = match &column {
        Some(column)
            if relation
                .columns
                .iter()
                .any(|(defined, _)| defined == column) =>
        {
            format!("{}.{}", written_name(&name), quoted(column))
        }
        Some(column) => {
            return Err(outside(
                "comment",
                format!("`{name}` has no column `{column}`, which PostgreSQL refuses"),
            ));
        }
        None => written_name(&name),
    };
    let text = match node_kind(field(comment, "expression")) {
        None | Some(("null", _)) => "NULL".to_owned(),
        Some(("literal", literal))
            if literal.get("literal_type").and_then(Value::as_str) == Some("string") =>
        {
            match literal.get("value").and_then(Value::as_str) {
                Some("") => "NULL".to_owned(),
                Some(text) => quoted_text(text),
                None => return Err(refused("comment", "the comment has no text".to_owned())),
            }
        }
        _ => {
            return Err(refused(
                "comment",
                "no rule converts a comment other than a string or NULL".to_owned(),
            ));
        }
    };
    for relation in catalog
        .relations
        .iter_mut()
        .filter(|relation| relation.name == name)
    {
        relation.commented = true;
    }
    Ok(format!("COMMENT ON {kind} {target} IS {text}"))
}

/// The parts of a dotted name, `schema.table.column` as written.
fn dotted(node: &Value) -> Result<Vec<String>, Refusal> {
    match node_kind(node) {
        Some(("identifier", name)) => Ok(vec![identifier(name)?]),
        Some(("dot", dot)) => {
            let dot = understood(dot, "dot", &["this", "field"])?;
            let mut parts = dotted(field(dot, "this"))?;
            parts.push(identifier(field(dot, "field"))?);
            Ok(parts)
        }
        _ => Err(refused("comment", "the comment names no object".to_owned())),
    }
}

/// Whether the relation is named `sequence` or owns a serial's sequence by that name.
fn names_sequence(relation: &Relation, sequence: &str) -> bool {
    relation.name == sequence || relation.serials.iter().any(|(_, owned)| owned == sequence)
}
