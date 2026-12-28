//! Keys for the spellings and call shapes a construct key alone does not tell apart.

use std::collections::BTreeSet;

use sqlbabel_parse::databricks::scan::main::scan::scan;
use sqlbabel_parse::databricks::scan::models::{
    NumberKind, Token as ScannedToken, TokenKind as ScannedKind,
};
use sqlbabel_policy::policy::models::EvidenceDialect;
use sqlbabel_syntax::expressions::names::models::Literal;
use sqlbabel_syntax::expressions::operators::models::{OperatorSpelling, ParameterStyle};
use sqlbabel_syntax::expressions::queries::models::{HintExpression, Select};
use sqlbabel_syntax::expressions::typed_functions::models::TrimPosition;
use sqlbabel_syntax::expressions::types::models::{
    DataType, Interval, IntervalUnit, IntervalUnitSpec, TypeSpelling,
};
use sqlbabel_syntax::tokens::models::TokenType;
use sqlbabel_syntax::{Dialect, Expression, ExpressionWalk};
use sqlbabel_syntax_snowflake::tokenize;
use sqlbabel_tokenize::TokenKind;

use crate::statements::constants::{
    AS_KEYWORD, BLOCK_COMMENT_OPEN, CALL, CALL_BARE, CALL_NAMED, CALL_ORDERED, CALL_OVER,
    CALL_WITHIN_GROUP, CAST_CALLS, CAST_PREFIX, JOIN_HINTS, LCASE_COLLATION, NTZ_LITERAL_TYPE,
    OBJECT_TYPE_WORD, SPELLING, TYPE_INTRODUCERS, TYPE_STRING_ARGUMENTS,
};

/// The spelling keys of the tokens in `sql`: operator spellings and string quoting.
pub(crate) fn token_spellings(sql: &str, dialect: EvidenceDialect) -> BTreeSet<String> {
    let mut keys: BTreeSet<String> = BTreeSet::new();
    let Ok(tokens) = tokenize(sql, Dialect::Snowflake) else {
        return keys;
    };
    let significant: Vec<(TokenType, String)> = tokens
        .iter()
        .filter_map(|token| match &token.kind {
            TokenKind::Significant(kind) => Some((*kind, token.text(sql).to_ascii_uppercase())),
            _ => None,
        })
        .collect();
    for (position, (kind, text)) in significant.iter().enumerate() {
        if dialect == EvidenceDialect::Snowflake {
            let rest = &significant[position + 1..];
            match (text.as_str(), rest) {
                ("IPADDRESS", [(TokenType::String, _), ..]) => {
                    keys.insert(format!("{SPELLING}ipaddress_literal"));
                }
                (
                    "TABLE",
                    [
                        (TokenType::LParen, _),
                        (TokenType::String, _),
                        (TokenType::RParen, _),
                        ..,
                    ],
                ) => {
                    keys.insert(format!("{SPELLING}table_literal"));
                }
                _ => {}
            }
        }
        let opens_call = significant
            .get(position + 1)
            .is_some_and(|(next, _)| *next == TokenType::LParen);
        let spelling = match (kind, text.as_str()) {
            (TokenType::Neq, "<>") => "neq_angle",
            (TokenType::Neq, "!=") => "neq_bang",
            (TokenType::Except, "MINUS") => "minus",
            (TokenType::Except, "EXCEPT") => "except",
            (TokenType::RLike, "REGEXP") if !opens_call => "regexp",
            (TokenType::RLike, "RLIKE") if !opens_call => "rlike",
            (TokenType::DollarString, _) => "dollar_string",
            (TokenType::String, _) => "quoted_string",
            _ => continue,
        };
        keys.insert(format!("{SPELLING}{spelling}"));
    }
    keys
}

