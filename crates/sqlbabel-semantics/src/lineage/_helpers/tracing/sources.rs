//! The FROM items of a query level, in order, each with the columns it offers.

use std::ops::Range;
use std::rc::Rc;

use sqlbabel_syntax::Expression;
use sqlbabel_syntax::ExpressionWalk;
use sqlbabel_syntax::expressions::functions::models::Function;
use sqlbabel_syntax::expressions::names::models::{Identifier, Literal, TableRef};
use sqlbabel_syntax::expressions::operators::models::Lateral;
use sqlbabel_syntax::expressions::queries::models::{
    Join, JoinKind, LateralView, Pivot, Select, Unpivot, Values,
};

use crate::dialects::main::dialect_rules::dialect_rules;
use crate::lineage::_helpers::tracing::expressions::expression_lineage;
use crate::lineage::_helpers::tracing::lineages::{
    coerced, combined, constant, direct, merged, unresolved,
};
use crate::lineage::_helpers::tracing::queries::{empty_scope, renamed, resolved_query};
use crate::lineage::_helpers::tracing::resolution::{key, plain_key};
use crate::lineage::_helpers::typing::rules::mapped_timestamp;
use crate::lineage::constants::{
    ARRAY_FUNCTION, IDENTIFIER_FUNCTION, ONE_AGGREGATE, OUTER_LEFT_JOINS, OUTER_RIGHT_JOINS,
    STRUCT_FUNCTION, TABLE_FUNCTION_COLUMNS, TABLE_WRAPPER, UNNEST_FUNCTION,
};
use crate::lineage::models::{
    FromItems, FromPart, Lineage, LineageContext, LineageScope, MergedKey, NamedQuery, Nullability,
    ResolvedQuery, RowReads, SchemaColumn, ScopeSource, ScopedColumn, TransformKind,
};

/// The FROM items of `select` and its joins; a join's keys and outer sides reach its own group.
pub(crate) fn from_sources(
    select: &Select,
    ctes: &[NamedQuery],
    outer: Option<&LineageScope<'_>>,
    context: LineageContext<'_>,
) -> FromItems {
    let mut from = FromItems::default();
    for part in sided_parts(select) {
        from.starts.push(from.sources.len());
        let left: Range<usize> = from.starts[part.left.start]..from.sources.len();
        if part
            .join
            .is_some_and(|join| OUTER_RIGHT_JOINS.contains(&join.kind))
        {
            for key in &mut from.merged {
                if overlaps(&key.sources, &left) {
                    key.column.lineage.nullability = Nullability::Nullable;
                }
            }
        }
        let mut scope = LineageScope {
            sources: std::mem::take(&mut from.sources),
            merged: std::mem::take(&mut from.merged),
            ..empty_scope(ctes, outer)
        };
        let mut added: Vec<ScopeSource> = item_sources(part.item, &scope, context);
        let earlier: usize = scope.sources.len();
        let Some(join) = part.join else {
            from.sources = scope.sources;
            from.merged = scope.merged;
            from.sources.extend(added);
            continue;
        };
        scope.sources.append(&mut added);
        scope.traced.get_mut().clear();
        let (merged, rows) = joined(join, (&scope, left.clone()), context);
        if let Some(alias) = &join.using_alias {
            from.join_aliases
                .push(using_alias_source(alias, (join, &merged), context));
        }
        added = scope.sources.split_off(earlier);
        from.sources = scope.sources;
        from.merged = merged;
        from.rows.absorb(&rows);
        if OUTER_RIGHT_JOINS.contains(&join.kind) {
            from.sources = from
                .sources
                .into_iter()
                .enumerate()
                .map(|(index, source)| match left.contains(&index) {
                    true => outer_nullable(source),
                    false => source,
                })
                .collect();
        }
        if OUTER_LEFT_JOINS.contains(&join.kind) || outer_as_of(join.kind, context) {
            added = added.into_iter().map(outer_nullable).collect();
        }
        from.sources.extend(added);
    }
    from.starts.push(from.sources.len());
    if dialect_rules(context.profile).has_lateral_views() {
        for view in &select.lateral_views {
            let scope = LineageScope {
                sources: std::mem::take(&mut from.sources),
                merged: std::mem::take(&mut from.merged),
                ..empty_scope(ctes, outer)
            };
            let added: ScopeSource = lateral_view_source(view, &scope, context);
            from.sources = scope.sources;
            from.merged = scope.merged;
            from.sources.push(added);
        }
    }
    from
}

/// The FROM items of `select`, then each join's item, with the join that adds it.
fn top_items(select: &Select) -> impl Iterator<Item = (&Expression, Option<&Join>)> {
    select
        .from
        .iter()
        .flat_map(|from| from.expressions.iter())
        .map(|item| (item, None))
        .chain(select.joins.iter().map(|join| (&join.this, Some(join))))
}

