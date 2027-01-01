//! Which column a name means.

use sqlbabel_syntax::expressions::names::models::{Column as Name, Identifier};
use sqlbabel_tree::tree::models::{ColumnType, Node, TypedColumn, Unread};

use crate::expressions::models::Kind;

pub(crate) fn column(name: &Name, columns: &[TypedColumn]) -> Result<(Node, Kind), Unread> {
    let mut matches = columns.iter().filter(|known| {
        same(&name.name, &known.column.name)
            && name.table.as_ref().is_none_or(|table| {
                known
                    .column
                    .relation
                    .as_ref()
                    .is_some_and(|relation| same(table, relation))
            })
    });
    match (matches.next(), matches.next()) {
        (Some(found), None) => {
            let kind = match found.kind {
                ColumnType::Decimal(decimal) => Kind::Decimal(decimal),
                ColumnType::Whole(whole) => Kind::Whole(whole),
                ColumnType::Float(width) => Kind::Float(width),
                ColumnType::FloatList(_) | ColumnType::Other => Kind::Other,
            };
            Ok((Node::Column(found.column.clone()), kind))
        }
        (None, _) => Err(Unread::UnknownColumn(name.name.name.clone())),
        (Some(_), Some(_)) => Err(Unread::AmbiguousColumn(name.name.name.clone())),
    }
}

/// Whether `name` means the stored one: a name without quotes is stored in small letters.
fn same(name: &Identifier, stored: &str) -> bool {
    if name.quoted {
        name.name == stored
    } else {
        name.name.to_ascii_lowercase() == stored
    }
}
