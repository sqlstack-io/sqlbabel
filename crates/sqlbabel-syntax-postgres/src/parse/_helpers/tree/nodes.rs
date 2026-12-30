//! Shared-tree nodes with every field set, so the grammar code names only what it parsed.

use sqlbabel_syntax::DataType;
use sqlbabel_syntax::Expression;
use sqlbabel_syntax::expressions::functions::models::SetQuantifier;
use sqlbabel_syntax::expressions::functions::models::{
    AggregateFunction, Function, WindowFunction,
};
use sqlbabel_syntax::expressions::names::models::{
    BooleanLiteral, Column, Identifier, Literal, Null, Star, TableRef,
};
use sqlbabel_syntax::expressions::operators::models::{
    Between, BinaryOp, Case, Cast, Exists, In, IsNull, KeywordCall, Lateral, Parameter,
    ParameterStyle,
};
use sqlbabel_syntax::expressions::queries::models::{
    Cte, Except, Intersect, Join, JoinKind, JoinedTable, Ordered, Over, Subquery, Union, Values,
    WindowFrame,
};
use sqlbabel_syntax::expressions::statements::models::{Command, Delete, Insert, Paren, Update};
use sqlbabel_syntax::expressions::types::models::Tuple;
use sqlbabel_syntax::tokens::models::SeparatorSpans;
use sqlbabel_syntax::tokens::models::SourceSpan;

pub(crate) fn column(table: Option<Identifier>, name: Identifier) -> Expression {
    Expression::Column(Box::new(Column {
        name,
        table,
        join_mark: false,
        trailing_comments: Vec::new(),
        span: None,
        inferred_type: None,
        position: None,
    }))
}

pub(crate) fn star(table: Option<Identifier>) -> Expression {
    Expression::Star(Box::new(Star {
        table,
        ilike: None,
        except: None,
        replace: None,
        rename: None,
        trailing_comments: Vec::new(),
        span: SourceSpan::default(),
        qualified: None,
    }))
}

pub(crate) fn literal(value: Literal) -> Expression {
    Expression::Literal(Box::new(value))
}

pub(crate) fn boolean(value: bool) -> Expression {
    Expression::Boolean(BooleanLiteral { value })
}

pub(crate) fn null() -> Expression {
    Expression::Null(Null)
}

pub(crate) fn parameter(index: u32) -> Expression {
    Expression::Parameter(Box::new(Parameter {
        name: None,
        index: Some(index),
        style: ParameterStyle::Dollar,
        quoted: false,
        string_quoted: false,
        expression: None,
        span: SourceSpan::default(),
        data_type: None,
    }))
}

pub(crate) fn binary(
    kind: fn(Box<BinaryOp>) -> Expression,
    left: Expression,
    right: Expression,
) -> Expression {
    kind(Box::new(BinaryOp::new(left, right)))
}

pub(crate) fn cast(this: Expression, to: DataType, double_colon_syntax: bool) -> Expression {
    Expression::Cast(Box::new(Cast {
        this,
        to,
        trailing_comments: Vec::new(),
        double_colon_syntax,
        typed_literal: false,
        format: None,
        default: None,
        inferred_type: None,
        span: SourceSpan(None),
    }))
}

pub(crate) fn case(
    operand: Option<Expression>,
    whens: Vec<(Expression, Expression)>,
    else_: Option<Expression>,
    (keyword_spans, when_spans, else_span): (SeparatorSpans, SeparatorSpans, SourceSpan),
) -> Expression {
    Expression::Case(Box::new(Case {
        when_spans,
        operand,
        whens,
        else_,
        comments: Vec::new(),
        inferred_type: None,
        span: SourceSpan(None),
        keyword_spans,
        else_span,
    }))
}

pub(crate) fn in_list(
    this: Expression,
    expressions: Vec<Expression>,
    query: Option<Expression>,
    not: bool,
) -> Expression {
    Expression::In(Box::new(In {
        operator_span: Default::default(),
        this,
        expressions,
        query,
        not,
        global: false,
        unnest: None,
        is_field: false,
        span: SourceSpan(None),
        trailing_comma: false,
    }))
}

/// `this [NOT] BETWEEN [SYMMETRIC] low AND high`, with `bounds` as `(low, high)`.
pub(crate) fn between(
    this: Expression,
    bounds: (Expression, Expression),
    not: bool,
    symmetric: Option<bool>,
) -> Expression {
    let (low, high) = bounds;
    Expression::Between(Box::new(Between {
        operator_span: Default::default(),
        this,
        low,
        high,
        not,
        symmetric,
        span: SourceSpan(None),
    }))
}

