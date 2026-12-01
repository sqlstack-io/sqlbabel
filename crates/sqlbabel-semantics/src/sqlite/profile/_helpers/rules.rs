//! SQLite's compile-time refusals that need no schema, each backed by a recorded SQLite receipt.

use sqlbabel_syntax::Expression;
use sqlbabel_syntax::ExpressionWalk;
use sqlbabel_syntax::expressions::names::models::{Identifier, Literal, TableRef};
use sqlbabel_syntax::expressions::operators::models::In;
use sqlbabel_syntax::expressions::queries::models::Select;
use sqlbabel_syntax::expressions::statements::models::{Insert, Update};
use sqlbabel_syntax::tokens::models::Span;
use sqlbabel_syntax::traversal::types::AstNode;

use crate::lineage::constants::{SCOPE_PHASE, TYPE_PHASE};
use crate::lineage::models::{LineageContext, NameFinding};
use crate::sqlite::profile::_helpers::functions::{sqlite_arities, sqlite_scalar_only};
use crate::sqlite::profile::constants::{LIKELIHOOD, LIKELIHOOD_MOST};

/// Which checks SQLite makes where the walk is: widths and row values only where it codes them.
#[derive(Clone, Copy)]
struct Reach {
    /// Whether SQLite codes the expressions here.
    coded: bool,
    /// Whether SQLite codes the result list of a query here.
    results: bool,
}

const CODED: Reach = Reach {
    coded: true,
    results: true,
};

/// The SQLite refusals in what `statement` compiles now: not a view, trigger or column default.
pub(crate) fn statement_rules(
    statement: &Expression,
    context: LineageContext<'_>,
) -> Vec<NameFinding> {
    match statement {
        Expression::CreateView(_) | Expression::CreateTrigger(_) => Vec::new(),
        Expression::CreateTable(create) => create
            .as_select
            .as_ref()
            .map_or_else(Vec::new, |query| visit(query, CODED, context)),
        _ => visit(statement, CODED, context),
    }
}

/// The refusals in `node` and the children SQLite compiles, in walk order.
fn visit(node: &Expression, reach: Reach, context: LineageContext<'_>) -> Vec<NameFinding> {
    let skipped: Vec<usize> = uncompiled(node);
    let mut found: Vec<NameFinding> = node_rules(node, reach, context);
    for child in node.children() {
        if !skipped.contains(&address(child)) {
            found.extend(visit(child, child_reach(node, child, reach), context));
        }
    }
    found
}

fn address(node: &Expression) -> usize {
    std::ptr::from_ref(node) as usize
}

/// The children SQLite may not compile: CTE bodies, unread ones never, and unused named windows.
fn uncompiled(node: &Expression) -> Vec<usize> {
    let mut skipped: Vec<usize> = Vec::new();
    let with = match node {
        Expression::Select(select) => select.with.as_ref(),
        Expression::Union(union) => union.with.as_ref(),
        Expression::Intersect(intersect) => intersect.with.as_ref(),
        Expression::Except(except) => except.with.as_ref(),
        Expression::Insert(insert) => insert.with.as_ref(),
        Expression::Update(update) => update.with.as_ref(),
        Expression::Delete(delete) => delete.with.as_ref(),
        _ => None,
    };
    skipped.extend(
        with.iter()
            .flat_map(|with| &with.ctes)
            .map(|cte| address(&cte.this)),
    );
    if let Expression::Select(select) = node {
        for window in select.windows.iter().flatten() {
            window.visit_syntax_untracked(&mut |child| skipped.push(address(child)), &mut |_| {});
        }
    }
    skipped
}

/// How far SQLite codes `child`: an EXISTS or FROM sub-select's result list may never be coded.
fn child_reach(node: &Expression, child: &Expression, reach: Reach) -> Reach {
    let address: usize = address(child);
    if folded(node) || sort_keys(node).any(|key| self::address(key) == address) {
        return Reach {
            coded: false,
            results: reach.results,
        };
    }
    match node {
        Expression::Exists(_) => Reach {
            coded: reach.coded,
            results: false,
        },
        Expression::Subquery(_)
        | Expression::Paren(_)
        | Expression::Union(_)
        | Expression::Intersect(_)
        | Expression::Except(_) => reach,
        Expression::Select(select) => {
            let derived: bool = select
                .from
                .iter()
                .flat_map(|from| &from.expressions)
                .chain(select.joins.iter().map(|join| &join.this))
                .any(|source| self::address(source) == address);
            if select
                .expressions
                .iter()
                .any(|projection| self::address(projection) == address)
            {
                Reach {
                    coded: reach.coded && reach.results,
                    results: true,
                }
            } else {
                Reach {
                    coded: reach.coded,
                    results: !derived,
                }
            }
        }
        Expression::Update(update) => Reach {
            coded: reach.coded,
            results: !update
                .from_clause
                .iter()
                .flat_map(|from| &from.expressions)
                .chain(update.from_joins.iter().map(|join| &join.this))
                .any(|source| self::address(source) == address),
        },
        _ => Reach {
            coded: reach.coded,
            results: true,
        },
    }
}

