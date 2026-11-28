//! Snowflake data metric functions: their definition and their actions in ALTER TABLE and ALTER VIEW.

use crate::parser::models::Parser;
use sqlbabel_syntax::expressions::columns::models::CreateDataMetricFunction;
use sqlbabel_syntax::expressions::columns::models::DataMetricColumn;
use sqlbabel_syntax::expressions::columns::models::DataMetricExpectation;
use sqlbabel_syntax::expressions::columns::models::DataMetricFunctionAction;
use sqlbabel_syntax::expressions::columns::models::DataMetricFunctionClause;
use sqlbabel_syntax::expressions::columns::models::DataMetricFunctionItem;
use sqlbabel_syntax::expressions::columns::models::DataMetricReference;
use sqlbabel_syntax::expressions::columns::models::DataMetricTableArgument;
use sqlbabel_syntax::expressions::tree::models::Expression;
use sqlbabel_syntax::tokens::models::TokenType;
use sqlbabel_syntax::tokens::types::Result;

impl Parser {
    /// `[ SECURE ] DATA METRIC FUNCTION ...` after Snowflake CREATE or DEFINE, or none.
    pub(crate) fn parse_snowflake_create_data_metric_function(
        &mut self,
        verb: &str,
        or_replace: bool,
        or_alter: bool,
    ) -> Result<Option<Expression>> {
        if !self.applies_snowflake_context_rules() {
            return Ok(None);
        }
        let start = self.current;
        let secure = self.match_identifier("SECURE");
        if !self.match_text_seq(&["DATA", "METRIC", "FUNCTION"]) {
            self.current = start;
            return Ok(None);
        }
        let if_not_exists =
            self.match_keywords(&[TokenType::If, TokenType::Not, TokenType::Exists]);
        let name = self.parse_object_name()?;
        self.expect_token(TokenType::LParen)?;
        let mut arguments = vec![self.parse_data_metric_table_argument()?];
        while self.match_token(TokenType::Comma) {
            arguments.push(self.parse_data_metric_table_argument()?);
        }
        self.expect_token(TokenType::RParen)?;
        if !self.match_token(TokenType::Returns) {
            return Err(
                self.parse_error("Expected RETURNS after the data metric function's arguments")
            );
        }
        let return_type = self.parse_data_type()?;
        let nullable = if self.match_keywords(&[TokenType::Not, TokenType::Null]) {
            Some(false)
        } else if self.match_token(TokenType::Null) {
            Some(true)
        } else {
            None
        };
        let language = match self.match_token(TokenType::Language) {
            true => Some(self.parse_simple_name()?),
            false => None,
        };
        let comment = match self.match_token(TokenType::Comment) {
            true => {
                self.expect_token(TokenType::Eq)?;
                Some(self.parse_object_value()?)
            }
            false => None,
        };
        self.expect_token(TokenType::As)?;
        if !self.check(TokenType::String) && !self.check(TokenType::DollarString) {
            return Err(self.parse_error("Expected the data metric function's body as a string"));
        }
        let body = self.parse_primary()?;
        Ok(Some(Expression::CreateDataMetricFunction(Box::new(
            CreateDataMetricFunction {
                verb: verb.to_owned(),
                or_replace,
                or_alter,
                secure,
                if_not_exists,
                name,
                arguments,
                return_type,
                nullable,
                language,
                comment,
                body,
            },
        ))))
    }

    /// `<name> TABLE ( <column> <type>, ... )`.
    fn parse_data_metric_table_argument(&mut self) -> Result<DataMetricTableArgument> {
        let name = self.parse_simple_name()?;
        self.expect_token(TokenType::Table)?;
        self.expect_token(TokenType::LParen)?;
        let mut columns = vec![self.parse_data_metric_column()?];
        while self.match_token(TokenType::Comma) {
            columns.push(self.parse_data_metric_column()?);
        }
        self.expect_token(TokenType::RParen)?;
        Ok(DataMetricTableArgument { name, columns })
    }

    /// `<column> <type>`.
    fn parse_data_metric_column(&mut self) -> Result<DataMetricColumn> {
        let name = self.parse_simple_name()?;
        if self.check(TokenType::String) {
            return Err(self.parse_error("Expected a data type, not a string"));
        }
        let data_type = self.parse_data_type()?;
        Ok(DataMetricColumn { name, data_type })
    }

