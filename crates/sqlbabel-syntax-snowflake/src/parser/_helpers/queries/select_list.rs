//! SELECT list expressions and aliases.

use crate::parser::models::Parser;
use sqlbabel_syntax::expressions::names::models::Identifier;
use sqlbabel_syntax::expressions::operators::models::{Alias, ClassMethodCall};
use sqlbabel_syntax::expressions::statements::models::Annotated;
use sqlbabel_syntax::expressions::tree::models::Expression;
use sqlbabel_syntax::tokens::models::SourceSpan;
use sqlbabel_syntax::tokens::models::TokenType;
use sqlbabel_syntax::tokens::types::Result;

impl Parser {
    /// Parse SELECT expressions
    pub(crate) fn parse_select_expressions(&mut self) -> Result<Vec<Expression>> {
        let capacity_hint = self.estimate_select_expression_capacity();
        let mut expressions = Vec::with_capacity(capacity_hint);

        let mut item_spans = sqlbabel_syntax::tokens::models::ItemSpans::default();
        loop {
            if self.is_at_end()
                || self.check(TokenType::From)
                || self.check(TokenType::Where)
                || self.check(TokenType::Into)
                || self.check(TokenType::Union)
                || self.check(TokenType::Intersect)
                || self.check(TokenType::Except)
                || self.check(TokenType::Order)
                || self.check(TokenType::Limit)
                || self.check(TokenType::Qualify)
                || self.check(TokenType::Semicolon)
                || self.check_text_seq(&["BULK", "COLLECT", "INTO"])
            {
                break;
            }

            let item_start = self.current;
            if self.check(TokenType::Star) {
                let star_expr = if let Some(star_like) = self.parse_clickhouse_bare_star_like()? {
                    star_like
                } else {
                    self.skip();
                    let star_trailing_comments = self.previous_trailing_comments().to_vec();
                    let star =
                        self.parse_star_modifiers_with_comments(None, star_trailing_comments)?;
                    Expression::Star(Box::new(star))
                };

                expressions.push(self.item_spanned(item_start, star_expr));
                item_spans.0.extend(self.item_range(item_start));
            } else {
                let leading_comments = self.current_leading_comments().to_vec();
                let expr = match self.parse_snowflake_class_method_call()? {
                    Some(call) => call,
                    None => self.parse_expression()?,
                };

                let expr = { expr };

                let pre_alias_comments = self.previous_trailing_comments().to_vec();

                let expr = if self.check(TokenType::Colon) && !self.check_next(TokenType::Colon) {
                    self.parse_select_item_colon_alias(expr, pre_alias_comments)?
                } else if self.match_token(TokenType::As) {
                    self.parse_select_item_as_alias(expr, leading_comments, pre_alias_comments)?
                } else if ((self.check(TokenType::Var) && !self.check_keyword()
                    || self.check(TokenType::QuotedIdentifier)
                    || self.check(TokenType::String) && self.supports_string_aliases(false)
                    || self.can_be_alias_keyword()
                    || self.is_command_keyword_as_alias()
                    || self.check(TokenType::Overlaps))
                    && !self.check_text_seq(&["BULK", "COLLECT", "INTO"]))
                    && !(self.check(TokenType::Fetch)
                        || self.check(TokenType::Limit)
                        || self.check(TokenType::Offset))
                    && !self.check_text_seq(&["GROUP", "BY"])
                    && !self.check_text_seq(&["ORDER", "BY"])
                    && !self.check(TokenType::Qualify)
                    && !(self.is_snowflake_reserved_keyword() && !self.check(TokenType::Window))
                    && !(self.check(TokenType::Window)
                        && self.peek_nth(1).is_some_and(|token| {
                            matches!(
                                token.token_type,
                                TokenType::Var
                                    | TokenType::Identifier
                                    | TokenType::QuotedIdentifier
                            )
                        }))
                {
                    let alias = self.parse_projection_alias_identifier(false)?;
                    let trailing_comments = self.previous_trailing_comments().to_vec();
                    Expression::Alias(Box::new(Alias {
                        this: expr,
                        alias,
                        column_aliases: Vec::new(),
                        alias_explicit_as: false,
                        alias_keyword: None,
                        pre_alias_comments,
                        trailing_comments,
                        inferred_type: None,
                        span: SourceSpan::default(),
                    }))
                } else if !pre_alias_comments.is_empty() {
                    self.parse_select_item_comment_alias(expr, pre_alias_comments)
                } else if !leading_comments.is_empty() {
                    Expression::Annotated(Box::new(Annotated {
                        this: expr,
                        trailing_comments: leading_comments,
                        type_assertion: None,
                        type_like: None,
                    }))
                } else {
                    expr
                };

                expressions.push(self.item_spanned(item_start, expr));
                item_spans.0.extend(self.item_range(item_start));
            }

            if !self.match_token(TokenType::Comma) {
                break;
            }

            if (self.config.allow_trailing_commas
                || matches!(
                    self.config.dialect,
                    Some(sqlbabel_syntax::tokens::models::DialectType::Snowflake)
                ))
                && (self.check_from_keyword()
                    || self.check(TokenType::Where)
                    || self.check(TokenType::GroupBy)
                    || self.check(TokenType::Having)
                    || self.check(TokenType::Order)
                    || self.check(TokenType::Limit)
                    || self.check(TokenType::Union)
                    || self.check(TokenType::Intersect)
                    || self.check(TokenType::Except)
                        && !self.check_next(TokenType::LParen)
                        && !self.check_next(TokenType::Comma)
                    || self.check(TokenType::Semicolon)
                    || self.check(TokenType::RParen)
                    || self.check(TokenType::Settings)
                        && !self.check_next(TokenType::LParen)
                        && !self.check_next(TokenType::LBracket)
                    || self.check(TokenType::Format) && !self.check_next(TokenType::LParen)
                    || self.is_at_end())
            {
                self.admitted_trailing_commas.insert(self.current - 1);
                break;
            }
        }

        self.select_items = item_spans;
        Ok(expressions)
    }

