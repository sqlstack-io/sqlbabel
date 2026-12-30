//! Nested type spellings from the schema and the number of levels UNNEST consumes.

use std::rc::Rc;

use rustc_hash::FxHashSet;
use sqlbabel_parse::parse_statements_with;
use sqlbabel_syntax::expressions::names::models::Identifier;
use sqlbabel_syntax::{CallMode, DataType, Expression, ParseOptions};

use crate::dialects::main::dialect_rules::dialect_rules;
use crate::lineage::main::type_family::type_family;
use crate::lineage::models::{Engine, Family, Lineage, LineageContext, ValueEvidence};

/// A common type after coercion does not prove that every list had the same fields.
pub(crate) fn mixed_list(parts: &[Lineage]) -> bool {
    let first = parts.first().and_then(|part| part.data_type.as_deref());
    if first.is_some()
        && parts.iter().all(|part| {
            part.evidence != ValueEvidence::MixedList && part.data_type.as_deref() == first
        })
    {
        return false;
    }
    parts.iter().any(|part| {
        matches!(
            part.evidence,
            ValueEvidence::List | ValueEvidence::MixedList
        ) || part
            .data_type
            .as_deref()
            .is_some_and(|ty| type_family(ty) == Family::Array)
    })
}

/// Read a schema spelling with the same parser as an explicit cast, without executing SQL.
#[cold]
fn declared(spelling: &str, context: LineageContext<'_>) -> Option<DataType> {
    let sql = format!("SELECT CAST(NULL AS {spelling})");
    let Ok(statements) = parse_statements_with(
        &sql,
        context.profile.dialect(),
        &ParseOptions::default(),
        CallMode::Faithful,
    ) else {
        return None;
    };
    let [Expression::Select(select)] = statements.as_slice() else {
        return None;
    };
    let [Expression::Cast(cast)] = select.expressions.as_slice() else {
        return None;
    };
    Some(cast.to.clone())
}

fn field_name(name: &str) -> String {
    match name
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
    {
        Some(inner) => inner.replace("\"\"", "\""),
        None => name.to_owned(),
    }
}

/// The type of a path after name resolution has identified its base column.
#[cold]
pub(crate) fn field_type(
    spelling: &str,
    path: &[&Identifier],
    context: LineageContext<'_>,
) -> Option<Rc<str>> {
    if Engine::of(context) != Engine::DuckDB {
        return None;
    }
    let root = declared(spelling, context)?;
    let mut current = &root;
    for name in path {
        let DataType::Struct { fields, .. } = current else {
            return None;
        };
        let field = fields
            .iter()
            .find(|field| field_name(&field.name).eq_ignore_ascii_case(&name.name))?;
        current = &field.data_type;
    }
    dialect_rules(context.profile)
        .cast_spelling(current)
        .map(Rc::from)
}

/// Lists are peeled before structs. A list inside a struct field stays a list.
#[cold]
pub(crate) fn fields(
    spelling: &str,
    depth: usize,
    context: LineageContext<'_>,
) -> Option<Vec<(String, String)>> {
    let root = declared(spelling, context)?;
    let rules = dialect_rules(context.profile);
    rules.cast_spelling(&root)?;
    let mut current = &root;
    let mut left = depth;
    while let DataType::Array { element_type, .. } | DataType::List { element_type } = current {
        if left == 0 {
            return Some(Vec::new());
        }
        current = element_type;
        left -= 1;
    }
    if left == 0 || !matches!(current, DataType::Struct { .. }) {
        return Some(Vec::new());
    }
    let mut pending = vec![(String::new(), current, left)];
    let mut outputs: Vec<(String, String)> = Vec::new();
    while let Some((name, value, levels)) = pending.pop() {
        if levels > 0
            && let DataType::Struct { fields, .. } = value
        {
            let mut names = FxHashSet::default();
            for field in fields.iter().rev() {
                let key = field_name(&field.name);
                if key.is_empty() || !names.insert(key.to_ascii_lowercase()) {
                    return None;
                }
                pending.push((key, &field.data_type, levels - 1));
            }
        } else {
            outputs.push((name, rules.cast_spelling(value)?));
        }
    }
    (!outputs.is_empty()).then_some(outputs)
}
