//! SQLite's compile-time refusals that need no schema, each backed by a recorded SQLite receipt.

use sqlbabel_syntax::Expression;
use sqlbabel_syntax::ExpressionWalk;
use sqlbabel_syntax::expressions::names::models::{Literal, TableRef};
use sqlbabel_syntax::expressions::operators::models::In;
use sqlbabel_syntax::expressions::queries::models::Select;
use sqlbabel_syntax::expressions::statements::models::{Insert, Update};
use sqlbabel_syntax::tokens::models::Span;

use crate::lineage::constants::{SCOPE_PHASE, TYPE_PHASE};
use crate::lineage::models::{LineageContext, NameFinding};
use crate::sqlite::profile::_helpers::functions::{sqlite_arities, sqlite_scalar_only};
use crate::sqlite::profile::constants::{LIKELIHOOD, LIKELIHOOD_MOST};

/// The SQLite refusals anywhere in `statement`, in the order its nodes are walked.
pub(crate) fn statement_rules(
    statement: &Expression,
    context: LineageContext<'_>,
) -> Vec<NameFinding> {
    statement
        .dfs()
        .flat_map(|node| node_rules(node, context))
        .collect()
}

fn node_rules(node: &Expression, context: LineageContext<'_>) -> Vec<NameFinding> {
    match node {
        Expression::Function(function) => {
            call_rules((&function.name, &function.args), context, node)
        }
        Expression::AggregateFunction(function) => {
            call_rules((&function.name, &function.args), context, node)
        }
        Expression::WindowFunction(window) => window_rule(&window.this, context, node),
        Expression::Select(select) => select_rules(select, node),
        Expression::In(test) => in_rule(test, node),
        Expression::Insert(insert) => insert_rule(insert, node),
        Expression::Update(update) => update_rules(update, node),
        _ => Vec::new(),
    }
}

