//! Snowflake's statement-context rules.

use crate::parser::constants::SECOND_PREVIOUS_OFFSET;
use crate::parser::constants::WRITTEN_COMMA;
use crate::parser::models::Parser;
use sqlbabel_syntax::expressions::statements::models::Var;
use sqlbabel_syntax::expressions::tree::models::Expression;
use sqlbabel_syntax::tokens::types::Result;

impl Parser {
    /// Refuses a comma Snowflake's parser refuses in the statement from `start`: one before AS, or one that ends the statement where no list's grammar admits a trailing comma.
    pub(crate) fn refuse_snowflake_stray_commas(&self, start: usize) -> Result<()> {
        use sqlbabel_syntax::tokens::models::TokenType;
        if !self.applies_snowflake_context_rules() || self.current <= start {
            return Ok(());
        }
        let tokens = &self.tokens[start..self.current];
        if tokens.windows(2).any(|pair| {
            pair[0].token_type == TokenType::Comma && pair[1].token_type == TokenType::As
        }) {
            return Err(self.parse_error("Expected an item after the comma, before AS"));
        }
        let last = self.current - 1;
        if self.tokens[last].token_type == TokenType::Comma
            && !self.admitted_trailing_commas.contains(&last)
        {
            return Err(self.parse_error("Expected an item after the comma"));
        }
        Ok(())
    }

    /// `clause`, when its list just ended at a comma.
    pub(crate) fn list_trailing_comma(&self, clause: &str) -> Option<String> {
        (self.previous().token_type == sqlbabel_syntax::tokens::models::TokenType::Comma)
            .then(|| clause.to_string())
    }

    /// Whether Snowflake's statement-context rules apply: in SQLBabel's own faithful modes only.
    pub(crate) fn applies_snowflake_context_rules(&self) -> bool {
        self.config.dialect == Some(sqlbabel_syntax::tokens::models::DialectType::Snowflake)
    }

    /// Refuses a Snowflake lambda whose parenthesized parameters end in a comma, after the `)`.
    pub(crate) fn refuse_snowflake_lambda_trailing_comma(&self) -> Result<()> {
        use sqlbabel_syntax::tokens::models::TokenType;
        let trailing = self.current >= SECOND_PREVIOUS_OFFSET
            && self.previous().token_type == TokenType::RParen
            && self.tokens[self.current - SECOND_PREVIOUS_OFFSET].token_type == TokenType::Comma;
        let arrow = self.check(TokenType::Arrow) || self.check(TokenType::FArrow);
        match self.applies_snowflake_context_rules() && trailing && arrow {
            true => Err(self.parse_error("Expected a lambda parameter after the comma")),
            false => Ok(()),
        }
    }

    /// Matches a comma after the last of `properties`; Snowflake reads one there, so that property keeps it as written.
    pub(crate) fn match_property_comma(
        &mut self,
        properties: &mut [sqlbabel_syntax::expressions::schema_objects::models::ObjectProperty],
    ) -> bool {
        use sqlbabel_syntax::tokens::models::TokenType;
        let comma = self.match_token(TokenType::Comma);
        if let (true, Some(last)) = (comma, properties.last_mut()) {
            last.comma = true;
        }
        comma
    }

    /// Matches an optional comma before a sequence option and returns whether the statement ends; Snowflake refuses a comma with no option before it (`after_option` false) or after it.
    pub(crate) fn match_sequence_option_comma(&mut self, after_option: bool) -> Result<bool> {
        use sqlbabel_syntax::tokens::models::TokenType;
        let comma = self.match_token(TokenType::Comma);
        let end = self.is_at_end() || self.check(TokenType::Semicolon);
        if comma && self.applies_snowflake_context_rules() && !after_option {
            return Err(self.parse_error("Expected a sequence option before the comma"));
        }
        if comma && self.applies_snowflake_context_rules() && end {
            return Err(self.parse_error("Expected a sequence option after the comma"));
        }
        Ok(end)
    }

