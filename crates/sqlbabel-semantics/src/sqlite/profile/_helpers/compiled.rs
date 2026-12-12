//! The queries SQLite 3.54.1 drops before compiling them: beside AND 0, or in a CTE nothing compiled reads.

use rustc_hash::FxHashSet;

use sqlbabel_syntax::Expression;
use sqlbabel_syntax::ExpressionWalk;
use sqlbabel_syntax::expressions::names::models::Literal;
use sqlbabel_syntax::expressions::queries::models::With;

use crate::lineage::constants::UNKNOWN_COLUMN_CODE;
use crate::lineage::models::NameFinding;
use crate::sqlite::profile::constants::{FALSE_DIGITS, UNKNOWN_WINDOW, UNKNOWN_WINDOW_CODE};

/// `found` without the unknown-window and unknown-column findings about a query SQLite never compiles.
pub(crate) fn compiled_findings(
    statement: &Expression,
    found: Vec<NameFinding>,
) -> Vec<NameFinding> {
    if !found.iter().any(resolved_when_compiled) {
        return found;
    }
    let dead: FxHashSet<usize> = uncompiled(statement);
    let dead_columns: FxHashSet<(usize, usize)> = statement
        .dfs()
        .filter(|node| dead.contains(&address(node)))
        .filter_map(|node| match node {
            Expression::Column(column) => column.name.span.or(column.span),
            _ => None,
        })
        .map(|span| (span.start, span.end))
        .collect();
    found
        .into_iter()
        .filter(|finding| match finding.code {
            UNKNOWN_COLUMN_CODE => !finding
                .span
                .is_some_and(|span| dead_columns.contains(&(span.start, span.end))),
            _ => !(unknown_window(finding) && dead.contains(&finding.node)),
        })
        .collect()
}

/// A name SQLite resolves only when it compiles the query: a window, or a column found by its span.
fn resolved_when_compiled(finding: &NameFinding) -> bool {
    unknown_window(finding) || finding.code == UNKNOWN_COLUMN_CODE
}

fn unknown_window(finding: &NameFinding) -> bool {
    finding.code == UNKNOWN_WINDOW_CODE && finding.message.starts_with(UNKNOWN_WINDOW)
}

fn address(node: &Expression) -> usize {
    std::ptr::from_ref(node) as usize
}

/// Every node SQLite drops uncompiled; a node this cannot show dropped counts as compiled.
fn uncompiled(statement: &Expression) -> FxHashSet<usize> {
    let dropped: FxHashSet<usize> = statement
        .dfs()
        .filter_map(|node| match node {
            Expression::And(pair) if folds(&pair.left, &pair.right) => {
                Some([&pair.left, &pair.right])
            }
            _ => None,
        })
        .flatten()
        .flat_map(within)
        .collect();
    let unread: Vec<usize> = statement
        .dfs()
        .filter_map(owned_with)
        .flat_map(|(owner, with)| unread(owner, with, &dropped))
        .flat_map(within)
        .collect();
    dropped.into_iter().chain(unread).collect()
}

/// Whether `sqlite3ExprAnd` folds `left AND right` to 0: one side is always false and neither calls a function outside a nested query, which would set `EP_HasFunc`.
fn folds(left: &Expression, right: &Expression) -> bool {
    (always_false(left) || always_false(right)) && !calls_function(left) && !calls_function(right)
}

/// What `sqlite3ExprAnd` folds to 0: the integer literal 0 or 0x0, or an AND it folds. The tree drops digit separators, so a longer run of zeros may be `0_0`, which SQLite does not fold; it counts as compiled.
fn always_false(node: &Expression) -> bool {
    match node {
        Expression::Paren(paren) => always_false(&paren.this),
        Expression::And(pair) => folds(&pair.left, &pair.right),
        Expression::Literal(literal) => match literal.as_ref() {
            Literal::Number(digits) | Literal::HexNumber(digits) => digits == FALSE_DIGITS,
            _ => false,
        },
        _ => false,
    }
}

/// Whether `node` calls a function outside a nested query: a call, or LIKE, GLOB, REGEXP, MATCH, `->` or `->>`, which SQLite also parses as calls.
fn calls_function(node: &Expression) -> bool {
    match node {
        Expression::Function(_)
        | Expression::Like(_)
        | Expression::ILike(_)
        | Expression::Glob(_)
        | Expression::RegexpLike(_)
        | Expression::Match(_)
        | Expression::JSONExtract(_)
        | Expression::JSONExtractScalar(_) => true,
        Expression::Subquery(_)
        | Expression::Exists(_)
        | Expression::Select(_)
        | Expression::Union(_)
        | Expression::Intersect(_)
        | Expression::Except(_) => false,
        _ => node.children().into_iter().any(calls_function),
    }
}

/// `node` and every node under it.
fn within(node: &Expression) -> impl Iterator<Item = usize> + '_ {
    node.dfs().map(address)
}

/// `node` with the WITH clause it owns, if any.
fn owned_with(node: &Expression) -> Option<(&Expression, &With)> {
    let with: Option<&With> = match node {
        Expression::Select(select) => select.with.as_ref(),
        Expression::Union(union) => union.with.as_ref(),
        Expression::Intersect(intersect) => intersect.with.as_ref(),
        Expression::Except(except) => except.with.as_ref(),
        Expression::Insert(insert) => insert.with.as_ref(),
        Expression::Update(update) => update.with.as_ref(),
        Expression::Delete(delete) => delete.with.as_ref(),
        _ => None,
    };
    with.map(|with| (node, with))
}

/// The bodies of `with`'s CTEs no compiled reference reaches; any table of the name counts as one.
fn unread<'s>(
    owner: &'s Expression,
    with: &'s With,
    dropped: &FxHashSet<usize>,
) -> Vec<&'s Expression> {
    let bodies: FxHashSet<usize> = with.ctes.iter().flat_map(|cte| within(&cte.this)).collect();
    let mut read: FxHashSet<String> = named(owner, &bodies, dropped);
    loop {
        let more: FxHashSet<String> = with
            .ctes
            .iter()
            .filter(|cte| read.contains(&cte.alias.name.to_ascii_lowercase()))
            .flat_map(|cte| named(&cte.this, &FxHashSet::default(), dropped))
            .filter(|name| !read.contains(name))
            .collect();
        if more.is_empty() {
            break;
        }
        read.extend(more);
    }
    with.ctes
        .iter()
        .filter(|cte| !read.contains(&cte.alias.name.to_ascii_lowercase()))
        .map(|cte| &cte.this)
        .collect()
}

/// The table names under `node`, in lower case, outside the nodes in `skipped` and `dropped`.
fn named(
    node: &Expression,
    skipped: &FxHashSet<usize>,
    dropped: &FxHashSet<usize>,
) -> FxHashSet<String> {
    node.dfs()
        .filter(|node| !skipped.contains(&address(node)) && !dropped.contains(&address(node)))
        .filter_map(|node| match node {
            Expression::Table(table) => Some(table.name.name.to_ascii_lowercase()),
            _ => None,
        })
        .collect()
}
