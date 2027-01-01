//! What a column name in a query level resolves to.

use std::rc::Rc;

use sqlbabel_syntax::Expression;
use sqlbabel_syntax::expressions::names::models::Identifier;

use crate::dialects::main::dialect_rules::dialect_rules;
use crate::lineage::_helpers::findings::checks::value_keyword;
use crate::lineage::_helpers::tracing::lineages::{
    combined, constant, direct, traced_if, unresolved,
};
use crate::lineage::_helpers::tracing::reuse::alias_read;
use crate::lineage::_helpers::typing::nested::field_type;
use crate::lineage::constants::POSITIONAL_COLUMN_BASE;
use crate::lineage::models::{
    Engine, Lineage, LineageContext, LineageScope, Nullability, SchemaColumn, ScopeSource,
    ScopedColumn, TransformKind,
};

/// The resolved key of an identifier.
pub(crate) fn key(identifier: &Identifier, context: LineageContext<'_>) -> String {
    context
        .profile
        .resolved_identifier(&identifier.name, identifier.quoted)
}

/// The resolved key of a name written unquoted, as schemas and generated names are.
pub(crate) fn plain_key(name: &str, context: LineageContext<'_>) -> String {
    context.profile.resolved_identifier(name, false)
}

/// The lineage of `name` (qualified by `table`); an unknown name over one relation reads it untraced.
pub(crate) fn column_lineage(
    table: Option<&Identifier>,
    name: &Identifier,
    scope: &LineageScope<'_>,
    context: LineageContext<'_>,
) -> Lineage {
    match (
        resolved_column(table, name, scope, context),
        table,
        scope.sources.as_slice(),
    ) {
        (Some(found), _, _) => found,
        (None, None, [only]) => missing_column(only, name),
        (None, Some(base), _) if Engine::of(context) == Engine::DuckDB => {
            let Some(read) = resolved_column(None, base, scope, context) else {
                return unresolved();
            };
            let Some(data_type) = read
                .data_type
                .as_deref()
                .and_then(|ty| field_type(ty, &[name], context))
            else {
                return unresolved();
            };
            Lineage {
                data_type: Some(data_type),
                ..combined(vec![read], TransformKind::Expression)
            }
        }
        (None, _, _) => unresolved(),
    }
}

fn resolved_column(
    table: Option<&Identifier>,
    name: &Identifier,
    scope: &LineageScope<'_>,
    context: LineageContext<'_>,
) -> Option<Lineage> {
    let column = key(name, context);
    let qualifier = table.map(|table| key(table, context));
    let found = match &qualifier {
        Some(qualifier) => qualified(qualifier, (&column, name), scope, context),
        None => unqualified((&column, name), scope, context),
    };
    found.or_else(|| resolved_column(table, name, scope.outer?, context))
}

fn qualified(
    qualifier: &str,
    (column, written): (&str, &Identifier),
    scope: &LineageScope<'_>,
    context: LineageContext<'_>,
) -> Option<Lineage> {
    let members: Vec<&ScopeSource> = scope
        .sources
        .iter()
        .filter(|source| {
            source
                .key
                .as_deref()
                .is_some_and(|key| context.profile.same_identifier(key, qualifier))
        })
        .collect();
    let source: &ScopeSource = members.first()?;
    if let Some(position) = positional(written) {
        return Some(positional_column(source, position));
    }
    Some(member_lineage(source, &members, (column, written), context))
}

/// A column of the FROM items one name gives, an aliased join group's members: the one that offers it, else an open one's, else `first`'s missing column.
fn member_lineage(
    first: &ScopeSource,
    members: &[&ScopeSource],
    (column, written): (&str, &Identifier),
    context: LineageContext<'_>,
) -> Lineage {
    members
        .iter()
        .find_map(|member| known(member, column, context))
        .or_else(|| {
            members
                .iter()
                .find(|member| member.query.open)
                .map(|member| opened(member, written, context))
        })
        .unwrap_or_else(|| missing_column(first, written))
}

/// A column its stored relation lacks: still read from that relation, but untraced.
fn missing_column(source: &ScopeSource, written: &Identifier) -> Lineage {
    match &source.query.stored_relation {
        Some(relation) => traced_if(direct(relation, &written.name, written.quoted), false),
        None => unresolved(),
    }
}

/// The 0-based position `$n` names, when an unquoted name is one.
fn positional(written: &Identifier) -> Option<usize> {
    let digits: &str = written.name.strip_prefix('$').filter(|_| !written.quoted)?;
    match digits.parse::<usize>() {
        Ok(number) => number.checked_sub(POSITIONAL_COLUMN_BASE),
        Err(_) => None,
    }
}

