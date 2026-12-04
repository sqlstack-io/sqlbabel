//! `ALTER TYPE` on an enum or composite type the script created in `public`. DuckDB has no `ALTER TYPE`, and resolves a type's name where a statement uses it, so the type is dropped and created again as it stands after the change. A table column could hold its values, as a label and position or a record's text that DuckDB keeps as written, and a view, function or prepared statement could read it, so the change is refused while any exists.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::postgres::conversion::_helpers::effects::catalog::{
    Catalog, Relation, literal_text, written_name,
};
use crate::postgres::conversion::_helpers::effects::objects::attribute_type;
use crate::postgres::conversion::_helpers::effects::session::skipped;
use crate::postgres::conversion::_helpers::effects::typed_tables::untyped_tables;
use crate::postgres::conversion::_helpers::expressions::literals::quoted_text;
use crate::postgres::conversion::_helpers::support::scope::Columns;
use crate::postgres::conversion::_helpers::support::tree::{
    Payload, field, identifier, list, node_kind, of_statement, quoted, refused,
};
use crate::postgres::conversion::constants::{MAX_NAME_BYTES, TUPLE_NODE};
use crate::postgres::conversion::models::PostgresType;

/// A script type as the change leaves it: an enum's labels in order, or a composite's attributes in order.
enum Shape {
    Enum(Vec<String>),
    Composite(Columns),
}

/// A refusal of the `ALTER TYPE` statement.
fn unconverted(reason: &str) -> Refusal {
    refused("alter_object", reason.to_owned())
}

/// The identifier a node holds, bare or wrapped.
fn name_of(node: &Value) -> Result<String, Refusal> {
    identifier(node_kind(node).map_or(node, |(_, payload)| payload))
}

/// A label a statement writes, which must be a string literal PostgreSQL takes as a label.
fn label_of(node: &Value) -> Result<String, Refusal> {
    match literal_text(node) {
        Some(label) if label.len() <= MAX_NAME_BYTES => Ok(label.to_owned()),
        _ => Err(unconverted(
            "no rule converts an enum label other than a string literal of at most 63 bytes",
        )),
    }
}

/// A tuple's items, none for another node.
fn parts(node: &Value) -> &[Value] {
    match node_kind(node) {
        Some((TUPLE_NODE, tuple)) => tuple
            .get("expressions")
            .and_then(Value::as_array)
            .map_or(&[], Vec::as_slice),
        _ => &[],
    }
}

/// The DuckDB statement creating `name` as `shape`.
fn created(name: &str, shape: &Shape) -> String {
    match shape {
        Shape::Enum(labels) => format!(
            "CREATE TYPE {} AS ENUM ({})",
            written_name(name),
            labels
                .iter()
                .map(|label| quoted_text(label))
                .collect::<Vec<_>>()
                .join(", ")
        ),
        Shape::Composite(attributes) => format!(
            "CREATE TYPE {} AS STRUCT({})",
            written_name(name),
            attributes
                .iter()
                .map(|(attribute, data_type)| format!(
                    "{} {}",
                    quoted(attribute),
                    data_type.duckdb_name()
                ))
                .collect::<Vec<_>>()
                .join(", ")
        ),
    }
}

/// `ADD VALUE label [BEFORE | AFTER label]` on an enum's labels, and whether it changed them: not where `IF NOT EXISTS` finds the label, which PostgreSQL only notes.
fn add_value(
    mut labels: Vec<String>,
    alter: &Payload,
    quiet: bool,
) -> Result<(Vec<String>, bool), Refusal> {
    let operands = list(alter, "operands");
    let Some((label, place)) = operands.split_first() else {
        return Err(unconverted("ADD VALUE names no label"));
    };
    let label = label_of(label)?;
    if labels.contains(&label) {
        return match quiet {
            true => Ok((labels, false)),
            false => Err(unconverted(
                "PostgreSQL refuses a label the enum already holds with an error DuckDB does not give",
            )),
        };
    }
    let at = match place {
        [] => labels.len(),
        [placed] => {
            let (side, neighbour) = match parts(placed) {
                [side, neighbour] => (
                    node_kind(side)
                        .and_then(|(_, var)| var.get("this"))
                        .and_then(Value::as_str),
                    label_of(neighbour)?,
                ),
                _ => (None, String::new()),
            };
            let Some(index) = labels.iter().position(|known| *known == neighbour) else {
                return Err(unconverted(
                    "PostgreSQL refuses a BEFORE or AFTER label the enum does not hold with an error DuckDB does not give",
                ));
            };
            match side {
                Some("BEFORE") => index,
                Some("AFTER") => index + 1,
                _ => return Err(unconverted("no rule reads this place of a new label")),
            }
        }
        _ => return Err(unconverted("no rule reads this place of a new label")),
    };
    labels.insert(at, label);
    Ok((labels, true))
}

