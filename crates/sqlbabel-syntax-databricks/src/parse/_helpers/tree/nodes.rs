//! Shared-tree nodes with every field set, so the grammar code names only what it parsed.

use crate::parse::constants::{KEPT_VALUE_WRAPPERS, MAX_TREE_DEPTH, MINUS};
use sqlbabel_syntax::DataType;
use sqlbabel_syntax::expressions::columns::models::{ColumnConstraint, ColumnDef};
use sqlbabel_syntax::expressions::functions::models::{
    AggregateFunction, Function, WindowFunction,
};
use sqlbabel_syntax::expressions::names::models::{
    BooleanLiteral, Column, DefaultKeyword, Identifier, Literal, Null, Star, TableRef,
};
use sqlbabel_syntax::expressions::operators::models::{
    Alias, Between, BinaryOp, Case, Cast, DotAccess, Exists, In, IsNull, LambdaExpr, Lateral,
    OperatorSpelling, Parameter, ParameterStyle,
};
use sqlbabel_syntax::expressions::queries::models::{
    Cte, Except, Intersect, Join, JoinKind, JoinedTable, Ordered, Over, Subquery, Union, Values,
    WindowFrame,
};
use sqlbabel_syntax::expressions::statements::models::{
    Command, Delete, Insert, Paren, Update, UtilityStatement, Var,
};
use sqlbabel_syntax::expressions::tables::models::{ConstraintType, Property};
use sqlbabel_syntax::expressions::types::models::Tuple;
use sqlbabel_syntax::tokens::models::SeparatorSpans;
use sqlbabel_syntax::tokens::models::SourceSpan;
use sqlbabel_syntax::{Expression, ExpressionWalk};

pub(crate) fn column(table: Option<Identifier>, name: Identifier) -> Expression {
    let span = name.span;
    Expression::Column(Box::new(Column {
        name,
        table,
        join_mark: false,
        trailing_comments: Vec::new(),
        span,
        inferred_type: None,
        position: None,
    }))
}

/// A column reference from its dotted names: `a`, `t.a`, or a field of `s.t.a` as dot access.
pub(crate) fn column_from(parts: Vec<Identifier>) -> Expression {
    let mut parts = parts.into_iter();
    let first: Identifier = parts.next().unwrap_or_else(Identifier::empty);
    let Some(second) = parts.next() else {
        return column(None, first);
    };
    parts.fold(column(Some(first), second), dot)
}

/// A qualified name with each part kept: the name itself, or its later parts as dot access.
pub(crate) fn qualified(parts: Vec<Identifier>) -> Expression {
    let mut parts = parts.into_iter();
    let first: Identifier = parts.next().unwrap_or_else(Identifier::empty);
    parts.fold(Expression::Identifier(first), dot)
}

/// A qualified name's leading parts and its last part.
pub(crate) fn qualifier_and_name(mut parts: Vec<Identifier>) -> (Vec<Identifier>, Identifier) {
    let name: Identifier = parts.pop().unwrap_or_else(Identifier::empty);
    (parts, name)
}

pub(crate) fn dot(this: Expression, field: Identifier) -> Expression {
    Expression::Dot(Box::new(DotAccess {
        this,
        field,
        inferred_type: None,
    }))
}

pub(crate) fn star(table: Option<Identifier>, except: Option<Vec<Identifier>>) -> Star {
    Star {
        table,
        ilike: None,
        except,
        replace: None,
        rename: None,
        trailing_comments: Vec::new(),
        span: SourceSpan::default(),
        qualified: None,
    }
}

/// A multi-part name as one identifier: the part itself, or the parts joined by `.`, each quoted part in backticks.
pub(crate) fn joined(mut parts: Vec<Identifier>) -> Identifier {
    match parts.len() {
        1 => parts.remove(0),
        _ => Identifier::new(
            parts
                .iter()
                .map(|part| match part.quoted {
                    true => format!("`{}`", part.name.replace('`', "``")),
                    false => part.name.clone(),
                })
                .collect::<Vec<String>>()
                .join("."),
        ),
    }
}

/// `?` (no name) or `:name`.
pub(crate) fn parameter(name: Option<String>) -> Expression {
    let style: ParameterStyle = match name {
        Some(_) => ParameterStyle::Colon,
        None => ParameterStyle::Question,
    };
    Expression::Parameter(Box::new(Parameter {
        name,
        index: None,
        style,
        quoted: false,
        string_quoted: false,
        expression: None,
        span: SourceSpan::default(),
        data_type: None,
    }))
}