/// Whether `node` is an AND or OR beside a constant, whose other side SQLite may drop uncoded.
fn folded(node: &Expression) -> bool {
    let constant = |side: &Expression| match bare(side) {
        Expression::Boolean(_) => true,
        Expression::Literal(literal) => matches!(literal.as_ref(), Literal::Number(_)),
        _ => false,
    };
    match node {
        Expression::And(pair) | Expression::Or(pair) => {
            constant(&pair.left) || constant(&pair.right)
        }
        _ => false,
    }
}

/// The ORDER BY keys of a query, which SQLite drops uncoded when the order cannot matter.
fn sort_keys(node: &Expression) -> impl Iterator<Item = &Expression> {
    let order = match node {
        Expression::Select(select) => select.order_by.as_ref(),
        Expression::Union(union) => union.order_by.as_ref(),
        Expression::Intersect(intersect) => intersect.order_by.as_ref(),
        Expression::Except(except) => except.order_by.as_ref(),
        _ => None,
    };
    order
        .into_iter()
        .flat_map(|order| &order.expressions)
        .map(|key| &key.this)
}

fn node_rules(node: &Expression, reach: Reach, context: LineageContext<'_>) -> Vec<NameFinding> {
    match node {
        Expression::Function(function) => {
            call_rules((&function.name, &function.args), context, node)
        }
        Expression::AggregateFunction(function) => {
            call_rules((&function.name, &function.args), context, node)
        }
        Expression::WindowFunction(window) => window_rule(&window.this, context, node),
        Expression::Select(select) => select_rules(select, reach, node),
        Expression::In(test) if reach.coded => in_rule(test, node),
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

/// `*` with no FROM, a coded call over a window the query does not define, and in a coded
/// result list a row value or a sub-select of several columns.
fn select_rules(select: &Select, reach: Reach, node: &Expression) -> Vec<NameFinding> {
    let mut found: Vec<NameFinding> = Vec::new();
    if reach.coded {
        for child in node.children() {
            unknown_windows(child, select, node, &mut found);
        }
    }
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
    if !(reach.coded && reach.results) {
        return found;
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

/// Calls in `select`'s own clauses over a window its WINDOW clause lacks: SQLite matches the
/// names as written, quotes included, in any ASCII case, and only in the query the call is in.
fn unknown_windows(
    expression: &Expression,
    select: &Select,
    node: &Expression,
    found: &mut Vec<NameFinding>,
) {
    if folded(expression)
        || matches!(
            expression,
            Expression::Select(_)
                | Expression::Union(_)
                | Expression::Intersect(_)
                | Expression::Except(_)
        )
    {
        return;
    }
    if let Expression::WindowFunction(window) = expression
        && let Some(name) = &window.over.window_name
        && !select
            .windows
            .iter()
            .flatten()
            .any(|defined| defined.name.name.eq_ignore_ascii_case(&name.name))
    {
        found.push(rule(
            "E249",
            format!("No such window: {}", name.name),
            &window.this,
            node,
        ));
    }
    for child in expression.children() {
        unknown_windows(child, select, node, found);
    }
}

/// IN with a sub-select whose width differs from the tested value's.
fn in_rule(test: &In, node: &Expression) -> Vec<NameFinding> {
    let Some(query) = &test.query else {
        return Vec::new();
    };
    let expected: usize = match bare(&test.this) {
        Expression::Tuple(row) => row.expressions.len(),
        subquery @ Expression::Subquery(_) => match query_width(subquery) {
            Some(width) => width,
            None => return Vec::new(),
        },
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

/// Whether `table` is the UPDATE `target` again, as `sameSrcAlias`: same table, same or no alias.
fn same_source(target: &TableRef, table: &TableRef) -> bool {
    let folded = |name: Option<&Identifier>| name.map(|name| name.name.to_ascii_lowercase());
    target.name.name.eq_ignore_ascii_case(&table.name.name)
        && folded(target.schema.as_ref()) == folded(table.schema.as_ref())
        && folded(target.alias.as_ref()) == folded(table.alias.as_ref())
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
            && same_source(&update.table, table)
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
