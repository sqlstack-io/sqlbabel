//! A SELECT's scope rules: structure, aggregate and window placement, grouping and ordering.

use std::cell::RefCell;

use rustc_hash::{FxHashMap, FxHashSet};
use serde_json::{Map, Value};
use sqlbabel_syntax::Expression;
use sqlbabel_syntax::ExpressionWalk;
use sqlbabel_syntax::expressions::names::models::{Column, Identifier, Literal};
use sqlbabel_syntax::expressions::queries::models::{OrderBy, Select};

use crate::dialects::main::dialect_rules::dialect_rules;
use crate::lineage::_helpers::checks::issues::{
    each_child, graph_query, in_scope, issue, rule_location,
};
use crate::lineage::_helpers::findings::checks::keyword_function;
use crate::lineage::_helpers::tracing::expressions::is_aggregate;
use crate::lineage::_helpers::tracing::resolution::key;
use crate::lineage::_helpers::tracing::sources::{every_join, from_parts};
use crate::lineage::constants::{
    CAST_FIELDS, CUSTOM_TYPE_FIELDS, INFERRED_TYPE_FIELD, LITERAL_FIELD, LITERAL_TYPE_FIELD,
    LITERAL_VALUE_FIELD, NAME_FIELD, RAW_STRING_KIND, RAW_TYPED_LITERALS, SCOPE_PHASE,
    SHAPE_COMMENT_SUFFIX, SHAPE_COSMETIC_FIELDS, SPAN_FIELD, WINDOW_ONLY_FUNCTIONS,
};
use crate::lineage::models::{DuplicateOutputs, Engine, OutputReading, ShadowingOutputs};
use crate::lineage::models::{LineageContext, LineageScope, NameFinding, ScopeSource};
use crate::lineage::types::DialectRules;

const COLUMNS_FUNCTION: &str = "columns";
const NOT_GROUPED: &str = "Column must be grouped or used in an aggregate function";
const MISPLACED_AGGREGATE: &str =
    "Aggregate function is not allowed in this clause or inside another aggregate";
const MISSING_OVER: &str = "Window function requires an OVER clause";
/// Window functions Snowflake refuses without OVER (2064) that its faithful parse keeps as named calls.
const WINDOW_ONLY_CALLS: [&str; 3] = ["CUME_DIST", "PERCENT_RANK", "NTH_VALUE"];
const MISPLACED_WINDOW: &str =
    "Window function is not allowed in this clause or inside another aggregate/window function";

/// A finding for each window function without OVER that the all-engine placement rule misses (42809).
fn unwindowed_calls(
    (node, scoped): (&Expression, &[&Expression]),
    window_only: &dyn Fn(&Expression) -> bool,
) -> Vec<NameFinding> {
    let mut wrapped: Vec<&Expression> = Vec::new();
    for expression in scoped {
        match expression {
            Expression::WindowFunction(window) => wrapped.push(&window.this),
            Expression::WithinGroup(group) => wrapped.push(&group.this),
            _ => {}
        }
    }
    let mut findings: Vec<NameFinding> = Vec::new();
    for &expression in scoped {
        let named: bool = matches!(
            expression,
            Expression::Function(_) | Expression::AggregateFunction(_)
        ) && window_only(expression);
        let typed: bool = matches!(
            expression,
            Expression::CumeDist(_) | Expression::PercentRank(_) | Expression::NthValue(_)
        );
        let wrapped: bool = wrapped.iter().any(|call| std::ptr::eq(*call, expression));
        if (named || typed) && !wrapped {
            findings.push(rule("E232", MISSING_OVER.to_owned(), expression, node));
        }
    }
    findings
}

/// Whether `expression` calls one of BigQuery's analytic functions, which take only an OVER clause.
fn bigquery_window_only(expression: &Expression) -> bool {
    match expression {
        Expression::Function(function) => WINDOW_ONLY_FUNCTIONS
            .iter()
            .any(|name| function.name.eq_ignore_ascii_case(name)),
        Expression::AggregateFunction(function) => WINDOW_ONLY_FUNCTIONS
            .iter()
            .any(|name| function.name.eq_ignore_ascii_case(name)),
        _ => false,
    }
}

fn rule(code: &'static str, message: String, at: &Expression, select: &Expression) -> NameFinding {
    issue((code, SCOPE_PHASE), message, rule_location(at), select)
}

/// A clause the placement rules read: expression, allowed aggregates and windows, and aliases.
type Clause<'s, 'm> = (
    &'s Expression,
    (bool, bool),
    &'m FxHashMap<String, &'s Expression>,
);

/// What the rules read of a SELECT's level: its scope and the engine.
#[derive(Clone, Copy)]
pub(crate) struct RuleLevel<'s, 'a> {
    pub(crate) scope: &'s LineageScope<'a>,
    pub(crate) context: LineageContext<'a>,
}

impl RuleLevel<'_, '_> {
    fn key(&self, name: &Identifier) -> String {
        key(name, self.context)
    }

    /// Whether some FROM item's columns are not all known.
    fn open(&self) -> bool {
        self.scope
            .sources
            .iter()
            .any(|source| source.query.open || source.query.columns.is_empty())
    }

    fn input_names(&self) -> FxHashSet<&str> {
        let mut names: FxHashSet<&str> = FxHashSet::default();
        for source in &self.scope.sources {
            names.extend(
                source
                    .query
                    .columns
                    .iter()
                    .map(|column| column.key.as_str()),
            );
        }
        names
    }
}

