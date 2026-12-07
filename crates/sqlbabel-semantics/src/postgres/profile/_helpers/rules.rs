//! PostgreSQL's refusals of queries and expressions that need no schema, each backed by a PostgreSQL 18.6 receipt.

use sqlbabel_syntax::expressions::names::models::{Identifier, Literal};
use sqlbabel_syntax::expressions::operators::models::{KeywordCall, QuantifiedExpr};
use sqlbabel_syntax::expressions::queries::models::{Join, JoinKind, Select, With};
use sqlbabel_syntax::tokens::models::Span;
use sqlbabel_syntax::{DataType, Expression, ExpressionWalk};

use crate::lineage::constants::{SCOPE_PHASE, TYPE_PHASE, UNKNOWN_QUALIFIER_CODE};
use crate::lineage::models::{LineageContext, NameFinding};
use crate::postgres::profile::_helpers::definitions::{definition_rules, refused_before_body};
use crate::postgres::profile::constants::{
    ALL_COLUMNS, BYTEA_TRIM_FUNCTIONS, FORMAT_JSON, GROUPING_SET_CLAUSES, LARGEST_POSITION,
};

/// The type family of a literal or of a cast to a built-in type, as far as the rules need it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    /// A number: integer, numeric or floating point.
    Number,
    Boolean,
    /// Text, varchar or char.
    Text,
    Bytea,
    /// json or jsonb.
    Json,
    /// A date, time, timestamp, interval or uuid.
    Temporal,
    /// A quoted literal or NULL, whose type PostgreSQL leaves unknown.
    Unknown,
}

/// What a node sits under, for the rules that depend on it.
#[derive(Clone, Copy, Default)]
struct Place {
    /// The node is a cast's operand, through parentheses.
    typed: bool,
    /// The parent is a query's select list, an alias or a parenthesis.
    listed: bool,
    /// The statement is CREATE RULE, whose actions may read NEW and OLD with no FROM.
    rule_action: bool,
}

/// Every PostgreSQL refusal in `statement` that needs no schema.
pub(crate) fn statement_rules(
    statement: &Expression,
    context: LineageContext<'_>,
) -> Vec<NameFinding> {
    let mut found: Vec<NameFinding> = definition_rules(statement, context);
    if refused_before_body(statement) {
        return found;
    }
    found.extend(statement_scope_rules(statement, context));
    let place = Place {
        rule_action: matches!(statement, Expression::CreateObject(create) if create.kind == "RULE"),
        ..Place::default()
    };
    found.extend(visit(statement, place, context));
    found
}

/// The refusals of `node` and of everything under it.
fn visit(node: &Expression, place: Place, context: LineageContext<'_>) -> Vec<NameFinding> {
    let mut found: Vec<NameFinding> = node_rules(node, place, context);
    for child in node.children() {
        let child_place = Place {
            typed: matches!(node, Expression::Cast(_))
                || (place.typed && matches!(node, Expression::Paren(_) | Expression::ArrayFunc(_))),
            listed: match node {
                Expression::Select(select) => select
                    .expressions
                    .iter()
                    .any(|projection| std::ptr::eq(projection, child)),
                Expression::Alias(_) | Expression::Paren(_) => true,
                _ => false,
            },
            rule_action: place.rule_action,
        };
        found.extend(visit(child, child_place, context));
    }
    found
}

