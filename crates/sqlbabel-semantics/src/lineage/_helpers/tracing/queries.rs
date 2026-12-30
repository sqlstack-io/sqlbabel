//! The outputs of a query, set operation or CTE, with their lineage.

use std::cell::RefCell;
use std::rc::Rc;

use rustc_hash::FxHashSet;
use sqlbabel_syntax::Expression;
use sqlbabel_syntax::ExpressionWalk;
use sqlbabel_syntax::expressions::names::models::{Identifier, Literal, Star};
use sqlbabel_syntax::expressions::queries::models::{
    Cte, NamedWindow, OrderBy, Select, Subquery, Union, With,
};
use sqlbabel_syntax::tokens::models::Span;

use crate::dialects::main::dialect_rules::dialect_rules;
use crate::lineage::_helpers::checks::families::expression_family;
use crate::lineage::_helpers::checks::scope_rules::{RuleLevel, order_by_all};
use crate::lineage::_helpers::tracing::expressions::{expression_lineage, is_aggregate};
use crate::lineage::_helpers::tracing::lineages::{
    coerced, combined, set_merged, traced_if, unresolved,
};
use crate::lineage::_helpers::tracing::resolution::{key, plain_key};
use crate::lineage::_helpers::tracing::reuse::{
    Reach, Reuse, holds_aggregate, keep_reach, kept_reach, level_traces, reused, reused_items,
    reusing, worked,
};
use crate::lineage::_helpers::tracing::sources::{
    from_sources, listed, pivot_sources, values_query,
};
use crate::lineage::_helpers::typing::nested;
use crate::lineage::_helpers::typing::rules::filtered_non_null;
use crate::lineage::constants::{
    COLUMNS_FUNCTION, ORDINAL_BASE, RECURSION_LIMIT, SQL_STAR, SUBTOTAL_GROUPINGS,
    UNNAMED_CHARACTERS, UNNEST_FUNCTION,
};
use crate::lineage::main::unnest_depth::unnest_depth;
use crate::lineage::models::{
    Engine, Family, FromItems, Lineage, LineageContext, LineageScope, MergedKey, NamedQuery,
    Nullability, ResolvedQuery, RowReads, ScopeSource, ScopedColumn, TransformKind, ValueEvidence,
};

/// The outputs of `query`, with `ctes` in reach and `outer` the enclosing level.
pub(crate) fn resolved_query(
    query: &Expression,
    ctes: &[NamedQuery],
    outer: Option<&LineageScope<'_>>,
    context: LineageContext<'_>,
) -> ResolvedQuery {
    let resolve = || {
        worked();
        crate::lineage::_helpers::tracing::stack::deeper(|| {
            resolved_query_level(query, ctes, outer, context)
        })
    };
    match outer {
        None => reused(query, ctes, resolve),
        Some(_) => resolve(),
    }
}

fn resolved_query_level(
    query: &Expression,
    ctes: &[NamedQuery],
    outer: Option<&LineageScope<'_>>,
    context: LineageContext<'_>,
) -> ResolvedQuery {
    if query.own_parse_only_clause().is_some() {
        return ResolvedQuery {
            open: true,
            rows: RowReads {
                lost: true,
                ..RowReads::default()
            },
            ..ResolvedQuery::default()
        };
    }
    match query {
        Expression::Select(select) => select_query((select, &[]), ctes, outer, context),
        Expression::Subquery(subquery) if takes_clauses(subquery) => match clauses_within(query) {
            (Expression::Select(select), after) => {
                select_query((select, &after), ctes, outer, context)
            }
            (inner, after) => {
                let mut query: ResolvedQuery = resolved_query(inner, ctes, outer, context);
                let own: Option<&OrderBy> = match inner {
                    Expression::Union(node) if node.limit.is_none() && node.offset.is_none() => {
                        node.order_by.as_ref()
                    }
                    Expression::Intersect(node)
                        if node.limit.is_none() && node.offset.is_none() =>
                    {
                        node.order_by.as_ref()
                    }
                    Expression::Except(node) if node.limit.is_none() && node.offset.is_none() => {
                        node.order_by.as_ref()
                    }
                    _ => None,
                };
                let mut levels: Vec<(Option<&OrderBy>, bool)> = vec![(own, false)];
                levels.extend(after.iter().map(|node| clause_level(node)));
                for order in deciding(&levels) {
                    for read in output_reads(&order_keys(Some(order)), &query.columns, context) {
                        query.rows.read(&read);
                    }
                }
                query
            }
        },
        Expression::Union(union) if union.by_name => {
            let ctes = with_ctes(union.with.as_ref(), ctes, outer, context);
            let sides: (&Expression, &Expression) = (&union.left, &union.right);
            set_operation(sides, (&ctes, outer), context, SetSides::ByName)
        }
        Expression::Union(union) => {
            let ctes = with_ctes(union.with.as_ref(), ctes, outer, context);
            let branches: Vec<ResolvedQuery> = union_branches(union)
                .into_iter()
                .map(|branch| resolved_query(branch, &ctes, outer, context))
                .collect();
            let mut query: ResolvedQuery = positional(branches, context);
            if union.limit.is_some() || union.offset.is_some() {
                let order: Vec<&Expression> = order_keys(union.order_by.as_ref());
                for read in output_reads(&order, &query.columns, context) {
                    query.rows.read(&read);
                }
            }
            query
        }
        Expression::Intersect(intersect) => {
            let ctes = with_ctes(intersect.with.as_ref(), ctes, outer, context);
            let sides: (&Expression, &Expression) = (&intersect.left, &intersect.right);
            set_operation(sides, (&ctes, outer), context, SetSides::Intersect)
        }
        Expression::Except(except) => {
            let ctes = with_ctes(except.with.as_ref(), ctes, outer, context);
            let sides: (&Expression, &Expression) = (&except.left, &except.right);
            set_operation(sides, (&ctes, outer), context, SetSides::Left)
        }
        Expression::Subquery(subquery) => renamed(
            resolved_query(&subquery.this, ctes, outer, context),
            &subquery.column_aliases,
            context,
        ),
        Expression::Paren(paren) => resolved_query(&paren.this, ctes, outer, context),
        Expression::Annotated(annotated) => resolved_query(&annotated.this, ctes, outer, context),
        Expression::Values(values) => {
            let scope = empty_scope(ctes, outer);
            values_query(values, &scope, context)
        }
        Expression::Pivot(pivot) if !pivot.unpivot => {
            let ctes = with_ctes(pivot.with.as_ref(), ctes, outer, context);
            let scope = empty_scope(&ctes, outer);
            pivot_sources(pivot, &scope, context)
                .into_iter()
                .next()
                .map_or_else(ResolvedQuery::default, |source| {
                    Rc::unwrap_or_clone(source.query)
                })
        }
        _ => ResolvedQuery {
            open: true,
            ..ResolvedQuery::default()
        },
    }
}

