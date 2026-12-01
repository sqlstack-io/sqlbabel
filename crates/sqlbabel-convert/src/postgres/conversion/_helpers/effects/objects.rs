//! Tables, views, schemas, sequences and indexes an effect case creates, alters and drops.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::postgres::conversion::_helpers::effects::catalog::{
    Catalog, Relation, assignable, column_type, keyword_tuple, literal_text, object_name, row_site,
    written_name, written_object,
};
use crate::postgres::conversion::_helpers::effects::routines::{alter_routine, drop_routine};
use crate::postgres::conversion::_helpers::expressions::dispatch::expression;
use crate::postgres::conversion::_helpers::expressions::literals::quoted_text;
use crate::postgres::conversion::_helpers::queries::query::block;
use crate::postgres::conversion::_helpers::support::scope::{Columns, Scope};
use crate::postgres::conversion::_helpers::support::tree::{
    digits_value, field, flag, identifier, list, node_kind, outside, quoted, refused, understood,
};
use crate::postgres::conversion::constants::{
    BTREE_METHOD, DDL_RULE, DROPPED_KINDS, MAX_NAME_BYTES, PRIMARY_KEY, PUBLIC_SCHEMA,
    ROUTINE_KINDS, SCHEMA_KIND, SERIAL_RULE, TYPE_KIND, VIEW_KIND, WIDENED_TYPES,
};
use crate::postgres::conversion::models::PostgresType;

