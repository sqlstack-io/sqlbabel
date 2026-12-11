//! Parser expressions: CREATE TRIGGER and DROP TRIGGER.

use crate::parser::models::Parser;
use sqlbabel_syntax::expressions::names::models::Identifier;
use sqlbabel_syntax::expressions::schema_objects::models::CreateTrigger;
use sqlbabel_syntax::expressions::schema_objects::models::DropTrigger;
use sqlbabel_syntax::expressions::schema_objects::models::TriggerBody;
use sqlbabel_syntax::expressions::schema_objects::models::TriggerEvent;
use sqlbabel_syntax::expressions::schema_objects::models::TriggerForEach;
use sqlbabel_syntax::expressions::schema_objects::models::TriggerReferencing;
use sqlbabel_syntax::expressions::schema_objects::models::TriggerTiming;
use sqlbabel_syntax::expressions::tree::models::Expression;
use sqlbabel_syntax::tokens::models::TokenType;
use sqlbabel_syntax::tokens::types::Result;

impl Parser {
    /// Parse CREATE TRIGGER statement
    pub(crate) fn parse_create_trigger(
        &mut self,
        or_replace: bool,
        or_alter: bool,
        constraint: bool,
        create_pos: usize,
    ) -> Result<Expression> {
        self.expect_token(TokenType::Trigger)?;

        let name = self.expect_identifier_with_quoted()?;

        if self.check(TokenType::On) && !constraint {
            self.current = create_pos;
            return self.fallback_to_command(create_pos);
        }

        let timing = if self.match_token(TokenType::Before) {
            TriggerTiming::Before
        } else if self.match_token(TokenType::After) {
            TriggerTiming::After
        } else if self.match_token(TokenType::Instead) {
            self.expect_token(TokenType::Of)?;
            TriggerTiming::InsteadOf
        } else {
            self.current = create_pos;
            return self.fallback_to_command(create_pos);
        };

        let events = self.parse_create_trigger_events()?;

        self.expect_token(TokenType::On)?;
        let table = self.parse_table_ref()?;

        let referencing = self.parse_create_trigger_referencing(constraint)?;

        let mut deferrable = None;
        let mut initially_deferred = None;
        if constraint {
            if self.match_identifier("DEFERRABLE") {
                deferrable = Some(true);
            } else if self.match_keywords(&[TokenType::Not, TokenType::Identifier]) {
                deferrable = Some(false);
            }
            if self.match_identifier("INITIALLY") {
                if self.match_identifier("DEFERRED") {
                    initially_deferred = Some(true);
                } else if self.match_identifier("IMMEDIATE") {
                    initially_deferred = Some(false);
                }
            }
        }

        let for_each = if self.match_token(TokenType::For) {
            self.match_token(TokenType::Each);
            if self.match_token(TokenType::Row) {
                Some(TriggerForEach::Row)
            } else if self.match_token(TokenType::Statement) {
                Some(TriggerForEach::Statement)
            } else {
                Some(TriggerForEach::Row)
            }
        } else {
            None
        };

        let (when, when_paren) = if self.match_token(TokenType::When) {
            let has_paren = self.match_token(TokenType::LParen);
            let expr = self.parse_expression()?;
            if has_paren {
                self.expect_token(TokenType::RParen)?;
            }
            (Some(expr), has_paren)
        } else {
            (None, false)
        };

        let body = self.parse_create_trigger_body()?;

        Ok(Expression::CreateTrigger(Box::new(CreateTrigger {
            name,
            table,
            timing,
            events,
            for_each,
            when,
            when_paren,
            body,
            or_replace,
            or_alter,
            constraint,
            deferrable,
            initially_deferred,
            referencing,
            temporary: false,
            temporary_spelling: None,
            if_not_exists: false,
            schema: None,
            timing_omitted: false,
        })))
    }

    fn parse_create_trigger_events(&mut self) -> Result<Vec<TriggerEvent>> {
        let mut events: Vec<TriggerEvent> = Vec::new();
        loop {
            if self.match_token(TokenType::Insert) {
                events.push(TriggerEvent::Insert);
            } else if self.match_token(TokenType::Update) {
                if self.match_token(TokenType::Of) {
                    let mut cols: Vec<Identifier> = Vec::new();
                    loop {
                        cols.push(self.parse_unquoted_identifier(Self::expect_identifier)?);
                        if !self.match_token(TokenType::Comma) {
                            break;
                        }
                    }
                    events.push(TriggerEvent::Update(Some(cols)));
                } else {
                    events.push(TriggerEvent::Update(None));
                }
            } else if self.match_token(TokenType::Delete) {
                events.push(TriggerEvent::Delete);
            } else if self.match_token(TokenType::Truncate) {
                events.push(TriggerEvent::Truncate);
            } else {
                break;
            }

            if !self.match_token(TokenType::Or) {
                break;
            }
        }
        Ok(events)
    }

