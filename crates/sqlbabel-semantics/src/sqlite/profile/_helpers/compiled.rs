//! The queries SQLite 3.54.1 drops before compiling them: beside a false AND, under an empty IN, or in a CTE nothing compiled reads.

use rustc_hash::FxHashSet;

use sqlbabel_parse::sqlite::scan::models::{NumberKind, Token, TokenKind};
use sqlbabel_syntax::Expression;
use sqlbabel_syntax::ExpressionWalk;
use sqlbabel_syntax::expressions::names::models::Literal;
use sqlbabel_syntax::expressions::operators::models::{BinaryOp, In};
use sqlbabel_syntax::expressions::queries::models::With;

use crate::lineage::constants::UNKNOWN_COLUMN_CODE;
use crate::lineage::main::call::call;
use crate::lineage::models::NameFinding;
use crate::sqlite::profile::constants::{
    FALSE_DIGITS, HEX_PREFIXES, UNKNOWN_WINDOW, UNKNOWN_WINDOW_CODE, ZERO_DIGIT,
};

/// `found` without the unknown-window and unknown-column findings about a query SQLite never compiles; `sql` is the text `statement` was parsed from.
pub(crate) fn compiled_findings(
    statement: &Expression,
    found: Vec<NameFinding>,
    sql: Option<&str>,
) -> Vec<NameFinding> {
    if !found.iter().any(resolved_when_compiled) {
        return found;
    }
    let tokens: Vec<Token> = sql.map(sqlbabel_parse::sqlite::scan).unwrap_or_default();
    let dead: FxHashSet<usize> = uncompiled(statement, &tokens);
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

/// Every node SQLite drops uncompiled, `tokens` being the statement's; a node this cannot show dropped counts as compiled.
fn uncompiled(statement: &Expression, tokens: &[Token]) -> FxHashSet<usize> {
    let dropped: FxHashSet<usize> = statement
        .dfs()
        .flat_map(|node| match node {
            Expression::And(pair) if folds(pair, tokens) => vec![&pair.left, &pair.right],
            Expression::In(test) => emptied(test).into_iter().collect(),
            _ => Vec::new(),
        })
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

/// Whether `sqlite3ExprAnd` folds `pair` to 0: one side is false while parsing and neither calls a function outside a nested query, which would set `EP_HasFunc`.
fn folds(pair: &BinaryOp, tokens: &[Token]) -> bool {
    let first: Option<&Token> = pair
        .span
        .0
        .and_then(|span| tokens.iter().find(|token| token.span.start == span.start));
    let last: Option<&Token> = pair
        .span
        .0
        .and_then(|span| tokens.iter().find(|token| token.span.end == span.end));
    (always_false(&pair.left, first, tokens) || always_false(&pair.right, last, tokens))
        && !calls_function(&pair.left)
        && !calls_function(&pair.right)
}

/// What SQLite's parser makes the constant false, `token` being the node's token when it is one: an integer it reads as 0, a literal tested IS NULL, `x IN ()` dropping x, or an AND it folds.
fn always_false(node: &Expression, token: Option<&Token>, tokens: &[Token]) -> bool {
    match node {
        Expression::Paren(paren) => {
            let inner: Option<&Token> = paren
                .span
                .0
                .and_then(|span| {
                    tokens
                        .iter()
                        .position(|token| token.span.start == span.start)
                })
                .and_then(|opening| tokens.get(opening + 1));
            always_false(&paren.this, inner, tokens)
        }
        Expression::And(pair) => folds(pair, tokens),
        Expression::Literal(literal) => zero_integer(literal, token),
        Expression::IsNull(test) => !test.not && literal_operand(&test.this),
        Expression::Is(pair) | Expression::NullSafeEq(pair) => {
            null(&pair.right) && literal_operand(&pair.left)
        }
        Expression::In(test) => !test.not && emptied(test).is_some(),
        _ => false,
    }
}

/// Whether SQLite reads the number `literal` as the integer 0, `token` being its token: an INTEGER token of zeros, or `0x` and zeros, which `sqlite3GetInt32` reads as 0. A QNUMBER such as `0_0` is not one. Without its token only a single zero counts.
fn zero_integer(literal: &Literal, token: Option<&Token>) -> bool {
    match (literal, token) {
        (Literal::Number(_) | Literal::HexNumber(_) | Literal::HexString(_), Some(token)) => {
            zero_token(token)
        }
        (Literal::Number(digits) | Literal::HexNumber(digits), None) => digits == FALSE_DIGITS,
        _ => false,
    }
}

/// Whether `token` is an INTEGER written with zeros alone after any `0x`.
fn zero_token(token: &Token) -> bool {
    let digits: &str = HEX_PREFIXES
        .iter()
        .find_map(|prefix| token.value.strip_prefix(prefix))
        .unwrap_or(&token.value);
    token.kind == TokenKind::Number(NumberKind::Integer)
        && !digits.is_empty()
        && digits.chars().all(|digit| digit == ZERO_DIGIT)
}

/// Whether `node`, inside parentheses, `+` and `-`, is a literal, which `sqlite3PExprIsNull` folds when testing it for NULL.
fn literal_operand(node: &Expression) -> bool {
    match node {
        Expression::Paren(paren) => literal_operand(&paren.this),
        Expression::Neg(sign) | Expression::Pos(sign) => literal_operand(&sign.this),
        Expression::Literal(_) => true,
        _ => false,
    }
}

/// Whether `node` is NULL inside any parentheses, which `sqlite3PExprIs` reads as a NULL test.
fn null(node: &Expression) -> bool {
    match node {
        Expression::Paren(paren) => null(&paren.this),
        Expression::Null(_) => true,
        _ => false,
    }
}

/// The operand of `x [NOT] IN ()` when it calls no function: SQLite drops it for the constant false, or true after NOT.
fn emptied(test: &In) -> Option<&Expression> {
    (test.expressions.is_empty() && test.query.is_none() && !calls_function(&test.this))
        .then_some(&test.this)
}

/// Whether `node` calls a function outside a nested query: a call, as any built-in the tree names, or LIKE, GLOB, REGEXP, MATCH, `->` or `->>`, which SQLite also parses as calls.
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
        _ => call(node).is_some() || node.children().into_iter().any(calls_function),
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
    let mut read: FxHashSet<String> = named(owner, (&bodies, dropped), with);
    loop {
        let more: FxHashSet<String> = with
            .ctes
            .iter()
            .filter(|cte| read.contains(&cte.alias.name.to_ascii_lowercase()))
            .flat_map(|cte| named(&cte.this, (&FxHashSet::default(), dropped), with))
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

/// The table names under `node`, in lower case, outside the nodes in `skipped` and `dropped`, and not a CTE of a WITH nested in `node` other than `examined`, which hides one of its name.
fn named(
    node: &Expression,
    (skipped, dropped): (&FxHashSet<usize>, &FxHashSet<usize>),
    examined: &With,
) -> FxHashSet<String> {
    let shadowed: FxHashSet<usize> = node
        .dfs()
        .filter_map(owned_with)
        .filter(|(_, with)| !std::ptr::eq(*with, examined))
        .flat_map(|(nested, with)| shadowed_tables(nested, with))
        .collect();
    node.dfs()
        .filter(|node| {
            let at: usize = address(node);
            !skipped.contains(&at) && !dropped.contains(&at) && !shadowed.contains(&at)
        })
        .filter_map(|node| match node {
            Expression::Table(table) => Some(table.name.name.to_ascii_lowercase()),
            _ => None,
        })
        .collect()
}

/// The table references under `nested` that name one of `with`'s CTEs, which SQLite reads there instead of an outer one.
fn shadowed_tables(nested: &Expression, with: &With) -> Vec<usize> {
    let names: FxHashSet<String> = with
        .ctes
        .iter()
        .map(|cte| cte.alias.name.to_ascii_lowercase())
        .collect();
    nested
        .dfs()
        .filter(|node| matches!(node, Expression::Table(table) if names.contains(&table.name.name.to_ascii_lowercase())))
        .map(address)
        .collect()
}