/// Snowflake: the cast keys of the type names `sql` writes as a CAST, TRY_CAST or `::` target, for the numeric and text spellings the tree does not keep apart.
pub(crate) fn snowflake_cast_spellings(sql: &str) -> BTreeSet<String> {
    let mut keys: BTreeSet<String> = BTreeSet::new();
    let Ok(tokens) = tokenize(sql, Dialect::Snowflake) else {
        return keys;
    };
    let significant: Vec<(TokenType, String)> = tokens
        .iter()
        .filter_map(|token| match &token.kind {
            TokenKind::Significant(kind) => Some((*kind, token.text(sql).to_ascii_uppercase())),
            _ => None,
        })
        .collect();
    let mut open: Vec<usize> = Vec::new();
    let mut depth = 0usize;
    for (position, (kind, text)) in significant.iter().enumerate() {
        let target = match kind {
            TokenType::LParen => {
                depth += 1;
                let opener = position
                    .checked_sub(1)
                    .and_then(|previous| significant.get(previous));
                if opener.is_some_and(|(_, name)| CAST_CALLS.contains(&name.as_str())) {
                    open.push(depth);
                }
                continue;
            }
            TokenType::RParen => {
                if open.last() == Some(&depth) {
                    open.pop();
                }
                depth = depth.saturating_sub(1);
                continue;
            }
            TokenType::DColon => true,
            _ => text == AS_KEYWORD && open.last() == Some(&depth),
        };
        if !target {
            continue;
        }
        let first = significant.get(position + 1).map(|(_, name)| name.as_str());
        let second = significant.get(position + 2).map(|(_, name)| name.as_str());
        let form = match (first, second) {
            (Some("DOUBLE"), _) | (Some("REAL"), _) => "DOUBLE",
            (Some("CHAR" | "NCHAR"), Some("VARYING")) => "STRING",
            (Some("NUMBER"), _) => "NUMBER",
            (Some("DECIMAL" | "DEC" | "NUMERIC"), _) => "DECIMAL",
            (Some("FLOAT" | "FLOAT4" | "FLOAT8"), _) => "FLOAT",
            (Some("VARCHAR"), _) => "VARCHAR",
            (Some("STRING" | "TEXT" | "VARCHAR2" | "NVARCHAR" | "NVARCHAR2"), _) => "STRING",
            _ => continue,
        };
        keys.insert(format!("{CAST_PREFIX}{form}"));
    }
    keys
}

/// Databricks: the spelling keys of the tokens in `sql` the tree does not keep: typed number suffixes, raw strings, `|>`, backquoted names, a block comment between tokens, and an `OBJECT < ... >` type, written in the SQL or in a function's constant type string, which Databricks rejects and the parser does not read.
pub(crate) fn databricks_token_spellings(sql: &str) -> BTreeSet<String> {
    let tokens = scan(sql);
    let mut keys: BTreeSet<String> = tokens
        .iter()
        .filter_map(|token| {
            let spelling = match (&token.kind, token.value.as_str()) {
                (ScannedKind::Number(NumberKind::TinyInt), _) => "tinyint_literal",
                (ScannedKind::Number(NumberKind::SmallInt), _) => "smallint_literal",
                (ScannedKind::Number(NumberKind::BigInt), _) => "bigint_literal",
                (ScannedKind::Number(NumberKind::Double), _) => "double_literal",
                (ScannedKind::Number(NumberKind::Float), _) => "float_literal",
                (ScannedKind::Number(NumberKind::BigDecimal), _) => "bigdecimal_literal",
                (ScannedKind::String { raw: true }, _) => "raw_string",
                (ScannedKind::Op, "|>") => "pipe_operator",
                (ScannedKind::Quoted, _) => "backquoted_identifier",
                _ => return None,
            };
            Some(format!("{SPELLING}{spelling}"))
        })
        .collect();
    let ends = std::iter::once(0).chain(tokens.iter().map(|token| token.end));
    let starts = tokens
        .iter()
        .map(|token| token.start)
        .chain(std::iter::once(sql.len()));
    if ends.zip(starts).any(|(end, start)| {
        sql.get(end..start)
            .is_some_and(|gap| gap.contains(BLOCK_COMMENT_OPEN))
    }) {
        keys.insert(format!("{SPELLING}block_comment"));
    }
    if tokens.windows(3).any(object_type) || type_strings(&tokens).into_iter().any(names_object) {
        keys.insert(format!("{SPELLING}object_type"));
    }
    keys
}