/// The scope-rule findings of the SELECT `node`, in polyglot's order.
pub(crate) fn select_rules(
    (node, select): (&Expression, &Select),
    level: RuleLevel<'_, '_>,
) -> Vec<NameFinding> {
    let mut findings: Vec<NameFinding> = structure_rules((node, select), level);
    findings.extend(order_positions((node, select), level));
    findings.extend(star_modifiers((node, select), level));
    let aliases: FxHashMap<String, &Expression> = output_aliases(select, level);
    let empty: FxHashMap<String, &Expression> = FxHashMap::default();
    let usable: &FxHashMap<String, &Expression> = match level.open() {
        true => &empty,
        false => &aliases,
    };
    let mut seen: FxHashMap<String, &Expression> = FxHashMap::default();
    for projection in &select.expressions {
        findings.extend(placement(projection, (true, true), (&seen, level), node));
        if let Expression::Alias(alias) = projection {
            let alias_key: String = level.key(&alias.alias);
            if aliases.contains_key(&alias_key) && !level.open() {
                seen.insert(alias_key, &alias.this);
            }
        }
    }
    let clauses: Vec<Clause<'_, '_>> = {
        let mut clauses: Vec<Clause<'_, '_>> = Vec::new();
        clauses.extend(
            select
                .prewhere
                .iter()
                .map(|clause| (clause.as_ref(), (false, false), usable)),
        );
        clauses.extend(
            select
                .where_clause
                .iter()
                .map(|clause| (&clause.this, (false, false), usable)),
        );
        clauses.extend(
            every_join(select)
                .into_iter()
                .filter_map(|join| join.on.as_ref())
                .map(|on| (on, (false, false), &empty)),
        );
        for group in select
            .group_by
            .iter()
            .flat_map(|group| group.expressions.iter())
        {
            clauses.push((
                ordinal_projection(group, select).unwrap_or(group),
                (false, false),
                usable,
            ));
        }
        clauses.extend(
            select
                .having
                .iter()
                .map(|clause| (&clause.this, (true, false), usable)),
        );
        clauses.extend(
            select
                .qualify
                .iter()
                .map(|clause| (&clause.this, (true, true), usable)),
        );
        for order in select
            .order_by
            .iter()
            .filter(|order| !order_by_all(order, level))
        {
            clauses.extend(
                order
                    .expressions
                    .iter()
                    .map(|ordered| (&ordered.this, (true, true), usable)),
            );
        }
        clauses
    };
    for (clause, allowed, aliases) in clauses {
        findings.extend(placement(clause, allowed, (aliases, level), node));
    }
    findings.extend(grouping((node, select), &aliases, level));
    findings.extend(distinct_order((node, select), level));
    findings
}

/// The projection a GROUP BY ordinal names.
fn ordinal_projection<'s>(group: &'s Expression, select: &'s Select) -> Option<&'s Expression> {
    let Expression::Literal(literal) = group else {
        return None;
    };
    let Literal::Number(number) = literal.as_ref() else {
        return None;
    };
    match number.parse::<usize>() {
        Ok(position) => select.expressions.get(position.checked_sub(1)?),
        Err(_) => None,
    }
}

/// Databricks keeps ALL as a bare sort key. Resolve real input names and projected aliases first.
pub(crate) fn order_by_all(order: &OrderBy, level: RuleLevel<'_, '_>) -> bool {
    if order.siblings {
        return false;
    }
    if order.all.is_some() {
        return true;
    }
    let [ordered] = order.expressions.as_slice() else {
        return false;
    };
    let name: &Identifier = match &ordered.this {
        Expression::Column(column) if column.table.is_none() && !column.join_mark => &column.name,
        Expression::Identifier(identifier) => identifier,
        _ => return false,
    };
    if name.quoted || !name.name.eq_ignore_ascii_case("ALL") {
        return false;
    }
    if Engine::of(level.context) != Engine::Databricks {
        return true;
    }
    let wanted = level.key(name);
    !level
        .scope
        .sources
        .iter()
        .flat_map(|source| source.query.columns.iter())
        .chain(&level.scope.aliases)
        .any(|column| level.context.profile.same_identifier(&column.key, &wanted))
}

/// The output aliases later clauses may read in place of the expressions they name.
fn output_aliases<'s>(
    select: &'s Select,
    level: RuleLevel<'_, '_>,
) -> FxHashMap<String, &'s Expression> {
    let mut aliases: FxHashMap<String, &Expression> = FxHashMap::default();
    if !select
        .expressions
        .iter()
        .any(|projection| matches!(projection, Expression::Alias(_)))
    {
        return aliases;
    }
    let inputs: FxHashSet<&str> = level.input_names();
    let mut duplicate: FxHashSet<String> = FxHashSet::default();
    for projection in &select.expressions {
        let Expression::Alias(alias) = projection else {
            continue;
        };
        let alias_key: String = level.key(&alias.alias);
        let passthrough: bool = matches!(&alias.this, Expression::Column(column)
            if column.table.is_none() && level.key(&column.name) == alias_key);
        if passthrough || inputs.contains(alias_key.as_str()) || duplicate.contains(&alias_key) {
            continue;
        }
        if aliases.insert(alias_key.clone(), &alias.this).is_some() {
            aliases.remove(&alias_key);
            duplicate.insert(alias_key);
        }
    }
    aliases
}

/// Each output name's expressions in SELECT order, each marked when it is aliased, as `SUM(v) AS v` beside a bare `v`.
fn named_outputs<'s>(
    select: &'s Select,
    level: RuleLevel<'_, '_>,
) -> FxHashMap<String, Vec<(&'s Expression, bool)>> {
    let mut outputs: FxHashMap<String, Vec<(&Expression, bool)>> = FxHashMap::default();
    for projection in &select.expressions {
        let (key, output, aliased): (String, &Expression, bool) = match projection {
            Expression::Alias(alias) => (level.key(&alias.alias), &alias.this, true),
            Expression::Column(column) => (level.key(&column.name), projection, false),
            _ => continue,
        };
        outputs.entry(key).or_default().push((output, aliased));
    }
    outputs
}

/// The aliased output a name shared by `outputs` reads, none when it reads a bare column or no output is aliased, `Err` when it is ambiguous.
fn read_output<'s>(
    outputs: &[(&'s Expression, bool)],
    duplicates: DuplicateOutputs,
    level: RuleLevel<'_, '_>,
) -> Result<Option<&'s Expression>, ()> {
    if !outputs.iter().any(|(_, aliased)| *aliased) {
        return Ok(None);
    }
    let equal = || {
        outputs
            .iter()
            .all(|(output, _)| same_group(outputs[0].0, output, level))
    };
    let chosen: Option<&(&Expression, bool)> = match (outputs, duplicates) {
        ([only], _) => Some(only),
        (_, DuplicateOutputs::First) => outputs.first(),
        (_, DuplicateOutputs::LastAlias) => outputs
            .iter()
            .rev()
            .find(|(_, aliased)| *aliased)
            .or(outputs.last()),
        (_, DuplicateOutputs::AmbiguousUnlessEqual) if equal() => outputs.first(),
        (
            _,
            DuplicateOutputs::Ambiguous {
                bare_columns_clash: false,
            },
        ) => {
            let mut aliased = outputs.iter().filter(|(_, aliased)| *aliased);
            match (aliased.next(), aliased.next()) {
                (None, _) => outputs.first(),
                (Some(only), None) => Some(only),
                (Some(_), Some(_)) => None,
            }
        }
        _ => None,
    };
    let (output, aliased) = chosen.ok_or(())?;
    Ok(aliased.then_some(*output))
}

