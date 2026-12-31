//! Which column a name means.

use sqlbabel_syntax::expressions::names::models::{Column as Name, Identifier};
use sqlbabel_tree::operations::models::FloatWidth;
use sqlbabel_tree::tree::models::{ColumnType, Node, TypedColumn, Unread};

/// Snowflake keeps every floating-point column in 64 bits.
pub(crate) fn column(name: &Name, columns: &[TypedColumn]) -> Result<(Node, ColumnType), Unread> {
    let wanted = stored(&name.name);
    let relation = name.table.as_ref().map(stored);
    let mut matches = columns.iter().filter(|known| {
        known.column.name == wanted && (relation.is_none() || known.column.relation == relation)
    });
    match (matches.next(), matches.next()) {
        (Some(found), None) if found.kind == ColumnType::Float(FloatWidth::Single) => {
            Err(Unread::UnsupportedTypes)
        }
        (Some(found), None) => Ok((Node::Column(found.column.clone()), found.kind)),
        (None, _) => Err(Unread::UnknownColumn(wanted)),
        (Some(_), Some(_)) => Err(Unread::AmbiguousColumn(wanted)),
    }
}

/// The name Snowflake stores: a name without quotes is stored in capitals.
fn stored(name: &Identifier) -> String {
    if name.quoted {
        name.name.clone()
    } else {
        name.name.to_uppercase()
    }
}