/// The text of each constant string a function of [`TYPE_STRING_ARGUMENTS`] reads its type from, such as `variant_get ( v , '$' , 'INT' )`'s `INT`; an argument other than one string literal gives none.
fn type_strings(tokens: &[ScannedToken]) -> Vec<&str> {
    let mut texts: Vec<&str> = Vec::new();
    for (position, pair) in tokens.windows(2).enumerate() {
        let [name, open] = pair else {
            continue;
        };
        let wanted = match (&name.kind, &open.kind) {
            (ScannedKind::Word, ScannedKind::Char('(')) => type_argument_position(&name.value),
            _ => None,
        };
        if let Some(text) =
            wanted.and_then(|wanted| string_argument(&tokens[position + 2..], wanted))
        {
            texts.push(text);
        }
    }
    texts
}

/// The position of the type argument of the function called `name`, `None` for a function [`TYPE_STRING_ARGUMENTS`] does not list.
fn type_argument_position(name: &str) -> Option<usize> {
    TYPE_STRING_ARGUMENTS
        .iter()
        .find(|(function, _)| name.eq_ignore_ascii_case(function))
        .map(|(_, position)| *position)
}

/// The text of the argument at `wanted` among the call arguments `tokens` start with, when that argument is one string literal; `None` otherwise.
fn string_argument(tokens: &[ScannedToken], wanted: usize) -> Option<&str> {
    let (mut depth, mut argument, mut start) = (0usize, 0usize, 0usize);
    for (index, token) in tokens.iter().enumerate() {
        match token.kind {
            ScannedKind::Char('(' | '[' | '{') => depth += 1,
            ScannedKind::Char(')' | ']' | '}') if depth > 0 => depth -= 1,
            ScannedKind::Char(',' | ')') if depth == 0 => {
                if argument == wanted {
                    return match &tokens[start..index] {
                        [literal] if matches!(literal.kind, ScannedKind::String { .. }) => {
                            Some(literal.value.as_str())
                        }
                        _ => None,
                    };
                }
                if token.kind == ScannedKind::Char(')') {
                    return None;
                }
                argument += 1;
                start = index + 1;
            }
            _ => {}
        }
    }
    None
}

/// Whether the type string `text` names the OBJECT type, `OBJECT <`, at any depth.
fn names_object(text: &str) -> bool {
    scan(text).windows(2).any(|pair| {
        let [word, open] = pair else {
            return false;
        };
        word.kind == ScannedKind::Word
            && word.value.eq_ignore_ascii_case(OBJECT_TYPE_WORD)
            && open.kind == ScannedKind::Char('<')
    })
}

/// Whether three tokens are a type `OBJECT <` after `AS` or `::`, as `CAST ( x AS OBJECT < ... > )` writes.
fn object_type(tokens: &[ScannedToken]) -> bool {
    let [before, word, open] = tokens else {
        return false;
    };
    let typed = matches!(before.kind, ScannedKind::Word | ScannedKind::Op)
        && TYPE_INTRODUCERS
            .iter()
            .any(|introducer| before.value.eq_ignore_ascii_case(introducer));
    typed
        && word.kind == ScannedKind::Word
        && word.value.eq_ignore_ascii_case(OBJECT_TYPE_WORD)
        && open.kind == ScannedKind::Char('<')
}