/// A level that reads no FROM item, with `ctes` in reach and `outer` the enclosing level.
pub(crate) fn empty_scope<'a>(
    ctes: &'a [NamedQuery],
    outer: Option<&'a LineageScope<'a>>,
) -> LineageScope<'a> {
    LineageScope {
        sources: Vec::new(),
        ctes,
        outer,
        aliases: Vec::new(),
        lambda_names: Vec::new(),
        merged: Vec::new(),
        windows: Vec::new(),
        non_null: Vec::new(),
        traced: RefCell::default(),
        shared: None,
        starts: Vec::new(),
        join_aliases: Vec::new(),
    }
}

/// `query`'s outputs renamed by a column alias list; a DuckDB VALUES list all renamed is judged.
pub(crate) fn renamed(
    query: ResolvedQuery,
    aliases: &[Identifier],
    context: LineageContext<'_>,
) -> ResolvedQuery {
    if aliases.is_empty() {
        return query;
    }
    let columns: Vec<ScopedColumn> = Rc::unwrap_or_clone(query.columns)
        .into_iter()
        .enumerate()
        .map(|(position, column)| match aliases.get(position) {
            Some(alias) => ScopedColumn {
                name: alias.name.clone(),
                key: key(alias, context),
                lineage: column.lineage,
                expression: column.expression,
            },
            None => column,
        })
        .collect();
    let from_values: bool = query.from_values
        && !(dialect_rules(context.profile).full_alias_list_ends_values()
            && aliases.len() >= columns.len());
    ResolvedQuery {
        columns: Rc::new(columns),
        stored_relation: None,
        from_values,
        ..query
    }
}

/// Which sides of a set operation its rows and values come from.
#[derive(Clone, Copy, PartialEq, Eq)]
enum SetSides {
    ByName,
    Intersect,
    Left,
}

fn set_operation(
    (left, right): (&Expression, &Expression),
    (ctes, outer): (&[NamedQuery], Option<&LineageScope<'_>>),
    context: LineageContext<'_>,
    sides: SetSides,
) -> ResolvedQuery {
    let left = resolved_query(left, ctes, outer, context);
    let right = resolved_query(right, ctes, outer, context);
    let mut rows: RowReads = left.rows.clone();
    rows.absorb(&right.rows);
    if matches!(sides, SetSides::Left | SetSides::Intersect) {
        for column in right.columns.iter() {
            rows.read(&column.lineage);
        }
    }
    let query: ResolvedQuery = match sides {
        SetSides::Left => left_typed_by_both(left, &right, context),
        SetSides::ByName => by_name(left, right, context),
        SetSides::Intersect => positional(vec![left, right], context),
    };
    ResolvedQuery {
        rows,
        columns: without_expressions(query.columns),
        ..query
    }
}

/// `columns` without the projection items that defined them, as a set operation's outputs.
fn without_expressions(columns: Rc<Vec<ScopedColumn>>) -> Rc<Vec<ScopedColumn>> {
    Rc::new(
        Rc::unwrap_or_clone(columns)
            .into_iter()
            .map(|column| ScopedColumn {
                expression: None,
                ..column
            })
            .collect(),
    )
}

/// EXCEPT's columns: values and rows from the left, each typed as both branches combine.
fn left_typed_by_both(
    mut left: ResolvedQuery,
    right: &ResolvedQuery,
    context: LineageContext<'_>,
) -> ResolvedQuery {
    for (column, other) in Rc::make_mut(&mut left.columns)
        .iter_mut()
        .zip(right.columns.iter())
    {
        let merged = set_merged(
            vec![column.lineage.clone(), other.lineage.clone()],
            context.profile,
        );
        let left_branch: Lineage = column.lineage.clone();
        column.lineage.data_type = merged.data_type;
        if merged.evidence == ValueEvidence::MixedList {
            column.lineage.evidence = merged.evidence;
        }
        column.lineage = coerced(column.lineage.clone(), &[left_branch], context.profile);
    }
    left
}

/// The branches of a chain of positional UNIONs, in order, so they merge in one pass.
fn union_branches(union: &Union) -> Vec<&Expression> {
    let mut branches: Vec<&Expression> = vec![&union.right];
    let mut left: &Expression = &union.left;
    while let Expression::Union(inner) = left {
        if inner.by_name || inner.with.is_some() || inner.result_clause.is_some() {
            break;
        }
        branches.push(&inner.right);
        left = &inner.left;
    }
    branches.push(left);
    branches.reverse();
    branches
}

/// Queries' columns merged by position: the first query's names, every branch's values and rows.
fn positional(queries: Vec<ResolvedQuery>, context: LineageContext<'_>) -> ResolvedQuery {
    let open: bool = queries.iter().any(|query| query.open);
    let mut rows: RowReads = RowReads::default();
    let mut branches: Vec<std::vec::IntoIter<ScopedColumn>> = Vec::with_capacity(queries.len());
    for query in queries {
        rows.absorb(&query.rows);
        branches.push(Rc::unwrap_or_clone(query.columns).into_iter());
    }
    let Some((first, others)) = branches.split_first_mut() else {
        return ResolvedQuery::default();
    };
    let mut columns: Vec<ScopedColumn> = Vec::new();
    for column in first {
        let mut parts: Vec<Lineage> = vec![column.lineage];
        let mut complete: bool = true;
        for other in others.iter_mut() {
            match other.next() {
                Some(other) => parts.push(other.lineage),
                None => complete = false,
            }
        }
        columns.push(ScopedColumn {
            lineage: traced_if(set_merged(parts, context.profile), complete),
            expression: None,
            ..column
        });
    }
    ResolvedQuery {
        columns: Rc::new(columns),
        open,
        rows,
        ..ResolvedQuery::default()
    }
}

/// A set operation matching columns by name: the left's, then the right's it lacks.
fn by_name(
    left: ResolvedQuery,
    right: ResolvedQuery,
    context: LineageContext<'_>,
) -> ResolvedQuery {
    let open = left.open || right.open;
    let mut columns: Vec<ScopedColumn> = Rc::unwrap_or_clone(left.columns);
    let mut matched: Vec<bool> = vec![false; columns.len()];
    for mut other in Rc::unwrap_or_clone(right.columns) {
        match columns
            .iter()
            .position(|column| context.profile.same_identifier(&column.key, &other.key))
        {
            Some(position) => {
                let column: &mut ScopedColumn = &mut columns[position];
                column.lineage =
                    set_merged(vec![column.lineage.clone(), other.lineage], context.profile);
                matched[position] = true;
            }
            None => {
                if !left.open {
                    other.lineage.nullability = Nullability::Nullable;
                }
                columns.push(other);
            }
        }
    }
    if !right.open {
        for (column, _) in columns
            .iter_mut()
            .zip(&matched)
            .filter(|(_, matched)| !**matched)
        {
            column.lineage.nullability = Nullability::Nullable;
        }
    }
    ResolvedQuery {
        columns: Rc::new(columns),
        open,
        ..ResolvedQuery::default()
    }
}

/// The CTEs in reach inside a query with `with`: the enclosing ones, then its own, or as kept.
pub(crate) fn with_ctes<'a>(
    with: Option<&With>,
    ctes: &'a [NamedQuery],
    outer: Option<&LineageScope<'_>>,
    context: LineageContext<'_>,
) -> Reach<'a> {
    let Some(with) = with else {
        return Reach::Borrowed(ctes);
    };
    if outer.is_none()
        && let Some(kept) = kept_reach(with, ctes)
    {
        return Reach::Kept(kept);
    }
    Reach::Owned(ctes_reach(with, (ctes, outer), context, |_, _| false))
}

