//! Snowflake anonymous procedures, `WITH <name> AS PROCEDURE ... CALL <name>(...)`, as documented.

use crate::parser::_helpers::ddl::snowflake_routines::{nullability_property, routine_property};
use crate::parser::models::Dialect;
use crate::parser::models::Parser;
use sqlbabel_syntax::expressions::names::models::Identifier;
use sqlbabel_syntax::expressions::names::models::TableRef;
use sqlbabel_syntax::expressions::operators::models::Call;
use sqlbabel_syntax::expressions::queries::models::With;
use sqlbabel_syntax::expressions::schema_objects::models::CreateProcedure;
use sqlbabel_syntax::expressions::schema_objects::models::FunctionBody;
use sqlbabel_syntax::expressions::schema_objects::models::FunctionParameter;
use sqlbabel_syntax::expressions::tree::models::Expression;
use sqlbabel_syntax::expressions::types::models::DataType;
use sqlbabel_syntax::expressions::types::models::StructField;
use sqlbabel_syntax::tokens::models::CallMode;
use sqlbabel_syntax::tokens::models::DialectType;
use sqlbabel_syntax::tokens::models::SourceSpan;
use sqlbabel_syntax::tokens::models::TokenType;
use sqlbabel_syntax::tokens::types::Result;

/// Handler languages Snowflake accepts for an anonymous procedure.
const LANGUAGES: [&str; 5] = ["SQL", "JAVASCRIPT", "PYTHON", "JAVA", "SCALA"];

/// Languages whose anonymous procedure takes a null-input clause; Snowflake refuses it for a handler language.
const NULL_INPUT_LANGUAGES: [&str; 2] = ["SQL", "JAVASCRIPT"];

impl Parser {
    /// Whether the CTE body after `AS` is a Snowflake anonymous procedure.
    pub(crate) fn at_anonymous_procedure(&self) -> bool {
        matches!(self.config.dialect, Some(DialectType::Snowflake))
            && self.check(TokenType::Procedure)
    }

    /// The procedure after `<name> AS`: parameters, RETURNS, LANGUAGE, handler options and body.
    pub(crate) fn parse_anonymous_procedure(&mut self, name: &Identifier) -> Result<Expression> {
        self.expect_token(TokenType::Procedure)?;
        let parameters = self.parse_anonymous_procedure_parameters()?;
        let (return_type, returns_table) = self.parse_procedure_returns()?;
        let return_nullability = self.match_snowflake_return_nullability();
        if !self.match_token(TokenType::Language) {
            return Err(self.parse_error("Expected LANGUAGE after the procedure return type"));
        }
        let language = self.expect_identifier_or_keyword()?.to_ascii_uppercase();
        if !LANGUAGES.contains(&language.as_str()) {
            return Err(self.parse_error(format!("Unknown procedure language {language}")));
        }
        let mut procedure = CreateProcedure::new("");
        procedure.name = TableRef::new("");
        procedure.name.name = name.clone();
        procedure.parameters = parameters;
        procedure.return_type = return_type;
        procedure.returns_table = returns_table;
        procedure.language = Some(language);
        procedure
            .snowflake_properties
            .extend(return_nullability.map(nullability_property));
        let procedure = self.parse_anonymous_procedure_options(procedure)?;
        Ok(Expression::CreateProcedure(Box::new(procedure)))
    }

    /// A CTE body: a statement, or after an anonymous procedure also an expression, as `v1 AS ( 1 )`.
    pub(crate) fn parse_cte_body(&mut self, after_procedure: bool) -> Result<Expression> {
        if after_procedure
            && !self.check(TokenType::Select)
            && !self.check(TokenType::With)
            && !self.check(TokenType::LParen)
        {
            return self.parse_expression();
        }
        self.parse_statement()
    }

    /// `RETURNS { <type> | TABLE ( ... ) }` after the parameters; the caller reads a `[ NOT ] NULL` after the type.
    pub(crate) fn parse_procedure_returns(
        &mut self,
    ) -> Result<(Option<DataType>, Option<Vec<StructField>>)> {
        if !self.match_token(TokenType::Returns) {
            return Err(self.parse_error("Expected RETURNS after the procedure parameters"));
        }
        if self.match_token(TokenType::Table) {
            return Ok((None, Some(self.parse_procedure_table_columns()?)));
        }
        Ok((Some(self.parse_data_type()?), None))
    }