pub(crate) fn lambda(parameters: Vec<Identifier>, body: Expression) -> Expression {
    let parameter_types = vec![None; parameters.len()];
    Expression::Lambda(Box::new(LambdaExpr {
        parameters,
        body,
        colon: false,
        parameter_types,
    }))
}

/// An assigned value that is the bare word DEFAULT, as the column's default value.
pub(crate) fn default_value(value: Expression) -> Expression {
    match &value {
        Expression::Column(column)
            if column.table.is_none()
                && !column.name.quoted
                && column.name.name.eq_ignore_ascii_case("DEFAULT") =>
        {
            Expression::DefaultKeyword(DefaultKeyword)
        }
        _ => value,
    }
}

/// The positions of the items whose flag is set, such as values written without `=`.
pub(crate) fn flagged<T>(items: &[(T, bool)]) -> Vec<usize> {
    (0..items.len()).filter(|at| items[*at].1).collect()
}

/// A keyword written as a word in a keyword tuple, such as `DELETE` or `UPDATE`.
pub(crate) fn var(text: &str) -> Expression {
    Expression::Var(Box::new(Var {
        this: text.to_owned(),
    }))
}

/// A keyword clause: its words, and its value when one is written.
pub(crate) fn property(words: &str, value: Option<Expression>) -> Expression {
    Expression::Property(Box::new(Property {
        this: Box::new(var(words)),
        value: value.map(Box::new),
    }))
}

/// A statement the shared tree has no node for: its keywords, then its parts in order.
pub(crate) fn utility(kind: String, operands: Vec<Expression>) -> Expression {
    Expression::UtilityStatement(Box::new(UtilityStatement {
        into: None,
        kind,
        options: Vec::new(),
        operands,
    }))
}

pub(crate) fn literal(value: Literal) -> Expression {
    Expression::Literal(Box::new(value))
}

pub(crate) fn string(text: &str) -> Expression {
    literal(Literal::String(text.to_owned()))
}

pub(crate) fn boolean(value: bool) -> Expression {
    Expression::Boolean(BooleanLiteral { value })
}

pub(crate) fn null() -> Expression {
    Expression::Null(Null)
}

pub(crate) fn binary(
    kind: fn(Box<BinaryOp>) -> Expression,
    left: Expression,
    right: Expression,
) -> Expression {
    kind(Box::new(BinaryOp::new(left, right)))
}

/// A property's `key = value`, marked when its value followed the key without `=`.
pub(crate) fn property_node(
    key: Expression,
    value: Expression,
    without_equals: bool,
) -> Expression {
    let node: Expression = binary(Expression::Eq, key, value);
    match without_equals {
        true => written_as(node, OperatorSpelling::Omitted),
        false => node,
    }
}

/// `node` marked with the operator spelling written for it, when another spelling shares it.
pub(crate) fn written_as(mut node: Expression, spelling: OperatorSpelling) -> Expression {
    match &mut node {
        Expression::Eq(op) | Expression::Neq(op) | Expression::NullSafeEq(op) => {
            op.written_as = Some(spelling)
        }
        Expression::Function(call) => call.written_as = Some(spelling),
        _ => {}
    }
    node
}