/// An unknown base of a window an OVER in `read` reaches, as `w2 AS (zz ORDER BY b)`.
fn unknown_bases<'s>(
    (node, select): (&Expression, &'s Select),
    mut read: Vec<&'s Identifier>,
    level: RuleLevel<'_, '_>,
    known: &dyn Fn(&Identifier) -> bool,
) -> Vec<NameFinding> {
    let mut findings: Vec<NameFinding> = Vec::new();
    let mut seen: FxHashSet<String> = FxHashSet::default();
    while let Some(name) = read.pop() {
        if !seen.insert(level.key(name)) {
            continue;
        }
        let definitions = select.windows.iter().flatten().filter(|window| {
            level
                .context
                .profile
                .same_identifier(&level.key(&window.name), &level.key(name))
        });
        for base in definitions.filter_map(|window| window.spec.window_name.as_ref()) {
            match known(base) {
                true => read.push(base),
                false => findings.push(issue(
                    ("E232", SCOPE_PHASE),
                    format!("Unknown named window '{}'", base.name),
                    base.span,
                    node,
                )),
            }
        }
    }
    findings
}

/// Duplicate names, unknown named windows, QUALIFY without a window, and bad LIMIT or OFFSET.
fn structure_rules(
    (node, select): (&Expression, &Select),
    level: RuleLevel<'_, '_>,
) -> Vec<NameFinding> {
    let engine: Engine = Engine::of(level.context);
    let rules: &dyn DialectRules = dialect_rules(level.context.profile);
    let mut findings: Vec<NameFinding> = Vec::new();
    if let Some(with) = &select.with {
        let mut names: FxHashSet<String> = FxHashSet::default();
        for cte in &with.ctes {
            let mismatched = |width: usize| rules.refuses_cte_alias_count(cte.columns.len(), width);
            if !cte.columns.is_empty() && output_width(&cte.this).is_some_and(mismatched) {
                findings.push(rule(
                    "E223",
                    "CTE column alias count does not match its output column count".to_owned(),
                    &cte.this,
                    node,
                ));
            }
            if !names.insert(level.key(&cte.alias))
                && matches!(
                    engine,
                    Engine::DuckDB
                        | Engine::Postgres
                        | Engine::Sqlite
                        | Engine::BigQuery
                        | Engine::Databricks
                )
            {
                findings.push(rule(
                    "E233",
                    format!("Duplicate CTE name '{}'", cte.alias.name),
                    node,
                    node,
                ));
            }
        }
    }
    let mut names: FxHashSet<String> = FxHashSet::default();
    for (item, _) in from_parts(select)
        .into_iter()
        .filter(|_| !matches!(engine, Engine::Sqlite | Engine::Databricks))
    {
        if let Some(name) = item_name(item)
            && !names.insert(level.key(name))
        {
            findings.push(rule(
                "E233",
                format!("Duplicate table alias '{}'", name.name),
                item,
                node,
            ));
        }
    }
    let windows: Vec<&str> = level
        .scope
        .windows
        .iter()
        .map(|(name, _)| name.as_str())
        .collect();
    let known = |name: &Identifier| {
        windows.iter().any(|known| {
            level
                .context
                .profile
                .same_identifier(known, &level.key(name))
        })
    };
    let mut has_window: bool = false;
    let mut read: Vec<&Identifier> = Vec::new();
    let scoped: Vec<&Expression> = in_scope(node);
    for &expression in &scoped {
        if let Expression::WindowFunction(window) = expression {
            has_window = true;
            match &window.over.window_name {
                Some(name) if !known(name) => findings.push(rule(
                    "E232",
                    format!("Unknown named window '{}'", name.name),
                    expression,
                    node,
                )),
                Some(name) => read.push(name),
                None => {}
            }
        }
    }
    findings.extend(unknown_bases((node, select), read, level, &known));
    match engine {
        Engine::Postgres | Engine::Sqlite | Engine::Snowflake | Engine::DuckDB => {
            let rules = dialect_rules(level.context.profile);
            findings.extend(unwindowed_calls((node, &scoped), &|call| {
                rules.window_only(call)
            }));
        }
        Engine::BigQuery => {
            findings.extend(unwindowed_calls((node, &scoped), &bigquery_window_only));
        }
        Engine::Databricks => {}
    }
    if select.qualify.is_some() && !has_window {
        findings.push(rule(
            "E232",
            "QUALIFY requires a window function in the same query scope".to_owned(),
            node,
            node,
        ));
    }
    let bounds = select
        .limit
        .iter()
        .filter(|limit| !limit.percent)
        .map(|limit| &limit.this)
        .chain(select.offset.iter().map(|offset| &offset.this));
    for value in bounds {
        let invalid: bool = match engine {
            Engine::Sqlite => matches!(value, Expression::Column(_)),
            _ => invalid_bound(value),
        };
        if invalid {
            findings.push(rule(
                "E234",
                "LIMIT/OFFSET must be a non-negative constant numeric expression".to_owned(),
                value,
                node,
            ));
        }
    }
    findings
}

/// The name a FROM item is known by: its alias, else its table's name.
fn item_name(item: &Expression) -> Option<&Identifier> {
    match item {
        Expression::Table(table) => Some(table.alias.as_ref().unwrap_or(&table.name)),
        Expression::Subquery(subquery) => subquery.alias.as_ref(),
        Expression::Alias(alias) => Some(&alias.alias),
        _ => None,
    }
}

/// Whether a LIMIT or OFFSET is negative, a column, or text that is not a number.
fn invalid_bound(value: &Expression) -> bool {
    match value {
        Expression::Neg(_) => negative_constant(value, false).unwrap_or(false),
        Expression::Column(_) => true,
        Expression::Literal(literal) => match literal.as_ref() {
            Literal::Number(number) => number
                .parse::<f64>()
                .is_ok_and(|number| number < f64::default()),
            Literal::String(text) | Literal::JoinedString(text, _) => text
                .parse::<f64>()
                .map_or(true, |number| number < f64::default()),
            _ => false,
        },
        _ => false,
    }
}