fn node_rules(node: &Expression, place: Place, context: LineageContext<'_>) -> Vec<NameFinding> {
    match node {
        Expression::Select(select) => select_rules(select, place.rule_action, context, node),
        Expression::Union(union) => with_rule(union.with.as_ref(), context, node),
        Expression::Intersect(intersect) => with_rule(intersect.with.as_ref(), context, node),
        Expression::Except(except) => with_rule(except.with.as_ref(), context, node),
        Expression::Insert(insert) => {
            let mut found: Vec<NameFinding> = with_rule(insert.with.as_ref(), context, node);
            found.extend(rows_rule(&insert.values, node));
            found
        }
        Expression::Update(update) => {
            let mut found: Vec<NameFinding> = with_rule(update.with.as_ref(), context, node);
            found.extend(
                update
                    .assignments
                    .iter()
                    .filter_map(|item| assignment_rule(item, node)),
            );
            found
        }
        Expression::Delete(delete) => with_rule(delete.with.as_ref(), context, node),
        Expression::Merge(merge) => match merge.with_.as_deref() {
            Some(Expression::With(with)) => with_rule(Some(with), context, node),
            _ => Vec::new(),
        },
        Expression::Values(values) => {
            let rows: Vec<Vec<Expression>> = values
                .expressions
                .iter()
                .map(|row| row.expressions.clone())
                .collect();
            rows_rule(&rows, node)
        }
        Expression::In(test) => match &test.query {
            Some(query) => row_width_rule(&test.this, query, node),
            None => Vec::new(),
        },
        Expression::Any(quantified) | Expression::All(quantified) => {
            quantified_rules(quantified, node)
        }
        Expression::Eq(pair)
        | Expression::Neq(pair)
        | Expression::Lt(pair)
        | Expression::Lte(pair)
        | Expression::Gt(pair)
        | Expression::Gte(pair) => row_width_rule(&pair.left, &pair.right, node),
        Expression::IsJson(test) => kind_rule(
            &test.this,
            &[Kind::Number, Kind::Boolean, Kind::Temporal],
            ("E269", "IS JSON reads only text, bytea, json and jsonb"),
            node,
        ),
        Expression::Collation(collate) => kind_rule(
            &collate.this,
            &[
                Kind::Number,
                Kind::Boolean,
                Kind::Bytea,
                Kind::Json,
                Kind::Temporal,
            ],
            ("E270", "COLLATE applies only to a collatable type"),
            node,
        ),
        Expression::KeywordCall(call) => keyword_call_rules(call, context, node),
        Expression::Function(function) => {
            let mut found: Vec<NameFinding> = named_argument_rule(&function.args, context, node);
            found.extend(bytea_trim_rule(&function.name, &function.args, node));
            found
        }
        Expression::ArrayFunc(array)
            if array.expressions.is_empty() && place.listed && !place.typed =>
        {
            vec![finding(
                ("E278", TYPE_PHASE),
                "ARRAY[] with no elements needs a cast to an array type".to_owned(),
                node,
            )]
        }
        Expression::Cast(cast) => pseudo_type_rule(&cast.this, &cast.to, node),
        _ => Vec::new(),
    }
}

/// `btrim`, `ltrim` or `rtrim` of one value cast to bytea, `TRIM` of bytea among them: PostgreSQL has these for bytea only with the bytes to trim (SQLSTATE 42883).
fn bytea_trim_rule(name: &str, arguments: &[Expression], node: &Expression) -> Option<NameFinding> {
    let name: String = name.to_ascii_lowercase();
    let [argument] = arguments else {
        return None;
    };
    let bytea: bool = matches!(
        bare(argument),
        Expression::Cast(cast) if matches!(&cast.to, DataType::Custom { name } if name.eq_ignore_ascii_case("bytea"))
    );
    (bytea && BYTEA_TRIM_FUNCTIONS.contains(&name.as_str())).then(|| {
        finding(
            ("E288", TYPE_PHASE),
            format!("function {name}(bytea) does not exist"),
            node,
        )
    })
}