    /// A Snowflake class method called without an instance as a projection item, `!<method>( <args> )`.
    fn parse_snowflake_class_method_call(&mut self) -> Result<Option<Expression>> {
        let method_start = self.is_snowflake()
            && self.check(TokenType::Exclamation)
            && self.peek_nth(1).is_some_and(|token| {
                matches!(
                    token.token_type,
                    TokenType::Var | TokenType::Identifier | TokenType::QuotedIdentifier
                ) || token.token_type.is_keyword()
            })
            && self
                .peek_nth(2)
                .is_some_and(|token| token.token_type == TokenType::LParen);
        if !method_start {
            return Ok(None);
        }
        self.skip();
        let call = self.parse_primary()?;
        if !matches!(call, Expression::Function(_)) {
            return Err(self.parse_error("Expected a method call after !"));
        }
        let call = Expression::ClassMethodCall(Box::new(ClassMethodCall {
            expression: Box::new(call),
        }));
        self.parse_postfix_operators(call).map(Some)
    }

    fn parse_select_item_colon_alias(
        &mut self,
        expr: Expression,
        pre_alias_comments: Vec<String>,
    ) -> Result<Expression> {
        Ok({
            let alias_ident = match &expr {
                Expression::Identifier(id) => Some(id.clone()),
                Expression::Column(col) if col.table.is_none() => Some(col.name.clone()),
                _ => None,
            };
            if let Some(alias) = alias_ident {
                self.skip();
                let colon_comments = self.previous_trailing_comments().to_vec();
                let value = self.parse_expression()?;
                let value_trailing = self.previous_trailing_comments().to_vec();
                let mut all_trailing = pre_alias_comments.clone();
                all_trailing.extend(colon_comments);
                all_trailing.extend(value_trailing);
                Expression::Alias(Box::new(Alias {
                    this: value,
                    alias,
                    column_aliases: Vec::new(),
                    alias_explicit_as: false,
                    alias_keyword: None,
                    pre_alias_comments: Vec::new(),
                    trailing_comments: all_trailing,
                    inferred_type: None,
                    span: SourceSpan::default(),
                }))
            } else {
                expr
            }
        })
    }