    /// `{ ADD | DROP | MODIFY } DATA METRIC FUNCTION <item>, ...` in a Snowflake ALTER TABLE or VIEW, or none.
    pub(crate) fn parse_data_metric_function_action(
        &mut self,
    ) -> Result<Option<DataMetricFunctionAction>> {
        if !self.applies_snowflake_context_rules() {
            return Ok(None);
        }
        let kind = if self.check(TokenType::Add) {
            "ADD"
        } else if self.check(TokenType::Drop) {
            "DROP"
        } else if self.check_identifier("MODIFY") {
            "MODIFY"
        } else {
            return Ok(None);
        };
        let start = self.current;
        self.skip();
        if !self.match_text_seq(&["DATA", "METRIC", "FUNCTION"]) {
            self.current = start;
            return Ok(None);
        }
        let mut items = vec![self.parse_data_metric_function_item(kind)?];
        while self.match_token(TokenType::Comma) {
            items.push(self.parse_data_metric_function_item(kind)?);
        }
        Ok(Some(DataMetricFunctionAction {
            kind: kind.to_owned(),
            items,
        }))
    }

    /// `<name> ON ( [ <argument>, ... ] )` with the clauses its action allows.
    fn parse_data_metric_function_item(&mut self, kind: &str) -> Result<DataMetricFunctionItem> {
        let name = self.parse_object_name_ref()?;
        if !self.match_token(TokenType::On) {
            return Err(self.parse_error("Expected ON after a data metric function name"));
        }
        let (arguments, column_omitted, referenced_table) = self.parse_data_metric_arguments()?;
        let mut clauses: Vec<DataMetricFunctionClause> = Vec::new();
        match kind {
            "ADD" => {
                while let Some(clause) = self.parse_data_metric_add_clause()? {
                    clauses.push(clause);
                }
            }
            "MODIFY" => clauses.push(self.parse_data_metric_modify_clause()?),
            _ => {}
        }
        Ok(DataMetricFunctionItem {
            name,
            arguments,
            column_omitted,
            referenced_table,
            clauses,
        })
    }

    /// `( [ <column>, ... ] [ , TABLE ( <name> ( <column>, ... ) ) | , <lambda> ] )`, whose column list may be empty; returns the arguments, whether a leading comma left the column out, and the TABLE argument.
    fn parse_data_metric_arguments(
        &mut self,
    ) -> Result<(Vec<Expression>, bool, Option<DataMetricReference>)> {
        self.expect_token(TokenType::LParen)?;
        let leading_comma = self.match_token(TokenType::Comma);
        let mut arguments: Vec<Expression> = Vec::new();
        let mut reference: Option<DataMetricReference> = None;
        if !self.check(TokenType::RParen) || leading_comma {
            loop {
                if self.check(TokenType::Table) && self.check_next(TokenType::LParen) {
                    self.current += 2;
                    reference = Some(self.parse_data_metric_reference()?);
                    break;
                }
                arguments.push(self.parse_single_function_argument()?);
                if !self.match_token(TokenType::Comma) {
                    break;
                }
                if self.check(TokenType::Comma) {
                    return Err(self.parse_error("Expected a function argument between commas"));
                }
            }
        }
        self.expect_token(TokenType::RParen)?;
        let column = |argument: &Expression| matches!(argument, Expression::Column(_));
        let lambda = |argument: &Expression| matches!(argument, Expression::Lambda(_));
        let valid = match (arguments.split_last(), &reference) {
            (None, _) => true,
            (Some(_), Some(_)) => !leading_comma && arguments.iter().all(column),
            (Some((last, columns)), None) if leading_comma => columns.is_empty() && lambda(last),
            (Some((last, columns)), None) => {
                columns.iter().all(column) && (column(last) || lambda(last))
            }
        };
        if !valid {
            return Err(self.parse_error(
                "A data metric function takes columns, then optionally TABLE ( <name> ( <column>, ... ) ) or a lambda",
            ));
        }
        Ok((arguments, leading_comma, reference))
    }

    /// `<name> ( <column>, ... ) )` after a data metric function's `TABLE (`.
    fn parse_data_metric_reference(&mut self) -> Result<DataMetricReference> {
        let table = self.parse_object_name_ref()?;
        self.expect_token(TokenType::LParen)?;
        let columns = self.parse_identifier_list()?;
        self.expect_token(TokenType::RParen)?;
        self.expect_token(TokenType::RParen)?;
        Ok(DataMetricReference { table, columns })
    }