/// The column at `position` of `source`, untraced when its columns there are not known.
pub(crate) fn positional_column(source: &ScopeSource, position: usize) -> Lineage {
    match source.query.columns.get(position) {
        Some(column) if !source.query.open => column.lineage.clone(),
        _ => unresolved(),
    }
}

/// An unqualified name, by precedence; a select alias beside open relations is ambiguous.
fn unqualified(
    (column, written): (&str, &Identifier),
    scope: &LineageScope<'_>,
    context: LineageContext<'_>,
) -> Option<Lineage> {
    let same = |name: &str| context.profile.same_identifier(name, column);
    if scope.lambda_names.iter().any(|name| same(name)) {
        return Some(constant());
    }
    if let Some(merged) = scope.merged.iter().find(|merged| same(&merged.column.key)) {
        return Some(merged.column.lineage.clone());
    }
    let known = scope
        .sources
        .iter()
        .find_map(|source| known(source, column, context));
    if known.is_some() {
        return known;
    }
    let open: Vec<&ScopeSource> = scope
        .sources
        .iter()
        .filter(|source| source.query.open)
        .collect();
    alias_read();
    let alias: Option<&ScopedColumn> = scope.aliases.iter().find(|alias| same(&alias.key));
    match (open.as_slice(), alias) {
        ([], Some(alias)) => Some(alias.lineage.clone()),
        ([_], None) if value_keyword(written, scope, context) => Some(constant()),
        ([only], None) => Some(opened(only, written, context)),
        ([], None) => None,
        _ => Some(unresolved()),
    }
}

fn known(source: &ScopeSource, column: &str, context: LineageContext<'_>) -> Option<Lineage> {
    source
        .query
        .columns
        .iter()
        .find(|offered: &&ScopedColumn| context.profile.same_identifier(&offered.key, column))
        .map(|offered| offered.lineage.clone())
}

/// A column read from an open source: its one relation's, with what that relation also reads.
fn opened(source: &ScopeSource, written: &Identifier, context: LineageContext<'_>) -> Lineage {
    let Some(relation) = &source.query.open_relation else {
        return unresolved();
    };
    let mut column: Lineage = open_column(relation, written, context);
    if source.query.outer_nullable {
        column.nullability = Nullability::Nullable;
    }
    match &source.query.open_reads {
        Some(reads) if reads.sources.is_empty() => traced_if(column, reads.resolved),
        Some(reads) => combined(vec![column, reads.clone()], TransformKind::Expression),
        None => column,
    }
}

/// A column of an open relation, typed when the schema knows that column.
fn open_column(relation: &str, written: &Identifier, context: LineageContext<'_>) -> Lineage {
    let column: Lineage = direct(relation, &written.name, written.quoted);
    let wanted: String = key(written, context);
    let typed: Option<&SchemaColumn> = context
        .schema
        .open_columns(relation)
        .into_iter()
        .flatten()
        .find(|known: &&SchemaColumn| {
            context.profile.same_identifier(
                &context
                    .profile
                    .resolved_identifier(&known.name, known.quoted),
                &wanted,
            )
        });
    match typed {
        Some(known) => Lineage {
            data_type: known.data_type.as_deref().map(Rc::from),
            nullability: known.nullability,
            ..column
        },
        None => column,
    }
}

/// A dotted name bound by its longest relation prefix; unresolved when a shorter reading also names a known column, or when a prefix ends with a relation's name but names it nowhere and no alias reads the first part. A dialect without dotted fields reads only the relation the parts before the last name.
pub(crate) fn name_path_lineage(
    parts: &[&Identifier],
    scope: &LineageScope<'_>,
    context: LineageContext<'_>,
) -> Lineage {
    let fields: bool = dialect_rules(context.profile).dotted_name_reads_fields();
    let readings: Vec<(usize, Lineage, bool)> = (0..parts.len().min(4))
        .rev()
        .filter(|length| fields || *length + 1 == parts.len())
        .filter_map(|length| path_reading(parts, length, scope, context))
        .collect();
    let aliased: bool = readings.iter().any(|(length, _, _)| *length == 1);
    if !aliased
        && (2..parts.len().min(4)).any(|length| misnames_relation(&parts[..length], scope, context))
    {
        return unresolved();
    }
    match readings.as_slice() {
        [] => match scope.outer {
            Some(outer) => name_path_lineage(parts, outer, context),
            None => unresolved(),
        },
        [(length, _, _), shorter @ ..]
            if *length > 1 && shorter.iter().any(|(_, _, known)| *known) =>
        {
            unresolved()
        }
        [(length, lineage, _), ..] => match parts.len() - length {
            1 => lineage.clone(),
            _ => Lineage {
                data_type: lineage
                    .data_type
                    .as_deref()
                    .and_then(|ty| field_type(ty, &parts[length + 1..], context)),
                ..combined(vec![lineage.clone()], TransformKind::Expression)
            },
        },
    }
}