    fn parse_select_item_as_alias(
        &mut self,
        expr: Expression,
        leading_comments: Vec<String>,
        pre_alias_comments: Vec<String>,
    ) -> Result<Expression> {
        Ok({
            let as_token = self.previous();
            let alias_keyword = if self.source.is_some() {
                self.source_text_range(as_token.span.start, as_token.span.end)
            } else {
                as_token.text.to_string()
            };
            let alias_keyword = false.then_some(alias_keyword);
            let as_comments = self.previous_trailing_comments().to_vec();
            if self.match_token(TokenType::LParen) {
                let mut column_aliases: Vec<Identifier> = Vec::new();
                loop {
                    if let Some(col_expr) = self.parse_id_var()? {
                        if let Expression::Identifier(id) = col_expr {
                            column_aliases.push(id);
                        }
                    } else {
                        break;
                    }
                    if !self.match_token(TokenType::Comma) {
                        break;
                    }
                }
                self.match_token(TokenType::RParen);
                let mut trailing_comments = as_comments;
                trailing_comments.extend_from_slice(self.previous_trailing_comments());
                Expression::Alias(Box::new(Alias {
                    this: expr,
                    alias: Identifier::new(String::new()),
                    column_aliases,
                    alias_explicit_as: true,
                    alias_keyword: alias_keyword.clone(),
                    pre_alias_comments,
                    trailing_comments,
                    inferred_type: None,
                    span: SourceSpan::default(),
                }))
            } else {
                let duckdb_string_alias = self.config.dialect
                    == Some(sqlbabel_syntax::tokens::models::DialectType::DuckDB)
                    && self.check(TokenType::String);
                let alias = self.parse_projection_alias_identifier(true)?;
                let mut trailing_comments = if duckdb_string_alias {
                    as_comments
                } else {
                    Vec::new()
                };
                trailing_comments.extend_from_slice(self.previous_trailing_comments());
                if !self.pending_leading_comments.is_empty() {
                    trailing_comments.append(&mut self.pending_leading_comments);
                } else {
                    trailing_comments.extend(leading_comments.iter().cloned());
                }
                if duckdb_string_alias && alias.name.is_empty() {
                    let attached_comments = expr.comments();
                    let mut comments: Vec<_> = pre_alias_comments
                        .into_iter()
                        .filter(|comment| !attached_comments.contains(&comment.as_str()))
                        .collect();
                    comments.extend(trailing_comments);
                    if comments.is_empty() {
                        expr
                    } else {
                        Expression::Annotated(Box::new(Annotated {
                            this: expr,
                            trailing_comments: comments,
                            type_assertion: None,
                            type_like: None,
                        }))
                    }
                } else {
                    let column_aliases = { Vec::new() };
                    Expression::Alias(Box::new(Alias {
                        this: expr,
                        alias,
                        column_aliases,
                        alias_explicit_as: true,
                        alias_keyword,
                        pre_alias_comments,
                        trailing_comments,
                        inferred_type: None,
                        span: SourceSpan::default(),
                    }))
                }
            }
        })
    }

    fn parse_select_item_comment_alias(
        &mut self,
        expr: Expression,
        pre_alias_comments: Vec<String>,
    ) -> Expression {
        let already_has_trailing = matches!(
            &expr,
            Expression::Add(_)
                | Expression::Sub(_)
                | Expression::Mul(_)
                | Expression::Div(_)
                | Expression::Mod(_)
                | Expression::Concat(_)
                | Expression::BitwiseAnd(_)
                | Expression::BitwiseOr(_)
                | Expression::BitwiseXor(_)
                | Expression::Column(_)
                | Expression::Paren(_)
                | Expression::Annotated(_)
                | Expression::Cast(_)
                | Expression::Function(_)
                | Expression::Subquery(_)
        );
        if already_has_trailing {
            expr
        } else {
            Expression::Annotated(Box::new(Annotated {
                this: expr,
                trailing_comments: pre_alias_comments,
                type_assertion: None,
                type_like: None,
            }))
        }
    }
}
