//! Cursor operations and SQL Server utility statements.

use sqlbabel_syntax::Expression;
use sqlbabel_syntax::expressions::scripting::models::{
    ScriptingFetch, ScriptingName, ScriptingOpen, ScriptingStatement,
};
use sqlbabel_syntax::expressions::statements::models::{
    Kill, SetItem, SetStatement, UtilityStatement,
};
use sqlbabel_syntax::tokens::models::SourceSpan;

use crate::parse::_helpers::statements::entry::block;
use crate::parse::_helpers::tree::cursor::{Parser, Parsing, identifier, is_name};
use crate::parse::_helpers::tree::nodes::var;
use crate::parse::_helpers::values::primary::variable;
use crate::parse::constants::{DBCC_MAXDOP, MAX_INTEGER_DIGITS, SHUTDOWN_STATEMENT};
use crate::scan::models::{NumberKind, TokenKind};

impl Parser<'_> {
    pub(crate) fn utility_statement(&mut self, word: &str) -> Parsing<Expression> {
        let start = self.offset();
        self.at += 1;
        let mut node = UtilityStatement {
            kind: word.to_owned(),
            operands: Vec::new(),
            options: Vec::new(),
            into: None,
        };
        match word {
            "PRINT" => node.operands.push(self.scalar()?),
            "CHECKPOINT" if self.is(|t| matches!(t.kind, TokenKind::Number(_))) => {
                node.operands.push(self.utility_integer(1)?)
            }
            SHUTDOWN_STATEMENT | "RECONFIGURE" if self.eat_kw("WITH") => {
                let option = if word == SHUTDOWN_STATEMENT {
                    "NOWAIT"
                } else {
                    "OVERRIDE"
                };
                self.expect_kw(option)?;
                node.options.push(var(option));
            }
            "SAVE" => {
                if !self.eat_kw("TRAN") {
                    self.expect_kw("TRANSACTION")?;
                }
                node.kind = "SAVE TRANSACTION".to_owned();
                node.operands
                    .push(*self.transaction_name()?.ok_or_else(|| self.error())?);
            }
            "KILL" => return self.kill(start),
            "SETUSER" => {
                if self.is(|t| t.kind == TokenKind::Variable) {
                    node.operands.push(variable(&self.advance()?));
                } else if self.is(|t| matches!(t.kind, TokenKind::String { .. })) {
                    node.operands.push(self.rowset_string()?);
                }
                if !node.operands.is_empty() && self.eat_kw("WITH") {
                    self.expect_kw("NORESET")?;
                    node.options.push(var("NORESET"));
                }
            }
            "DBCC" => return self.dbcc(node, start),
            "CLOSE" if self.eat_kws(&["MASTER", "KEY"]) => {
                node.kind = "CLOSE MASTER KEY".to_owned()
            }
            "CLOSE" if self.eat_kws(&["ALL", "SYMMETRIC", "KEYS"]) => {
                node.kind = "CLOSE ALL SYMMETRIC KEYS".to_owned()
            }
            "CLOSE" if self.eat_kws(&["SYMMETRIC", "KEY"]) => {
                node.kind = "CLOSE SYMMETRIC KEY".to_owned();
                node.operands.push(Expression::Identifier(self.name()?));
            }
            "OPEN" | "CLOSE" | "FETCH" | "DEALLOCATE"
                if self.kw_in(
                    0,
                    &[
                        "GLOBAL",
                        "MASTER",
                        "SYMMETRIC",
                        "PRIOR",
                        "FIRST",
                        "LAST",
                        "ABSOLUTE",
                        "RELATIVE",
                    ],
                ) || self.is(|t| t.kind == TokenKind::Variable) =>
            {
                return Err(self.gap("statement", start));
            }
            "DEALLOCATE" => node.operands.push(Expression::Identifier(self.name()?)),
            "OPEN" | "CLOSE" | "FETCH" => return self.cursor_action(word, start),
            _ => {}
        }
        Ok(Expression::UtilityStatement(Box::new(node)))
    }

    fn cursor_action(&mut self, word: &str, start: usize) -> Parsing<Expression> {
        let span = SourceSpan(None);
        let action = match word {
            "OPEN" => ScriptingStatement::Open(ScriptingOpen {
                span,
                cursor: self.name()?,
                cursor_qualifier: Vec::new(),
                using: None,
                using_bare: false,
            }),
            "CLOSE" => ScriptingStatement::Close(ScriptingName {
                span,
                name: self.name()?,
                qualifier: Vec::new(),
            }),
            _ => {
                let keyword = if self.eat_kws(&["NEXT", "FROM"]) {
                    Some("NEXT FROM".to_owned())
                } else if self.eat_kw("FROM") {
                    Some("FROM".to_owned())
                } else {
                    None
                };
                if self.kw("GLOBAL") || self.is(|t| t.kind == TokenKind::Variable) {
                    return Err(self.gap("cursor", start));
                }
                let cursor = self.name()?;
                let targets = if self.eat_kw("INTO") {
                    self.comma_list(|parser| {
                        parser
                            .expect_token(|t| t.kind == TokenKind::Variable)
                            .map(|t| identifier(&t))
                    })?
                } else {
                    Vec::new()
                };
                ScriptingStatement::Fetch(ScriptingFetch {
                    span,
                    cursor,
                    cursor_qualifier: Vec::new(),
                    targets,
                    keyword,
                })
            }
        };
        Ok(Expression::ScriptingBlock(Box::new(block(vec![action]))))
    }

    fn kill(&mut self, start: usize) -> Parsing<Expression> {
        let kind = if self.eat_kw("QUERY") {
            self.expect_kws(&["NOTIFICATION", "SUBSCRIPTION"])?;
            Some("QUERY NOTIFICATION SUBSCRIPTION".to_owned())
        } else if self.eat_kw("STATS") {
            self.expect_kw("JOB")?;
            Some("STATS JOB".to_owned())
        } else {
            None
        };
        let this =
            if kind.as_deref() == Some("QUERY NOTIFICATION SUBSCRIPTION") && self.eat_kw("ALL") {
                var("ALL")
            } else if self.is(|t| matches!(t.kind, TokenKind::String { .. })) {
                return Err(self.gap("statement", start));
            } else if kind.as_deref() == Some("QUERY NOTIFICATION SUBSCRIPTION") {
                self.utility_integer(1)?
            } else {
                self.utility_integer(i32::MIN)?
            };
        if self.kw("WITH") {
            return Err(self.gap("statement", start));
        }
        Ok(Expression::Kill(Box::new(Kill { this, kind })))
    }

    fn dbcc(&mut self, mut node: UtilityStatement, start: usize) -> Parsing<Expression> {
        let command = self.word_at(0).ok_or_else(|| self.error())?;
        self.at += 1;
        node.kind = format!("DBCC {command}");
        if self.eat_char('(') && !self.eat_char(')') {
            node.operands = self.comma_list(Self::dbcc_argument)?;
            self.expect_char(')')?;
        }
        if self.eat_kw("WITH") {
            node.options = self.comma_list(|parser| {
                let flag = parser.word_at(0).ok_or_else(|| parser.error())?;
                if !matches!(
                    flag.as_str(),
                    "NO_INFOMSGS"
                        | "TABLOCK"
                        | "ALL_ERRORMSGS"
                        | "PHYSICAL_ONLY"
                        | "ESTIMATEONLY"
                        | "DATA_PURITY"
                        | "EXTENDED_LOGICAL_CHECKS"
                        | "HISTOGRAM"
                        | "STAT_HEADER"
                        | "DENSITY_VECTOR"
                        | "TABLERESULTS"
                        | "FAST"
                        | DBCC_MAXDOP
                ) {
                    return Err(parser.gap("dbcc_option", start));
                }
                parser.at += 1;
                if flag == DBCC_MAXDOP {
                    parser.expect_char('=')?;
                    if parser.is_char('-') {
                        return Err(parser.error());
                    }
                    return Ok(super::results::option(
                        &flag,
                        Some(parser.utility_integer(0)?),
                    ));
                }
                Ok(var(&flag))
            })?;
        }
        Ok(Expression::UtilityStatement(Box::new(node)))
    }

    fn utility_integer(&mut self, minimum: i32) -> Parsing<Expression> {
        let first = self.at;
        let negative = self.eat_char('-');
        let magnitude = self
            .peek()
            .filter(|t| t.value.len() <= MAX_INTEGER_DIGITS)
            .ok_or_else(|| self.error())?
            .value
            .parse::<i64>()
            .map_err(|_| self.error())?;
        let number = if negative { -magnitude } else { magnitude };
        if !(i64::from(minimum)..=i64::from(i32::MAX)).contains(&number) {
            return Err(self.error());
        }
        let value = self.integer()?;
        Ok(if negative {
            self.unary(first, Expression::Neg, value)
        } else {
            value
        })
    }

    pub(crate) fn signed_number(&mut self, decimal_only: bool) -> Parsing<Expression> {
        let first = self.at;
        let negative = self.eat_char('-');
        let value = match self.peek().map(|t| t.kind) {
            Some(TokenKind::Number(NumberKind::Integer | NumberKind::Decimal)) => {
                self.primary_value()?
            }
            Some(TokenKind::Number(NumberKind::Money | NumberKind::Float)) if !decimal_only => {
                self.primary_value()?
            }
            _ => return Err(self.error()),
        };
        Ok(if negative {
            self.unary(first, Expression::Neg, value)
        } else {
            value
        })
    }

    fn dbcc_argument(&mut self) -> Parsing<Expression> {
        if self.is_char('-') {
            return self.signed_number(false);
        }
        if self.is(is_name) && !self.kw("NULL") {
            return Ok(Expression::Identifier(identifier(&self.advance()?)));
        }
        if self.kw("NULL")
            || self.is(|t| {
                matches!(
                    t.kind,
                    TokenKind::Number(_) | TokenKind::String { .. } | TokenKind::Variable
                )
            })
        {
            return self.primary_value();
        }
        Err(self.error())
    }

    pub(crate) fn session_setting(&mut self, start: usize) -> Parsing<Expression> {
        let Some(mut name) = self.word_at(0) else {
            return Err(self.error());
        };
        self.at += 1;
        let value = match name.as_str() {
            "ISOLATION" => return Err(self.error()),
            "TRANSACTION" => {
                self.expect_kws(&["ISOLATION", "LEVEL"])?;
                name = "TRANSACTION ISOLATION LEVEL".to_owned();
                if self.eat_kws(&["READ", "UNCOMMITTED"]) {
                    var("READ UNCOMMITTED")
                } else if self.eat_kws(&["READ", "COMMITTED"]) {
                    var("READ COMMITTED")
                } else if self.eat_kws(&["REPEATABLE", "READ"]) {
                    var("REPEATABLE READ")
                } else if self.eat_kw("SNAPSHOT") {
                    var("SNAPSHOT")
                } else {
                    self.expect_kw("SERIALIZABLE")?;
                    var("SERIALIZABLE")
                }
            }
            "ROWCOUNT" if self.is(|t| t.kind == TokenKind::Variable) => self.primary_value()?,
            "ROWCOUNT" => self.utility_integer(0)?,
            "TEXTSIZE" | "LOCK_TIMEOUT" => self.utility_integer(i32::MIN)?,
            "QUERY_GOVERNOR_COST_LIMIT" => self.signed_number(true)?,
            "FIPS_FLAGGER" if self.eat_kw("OFF") => var("OFF"),
            "FIPS_FLAGGER" => self.rowset_string()?,
            "CONTEXT_INFO" | "DATEFIRST" | "DATEFORMAT" | "DEADLOCK_PRIORITY" | "LANGUAGE" => {
                self.dbcc_argument()?
            }
            _ => return Err(self.gap("set_option", start)),
        };
        Ok(Expression::SetStatement(Box::new(SetStatement {
            items: vec![SetItem {
                name: var(&name),
                value,
                kind: None,
                no_equals: true,
            }],
        })))
    }
}