/// The spelling and call-shape keys of the nodes under `statement`, as read in `dialect`.
pub(crate) fn tree_spellings(statement: &Expression, dialect: EvidenceDialect) -> BTreeSet<String> {
    let mut keys: BTreeSet<String> = BTreeSet::new();
    if dialect == EvidenceDialect::Databricks
        && matches!(statement, Expression::Select(select) if select.from.is_none() && !select.table_statement)
    {
        keys.insert(format!("{SPELLING}select_without_from"));
    }
    if dialect == EvidenceDialect::ClickHouse
        && let Expression::Select(select) = statement
    {
        if select.group_by.is_some() && select.expressions.iter().any(|item| {
            let projection = match item {
                Expression::Alias(alias) => &alias.this,
                other => other,
            };
            matches!(projection, Expression::Function(f) if f.name.eq_ignore_ascii_case("grouping"))
        }) {
            keys.insert(format!("{SPELLING}grouping_call"));
        }
        if select.joins.is_empty()
            && matches!(select.from.as_ref().map(|from| from.expressions.as_slice()),
                Some([Expression::Function(f)]) if f.name.eq_ignore_ascii_case("view"))
        {
            keys.insert("node:from".to_owned());
            keys.insert(format!("{SPELLING}view_query"));
        }
    }
    let mut table_formats: Vec<&Expression> = Vec::new();
    let mut applied_stars: Vec<&Expression> = Vec::new();
    let mut pending: Vec<(&Expression, bool)> = vec![(statement, false)];
    while let Some((node, windowed)) = pending.pop() {
        let window_call = match node {
            Expression::WindowFunction(window) => Some(&window.this),
            Expression::WithinGroup(within) if windowed => Some(&within.this),
            _ => None,
        };
        let keyword = match dialect {
            EvidenceDialect::Snowflake => {
                snowflake_spelling(node).map(|key| format!("{SPELLING}{key}"))
            }
            EvidenceDialect::Databricks => keyword_spelling(node),
            EvidenceDialect::Postgres
            | EvidenceDialect::Sqlite
            | EvidenceDialect::Bigquery
            | EvidenceDialect::Duckdb
            | EvidenceDialect::ClickHouse => None,
        };
        if let Some(key) = keyword.or_else(|| node_key(node, windowed)) {
            if dialect == EvidenceDialect::Snowflake
                && let Expression::MethodCall(call) = node
                && let Expression::Column(path) = &call.this
                && let Some(database) = &path.table
                && !database.quoted
                && !path.name.quoted
                && !call.method.quoted
                && database.name.eq_ignore_ascii_case("SNOWFLAKE")
                && (path.name.name.eq_ignore_ascii_case("NOTIFICATION")
                    || (path.name.name.eq_ignore_ascii_case("CORE")
                        && matches!(call.args.as_slice(), [Expression::Subquery(_)])))
            {
                keys.insert(format!(
                    "fn:SNOWFLAKE.{}.{}",
                    path.name.name.to_ascii_uppercase(),
                    call.method.name.to_ascii_uppercase()
                ));
            }
            keys.insert(key);
        }
        if dialect == EvidenceDialect::Snowflake
            && let Expression::Function(call) = node
            && call.from_separator
            && call.name.eq_ignore_ascii_case("DATE_PART")
        {
            keys.insert(format!("{SPELLING}date_part_from"));
        }
        if let Some(key) = clause_call_key(node, windowed) {
            keys.insert(key);
        }
        if dialect == EvidenceDialect::ClickHouse {
            match node {
                Expression::Function(f) if f.name.eq_ignore_ascii_case("apply") => {
                    applied_stars.extend(f.args.first());
                }
                Expression::Star(star)
                    if star.except.is_none()
                        && star.replace.is_none()
                        && !applied_stars.iter().any(|input| std::ptr::eq(*input, node)) =>
                {
                    keys.insert(format!("{SPELLING}plain_star"));
                }
                Expression::Select(select) => {
                    table_formats.extend(table_functions(select).filter(|source| {
                        matches!(source, Expression::Function(f) if f.name.eq_ignore_ascii_case("format"))
                    }));
                    if select.from.iter().flat_map(|from| &from.expressions).any(|source| {
                        matches!(source, Expression::Subquery(_))
                            || matches!(source, Expression::Alias(alias) if matches!(alias.this, Expression::Subquery(_)))
                    }) {
                        keys.insert("node:from".to_owned());
                        keys.insert(format!("{SPELLING}from_subquery"));
                    }
                    if select
                        .from
                        .as_ref()
                        .is_some_and(|from| from.expressions.len() > 1)
                    {
                        keys.insert("node:from".to_owned());
                        keys.insert(format!("{SPELLING}from_comma"));
                    }
                    for cte in select.with.iter().flat_map(|with| &with.ctes) {
                        keys.insert("node:cte".to_owned());
                        let kind = if cte.alias_first {
                            "with_table"
                        } else {
                            "with_scalar"
                        };
                        keys.insert(format!("{SPELLING}{kind}"));
                    }
                }
                Expression::Function(f) if f.name.eq_ignore_ascii_case("format") => {
                    let kind = if table_formats
                        .iter()
                        .any(|source| std::ptr::eq(*source, node))
                    {
                        "format_table"
                    } else {
                        "format_scalar"
                    };
                    keys.insert(format!("{SPELLING}{kind}"));
                }
                Expression::Cast(cast) => {
                    if let DataType::Nullable { inner } = &cast.to
                        && let DataType::ClickHouse { clickhouse_type } = inner.as_ref()
                    {
                        keys.insert(format!(
                            "{CAST_PREFIX}{}",
                            clickhouse_type.name.to_ascii_uppercase()
                        ));
                    }
                }
                Expression::ParameterizedAgg(aggregate) => {
                    if let Expression::Identifier(name) = aggregate.this.as_ref() {
                        keys.insert(format!(
                            "{SPELLING}parameterized_{}",
                            name.name.to_ascii_lowercase()
                        ));
                    }
                }
                Expression::WindowFunction(window) if window.over.frame.is_some() => {
                    keys.insert(format!("{SPELLING}window_frame"));
                }
                _ => {}
            }
        }
        if let (EvidenceDialect::Databricks, Some(clause)) = (dialect, clause_spelling(node)) {
            keys.insert(format!("{SPELLING}{clause}"));
        }
        if let (EvidenceDialect::Databricks, Some(written)) = (dialect, type_spelling(node)) {
            keys.insert(format!("{SPELLING}{written}"));
        }
        if dialect == EvidenceDialect::Databricks && selects_star(node) {
            keys.insert(format!("{SPELLING}select_star"));
        }
        if dialect == EvidenceDialect::Databricks && orders_by_lcase(node) {
            keys.insert(format!("{SPELLING}order_by_collate_utf8_lcase"));
        }
        if dialect == EvidenceDialect::Databricks {
            keys.extend(
                name_spellings(node)
                    .into_iter()
                    .map(|name| format!("{SPELLING}{name}")),
            );
        }
        pending.extend(node.children().into_iter().map(|child| {
            (
                child,
                window_call.is_some_and(|call| std::ptr::eq(call, child)),
            )
        }));
    }
    keys
}