/// `with_ctes`, showing `visit` each CTE with what its body reads, a DuckDB recursive one itself.
pub(crate) fn with_ctes_visiting<'a>(
    with: Option<&With>,
    (ctes, outer): (&'a [NamedQuery], Option<&LineageScope<'_>>),
    context: LineageContext<'_>,
    visit: impl FnMut(&Cte, &[NamedQuery]) -> bool,
) -> Reach<'a> {
    let Some(with) = with else {
        return Reach::Borrowed(ctes);
    };
    let reach: Vec<NamedQuery> = ctes_reach(with, (ctes, outer), context, visit);
    match outer {
        None => keep_reach(with, ctes, reach),
        Some(_) => Reach::Owned(reach),
    }
}

/// The enclosing CTEs, then each of `with`'s in order, each shown to `visit`.
fn ctes_reach(
    with: &With,
    (ctes, outer): (&[NamedQuery], Option<&LineageScope<'_>>),
    context: LineageContext<'_>,
    mut visit: impl FnMut(&Cte, &[NamedQuery]) -> bool,
) -> Vec<NamedQuery> {
    let mut reach: Vec<NamedQuery> = ctes.to_vec();
    for cte in &with.ctes {
        let _reuse: Reuse = reusing(&reach);
        let name = key(&cte.alias, context);
        let reads_own: bool = reads_itself(cte, &name, context);
        let mut query: ResolvedQuery = match with.recursive || reads_own {
            true => recursive_query(cte, (&name, &reach), outer, context),
            false => renamed(
                resolved_query(&cte.this, &reach, outer, context),
                &cte.columns,
                context,
            ),
        };
        query.open |= !cte.search_cycle.is_empty();
        let sees_itself: bool =
            reads_own && dialect_rules(context.profile).self_reading_ctes_see_themselves();
        let faulted: bool = match sees_itself {
            true => {
                let mut own: Vec<NamedQuery> = reach.clone();
                own.retain(|named| named.key != name);
                own.push(NamedQuery {
                    key: name.clone(),
                    query: query.clone(),
                });
                visit(cte, &own)
            }
            false if reads_own => visit(cte, &without(&reach, &name)),
            false => visit(cte, &reach),
        };
        query.faulted = faulted;
        reach.retain(|named| named.key != name);
        reach.push(NamedQuery { key: name, query });
    }
    reach
}

/// Whether a CTE's body reads the CTE itself, as Snowflake allows without RECURSIVE.
fn reads_itself(cte: &Cte, name: &str, context: LineageContext<'_>) -> bool {
    cte.this.dfs().any(|node| match node {
        Expression::Table(table) => {
            table.schema.is_none()
                && table.catalog.is_none()
                && context
                    .profile
                    .same_identifier(&key(&table.name, context), name)
        }
        _ => false,
    })
}

/// `reach` without the CTEs named `name`, which a CTE reading itself hides from its own body.
fn without(reach: &[NamedQuery], name: &str) -> Vec<NamedQuery> {
    reach
        .iter()
        .filter(|named| named.key != name)
        .cloned()
        .collect()
}

/// A recursive CTE: its anchor, then each iteration merged in; DuckDB keeps the anchor's types.
fn recursive_query(
    cte: &Cte,
    (name, reach): (&str, &[NamedQuery]),
    outer: Option<&LineageScope<'_>>,
    context: LineageContext<'_>,
) -> ResolvedQuery {
    let anchor: Option<&Expression> = match &cte.this {
        Expression::Union(union) => Some(&union.left),
        _ => None,
    };
    let Some(anchor) = anchor else {
        return untraced(resolved_query(&cte.this, reach, outer, context));
    };
    let mut current: ResolvedQuery = renamed(
        resolved_query(anchor, reach, outer, context),
        &cte.columns,
        context,
    );
    let anchor_types: Vec<Option<Rc<str>>> = current
        .columns
        .iter()
        .map(|column| column.lineage.data_type.clone())
        .collect();
    for _ in 0..RECURSION_LIMIT {
        let mut iteration: Vec<NamedQuery> = without(reach, name);
        iteration.push(NamedQuery {
            key: name.to_owned(),
            query: current.clone(),
        });
        let next: ResolvedQuery = renamed(
            resolved_query(&cte.this, &iteration, outer, context),
            &cte.columns,
            context,
        );
        let mut joined: ResolvedQuery = positional(vec![current.clone(), next], context);
        if dialect_rules(context.profile).recursion_keeps_anchor_types() {
            for (column, data_type) in Rc::make_mut(&mut joined.columns)
                .iter_mut()
                .zip(&anchor_types)
            {
                column.lineage.data_type.clone_from(data_type);
            }
        }
        if same_lineage(&joined, &current) {
            return joined;
        }
        current = joined;
    }
    untraced(current)
}

fn same_lineage(left: &ResolvedQuery, right: &ResolvedQuery) -> bool {
    left.rows == right.rows
        && left.columns.len() == right.columns.len()
        && left
            .columns
            .iter()
            .zip(right.columns.iter())
            .all(|(left, right)| left.lineage == right.lineage)
}

/// `query` with every column marked untraced.
fn untraced(query: ResolvedQuery) -> ResolvedQuery {
    let columns: Vec<ScopedColumn> = Rc::unwrap_or_clone(query.columns)
        .into_iter()
        .map(|column| ScopedColumn {
            lineage: traced_if(column.lineage, false),
            ..column
        })
        .collect();
    ResolvedQuery {
        columns: Rc::new(columns),
        ..query
    }
}

/// The scope a SELECT's own clauses read: its FROM items, merged keys, windows and filters.
pub(crate) fn level_scope<'a>(
    select: &'a Select,
    ctes: &'a [NamedQuery],
    outer: Option<&'a LineageScope<'a>>,
    context: LineageContext<'_>,
) -> LineageScope<'a> {
    level_scope_and_rows(select, ctes, outer, context).0
}