/// A finding about `node`.
pub(crate) fn finding(
    (code, phase): (&'static str, u8),
    message: String,
    node: &Expression,
) -> NameFinding {
    NameFinding {
        code,
        message,
        span: location(node),
        written: String::new(),
        phase,
        node: std::ptr::from_ref(node) as usize,
    }
}

/// Where `node` was written, when the parse recorded it.
fn location(node: &Expression) -> Option<Span> {
    match node {
        Expression::Function(function) => function.span.0,
        Expression::Star(star) => star.span.0,
        Expression::Column(column) => column.span,
        Expression::Paren(paren) => paren.span.0,
        Expression::Cast(cast) => cast.span.0,
        Expression::Select(select) => select.span.0,
        _ => None,
    }
}

/// `node` without the parentheses and aliases around it.
pub(crate) fn bare(node: &Expression) -> &Expression {
    match node {
        Expression::Paren(paren) => bare(&paren.this),
        Expression::Alias(alias) => bare(&alias.this),
        _ => node,
    }
}

/// The name PostgreSQL resolves `identifier` to.
pub(crate) fn resolved(identifier: &Identifier, context: LineageContext<'_>) -> String {
    context
        .profile
        .resolved_identifier(&identifier.name, identifier.quoted)
}

/// The kind of a literal, of NULL, or of a cast to a built-in type.
pub(crate) fn literal_kind(node: &Expression) -> Option<Kind> {
    match bare(node) {
        Expression::Literal(literal) => match literal.as_ref() {
            Literal::Number(_) => Some(Kind::Number),
            Literal::String(_) | Literal::EscapeString(_) | Literal::DollarString(_) => {
                Some(Kind::Unknown)
            }
            _ => None,
        },
        Expression::Boolean(_) => Some(Kind::Boolean),
        Expression::Null(_) => Some(Kind::Unknown),
        Expression::Cast(cast) => type_kind(&cast.to),
        _ => None,
    }
}

/// The kind of a built-in type; none for a name the catalogue could define.
pub(crate) fn type_kind(data_type: &DataType) -> Option<Kind> {
    match data_type {
        DataType::Boolean => Some(Kind::Boolean),
        DataType::SmallInt { .. }
        | DataType::Int { .. }
        | DataType::BigInt { .. }
        | DataType::Float { .. }
        | DataType::Double { .. }
        | DataType::Decimal { .. } => Some(Kind::Number),
        DataType::Char { .. } | DataType::VarChar { .. } | DataType::Text => Some(Kind::Text),
        DataType::Json | DataType::JsonB => Some(Kind::Json),
        DataType::Date
        | DataType::Time { .. }
        | DataType::Timestamp { .. }
        | DataType::Interval { .. }
        | DataType::Uuid => Some(Kind::Temporal),
        _ => None,
    }
}

/// A finding when `operand` is a literal or cast whose kind PostgreSQL refuses here.
fn kind_rule(
    operand: &Expression,
    refused: &[Kind],
    (code, message): (&'static str, &str),
    node: &Expression,
) -> Vec<NameFinding> {
    literal_kind(operand)
        .filter(|kind| refused.contains(kind))
        .map(|_| finding((code, TYPE_PHASE), message.to_owned(), node))
        .into_iter()
        .collect()
}

/// A WITH clause naming two queries alike; a SELECT's is the shared check's.
fn with_rule(
    with: Option<&With>,
    context: LineageContext<'_>,
    node: &Expression,
) -> Vec<NameFinding> {
    let mut names: Vec<String> = Vec::new();
    let mut found: Vec<NameFinding> = Vec::new();
    for cte in with.iter().flat_map(|with| &with.ctes) {
        let name: String = resolved(&cte.alias, context);
        if names.contains(&name) {
            found.push(finding(
                ("E252", SCOPE_PHASE),
                format!(
                    "WITH query name '{}' is specified more than once",
                    cte.alias.name
                ),
                node,
            ));
        }
        names.push(name);
    }
    found
}

/// The rules of one SELECT: `*` with nothing to expand, FOR UPDATE OF, windows and positions.
fn select_rules(
    select: &Select,
    rule_action: bool,
    context: LineageContext<'_>,
    node: &Expression,
) -> Vec<NameFinding> {
    let mut found: Vec<NameFinding> = Vec::new();
    let no_tables: bool = select.from.is_none() && select.joins.is_empty();
    if no_tables
        && select
            .expressions
            .iter()
            .any(|projection| matches!(projection, Expression::Star(star) if star.table.is_none()))
    {
        found.push(finding(
            ("E258", SCOPE_PHASE),
            "SELECT * with no tables specified is not valid".to_owned(),
            node,
        ));
    }
    if !rule_action {
        found.extend(lock_rule(select, context, node));
    }
    let mut windows: Vec<String> = Vec::new();
    for window in select.windows.iter().flatten() {
        let name: String = resolved(&window.name, context);
        if windows.contains(&name) {
            found.push(finding(
                ("E276", SCOPE_PHASE),
                format!("Window '{}' is already defined", window.name.name),
                node,
            ));
        }
        windows.push(name);
    }
    if let Some(width) = select_width(node) {
        for _ in out_of_range_group_keys(select, node) {
            found.push(finding(
                ("E281", SCOPE_PHASE),
                "GROUP BY position is not in the select list".to_owned(),
                node,
            ));
        }
        for key in select.order_by.iter().flat_map(|order| &order.expressions) {
            if let Expression::WithOperator(written) = &key.this
                && position(&written.this).is_some_and(|at| at == 0 || at > width)
            {
                found.push(finding(
                    ("E256", SCOPE_PHASE),
                    "ORDER BY position is not in the select list".to_owned(),
                    node,
                ));
            }
        }
    }
    found
}

/// The GROUP BY keys of the SELECT `node` naming a position outside its select list, each an E281 refusal, which PostgreSQL reports before a column the query does not group. A key inside ROLLUP, CUBE, GROUPING SETS or a parenthesized list counts, as PostgreSQL reads each; a `ROW (...)` is one key.
pub(crate) fn out_of_range_group_keys<'a>(
    select: &'a Select,
    node: &Expression,
) -> Vec<&'a Expression> {
    let Some(width) = select_width(node) else {
        return Vec::new();
    };
    let mut pending: Vec<&Expression> = select
        .group_by
        .iter()
        .flat_map(|group| &group.expressions)
        .rev()
        .collect();
    let mut keys: Vec<&Expression> = Vec::new();
    while let Some(key) = pending.pop() {
        match bare(key) {
            Expression::Tuple(list) => pending.extend(list.expressions.iter().rev()),
            Expression::Function(sets)
                if !sets.quoted
                    && GROUPING_SET_CLAUSES
                        .iter()
                        .any(|clause| sets.name.eq_ignore_ascii_case(clause)) =>
            {
                pending.extend(sets.args.iter().rev());
            }
            _ if position(key).is_some_and(|at| at == 0 || at > width) => keys.push(key),
            _ => {}
        }
    }
    keys
}