pub(crate) fn cast(this: Expression, to: DataType, double_colon_syntax: bool) -> Cast {
    Cast {
        this,
        to,
        trailing_comments: Vec::new(),
        double_colon_syntax,
        typed_literal: false,
        format: None,
        default: None,
        inferred_type: None,
        span: SourceSpan(None),
    }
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

pub(crate) fn between(
    this: Expression,
    low: Expression,
    high: Expression,
    not: bool,
) -> Expression {
    Expression::Between(Box::new(Between {
        operator_span: Default::default(),
        this,
        low,
        high,
        not,
        symmetric: None,
        span: SourceSpan(None),
    }))
}

pub(crate) fn null_test(this: Expression, not: bool) -> Expression {
    Expression::IsNull(Box::new(IsNull {
        this,
        not,
        postfix_form: false,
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

pub(crate) fn alias(this: Expression, name: Identifier, explicit: bool) -> Expression {
    let mut node: Alias = Alias::new(this, name);
    node.alias_explicit_as = explicit;
    Expression::Alias(Box::new(node))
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

/// A call of a built-in written without a name list, such as `CURRENT_DATE`.
pub(crate) fn call(name: &str, args: Vec<Expression>) -> Expression {
    Expression::Function(Box::new(function(vec![Identifier::new(name)], args)))
}

pub(crate) fn aggregate(
    function: Function,
    filter: Option<Expression>,
    ignore_nulls: Option<bool>,
) -> Expression {
    let name: String = match function.qualified_name.is_empty() {
        true => function.name,
        false => function
            .qualified_name
            .iter()
            .map(|part| part.name.as_str())
            .collect::<Vec<&str>>()
            .join("."),
    };
    Expression::AggregateFunction(Box::new(AggregateFunction {
        name_span: function.name_span,
        name,
        args: function.args,
        set_quantifier: function.set_quantifier,
        filter,
        ignore_nulls,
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
    let span = last.span;
    let mut table: TableRef = TableRef::new(String::new());
    table.name = last;
    table.span = span;
    table.schema = name.pop();
    let catalog: Option<Identifier> = name.pop();
    table.catalog = match (catalog, name.is_empty()) {
        (Some(catalog), false) => {
            name.push(catalog);
            let joined: String = name
                .iter()
                .map(|part| part.name.as_str())
                .collect::<Vec<&str>>()
                .join(".");
            Some(Identifier::new(joined))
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

pub(crate) fn lateral(this: Expression, alias: Option<TableAlias>) -> Expression {
    let (alias, columns, alias_explicit_as) = match alias {
        Some(alias) => (Some(alias.name), alias.columns, alias.explicit),
        None => (None, Vec::new(), false),
    };
    Expression::Lateral(Box::new(Lateral {
        alias_explicit_as,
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
    let keyword: Option<String> = (operator == MINUS).then(|| operator.to_owned());
    macro_rules! node {
        ($variant:ident, $node:ident) => {
            Expression::$variant(Box::new($node {
                result_clause: None,
                outer: false,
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
                with_ties: false,
                keyword,
                span: SourceSpan(None),
                operator_span,
                row_limit_span: SourceSpan(None),
            }))
        };
    }
    match operator {
        "INTERSECT" => node!(Intersect, Intersect),
        "EXCEPT" | "MINUS" => node!(Except, Except),
        _ => node!(Union, Union),
    }
}

/// VALUES of `rows`, those at `bare_rows` written without parentheses, and its alias.
pub(crate) fn values(
    rows: Vec<Vec<Expression>>,
    bare_rows: Vec<usize>,
    alias: Option<TableAlias>,
) -> Expression {
    let (alias, column_aliases, alias_explicit_as) = match alias {
        Some(alias) => (Some(alias.name), alias.columns, alias.explicit),
        None => (None, Vec::new(), false),
    };
    Expression::Values(Box::new(Values {
        keyword_span: Default::default(),
        alias_explicit_as,
        expressions: rows
            .into_iter()
            .map(|expressions| Tuple { expressions })
            .collect(),
        alias,
        column_aliases,
        bare_rows,
    }))
}

pub(crate) fn cte(alias: Identifier, columns: Vec<Identifier>, this: Expression) -> Cte {
    Cte {
        alias,
        this,
        columns,
        materialized: None,
        key_expressions: Vec::new(),
        alias_first: true,
        comments: Vec::new(),
        search_cycle: Vec::new(),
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

pub(crate) fn insert(table: TableRef) -> Insert {
    Insert {
        top: None,
        no_into: false,
        keyword_span: Default::default(),
        table,
        column_targets: Vec::new(),
        overriding: None,
        returning_aliases: Vec::new(),
        columns: Vec::new(),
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
        assignments: Vec::new(),
        current_of: None,
        returning_aliases: Vec::new(),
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
        conflict_action: None,
    }
}

pub(crate) fn delete(table: TableRef) -> Delete {
    Delete {
        top: None,
        in_partition: None,
        keyword_span: Default::default(),
        table,
        current_of: None,
        returning_aliases: Vec::new(),
        using_items: Vec::new(),
        using_joins: Vec::new(),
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
        settings: Vec::new(),
    }
}

/// `column` with `collation`, when written, as its COLLATE constraint.
pub(crate) fn collate(mut column: ColumnDef, collation: Option<Identifier>) -> ColumnDef {
    if let Some(collation) = collation {
        column
            .constraints
            .push(ColumnConstraint::Collate(collation));
        column.constraint_order.push(ConstraintType::Collate);
    }
    column
}

/// Whether `value` nests too deeply to keep where a gap used to drop it, so keeping it could refuse the statement.
pub(crate) fn too_deep_to_keep(value: &Expression) -> bool {
    value.tree_depth() + KEPT_VALUE_WRAPPERS > MAX_TREE_DEPTH
}