/// Every FROM item and joined item of `select`, a parenthesised join's tables and joins in order.
pub(crate) fn from_parts(select: &Select) -> Vec<(&Expression, Option<&Join>)> {
    sided_parts(select)
        .into_iter()
        .map(|part| (part.item, part.join))
        .collect()
}

/// `from_parts`, each with the parts on either side of the join that adds it.
pub(crate) fn sided_parts(select: &Select) -> Vec<FromPart<'_>> {
    let mut parts: Vec<FromPart<'_>> = Vec::new();
    for (item, join) in top_items(select) {
        let added = sided(item, join, 0, parts.len());
        parts.extend(added);
    }
    parts
}

/// Every join of `select`, including those written inside a parenthesised join.
pub(crate) fn every_join(select: &Select) -> Vec<&Join> {
    from_parts(select)
        .into_iter()
        .filter_map(|(_, join)| join)
        .collect()
}

/// A LATERAL VIEW's columns under its alias, untyped; open when it names no columns.
fn lateral_view_source(
    view: &LateralView,
    scope: &LineageScope<'_>,
    context: LineageContext<'_>,
) -> ScopeSource {
    let alias: Option<String> = view.table_alias.as_ref().map(|alias| key(alias, context));
    let (Expression::Function(function), false) = (&view.this, view.column_aliases.is_empty())
    else {
        return ScopeSource {
            key: alias,
            ..opaque_source()
        };
    };
    let names: Vec<&str> = view
        .column_aliases
        .iter()
        .map(|column| column.name.as_str())
        .collect();
    let generated: ScopeSource =
        table_function_source((&function.name, &names), &function.args, scope, context);
    let mut query: ResolvedQuery = Rc::unwrap_or_clone(generated.query);
    query.function_name = query.function_name.filter(|_| alias.is_none());
    let source = ScopeSource {
        query: Rc::new(query),
        key: alias,
    };
    match view.outer {
        true => outer_nullable(source),
        false => source,
    }
}

/// An ASOF JOIN that keeps unmatched left rows, NULL-filling the right, as Snowflake's does.
fn outer_as_of(kind: JoinKind, context: LineageContext<'_>) -> bool {
    kind == JoinKind::AsOf && dialect_rules(context.profile).as_of_keeps_unmatched_left()
}

/// `source` on the side of an outer join that may be NULL-filled: every column it offers may be NULL.
fn outer_nullable(mut source: ScopeSource) -> ScopeSource {
    let query: &mut ResolvedQuery = Rc::make_mut(&mut source.query);
    query.outer_nullable = true;
    for column in Rc::make_mut(&mut query.columns) {
        column.lineage.nullability = Nullability::Nullable;
    }
    source
}

/// The parts of a FROM item numbered from `start`, the first added by `join` after `group_start`.
fn sided<'a>(
    item: &'a Expression,
    join: Option<&'a Join>,
    group_start: usize,
    start: usize,
) -> Vec<FromPart<'a>> {
    let mut parts: Vec<FromPart<'a>> = match item {
        Expression::JoinedTable(joined) if joined.alias.is_none() => {
            let mut parts: Vec<FromPart<'a>> = sided(&joined.left, join, group_start, start);
            for inner in &joined.joins {
                let added = sided(&inner.this, Some(inner), start, start + parts.len());
                parts.extend(added);
            }
            parts
        }
        Expression::Paren(paren) if holds_join(&paren.this) => {
            sided(&paren.this, join, group_start, start)
        }
        _ => vec![FromPart {
            item,
            join,
            left: group_start..start,
            right: start..start,
        }],
    };
    parts[0].right = start..start + parts.len();
    parts
}

/// Whether `item` is a join, in any number of parentheses.
fn holds_join(item: &Expression) -> bool {
    match item {
        Expression::JoinedTable(_) => true,
        Expression::Paren(paren) => holds_join(&paren.this),
        _ => false,
    }
}

/// The source a USING join's alias names: the merged USING columns and no others.
fn using_alias_source(
    alias: &Identifier,
    (join, merged): (&Join, &[MergedKey]),
    context: LineageContext<'_>,
) -> ScopeSource {
    let columns: Vec<ScopedColumn> = join
        .using
        .iter()
        .filter_map(|name| merged_column(&key(name, context), merged, context))
        .collect();
    ScopeSource {
        key: Some(key(alias, context)),
        query: Rc::new(ResolvedQuery {
            columns: Rc::new(columns),
            ..ResolvedQuery::default()
        }),
    }
}