fn level_scope_and_rows<'a>(
    select: &'a Select,
    ctes: &'a [NamedQuery],
    outer: Option<&'a LineageScope<'a>>,
    context: LineageContext<'_>,
) -> (LineageScope<'a>, RowReads) {
    let FromItems {
        sources,
        merged,
        rows,
        starts,
        join_aliases,
    } = match outer {
        None => reused_items(std::ptr::from_ref(select) as usize, ctes, || {
            from_sources(select, ctes, None, context)
        }),
        Some(_) => from_sources(select, ctes, outer, context),
    };
    let mut scope = LineageScope {
        sources,
        merged,
        starts,
        join_aliases,
        ..empty_scope(ctes, outer)
    };
    scope.windows = named_windows(select.windows.iter().flatten(), &scope, context);
    scope.non_null = filtered_non_null(select, context);
    scope.traced.get_mut().clear();
    if outer.is_none() {
        scope.shared = Some(level_traces(std::ptr::from_ref(select) as usize, ctes));
    }
    (scope, rows)
}

/// DuckDB's COLUMNS selector in either reader representation.
fn columns_selector(projection: &Expression) -> Option<&Expression> {
    let inner = match projection {
        Expression::Columns(columns) if columns.unpack.is_none() => columns.this.as_ref(),
        Expression::Function(call)
            if call.name.eq_ignore_ascii_case(COLUMNS_FUNCTION)
                && call.qualified_name.is_empty()
                && call.args.len() == 1 =>
        {
            &call.args[0]
        }
        _ => return None,
    };
    Some(inner)
}

fn expands_projection(projection: &Expression) -> bool {
    let inner = unwrapped_projection(projection);
    columns_selector(inner).is_some()
        || matches!(inner, Expression::Function(call) if call.name.eq_ignore_ascii_case(UNNEST_FUNCTION) && call.qualified_name.is_empty())
}

/// A literal has its own expression per field; a typed column supplies all fields.
type Unnested<'a> = (String, &'a Expression, Option<String>);

/// DuckDB UNNEST fields, empty for an unknown shape and absent for a single list output.
fn unnest_fields<'a>(
    projection: &'a Expression,
    scope: &LineageScope<'_>,
    context: LineageContext<'_>,
) -> Option<Vec<Unnested<'a>>> {
    let Expression::Function(call) = projection else {
        return None;
    };
    if !call.name.eq_ignore_ascii_case(UNNEST_FUNCTION) || !call.qualified_name.is_empty() {
        return None;
    }
    let argument = unwrapped_projection(call.args.first()?);
    match (argument, call.args.len()) {
        (Expression::Struct(value), 1) => Some(
            value
                .fields
                .iter()
                .map(|(name, field)| (name.clone().unwrap_or_default(), field, None))
                .collect(),
        ),
        (Expression::MapFunc(value), 1) if value.curly_brace_syntax && !value.with_map_keyword => {
            Some(
                value
                    .keys
                    .iter()
                    .zip(&value.values)
                    .map(|(key, field)| {
                        let name = match unannotated(key) {
                            Expression::Literal(literal) => match literal.as_ref() {
                                Literal::String(name) => name.as_str(),
                                _ => "",
                            },
                            Expression::Column(column) if column.table.is_none() => {
                                &column.name.name
                            }
                            _ => "",
                        };
                        (name.to_owned(), field, None)
                    })
                    .collect(),
            )
        }
        _ => {
            let read = expression_lineage(argument, scope, context);
            let depth = unnest_depth(&call.args);
            let family = expression_family(argument, scope, context);
            let recursive = depth != Some(1);
            if recursive && read.evidence == ValueEvidence::MixedList {
                return Some(Vec::new());
            }
            if family != Family::Struct
                && !read.evidence.is_struct()
                && !(recursive && (family == Family::Array || read.evidence == ValueEvidence::List))
            {
                return None;
            }
            let fields = depth
                .and_then(|levels| nested::fields(read.data_type.as_deref()?, levels, context));
            match fields {
                None => Some(Vec::new()),
                Some(fields) if fields.is_empty() => None,
                Some(fields) => Some(
                    fields
                        .into_iter()
                        .map(|(name, ty)| (name, argument, Some(ty)))
                        .collect(),
                ),
            }
        }
    }
}