/// The column read when the first `length` parts name a relation here, and whether that relation is known to have it.
fn path_reading(
    parts: &[&Identifier],
    length: usize,
    scope: &LineageScope<'_>,
    context: LineageContext<'_>,
) -> Option<(usize, Lineage, bool)> {
    let written: &Identifier = parts.get(length)?;
    let column: String = key(written, context);
    let Some(last) = length.checked_sub(1) else {
        let known: bool = scope
            .sources
            .iter()
            .any(|source| known(source, &column, context).is_some());
        return unqualified((&column, written), scope, context)
            .map(|lineage| (length, lineage, known));
    };
    let prefix: Vec<String> = parts[..length]
        .iter()
        .map(|part| key(part, context))
        .collect();
    let members: Vec<&ScopeSource> = scope
        .sources
        .iter()
        .filter(|source| match (length, &source.key) {
            (1, Some(key)) => context.profile.same_identifier(key, &prefix[last]),
            _ => names_source(source, &prefix, context),
        })
        .collect();
    let source: &ScopeSource = members.first()?;
    let lineage: Lineage = member_lineage(source, &members, (&column, written), context);
    let offered: bool = members
        .iter()
        .any(|member| known(member, &column, context).is_some());
    Some((length, lineage, offered))
}

/// Whether `prefix` ends with an in-scope relation's name but names that relation nowhere, as `other.shop.products`.
fn misnames_relation(
    prefix: &[&Identifier],
    scope: &LineageScope<'_>,
    context: LineageContext<'_>,
) -> bool {
    let prefix: Vec<String> = prefix.iter().map(|part| key(part, context)).collect();
    scope
        .sources
        .iter()
        .any(|source| match (&source.key, &source.query.resolved_name) {
            (Some(name), Some(_)) => {
                context
                    .profile
                    .same_identifier(name, &prefix[prefix.len() - 1])
                    && !names_source(source, &prefix, context)
            }
            _ => false,
        })
}

/// Whether `prefix` names `source`, a stored relation's omitted schema filled in, as `main.t` names `FROM t`, or the catalog and table of a FROM item that writes its catalog, as `cat.t` names `FROM cat.s.t` whatever `s` is. A catalog written before a relation that omits it names no source, since the default catalog is the database's name: `memory` only in an in-memory database.
fn names_source(source: &ScopeSource, prefix: &[String], context: LineageContext<'_>) -> bool {
    let (Some(name), Some(relation)) = (&source.key, &source.query.resolved_name) else {
        return false;
    };
    let same = |left: &str, right: &str| context.profile.same_identifier(left, right);
    if !prefix.last().is_some_and(|last| same(name, last)) {
        return false;
    }
    if relation_ends(relation, prefix, context) {
        return true;
    }
    let stored: bool = [&source.query.stored_relation, &source.query.open_relation]
        .iter()
        .any(|named| named.as_deref() == Some(relation.as_str()));
    let Some(schema) = dialect_rules(context.profile)
        .default_schema()
        .filter(|_| stored)
    else {
        return false;
    };
    match relation.split('.').collect::<Vec<&str>>().as_slice() {
        [table] => relation_ends(&format!("{schema}.{table}"), prefix, context),
        [catalog, _, table] => {
            matches!(prefix, [first, last] if same(first, catalog) && same(last, table))
        }
        _ => false,
    }
}

/// Whether the dotted, resolved `relation` ends with every part of `prefix`, as `cat.shop.products` ends with `shop.products`.
fn relation_ends(relation: &str, prefix: &[String], context: LineageContext<'_>) -> bool {
    let segments: Vec<&str> = relation.split('.').collect();
    segments.len() >= prefix.len()
        && segments
            .iter()
            .rev()
            .zip(prefix.iter().rev())
            .all(|(segment, part)| context.profile.same_identifier(segment, part))
}

/// The parts of a `NamePath`, or of a qualified column followed by field accesses as other parsers read `s.t.c`.
pub(crate) fn dotted_name(expression: &Expression) -> Option<Vec<&Identifier>> {
    match expression {
        Expression::NamePath(path) => Some(path.parts.iter().collect()),
        Expression::Dot(dot) => {
            let mut parts: Vec<&Identifier> = match &dot.this {
                Expression::Column(column) => {
                    vec![column.table.as_ref()?, &column.name]
                }
                inner @ Expression::Dot(_) => dotted_name(inner)?,
                _ => return None,
            };
            parts.push(&dot.field);
            Some(parts)
        }
        _ => None,
    }
}