/// The last merged USING column named `wanted`.
fn merged_column(
    wanted: &str,
    merged: &[MergedKey],
    context: LineageContext<'_>,
) -> Option<ScopedColumn> {
    merged
        .iter()
        .rev()
        .find(|merged| context.profile.same_identifier(&merged.column.key, wanted))
        .map(|merged| merged.column.clone())
}

/// Whether two ranges of sources share one.
pub(crate) fn overlaps(first: &Range<usize>, second: &Range<usize>) -> bool {
    first.start < second.end && second.start < first.end
}

/// The merged keys after a join with `left` its left sources, and the columns it decides rows by.
fn joined(
    join: &Join,
    (both, left): (&LineageScope<'_>, Range<usize>),
    context: LineageContext<'_>,
) -> (Vec<MergedKey>, RowReads) {
    let right: &[ScopeSource] = &both.sources[left.end..];
    let reach: Range<usize> = left.start..both.sources.len();
    let left_keys: Vec<ScopedColumn> = both
        .merged
        .iter()
        .filter(|merged| overlaps(&merged.sources, &left))
        .map(|merged| merged.column.clone())
        .collect();
    let left: &[ScopeSource] = &both.sources[left];
    let mut merged_keys: Vec<MergedKey> = both.merged.clone();
    let mut rows: RowReads = RowReads::default();
    for condition in join.on.iter().chain(join.match_condition.iter()) {
        let read: Lineage = expression_lineage(condition, both, context);
        rows.read(&read);
    }
    let names: Vec<String> = match natural(join.kind) {
        true => common_names((&left_keys, left), right, context),
        false => join.using.iter().map(|name| key(name, context)).collect(),
    };
    for name in names {
        let left_side: Lineage = side_column(&left_keys, left, &name, context);
        let right_side: Lineage = side_column(&[], right, &name, context);
        rows.read(&left_side);
        rows.read(&right_side);
        let lineage: Lineage = match join.kind {
            JoinKind::Right | JoinKind::NaturalRight => right_side,
            JoinKind::Full | JoinKind::Outer | JoinKind::NaturalFull => {
                let data_type: Option<Rc<str>> = left_side.data_type.clone().filter(|left| {
                    right_side
                        .data_type
                        .as_ref()
                        .is_some_and(|right| context.profile.same_type(left, right))
                });
                Lineage {
                    data_type,
                    ..combined(vec![left_side, right_side], TransformKind::Expression)
                }
            }
            _ => left_side,
        };
        let column = MergedKey {
            column: ScopedColumn {
                name: name.clone(),
                key: name,
                lineage,
                expression: None,
            },
            sources: reach.clone(),
            earlier: Vec::new(),
        };
        match merged_keys.iter_mut().find(|merged| {
            overlaps(&merged.sources, &reach)
                && context
                    .profile
                    .same_identifier(&merged.column.key, &column.column.key)
        }) {
            Some(merged) => {
                let sources: Range<usize> =
                    merged.sources.start.min(reach.start)..merged.sources.end.max(reach.end);
                let mut earlier: Vec<Range<usize>> = std::mem::take(&mut merged.earlier);
                earlier.push(merged.sources.clone());
                *merged = MergedKey {
                    sources,
                    earlier,
                    ..column
                };
            }
            None => merged_keys.push(column),
        }
    }
    (merged_keys, rows)
}

/// Whether a join is NATURAL, joining on the column names both sides offer.
pub(crate) fn natural(kind: JoinKind) -> bool {
    matches!(
        kind,
        JoinKind::Natural | JoinKind::NaturalLeft | JoinKind::NaturalRight | JoinKind::NaturalFull
    )
}

/// The column names both sides of a NATURAL join know.
fn common_names(
    (merged, left): (&[ScopedColumn], &[ScopeSource]),
    right: &[ScopeSource],
    context: LineageContext<'_>,
) -> Vec<String> {
    let left_names: Vec<String> = merged
        .iter()
        .chain(left.iter().flat_map(|source| source.query.columns.iter()))
        .map(|column| column.key.clone())
        .collect();
    let mut names: Vec<String> = Vec::new();
    for column in right.iter().flat_map(|source| source.query.columns.iter()) {
        if listed(&left_names, &column.key, context) && !listed(&names, &column.key, context) {
            names.push(column.key.clone());
        }
    }
    names
}

/// A join key's lineage on one side: a key merged earlier, else the first column so named.
fn side_column(
    merged: &[ScopedColumn],
    sources: &[ScopeSource],
    name: &str,
    context: LineageContext<'_>,
) -> Lineage {
    merged
        .iter()
        .chain(
            sources
                .iter()
                .flat_map(|source| source.query.columns.iter()),
        )
        .find(|column| context.profile.same_identifier(&column.key, name))
        .map(|column| column.lineage.clone())
        .unwrap_or_else(unresolved)
}

/// The sources one FROM item adds, reading earlier items through `scope`.
pub(crate) fn item_sources(
    item: &Expression,
    scope: &LineageScope<'_>,
    context: LineageContext<'_>,
) -> Vec<ScopeSource> {
    crate::lineage::_helpers::tracing::stack::deeper(|| item_sources_level(item, scope, context))
}

fn item_sources_level(
    item: &Expression,
    scope: &LineageScope<'_>,
    context: LineageContext<'_>,
) -> Vec<ScopeSource> {
    match item {
        Expression::Table(table) => vec![table_source(table, scope, context)],
        Expression::Subquery(subquery) => {
            let outer = if subquery.lateral
                || (!scope.sources.is_empty()
                    && dialect_rules(context.profile).derived_tables_read_left_items())
            {
                Some(scope)
            } else {
                scope.outer
            };
            vec![ScopeSource {
                key: subquery.alias.as_ref().map(|alias| key(alias, context)),
                query: Rc::new(ResolvedQuery {
                    derived: true,
                    ..renamed(
                        resolved_query(&subquery.this, scope.ctes, outer, context),
                        &subquery.column_aliases,
                        context,
                    )
                }),
            }]
        }
        Expression::Alias(alias) if unnested_fields(&alias.this, context).is_some() => {
            let Expression::Function(function) = &alias.this else {
                return vec![opaque_source()];
            };
            vec![ScopeSource {
                key: Some(key(&alias.alias, context)),
                ..open_function_source(function, scope, context)
            }]
        }
        Expression::Alias(alias) => {
            let inner = item_sources(&alias.this, scope, context);
            inner
                .into_iter()
                .map(|source| ScopeSource {
                    key: Some(key(&alias.alias, context)),
                    query: Rc::new(ResolvedQuery {
                        function_name: None,
                        ..renamed(
                            Rc::unwrap_or_clone(source.query),
                            &alias.column_aliases,
                            context,
                        )
                    }),
                })
                .collect()
        }
        Expression::Lateral(lateral) => {
            let alias: Option<String> = lateral_key(lateral, context);
            item_sources(&lateral.this, scope, context)
                .into_iter()
                .map(|mut source| {
                    if alias.is_some() {
                        Rc::make_mut(&mut source.query).function_name = None;
                    }
                    ScopeSource {
                        key: alias.clone().or(source.key),
                        query: source.query,
                    }
                })
                .collect()
        }
        Expression::Function(function) if built_in_columns(&function.name, context).is_some() => {
            let columns = built_in_columns(&function.name, context).unwrap_or_default();
            vec![table_function_source(
                (&function.name, columns),
                &function.args,
                scope,
                context,
            )]
        }
        Expression::Function(function) if function.name.eq_ignore_ascii_case(TABLE_WRAPPER) => {
            function
                .args
                .iter()
                .flat_map(|argument| item_sources(argument, scope, context))
                .collect()
        }
        Expression::Function(function)
            if function.name.eq_ignore_ascii_case(IDENTIFIER_FUNCTION) =>
        {
            vec![opaque_source()]
        }
        Expression::Function(function) if unnested_fields(item, context).is_some() => {
            let fields: Vec<String> = unnested_fields(item, context).unwrap_or_default();
            let names: Vec<&str> = fields.iter().map(String::as_str).collect();
            vec![table_function_source(
                (&function.name, &names),
                &function.args,
                scope,
                context,
            )]
        }
        Expression::Unnest(unnest)
            if unnest.expressions.is_empty()
                && !unnest.with_ordinality
                && unnest.alias.is_none()
                && dialect_rules(context.profile)
                    .bare_unnest_column()
                    .is_some() =>
        {
            let column: &str = dialect_rules(context.profile)
                .bare_unnest_column()
                .unwrap_or_default();
            vec![table_function_source(
                (column, &[column]),
                std::slice::from_ref(&unnest.this),
                scope,
                context,
            )]
        }
        Expression::Function(function) => vec![open_function_source(function, scope, context)],
        Expression::Values(values) => vec![values_source(values, scope, context)],
        Expression::JoinedTable(joined) => {
            let mut sources = item_sources(&joined.left, scope, context);
            for join in &joined.joins {
                sources.extend(item_sources(&join.this, scope, context));
            }
            let alias: Option<String> = joined.alias.as_ref().map(|alias| key(alias, context));
            sources
                .into_iter()
                .map(|source| ScopeSource {
                    key: alias.clone().or(source.key),
                    query: source.query,
                })
                .collect()
        }
        Expression::Paren(paren) => item_sources(&paren.this, scope, context),
        Expression::Annotated(annotated) => item_sources(&annotated.this, scope, context),
        Expression::Pivot(pivot) if !pivot.unpivot => pivot_sources(pivot, scope, context),
        Expression::Unpivot(unpivot) => vec![unpivot_source(unpivot, scope, context)],
        _ => vec![opaque_source()],
    }
}

/// A table function whose columns are unknown: they derive from everything its arguments read.
fn open_function_source(
    function: &Function,
    scope: &LineageScope<'_>,
    context: LineageContext<'_>,
) -> ScopeSource {
    let arguments: Vec<Lineage> = function
        .args
        .iter()
        .map(|argument| expression_lineage(argument, scope, context))
        .collect();
    let reads: Option<Lineage> =
        (!arguments.is_empty()).then(|| combined(arguments, TransformKind::Expression));
    ScopeSource {
        key: None,
        query: Rc::new(ResolvedQuery {
            open: true,
            open_relation: Some(plain_key(&function.name, context)),
            function_name: Some(plain_key(&function.name, context)),
            rows: input_rows(reads.as_ref()),
            open_reads: reads,
            ..ResolvedQuery::default()
        }),
    }
}

/// The fields of BigQuery's `UNNEST([STRUCT(x AS a, ...), ...])`, an unaliased one's columns; an alias also names the element.
fn unnested_fields(node: &Expression, context: LineageContext<'_>) -> Option<Vec<String>> {
    let Expression::Function(unnest) = node else {
        return None;
    };
    let [Expression::Function(array)] = unnest.args.as_slice() else {
        return None;
    };
    let Some(Expression::Function(first)) = array.args.first() else {
        return None;
    };
    let shaped: bool = dialect_rules(context.profile).unnests_struct_fields()
        && unnest.name.eq_ignore_ascii_case(UNNEST_FUNCTION)
        && array.name.eq_ignore_ascii_case(ARRAY_FUNCTION)
        && first.name.eq_ignore_ascii_case(STRUCT_FUNCTION);
    let fields: Vec<String> = first
        .args
        .iter()
        .filter_map(|field| match field {
            Expression::Alias(alias) => Some(alias.alias.name.clone()),
            _ => None,
        })
        .collect();
    (shaped && !fields.is_empty() && fields.len() == first.args.len()).then_some(fields)
}

/// A FROM item lineage does not trace: its columns are unknown and untraced.
fn opaque_source() -> ScopeSource {
    ScopeSource {
        key: None,
        query: Rc::new(ResolvedQuery {
            open: true,
            ..ResolvedQuery::default()
        }),
    }
}

/// A stored relation or CTE a FROM item names; untraced when its catalog joins several parts, as in `m1."a.b".c1.t1`.
fn table_source(
    table: &TableRef,
    scope: &LineageScope<'_>,
    context: LineageContext<'_>,
) -> ScopeSource {
    let name = key(&table.name, context);
    let source_key = Some(
        table
            .alias
            .as_ref()
            .map_or_else(|| name.clone(), |alias| key(alias, context)),
    );
    if table.catalog_parts.len() > 1 {
        return ScopeSource {
            key: source_key,
            ..opaque_source()
        };
    }
    let unqualified = table.schema.is_none() && table.catalog.is_none();
    let cte = scope
        .ctes
        .iter()
        .rev()
        .find(|cte| unqualified && context.profile.same_identifier(&cte.key, &name));
    let resolved_name: String = relation_name(table, context);
    let query = match cte {
        Some(cte) => cte.query.clone(),
        None => base_relation(&resolved_name, context),
    };
    let mut query: ResolvedQuery = renamed(query, &table.column_aliases, context);
    query.written_name = Some(written_name(table));
    query.resolved_name = Some(resolved_name);
    if table.alias.is_none() && unqualified && cte.is_none() && query.open {
        query.function_name = file_stem(&table.name, context);
    }
    ScopeSource {
        key: source_key,
        query: Rc::new(query),
    }
}

/// The name DuckDB gives an unaliased file scan, such as `x` for `'sub/x.csv'`: the file's stem.
fn file_stem(name: &Identifier, context: LineageContext<'_>) -> Option<String> {
    let path: &str = name.name.as_str();
    let file: bool = name.quoted && path.contains(['.', '/', '\\']);
    let stem: &str = path.rsplit(['/', '\\']).next()?.split('.').next()?;
    (dialect_rules(context.profile).names_file_scans_by_stem() && file && !stem.is_empty())
        .then(|| context.profile.resolved_identifier(stem, false))
}

/// The relation's name as written, its parts joined by dots, in lower case.
fn written_name(table: &TableRef) -> String {
    dotted(table, |part: &Identifier| part.name.to_lowercase())
}

/// The relation's name, its parts resolved and joined by dots.
fn relation_name(table: &TableRef, context: LineageContext<'_>) -> String {
    dotted(table, |part: &Identifier| key(part, context))
}

/// The name's parts joined by dots, keeping an omitted `<catalog>..<name>` schema empty.
fn dotted(table: &TableRef, part: impl Fn(&Identifier) -> String) -> String {
    let mut parts: Vec<String> = [
        table.catalog.as_ref(),
        table.schema.as_ref(),
        Some(&table.name),
    ]
    .into_iter()
    .flatten()
    .map(part)
    .collect();
    if table.schema_omitted {
        parts.insert(1, String::new());
    }
    parts.join(".")
}

/// A stored relation: its schema columns, or open with the columns known so far.
fn base_relation(relation: &str, context: LineageContext<'_>) -> ResolvedQuery {
    match context.schema.columns(relation) {
        Some(columns) => ResolvedQuery {
            columns: Rc::new(stored_columns(relation, columns, context)),
            stored_relation: Some(relation.to_owned()),
            ..ResolvedQuery::default()
        },
        None => ResolvedQuery {
            columns: Rc::new(stored_columns(
                relation,
                context.schema.open_columns(relation).unwrap_or_default(),
                context,
            )),
            open: true,
            open_relation: Some(relation.to_owned()),
            ..ResolvedQuery::default()
        },
    }
}

/// The columns a stored relation offers, typed as the schema lists them.
fn stored_columns(
    relation: &str,
    columns: &[SchemaColumn],
    context: LineageContext<'_>,
) -> Vec<ScopedColumn> {
    columns
        .iter()
        .map(|column| ScopedColumn {
            name: column.name.clone(),
            key: context
                .profile
                .resolved_identifier(&column.name, column.quoted),
            expression: None,
            lineage: Lineage {
                data_type: stored_type(column, context),
                nullability: column.nullability,
                ..direct(relation, &column.name, column.quoted)
            },
        })
        .collect()
}

/// A stored column's type; SQL Server's adapter creates SQLBuild's TIMESTAMP as its timestamp type.
fn stored_type(column: &SchemaColumn, context: LineageContext<'_>) -> Option<Rc<str>> {
    let data_type: Rc<str> = Rc::from(column.data_type.as_deref()?);
    Some(
        match dialect_rules(context.profile).maps_stored_timestamps() {
            true => mapped_timestamp(data_type, context),
            false => data_type,
        },
    )
}

/// The columns of a built-in table function, when `name` is one.
fn built_in_columns(name: &str, context: LineageContext<'_>) -> Option<&'static [&'static str]> {
    TABLE_FUNCTION_COLUMNS
        .iter()
        .chain(dialect_rules(context.profile).table_function_columns())
        .find(|(function, _)| name.eq_ignore_ascii_case(function))
        .map(|(_, columns)| *columns)
}

/// A built-in table function: each of its columns derives from everything its arguments read.
fn table_function_source(
    (name, columns): (&str, &[&str]),
    arguments: &[Expression],
    scope: &LineageScope<'_>,
    context: LineageContext<'_>,
) -> ScopeSource {
    let input = combined(
        arguments
            .iter()
            .map(|argument| expression_lineage(argument, scope, context))
            .collect(),
        TransformKind::Expression,
    );
    ScopeSource {
        key: None,
        query: Rc::new(ResolvedQuery {
            columns: Rc::new(
                columns
                    .iter()
                    .map(|column| ScopedColumn {
                        name: (*column).to_owned(),
                        key: plain_key(column, context),
                        lineage: input.clone(),
                        expression: None,
                    })
                    .collect(),
            ),
            rows: input_rows(Some(&input)),
            function_name: Some(plain_key(name, context)),
            ..ResolvedQuery::default()
        }),
    }
}

/// A table function's inputs as the columns deciding its rows: it returns rows per input.
fn input_rows(input: Option<&Lineage>) -> RowReads {
    let mut rows: RowReads = RowReads::default();
    if let Some(input) = input {
        rows.read(input);
    }
    rows
}

/// The row-deciding columns of every source.
fn absorbed(sources: &[ScopeSource]) -> RowReads {
    let mut rows: RowReads = RowReads::default();
    for source in sources {
        rows.absorb(&source.query.rows);
    }
    rows
}

/// A VALUES list as a FROM item.
fn values_source(
    values: &Values,
    scope: &LineageScope<'_>,
    context: LineageContext<'_>,
) -> ScopeSource {
    ScopeSource {
        key: values.alias.as_ref().map(|alias| key(alias, context)),
        query: Rc::new(values_query(values, scope, context)),
    }
}

/// A VALUES list: its n-th column reads the n-th value of every row.
pub(crate) fn values_query(
    values: &Values,
    scope: &LineageScope<'_>,
    context: LineageContext<'_>,
) -> ResolvedQuery {
    let width = values
        .expressions
        .iter()
        .map(|row| row.expressions.len())
        .max()
        .unwrap_or(0);
    let generated = |position: usize| dialect_rules(context.profile).values_column_name(position);
    let columns: Vec<ScopedColumn> = (0..width)
        .map(|position| {
            let name = generated(position);
            ScopedColumn {
                key: plain_key(&name, context),
                name,
                lineage: values_column(values, position, scope, context),
                expression: None,
            }
        })
        .collect();
    let query = ResolvedQuery {
        columns: Rc::new(columns),
        from_values: true,
        ..ResolvedQuery::default()
    };
    renamed(query, &values.column_aliases, context)
}

/// PIVOT: the input's other or GROUP BY columns pass through; each pivoted column aggregates.
pub(crate) fn pivot_sources(
    pivot: &Pivot,
    scope: &LineageScope<'_>,
    context: LineageContext<'_>,
) -> Vec<ScopeSource> {
    let input = LineageScope {
        sources: item_sources(&pivot.this, scope, context),
        ..empty_scope(scope.ctes, scope.outer)
    };
    let simplified: bool = pivot.fields.is_empty();
    let (aggregates, headers): (&[Expression], &[Expression]) = match simplified {
        true => (&pivot.using, &pivot.expressions),
        false => (&pivot.expressions, &pivot.fields),
    };
    let used: Vec<String> = aggregates
        .iter()
        .chain(headers.iter())
        .flat_map(|expression| expression.dfs())
        .filter_map(|node| match node {
            Expression::Column(column) => Some(key(&column.name, context)),
            _ => None,
        })
        .collect();
    let aggregated = combined(
        aggregates
            .iter()
            .map(|aggregate| expression_lineage(aggregate, &input, context))
            .collect(),
        TransformKind::Aggregation,
    );
    let values: Vec<String> = match simplified {
        true => Vec::new(),
        false => headers
            .iter()
            .flat_map(|field| match field {
                Expression::In(within) => within.expressions.iter().collect::<Vec<&Expression>>(),
                _ => Vec::new(),
            })
            .map(|value| pivoted_name(value, aggregates.len(), context))
            .collect(),
    };
    let grouped: Option<Vec<&Expression>> = pivot.group.as_deref().map(|group| match group {
        Expression::Tuple(tuple) => tuple.expressions.iter().collect(),
        Expression::Group(plain)
            if plain.grouping_sets.is_none()
                && plain.cube.is_none()
                && plain.rollup.is_none()
                && plain.totals.is_none()
                && plain.all.is_none() =>
        {
            plain.expressions.iter().collect()
        }
        other => vec![other],
    });
    let (passed, grouped_known): (Vec<ScopedColumn>, bool) = match &grouped {
        Some(grouped) => grouped_columns(grouped, &input.sources, context),
        None => (passed_columns(&input.sources, &used, context), true),
    };
    let dynamic = values.is_empty() || values.iter().any(String::is_empty);
    let mut rows: RowReads = RowReads::default();
    for header in headers {
        let pivoted: &Expression = match header {
            Expression::In(within) => &within.this,
            other => other,
        };
        rows.read(&expression_lineage(pivoted, &input, context));
    }
    for grouping in grouped.iter().flatten() {
        rows.read(&expression_lineage(grouping, &input, context));
    }
    for source in &input.sources {
        rows.absorb(&source.query.rows);
    }
    let pivoted = values.into_iter().map(|name| ScopedColumn {
        key: context.profile.resolved_identifier(&name, true),
        name,
        lineage: aggregated.clone(),
        expression: None,
    });
    let query = ResolvedQuery {
        columns: Rc::new(match dynamic {
            true => passed,
            false => passed.into_iter().chain(pivoted).collect(),
        }),
        open: dynamic || !grouped_known || input.sources.iter().any(|source| source.query.open),
        rows,
        ..ResolvedQuery::default()
    };
    vec![ScopeSource {
        key: pivot.alias.as_ref().map(|alias| key(alias, context)),
        query: Rc::new(renamed(query, &pivot.alias_columns, context)),
    }]
}

/// The input columns a PIVOT's GROUP BY names, and whether it names only known columns.
fn grouped_columns(
    grouped: &[&Expression],
    sources: &[ScopeSource],
    context: LineageContext<'_>,
) -> (Vec<ScopedColumn>, bool) {
    let mut columns: Vec<ScopedColumn> = Vec::new();
    let mut known: bool = true;
    for grouping in grouped {
        let found: Option<&ScopedColumn> = match grouping {
            Expression::Column(column) => {
                let wanted: String = key(&column.name, context);
                sources
                    .iter()
                    .flat_map(|source| source.query.columns.iter())
                    .find(|offered| context.profile.same_identifier(&offered.key, &wanted))
            }
            _ => None,
        };
        match found {
            Some(column) => columns.push(ScopedColumn {
                expression: None,
                ..column.clone()
            }),
            None => known = false,
        }
    }
    (columns, known)
}

/// A pivoted value's column: quoted text in Snowflake, bare where the dialect names pivots bare.
fn pivoted_name(value: &Expression, aggregates: usize, context: LineageContext<'_>) -> String {
    let bare: bool = dialect_rules(context.profile).pivots_name_bare();
    if bare && aggregates != ONE_AGGREGATE {
        return String::new();
    }
    match value {
        Expression::Literal(literal) => match literal.as_ref() {
            Literal::String(text) | Literal::JoinedString(text, _) if bare => text.clone(),
            Literal::String(text) | Literal::JoinedString(text, _) => format!("'{text}'"),
            Literal::Number(text) => text.clone(),
            _ => String::new(),
        },
        Expression::Alias(alias) => alias.alias.name.clone(),
        _ => String::new(),
    }
}

/// UNPIVOT: the name column is constant and the value column reads every unpivoted column.
fn unpivot_source(
    unpivot: &Unpivot,
    scope: &LineageScope<'_>,
    context: LineageContext<'_>,
) -> ScopeSource {
    let input = LineageScope {
        sources: item_sources(&unpivot.this, scope, context),
        ..empty_scope(scope.ctes, scope.outer)
    };
    let unpivoted: Vec<String> = unpivot
        .columns
        .iter()
        .flat_map(|column| column.dfs())
        .filter_map(|node| match node {
            Expression::Column(column) => Some(key(&column.name, context)),
            _ => None,
        })
        .collect();
    let unpivoted_values: Vec<Lineage> = unpivot
        .columns
        .iter()
        .map(|column| expression_lineage(column, &input, context))
        .collect();
    let value: Lineage = coerced(
        merged(unpivoted_values.clone(), context.profile),
        &unpivoted_values,
        context.profile,
    );
    let passed: Vec<ScopedColumn> = passed_columns(&input.sources, &unpivoted, context);
    let generated = [
        (&unpivot.name_column, constant()),
        (&unpivot.value_column, value),
    ]
    .into_iter()
    .map(|(name, lineage)| ScopedColumn {
        name: name.name.clone(),
        key: key(name, context),
        lineage,
        expression: None,
    });
    let query = ResolvedQuery {
        columns: Rc::new(passed.into_iter().chain(generated).collect()),
        open: input.sources.iter().any(|source| source.query.open),
        rows: absorbed(&input.sources),
        ..ResolvedQuery::default()
    };
    ScopeSource {
        key: unpivot.alias.as_ref().map(|alias| key(alias, context)),
        query: Rc::new(renamed(query, &unpivot.alias_columns, context)),
    }
}

/// The key a LATERAL item's alias gives it, when it has one.
fn lateral_key(lateral: &Lateral, context: LineageContext<'_>) -> Option<String> {
    let alias: &String = lateral.alias.as_ref()?;
    Some(
        context
            .profile
            .resolved_identifier(alias, lateral.alias_quoted),
    )
}

/// The n-th column of a VALUES list: it reads the n-th value of every row.
fn values_column(
    values: &Values,
    position: usize,
    scope: &LineageScope<'_>,
    context: LineageContext<'_>,
) -> Lineage {
    let mut read: Vec<Lineage> = Vec::with_capacity(values.expressions.len());
    for row in &values.expressions {
        if let Some(value) = row.expressions.get(position) {
            read.push(expression_lineage(value, scope, context));
        }
    }
    coerced(
        merged(read.clone(), context.profile),
        &read,
        context.profile,
    )
}

/// The columns of `sources` a PIVOT or UNPIVOT passes through: those it does not consume.
fn passed_columns(
    sources: &[ScopeSource],
    consumed: &[String],
    context: LineageContext<'_>,
) -> Vec<ScopedColumn> {
    let mut passed: Vec<ScopedColumn> = Vec::new();
    for column in sources
        .iter()
        .flat_map(|source| source.query.columns.iter())
    {
        if !listed(consumed, &column.key, context) {
            passed.push(ScopedColumn {
                expression: None,
                ..column.clone()
            });
        }
    }
    passed
}

/// Whether `key` is one of `names`.
pub(crate) fn listed(names: &[String], key: &str, context: LineageContext<'_>) -> bool {
    names
        .iter()
        .any(|name| context.profile.same_identifier(name, key))
}