/// The select-list position an integer key names.
fn position(key: &Expression) -> Option<usize> {
    match bare(key) {
        Expression::Literal(literal) => match literal.as_ref() {
            Literal::Number(digits) if digits.bytes().all(|byte| byte.is_ascii_digit()) => {
                match digits.parse::<usize>() {
                    Ok(at) if at <= LARGEST_POSITION => Some(at),
                    Ok(_) | Err(_) => None,
                }
            }
            _ => None,
        },
        _ => None,
    }
}

/// FOR UPDATE OF a name no FROM item of this query carries.
fn lock_rule(select: &Select, context: LineageContext<'_>, node: &Expression) -> Vec<NameFinding> {
    let Some(names) = reference_names(select, context) else {
        return Vec::new();
    };
    select
        .locks
        .iter()
        .flat_map(|lock| &lock.expressions)
        .filter_map(|target| match target {
            Expression::Table(table) if table.schema.is_none() && table.catalog.is_none() => {
                Some(&table.name)
            }
            _ => None,
        })
        .filter(|name| !names.contains(&resolved(name, context)))
        .map(|name| {
            finding(
                ("E260", SCOPE_PHASE),
                format!(
                    "Relation '{}' in FOR UPDATE is not in the FROM clause",
                    name.name
                ),
                node,
            )
        })
        .collect()
}

/// The names this query's FROM items are known by, when every item is a table or an aliased sub-select.
fn reference_names(select: &Select, context: LineageContext<'_>) -> Option<Vec<String>> {
    let mut names: Vec<String> = Vec::new();
    for item in from_items(select) {
        match item {
            Expression::Table(table) => {
                names.push(resolved(
                    table.alias.as_ref().unwrap_or(&table.name),
                    context,
                ));
            }
            Expression::Subquery(subquery) if subquery.alias.is_some() => {
                names.extend(subquery.alias.iter().map(|alias| resolved(alias, context)));
            }
            _ => return None,
        }
    }
    Some(names)
}

/// The query's FROM items, joined ones included.
fn from_items(select: &Select) -> impl Iterator<Item = &Expression> {
    select
        .from
        .iter()
        .flat_map(|from| &from.expressions)
        .chain(select.joins.iter().map(|join| &join.this))
}

