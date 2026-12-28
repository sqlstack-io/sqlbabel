//! `ParserSelectWithUnionQuery`, `ParserSelectQuery`, `ParserWithElement` and settings lists.

use sqlbabel_syntax::Expression;
use sqlbabel_syntax::expressions::names::models::Identifier;
use sqlbabel_syntax::expressions::operators::models::{Cube, GroupingSets, Rollup};
use sqlbabel_syntax::expressions::queries::models::{
    Cte, Fetch, GroupBy, Having, Limit, NamedWindow, Offset, OrderBy, Ordered, Qualify, Select,
    Top, Where, With,
};
use sqlbabel_syntax::expressions::statements::models::Annotated;
use sqlbabel_syntax::tokens::models::SourceSpan;

use crate::parse::_helpers::tree::cursor::{Parser, Parsing, is_identifier};
use crate::parse::_helpers::tree::nodes::{
    binary, call, column_from, cte, set_operation, string, var,
};
use crate::scan::main::lex::lex;
use crate::scan::main::unquote::unquote;
use crate::scan::models::TokenKind;

/// The precedence of a set operator: `INTERSECT` binds tighter than `UNION` and `EXCEPT`.
fn set_level(word: &str) -> Option<u8> {
    match word {
        "UNION" | "EXCEPT" => Some(1),
        "INTERSECT" => Some(2),
        _ => None,
    }
}

fn order_by(expressions: Vec<Ordered>) -> OrderBy {
    OrderBy {
        keyword_span: Default::default(),
        expressions,
        siblings: false,
        comments: Vec::new(),
        all: None,
    }
}

fn limit(this: Expression) -> Limit {
    Limit {
        this,
        percent: false,
        comments: Vec::new(),
    }
}

