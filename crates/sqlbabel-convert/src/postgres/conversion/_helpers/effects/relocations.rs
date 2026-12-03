//! Renames and moves DuckDB has no statement for: an index renamed, a view's column renamed, a table, view or materialized view moved to another schema, each created again under its new name; and a sequence's `SET LOGGED` or `SET UNLOGGED`.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::postgres::conversion::_helpers::effects::catalog::{
    Catalog, Index, Relation, keyword_tuple, written_name,
};
use crate::postgres::conversion::_helpers::effects::session::skipped;
use crate::postgres::conversion::_helpers::effects::typed_tables::typed_change;
use crate::postgres::conversion::_helpers::support::tree::{
    Payload, field, identifier, list, node_kind, quoted, refused,
};
use crate::postgres::conversion::constants::{
    INDEX_KIND, MATERIALIZED_KIND, PUBLIC_SCHEMA, RENAME_COLUMN, SEQUENCE_KIND, SET_SCHEMA,
    TABLE_KIND, VIEW_KIND,
};

/// A refusal of the `ALTER` statement for `reason`.
fn unconverted(reason: String) -> Refusal {
    refused("alter_object", reason)
}

/// The name a `RENAME TO` or `SET SCHEMA` operand gives.
fn operand_name(operand: &Value) -> Result<String, Refusal> {
    identifier(node_kind(operand).map_or(operand, |(_, payload)| payload))
}

/// Refused where a relation, index or sequence of the case already holds `name`, which PostgreSQL refuses.
fn free_relation_name(name: &str, catalog: &Catalog) -> Result<(), Refusal> {
    let taken = catalog.holds_relation(name)
        || catalog.indexes.iter().any(|index| index.name == name)
        || catalog.sequences.iter().any(|sequence| sequence == name)
        || catalog
            .serial_sequences
            .iter()
            .any(|sequence| sequence == name);
    match taken {
        true => Err(unconverted(format!(
            "a relation of the script is already called `{name}`, which PostgreSQL refuses"
        ))),
        false => Ok(()),
    }
}

/// `name` moved to `schema`: `public` or a schema the case created, which the moved name must change; refused otherwise.
pub(crate) fn moved_name(name: &str, schema: &str, catalog: &Catalog) -> Result<String, Refusal> {
    let plain = name.rsplit('.').next().unwrap_or(name);
    let moved = match schema {
        PUBLIC_SCHEMA => plain.to_owned(),
        schema => format!("{schema}.{plain}"),
    };
    let known = schema == PUBLIC_SCHEMA || catalog.schemas.iter().any(|known| known == schema);
    if moved == name || !known {
        return Err(unconverted(format!(
            "no rule moves `{name}` to schema `{schema}`, which PostgreSQL refuses or DuckDB names otherwise"
        )));
    }
    free_relation_name(&moved, catalog)?;
    catalog.untyped(&moved)?;
    catalog.unshadowing(&moved)?;
    Ok(moved)
}

/// `ALTER INDEX name RENAME TO new` of an index the case created on a table in `public`: DuckDB renames no index, so it is dropped and created again under the new name, and the indexes after it. Refused for a constraint's index, whose constraint PostgreSQL renames with it.
pub(crate) fn rename_index(
    name: &str,
    (action, operands): (Option<&str>, &[Value]),
    catalog: &Catalog,
) -> Result<(String, Vec<Index>), Refusal> {
    let (Some("RENAME"), [new]) = (action, operands) else {
        return Err(unconverted("no rule converts this ALTER INDEX".to_owned()));
    };
    let new = operand_name(new)?;
    let mut indexes = catalog.indexes.clone();
    let Some(index) = indexes
        .iter_mut()
        .find(|index| index.name == name && index.held && !index.constraint)
    else {
        return Err(unconverted(format!(
            "`{name}` is no index the script created apart from a constraint"
        )));
    };
    if index.table.contains('.') || new == name {
        return Err(unconverted(
            "no rule renames an index on a table outside public, or to its own name".to_owned(),
        ));
    }
    free_relation_name(&new, catalog)?;
    let keys: Vec<String> = index.keys.iter().map(|key| quoted(key)).collect();
    let sql = format!(
        "DROP INDEX {}; CREATE {}INDEX {} ON {} ({})",
        written_name(name),
        ["", "UNIQUE "][usize::from(index.unique)],
        written_name(&new),
        written_name(&index.table),
        keys.join(", ")
    );
    index.name = new;
    Ok((sql, indexes))
}

/// Refused where the view can't be created again as PostgreSQL keeps it: a comment is on it, which DuckDB's new view drops, or no query of it is known.
fn recreatable(relation: &Relation) -> Result<&str, Refusal> {
    match (&relation.query, relation.commented) {
        (Some(query), false) => Ok(query),
        _ => Err(unconverted(format!(
            "no rule creates `{}` again: a comment is on it, which DuckDB's new view drops and PostgreSQL keeps",
            relation.name
        ))),
    }
}