fn negative_constant(value: &Expression, negative: bool) -> Option<bool> {
    match value {
        Expression::Neg(unary) => negative_constant(&unary.this, !negative),
        Expression::Paren(paren) => negative_constant(&paren.this, negative),
        Expression::Literal(literal) => match literal.as_ref() {
            Literal::Number(number) => {
                let number: &str = number.trim();
                let sign: bool = number.starts_with('-') ^ negative;
                let mantissa: &str = number
                    .trim_start_matches(['-', '+'])
                    .split(['e', 'E'])
                    .next()?;
                if !mantissa
                    .chars()
                    .all(|character| character.is_ascii_digit() || character == '.')
                {
                    return None;
                }
                Some(
                    sign && mantissa
                        .chars()
                        .any(|character| matches!(character, '1'..='9')),
                )
            }
            _ => None,
        },
        _ => None,
    }
}

/// Whether a projection calls COLUMNS, whose width only the engine knows.
fn reads_columns(projection: &Expression) -> bool {
    projection.dfs().any(columns_call)
}

fn columns_call(node: &Expression) -> bool {
    matches!(node, Expression::Function(function) if function.name.eq_ignore_ascii_case(COLUMNS_FUNCTION))
}

/// Whether a projection holds a star or a COLUMNS call, which hide how many outputs there are.
fn starred_projection(projection: &Expression) -> bool {
    projection.dfs().any(|node| {
        matches!(node, Expression::Star(_) | Expression::BracedWildcard(_)) || columns_call(node)
    })
}

/// How many columns a query outputs, when its projections show it.
pub(crate) fn output_width(query: &Expression) -> Option<usize> {
    match query {
        Expression::Select(select) if select.expressions.iter().any(reads_columns) => None,
        Expression::Select(select)
            if !select.expressions.iter().any(|projection| {
                matches!(
                    projection,
                    Expression::Star(_) | Expression::BracedWildcard(_)
                )
            }) =>
        {
            Some(select.expressions.len())
        }
        Expression::Values(values) => values.expressions.first().map(|row| row.expressions.len()),
        Expression::Union(set) => output_width(&set.left),
        Expression::Intersect(set) => output_width(&set.left),
        Expression::Except(set) => output_width(&set.left),
        Expression::Subquery(subquery) => output_width(&subquery.this),
        Expression::Alias(alias) => output_width(&alias.this),
        Expression::Paren(paren) => output_width(&paren.this),
        _ => None,
    }
}

/// ORDER BY positions outside the output columns, when no star hides how many there are.
fn order_positions(
    (node, select): (&Expression, &Select),
    level: RuleLevel<'_, '_>,
) -> Vec<NameFinding> {
    let starred: bool = select.expressions.iter().any(starred_projection);
    if starred {
        return Vec::new();
    }
    select
        .order_by
        .iter()
        .filter(|order| !order_by_all(order, level))
        .flat_map(|order| order.expressions.iter())
        .filter(|ordered| {
            matches!(&ordered.this, Expression::Literal(literal)
                if matches!(literal.as_ref(), Literal::Number(number)
                    if number.parse::<usize>().is_ok_and(|position| position == 0 || position > select.expressions.len())))
        })
        .map(|ordered| {
            rule(
                "E201",
                "ORDER BY position is outside the output column range".to_owned(),
                &ordered.this,
                node,
            )
        })
        .collect()
}

/// EXCLUDE, EXCEPT and REPLACE names a closed input does not have.
fn star_modifiers(
    (node, select): (&Expression, &Select),
    level: RuleLevel<'_, '_>,
) -> Vec<NameFinding> {
    let modified = |projection: &Expression| matches!(projection, Expression::Star(star) if star.except.is_some() || star.replace.is_some());
    if level.open() || !select.expressions.iter().any(modified) {
        return Vec::new();
    }
    let inputs: FxHashSet<&str> = level.input_names();
    let mut findings: Vec<NameFinding> = Vec::new();
    for projection in &select.expressions {
        let Expression::Star(star) = projection else {
            continue;
        };
        let names = star
            .except
            .iter()
            .flatten()
            .chain(star.replace.iter().flatten().map(|alias| &alias.alias));
        for name in names {
            let wanted: String = level.key(name);
            if !inputs
                .iter()
                .any(|input| level.context.profile.same_identifier(input, &wanted))
            {
                findings.push(rule(
                    "E201",
                    format!("Star modifier references unknown column '{}'", name.name),
                    projection,
                    node,
                ));
            }
        }
    }
    findings
}

/// One pending node of the placement walk and where it is read.
#[derive(Clone, Copy)]
struct Placed<'e> {
    node: &'e Expression,
    inside_aggregate: bool,
    inside_window: bool,
    window_function: bool,
}

fn query_start(node: &Expression) -> bool {
    matches!(
        node,
        Expression::Select(_)
            | Expression::Subquery(_)
            | Expression::Exists(_)
            | Expression::Union(_)
            | Expression::Intersect(_)
            | Expression::Except(_)
    ) || graph_query(node)
}

/// Aggregates and windows where the clause allows none, or inside another.
fn placement(
    expression: &Expression,
    (aggregates, windows): (bool, bool),
    (aliases, level): (&FxHashMap<String, &Expression>, RuleLevel<'_, '_>),
    select: &Expression,
) -> Vec<NameFinding> {
    let mut findings: Vec<NameFinding> = Vec::new();
    let mut pending: Vec<Placed<'_>> = vec![Placed {
        node: expression,
        inside_aggregate: false,
        inside_window: false,
        window_function: false,
    }];
    let mut expanded: FxHashSet<(String, bool, bool)> = FxHashSet::default();
    while let Some(placed) = pending.pop() {
        let node: &Expression = placed.node;
        if query_start(node) {
            continue;
        }
        if let Expression::Column(column) = node
            && column.table.is_none()
        {
            let name: String = level.key(&column.name);
            if let Some(alias) = aliases.get(&name) {
                if expanded.insert((name, placed.inside_aggregate, placed.inside_window)) {
                    pending.push(Placed {
                        node: alias,
                        window_function: false,
                        ..placed
                    });
                }
                continue;
            }
        }
        if let Expression::WindowFunction(window) = node {
            if !windows || placed.inside_window || placed.inside_aggregate {
                findings.push(rule("E232", MISPLACED_WINDOW.to_owned(), node, select));
                continue;
            }
            pending.push(Placed {
                node: &window.this,
                inside_aggregate: false,
                inside_window: true,
                window_function: true,
            });
            for child in node.children() {
                if !std::ptr::eq(child, &window.this) {
                    pending.push(Placed {
                        node: child,
                        inside_aggregate: false,
                        inside_window: true,
                        window_function: false,
                    });
                }
            }
            continue;
        }
        if !placed.window_function
            && (matches!(
                node,
                Expression::RowNumber(_)
                    | Expression::Rank(_)
                    | Expression::DenseRank(_)
                    | Expression::NTile(_)
                    | Expression::Lag(_)
                    | Expression::Lead(_)
                    | Expression::FirstValue(_)
                    | Expression::LastValue(_)
                    | Expression::NthValue(_)
            ) || matches!(node, Expression::CumeDist(call) if call.args.is_empty())
                || matches!(node, Expression::PercentRank(call) if call.args.is_empty())
                || matches!(node, Expression::Function(call)
                if WINDOW_ONLY_CALLS.iter().any(|name| call.name.eq_ignore_ascii_case(name))))
        {
            findings.push(rule("E232", MISSING_OVER.to_owned(), node, select));
        }
        let aggregate: bool = is_aggregate(node, level.context) && !placed.window_function;
        if aggregate && (!aggregates || placed.inside_aggregate) {
            findings.push(rule("E231", MISPLACED_AGGREGATE.to_owned(), node, select));
            continue;
        }
        let start: usize = pending.len();
        each_child(node, |child| {
            pending.push(Placed {
                node: child,
                inside_aggregate: placed.inside_aggregate || aggregate,
                inside_window: placed.inside_window,
                window_function: false,
            });
        });
        pending[start..].reverse();
    }
    findings
}