/// How many columns `query` returns, when its lists and the sub-selects its `*` expands say so.
pub(crate) fn select_width(query: &Expression) -> Option<usize> {
    match query {
        Expression::Subquery(subquery) => select_width(&subquery.this),
        Expression::Paren(paren) => select_width(&paren.this),
        Expression::Union(union) => select_width(&union.left),
        Expression::Intersect(intersect) => select_width(&intersect.left),
        Expression::Except(except) => select_width(&except.left),
        Expression::Values(values) => {
            let first = values.expressions.first()?;
            row_width(&first.expressions)
        }
        Expression::Select(select) => {
            let mut width: usize = 0;
            for projection in &select.expressions {
                width += match projection {
                    Expression::Star(star) => star_width(select, star.table.as_ref())?,
                    Expression::Dot(dot) if dot.field.name == ALL_COLUMNS => return None,
                    _ => 1,
                };
            }
            Some(width)
        }
        _ => None,
    }
}

/// How many columns `*` or `t.*` adds: only derived tables of known width, joined without USING or NATURAL.
fn star_width(select: &Select, table: Option<&Identifier>) -> Option<usize> {
    if !select.joins.iter().all(plain_join) || from_items(select).next().is_none() {
        return None;
    }
    let mut width: usize = 0;
    let mut matched: bool = table.is_none();
    for item in from_items(select) {
        let Expression::Subquery(subquery) = item else {
            return None;
        };
        if subquery.lateral {
            return None;
        }
        let item_width: usize = select_width(&subquery.this)?;
        if subquery.column_aliases.len() > item_width {
            return None;
        }
        match table {
            None => width += item_width,
            Some(name) => {
                if subquery
                    .alias
                    .as_ref()
                    .is_some_and(|alias| alias.name == name.name && alias.quoted == name.quoted)
                {
                    width += item_width;
                    matched = true;
                }
            }
        }
    }
    matched.then_some(width)
}

/// A comma, CROSS or ON join, whose columns `*` lists as they are.
fn plain_join(join: &Join) -> bool {
    join.using.is_empty()
        && matches!(
            join.kind,
            JoinKind::Inner
                | JoinKind::Left
                | JoinKind::Right
                | JoinKind::Full
                | JoinKind::Cross
                | JoinKind::Implicit
        )
}

/// How many values a VALUES row holds, unless `*` expands in it.
fn row_width(row: &[Expression]) -> Option<usize> {
    (!row.iter().any(|value| {
        matches!(value, Expression::Star(_))
            || matches!(value, Expression::Dot(dot) if dot.field.name == ALL_COLUMNS)
    }))
    .then_some(row.len())
}

/// VALUES rows of different lengths.
fn rows_rule(rows: &[Vec<Expression>], node: &Expression) -> Vec<NameFinding> {
    let widths: Vec<Option<usize>> = rows.iter().map(|row| row_width(row)).collect();
    let known: Vec<usize> = widths.iter().flatten().copied().collect();
    match widths.iter().all(Option::is_some) && known.windows(2).any(|pair| pair[0] != pair[1]) {
        true => vec![finding(
            ("E275", SCOPE_PHASE),
            "VALUES lists must all be the same length".to_owned(),
            node,
        )],
        false => Vec::new(),
    }
}

/// How many values a row constructor holds: `ROW ( a , b )` or `( a , b )`.
fn row_constructor_width(node: &Expression) -> Option<usize> {
    match node {
        Expression::Function(function)
            if !function.quoted
                && function.qualified_name.is_empty()
                && function.name.eq_ignore_ascii_case("ROW") =>
        {
            row_width(&function.args)
        }
        Expression::Tuple(tuple) if tuple.expressions.len() > 1 => row_width(&tuple.expressions),
        _ => None,
    }
}

/// A row compared with a sub-select of another width.
fn row_width_rule(row: &Expression, query: &Expression, node: &Expression) -> Vec<NameFinding> {
    let query: &Expression = match query {
        Expression::Subquery(subquery) => &subquery.this,
        Expression::Select(_)
        | Expression::Union(_)
        | Expression::Intersect(_)
        | Expression::Except(_) => query,
        _ => return Vec::new(),
    };
    match (row_constructor_width(row), select_width(query)) {
        (Some(left), Some(right)) if left != right => vec![finding(
            ("E254", SCOPE_PHASE),
            format!("Row of {left} values compared with a sub-select of {right} columns"),
            node,
        )],
        _ => Vec::new(),
    }
}