pub(crate) fn null_test(this: Expression, not: bool, postfix_form: bool) -> Expression {
    Expression::IsNull(Box::new(IsNull {
        this,
        not,
        postfix_form,
        span: SourceSpan(None),
    }))
}

pub(crate) fn exists(this: Expression) -> Expression {
    Expression::Exists(Box::new(Exists {
        this,
        not: false,
        span: SourceSpan(None),
    }))
}

pub(crate) fn paren(this: Expression) -> Expression {
    Expression::Paren(Box::new(Paren {
        this,
        trailing_comments: Vec::new(),
        span: SourceSpan(None),
    }))
}

pub(crate) fn tuple(expressions: Vec<Expression>) -> Expression {
    Expression::Tuple(Box::new(Tuple { expressions }))
}

/// A call written with keywords, such as `JSON_VALUE (...)` or `x IS DOCUMENT`.
pub(crate) fn keyword_call(
    kind: &str,
    operands: Vec<Expression>,
    options: Vec<Expression>,
) -> Expression {
    Expression::KeywordCall(Box::new(KeywordCall {
        kind: kind.to_owned(),
        operands,
        options,
        call_span: Default::default(),
    }))
}

/// A name's parts joined by `.`, quoting a part that holds `.` or `"`, so one text names one list.
pub(crate) fn name_text(parts: &[Identifier]) -> String {
    parts
        .iter()
        .map(|part| match part.name.contains(['.', '"']) {
            true => format!("\"{}\"", part.name.replace('"', "\"\"")),
            false => part.name.clone(),
        })
        .collect::<Vec<String>>()
        .join(".")
}

/// Whether `c` may appear in a name `quote_ident` leaves bare.
fn is_bare_char(c: char) -> bool {
    c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '$'
}

/// One type name part, quoted as written or as `quote_ident` would, quotes doubled.
fn type_name_part(part: &Identifier) -> String {
    let bare: bool = !part.quoted
        && !part.name.is_empty()
        && !part.name.starts_with(|c: char| c.is_ascii_digit())
        && part.name.chars().all(is_bare_char);
    match bare {
        true => part.name.clone(),
        false => format!("\"{}\"", part.name.replace('"', "\"\"")),
    }
}

/// A type name's parts joined by `.`, each quoted as `type_name_part` gives it.
pub(crate) fn type_name_text(parts: &[Identifier]) -> String {
    parts
        .iter()
        .map(type_name_part)
        .collect::<Vec<String>>()
        .join(".")
}

/// A function call; a qualified name keeps its parts and joins them into `name`.
pub(crate) fn function(name: Vec<Identifier>, args: Vec<Expression>) -> Function {
    let joined: String = name
        .iter()
        .map(|part| part.name.as_str())
        .collect::<Vec<&str>>()
        .join(".");
    let quoted: bool = name.iter().any(|part| part.quoted);
    let name_span: SourceSpan = SourceSpan(name.last().and_then(|part| part.span));
    Function {
        name_span,
        qualified_name: match name.len() {
            1 => Vec::new(),
            _ => name,
        },
        name: joined,
        args,
        quoted,
        ..Function::default()
    }
}

pub(crate) fn aggregate(
    function: Function,
    distinct: bool,
    filter: Option<Expression>,
    order_by: Vec<Ordered>,
) -> Expression {
    let parts: Vec<Identifier> = match function.qualified_name.is_empty() {
        true => vec![Identifier {
            quoted: function.quoted,
            ..Identifier::new(function.name)
        }],
        false => function.qualified_name.clone(),
    };
    Expression::AggregateFunction(Box::new(AggregateFunction {
        name_span: function.name_span,
        name: name_text(&parts),
        args: function.args,
        set_quantifier: SetQuantifier::from_distinct(distinct),
        filter,
        order_by,
        qualified_name: function.qualified_name,
        quoted: function.quoted,
        ..AggregateFunction::default()
    }))
}

pub(crate) fn window_function(this: Expression, over: Over) -> Expression {
    Expression::WindowFunction(Box::new(WindowFunction {
        this,
        over,
        keep: None,
        inferred_type: None,
        span: SourceSpan(None),
    }))
}

pub(crate) fn over(
    window_name: Option<Identifier>,
    partition_by: Vec<Expression>,
    order_by: Vec<Ordered>,
    frame: Option<WindowFrame>,
) -> Over {
    Over {
        window_name,
        partition_by,
        order_by,
        frame,
        alias: None,
    }
}