    /// A clause of ADD DATA METRIC FUNCTION, or none.
    fn parse_data_metric_add_clause(&mut self) -> Result<Option<DataMetricFunctionClause>> {
        if self.check_identifier("SENSITIVITY") || self.check_identifier("ANOMALY_DETECTION") {
            let name = self.advance_text()?.to_ascii_uppercase();
            self.expect_token(TokenType::Eq)?;
            let value = self.parse_primary()?;
            return Ok(Some(DataMetricFunctionClause::Property { name, value }));
        }
        if self.match_identifier("EXPECTATION") {
            return Ok(Some(DataMetricFunctionClause::Expectations {
                action: None,
                expectations: self.parse_data_metric_expectations(true)?,
            }));
        }
        if self.match_text_seq(&["WITHIN", "GROUP"]) {
            let columns = self.parse_wrapped_csv_expressions()?;
            if columns.is_empty()
                || !columns
                    .iter()
                    .all(|column| matches!(column, Expression::Column(_)))
            {
                return Err(self.parse_error("WITHIN GROUP takes columns"));
            }
            let limit = if self.match_text_seq(&["GROUP", "LIMIT"]) {
                if !self.check(TokenType::Number) {
                    return Err(self.parse_error("Expected a row count after GROUP LIMIT"));
                }
                Some(self.parse_primary()?)
            } else {
                None
            };
            return Ok(Some(DataMetricFunctionClause::WithinGroup {
                columns,
                limit,
            }));
        }
        if self.match_text_seq(&["EXECUTE", "AS", "ROLE"]) {
            let role = self.expect_identifier_or_keyword_with_quoted()?;
            self.reject_reserved_name_part(&role)?;
            return Ok(Some(DataMetricFunctionClause::ExecuteAsRole(role)));
        }
        if self.check(TokenType::Filter) {
            let filter = self.parse_data_metric_filter()?;
            if filter == DataMetricFunctionClause::Filter(None) {
                return Err(
                    self.parse_error("ADD DATA METRIC FUNCTION ... FILTER needs a condition")
                );
            }
            return Ok(Some(filter));
        }
        Ok(None)
    }

    /// The one clause of a MODIFY DATA METRIC FUNCTION item.
    fn parse_data_metric_modify_clause(&mut self) -> Result<DataMetricFunctionClause> {
        if self.check_identifier("SUSPEND") || self.check_identifier("RESUME") {
            return Ok(DataMetricFunctionClause::State(
                self.advance_text()?.to_ascii_uppercase(),
            ));
        }
        if self.check(TokenType::Filter) {
            return self.parse_data_metric_filter();
        }
        let (action, with_condition) = if self.match_token(TokenType::Add) {
            ("ADD", true)
        } else if self.match_token(TokenType::Drop) {
            ("DROP", false)
        } else if self.match_identifier("MODIFY") {
            ("MODIFY", true)
        } else {
            return Err(self.parse_error(
                "Expected SUSPEND, RESUME, FILTER or an EXPECTATION change after the arguments",
            ));
        };
        if !self.match_identifier("EXPECTATION") {
            return Err(self.parse_error("Expected EXPECTATION"));
        }
        Ok(DataMetricFunctionClause::Expectations {
            action: Some(action.to_owned()),
            expectations: self.parse_data_metric_expectations(with_condition)?,
        })
    }

    /// `FILTER ( [ <condition> ] )`.
    fn parse_data_metric_filter(&mut self) -> Result<DataMetricFunctionClause> {
        self.skip();
        self.expect_token(TokenType::LParen)?;
        let condition = if self.check(TokenType::RParen) {
            None
        } else {
            Some(self.parse_expression()?)
        };
        self.expect_token(TokenType::RParen)?;
        Ok(DataMetricFunctionClause::Filter(condition))
    }

    /// `<name> ( <condition> ), ...`, or bare names under DROP; a comma before `<name> ON` ends the list.
    fn parse_data_metric_expectations(
        &mut self,
        with_condition: bool,
    ) -> Result<Vec<DataMetricExpectation>> {
        let mut expectations: Vec<DataMetricExpectation> = Vec::new();
        loop {
            let name = self.expect_identifier_or_keyword_with_quoted()?;
            self.reject_reserved_name_part(&name)?;
            let condition = if with_condition {
                self.expect_token(TokenType::LParen)?;
                let condition = self.parse_expression()?;
                self.expect_token(TokenType::RParen)?;
                Some(condition)
            } else {
                None
            };
            expectations.push(DataMetricExpectation { name, condition });
            let next = self
                .tokens
                .get(self.current + 1)
                .map(|token| token.token_type);
            let after = self
                .tokens
                .get(self.current + 2)
                .map(|token| token.token_type);
            let continues = if with_condition {
                after == Some(TokenType::LParen)
            } else {
                !matches!(after, Some(TokenType::On) | Some(TokenType::Dot))
                    && next != Some(TokenType::Semicolon)
            };
            if !(self.check(TokenType::Comma) && continues) {
                return Ok(expectations);
            }
            self.skip();
        }
    }
}