/// Whether `expression` holds an aggregate of this level, not counting window functions' own.
fn ordinary_aggregate(expression: &Expression, context: LineageContext<'_>) -> bool {
    let mut pending: Vec<&Expression> = vec![expression];
    while let Some(node) = pending.pop() {
        if query_start(node) {
            continue;
        }
        if let Expression::WindowFunction(window) = node {
            pending.extend(window.this.children());
            pending.extend(
                node.children()
                    .into_iter()
                    .filter(|child| !std::ptr::eq(*child, &window.this)),
            );
            continue;
        }
        if is_aggregate(node, context) {
            return true;
        }
        each_child(node, |child| pending.push(child));
    }
    false
}

/// The group keys of `select`: GROUP BY expressions, ordinals and aliases resolved, sets opened.
fn group_keys<'s>(
    select: &'s Select,
    aliases: &FxHashMap<String, &'s Expression>,
    level: RuleLevel<'_, '_>,
) -> Vec<&'s Expression> {
    let mut groups: Vec<&Expression> = Vec::new();
    let mut pending: Vec<&Expression> = select
        .group_by
        .iter()
        .flat_map(|group| group.expressions.iter())
        .collect();
    while let Some(mut node) = pending.pop() {
        if let Some(projection) = ordinal_projection(node, select) {
            node = unalias(projection);
        }
        if let Expression::Column(column) = node
            && column.table.is_none()
            && let Some(alias) = aliases.get(&level.key(&column.name))
        {
            node = alias;
        }
        groups.push(node);
        let opens: bool = matches!(
            node,
            Expression::GroupingSets(_)
                | Expression::Cube(_)
                | Expression::Rollup(_)
                | Expression::Tuple(_)
                | Expression::Paren(_)
        ) || type_marker(node)
            || matches!(node, Expression::Function(function) if !function.quoted
                && matches!(function.name.to_ascii_uppercase().as_str(), "GROUPING SETS" | "CUBE" | "ROLLUP"));
        if opens {
            pending.extend(node.children());
        }
    }
    groups
}

/// A group key as DuckDB and SQL Server compare it: each column as the source and name it resolves to.
fn duckdb_shape(expression: &Expression, level: RuleLevel<'_, '_>) -> Option<Value> {
    match serde_json::to_value(expression) {
        Ok(mut shape) => {
            resolved_columns(&mut shape, level);
            Some(shape)
        }
        Err(_) => None,
    }
}

/// `value` without spans, comments or `::` spelling, each column its lower-cased source and name.
fn resolved_columns(value: &mut Value, level: RuleLevel<'_, '_>) {
    match value {
        Value::Object(fields) => {
            fields.retain(|field, _| {
                !SHAPE_COSMETIC_FIELDS.contains(&field.as_str())
                    && !field.ends_with(SHAPE_COMMENT_SUFFIX)
            });
            let resolved: Option<Value> = match fields.get("column") {
                Some(written) => match serde_json::from_value::<Column>(written.clone()) {
                    Ok(column) => {
                        let (table, name) = column_key(&column, level);
                        Some(Value::from(vec![
                            table.map(|table| table.to_ascii_lowercase()),
                            Some(name.to_ascii_lowercase()),
                        ]))
                    }
                    Err(_) => None,
                },
                None => None,
            };
            if let Some(resolved) = resolved {
                fields.insert("column".to_owned(), resolved);
            } else {
                fields
                    .values_mut()
                    .for_each(|field| resolved_columns(field, level));
            }
        }
        Value::Array(items) => items
            .iter_mut()
            .for_each(|item| resolved_columns(item, level)),
        _ => {}
    }
}

fn type_marker(node: &Expression) -> bool {
    matches!(node, Expression::Annotated(annotated)
        if annotated.type_assertion.is_some() || annotated.type_like.is_some())
}

fn unmarked(node: &Expression) -> &Expression {
    match node {
        Expression::Annotated(annotated) if type_marker(node) => unmarked(&annotated.this),
        _ => node,
    }
}

/// Whether `current` is grouping expression `group`, columns compared by what they resolve to.
fn same_group(group: &Expression, current: &Expression, level: RuleLevel<'_, '_>) -> bool {
    if group == current {
        return true;
    }
    let bigquery: bool = Engine::of(level.context) == Engine::BigQuery;
    if std::mem::discriminant(group) != std::mem::discriminant(current)
        || !(bigquery || spelled_strings(group) || spelled_strings(current))
    {
        return false;
    }
    let (Ok(group_shape), Ok(current_shape)) =
        (serde_json::to_value(group), serde_json::to_value(current))
    else {
        return false;
    };
    let (group_shape, current_shape) = (plain_strings(group_shape), plain_strings(current_shape));
    if !bigquery {
        return group_shape == current_shape;
    }
    let (group_columns, current_columns) = (columns_in(group), columns_in(current));
    without_columns(group_shape) == without_columns(current_shape)
        && group_columns.len() == current_columns.len()
        && group_columns
            .iter()
            .zip(&current_columns)
            .all(|(left, right)| column_key(left, level) == column_key(right, level))
}