/// The column list of a view created again with `columns`.
fn column_list(relation: &Relation) -> String {
    let columns: Vec<String> = relation
        .columns
        .iter()
        .map(|(column, _)| quoted(column))
        .collect();
    columns.join(", ")
}

/// `ALTER VIEW name RENAME COLUMN old TO new`: DuckDB renames no view column, so the view is created again from its query with the new column list, and the view after it. Refused where another view exists, which PostgreSQL's reads by position and DuckDB's by name.
pub(crate) fn rename_view_column(
    relation: &Relation,
    operands: &[Value],
    catalog: &Catalog,
) -> Result<(String, Relation), Refusal> {
    let [old, new] = operands else {
        return Err(unconverted("RENAME COLUMN names no column".to_owned()));
    };
    let (old, new) = (operand_name(old)?, operand_name(new)?);
    catalog.unviewed(
        &relation.name,
        "a view may read the view's column, which PostgreSQL's reads by position and DuckDB's by name",
    )?;
    let query = recreatable(relation)?;
    if relation.columns.iter().any(|(column, _)| *column == new) {
        return Err(unconverted(format!(
            "`{}` already has a column `{new}`, which PostgreSQL refuses",
            relation.name
        )));
    }
    let mut renamed = relation.clone();
    let column = renamed
        .columns
        .iter_mut()
        .find(|(column, _)| *column == old)
        .ok_or_else(|| {
            refused(
                "column",
                format!("`{old}` is no column of `{}`", relation.name),
            )
        })?;
    column.0 = new;
    let sql = format!(
        "CREATE OR REPLACE VIEW {} ({}) AS {query}",
        written_name(&relation.name),
        column_list(&renamed)
    );
    Ok((sql, renamed))
}

/// `ALTER VIEW name SET SCHEMA schema`, out of `public` into a schema the case created that holds none of its relations, functions or types: DuckDB moves no view, so it is created there from its query and the old one dropped; the view after it. DuckDB's view reads unqualified names from its own schema first, so the schema then takes no new name. Refused where another view exists, and for a view whose query may advance a sequence.
pub(crate) fn move_view(
    relation: &Relation,
    schema: &str,
    catalog: &Catalog,
) -> Result<(String, Relation), Refusal> {
    catalog.unviewed(
        &relation.name,
        "a view may read the view, which follows a move in PostgreSQL and breaks in DuckDB",
    )?;
    let query = recreatable(relation)?;
    let prefix = format!("{schema}.");
    let occupied = catalog
        .relations
        .iter()
        .map(|known| &known.name)
        .chain(catalog.routines.iter().map(|routine| &routine.name))
        .chain(catalog.domains.iter().map(|domain| &domain.name))
        .chain(catalog.collations.iter().map(|collation| &collation.name))
        .chain(catalog.sequences.iter())
        .any(|name| name.starts_with(&prefix));
    if relation.name.contains('.') || schema == PUBLIC_SCHEMA || occupied || relation.advancing {
        return Err(unconverted(format!(
            "no rule moves `{}` to schema `{schema}`: DuckDB's view reads unqualified names from its own schema first, so only a view in public moves, into a schema holding nothing of the script's, and one that may advance a sequence does not",
            relation.name
        )));
    }
    let moved = moved_name(&relation.name, schema, catalog)?;
    let sql = format!(
        "CREATE VIEW {} ({}) AS {query}; DROP VIEW {}",
        written_name(&moved),
        column_list(relation),
        written_name(&relation.name)
    );
    Ok((
        sql,
        Relation {
            name: moved,
            ..relation.clone()
        },
    ))
}

/// `ALTER TABLE name SET SCHEMA schema`, into `public` or a schema the case created: DuckDB moves no table, so a copy of its rows is created there and the table dropped; the table after it. Refused for a table holding what the copy would drop: serial columns, whose sequences PostgreSQL moves with it, keys, defaults, `NOT NULL`, indexes or a comment; and where a view exists, which follows the move in PostgreSQL and breaks in DuckDB.
pub(crate) fn move_table(
    relation: &Relation,
    schema: &str,
    catalog: &Catalog,
) -> Result<(String, Relation), Refusal> {
    catalog.unviewed(
        &relation.name,
        "a view may read the table, which follows a move in PostgreSQL and breaks in DuckDB",
    )?;
    let indexed = catalog
        .indexes
        .iter()
        .any(|index| index.table == relation.name);
    if !relation.serials.is_empty()
        || !relation.keys.is_empty()
        || !relation.not_null.is_empty()
        || relation.defined
        || relation.commented
        || indexed
    {
        return Err(unconverted(format!(
            "`{}` holds a serial column, a key, a default, NOT NULL, an index or a comment, which PostgreSQL moves with it and a copy of its rows drops",
            relation.name
        )));
    }
    let moved = moved_name(&relation.name, schema, catalog)?;
    let sql = format!(
        "CREATE TABLE {} AS SELECT * FROM {}; DROP TABLE {}",
        written_name(&moved),
        written_name(&relation.name),
        written_name(&relation.name)
    );
    Ok((
        sql,
        Relation {
            name: moved,
            ..relation.clone()
        },
    ))
}