/// Keep DuckDB's expansion path out of the ordinary projection loop.
#[cold]
#[inline(never)]
fn expanded_columns<'a>(
    select: &Select,
    scope: LineageScope<'a>,
    query: ResolvedQuery,
    context: LineageContext<'_>,
) -> (LineageScope<'a>, ResolvedQuery, Vec<Lineage>) {
    project_columns::<true>(select, scope, query, context)
}

#[inline(always)]
fn project_columns<'a, const EXPAND: bool>(
    select: &Select,
    mut scope: LineageScope<'a>,
    mut query: ResolvedQuery,
    context: LineageContext<'_>,
) -> (LineageScope<'a>, ResolvedQuery, Vec<Lineage>) {
    let mut ungrouped: Vec<Lineage> = Vec::new();
    let mut aggregated: Vec<bool> = Vec::new();
    for projection in &select.expressions {
        let projection = unannotated(projection);
        let inner = unwrapped_projection(projection);
        let selector = if EXPAND {
            columns_selector(inner)
        } else {
            None
        };
        if selector.is_some()
            && (matches!(projection, Expression::Alias(_))
                || !matches!(selector, Some(Expression::Star(_))))
        {
            query.open = true;
            query.rows.lost = true;
            break;
        }
        if let Expression::Star(star) = selector.unwrap_or(projection) {
            let mut expanded = expanded_star(star, &scope, context);
            if selector.is_some() {
                if expanded.open {
                    query.open = true;
                    query.rows.lost = true;
                    break;
                }
                for column in Rc::make_mut(&mut expanded.columns) {
                    if matches!(
                        column.lineage.evidence,
                        ValueEvidence::List | ValueEvidence::MixedList
                    ) && !column.name.is_empty()
                    {
                        continue;
                    }
                    column.lineage.evidence = ValueEvidence::expansion(
                        column.lineage.evidence.is_struct(),
                        column.name.is_empty(),
                    );
                }
            }
            let star_range = projection.source_span();
            query.open |= expanded.open;
            query.open_relation = query.open_relation.or(expanded.open_relation);
            query.open_reads = query.open_reads.or(expanded.open_reads);
            query.outer_nullable |= expanded.outer_nullable;
            ungrouped.extend(expanded.columns.iter().map(|column| column.lineage.clone()));
            aggregated.extend(expanded.columns.iter().map(|_| false));
            Rc::make_mut(&mut query.columns).extend(
                Rc::unwrap_or_clone(expanded.columns)
                    .into_iter()
                    .map(|column| ScopedColumn {
                        expression: column.expression.or(star_range),
                        ..column
                    }),
            );
            continue;
        }
        if EXPAND && let Some(fields) = unnest_fields(inner, &scope, context) {
            let mut names = FxHashSet::default();
            if fields.is_empty()
                || fields
                    .iter()
                    .any(|(name, _, _)| name.is_empty() || !names.insert(name.to_ascii_lowercase()))
            {
                query.open = true;
                query.rows.read(&expression_lineage(inner, &scope, context));
                query.rows.lost = true;
                break;
            }
            for (name, field, data_type) in fields {
                let mut lineage = expression_lineage(field, &scope, context);
                if let Some(ty) = data_type {
                    lineage = combined(vec![lineage], TransformKind::Expression);
                    lineage.data_type = Some(Rc::from(ty));
                }
                query.rows.rows_of(&lineage);
                if !holds_aggregate(field, context) {
                    ungrouped.push(lineage.clone());
                }
                aggregated.push(is_aggregate(unwrapped_projection(field), context));
                Rc::make_mut(&mut query.columns).push(ScopedColumn {
                    key: plain_key(&name, context),
                    name,
                    lineage,
                    expression: item_range(field),
                });
            }
            continue;
        }
        let column = ScopedColumn {
            name: output_name(projection, context),
            key: output_key(projection, context),
            lineage: expression_lineage(projection, &scope, context),
            expression: item_range(projection),
        };
        query.rows.rows_of(&column.lineage);
        if !holds_aggregate(projection, context) {
            ungrouped.push(column.lineage.clone());
        }
        scope.aliases.push(column.clone());
        scope.traced.get_mut().clear();
        aggregated.push(is_aggregate(inner, context));
        Rc::make_mut(&mut query.columns).push(column);
    }
    if subtotals(select) {
        for (column, aggregate) in Rc::make_mut(&mut query.columns).iter_mut().zip(&aggregated) {
            if !aggregate {
                column.lineage.nullability = Nullability::Nullable;
            }
        }
    }
    (scope, query, ungrouped)
}