/// Whether `expression` holds a string literal written raw or as adjacent pieces.
fn spelled_strings(expression: &Expression) -> bool {
    expression.contains(|node| {
        matches!(
            node,
            Expression::Literal(literal)
                if matches!(
                    literal.as_ref(),
                    Literal::RawString(_)
                        | Literal::JoinedString(..)
                        | Literal::RawByteString(_)
                        | Literal::JoinedBytes(..)
                )
        )
    })
}

/// A serialized expression without source ranges, raw, adjacent and raw typed strings as plain.
fn plain_strings(value: Value) -> Value {
    match value {
        Value::Object(mut map) => {
            if let Some(literal) = raw_typed_literal(&map) {
                return literal;
            }
            let plain: Option<&str> = match map.get(LITERAL_TYPE_FIELD).and_then(Value::as_str) {
                Some("raw_string" | "joined_string") => Some("string"),
                Some("raw_byte_string" | "joined_bytes") => Some("byte_string"),
                _ => None,
            };
            if let Some(plain) = plain {
                let text: Option<Value> = match map.remove(LITERAL_VALUE_FIELD) {
                    Some(Value::Array(mut parts)) if !parts.is_empty() => {
                        Some(parts.swap_remove(0))
                    }
                    other => other,
                };
                map.insert(
                    LITERAL_TYPE_FIELD.to_owned(),
                    Value::String(plain.to_owned()),
                );
                map.insert(LITERAL_VALUE_FIELD.to_owned(), text.unwrap_or(Value::Null));
            }
            Value::Object(
                map.into_iter()
                    .filter(|(key, _)| key != SPAN_FIELD)
                    .map(|(key, item)| (key, plain_strings(item)))
                    .collect(),
            )
        }
        Value::Array(items) => Value::Array(items.into_iter().map(plain_strings).collect()),
        other => other,
    }
}

/// The typed literal a Databricks or BigQuery typed literal of a raw or adjacent string reads as.
fn raw_typed_literal(map: &Map<String, Value>) -> Option<Value> {
    let [cast_field, this_field, to_field] = CAST_FIELDS;
    let [type_field, custom] = CUSTOM_TYPE_FIELDS;
    let cast: &Map<String, Value> = map.get(cast_field)?.as_object()?;
    let text: &Value = cast.get(this_field)?.get(LITERAL_FIELD)?;
    let to: &Value = cast.get(to_field)?;
    let spelled: &str = text.get(LITERAL_TYPE_FIELD)?.as_str()?;
    if map.len() != 1 || !matches!(spelled, RAW_STRING_KIND | "joined_string") {
        return None;
    }
    let kind: &str = match to.get(type_field)?.as_str()? {
        name if name == custom && spelled == RAW_STRING_KIND => {
            let word: &str = to.get(NAME_FIELD)?.as_str()?;
            RAW_TYPED_LITERALS.iter().find(|(name, _)| *name == word)?.1
        }
        _ if !cast.contains_key(INFERRED_TYPE_FIELD) => return None,
        "date" => "date",
        "time" => "time",
        "timestamp" if to.get("timezone")?.as_bool()? => "timestamp",
        "timestamp" => "datetime",
        _ => return None,
    };
    let value: Value = match text.get(LITERAL_VALUE_FIELD)? {
        Value::Array(parts) => parts.first()?.clone(),
        value => value.clone(),
    };
    let mut literal: Map<String, Value> = Map::new();
    literal.insert(
        LITERAL_TYPE_FIELD.to_owned(),
        Value::String(kind.to_owned()),
    );
    literal.insert(LITERAL_VALUE_FIELD.to_owned(), value);
    let mut node: Map<String, Value> = Map::new();
    node.insert(LITERAL_FIELD.to_owned(), Value::Object(literal));
    Some(Value::Object(node))
}

/// The column references of `expression`, in tree order.
fn columns_in(expression: &Expression) -> Vec<&Column> {
    let mut found: Vec<&Column> = Vec::new();
    let mut pending: Vec<&Expression> = vec![expression];
    while let Some(current) = pending.pop() {
        if let Expression::Column(column) = current {
            found.push(column);
        }
        let mut children: Vec<&Expression> = current.children();
        children.reverse();
        pending.extend(children);
    }
    found
}

/// A serialized expression with its columns and source ranges blanked and names in lower case.
fn without_columns(value: serde_json::Value) -> serde_json::Value {
    match value {
        serde_json::Value::Object(map) if map.len() == 1 && map.contains_key("column") => {
            serde_json::Value::Null
        }
        serde_json::Value::Object(map) => serde_json::Value::Object(
            map.into_iter()
                .filter(|(key, _)| key != SPAN_FIELD)
                .map(|(key, item)| match item {
                    serde_json::Value::String(name) if key == NAME_FIELD => {
                        (key, serde_json::Value::String(name.to_ascii_lowercase()))
                    }
                    item => (key, without_columns(item)),
                })
                .collect(),
        ),
        serde_json::Value::Array(items) => {
            serde_json::Value::Array(items.into_iter().map(without_columns).collect())
        }
        other => other,
    }
}

/// `expression` inside any parentheses around it.
fn unparenthesized(mut expression: &Expression) -> &Expression {
    while let Expression::Paren(paren) = expression {
        expression = &paren.this;
    }
    expression
}

fn unalias(expression: &Expression) -> &Expression {
    match expression {
        Expression::Alias(alias) => &alias.this,
        _ => expression,
    }
}

/// The relation and name a column reference reads, as grouping compares them.
fn column_key(column: &Column, level: RuleLevel<'_, '_>) -> (Option<String>, String) {
    let name: String = level.key(&column.name);
    let table: Option<String> = column
        .table
        .as_ref()
        .map(|table| level.key(table))
        .or_else(|| {
            let offering: Vec<&ScopeSource> = level
                .scope
                .sources
                .iter()
                .filter(|source| offers(source, &name, level))
                .collect();
            match (offering.as_slice(), level.scope.sources.as_slice()) {
                ([only], _) => only.key.clone(),
                ([], [only]) => only.key.clone(),
                _ => None,
            }
        });
    (table, name)
}

/// Whether only a source whose columns are unknown can hold the column `name`: no source with known columns offers it, so an unqualified reference to it may be any such source's.
fn held_unseen(name: &str, level: RuleLevel<'_, '_>) -> bool {
    let sources: &[ScopeSource] = &level.scope.sources;
    sources.iter().any(|source| source.query.open)
        && !sources.iter().any(|source| offers(source, name, level))
}