    /// `( [<name> [<type> [DEFAULT <expr>]]] [, ...] )` with no empty or trailing entries.
    pub(crate) fn parse_anonymous_procedure_parameters(
        &mut self,
    ) -> Result<Vec<FunctionParameter>> {
        self.expect_token(TokenType::LParen)?;
        let mut parameters: Vec<FunctionParameter> = Vec::new();
        while !self.check(TokenType::RParen) {
            if !parameters.is_empty() {
                self.expect_token(TokenType::Comma)?;
            }
            let name = self.expect_procedure_part_name()?;
            let data_type = self.parse_procedure_part_type()?;
            let default = if self.match_token(TokenType::Default) {
                Some(self.parse_expression()?)
            } else {
                None
            };
            parameters.push(FunctionParameter {
                not_null: false,
                not_written_as: None,
                comment: None,
                comment_written: None,
                name: Some(name),
                data_type,
                mode: None,
                default,
                mode_text: None,
                span: SourceSpan::default(),
            });
        }
        self.expect_token(TokenType::RParen)?;
        Ok(parameters)
    }

    /// `( [<column> [<type>]] [, ...] )` after `RETURNS TABLE`; a quoted column name is marked quoted.
    pub(crate) fn parse_procedure_table_columns(&mut self) -> Result<Vec<StructField>> {
        self.expect_token(TokenType::LParen)?;
        let mut columns: Vec<StructField> = Vec::new();
        while !self.check(TokenType::RParen) {
            if !columns.is_empty() {
                self.expect_token(TokenType::Comma)?;
            }
            let name = self.expect_procedure_part_name()?;
            columns.push(StructField {
                quoted: name.quoted,
                ..StructField::new(name.name, self.parse_procedure_part_type()?)
            });
        }
        self.expect_token(TokenType::RParen)?;
        Ok(columns)
    }

    /// A parameter or column type, unknown when the name stands alone, as Snowflake parses `( v1 )`.
    fn parse_procedure_part_type(&mut self) -> Result<DataType> {
        if self.check(TokenType::Comma) || self.check(TokenType::RParen) {
            return Ok(DataType::Unknown);
        }
        self.parse_data_type()
    }

    /// A handler option value: a string, or a name that is quoted or not a reserved word.
    fn parse_procedure_option_value(&mut self) -> Result<String> {
        if self.check(TokenType::String) {
            return Ok(format!("'{}'", self.expect_string()?));
        }
        let name = self.expect_procedure_part_name()?;
        Ok(match name.quoted {
            true => format!("\"{}\"", name.name),
            false => name.name,
        })
    }

    /// A parameter or column name: an identifier, quoted or not a reserved word.
    fn expect_procedure_part_name(&mut self) -> Result<Identifier> {
        if !(self.check(TokenType::Identifier)
            || self.check(TokenType::QuotedIdentifier)
            || self.check(TokenType::Var)
            || self.check_keyword())
        {
            return Err(self.parse_error("Expected a parameter or column name"));
        }
        let name = self.expect_identifier_or_keyword_with_quoted()?;
        self.reject_reserved_name_part(&name)?;
        Ok(name)
    }