/// `ALTER SEQUENCE name SET LOGGED | SET UNLOGGED` of a sequence `CREATE SEQUENCE` made: whether PostgreSQL writes it to its log changes nothing a session reads, so nothing runs.
pub(crate) fn sequence_persistence(
    name: &str,
    operands: &[Value],
    catalog: &Catalog,
) -> Result<String, Refusal> {
    let [operand] = operands else {
        return Err(unconverted(
            "no rule converts this ALTER SEQUENCE".to_owned(),
        ));
    };
    let (keyword, rest) = keyword_tuple(operand)?;
    let persistence = matches!(keyword.as_str(), "SET LOGGED" | "SET UNLOGGED") && rest.is_empty();
    if !persistence || !catalog.sequences.iter().any(|sequence| sequence == name) {
        return Err(unconverted(format!(
            "no rule converts ALTER SEQUENCE ... {keyword}, other than SET LOGGED or SET UNLOGGED of a sequence the script created"
        )));
    }
    Ok(skipped(&format!("ALTER SEQUENCE {keyword}")))
}

/// `ALTER MATERIALIZED VIEW name SET SCHEMA schema`, into a schema the case created or `public`: DuckDB moves no table, so a copy of its rows is created there and the view dropped; the view after it. Refused where another definition reads it by name, or an index or comment is on it.
fn move_materialized(
    relation: &Relation,
    schema: &str,
    catalog: &Catalog,
) -> Result<(String, Relation), Refusal> {
    let moved = moved_name(&relation.name, schema, catalog)?;
    catalog.unviewed(
        &relation.name,
        "a view may read the materialized view, which follows a move in PostgreSQL and breaks in DuckDB",
    )?;
    catalog.unindexed(&relation.name, None)?;
    if relation.commented {
        return Err(unconverted(
            "a comment is on the materialized view, which DuckDB's copy drops and PostgreSQL keeps"
                .to_owned(),
        ));
    }
    let sql = format!(
        "CREATE TABLE {} AS SELECT * FROM {}; DROP TABLE {}",
        written_name(&moved),
        written_name(&relation.name),
        written_name(&relation.name)
    );
    Ok((
        sql,
        Relation {
            name: moved,
            ..relation.clone()
        },
    ))
}

/// The DuckDB statements of an `ALTER` this module converts, and the catalog after them: an index's rename, a sequence's `SET LOGGED` or `SET UNLOGGED`, a table's `OF` or `NOT OF`, a view's column rename, or a move of a table, view or materialized view; `None` for any other `ALTER`, refused for a typed table's columns.
pub(crate) fn relocate(
    (kind, name): (&str, &str),
    alter: &Payload,
    catalog: &Catalog,
) -> Result<Option<(String, Catalog)>, Refusal> {
    let mut changed = catalog.clone();
    let action = field(alter, "action").as_str();
    let operands = list(alter, "operands");
    if kind == INDEX_KIND {
        let (sql, indexes) = rename_index(name, (action, operands), catalog)?;
        changed.indexes = indexes;
        return Ok(Some((sql, changed)));
    }
    if kind == SEQUENCE_KIND && action.is_none() {
        let sql = sequence_persistence(name, operands, catalog)?;
        return Ok(Some((sql, changed)));
    }
    if kind == TABLE_KIND
        && let Some((sql, typed)) =
            typed_change(catalog.relation(name)?, (action, operands), catalog)?
    {
        *changed.relation_mut(name)? = typed;
        return Ok(Some((sql, changed)));
    }
    let (view, materialized) = (kind == VIEW_KIND, kind == MATERIALIZED_KIND);
    let moved = match (action, operands) {
        (Some(SET_SCHEMA), [schema]) => Some(operand_name(schema)?),
        (Some(RENAME_COLUMN), _) if view => None,
        _ => return Ok(None),
    };
    let relation = catalog.relation(name)?;
    if relation.view != view || relation.materialized.is_some() != materialized {
        return Err(unconverted(format!(
            "`{name}` is no {}",
            kind.to_ascii_lowercase()
        )));
    }
    let (sql, relation) = match &moved {
        None => rename_view_column(relation, operands, catalog)?,
        Some(schema) if view => move_view(relation, schema, catalog)?,
        Some(schema) if materialized => move_materialized(relation, schema, catalog)?,
        Some(schema) => move_table(relation, schema, catalog)?,
    };
    if let (Some(schema), true) = (moved, view) {
        changed.view_schemas.push(schema);
    }
    *changed.relation_mut(name)? = relation;
    Ok(Some((sql, changed)))
}