/// ANY or ALL over a sub-select of another width, or over a value that is no array.
fn quantified_rules(quantified: &QuantifiedExpr, node: &Expression) -> Vec<NameFinding> {
    let mut found: Vec<NameFinding> = row_width_rule(&quantified.this, &quantified.subquery, node);
    if !matches!(
        bare(&quantified.subquery),
        Expression::Subquery(_) | Expression::Select(_)
    ) {
        found.extend(kind_rule(
            &quantified.subquery,
            &[
                Kind::Number,
                Kind::Boolean,
                Kind::Text,
                Kind::Bytea,
                Kind::Json,
                Kind::Temporal,
            ],
            (
                "E263",
                "ANY and ALL over a value need an array on the right",
            ),
            node,
        ));
    }
    found
}

/// The same argument name given twice.
fn named_argument_rule(
    arguments: &[Expression],
    context: LineageContext<'_>,
    node: &Expression,
) -> Vec<NameFinding> {
    let mut names: Vec<String> = Vec::new();
    let mut found: Vec<NameFinding> = Vec::new();
    for argument in arguments {
        if let Expression::NamedArgument(named) = argument {
            let name: String = resolved(&named.name, context);
            if names.contains(&name) {
                found.push(finding(
                    ("E264", SCOPE_PHASE),
                    format!("Argument name '{}' is used more than once", named.name.name),
                    node,
                ));
            }
            names.push(name);
        }
    }
    found
}

/// `( c1 ) = ( 1 )`: a one-column assignment from a value that is no row or sub-select.
fn assignment_rule(item: &Expression, node: &Expression) -> Option<NameFinding> {
    let Expression::Tuple(pair) = item else {
        return None;
    };
    let [Expression::Tuple(_), Expression::Paren(source)] = pair.expressions.as_slice() else {
        return None;
    };
    (!matches!(
        bare(&source.this),
        Expression::Select(_) | Expression::Subquery(_) | Expression::Union(_)
    ) && !matches!(
        bare(&source.this),
        Expression::Function(function)
            if !function.quoted
                && function.qualified_name.is_empty()
                && function.name.eq_ignore_ascii_case("ROW")
    ))
    .then(|| {
        finding(
            ("E283", SCOPE_PHASE),
            "The source of a multiple-column UPDATE item must be a sub-select or ROW()".to_owned(),
            node,
        )
    })
}

/// The last field of a column reference written without parentheses: `c1`, `t1.c1` or `public.t1.c1`.
fn column_field(node: &Expression) -> Option<&Identifier> {
    match node {
        Expression::Column(column) => Some(&column.name),
        Expression::Dot(dot) => column_field(&dot.this).map(|_| &dot.field),
        _ => None,
    }
}

/// A cast of NULL to the pseudo-types its receipts refuse.
fn pseudo_type_rule(operand: &Expression, to: &DataType, node: &Expression) -> Vec<NameFinding> {
    match (operand, to) {
        (Expression::Null(_), DataType::Custom { name, .. })
            if crate::postgres::profile::constants::NULL_REFUSING_PSEUDO_TYPES
                .contains(&name.as_str()) =>
        {
            vec![finding(
                ("E282", TYPE_PHASE),
                format!("Type unknown cannot be cast to the pseudo-type {name}"),
                node,
            )]
        }
        _ => Vec::new(),
    }
}

/// The rules of SQL/JSON and XML calls written with keywords.
fn keyword_call_rules(
    call: &KeywordCall,
    context: LineageContext<'_>,
    node: &Expression,
) -> Vec<NameFinding> {
    match call.kind.as_str() {
        "JSON"
            if call
                .options
                .iter()
                .any(|option| var_is(option, "WITH UNIQUE KEYS")) =>
        {
            call.operands.first().map_or_else(Vec::new, |operand| {
                kind_rule(
                    operand,
                    &[Kind::Number, Kind::Boolean, Kind::Temporal],
                    ("E265", "WITH UNIQUE KEYS reads only a string argument"),
                    node,
                )
            })
        }
        "JSON_OBJECT" | "JSON_ARRAY" | "JSON_OBJECTAGG" | "JSON_ARRAYAGG" | "JSON_SERIALIZE" => {
            json_format_rules(call, node)
        }
        "JSON_TABLE" => json_table_rule(call, context, node),
        "XMLELEMENT" => xml_attribute_rules(call, context, node),
        _ => Vec::new(),
    }
}