/// Databricks: the key of a call, TRIM or `<=>` written with an operator or keywords, used in place of its node's shape, so `x RLIKE p` keys no positional RLIKE call.
fn keyword_spelling(node: &Expression) -> Option<String> {
    let spelling: String = match node {
        Expression::Function(function) => match function.written_as {
            Some(OperatorSpelling::ShiftRightUnsigned) => "shift_right_unsigned".to_owned(),
            Some(OperatorSpelling::Div) => "div_operator".to_owned(),
            Some(OperatorSpelling::In) => "position_in".to_owned(),
            Some(OperatorSpelling::Placing) => "overlay_placing".to_owned(),
            Some(OperatorSpelling::Rlike) => "rlike".to_owned(),
            Some(OperatorSpelling::Regexp) => "regexp".to_owned(),
            _ if function.from_separator => format!("{}_from", function.name.to_ascii_lowercase()),
            _ => return None,
        },
        Expression::NullSafeEq(comparison) => match comparison.written_as {
            Some(OperatorSpelling::IsDistinctFrom) => "is_distinct_from".to_owned(),
            Some(OperatorSpelling::IsNotDistinctFrom) => "is_not_distinct_from".to_owned(),
            _ => "null_safe_eq_operator".to_owned(),
        },
        Expression::Trim(trim) if trim.sql_standard_syntax => {
            let position: &str = match (trim.position_explicit, &trim.position) {
                (false, _) => "",
                (true, TrimPosition::Both) => "both_",
                (true, TrimPosition::Leading) => "leading_",
                (true, TrimPosition::Trailing) => "trailing_",
            };
            let characters: &str = match trim.characters {
                Some(_) => "characters_",
                None => "",
            };
            format!("trim_{position}{characters}from")
        }
        Expression::Star(star) if star.table.is_some() => "qualified_star".to_owned(),
        Expression::Star(star) if star.except.is_some() => "star_except".to_owned(),
        Expression::Table(table) if !table.column_aliases.is_empty() => {
            "table_column_aliases".to_owned()
        }
        Expression::Literal(literal) => match **literal {
            Literal::HexString(_) => "hex_string".to_owned(),
            Literal::JoinedString(..) => "joined_string".to_owned(),
            _ => return None,
        },
        Expression::Select(select) if table_functions(select).next().is_some() => {
            "table_function".to_owned()
        }
        _ => return None,
    };
    Some(format!("{SPELLING}{spelling}"))
}