/// One `ADD`, `DROP` or `ALTER ATTRIBUTE` action on a composite's attributes, and whether it changed them: not where `DROP ATTRIBUTE IF EXISTS` finds no attribute, which PostgreSQL only notes.
fn attribute_action(mut attributes: Columns, action: &Value) -> Result<(Columns, bool), Refusal> {
    let Some((verb, rest)) = parts(action).split_first() else {
        return Err(unconverted("no rule reads this ALTER TYPE action"));
    };
    let verb = node_kind(verb)
        .and_then(|(_, var)| var.get("this"))
        .and_then(Value::as_str)
        .unwrap_or_default();
    let rest = match rest.split_last() {
        Some((last, before))
            if node_kind(last)
                .and_then(|(_, var)| var.get("this"))
                .and_then(Value::as_str)
                .is_some_and(|word| matches!(word, "CASCADE" | "RESTRICT")) =>
        {
            before
        }
        _ => rest,
    };
    let position = |name: &str| {
        attributes
            .iter()
            .position(|(attribute, _)| attribute == name)
    };
    match (verb, rest) {
        ("ADD ATTRIBUTE", [name, data_type]) => {
            let name = name_of(name)?;
            if name.len() > MAX_NAME_BYTES || position(&name).is_some() {
                return Err(unconverted(
                    "PostgreSQL refuses a repeated or overlong attribute name with an error DuckDB does not give",
                ));
            }
            attributes.push((name, attribute_type(data_type)?));
            Ok((attributes, true))
        }
        ("DROP ATTRIBUTE" | "DROP ATTRIBUTE IF EXISTS", [name]) => {
            match (position(&name_of(name)?), verb.ends_with("EXISTS")) {
                (Some(index), _) => {
                    attributes.remove(index);
                    Ok((attributes, true))
                }
                (None, true) => Ok((attributes, false)),
                (None, false) => Err(unconverted(
                    "PostgreSQL refuses to drop an attribute the type does not hold with an error DuckDB does not give",
                )),
            }
        }
        ("ALTER ATTRIBUTE", [name, data_type]) => {
            let Some(index) = position(&name_of(name)?) else {
                return Err(unconverted(
                    "PostgreSQL refuses to alter an attribute the type does not hold with an error DuckDB does not give",
                ));
            };
            let data_type = attribute_type(data_type)?;
            if let Some((_, held)) = attributes.get_mut(index) {
                *held = data_type;
            }
            Ok((attributes, true))
        }
        _ => Err(unconverted(
            "no rule converts this ALTER TYPE action, such as one with COLLATE",
        )),
    }
}

/// The script's enum types and composite types as a change leaves them, which the caller puts in the catalog.
pub(crate) type ScriptTypes = (Vec<(String, Vec<String>)>, Vec<(String, Columns)>);

/// Whether a column of `relation` holds enum or composite values, which ALTER TYPE changes in place.
fn holds_typed_values(relation: &Relation) -> bool {
    relation
        .columns
        .iter()
        .any(|(_, data_type)| matches!(data_type, PostgresType::Enum { .. } | PostgresType::Record))
}