/// Whether `source` has a column named `name`.
fn offers(source: &ScopeSource, name: &str, level: RuleLevel<'_, '_>) -> bool {
    source
        .query
        .columns
        .iter()
        .any(|offered| level.context.profile.same_identifier(&offered.key, name))
}

/// Ungrouped, unaggregated columns an aggregate query reads; none in SQLite, which reads any row.
fn grouping(
    (node, select): (&Expression, &Select),
    aliases: &FxHashMap<String, &Expression>,
    level: RuleLevel<'_, '_>,
) -> Vec<NameFinding> {
    if Engine::of(level.context) == Engine::Sqlite {
        return Vec::new();
    }
    let aggregate_query: bool = select.group_by.is_some()
        || select
            .expressions
            .iter()
            .any(|item| ordinary_aggregate(item, level.context))
        || select
            .having
            .iter()
            .any(|having| ordinary_aggregate(&having.this, level.context))
        || select
            .order_by
            .iter()
            .flat_map(|order| order.expressions.iter())
            .any(|ordered| ordinary_aggregate(&ordered.this, level.context));
    let group_all: bool = select
        .group_by
        .as_ref()
        .is_some_and(|group| group.all == Some(true) && group.expressions.is_empty());
    if !aggregate_query
        || group_all
        || dialect_rules(level.context.profile).reports_group_position(node)
    {
        return Vec::new();
    }
    let groups: Vec<&Expression> = group_keys(select, aliases, level);
    let unmarked_groups: Vec<&Expression> = groups.iter().map(|group| unmarked(group)).collect();
    let caseless: bool = dialect_rules(level.context.profile).groups_match_caselessly();
    let group_shapes: Vec<(&'static str, Value)> = match caseless {
        true => unmarked_groups
            .iter()
            .filter(|group| !matches!(group, Expression::Column(_)))
            .filter_map(|group| Some((group.variant_name(), duckdb_shape(group, level)?)))
            .collect(),
        false => Vec::new(),
    };
    let same_shape = |node: &Expression| {
        group_shapes
            .iter()
            .any(|(variant, _)| *variant == node.variant_name())
            && duckdb_shape(node, level).is_some_and(|shape| {
                group_shapes
                    .iter()
                    .any(|(_, group_shape)| *group_shape == shape)
            })
    };
    let grouped_columns: Vec<(Option<String>, String)> = groups
        .iter()
        .filter_map(|group| match group {
            Expression::Column(column) => Some(column_key(column, level)),
            _ => None,
        })
        .collect();
    let same = |left: &str, right: &str| level.context.profile.same_identifier(left, right);
    let claims: RefCell<FxHashMap<String, String>> = RefCell::new(FxHashMap::default());
    let grouped = |(table, name): &(Option<String>, String)| {
        grouped_columns.iter().any(|(grouped_table, grouped_name)| {
            same(grouped_name, name)
                && match (grouped_table, table) {
                    (Some(left), Some(right)) => same(left, right),
                    (None, None) => true,
                    (None, Some(read)) => {
                        held_unseen(name, level)
                            && same(
                                claims
                                    .borrow_mut()
                                    .entry(grouped_name.clone())
                                    .or_insert_with(|| read.clone()),
                                read,
                            )
                    }
                    (Some(_), None) => held_unseen(name, level),
                }
        })
    };
    let aliases_outside_order: bool = Engine::of(level.context) != Engine::Postgres;
    let shadowing: ShadowingOutputs = dialect_rules(level.context.profile).shadowing_outputs();
    let outputs: FxHashMap<String, Vec<(&Expression, bool)>> = named_outputs(select, level);
    let having_reading: OutputReading = match shadowing.having {
        true => OutputReading::Ungrouped,
        false => OutputReading::Aliases,
    };
    let order_reading: OutputReading = match (shadowing.order_expressions, shadowing.order_names) {
        (true, _) => OutputReading::Every,
        (false, true) => OutputReading::TopName,
        (false, false) => OutputReading::Aliases,
    };
    let mut read: Vec<(&Expression, bool, OutputReading)> = select
        .expressions
        .iter()
        .map(|expression| (expression, aliases_outside_order, OutputReading::Aliases))
        .collect();
    read.extend(
        select
            .having
            .iter()
            .map(|having| (&having.this, aliases_outside_order, having_reading)),
    );
    read.extend(
        select
            .qualify
            .iter()
            .map(|qualify| (&qualify.this, aliases_outside_order, OutputReading::Aliases)),
    );
    for order in select
        .order_by
        .iter()
        .filter(|order| !order_by_all(order, level))
    {
        read.extend(
            order
                .expressions
                .iter()
                .map(|ordered| (&ordered.this, true, order_reading)),
        );
    }
    let mut findings: Vec<NameFinding> = Vec::new();
    for (expression, named, reading) in read {
        let mut lambdas: Vec<(usize, Vec<String>)> = vec![(0, Vec::new())];
        let top: &Expression = unparenthesized(unalias(expression));
        let mut pending: Vec<(&Expression, usize, bool)> = vec![(unalias(expression), 0, false)];
        let mut expanded: FxHashSet<String> = FxHashSet::default();
        while let Some((current, frame, inside)) = pending.pop() {
            if let Expression::Column(column) = current
                && !inside
                && column.table.is_none()
                && named
                && !lambda_parameter(column, (&lambdas, frame), level)
                && match reading {
                    OutputReading::Aliases => false,
                    OutputReading::TopName => std::ptr::eq(current, top),
                    OutputReading::Every => true,
                    OutputReading::Ungrouped => !grouped(&column_key(column, level)),
                }
                && let Some(sharing) = outputs.get(&level.key(&column.name))
            {
                match read_output(sharing, shadowing.duplicates, level) {
                    Err(()) => {
                        let message: String = format!(
                            "Ambiguous output column '{}' named by {} select items",
                            column.name.name,
                            sharing.len()
                        );
                        findings.push(rule("E221", message, current, node));
                        break;
                    }
                    Ok(Some(output)) => {
                        pending.push((output, frame, true));
                        continue;
                    }
                    Ok(None) => {}
                }
            }
            if query_start(current)
                || is_aggregate(current, level.context)
                || matches!(current, Expression::WithinGroup(group) if is_aggregate(&group.this, level.context))
                || unmarked_groups
                    .iter()
                    .any(|group| same_group(group, unmarked(current), level))
                || same_shape(unmarked(current))
            {
                continue;
            }
            if let Expression::Lambda(lambda) = current
                && (lambda.colon || Engine::of(level.context) != Engine::DuckDB)
            {
                let names: Vec<String> = lambda
                    .parameters
                    .iter()
                    .map(|name| level.key(name))
                    .collect();
                lambdas.push((frame, names));
                pending.push((&lambda.body, lambdas.len() - 1, inside));
                continue;
            }
            if let Expression::Column(column) = current {
                if lambda_parameter(column, (&lambdas, frame), level) {
                    continue;
                }
                let name: String = level.key(&column.name);
                if grouped(&column_key(column, level))
                    || keyword_function(column, level.scope, level.context)
                {
                    continue;
                }
                if column.table.is_none()
                    && named
                    && let Some(alias) = aliases.get(&name)
                {
                    if expanded.insert(name) {
                        pending.push((alias, frame, inside));
                    }
                    continue;
                }
                findings.push(rule("E230", NOT_GROUPED.to_owned(), current, node));
                break;
            }
            if let Expression::WindowFunction(window) = current {
                pending.extend(
                    window
                        .this
                        .children()
                        .into_iter()
                        .map(|child| (child, frame, inside)),
                );
                pending.extend(
                    current
                        .children()
                        .into_iter()
                        .filter(|child| !std::ptr::eq(*child, &window.this))
                        .map(|child| (child, frame, inside)),
                );
            } else {
                let mut children: Vec<&Expression> = current.children();
                children.reverse();
                pending.extend(children.into_iter().map(|child| (child, frame, inside)));
            }
        }
    }
    findings
}