/// Databricks: the key of a clause or shape a node holds besides its own key: `=` or `==`, `NOT` or `!`, an aggregate's FILTER, an IN list or subquery, one LIKE pattern or a quantified list, an interval's qualifier, a window's written frame, or a join hint.
fn clause_spelling(node: &Expression) -> Option<&'static str> {
    match node {
        Expression::Eq(comparison) => Some(match comparison.written_as {
            Some(OperatorSpelling::DoubleEquals) => "eq_double",
            _ => "eq_single",
        }),
        Expression::Not(negation) => Some(match negation.written_as {
            Some(OperatorSpelling::Bang) => "not_bang",
            _ => "not_keyword",
        }),
        Expression::AggregateFunction(function) if function.filter.is_some() => {
            Some("aggregate_filter")
        }
        Expression::In(test) if test.query.is_some() => Some("in_subquery"),
        Expression::In(_) => Some("in_list"),
        Expression::Like(like) => Some(match like.quantifier {
            Some(_) => "like_quantified",
            None => "like_pattern",
        }),
        Expression::ILike(like) => Some(match like.quantifier {
            Some(_) => "ilike_quantified",
            None => "ilike_pattern",
        }),
        Expression::Interval(interval) => interval_qualifier(interval),
        Expression::WindowFunction(window) if window.over.frame.is_some() => Some("window_frame"),
        Expression::Select(select)
            if !select.pipe_operators.is_empty() && starts_pipeline(select) =>
        {
            Some("table_pipeline")
        }
        Expression::Select(select) => {
            let mut hints = select.hint.iter().flat_map(|hint| &hint.expressions);
            let joined = hints.any(|hint| {
                let name: &str = match hint {
                    HintExpression::Function { name, .. } => name,
                    HintExpression::Directive { name, .. } => &name.name,
                    HintExpression::Identifier(name) => name,
                    HintExpression::Raw(_) => return false,
                };
                JOIN_HINTS.contains(&name.to_ascii_uppercase().as_str())
            });
            joined.then_some("join_hint")
        }
        _ => None,
    }
}

/// Databricks: the key of how a cast writes its target's name, for the types whose spellings are forms of their own: TIME with or without a precision; TIMESTAMP, TIMESTAMP_LTZ, TIMESTAMP_NTZ or TIMESTAMP WITHOUT TIME ZONE; and a `TIMESTAMP_NTZ '...'` literal, which the parser reads as a cast to the type's name.
fn type_spelling(node: &Expression) -> Option<&'static str> {
    let (Expression::Cast(cast) | Expression::TryCast(cast) | Expression::SafeCast(cast)) = node
    else {
        return None;
    };
    match &cast.to {
        DataType::Time {
            precision: Some(_), ..
        } => Some("time_with_precision"),
        DataType::Time {
            precision: None, ..
        } => Some("time_without_precision"),
        DataType::Timestamp {
            timezone, spelling, ..
        } => match (timezone, spelling) {
            (true, None) => Some("timestamp_type"),
            (true, Some(TypeSpelling::TimestampLtz)) => Some("timestamp_ltz_type"),
            (false, None) => Some("timestamp_ntz_type"),
            (false, Some(TypeSpelling::WithoutTimeZone)) => Some("timestamp_without_time_zone"),
            _ => None,
        },
        DataType::Custom { name } if name.eq_ignore_ascii_case(NTZ_LITERAL_TYPE) => {
            Some("timestamp_ntz_literal")
        }
        _ => None,
    }
}

/// Whether a block's ORDER BY has a key collated UTF8_LCASE, as `ORDER BY x COLLATE UTF8_LCASE`, the one collation the ORDER BY form names.
fn orders_by_lcase(node: &Expression) -> bool {
    let Expression::Select(select) = node else {
        return false;
    };
    select
        .order_by
        .iter()
        .flat_map(|order_by| &order_by.expressions)
        .any(|ordered| match &ordered.this {
            Expression::Collation(collation) => {
                collation.collation.eq_ignore_ascii_case(LCASE_COLLATION)
            }
            _ => false,
        })
}