pub(crate) fn ordered(
    this: Expression,
    desc: bool,
    explicit_asc: bool,
    nulls_first: Option<bool>,
) -> Ordered {
    Ordered {
        nulls_auto: false,
        this,
        desc,
        nulls_first,
        explicit_asc,
        with_fill: None,
        long_direction: false,
    }
}

/// A table from its qualified name; parts before `catalog.schema.name` join the catalog as one dotted name.
pub(crate) fn table(mut name: Vec<Identifier>) -> TableRef {
    let last: Identifier = name.pop().unwrap_or_else(Identifier::empty);
    let mut table: TableRef = TableRef::new(String::new());
    table.name = last;
    table.schema = name.pop();
    let catalog: Option<Identifier> = name.pop();
    table.catalog = match (catalog, name.is_empty()) {
        (Some(catalog), false) => {
            name.push(catalog);
            Some(Identifier::new(name_text(&name)))
        }
        (catalog, _) => catalog,
    };
    table
}

/// A table alias: its name, its column names, and whether `AS` was written.
pub(crate) struct TableAlias {
    pub(crate) name: Identifier,
    pub(crate) columns: Vec<Identifier>,
    pub(crate) explicit: bool,
}

/// What follows a join's right side: nothing, `ON condition`, or `USING (columns)`.
pub(crate) enum JoinConstraint {
    None,
    /// The condition, and where its ON is written.
    On(Box<Expression>, SourceSpan),
    Using(Vec<Identifier>),
}

pub(crate) fn subquery(this: Expression, alias: Option<TableAlias>, lateral: bool) -> Expression {
    let (alias, column_aliases, alias_explicit_as) = match alias {
        Some(alias) => (Some(alias.name), alias.columns, alias.explicit),
        None => (None, Vec::new(), false),
    };
    Expression::Subquery(Box::new(Subquery {
        row_limit_span: Default::default(),
        this,
        alias,
        column_aliases,
        alias_explicit_as,
        alias_keyword: None,
        order_by: None,
        limit: None,
        offset: None,
        distribute_by: None,
        sort_by: None,
        cluster_by: None,
        lateral,
        modifiers_inside: false,
        trailing_comments: Vec::new(),
        inferred_type: None,
        span: SourceSpan(None),
        table_sample: None,
        watermark: None,
        ctes_outside: false,
        windows: None,
    }))
}

pub(crate) fn lateral(
    this: Expression,
    alias: Option<Identifier>,
    columns: Vec<Identifier>,
) -> Expression {
    Expression::Lateral(Box::new(Lateral {
        alias_explicit_as: false,
        this: Box::new(this),
        view: None,
        outer: None,
        alias_quoted: alias.as_ref().is_some_and(|alias| alias.quoted),
        alias_span: SourceSpan(alias.as_ref().and_then(|alias| alias.span)),
        alias: alias.map(|alias| alias.name),
        cross_apply: None,
        ordinality: None,
        implicit: false,
        column_aliases_quoted: columns.iter().map(|column| column.quoted).collect(),
        column_aliases: columns.into_iter().map(|column| column.name).collect(),
        span: SourceSpan(None),
    }))
}

/// A join of `kind`, with `keywords` as whether `INNER` and `OUTER` were written.
pub(crate) fn join(
    this: Expression,
    kind: JoinKind,
    constraint: JoinConstraint,
    keywords: (bool, bool),
) -> Join {
    let mut on_span: SourceSpan = SourceSpan::default();
    let (on, using) = match constraint {
        JoinConstraint::None => (None, Vec::new()),
        JoinConstraint::On(condition, keyword) => {
            on_span = keyword;
            (Some(*condition), Vec::new())
        }
        JoinConstraint::Using(columns) => (None, columns),
    };
    Join {
        kind_span: Default::default(),
        keyword_span: Default::default(),
        on_span,
        using_alias: None,
        this,
        on,
        using,
        kind,
        use_inner_keyword: keywords.0,
        use_outer_keyword: keywords.1,
        deferred_condition: false,
        locality: None,
        strictness: None,
        join_hint: None,
        match_condition: None,
        pivots: Vec::new(),
        comments: Vec::new(),
        nesting_group: 0,
        directed: false,
        first_last: None,
        first_last_alias: None,
        span: SourceSpan(None),
        nearest_by: None,
        by_type: None,
    }
}

pub(crate) fn joined_table(
    left: Expression,
    joins: Vec<Join>,
    alias: Option<Identifier>,
) -> Expression {
    Expression::JoinedTable(Box::new(JoinedTable {
        left,
        joins,
        lateral_views: Vec::new(),
        alias,
    }))
}