    /// Refuses a SET target that Snowflake does not read as a variable name: a string, a reserved keyword or punctuation.
    pub(crate) fn reject_snowflake_set_name(&self) -> Result<()> {
        use sqlbabel_syntax::tokens::models::TokenType;
        let refused = self.applies_snowflake_context_rules()
            && !self.check(TokenType::LParen)
            && (self.check(TokenType::String)
                || self.is_snowflake_reserved_keyword()
                || !(self.is_identifier_token() || self.check_keyword()));
        match refused {
            true => Err(self.parse_error("Expected a variable name after SET")),
            false => Ok(()),
        }
    }

    /// Refuses a backtick-quoted identifier, which Snowflake does not tokenize, in its faithful modes.
    pub(crate) fn reject_snowflake_backticks(&mut self) -> Result<()> {
        if !self.applies_snowflake_context_rules() {
            return Ok(());
        }
        let backtick = self.tokens.iter().position(|token| {
            token.token_type == sqlbabel_syntax::tokens::models::TokenType::QuotedIdentifier
                && self.source_text_range(token.span.start, token.span.start + 1)
                    == crate::parser::constants::BACKTICK
        });
        match backtick {
            Some(index) => {
                self.current = index;
                Err(self.parse_error("Snowflake does not quote identifiers with backticks"))
            }
            None => Ok(()),
        }
    }

    /// Refuses UNDROP's IDENTIFIER( ) around a bare word in a top-level statement, leaving scripting blocks alone.
    pub(crate) fn reject_snowflake_undrop_bare_identifier(
        &mut self,
        statement: &Expression,
        start: usize,
    ) -> Result<()> {
        let bare = match statement {
            Expression::Undrop(undrop) => matches!(
                undrop.name.identifier_func.as_deref(),
                Some(Expression::Function(function))
                    if matches!(function.args.as_slice(), [Expression::Identifier(_)])
            ),
            _ => false,
        };
        if !bare || !self.applies_snowflake_context_rules() {
            return Ok(());
        }
        if let Some(open) = (start..self.current).find(|&index| {
            self.tokens[index].token_type == sqlbabel_syntax::tokens::models::TokenType::LParen
        }) {
            self.current = open + 1;
        }
        Err(self.parse_error(
            "UNDROP takes IDENTIFIER( ) with a string, a variable or a system-generated id, not a bare name",
        ))
    }

    /// Refuses TABLE( ) or IDENTIFIER( ) around nothing or a bare name, except a named argument's TABLE(name).
    pub(crate) fn reject_snowflake_name_wrappers(&self, statements: &[Expression]) -> Result<()> {
        use sqlbabel_syntax::traversal::types::ExpressionWalk;
        let named_values: Vec<&Expression> = statements
            .iter()
            .flat_map(|statement| statement.dfs())
            .filter_map(|node| match node {
                Expression::NamedArgument(argument) => Some(&argument.value),
                _ => None,
            })
            .collect();
        let wrapper = |node: &Expression| match node {
            Expression::Function(function)
                if function.name.eq_ignore_ascii_case("TABLE")
                    || function.name.eq_ignore_ascii_case("IDENTIFIER") =>
            {
                match function.args.as_slice() {
                    [] => true,
                    [Expression::Column(_)] => {
                        !(function.name.eq_ignore_ascii_case("TABLE")
                            && named_values.iter().any(|value| std::ptr::eq(*value, node)))
                    }
                    _ => false,
                }
            }
            _ => false,
        };
        match statements
            .iter()
            .find_map(|statement| statement.find(wrapper))
        {
            Some(Expression::Function(function)) => Err(self.parse_error(format!(
                "{} needs a string, a variable or a call",
                function.name.to_ascii_uppercase()
            ))),
            _ => Ok(()),
        }
    }
}

/// A comma Snowflake reads where its list has no item for it, kept as written as its own list element.
pub(crate) fn written_comma() -> Expression {
    Expression::Var(Box::new(Var {
        this: WRITTEN_COMMA.to_string(),
    }))
}