/// `CREATE TABLE` with column definitions, or `CREATE TABLE ... AS` a query.
pub(crate) fn create_table(
    payload: &Value,
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let table = understood(
        payload,
        "create_table",
        &["name", "columns", "as_select", "if_not_exists"],
    )?;
    let _rule = log.rule(DDL_RULE);
    let name = object_name(field(table, "name"))?;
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
        })?;
        return Ok(format!("CREATE TABLE {} AS {sql}", written_name(&name)));
    }
    let mut columns: Columns = Vec::new();
    let mut serials: Vec<String> = Vec::new();
    let mut written: Vec<String> = Vec::new();
    for column in list(table, "columns") {
        let sequences = catalog.serial_sequences.len();
        let (definition, (column_name, data_type)) =
            column_definition(column, (&name, true), (catalog, log))?;
        if catalog.serial_sequences.len() > sequences {
            serials.push(column_name.clone());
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
        commented: false,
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
        &["name", "query", "security_sql_style", "or_replace"],
    )?;
    let _rule = log.rule(DDL_RULE);
    let name = object_name(field(view, "name"))?;
    let (sql, columns) = query(field(view, "query"), (catalog, log))?;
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
    catalog.add(Relation {
        name: name.clone(),
        columns,
        view: true,
        serials: Vec::new(),
        commented: false,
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

/// One column definition as DuckDB SQL and the column: its type, `NOT NULL`, `NULL`, `PRIMARY KEY`, `UNIQUE` and a constant `DEFAULT`; constraints only in `CREATE TABLE`.
fn column_definition(
    node: &Value,
    (table, constraints): (&str, bool),
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<(String, (String, PostgresType)), Refusal> {
    let node = match node_kind(node) {
        Some(("column_def", payload)) => payload,
        _ => node,
    };
    let column = understood(node, "column_def", &["name", "data_type", "options"])?;
    let name = identifier(field(column, "name"))?;
    let (data_type, serial) = column_type(field(column, "data_type"))?;
    let mut parts: Vec<String> = vec![quoted(&name), data_type.duckdb_name()];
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
            .any(|relation| relation.name == sequence)
        {
            return Err(refused(
                "serial",
                format!(
                    "a relation is already named `{sequence}`, so PostgreSQL names the serial's sequence otherwise and DuckDB does not"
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
    Ok((parts.join(" "), (name, data_type)))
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
        catalog.routines[index] = routine;
        return Ok(sql);
    }
    let name = object_name(field(alter, "name"))?;
    let view = match kind {
        "TABLE" => false,
        "VIEW" => true,
        kind => {
            return Err(refused(
                "alter_object",
                format!("no rule converts ALTER {kind}"),
            ));
        }
    };
    if catalog.relation(&name)?.view != view {
        return Err(refused(
            "alter_object",
            format!("`{name}` is no {}", kind.to_ascii_lowercase()),
        ));
    }
    let head = format!("ALTER {kind} {}", written_name(&name));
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
            catalog.relation_mut(&name)?.name = renamed;
            Ok(format!("{head} RENAME TO {}", quoted(&new)))
        }
        (Some("RENAME COLUMN"), [old, new]) if !view => {
            let old = identifier(node_kind(old).map_or(old, |(_, payload)| payload))?;
            let new = identifier(node_kind(new).map_or(new, |(_, payload)| payload))?;
            let relation = catalog.relation_mut(&name)?;
            let column = relation
                .columns
                .iter_mut()
                .find(|(column, _)| *column == old)
                .ok_or_else(|| refused("column", format!("`{old}` is no column of `{name}`")))?;
            column.0 = new.clone();
            for serial in relation.serials.iter_mut().filter(|serial| **serial == old) {
                *serial = new.clone();
            }
            Ok(format!(
                "{head} RENAME COLUMN {} TO {}",
                quoted(&old),
                quoted(&new)
            ))
        }
        (None, [operand]) if !view => {
            let change = column_change(operand, &name, (catalog, log))?;
            Ok(format!("{head} {change}"))
        }
        _ => Err(refused(
            "alter_object",
            format!("no rule converts this ALTER {kind}"),
        )),
    }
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
            let (definition, added) = column_definition(column, (name, false), (catalog, log))?;
            catalog.relation_mut(name)?.columns.push(added);
            Ok(format!("ADD COLUMN {definition}"))
        }
        ("DROP COLUMN", [column]) => {
            catalog.unviewed(
                name,
                "a view may read the column, which PostgreSQL then refuses to drop and DuckDB drops",
            )?;
            let column = identifier(node_kind(column).map_or(column, |(_, payload)| payload))?;
            let relation = catalog.relation_mut(name)?;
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
            if relation.serials.contains(&column) {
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
            let relation = catalog.relation_mut(name)?;
            let Some(entry) = relation
                .columns
                .iter_mut()
                .find(|(existing, _)| *existing == column)
            else {
                return Err(refused(
                    "column",
                    format!("`{column}` is no column of `{name}`"),
                ));
            };
            let (keyword, rest) = keyword_tuple(change)?;
            let written = match (keyword.as_str(), rest) {
                ("SET DEFAULT", [value]) => {
                    constant_default(value, entry.1, log)?.replacen("DEFAULT", "SET DEFAULT", 1)
                }
                (keyword @ ("DROP DEFAULT" | "SET NOT NULL" | "DROP NOT NULL"), []) => {
                    keyword.to_owned()
                }
                ("SET DATA TYPE", [data_type]) => {
                    let data_type = match node_kind(data_type) {
                        Some(("data_type", payload)) => payload,
                        _ => data_type,
                    };
                    let (to, _) = column_type(data_type)?;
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
        ],
    )?;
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
            Ok(format!("CREATE SEQUENCE {if_not_exists}{name}{options}"))
        }
        (Some("TYPE"), None) if source == Some("AS ENUM") && if_not_exists.is_empty() => {
            let (sql, name) = enum_type(field(object, "name"), operands, catalog)?;
            catalog.types.push(name);
            Ok(sql)
        }
        (Some("INDEX"), None | Some("UNIQUE")) => index(operands, catalog).map(|(table, keys)| {
            let unique = modifier.map_or(String::new(), |unique| format!("{unique} "));
            format!("CREATE {unique}INDEX {if_not_exists}{name} ON {table} ({keys})")
        }),
        (kind, _) => Err(refused(
            "create_object",
            format!("no rule converts CREATE {}", kind.unwrap_or("this object")),
        )),
    }
}

/// `CREATE TYPE name AS ENUM (labels)` in `public`, its labels distinct and no longer than PostgreSQL's names; refused where PostgreSQL would raise, since DuckDB raises differently, and where a relation has the name, whose row type PostgreSQL already holds. Also the type name the catalog gains.
fn enum_type(
    name: &Value,
    labels: &[Value],
    catalog: &Catalog,
) -> Result<(String, String), Refusal> {
    let name = object_name(name)?;
    if name.contains('.') {
        return Err(refused(
            "create_object",
            "no rule converts a type outside the public schema".to_owned(),
        ));
    }
    if catalog.types.contains(&name) || catalog.holds_relation(&name) {
        return Err(refused(
            "create_object",
            format!(
                "PostgreSQL refuses a second type named `{name}` with an error DuckDB does not give"
            ),
        ));
    }
    let mut written: Vec<String> = Vec::new();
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
    }
    let sql = format!(
        "CREATE TYPE {} AS ENUM ({})",
        written_name(&name),
        written.join(", ")
    );
    Ok((sql, name))
}

/// An index's table and its key columns, which must be plain columns of a B-tree index.
fn index(operands: &[Value], catalog: &Catalog) -> Result<(String, String), Refusal> {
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
                table = Some(written_name(&name));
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
                    keys.push(quoted(&column));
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
        (Some(table), false) => Ok((table, keys.join(", "))),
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
        catalog.routines.remove(index);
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
        catalog.types.retain(|existing| *existing != name);
        return Ok(sql);
    }
    let relations = matches!(kind, "TABLE" | "VIEW");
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
        if relations {
            catalog.drop_relation(name, (names.len(), if_exists))?;
        }
        if cascade {
            catalog.drop_schema(kind, name)?;
        }
        if kind == SCHEMA_KIND && !cascade {
            catalog.drop_routine_schema(name)?;
        }
        written.push(format!(
            "DROP {kind} {}{}{}",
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
    let known = catalog.types.contains(&name);
    if flag(object, "cascade") || name.is_empty() || name.contains('.') || !(known || if_exists) {
        return Err(refused(
            "drop_object",
            "no rule drops this type as PostgreSQL does: only an enum type the script created, without CASCADE"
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