/// Whether `column` or its qualifier names an enclosing lambda's parameter no FROM item shadows.
fn lambda_parameter(
    column: &Column,
    (lambdas, mut frame): (&[(usize, Vec<String>)], usize),
    level: RuleLevel<'_, '_>,
) -> bool {
    let name: String = level.key(column.table.as_ref().unwrap_or(&column.name));
    let field: String = level.key(&column.name);
    if column.table.is_some()
        && level.scope.sources.iter().any(|source| {
            source
                .key
                .as_ref()
                .is_some_and(|key| level.context.profile.same_identifier(key, &name))
                && offers(source, &field, level)
        })
    {
        return false;
    }
    while frame != 0 {
        let (parent, names) = &lambdas[frame];
        if names
            .iter()
            .any(|parameter| level.context.profile.same_identifier(parameter, &name))
        {
            return true;
        }
        frame = *parent;
    }
    false
}

/// Snowflake's DISTINCT with ORDER BY a column it does not select.
fn distinct_order(
    (node, select): (&Expression, &Select),
    level: RuleLevel<'_, '_>,
) -> Vec<NameFinding> {
    let ordered = select
        .order_by
        .as_ref()
        .filter(|order| !order_by_all(order, level));
    if !select.distinct
        || ordered.is_none()
        || !dialect_rules(level.context.profile).refuses_distinct_order_by_unselected()
        || !select
            .expressions
            .iter()
            .all(|projection| matches!(unalias(projection), Expression::Column(_)))
    {
        return Vec::new();
    }
    let mut selected: FxHashSet<String> = FxHashSet::default();
    for projection in &select.expressions {
        if let Expression::Alias(alias) = projection {
            selected.insert(level.key(&alias.alias));
        }
        if let Expression::Column(column) = unalias(projection) {
            selected.insert(level.key(&column.name));
        }
    }
    ordered
        .into_iter()
        .flat_map(|order| order.expressions.iter())
        .filter(|ordered| {
            matches!(&ordered.this, Expression::Column(column) if !selected.contains(&level.key(&column.name)))
        })
        .map(|ordered| {
            rule(
                "E201",
                "DISTINCT ORDER BY references a non-selected column".to_owned(),
                &ordered.this,
                node,
            )
        })
        .collect()
}

/// A set operation's ORDER BY column that is not one of its outputs.
pub(crate) fn set_order(query: &Expression, context: LineageContext<'_>) -> Vec<NameFinding> {
    let order: Option<&OrderBy> = match query {
        Expression::Union(set) => set.order_by.as_ref(),
        Expression::Intersect(set) => set.order_by.as_ref(),
        Expression::Except(set) => set.order_by.as_ref(),
        _ => return Vec::new(),
    };
    set_order_by(query, order, context)
}

/// `order`'s bare names that are not outputs of the set operation `query`, which it follows.
pub(crate) fn set_order_by(
    query: &Expression,
    order: Option<&OrderBy>,
    context: LineageContext<'_>,
) -> Vec<NameFinding> {
    let left: &Expression = match query {
        Expression::Union(set) => &set.left,
        Expression::Intersect(set) => &set.left,
        Expression::Except(set) => &set.left,
        _ => return Vec::new(),
    };
    let Some(outputs) = output_names(left, context) else {
        return Vec::new();
    };
    order
        .into_iter()
        .filter(|order| {
            !(order.expressions.len() == 1
                && matches!(&order.expressions[0].this, Expression::Column(column)
                    if column.table.is_none() && !column.name.quoted && column.name.name.eq_ignore_ascii_case("ALL")))
        })
        .flat_map(|order| order.expressions.iter())
        .filter(|ordered| {
            matches!(&ordered.this, Expression::Column(column) if !outputs.iter().any(|output| {
                context.profile.same_identifier(output, &key(&column.name, context))
            }))
        })
        .map(|ordered| {
            issue(
                ("E201", SCOPE_PHASE),
                "Set-operation ORDER BY references a non-output column".to_owned(),
                rule_location(&ordered.this),
                query,
            )
        })
        .collect()
}

/// The output names of a set operation's first branch, when every one is named.
fn output_names(query: &Expression, context: LineageContext<'_>) -> Option<FxHashSet<String>> {
    match query {
        Expression::Select(select) => select
            .expressions
            .iter()
            .map(|projection| match projection {
                Expression::Alias(alias) => Some(key(&alias.alias, context)),
                Expression::Column(column) => Some(key(&column.name, context)),
                _ => None,
            })
            .collect(),
        Expression::Union(set) => output_names(&set.left, context),
        Expression::Intersect(set) => output_names(&set.left, context),
        Expression::Except(set) => output_names(&set.left, context),
        Expression::Subquery(subquery) => output_names(&subquery.this, context),
        Expression::Paren(paren) => output_names(&paren.this, context),
        _ => None,
    }
}