/// A finding about `node`, at `span`.
fn issue(
    (code, phase): (&'static str, u8),
    message: String,
    span: Option<Span>,
    node: &Expression,
) -> NameFinding {
    NameFinding {
        code,
        message,
        span,
        written: String::new(),
        phase,
        node: std::ptr::from_ref(node) as usize,
    }
}

/// Where `at` was written: a call's or a star's own place, when the parse recorded one.
fn location(at: &Expression) -> Option<Span> {
    match at {
        Expression::Function(function) => function.span.0,
        Expression::Star(star) => star.span.0,
        _ => None,
    }
}

fn rule(code: &'static str, message: String, at: &Expression, node: &Expression) -> NameFinding {
    issue((code, SCOPE_PHASE), message, location(at), node)
}

/// `node` without the aliases and parentheses around it.
fn bare(node: &Expression) -> &Expression {
    match node {
        Expression::Alias(alias) => bare(&alias.this),
        Expression::Paren(paren) => bare(&paren.this),
        _ => node,
    }
}

/// How many arguments SQLite counts: `f(*)` takes none.
fn argument_count(arguments: &[Expression]) -> usize {
    match arguments {
        [Expression::Star(star)] if star.table.is_none() => 0,
        _ => arguments.len(),
    }
}

/// How many columns `query` returns, when its select list says so without a schema.
fn query_width(query: &Expression) -> Option<usize> {
    match query {
        Expression::Subquery(subquery) => query_width(&subquery.this),
        Expression::Paren(paren) => query_width(&paren.this),
        Expression::Union(union) => query_width(&union.left),
        Expression::Intersect(intersect) => query_width(&intersect.left),
        Expression::Except(except) => query_width(&except.left),
        Expression::Select(select) => (!select
            .expressions
            .iter()
            .any(|projection| matches!(projection, Expression::Star(_))))
        .then_some(select.expressions.len()),
        _ => None,
    }
}

/// A built-in called with a count no form of it takes, and LIKELIHOOD's probability.
fn call_rules(
    (name, arguments): (&str, &[Expression]),
    context: LineageContext<'_>,
    node: &Expression,
) -> Vec<NameFinding> {
    if context.schema.known_function(name) {
        return Vec::new();
    }
    let count: usize = argument_count(arguments);
    let mut found: Vec<NameFinding> = Vec::new();
    if let Some(arities) = sqlite_arities(name)
        && !arities
            .iter()
            .any(|(least, most)| count >= *least && most.is_none_or(|most| count <= most))
    {
        let expected: Vec<String> = arities
            .iter()
            .map(|(least, most)| match most {
                Some(most) if *most == *least => least.to_string(),
                Some(most) => format!("{least}..{most}"),
                None => format!("{least}+"),
            })
            .collect();
        found.push(issue(
            ("E240", TYPE_PHASE),
            format!(
                "Invalid arity for function '{name}': got {count}, expected {}",
                expected.join(", ")
            ),
            location(node),
            node,
        ));
    }
    if name.eq_ignore_ascii_case(LIKELIHOOD)
        && let [_, probability] = arguments
        && !probability_literal(probability)
    {
        found.push(rule(
            "E246",
            "LIKELIHOOD's second argument must be a floating-point literal from 0.0 to 1.0"
                .to_owned(),
            node,
            node,
        ));
    }
    found
}

/// Whether `node` is a floating-point literal no greater than 1.0, as SQLite's parser reads one.
fn probability_literal(node: &Expression) -> bool {
    match node {
        Expression::Paren(paren) => probability_literal(&paren.this),
        Expression::Literal(literal) => match literal.as_ref() {
            Literal::Number(text) => {
                text.contains(['.', 'e', 'E'])
                    && text
                        .parse::<f64>()
                        .is_ok_and(|value| value <= LIKELIHOOD_MOST)
            }
            _ => false,
        },
        _ => false,
    }
}

/// OVER on a built-in that only a scalar form takes with this many arguments.
fn window_rule(
    call: &Expression,
    context: LineageContext<'_>,
    node: &Expression,
) -> Vec<NameFinding> {
    let (name, arguments) = match call {
        Expression::Function(function) => (&function.name, &function.args),
        Expression::AggregateFunction(function) => (&function.name, &function.args),
        _ => return Vec::new(),
    };
    if context.schema.known_function(name) || !sqlite_scalar_only(name, argument_count(arguments)) {
        return Vec::new();
    }
    vec![rule(
        "E247",
        format!("{name}() may not be used as a window function"),
        call,
        node,
    )]
}

/// `*` with no FROM, and a row value or a sub-select of several columns as a result column.
fn select_rules(select: &Select, node: &Expression) -> Vec<NameFinding> {
    let mut found: Vec<NameFinding> = Vec::new();
    if select.from.is_none()
        && let Some(star) = select
            .expressions
            .iter()
            .find(|projection| matches!(projection, Expression::Star(star) if star.table.is_none()))
    {
        found.push(rule(
            "E241",
            "SELECT * reads no table without a FROM clause".to_owned(),
            star,
            node,
        ));
    }
    for projection in &select.expressions {
        match bare(projection) {
            Expression::Tuple(row) if row.expressions.len() > 1 => found.push(rule(
                "E248",
                "A row value cannot be a result column".to_owned(),
                projection,
                node,
            )),
            subquery @ Expression::Subquery(_) => {
                if let Some(columns) = query_width(subquery).filter(|columns| *columns != 1) {
                    found.push(rule(
                        "E243",
                        format!("Sub-select returns {columns} columns, expected 1"),
                        projection,
                        node,
                    ));
                }
            }
            _ => {}
        }
    }
    found
}

/// IN with a sub-select whose width differs from the tested value's.
fn in_rule(test: &In, node: &Expression) -> Vec<NameFinding> {
    let Some(query) = &test.query else {
        return Vec::new();
    };
    let expected: usize = match bare(&test.this) {
        Expression::Tuple(row) => row.expressions.len(),
        _ => 1,
    };
    match query_width(query) {
        Some(columns) if columns != expected => vec![rule(
            "E243",
            format!("Sub-select returns {columns} columns, expected {expected}"),
            node,
            node,
        )],
        _ => Vec::new(),
    }
}

/// An INSERT column list that DEFAULT VALUES or a SELECT of known width does not fill one for one.
fn insert_rule(insert: &Insert, node: &Expression) -> Vec<NameFinding> {
    let columns: usize = insert.columns.len();
    if columns == 0 {
        return Vec::new();
    }
    let values: Option<usize> = match &insert.query {
        _ if insert.default_values => Some(0),
        Some(query) => query_width(query),
        None => None,
    };
    match values {
        Some(values) if values != columns => vec![issue(
            ("E242", SCOPE_PHASE),
            format!("{values} values for {columns} columns"),
            insert.table.name.span,
            node,
        )],
        _ => Vec::new(),
    }
}

/// The name a table goes by in its statement: its alias, else its own name.
fn reference_name(table: &TableRef) -> &str {
    table
        .alias
        .as_ref()
        .map_or(&table.name.name, |alias| &alias.name)
}

/// The UPDATE target named again in FROM, and a row assignment its sub-select does not fill.
fn update_rules(update: &Update, node: &Expression) -> Vec<NameFinding> {
    let mut found: Vec<NameFinding> = Vec::new();
    let target: &str = reference_name(&update.table);
    let items = update
        .from_clause
        .iter()
        .flat_map(|from| from.expressions.iter())
        .chain(update.from_joins.iter().map(|join| &join.this));
    for item in items {
        if let Expression::Table(table) = item
            && reference_name(table).eq_ignore_ascii_case(target)
        {
            found.push(issue(
                ("E244", SCOPE_PHASE),
                format!("The UPDATE target '{target}' cannot be named again in FROM"),
                table
                    .alias
                    .as_ref()
                    .map_or(table.name.span, |alias| alias.span),
                node,
            ));
        }
    }
    for assignment in &update.assignments {
        if let Expression::Tuple(pair) = assignment
            && let [Expression::Tuple(targets), source] = pair.expressions.as_slice()
            && matches!(bare(source), Expression::Subquery(_))
            && let Some(values) = query_width(bare(source))
            && values != targets.expressions.len()
        {
            found.push(rule(
                "E245",
                format!(
                    "{} columns assigned {values} values",
                    targets.expressions.len()
                ),
                source,
                node,
            ));
        }
    }
    found
}