impl Parser<'_> {
    /// `ParserSelectWithUnionQuery`: queries joined by `UNION`, `EXCEPT` and `INTERSECT`.
    pub(crate) fn select_with_union(&mut self) -> Parsing<Expression> {
        self.deeper(|parser| {
            let first: usize = parser.at;
            let query: Expression = parser.union_term(0)?;
            Ok(parser.respanned(first, query))
        })
    }

    /// Set operations of precedence above `min`, left-associative.
    fn union_term(&mut self, min: u8) -> Parsing<Expression> {
        let first: usize = self.at;
        let mut left: Expression = self.union_element()?;
        let mut links: usize = 0;
        loop {
            let Some(word) = self.word_at(0) else {
                return Ok(left);
            };
            let Some(level) = set_level(&word) else {
                return Ok(left);
            };
            if level <= min {
                return Ok(left);
            }
            links += 1;
            self.within_depth(links)?;
            self.at += 1;
            let operator_span: SourceSpan = self.source_range(self.at - 1);
            let all: bool = self.eat_kw("ALL");
            let distinct: bool = !all && self.eat_kw("DISTINCT");
            let right: Expression = self.deeper(|parser| parser.union_term(level))?;
            left = self.spanned(
                first,
                set_operation((&word, operator_span), left, right, (all, distinct)),
            );
        }
    }

    /// `ParserUnionQueryElement`: a query in brackets, or a `SELECT`.
    fn union_element(&mut self) -> Parsing<Expression> {
        if self.is(TokenKind::OpeningRoundBracket) {
            let attempt = self.attempt(|parser| {
                parser.at += 1;
                let query: Expression = parser.select_with_union()?;
                parser.expect_kind(TokenKind::ClosingRoundBracket)?;
                Ok(query)
            });
            if let Ok(query) = attempt {
                return Ok(crate::parse::_helpers::tree::nodes::subquery(
                    query, None, false,
                ));
            }
        }
        self.select_query()
    }

    /// `ParserSelectQuery`.
    fn select_query(&mut self) -> Parsing<Expression> {
        let first: usize = self.at;
        let mut select: Select = Select::new();
        select.leading_comments = self.comments_before_next();
        if self.eat_kw("WITH") {
            select.with = Some(self.with_clause()?);
        }
        let from_first: bool = self.eat_kw("FROM");
        if from_first {
            select = self.clause_tables(select, false)?;
        }
        self.expect_kw("SELECT")?;
        select.select_span = self.token_range(self.at - 1);
        select.post_select_comments = self.comments_before_next();
        select = self.select_head(select)?;
        if !from_first && self.eat_kw("FROM") {
            select = self.clause_tables(select, true)?;
        }
        if select.from.is_some() && self.eat(TokenKind::OpeningRoundBracket) {
            select.table_column_aliases = self.comma_list(Self::ident)?;
            self.expect_kind(TokenKind::ClosingRoundBracket)?;
        }
        select = self.select_filters(select)?;
        select = self.select_grouping(select)?;
        select = self.select_ordering(select)?;
        select = self.select_limits(select)?;
        if self.eat_kw("SETTINGS") {
            select.settings = Some(self.settings_list()?);
        }
        Ok(self.spanned(first, Expression::Select(Box::new(select))))
    }

    /// The tables after a `FROM` just consumed, with that clause's positions.
    fn clause_tables(&mut self, select: Select, bare_alias: bool) -> Parsing<Select> {
        let keyword_span = self.token_range(self.at - 1);
        let from_at: usize = self.at;
        let mut select: Select = self.tables(select, bare_alias)?;
        select.alias_spans = self.aliased_names(from_at);
        if let Some(from) = select.from.as_mut() {
            from.keyword_span = keyword_span;
        }
        Ok(select)
    }

    /// `[ALL] [DISTINCT [ON (...)]] [ALL] [TOP n [WITH TIES]] expressions`.
    fn select_head(&mut self, mut select: Select) -> Parsing<Select> {
        select.list_head_span = self.token_range(self.at);
        let mut all: bool = self.eat_kw("ALL");
        if self.kws(&["DISTINCT", "ON"]) {
            select.distinct_span = self.token_range(self.at);
            self.at += 2;
            self.expect_kind(TokenKind::OpeningRoundBracket)?;
            select.distinct_on = Some(self.comma_list(|parser| parser.element())?);
            self.expect_kind(TokenKind::ClosingRoundBracket)?;
        } else if self.eat_kw("DISTINCT") {
            select.distinct = true;
            select.distinct_span = self.token_range(self.at - 1);
        }
        if !all {
            all = self.eat_kw("ALL");
        }
        if all && (select.distinct || select.distinct_on.is_some()) {
            return Err(self.error());
        }
        select.all = all;
        if self.kw("TOP") {
            select.row_limit_span = self.token_range(self.at);
            self.at += 1;
            let bracketed: bool = self.eat(TokenKind::OpeningRoundBracket);
            if !self.is(TokenKind::Number) {
                return Err(self.error());
            }
            let this = self.operand()?;
            if bracketed {
                self.expect_kind(TokenKind::ClosingRoundBracket)?;
            }
            select.top = Some(Top {
                this,
                percent: false,
                parenthesized: bracketed,
                with_ties: self.eat_kws(&["WITH", "TIES"]),
            });
        }
        let mut item_head: usize = self.at;
        let mut item_spans = sqlbabel_syntax::tokens::models::ItemSpans::default();
        select.expressions = self.comma_list(|parser| {
            let item: Expression = parser.aliased()?;
            item_spans.0.extend(parser.item_range(item_head));
            item_head = parser.at + 1;
            let trailing_comments = parser.comments_before_next();
            if trailing_comments.is_empty() {
                Ok(item)
            } else if let Expression::Alias(mut alias) = item {
                alias.trailing_comments = trailing_comments;
                Ok(Expression::Alias(alias))
            } else {
                Ok(Expression::Annotated(Box::new(Annotated {
                    this: item,
                    trailing_comments,
                    type_assertion: None,
                    type_like: None,
                })))
            }
        })?;
        select.item_spans = item_spans;
        Ok(select)
    }

    /// Preserve delimiters and nesting from the trivia between significant tokens.
    fn comments_before_next(&self) -> Vec<String> {
        let start = self.at.checked_sub(1).map_or(0, |i| self.tokens[i].end);
        let trivia = &self.sql[start..self.offset()];
        if trivia.trim().is_empty() {
            return Vec::new();
        }
        lex(trivia)
            .into_iter()
            .filter(|token| token.kind == TokenKind::Comment)
            .map(|token| token.value)
            .collect()
    }

    /// `PREWHERE` and `WHERE`.
    fn select_filters(&mut self, mut select: Select) -> Parsing<Select> {
        if self.eat_kw("PREWHERE") {
            select.prewhere = Some(Box::new(self.element()?));
        }
        if self.eat_kw("WHERE") {
            select.where_clause = Some(Where {
                this: self.element()?,
            });
        }
        Ok(select)
    }

    /// `GROUP BY`, `WITH ROLLUP|CUBE|TOTALS`, `HAVING`, `WINDOW` and `QUALIFY`.
    fn select_grouping(&mut self, mut select: Select) -> Parsing<Select> {
        if self.eat_kws(&["GROUP", "BY"]) {
            let mut group: GroupBy = GroupBy {
                keyword_span: self.token_range(self.at - 2),
                expressions: Vec::new(),
                all: None,
                totals: false,
                comments: Vec::new(),
                with_modifier: false,
            };
            if self.kw_in(0, &["ROLLUP", "CUBE"]) || self.kws(&["GROUPING", "SETS"]) {
                group.expressions = vec![self.grouping_modifier()?];
            } else if self.eat_kw("ALL") {
                group.all = Some(true);
            } else {
                group.expressions = self.comma_list(|parser| parser.element())?;
            }
            select.group_by = Some(group);
        }
        let mut totals: bool = false;
        if self.kw("WITH") {
            match self.word_at(1).as_deref() {
                Some("TOTALS") => totals = true,
                Some("ROLLUP" | "CUBE") => {
                    let group = select.group_by.get_or_insert_with(|| GroupBy {
                        keyword_span: Default::default(),
                        expressions: Vec::new(),
                        all: None,
                        totals: false,
                        comments: Vec::new(),
                        with_modifier: false,
                    });
                    let expressions = std::mem::take(&mut group.expressions);
                    group.with_modifier = true;
                    group.expressions.push(if self.kw_at(1, "CUBE") {
                        Expression::Cube(Box::new(Cube {
                            options: None,
                            expressions,
                        }))
                    } else {
                        Expression::Rollup(Box::new(Rollup {
                            options: None,
                            expressions,
                        }))
                    });
                }
                _ => return Err(self.error_at(1)),
            }
            self.at += 2;
        }
        if self.kw("WITH") {
            if totals || !self.kw_at(1, "TOTALS") {
                return Err(self.error_at(1));
            }
            totals = true;
            self.at += 2;
        }
        if totals {
            match &mut select.group_by {
                Some(group) => group.totals = true,
                None => {
                    let start: usize = self.offset();
                    self.gap("totals_without_group_by", start);
                }
            }
        }
        if self.eat_kw("HAVING") {
            select.having = Some(Having {
                this: self.element()?,
                comments: Vec::new(),
            });
        }
        if self.eat_kw("WINDOW") {
            select.windows = Some(self.comma_list(|parser| parser.named_window())?);
        }
        if self.eat_kw("QUALIFY") {
            select.qualify = Some(Qualify {
                this: self.element()?,
            });
        }
        Ok(select)
    }

    /// `ROLLUP (...)`, `CUBE (...)` or `GROUPING SETS (...)`, each set an element such as `(a, b)` or `()`.
    fn grouping_modifier(&mut self) -> Parsing<Expression> {
        let sets: bool = self.eat_kws(&["GROUPING", "SETS"]);
        let cube: bool = !sets && self.kw("CUBE");
        if !sets {
            self.at += 1;
        }
        self.expect_kind(TokenKind::OpeningRoundBracket)?;
        let expressions: Vec<Expression> = self.comma_list(|parser| parser.element())?;
        self.expect_kind(TokenKind::ClosingRoundBracket)?;
        Ok(match (sets, cube) {
            (true, _) => Expression::GroupingSets(Box::new(GroupingSets {
                options: None,
                expressions,
            })),
            (false, true) => Expression::Cube(Box::new(Cube {
                options: None,
                expressions,
            })),
            (false, false) => Expression::Rollup(Box::new(Rollup {
                options: None,
                expressions,
            })),
        })
    }

    /// `ParserWindowList`'s item: `name AS (definition)`.
    fn named_window(&mut self) -> Parsing<NamedWindow> {
        let name: Identifier = self.ident()?;
        self.expect_kw("AS")?;
        let spec = self.window_definition()?;
        Ok(NamedWindow { name, spec })
    }

    /// `ORDER BY` with `INTERPOLATE` after a `WITH FILL`.
    fn select_ordering(&mut self, mut select: Select) -> Parsing<Select> {
        if !self.eat_kws(&["ORDER", "BY"]) {
            return Ok(select);
        }
        let keyword_span = self.token_range(self.at - 2);
        let mut items = self.comma_list(Self::order_element)?;
        if let Some(fill) = items
            .iter_mut()
            .rev()
            .find_map(|item| item.with_fill.as_mut())
            && self.eat_kw("INTERPOLATE")
        {
            let interpolate = if self.eat(TokenKind::OpeningRoundBracket) {
                let columns = if self.eat(TokenKind::ClosingRoundBracket) {
                    Vec::new()
                } else {
                    let columns = self.comma_list(|parser| {
                        let name = Expression::Identifier(parser.ident()?);
                        if parser.eat_kw("AS") {
                            Ok(call("AS", vec![name, parser.expression()?]))
                        } else {
                            Ok(name)
                        }
                    })?;
                    self.expect_kind(TokenKind::ClosingRoundBracket)?;
                    columns
                };
                call("INTERPOLATE", columns)
            } else {
                var("INTERPOLATE")
            };
            fill.interpolate = Some(Box::new(interpolate));
        }
        select.order_by = Some(order_by(items).written_at(keyword_span));
        Ok(select)
    }

    /// `LIMIT [o,] n [OFFSET o] [WITH TIES] [BY ...]`, `OFFSET ... [FETCH ...]`, then a LIMIT.
    fn select_limits(&mut self, mut select: Select) -> Parsing<Select> {
        if self.kw_in(0, &["LIMIT", "OFFSET", "FETCH"]) {
            select.row_limit_span = self.token_range(self.at);
        }
        if self.eat_kw("LIMIT") {
            let (mut count, mut offset, mut comma) = self.limit_values()?;
            if self.eat_kw("BY") {
                if select.distinct_on.is_some() {
                    return Err(self.error());
                }
                select.limit_by_count = Some(Box::new(count));
                select.limit_by_offset = offset.map(Box::new);
                select.limit_by_comma = comma;
                select.limit_by = Some(match self.eat_kw("ALL") {
                    true => Vec::new(),
                    false => self.comma_list(|parser| parser.element())?,
                });
                if !self.eat_kw("LIMIT") {
                    return Ok(select);
                }
                (count, offset, comma) = self.limit_values()?;
            }
            if select.top.is_some() {
                return Err(self.error_with("Can not use TOP and LIMIT together", false));
            }
            select.limit_with_ties = self.eat_kws(&["WITH", "TIES"]);
            if select.limit_with_ties && (select.order_by.is_none() || select.distinct_on.is_some())
            {
                return Err(self.error());
            }
            select.limit = Some(limit(count));
            select.offset = offset.map(|this| Offset { this, rows: None });
            select.limit_comma = comma;
        } else if self.eat_kw("OFFSET") {
            let this: Expression = self.element()?;
            let row: bool = self.eat_kw("ROW");
            let rows: bool = self.eat_kw("ROWS");
            if row && rows {
                return Err(self.error_with("Can not use ROW and ROWS together", false));
            }
            select.offset = Some(Offset {
                this,
                rows: (row || rows).then_some(true),
            });
            select.offset_row = row;
            if !row && !rows {
                return Ok(select);
            }
        }
        if select.limit.is_none() && self.eat_kw("FETCH") {
            if select.order_by.is_none() {
                return Err(
                    self.error_with("Can not use OFFSET FETCH clause without ORDER BY", false)
                );
            }
            let direction = if self.eat_kw("FIRST") {
                "FIRST"
            } else {
                self.expect_kw("NEXT")?;
                "NEXT"
            };
            let count = self.element()?;
            select.fetch_row = self.eat_kw("ROW");
            if !select.fetch_row {
                self.expect_kw("ROWS")?;
            }
            let with_ties = self.eat_kws(&["WITH", "TIES"]);
            if !with_ties {
                self.expect_kw("ONLY")?;
            }
            select.fetch = Some(Fetch {
                direction: Some(direction.to_owned()),
                count: Some(count),
                percent: false,
                rows: true,
                with_ties,
            });
        }
        Ok(select)
    }

    /// `n`, `o, n` or `n OFFSET o`: count, offset and comma spelling.
    fn limit_values(&mut self) -> Parsing<(Expression, Option<Expression>, bool)> {
        let first: Expression = self.element()?;
        let values = if self.eat(TokenKind::Comma) {
            (self.element()?, Some(first), true)
        } else if self.eat_kw("OFFSET") {
            (first, Some(self.element()?), false)
        } else {
            (first, None, false)
        };
        Ok(values)
    }

    /// The error at the token `offset` ahead.
    pub(crate) fn error_at(&mut self, offset: usize) -> crate::parse::errors::ParseError {
        let at: usize = self.at;
        self.at = (at + offset).min(self.tokens.len());
        let error = self.error();
        self.at = at;
        error
    }

    /// `WITH [RECURSIVE] element, ...`, after `WITH`.
    pub(crate) fn with_clause(&mut self) -> Parsing<With> {
        let recursive: bool = self.eat_kw("RECURSIVE");
        let keyword_span = self.token_range(self.at - 1 - usize::from(recursive));
        let list_at: usize = self.at;
        let mut comma_spans = sqlbabel_syntax::tokens::models::SeparatorSpans::default();
        let ctes: Vec<Cte> = self.comma_list(|parser| {
            let first: usize = parser.at;
            if first > list_at {
                comma_spans.0.extend(parser.token_range(first - 1).0);
            }
            let mut node: Cte = parser.with_element()?;
            node.span = parser.source_range(first);
            Ok(node)
        })?;
        Ok(With {
            keyword_span,
            comma_spans,
            ctes,
            recursive,
            leading_comments: Vec::new(),
            search: None,
        })
    }

    /// `ParserWithElement`: `name [(aliases)] AS (query)`, or `expr [AS name]`.
    fn with_element(&mut self) -> Parsing<Cte> {
        let named = self.attempt(|parser| {
            let name: Identifier = match parser.is_at(0, is_identifier) {
                true => parser.ident()?,
                false => return Err(parser.error()),
            };
            let columns: Vec<Identifier> = match parser.is(TokenKind::OpeningRoundBracket) {
                true => {
                    parser.at += 1;
                    let columns: Vec<Identifier> = parser.comma_list(|parser| parser.ident())?;
                    parser.expect_kind(TokenKind::ClosingRoundBracket)?;
                    columns
                }
                false => Vec::new(),
            };
            parser.expect_kw("AS")?;
            if !parser.subquery_at(0) {
                return Err(parser.error());
            }
            parser.expect_kind(TokenKind::OpeningRoundBracket)?;
            let body: Expression = parser.select_with_union()?;
            parser.expect_kind(TokenKind::ClosingRoundBracket)?;
            Ok(cte(name, columns, body))
        });
        if let Ok(node) = named {
            return Ok(node);
        }
        let this: Expression = self.expression()?;
        let name = self
            .alias_name(false)?
            .map_or_else(Identifier::empty, |(name, _)| name);
        let mut node = cte(name, Vec::new(), this);
        node.alias_first = false;
        Ok(node)
    }

    /// `ParserSetQuery(true)`: `name = value, ...` as equalities.
    pub(crate) fn settings_list(&mut self) -> Parsing<Vec<Expression>> {
        self.comma_list(Self::setting_pair)
    }

    pub(crate) fn setting_pair(&mut self) -> Parsing<Expression> {
        let name = self.compound_identifier()?;
        self.expect_kind(TokenKind::Equals)?;
        Ok(binary(
            Expression::Eq,
            column_from(name),
            self.setting_value()?,
        ))
    }

    /// `DEFAULT`, `disk(...)`, `ParserLiteral` or a `{'k': v}` map.
    pub(crate) fn setting_value(&mut self) -> Parsing<Expression> {
        let start: usize = self.offset();
        if self.kw("DEFAULT") {
            self.at += 1;
            self.gap("setting_default", start);
            return Ok(crate::parse::_helpers::tree::nodes::var("DEFAULT"));
        }
        if self.kw("disk") && self.kind_at(1, TokenKind::OpeningRoundBracket) {
            self.at += 1;
            let parts: Vec<Identifier> = vec![Identifier::new("disk")];
            self.at += 1;
            let node: Expression = self.function_layer(parts)?;
            self.gap("setting_disk", start);
            return Ok(node);
        }
        if self.eat(TokenKind::OpeningCurlyBrace) {
            if !self.is(TokenKind::ClosingCurlyBrace) {
                self.comma_list(|parser| {
                    parser.string_literal()?;
                    parser.expect_kind(TokenKind::Colon)?;
                    parser.literal_value().map(|_| ())
                })?;
            }
            self.expect_kind(TokenKind::ClosingCurlyBrace)?;
            self.gap("setting_map", start);
            return Ok(string(""));
        }
        self.literal_value()
    }

    /// `ParserLiteral`: a signed number, a string, `NULL`, `TRUE` or `FALSE`.
    pub(crate) fn literal_value(&mut self) -> Parsing<Expression> {
        let Some(token) = self.peek().cloned() else {
            return Err(self.error());
        };
        match token.kind {
            TokenKind::Number | TokenKind::StringLiteral => self.operand(),
            TokenKind::Minus | TokenKind::Plus if self.kind_at(1, TokenKind::Number) => {
                let negative: bool = token.kind == TokenKind::Minus;
                self.at += 1;
                let digits: String = self.advance()?.value;
                Ok(crate::parse::_helpers::tree::nodes::literal(
                    sqlbabel_syntax::expressions::names::models::Literal::Number(match negative {
                        true => format!("-{digits}"),
                        false => digits,
                    }),
                ))
            }
            TokenKind::BareWord if self.kw_in(0, &["NULL", "TRUE", "FALSE"]) => self.operand(),
            _ => Err(self.error()),
        }
    }

    /// `FORMAT name`: the format a query's output is written in.
    pub(crate) fn format_name(&mut self) -> Parsing<Expression> {
        let token = self.advance()?;
        match token.kind {
            TokenKind::BareWord => Ok(crate::parse::_helpers::tree::nodes::var(&token.value)),
            TokenKind::QuotedIdentifier | TokenKind::StringLiteral => Ok(
                crate::parse::_helpers::tree::nodes::var(&unquote(&token.value)),
            ),
            _ => Err(self.error_at(0)),
        }
    }
}