fn select_query(
    (select, after): (&Select, &[&Subquery]),
    ctes: &[NamedQuery],
    outer: Option<&LineageScope<'_>>,
    context: LineageContext<'_>,
) -> ResolvedQuery {
    let ctes = with_ctes(select.with.as_ref(), ctes, outer, context);
    let (mut scope, rows) = level_scope_and_rows(select, &ctes, outer, context);
    let found: Vec<(String, Lineage)> = after_windows(after, &scope, context);
    scope.windows.extend(found);
    let mut query = ResolvedQuery {
        rows,
        ..ResolvedQuery::default()
    };
    for source in &scope.sources {
        query.rows.absorb(&source.query.rows);
    }
    let (scope, mut query, ungrouped) = if Engine::of(context) == Engine::DuckDB
        && select.expressions.iter().any(expands_projection)
    {
        expanded_columns(select, scope, query, context)
    } else {
        project_columns::<false>(select, scope, query, context)
    };
    for filter in row_filters(select) {
        query
            .rows
            .read(&expression_lineage(filter, &scope, context));
    }
    let grouped_all: bool = select
        .group_by
        .as_ref()
        .is_some_and(|group| group.all == Some(true));
    if grouped_all {
        for read in &ungrouped {
            query.rows.read(read);
        }
    }
    let grouping = select
        .group_by
        .iter()
        .flat_map(|group| group.expressions.iter());
    let mut keys: Vec<&Expression> = Vec::new();
    for order in ordering(select, after) {
        if Engine::of(context) == Engine::Databricks
            && order_by_all(
                order,
                RuleLevel {
                    scope: &scope,
                    context,
                },
            )
        {
            for column in query.columns.iter() {
                query.rows.read(&column.lineage);
            }
            query.rows.lost |= query.open;
        } else {
            keys.extend(order_keys(Some(order)));
        }
    }
    for item in grouping.chain(keys) {
        let read: Lineage = match ordinal(item) {
            Some(position) => output_at(&query.columns, position),
            None => expression_lineage(item, &scope, context),
        };
        query.rows.read(&read);
    }
    query
}

/// Whether the level groups by ROLLUP, CUBE or GROUPING SETS, whose subtotal rows NULL the keys.
fn subtotals(select: &Select) -> bool {
    select
        .group_by
        .iter()
        .flat_map(|group| group.expressions.iter())
        .flat_map(|item| item.dfs())
        .any(subtotal_grouping)
}

fn subtotal_grouping(node: &Expression) -> bool {
    match node {
        Expression::Rollup(_) | Expression::Cube(_) | Expression::GroupingSets(_) => true,
        Expression::Function(function) => {
            SUBTOTAL_GROUPINGS.contains(&function.name.to_ascii_uppercase().as_str())
        }
        _ => false,
    }
}

/// A projection without its alias, parentheses or annotations.
fn unwrapped_projection(mut projection: &Expression) -> &Expression {
    loop {
        projection = match projection {
            Expression::Alias(alias) => &alias.this,
            Expression::Paren(paren) => &paren.this,
            Expression::Annotated(annotated) => &annotated.this,
            _ => return projection,
        };
    }
}

/// The ORDER BY keys that decide rows of `select` with the clauses of the nodes `after` it.
fn ordering<'a>(select: &'a Select, after: &[&'a Subquery]) -> Vec<&'a OrderBy> {
    let limited: bool = select.limit.is_some()
        || select.offset.is_some()
        || select.top.is_some()
        || select.fetch.is_some();
    let mut levels: Vec<(Option<&OrderBy>, bool)> = vec![(select.order_by.as_ref(), limited)];
    levels.extend(after.iter().map(|node| clause_level(node)));
    deciding(&levels)
}

/// The ORDER BY keys of `levels`, innermost first, that a LIMIT or OFFSET at or outside them follows.
fn deciding<'a>(levels: &[(Option<&'a OrderBy>, bool)]) -> Vec<&'a OrderBy> {
    let outermost: Option<usize> = levels.iter().rposition(|(_, limited)| *limited);
    levels
        .iter()
        .take(outermost.map_or(0, |index| index + 1))
        .filter_map(|(order, _)| *order)
        .collect()
}

/// A subquery node's ORDER BY, and whether a LIMIT or OFFSET follows it.
fn clause_level(node: &Subquery) -> (Option<&OrderBy>, bool) {
    (
        node.order_by.as_ref(),
        node.limit.is_some() || node.offset.is_some(),
    )
}

/// Whether `node` is an unaliased subquery node holding clauses written after its parentheses.
pub(crate) fn takes_clauses(node: &Subquery) -> bool {
    node.alias.is_none()
        && (node.order_by.is_some()
            || node.limit.is_some()
            || node.offset.is_some()
            || node.sort_by.is_some()
            || node.cluster_by.is_some()
            || node.distribute_by.is_some()
            || node.windows.is_some())
}

/// The query within `query`'s parentheses and unaliased subquery nodes, and those nodes, innermost first.
pub(crate) fn clauses_within(query: &Expression) -> (&Expression, Vec<&Subquery>) {
    let mut nodes: Vec<&Subquery> = Vec::new();
    let mut inner: &Expression = query;
    loop {
        inner = match inner {
            Expression::Paren(paren) => &paren.this,
            Expression::Subquery(node) if node.alias.is_none() => {
                nodes.push(node);
                &node.this
            }
            _ => break,
        };
    }
    nodes.reverse();
    (inner, nodes)
}

/// What ORDER BY keys read: an ordinal or output name reads that output, else nothing traced.
fn output_reads(
    keys: &[&Expression],
    columns: &[ScopedColumn],
    context: LineageContext<'_>,
) -> Vec<Lineage> {
    keys.iter()
        .map(|item| match (ordinal(item), unannotated(item)) {
            (Some(position), _) => output_at(columns, position),
            (None, Expression::Column(column)) if column.table.is_none() => {
                named_output(columns, &key(&column.name, context), context)
            }
            (None, _) => unresolved(),
        })
        .collect()
}

/// The lineage of the output named `name`, untraced when there is none.
fn named_output(columns: &[ScopedColumn], name: &str, context: LineageContext<'_>) -> Lineage {
    match columns
        .iter()
        .find(|output| context.profile.same_identifier(&output.key, name))
    {
        Some(output) => output.lineage.clone(),
        None => unresolved(),
    }
}

/// The keys of an ORDER BY, when there is one.
fn order_keys(order: Option<&OrderBy>) -> Vec<&Expression> {
    match order {
        Some(order) => order
            .expressions
            .iter()
            .map(|ordered| &ordered.this)
            .collect(),
        None => Vec::new(),
    }
}

