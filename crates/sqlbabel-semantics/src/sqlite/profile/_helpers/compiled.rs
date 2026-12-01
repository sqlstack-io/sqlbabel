//! The queries SQLite 3.54.1 drops before compiling them: beside AND 0, or in a CTE nothing compiled reads.

use rustc_hash::FxHashSet;

use sqlbabel_syntax::Expression;
use sqlbabel_syntax::ExpressionWalk;
use sqlbabel_syntax::expressions::names::models::Literal;
use sqlbabel_syntax::expressions::queries::models::With;

use crate::lineage::models::NameFinding;
use crate::sqlite::profile::constants::{UNKNOWN_WINDOW, UNKNOWN_WINDOW_CODE};

/// `found` without the unknown-window findings about a query SQLite never compiles.
pub(crate) fn compiled_findings(
    statement: &Expression,
    found: Vec<NameFinding>,
) -> Vec<NameFinding> {
    if !found.iter().any(unknown_window) {
        return found;
    }
    let dead: FxHashSet<usize> = uncompiled(statement);
    found
        .into_iter()
        .filter(|finding| !(unknown_window(finding) && dead.contains(&finding.node)))
        .collect()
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
            Expression::And(pair) if always_false(&pair.left) || always_false(&pair.right) => {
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

/// What `sqlite3ExprAnd` folds to 0: an unsigned integer literal 0, or an AND with such a side.
fn always_false(node: &Expression) -> bool {
    match node {
        Expression::Paren(paren) => always_false(&paren.this),
        Expression::And(pair) => always_false(&pair.left) || always_false(&pair.right),
        Expression::Literal(literal) => match literal.as_ref() {
            Literal::Number(text) | Literal::HexNumber(text) => {
                !text.is_empty() && text.bytes().all(|byte| byte == b'0')
            }
            _ => false,
        },
        _ => false,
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