/// Whether an interval literal's qualifier is year-month (`YEAR`, `MONTH`, `YEAR TO MONTH`) or day-time; none without a unit.
fn interval_qualifier(interval: &Interval) -> Option<&'static str> {
    let leading = match interval.unit.as_ref()? {
        IntervalUnitSpec::Simple { unit, .. } => unit,
        IntervalUnitSpec::Span(span) => &span.this,
        IntervalUnitSpec::Qualifier(qualifier) => &qualifier.this,
        IntervalUnitSpec::ExprSpan(_) | IntervalUnitSpec::Expr(_) => return None,
    };
    Some(match leading {
        IntervalUnit::Year | IntervalUnit::Month => "interval_year_month",
        _ => "interval_day_time",
    })
}

/// Databricks: the keys of how a node writes a name: a column by an unquoted name or after its relation's, an alias without AS, or an alias naming a column list.
fn name_spellings(node: &Expression) -> Vec<&'static str> {
    match node {
        Expression::Column(column) => {
            let plain = (!column.name.quoted).then_some("plain_identifier");
            let qualified = column.table.is_some().then_some("qualified_column");
            plain.into_iter().chain(qualified).collect()
        }
        Expression::Alias(alias) => {
            let bare = (!alias.alias_explicit_as && !alias.alias.name.is_empty())
                .then_some("alias_without_as");
            let listed = (!alias.column_aliases.is_empty()).then_some("alias_column_list");
            bare.into_iter().chain(listed).collect()
        }
        _ => Vec::new(),
    }
}

/// Databricks: whether a block's written select list holds a `*`, as the star clause writes it. A `*` that is a function's argument, as in `COUNT(*)`, is not one, nor is the `*` the parser puts in a list the SQL never wrote, as for `TABLE t`, `FROM t` and the pipe operators that keep every column: only a list after a `SELECT` keyword records that keyword's range.
fn selects_star(node: &Expression) -> bool {
    matches!(node, Expression::Select(select)
        if !select.select_span.is_absent()
            && select.expressions.iter().any(|item| matches!(item, Expression::Star(_))))
}

/// Databricks: whether a block's pipes start from `TABLE relation` or `FROM relation`, as the pipeline form writes: a block marked as one with no `SELECT` before its pipes (a pipe SELECT a FROM block takes counts as a pipe, so `FROM t SELECT * |> SELECT a` keys too), or a block a pipe such as `|> AS` built around one subquery, which starts where that input starts.
fn starts_pipeline(select: &Select) -> bool {
    if select.table_statement {
        return true;
    }
    if select.from_first {
        let pipe_selects = select
            .pipe_operators
            .iter()
            .any(|mark| mark.ends_with(" SELECT"));
        return select.select_span.is_absent() || pipe_selects;
    }
    let sources = select.from.iter().flat_map(|from| &from.expressions);
    match (
        select.select_span.is_absent(),
        sources.collect::<Vec<_>>().as_slice(),
    ) {
        (true, [Expression::Subquery(input)]) if select.joins.is_empty() => {
            matches!(&input.this, Expression::Select(inner) if starts_pipeline(inner))
        }
        _ => false,
    }
}

/// Calls a block reads as relations in `FROM` or a join, without their aliases.
fn table_functions(select: &Select) -> impl Iterator<Item = &Expression> {
    let sources = select.from.iter().flat_map(|from| &from.expressions);
    sources
        .chain(select.joins.iter().map(|join| &join.this))
        .filter_map(|source| match source {
            Expression::Function(_) => Some(source),
            Expression::Alias(alias) if matches!(alias.this, Expression::Function(_)) => {
                Some(&alias.this)
            }
            _ => None,
        })
}