    /// Handler options and the `AS` body, in any order, each at most once; a null-input clause only for SQL and JavaScript.
    fn parse_anonymous_procedure_options(
        &mut self,
        mut procedure: CreateProcedure,
    ) -> Result<CreateProcedure> {
        let null_input = procedure
            .language
            .as_deref()
            .is_some_and(|language| NULL_INPUT_LANGUAGES.contains(&language));
        loop {
            let property = if self.match_identifier("RUNTIME_VERSION")
                || self.match_identifier("HANDLER")
            {
                let key = self.previous_text().to_ascii_uppercase();
                self.expect_token(TokenType::Eq)?;
                let start = self.current;
                self.parse_procedure_option_value()?;
                let end = self.current;
                self.checked_routine_property(&key, start, end)?
            } else if self.match_identifier("PACKAGES") || self.match_identifier("IMPORTS") {
                let key = self.previous_text().to_ascii_uppercase();
                self.expect_token(TokenType::Eq)?;
                let start = self.current;
                self.parse_procedure_string_list()?;
                let end = self.current;
                self.checked_routine_property(&key, start, end)?
            } else if null_input && self.match_text_seq(&["CALLED", "ON", "NULL", "INPUT"]) {
                routine_property("CALLED ON NULL INPUT", None)
            } else if null_input && self.match_text_seq(&["RETURNS", "NULL", "ON", "NULL", "INPUT"])
            {
                routine_property("RETURNS NULL ON NULL INPUT", None)
            } else if null_input && self.match_identifier("STRICT") {
                routine_property("STRICT", None)
            } else if procedure.body.is_none() && self.match_token(TokenType::As) {
                let body = self.parse_anonymous_procedure_body(procedure.language.as_deref())?;
                procedure.body = Some(body);
                continue;
            } else {
                return Ok(procedure);
            };
            let key = property
                .kind
                .split(' ')
                .next()
                .unwrap_or_default()
                .to_string();
            if procedure
                .snowflake_properties
                .iter()
                .any(|seen| seen.kind.starts_with(&key))
            {
                return Err(self.parse_error(format!("{key} is given more than once")));
            }
            procedure.snowflake_properties.push(property);
        }
    }

    /// `( <value> [, ...] )`, possibly empty, where each value is a string or a name.
    fn parse_procedure_string_list(&mut self) -> Result<Vec<String>> {
        self.expect_token(TokenType::LParen)?;
        let mut values: Vec<String> = Vec::new();
        while !self.check(TokenType::RParen) {
            if !values.is_empty() {
                self.expect_token(TokenType::Comma)?;
            }
            values.push(self.parse_procedure_option_value()?);
        }
        self.expect_token(TokenType::RParen)?;
        Ok(values)
    }

    /// The body string; a LANGUAGE SQL body must parse as Snowflake Scripting.
    fn parse_anonymous_procedure_body(&mut self, language: Option<&str>) -> Result<FunctionBody> {
        if !(self.check(TokenType::String) || self.check(TokenType::DollarString)) {
            return Err(self.parse_error("Expected the procedure body as a string after AS"));
        }
        let body = self.advance_text()?;
        if language != Some("SQL") {
            return Ok(FunctionBody::StringLiteral(body));
        }
        let statements = Dialect::get(DialectType::Snowflake)
            .parse_with_config(
                &body,
                self.config.complexity_guard,
                CallMode::Faithful,
                None,
            )
            .map_err(|error| self.parse_error(format!("In the procedure body: {error}")))?;
        if statements.is_empty() {
            return Err(self.parse_error("Expected a procedure body"));
        }
        Ok(FunctionBody::Statements(statements))
    }

    /// `CALL <name> ( ... ) [INTO :<variable>]` after a WITH clause.
    pub(crate) fn parse_call_with(&mut self, with: With) -> Result<Expression> {
        if !self.check_identifier("CALL") {
            return Err(self.parse_error("Expected CALL after an anonymous procedure"));
        }
        self.skip();
        self.parse_call_target(Some(with))
    }

    /// `<name> ( [[<arg> =>] <value>, ...] ) [INTO :<variable>]` after CALL.
    pub(crate) fn parse_call_target(&mut self, with: Option<With>) -> Result<Expression> {
        let name = self.parse_call_name()?;
        self.expect_token(TokenType::LParen)?;
        let arguments = if self.check(TokenType::RParen) {
            Vec::new()
        } else {
            self.parse_function_arguments()?
        };
        self.expect_token(TokenType::RParen)?;
        let into = if self.match_token(TokenType::Into) {
            self.expect_token(TokenType::Colon)?;
            let variable = self.expect_identifier_or_keyword_with_quoted()?;
            self.reject_reserved_name_part(&variable)?;
            Some(variable)
        } else {
            None
        };
        Ok(Expression::Call(Box::new(Call {
            source_dialect: None,
            name,
            member: None,
            arguments,
            asynchronous: false,
            hints: Vec::new(),
            with,
            into,
        })))
    }
}