/// Whether `node` is the keyword clause `words`.
pub(crate) fn var_is(node: &Expression, words: &str) -> bool {
    matches!(node, Expression::Var(var) if var.this.eq_ignore_ascii_case(words))
}

/// FORMAT JSON on a value that is no string, and ENCODING on one that is no bytea.
fn json_format_rules(call: &KeywordCall, node: &Expression) -> Vec<NameFinding> {
    let mut found: Vec<NameFinding> = Vec::new();
    let formatted = call.operands.iter().flat_map(|operand| match operand {
        Expression::Tuple(pair) => pair.expressions.iter().collect::<Vec<_>>(),
        _ => vec![operand],
    });
    for value in formatted {
        let Expression::KeywordCall(format) = value else {
            continue;
        };
        let [operand] = format.operands.as_slice() else {
            continue;
        };
        if format.kind != FORMAT_JSON || matches!(operand, Expression::DataType(_)) {
            continue;
        }
        let encoded: bool = format.options.iter().any(|option| match option {
            Expression::Tuple(tuple) => tuple
                .expressions
                .first()
                .is_some_and(|word| var_is(word, "ENCODING")),
            _ => false,
        });
        let kind: Option<Kind> = literal_kind(operand);
        if encoded && kind.is_some_and(|kind| kind != Kind::Bytea) {
            found.push(finding(
                ("E266", TYPE_PHASE),
                "JSON ENCODING is allowed only for a bytea input".to_owned(),
                node,
            ));
        } else if kind
            .is_some_and(|kind| matches!(kind, Kind::Number | Kind::Boolean | Kind::Temporal))
        {
            found.push(finding(
                ("E266", TYPE_PHASE),
                "FORMAT JSON reads only a string or bytea input".to_owned(),
                node,
            ));
        }
    }
    found
}

/// A JSON_TABLE column or path name given twice, at any nesting level.
fn json_table_rule(
    call: &KeywordCall,
    context: LineageContext<'_>,
    node: &Expression,
) -> Vec<NameFinding> {
    let names: Vec<String> = json_table_names(&call.options, context);
    let mut seen: Vec<&String> = Vec::new();
    let mut found: Vec<NameFinding> = Vec::new();
    for name in &names {
        if seen.contains(&name) {
            found.push(finding(
                ("E277", SCOPE_PHASE),
                format!("Duplicate JSON_TABLE column or path name '{name}'"),
                node,
            ));
        }
        seen.push(name);
    }
    found
}