/// The key one node adds: its call shape (qualified or not), CASE form, subscript, literal or parameter.
fn node_key(node: &Expression, windowed: bool) -> Option<String> {
    let spelling = match node {
        Expression::Function(function) => {
            return Some(call_key(
                &function.name,
                &function.args,
                windowed,
                function.no_parens,
            ));
        }
        Expression::AggregateFunction(function) => {
            return Some(call_key(&function.name, &function.args, windowed, false));
        }
        Expression::MethodCall(call) => {
            let Expression::Column(path) = &call.this else {
                return None;
            };
            let name = path
                .table
                .iter()
                .chain([&path.name, &call.method])
                .map(|part| part.name.as_str())
                .collect::<Vec<_>>()
                .join(".");
            return Some(call_key(&name, &call.args, windowed, false));
        }
        Expression::Call(call) if call.name.iter().any(Option::is_none) => {
            let name = call
                .name
                .iter()
                .map(|part| part.as_ref().map_or("", |part| part.name.as_str()))
                .collect::<Vec<_>>()
                .join(".");
            return Some(call_key(&name, &call.arguments, windowed, false));
        }
        Expression::Case(case) if case.operand.is_some() => "case_simple",
        Expression::Case(_) => "case_searched",
        Expression::Subscript(subscript) => match &subscript.index {
            Expression::Literal(literal) if matches!(**literal, Literal::String(_)) => {
                "subscript_key"
            }
            _ => "subscript_index",
        },
        Expression::Literal(literal) => match **literal {
            Literal::Number(_) => "number",
            Literal::Date(_) => "date_literal",
            Literal::Time(_) => "time_literal",
            Literal::Timestamp(_) => "timestamp_literal",
            Literal::Datetime(_) => "datetime_literal",
            _ => return None,
        },
        Expression::Parameter(parameter) => match (&parameter.style, &parameter.name) {
            (ParameterStyle::Dollar, Some(_)) => "session_variable",
            (ParameterStyle::Dollar, None) => "positional_column",
            _ => "bind_variable",
        },
        _ => return None,
    };
    Some(format!("{SPELLING}{spelling}"))
}

/// Distinguish shapes at the expression that owns them, even in a mixed query.
fn snowflake_spelling(node: &Expression) -> Option<&'static str> {
    match node {
        Expression::And(op)
            if matches!(
                (&op.left, &op.right),
                (Expression::Column(_), Expression::Boolean(_))
                    | (Expression::Boolean(_), Expression::Column(_))
            ) =>
        {
            Some("column_and_boolean")
        }
        Expression::Concat(op)
            if [&op.left, &op.right].into_iter().any(|mut part| {
                while let Expression::Paren(paren) = part {
                    part = &paren.this;
                }
                matches!(part, Expression::Eq(_))
            }) =>
        {
            Some("concat_equality")
        }
        Expression::Interval(interval) => interval_qualifier(interval),
        Expression::In(test) if test.query.is_some() => Some("in_subquery"),
        Expression::Like(like) => match like.quantifier.as_deref() {
            Some("ALL") => Some("like_all"),
            Some("ANY") => Some("like_any"),
            _ => None,
        },
        Expression::Cast(cast) => match &cast.to {
            DataType::Array { .. } => Some("structured_array"),
            DataType::Object { fields, .. } if !fields.is_empty() => Some("structured_object"),
            _ => None,
        },
        Expression::Column(column) if column.name.quoted => Some("quoted_identifier"),
        Expression::Column(_) => Some("plain_identifier"),
        Expression::Select(select)
            if select
                .expressions
                .iter()
                .any(|item| matches!(item, Expression::Column(_))) =>
        {
            Some("select_columns")
        }
        _ => None,
    }
}

/// The shape key of a call its clause sets apart: an aggregate before `WITHIN GROUP` outside a window, or one with `ORDER BY` among its arguments.
fn clause_call_key(node: &Expression, windowed: bool) -> Option<String> {
    let (prefix, name) = match node {
        Expression::WithinGroup(within) if !windowed => match &within.this {
            Expression::Function(function) => (CALL_WITHIN_GROUP, &function.name),
            Expression::AggregateFunction(function) => (CALL_WITHIN_GROUP, &function.name),
            _ => return None,
        },
        Expression::AggregateFunction(function) if !function.order_by.is_empty() => {
            (CALL_ORDERED, &function.name)
        }
        _ => return None,
    };
    Some(format!("{prefix}{}", name.to_ascii_uppercase()))
}

/// A call's shape key: over a window, with named arguments, without parentheses, or plain.
fn call_key(name: &str, args: &[Expression], windowed: bool, bare: bool) -> String {
    let named = args
        .iter()
        .any(|argument| matches!(argument, Expression::NamedArgument(_)));
    let prefix = match (windowed, named, bare) {
        (true, _, _) => CALL_OVER,
        (false, true, _) => CALL_NAMED,
        (false, false, true) => CALL_BARE,
        (false, false, false) => CALL,
    };
    format!("{prefix}{}", name.to_ascii_uppercase())
}
