//! Parser expressions: `@@` session variables, `@` variables and `:` parameters.

use crate::parser::models::Parser;
use sqlbabel_syntax::expressions::operators::models::Parameter;
use sqlbabel_syntax::expressions::operators::models::ParameterStyle;
use sqlbabel_syntax::expressions::tree::models::Expression;
use sqlbabel_syntax::tokens::models::SourceSpan;
use sqlbabel_syntax::tokens::models::TokenType;
use sqlbabel_syntax::tokens::types::Result;

impl Parser {
    pub(crate) fn parse_primary_session_variable(&mut self) -> Result<Expression> {
        let name = if self.check(TokenType::Identifier) || self.check(TokenType::Var) {
            let mut n = self.advance_text()?;
            if self.match_token(TokenType::Dot)
                && (self.check(TokenType::Identifier)
                    || self.check(TokenType::Var)
                    || self.is_safe_keyword_as_identifier())
            {
                n.push('.');
                n.push_str(&self.advance_text()?);
            }
            n
        } else if self.check_keyword() {
            self.advance_text()?
        } else {
            return Err(self.parse_error("Expected variable name after @@"));
        };
        Ok(Expression::Parameter(Box::new(Parameter {
            name: Some(name),
            index: None,
            style: ParameterStyle::DoubleAt,
            quoted: false,
            string_quoted: false,
            expression: None,
            span: SourceSpan::default(),
            data_type: None,
        })))
    }

    pub(crate) fn parse_primary_at_variable(&mut self) -> Result<Expression> {
        let (name, quoted, string_quoted) =
            if self.check(TokenType::Identifier) || self.check(TokenType::Var) {
                (self.advance_text()?, false, false)
            } else if self.check(TokenType::QuotedIdentifier) {
                let token = self.advance()?;
                (token.text, true, false)
            } else if self.check(TokenType::String) {
                let token = self.advance()?;
                (token.text, false, true)
            } else if self.check(TokenType::Number) || self.peek().token_type.is_keyword() {
                let token = self.advance()?;
                (token.text, false, false)
            } else if self.is_snowflake()
                && (self.check(TokenType::Comma) || self.check(TokenType::RParen))
            {
                return Ok(Expression::column("@"));
            } else {
                return Err(self.parse_error("Expected variable name after @"));
            };
        Ok(Expression::Parameter(Box::new(Parameter {
            name: Some(name),
            index: None,
            style: ParameterStyle::At,
            quoted,
            string_quoted,
            expression: None,
            span: SourceSpan::default(),
            data_type: None,
        })))
    }

    pub(crate) fn parse_primary_colon_parameter(&mut self) -> Result<Expression> {
        if self.check(TokenType::Number) {
            let num_token = self.advance()?;
            if let Ok(index) = num_token.text.parse::<u32>() {
                return Ok(Expression::Parameter(Box::new(Parameter {
                    name: None,
                    index: Some(index),
                    style: ParameterStyle::Colon,
                    quoted: false,
                    string_quoted: false,
                    expression: None,
                    span: SourceSpan::default(),
                    data_type: None,
                })));
            }
            return Err(self.parse_error(format!("Invalid colon parameter: :{}", num_token.text)));
        }
        let snowflake = self.is_snowflake();
        if snowflake && self.check(TokenType::QuotedIdentifier) {
            return Err(self.parse_error("Expected an unquoted bind variable name after :"));
        }
        if self.is_identifier_token()
            || self.is_safe_keyword_as_identifier()
            || (snowflake && self.peek().token_type.is_keyword())
        {
            let name = self.advance_text()?;
            Ok(Expression::Parameter(Box::new(Parameter {
                name: Some(name),
                index: None,
                style: ParameterStyle::Colon,
                quoted: false,
                string_quoted: false,
                expression: None,
                span: SourceSpan::default(),
                data_type: None,
            })))
        } else {
            Err(self.parse_error("Expected parameter name after :"))
        }
    }
}