/// `ALTER TYPE name ...` on an enum or composite type the script created in `public`, as DuckDB statements dropping it and creating it as it stands after the change, with the script's types as the change leaves them.
pub(crate) fn alter_type(
    name: &str,
    alter: &Payload,
    catalog: &Catalog,
) -> Result<(String, ScriptTypes), Refusal> {
    let (mut types, mut composites) = (catalog.types.clone(), catalog.composites.clone());
    let enum_at = types.iter().position(|(known, _)| known == name);
    let composite_at = composites.iter().position(|(known, _)| known == name);
    let shape = match (enum_at, composite_at) {
        (Some(index), _) => Shape::Enum(types.remove(index).1),
        (None, Some(index)) => Shape::Composite(composites.remove(index).1),
        (None, None) => {
            return Err(unconverted(&format!(
                "this script doesn't define an enum or composite type `{name}` in public"
            )));
        }
    };
    untyped_tables(name, catalog)?;
    if catalog.relations.iter().any(holds_typed_values) {
        let refusal = unconverted(
            "a table column may hold the type's values, whose labels, order or attributes PostgreSQL changes in place and DuckDB keeps as stored",
        );
        let action = field(alter, "action").as_str().unwrap_or_default();
        let words: Vec<String> = action
            .split_whitespace()
            .take(2)
            .map(str::to_ascii_lowercase)
            .collect();
        return Err(match words.is_empty() {
            true => refusal,
            false => of_statement(refusal, &format!("stmt_alter_type_{}", words.join("_"))),
        });
    }
    if catalog.relations.iter().any(Relation::reads)
        || !catalog.routines.is_empty()
        || !catalog.prepared.is_empty()
    {
        return Err(unconverted(
            "a view, function or prepared statement may read the type, which PostgreSQL alters in place and DuckDB would drop and create again",
        ));
    }
    let action = field(alter, "action").as_str();
    let operands = list(alter, "operands");
    let mut target = name.to_owned();
    let (shape, changed) = match (action, shape, operands) {
        (Some(add @ ("ADD VALUE" | "ADD VALUE IF NOT EXISTS")), Shape::Enum(labels), _) => {
            if catalog.before_transaction.is_some() {
                return Err(unconverted(
                    "no rule adds an enum label inside a transaction block, where PostgreSQL refuses to use it before the commit",
                ));
            }
            let (labels, changed) = add_value(labels, alter, add.ends_with("EXISTS"))?;
            (Shape::Enum(labels), changed)
        }
        (Some("RENAME VALUE"), Shape::Enum(mut labels), [old, new]) => {
            let (old, new) = (label_of(old)?, label_of(new)?);
            let Some(index) = labels.iter().position(|label| *label == old) else {
                return Err(unconverted(
                    "PostgreSQL refuses to rename a label the enum does not hold with an error DuckDB does not give",
                ));
            };
            if labels.contains(&new) {
                return Err(unconverted(
                    "PostgreSQL refuses a label the enum already holds with an error DuckDB does not give",
                ));
            }
            labels[index] = new;
            (Shape::Enum(labels), true)
        }
        (Some("RENAME ATTRIBUTE"), Shape::Composite(mut attributes), [old, new]) => {
            let (old, new) = (name_of(old)?, name_of(new)?);
            let index = attributes
                .iter()
                .position(|(attribute, _)| *attribute == old);
            match index {
                Some(index)
                    if new.len() <= MAX_NAME_BYTES
                        && !attributes.iter().any(|(attribute, _)| *attribute == new) =>
                {
                    attributes[index].0 = new;
                }
                _ => {
                    return Err(unconverted(
                        "PostgreSQL refuses to rename an attribute the type does not hold, or to a name it holds, with an error DuckDB does not give",
                    ));
                }
            }
            (Shape::Composite(attributes), true)
        }
        (None, Shape::Composite(mut attributes), actions) if !actions.is_empty() => {
            let mut changed = false;
            for action in actions {
                let (after, step) = attribute_action(attributes, action)?;
                attributes = after;
                changed |= step;
            }
            if attributes.is_empty() {
                return Err(unconverted(
                    "no rule leaves a composite type without attributes, which DuckDB's struct cannot hold",
                ));
            }
            (Shape::Composite(attributes), changed)
        }
        (Some("RENAME"), shape, [new]) => {
            let new = name_of(new)?;
            if new.len() > MAX_NAME_BYTES
                || catalog.holds_type(&new)
                || catalog.holds_relation(&new)
            {
                return Err(unconverted(
                    "PostgreSQL refuses a type name another type or relation holds with an error DuckDB does not give",
                ));
            }
            target = new;
            (shape, true)
        }
        (Some("SET SCHEMA"), shape, [schema]) => {
            let schema = name_of(schema)?;
            let moved = format!("{schema}.{name}");
            if !catalog.schemas.contains(&schema) || catalog.holds_relation(&moved) {
                return Err(unconverted(
                    "no rule moves a type to a schema other than one the script created and holds no relation of its name in",
                ));
            }
            let sql = format!(
                "DROP TYPE {}; {}",
                written_name(name),
                created(&moved, &shape)
            );
            return Ok((sql, (types, composites)));
        }
        _ => {
            return Err(unconverted(
                "no rule converts this ALTER TYPE for this kind of type",
            ));
        }
    };
    if !changed {
        return Ok((
            skipped("ALTER TYPE"),
            (catalog.types.clone(), catalog.composites.clone()),
        ));
    }
    let sql = format!(
        "DROP TYPE {}; {}",
        written_name(name),
        created(&target, &shape)
    );
    match (shape, enum_at, composite_at) {
        (Shape::Enum(labels), Some(index), _) => types.insert(index, (target, labels)),
        (Shape::Composite(attributes), _, Some(index)) => {
            composites.insert(index, (target, attributes));
        }
        _ => {}
    }
    Ok((sql, (types, composites)))
}
