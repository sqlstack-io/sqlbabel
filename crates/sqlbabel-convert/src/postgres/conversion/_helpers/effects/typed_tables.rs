//! Typed tables: a table created `OF` a composite type the case created, or tied to one by `ALTER TABLE ... OF`; DuckDB holds the type's attributes as plain columns.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::postgres::conversion::_helpers::effects::catalog::{
    Catalog, Relation, keyword_tuple, written_name,
};
use crate::postgres::conversion::_helpers::effects::session::skipped;
use crate::postgres::conversion::_helpers::support::scope::Columns;
use crate::postgres::conversion::_helpers::support::tree::{
    Payload, flag, list, node_kind, quoted, refused,
};
use crate::postgres::conversion::constants::{
    NOT_TYPED_TABLE, RENAME_TABLE, TUPLE_NODE, TYPED_TABLE,
};

/// A refusal of the typed-table statement `node` for `reason`.
fn unconverted(node: &str, reason: String) -> Refusal {
    refused(node, reason)
}

/// The composite type the case created that `node`, an `OF` operand, names in `public`, and its attributes.
fn composite<'a>(node: &Value, catalog: &'a Catalog) -> Result<&'a (String, Columns), Refusal> {
    let payload = node_kind(node).map_or(node, |(_, payload)| payload);
    let name = payload
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or_default();
    catalog
        .composites
        .iter()
        .find(|(known, _)| known == name)
        .ok_or_else(|| {
            unconverted(
                "create_table",
                format!("this script doesn't define a composite type `{name}` in public"),
            )
        })
}

/// `CREATE TABLE name OF type` in `public`, without column options or `IF NOT EXISTS`, of a composite type the case created: a DuckDB table of the type's attributes as columns, and the table.
pub(crate) fn create_typed(
    name: &str,
    table: &Payload,
    catalog: &Catalog,
) -> Result<(String, Relation), Refusal> {
    let [property] = list(table, "properties") else {
        return Err(unconverted(
            "create_table",
            "no rule converts these table properties".to_owned(),
        ));
    };
    let of = match keyword_tuple(property)? {
        (keyword, [of]) if keyword == TYPED_TABLE => of,
        (keyword, _) => {
            return Err(unconverted(
                "create_table",
                format!("no rule converts the table property {keyword}"),
            ));
        }
    };
    let (type_name, attributes) = composite(of, catalog)?;
    if name.contains('.') || flag(table, "if_not_exists") || !list(table, "columns").is_empty() {
        return Err(unconverted(
            "create_table",
            "no rule converts a typed table outside public, with IF NOT EXISTS or with column options".to_owned(),
        ));
    }
    let columns: Vec<String> = attributes
        .iter()
        .map(|(column, data_type)| format!("{} {}", quoted(column), data_type.duckdb_name()))
        .collect();
    let sql = format!(
        "CREATE TABLE {} ({})",
        written_name(name),
        columns.join(", ")
    );
    let relation = Relation {
        name: name.to_owned(),
        columns: attributes.clone(),
        typed: Some(type_name.clone()),
        ..Relation::default()
    };
    Ok((sql, relation))
}

/// `ALTER TABLE name OF type` of a table whose columns are the type's attributes, names and types in order, or `ALTER TABLE name NOT OF` of a typed table: PostgreSQL only ties the table to the type or frees it, so nothing runs; the table after it. `None` for any other change; refused where PostgreSQL raises, and for any change but a rename of a typed table, whose columns PostgreSQL changes only with its type.
pub(crate) fn typed_change(
    relation: &Relation,
    (action, operands): (Option<&str>, &[Value]),
    catalog: &Catalog,
) -> Result<Option<(String, Relation)>, Refusal> {
    let keyword = match operands {
        [operand] if node_kind(operand).is_some_and(|(kind, _)| kind == TUPLE_NODE) => {
            Some(keyword_tuple(operand)?)
        }
        _ => None,
    };
    let typed = match keyword {
        Some((keyword, [of])) if keyword == TYPED_TABLE => {
            let (type_name, attributes) = composite(of, catalog)?;
            if relation.typed.is_some() || relation.columns != *attributes || relation.view {
                return Err(unconverted(
                    "alter_table",
                    format!(
                        "`{}` is typed already, or its columns are not the attributes of `{type_name}`, which PostgreSQL refuses",
                        relation.name
                    ),
                ));
            }
            Some(type_name.clone())
        }
        Some((keyword, [])) if keyword == NOT_TYPED_TABLE => {
            if relation.typed.is_none() {
                return Err(unconverted(
                    "alter_table",
                    format!(
                        "`{}` is no typed table, which PostgreSQL refuses",
                        relation.name
                    ),
                ));
            }
            None
        }
        _ => {
            return match (&relation.typed, action) {
                (None, _) | (Some(_), Some(RENAME_TABLE)) => Ok(None),
                (Some(_), _) => Err(unconverted(
                    "alter_table",
                    format!(
                        "`{}` is a typed table, whose columns PostgreSQL changes only with its type",
                        relation.name
                    ),
                )),
            };
        }
    };
    let statement = ["ALTER TABLE NOT OF", "ALTER TABLE OF"][usize::from(typed.is_some())];
    Ok(Some((
        skipped(statement),
        Relation {
            typed,
            ..relation.clone()
        },
    )))
}

/// Refused where a typed table is of type `name`, which PostgreSQL alters or drops only with `CASCADE` and DuckDB would leave as it is.
pub(crate) fn untyped_tables(name: &str, catalog: &Catalog) -> Result<(), Refusal> {
    match catalog
        .relations
        .iter()
        .any(|relation| relation.typed.as_deref() == Some(name))
    {
        true => Err(unconverted(
            "alter_object",
            format!(
                "a typed table is of type `{name}`, which PostgreSQL changes or drops with it only under CASCADE"
            ),
        )),
        false => Ok(()),
    }
}