/// The path names of `options` and the column names of its COLUMNS lists, nested ones included.
fn json_table_names(options: &[Expression], context: LineageContext<'_>) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for option in options {
        let Expression::Tuple(tuple) = option else {
            continue;
        };
        match tuple.expressions.as_slice() {
            [word, Expression::Identifier(name)] if var_is(word, "AS") => {
                names.push(resolved(name, context));
            }
            [word, columns @ ..] if var_is(word, "COLUMNS") => {
                for column in columns {
                    let Expression::KeywordCall(column) = column else {
                        continue;
                    };
                    match column.kind.as_str() {
                        "NESTED" => names.extend(json_table_names(&column.options, context)),
                        _ => {
                            if let Some(Expression::Identifier(name)) = column.operands.first() {
                                names.push(resolved(name, context));
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }
    names
}

/// XMLATTRIBUTES: an unnamed value that is no column, and an attribute name given twice.
fn xml_attribute_rules(
    call: &KeywordCall,
    context: LineageContext<'_>,
    node: &Expression,
) -> Vec<NameFinding> {
    let mut found: Vec<NameFinding> = Vec::new();
    let mut names: Vec<String> = Vec::new();
    for option in &call.options {
        let Expression::Tuple(tuple) = option else {
            continue;
        };
        let [word, attributes @ ..] = tuple.expressions.as_slice() else {
            continue;
        };
        if !var_is(word, "XMLATTRIBUTES") {
            continue;
        }
        for attribute in attributes {
            let Expression::Tuple(attribute) = attribute else {
                continue;
            };
            let name: Option<String> = match attribute.expressions.as_slice() {
                [_, Expression::Identifier(name)] => Some(resolved(name, context)),
                [value] => match (bare(value), column_field(bare(value))) {
                    (_, Some(field)) => Some(resolved(field, context)),
                    (Expression::Star(star), None) if star.table.is_some() => None,
                    _ => {
                        found.push(finding(
                            ("E280", SCOPE_PHASE),
                            "An unnamed XML attribute value must be a column reference".to_owned(),
                            node,
                        ));
                        None
                    }
                },
                _ => None,
            };
            if let Some(name) = name {
                if names.contains(&name) {
                    found.push(finding(
                        ("E280", SCOPE_PHASE),
                        format!("XML attribute name '{name}' appears more than once"),
                        node,
                    ));
                }
                names.push(name);
            }
        }
    }
    found
}

/// The rules that read the whole statement: MERGE_ACTION outside MERGE, and qualified names with no FROM.
fn statement_scope_rules(statement: &Expression, context: LineageContext<'_>) -> Vec<NameFinding> {
    let nodes: Vec<&Expression> = statement.dfs().collect();
    let mut found: Vec<NameFinding> = Vec::new();
    if !nodes
        .iter()
        .any(|node| matches!(node, Expression::Merge(_)))
    {
        found.extend(
            nodes
                .iter()
                .filter(|node| matches!(node, Expression::KeywordCall(call) if call.kind == "MERGE_ACTION"))
                .map(|node| {
                    finding(
                        ("E279", SCOPE_PHASE),
                        "MERGE_ACTION() can only be used in the RETURNING list of a MERGE".to_owned(),
                        node,
                    )
                }),
        );
    }
    found.extend(missing_from_qualifiers(statement, &nodes).into_iter().map(
        |(node, qualifier)| {
            finding(
                ("E257", SCOPE_PHASE),
                format!(
                    "Missing FROM-clause entry for table '{}'",
                    resolved(qualifier, context)
                ),
                node,
            )
        },
    ));
    found
}

/// Each qualified star or field-bearing column of a query that names no table, with its qualifier.
fn missing_from_qualifiers<'a>(
    statement: &Expression,
    nodes: &[&'a Expression],
) -> Vec<(&'a Expression, &'a Identifier)> {
    let query: bool = matches!(
        statement,
        Expression::Select(_)
            | Expression::Union(_)
            | Expression::Intersect(_)
            | Expression::Except(_)
    );
    let tables: bool = nodes.iter().any(|node| match node {
        Expression::Select(select) => select.from.is_some() || !select.joins.is_empty(),
        _ => is_statement(node),
    });
    if !query || tables {
        return Vec::new();
    }
    nodes.iter().copied().filter_map(qualified_node).collect()
}

/// A qualified star or a column a field follows, with its qualifier.
fn qualified_node(node: &Expression) -> Option<(&Expression, &Identifier)> {
    let qualifier: &Identifier = match node {
        Expression::Star(star) => star.table.as_ref(),
        Expression::Dot(dot) => match &dot.this {
            Expression::Column(column) => column.table.as_ref(),
            _ => None,
        },
        _ => None,
    }?;
    Some((node, qualifier))
}

/// `found` without the unknown qualifiers E257 reports as missing FROM entries.
pub(crate) fn without_missing_from_qualifiers(
    statement: &Expression,
    found: Vec<NameFinding>,
) -> Vec<NameFinding> {
    if refused_before_body(statement) {
        return found;
    }
    let nodes: Vec<&Expression> = statement.dfs().collect();
    let reported: Vec<Span> = missing_from_qualifiers(statement, &nodes)
        .into_iter()
        .filter_map(|(_, qualifier)| qualifier.span)
        .collect();
    found
        .into_iter()
        .filter(|finding| {
            finding.code != UNKNOWN_QUALIFIER_CODE
                || !finding.span.is_some_and(|span| reported.contains(&span))
        })
        .collect()
}

/// Whether `node` is a statement or a data-changing query, which brings its own table into scope.
fn is_statement(node: &Expression) -> bool {
    matches!(
        node,
        Expression::Insert(_)
            | Expression::Update(_)
            | Expression::Delete(_)
            | Expression::Merge(_)
    )
}
