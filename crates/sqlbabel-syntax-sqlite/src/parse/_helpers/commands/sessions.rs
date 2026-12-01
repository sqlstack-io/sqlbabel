//! Transactions, savepoints and `PRAGMA` (parse.y's `BEGIN`, `COMMIT`, `ROLLBACK`, `SAVEPOINT`, `RELEASE` and `PRAGMA` commands).

use sqlbabel_syntax::Expression;
use sqlbabel_syntax::expressions::names::models::{Identifier, Literal};
use sqlbabel_syntax::expressions::operators::models::UnaryOp;
use sqlbabel_syntax::expressions::statements::models::{Commit, Pragma, Rollback, Transaction};

use crate::parse::_helpers::commands::utility::utility;
use crate::parse::_helpers::tree::cursor::{Parser, Parsing, identifier, is_nm};
use crate::parse::_helpers::tree::nodes::{column_from, literal, var};
use crate::parse::constants::TRANSACTION_KINDS;
use crate::scan::models::{NumberKind, Token, TokenKind};

/// Whether `token` is `number`: an `INTEGER` or a `FLOAT`.
fn is_number(token: &Token) -> bool {
    matches!(
        token.kind,
        TokenKind::Number(NumberKind::Integer | NumberKind::Float)
    )
}

impl Parser<'_> {
    /// `trans_opt`: whether `TRANSACTION` is written; a transaction name, which no node holds, is a gap.
    fn transaction_option(&mut self, start: usize) -> bool {
        if !self.eat_kw("TRANSACTION") {
            return false;
        }
        if self.is(is_nm) {
            self.at += 1;
            self.gap("transaction_name", start);
        }
        true
    }

    /// `BEGIN transtype trans_opt`.
    pub(crate) fn begin_statement(&mut self) -> Parsing<Expression> {
        let start: usize = self.offset();
        self.expect_kw("BEGIN")?;
        let behavior: Option<String> = match self.kind_at(0) {
            Some(TokenKind::Keyword(word)) if TRANSACTION_KINDS.contains(&word) => {
                self.at += 1;
                Some(word.to_owned())
            }
            _ => None,
        };
        Ok(Expression::Transaction(Box::new(Transaction {
            behavior,
            transaction_keyword: self.transaction_option(start),
            this: None,
            modes: None,
            mark: None,
        })))
    }

    /// `COMMIT|END trans_opt`; `END` is the same statement, and no node keeps which was written.
    pub(crate) fn commit_statement(&mut self) -> Parsing<Expression> {
        let start: usize = self.offset();
        self.at += 1;
        Ok(Expression::Commit(Box::new(Commit {
            transaction_keyword: self.transaction_option(start),
            chain: None,
            this: None,
            durability: None,
        })))
    }

    /// `ROLLBACK trans_opt [TO savepoint_opt nm]`.
    pub(crate) fn rollback_statement(&mut self) -> Parsing<Expression> {
        let start: usize = self.offset();
        self.expect_kw("ROLLBACK")?;
        let transaction_keyword: bool = self.transaction_option(start);
        let mut savepoint_keyword: bool = false;
        let savepoint: Option<Box<Expression>> = match self.eat_kw("TO") {
            true => {
                savepoint_keyword = self.eat_kw("SAVEPOINT");
                Some(Box::new(Expression::Identifier(self.name(is_nm)?)))
            }
            false => None,
        };
        Ok(Expression::Rollback(Box::new(Rollback {
            savepoint_keyword,
            transaction_keyword,
            savepoint,
            this: None,
        })))
    }

    /// `SAVEPOINT nm` or `RELEASE [SAVEPOINT] nm`, its kind the keywords as written.
    pub(crate) fn savepoint_statement(&mut self) -> Parsing<Expression> {
        let kind: &str = match self.eat_kw("RELEASE") {
            true if self.eat_kw("SAVEPOINT") => "RELEASE SAVEPOINT",
            true => "RELEASE",
            false => {
                self.expect_kw("SAVEPOINT")?;
                "SAVEPOINT"
            }
        };
        let name: Identifier = self.name(is_nm)?;
        Ok(utility(
            kind,
            Vec::new(),
            vec![Expression::Identifier(name)],
        ))
    }

    /// `PRAGMA nm dbnm [EQ nmnum | LP nmnum RP | EQ minus_num | LP minus_num RP]`.
    pub(crate) fn pragma_statement(&mut self) -> Parsing<Expression> {
        self.expect_kw("PRAGMA")?;
        let mut name: Vec<Identifier> = self.full_name()?;
        let pragma: Identifier = name.pop().unwrap_or_else(Identifier::empty);
        let mut node: Pragma = Pragma {
            schema: name.pop(),
            name: pragma,
            value: None,
            args: Vec::new(),
            use_assignment_syntax: false,
        };
        if self.eat_op("EQ") {
            node.value = Some(self.pragma_value()?);
            node.use_assignment_syntax = true;
        } else if self.eat_op("LP") {
            node.args.push(self.pragma_value()?);
            self.expect_op("RP")?;
        }
        Ok(Expression::Pragma(Box::new(node)))
    }

    /// `nmnum` or `minus_num`: a number with its sign, a name, a string, `ON`, `DELETE` or `DEFAULT`.
    fn pragma_value(&mut self) -> Parsing<Expression> {
        let first: usize = self.at;
        let sign: Option<fn(Box<UnaryOp>) -> Expression> = match self.kind_at(0) {
            Some(TokenKind::Op("PLUS")) => Some(Expression::Pos),
            Some(TokenKind::Op("MINUS")) => Some(Expression::Neg),
            _ => None,
        };
        if let Some(kind) = sign {
            self.at += 1;
            if !self.is(is_number) {
                return Err(self.error());
            }
            let number: Expression = self.primary()?;
            return Ok(self.respanned(first, kind(Box::new(UnaryOp::new(number)))));
        }
        if self.is(is_number) {
            return self.primary();
        }
        if let Some(TokenKind::Keyword(word @ ("ON" | "DELETE" | "DEFAULT"))) = self.kind_at(0) {
            self.at += 1;
            return Ok(var(word));
        }
        let token: Token = self.expect_token(is_nm)?;
        Ok(match token.kind {
            TokenKind::String => literal(Literal::String(token.value)),
            _ => column_from(vec![identifier(&token)]),
        })
    }
}