    fn parse_create_trigger_referencing(
        &mut self,
        constraint: bool,
    ) -> Result<Option<TriggerReferencing>> {
        Ok(if !constraint && self.match_token(TokenType::Referencing) {
            let mut ref_clause = TriggerReferencing {
                old_table: None,
                new_table: None,
                old_row: None,
                new_row: None,
                old_first: false,
            };
            while self.match_token(TokenType::Old) || self.match_token(TokenType::New) {
                let is_old = self.previous().token_type == TokenType::Old;
                let is_table = self.match_token(TokenType::Table);
                let _is_row = !is_table && self.match_token(TokenType::Row);
                self.match_token(TokenType::As);
                let alias = self.parse_unquoted_identifier(Self::expect_identifier)?;

                if is_old {
                    if is_table {
                        ref_clause.old_table = Some(alias);
                    } else {
                        ref_clause.old_row = Some(alias);
                    }
                } else {
                    if is_table {
                        ref_clause.new_table = Some(alias);
                    } else {
                        ref_clause.new_row = Some(alias);
                    }
                }
            }
            Some(ref_clause)
        } else {
            None
        })
    }

    fn parse_create_trigger_body(&mut self) -> Result<TriggerBody> {
        Ok(if self.match_token(TokenType::Execute) {
            self.match_token(TokenType::Function);
            self.match_token(TokenType::Procedure);
            let func_name = self.parse_table_ref()?;
            self.expect_token(TokenType::LParen)?;
            let mut args: Vec<Expression> = Vec::new();
            if !self.check(TokenType::RParen) {
                loop {
                    args.push(self.parse_expression()?);
                    if !self.match_token(TokenType::Comma) {
                        break;
                    }
                }
            }
            self.expect_token(TokenType::RParen)?;
            TriggerBody::Execute {
                function: Box::new(func_name),
                args,
            }
        } else if self.match_token(TokenType::Begin) {
            if let Some(statements) = self.sqlite_trigger_program()? {
                return Ok(TriggerBody::Statements(statements));
            }
            let body_start = if !self.is_at_end() {
                self.tokens[self.current].span.start
            } else {
                0
            };
            let mut depth = 1;
            while depth > 0 && !self.is_at_end() {
                let tok = self.advance()?;
                if tok.token_type == TokenType::Begin {
                    depth += 1;
                } else if tok.token_type == TokenType::End {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
            }
            let block_content = if self.source.is_some() {
                let body_end = if self.current > 0 {
                    self.tokens[self.current - 1].span.start
                } else {
                    body_start
                };
                self.source_text_range(body_start, body_end)
                    .trim()
                    .to_string()
            } else {
                String::new()
            };
            TriggerBody::Block(block_content)
        } else {
            return Err(self.parse_error("Expected EXECUTE or BEGIN in trigger body"));
        })
    }

    /// SQLite: a trigger program after BEGIN, each statement through its semicolon, and END; none on another dialect or where a statement does not parse, which leaves the program as text.
    fn sqlite_trigger_program(&mut self) -> Result<Option<Vec<Expression>>> {
        if !matches!(
            self.config.dialect,
            Some(sqlbabel_syntax::tokens::models::DialectType::SQLite)
        ) {
            return Ok(None);
        }
        let start = self.current;
        let mut statements: Vec<Expression> = Vec::new();
        while !self.check(TokenType::End) && !self.is_at_end() {
            let Ok(statement) = self.parse_statement() else {
                self.current = start;
                return Ok(None);
            };
            statements.push(statement);
            if !self.match_token(TokenType::Semicolon) {
                self.current = start;
                return Ok(None);
            }
        }
        if statements.is_empty() || !self.match_token(TokenType::End) {
            self.current = start;
            return Ok(None);
        }
        Ok(Some(statements))
    }

    /// Parse DROP TRIGGER statement
    pub(crate) fn parse_drop_trigger(&mut self) -> Result<Expression> {
        self.expect_token(TokenType::Trigger)?;

        let if_exists = self.match_keywords(&[TokenType::If, TokenType::Exists]);
        let name = self.parse_unquoted_identifier(Self::expect_identifier)?;

        let table = if self.match_token(TokenType::On) {
            Some(self.parse_table_ref()?)
        } else {
            None
        };

        let cascade = self.match_token(TokenType::Cascade);
        if !cascade {
            self.match_token(TokenType::Restrict);
        }

        Ok(Expression::DropTrigger(Box::new(DropTrigger {
            name,
            table,
            if_exists,
            cascade,
            schema: None,
        })))
    }
}
