//! Top-level statement boundaries, including opaque commands.

use crate::parser::models::Parser;
use sqlbabel_syntax::expressions::statements::models::Annotated;
use sqlbabel_syntax::expressions::tree::models::Expression;
use sqlbabel_syntax::guard::main::enforce_ast::enforce_ast;
use sqlbabel_syntax::tokens::models::Span;
use sqlbabel_syntax::tokens::models::TokenType;
use sqlbabel_syntax::tokens::types::Result;
use sqlbabel_syntax::ExpressionWalk;

impl Parser {
    /// Parses every remaining statement, split on semicolons, one `Expression` each.
    pub(crate) fn parse(&mut self) -> Result<Vec<Expression>> {
        self.parse_recording(None)
    }

    pub(crate) fn parse_recording(
        &mut self,
        mut opaque: Option<&mut Vec<Span>>,
    ) -> Result<Vec<Expression>> {
        self.ensure_complexity_guards()?;
        self.reject_snowflake_backticks()?;
        let mut statements: Vec<Expression> = Vec::new();

        while !self.is_at_end() {
            let start = self.current;
            let first = self.parse_statement()?;
            self.reject_snowflake_undrop_bare_identifier(&first, start)?;
            let mut stmt = self.parse_snowflake_flow(first)?;
            stmt = self.spanned(start, stmt);

            if self.check(TokenType::Semicolon) {
                let semi_comments = self.current_leading_comments().to_vec();
                if !semi_comments.is_empty() {
                    stmt = Expression::Annotated(Box::new(Annotated {
                        this: stmt,
                        trailing_comments: semi_comments,
                        type_assertion: None,
                        type_like: None,
                    }));
                }
            }

            if !self.is_at_end() && !self.check(TokenType::Semicolon) {
                return Err(self.parse_error("Invalid expression / Unexpected token"));
            }
            self.refuse_snowflake_stray_commas(start)?;

            if let Some(spans) = &mut opaque {
                if stmt.contains(|node| matches!(node, Expression::Command(_) | Expression::Raw(_)))
                {
                    spans.extend(self.source_range(start).0);
                }
            }
            while self.match_token(TokenType::Semicolon) {}

            statements.push(stmt);
        }

        enforce_ast(&statements, &self.config.complexity_guard)?;
        if self.applies_snowflake_context_rules() {
            self.reject_snowflake_name_wrappers(&statements)?;
        }
        Ok(statements)
    }
}