/// UNION, INTERSECT or EXCEPT of `left` and `right`, with `quantifier` as (`ALL`, `DISTINCT`).
pub(crate) fn set_operation(
    (operator, operator_span): (&str, SourceSpan),
    left: Expression,
    right: Expression,
    quantifier: (bool, bool),
) -> Expression {
    let (all, distinct) = quantifier;
    macro_rules! node {
        ($variant:ident, $node:ident) => {
            Expression::$variant(Box::new($node {
                result_clause: None,
                outer: false,
                with_ties: false,
                keyword: None,
                left,
                right,
                all,
                distinct,
                with: None,
                order_by: None,
                limit: None,
                offset: None,
                distribute_by: None,
                sort_by: None,
                cluster_by: None,
                by_name: false,
                side: None,
                kind: None,
                corresponding: false,
                strict: false,
                on_columns: Vec::new(),
                locks: Vec::new(),
                span: SourceSpan(None),
                operator_span,
                row_limit_span: SourceSpan(None),
            }))
        };
    }
    match operator {
        "intersect" => node!(Intersect, Intersect),
        "except" => node!(Except, Except),
        _ => node!(Union, Union),
    }
}

pub(crate) fn values(rows: Vec<Vec<Expression>>) -> Expression {
    Expression::Values(Box::new(Values {
        keyword_span: Default::default(),
        alias_explicit_as: false,
        expressions: rows
            .into_iter()
            .map(|expressions| Tuple { expressions })
            .collect(),
        alias: None,
        column_aliases: Vec::new(),
        bare_rows: Vec::new(),
    }))
}

pub(crate) fn cte(
    alias: Identifier,
    columns: Vec<Identifier>,
    this: Expression,
    materialized: Option<bool>,
) -> Cte {
    Cte {
        search_cycle: Vec::new(),
        alias,
        this,
        columns,
        materialized,
        key_expressions: Vec::new(),
        alias_first: true,
        comments: Vec::new(),
        span: SourceSpan(None),
        key_items: Vec::new(),
        as_omitted: false,
    }
}

pub(crate) fn command(text: &str) -> Expression {
    Expression::Command(Box::new(Command {
        this: text.to_owned(),
    }))
}

pub(crate) fn insert(table: TableRef, columns: Vec<Identifier>) -> Insert {
    Insert {
        top: None,
        no_into: false,
        keyword_span: Default::default(),
        column_targets: Vec::new(),
        table,
        columns,
        values: Vec::new(),
        query: None,
        overwrite: false,
        partition: Vec::new(),
        directory: None,
        returning: Vec::new(),
        output: None,
        on_conflict: None,
        leading_comments: Vec::new(),
        if_exists: false,
        with: None,
        ignore: false,
        source_alias: None,
        alias: None,
        alias_explicit_as: false,
        default_values: false,
        by_name: false,
        conflict_action: None,
        is_replace: false,
        hint: None,
        replace_where: None,
        source: None,
        function_target: None,
        partition_by: None,
        settings: Vec::new(),
        overriding: None,
        returning_aliases: Vec::new(),
        schema_evolution: false,
        replace_on: None,
        replace_using: Vec::new(),
        table_keyword: false,
        on_conflict_chain: Vec::new(),
        by_position: false,
    }
}

pub(crate) fn update(table: TableRef) -> Update {
    Update {
        top: None,
        on_cluster: None,
        in_partition: None,
        settings: Vec::new(),
        keyword_span: Default::default(),
        table,
        hint: None,
        extra_tables: Vec::new(),
        table_joins: Vec::new(),
        set: Vec::new(),
        from_clause: None,
        from_joins: Vec::new(),
        where_clause: None,
        returning: Vec::new(),
        output: None,
        with: None,
        leading_comments: Vec::new(),
        limit: None,
        order_by: None,
        from_before_set: false,
        assignments: Vec::new(),
        current_of: None,
        returning_aliases: Vec::new(),
        conflict_action: None,
    }
}

pub(crate) fn delete(table: TableRef) -> Delete {
    Delete {
        top: None,
        in_partition: None,
        keyword_span: Default::default(),
        using_items: Vec::new(),
        using_joins: Vec::new(),
        table,
        hint: None,
        on_cluster: None,
        alias: None,
        alias_explicit_as: false,
        using: Vec::new(),
        where_clause: None,
        output: None,
        leading_comments: Vec::new(),
        with: None,
        limit: None,
        order_by: None,
        returning: Vec::new(),
        tables: Vec::new(),
        tables_from_using: false,
        joins: Vec::new(),
        force_index: None,
        no_from: false,
        current_of: None,
        returning_aliases: Vec::new(),
        settings: Vec::new(),
    }
}