/// The 0-based output a positional `n` in GROUP BY or ORDER BY names.
fn ordinal(item: &Expression) -> Option<usize> {
    let Expression::Literal(literal) = unannotated(item) else {
        return None;
    };
    let Literal::Number(text) = literal.as_ref() else {
        return None;
    };
    match text.parse::<usize>() {
        Ok(number) => number.checked_sub(ORDINAL_BASE),
        Err(_) => None,
    }
}

/// The lineage of the output at `position`, untraced when there is none.
fn output_at(columns: &[ScopedColumn], position: usize) -> Lineage {
    columns
        .get(position)
        .map_or_else(unresolved, |column| column.lineage.clone())
}

/// The expressions that decide a level's rows: WHERE, HAVING, QUALIFY and CONNECT BY.
fn row_filters(select: &Select) -> Vec<&Expression> {
    let mut filters: Vec<&Expression> = Vec::new();
    filters.extend(select.where_clause.iter().map(|clause| &clause.this));
    filters.extend(select.having.iter().map(|clause| &clause.this));
    filters.extend(select.qualify.iter().map(|clause| &clause.this));
    if let Some(connect) = &select.connect {
        filters.extend(connect.start.iter());
        filters.push(&connect.connect);
    }
    filters
}

/// What each named window's partitions and orders read.
fn named_windows<'w>(
    named: impl IntoIterator<Item = &'w NamedWindow>,
    scope: &LineageScope<'_>,
    context: LineageContext<'_>,
) -> Vec<(String, Lineage)> {
    let mut windows: Vec<(String, Lineage)> = Vec::new();
    for window in named {
        let mut read: Vec<Lineage> = Vec::new();
        for partition in &window.spec.partition_by {
            read.push(expression_lineage(partition, scope, context));
        }
        for order in &window.spec.order_by {
            read.push(expression_lineage(&order.this, scope, context));
        }
        windows.push((
            key(&window.name, context),
            combined(read, TransformKind::Expression),
        ));
    }
    windows
}

/// What each named window written after a query's parentheses reads, in `scope`.
pub(crate) fn after_windows(
    after: &[&Subquery],
    scope: &LineageScope<'_>,
    context: LineageContext<'_>,
) -> Vec<(String, Lineage)> {
    let windows = after.iter().flat_map(|node| node.windows.iter().flatten());
    named_windows(windows, scope, context)
}

/// The columns a star selects (a bare star's merged join keys once each), EXCLUDE etc. applied; open when its qualifier names no FROM item, as a struct column's `s.*` does.
pub(crate) fn expanded_star(
    star: &Star,
    scope: &LineageScope<'_>,
    context: LineageContext<'_>,
) -> ResolvedQuery {
    let qualifier = star.table.as_ref().map(|table| key(table, context));
    let named = |level: &LineageScope<'_>| -> bool {
        level.sources.iter().any(|source| {
            matches!((&qualifier, &source.key), (Some(qualifier), Some(key))
                if context.profile.same_identifier(key, qualifier))
        })
    };
    let mut owner: &LineageScope<'_> = scope;
    while qualifier.is_some() && !named(owner) {
        let Some(outer) = owner.outer else {
            owner = scope;
            break;
        };
        owner = outer;
    }
    let scope: &LineageScope<'_> = owner;
    let selected: Vec<(usize, &ScopeSource)> = scope
        .sources
        .iter()
        .enumerate()
        .filter(|(_, source)| match (&qualifier, &source.key) {
            (None, _) => true,
            (Some(qualifier), Some(key)) => context.profile.same_identifier(key, qualifier),
            (Some(_), None) => false,
        })
        .collect();
    let excluded: Vec<String> = star
        .except
        .iter()
        .flatten()
        .map(|name| key(name, context))
        .collect();
    let keys: Vec<&MergedKey> = match qualifier {
        None => scope.merged.iter().collect(),
        Some(_) => Vec::new(),
    };
    let open: Vec<&ScopeSource> = selected
        .iter()
        .map(|(_, source)| *source)
        .filter(|source| source.query.open)
        .collect();
    let mut columns: Vec<ScopedColumn> = Vec::new();
    let offered: Vec<ScopedColumn> = match dialect_rules(context.profile).star_keys_in_place() {
        true => keys_in_place(&keys, &selected, context),
        false => keys_first(&keys, &selected, context),
    };
    for column in &offered {
        if !listed(&excluded, &column.key, context) {
            columns.push(star_column(column, star, scope, context));
        }
    }
    let only: Option<&ScopeSource> = match open.as_slice() {
        [only] => Some(only),
        _ => None,
    };
    ResolvedQuery {
        columns: Rc::new(columns),
        open: !open.is_empty() || (qualifier.is_some() && selected.is_empty()),
        open_relation: only.and_then(|only| only.query.open_relation.clone()),
        stored_relation: None,
        from_values: false,
        written_name: None,
        resolved_name: None,
        function_name: None,
        open_reads: only.and_then(|only| only.query.open_reads.clone()),
        rows: RowReads::default(),
        outer_nullable: only.is_some_and(|only| only.query.outer_nullable),
        derived: false,
        faulted: false,
    }
}

/// The columns a bare star offers with each merged key first in its join, hiding its sources' own.
fn keys_first(
    keys: &[&MergedKey],
    selected: &[(usize, &ScopeSource)],
    context: LineageContext<'_>,
) -> Vec<ScopedColumn> {
    let mut columns: Vec<ScopedColumn> = Vec::new();
    for (index, source) in selected {
        columns.extend(
            keys.iter()
                .filter(|key| key.sources.start == *index)
                .map(|key| key.column.clone()),
        );
        columns.extend(
            source
                .query
                .columns
                .iter()
                .filter(|column| covering(keys, *index, column, context).is_none())
                .cloned(),
        );
    }
    columns
}

/// The columns a bare star offers with each merged key where its join first offers it.
fn keys_in_place(
    keys: &[&MergedKey],
    selected: &[(usize, &ScopeSource)],
    context: LineageContext<'_>,
) -> Vec<ScopedColumn> {
    let mut columns: Vec<ScopedColumn> = Vec::new();
    let mut placed: Vec<&MergedKey> = Vec::new();
    for (index, source) in selected {
        for key in keys.iter().filter(|key| key.sources.start == *index) {
            let offered: bool = selected
                .iter()
                .any(|(at, source)| key.sources.contains(at) && offers_key(source, key, context));
            if !offered {
                columns.push(key.column.clone());
            }
        }
        for column in source.query.columns.iter() {
            match covering(keys, *index, column, context) {
                Some(key) if placed.iter().any(|done| std::ptr::eq(*done, key)) => {}
                Some(key) => {
                    placed.push(key);
                    columns.push(ScopedColumn {
                        name: column.name.clone(),
                        key: column.key.clone(),
                        lineage: key.column.lineage.clone(),
                        expression: None,
                    });
                }
                None => columns.push(column.clone()),
            }
        }
    }
    columns
}

/// Whether `source` offers a column named as merged `key`.
fn offers_key(source: &ScopeSource, key: &MergedKey, context: LineageContext<'_>) -> bool {
    source.query.columns.iter().any(|column| {
        context
            .profile
            .same_identifier(&column.key, &key.column.key)
    })
}

/// The merged key that stands in for `column` of the source at `index`, if any.
fn covering<'k>(
    keys: &[&'k MergedKey],
    index: usize,
    column: &ScopedColumn,
    context: LineageContext<'_>,
) -> Option<&'k MergedKey> {
    keys.iter().copied().find(|key| {
        key.sources.contains(&index)
            && context
                .profile
                .same_identifier(&key.column.key, &column.key)
    })
}

fn star_column(
    column: &ScopedColumn,
    star: &Star,
    scope: &LineageScope<'_>,
    context: LineageContext<'_>,
) -> ScopedColumn {
    let same = |name: &Identifier| {
        context
            .profile
            .same_identifier(&key(name, context), &column.key)
    };
    if let Some(replacement) = star
        .replace
        .iter()
        .flatten()
        .find(|alias| same(&alias.alias))
    {
        return ScopedColumn {
            lineage: expression_lineage(&replacement.this, scope, context),
            expression: replacement.this.source_span(),
            ..column.clone()
        };
    }
    match star.rename.iter().flatten().find(|(old, _)| same(old)) {
        Some((_, new)) => ScopedColumn {
            name: new.name.clone(),
            key: key(new, context),
            lineage: column.lineage.clone(),
            expression: None,
        },
        None => ScopedColumn {
            expression: None,
            ..column.clone()
        },
    }
}

/// An output's name: its alias, its column, the dialect's name for it or Snowflake's generated one.
fn output_name(projection: &Expression, context: LineageContext<'_>) -> String {
    match projection {
        Expression::Alias(alias) => alias.alias.name.clone(),
        Expression::Column(column) => column.name.name.clone(),
        _ => match dialect_rules(context.profile).unaliased_name(projection) {
            Some(name) => name,
            None => snowflake_name(projection, context).unwrap_or_default(),
        },
    }
}

/// Snowflake's name for unaliased text, `AMOUNT::INT`; none where spacing or quotes may differ.
fn snowflake_name(projection: &Expression, context: LineageContext<'_>) -> Option<String> {
    let span = projection.source_span()?;
    let text: String = context
        .sql?
        .chars()
        .skip(span.start)
        .take(span.end.checked_sub(span.start)?)
        .collect();
    let plain = !text.is_empty()
        && !text
            .chars()
            .any(|character| character.is_whitespace() || UNNAMED_CHARACTERS.contains(&character));
    plain.then(|| text.to_uppercase())
}

pub(crate) fn output_key(projection: &Expression, context: LineageContext<'_>) -> String {
    match projection {
        Expression::Alias(alias) => key(&alias.alias, context),
        Expression::Column(column) => key(&column.name, context),
        _ => plain_key(&output_name(projection, context), context),
    }
}

/// The expression a comment annotation wraps; a typed marker is kept, as it types its value.
pub(crate) fn unannotated(expression: &Expression) -> &Expression {
    match expression {
        Expression::Annotated(annotated)
            if annotated.type_assertion.is_none() && annotated.type_like.is_none() =>
        {
            unannotated(&annotated.this)
        }
        _ => expression,
    }
}

/// Whether the outermost level of `query` (a set operation's first branch) projects a star.
pub(crate) fn projects_star(query: &Expression) -> bool {
    match query {
        Expression::Select(select) => select.expressions.iter().any(is_star),
        Expression::Union(set) => projects_star(&set.left),
        Expression::Intersect(set) => projects_star(&set.left),
        Expression::Except(set) => projects_star(&set.left),
        Expression::Subquery(subquery) => projects_star(&subquery.this),
        Expression::Annotated(annotated) => projects_star(&annotated.this),
        _ => false,
    }
}

/// Whether a projection is `*` or `t.*`, past aliases, annotations and parentheses.
fn is_star(projection: &Expression) -> bool {
    match projection {
        Expression::Star(_) => true,
        Expression::Column(column) => column.name.name == SQL_STAR,
        Expression::Alias(alias) => is_star(&alias.this),
        Expression::Annotated(annotated) => is_star(&annotated.this),
        Expression::Paren(paren) => is_star(&paren.this),
        _ => false,
    }
}

/// A select item's source range; a column's runs from its qualifier, which some parsers' column span omits.
fn item_range(projection: &Expression) -> Option<Span> {
    let qualifier = match projection {
        Expression::Column(column) => column.table.as_ref().and_then(|table| table.span),
        _ => None,
    };
    match (qualifier, projection.source_span()) {
        (Some(qualifier), Some(name)) => Some(qualifier.through(name)),
        (_, range) => range,
    }
}
