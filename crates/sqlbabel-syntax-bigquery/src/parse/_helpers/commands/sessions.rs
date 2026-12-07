//! `begin_statement`, `commit_statement`, `rollback_statement`, `set_statement`, `variable_declaration`, `execute_immediate` and `assert_statement` (googlesql.tm).

use sqlbabel_syntax::Expression;
use sqlbabel_syntax::expressions::names::models::Identifier;
use sqlbabel_syntax::expressions::statements::models::{
    Commit, Declare, DeclareItem, ExecuteImmediate, Rollback, SetItem, SetStatement, Transaction,
    UtilityStatement,
};
use sqlbabel_syntax::tokens::models::SourceSpan;

use crate::parse::_helpers::commands::alters::clause;
use crate::parse::_helpers::tree::cursor::{Parser, Parsing};
use crate::parse::_helpers::tree::nodes::{alias, tuple};
use crate::parse::constants::SYSTEM_VARIABLE_PREFIX;

impl Parser<'_> {
    /// `BEGIN [TRANSACTION]`.
    pub(crate) fn begin_transaction(&mut self) -> Parsing<Expression> {
        self.expect_kw("BEGIN")?;
        Ok(Expression::Transaction(Box::new(Transaction {
            this: None,
            modes: None,
            mark: None,
            behavior: None,
            transaction_keyword: self.eat_kw("TRANSACTION"),
        })))
    }

    /// `COMMIT [TRANSACTION]`.
    pub(crate) fn commit_statement(&mut self) -> Parsing<Expression> {
        self.expect_kw("COMMIT")?;
        Ok(Expression::Commit(Box::new(Commit {
            chain: None,
            this: None,
            durability: None,
            transaction_keyword: self.eat_kw("TRANSACTION"),
        })))
    }

    /// `ROLLBACK [TRANSACTION]`.
    pub(crate) fn rollback_statement(&mut self) -> Parsing<Expression> {
        self.expect_kw("ROLLBACK")?;
        Ok(Expression::Rollback(Box::new(Rollback {
            savepoint: None,
            this: None,
            transaction_keyword: self.eat_kw("TRANSACTION"),
            savepoint_keyword: false,
        })))
    }

    /// `SET name = value`, `SET ( name, ... ) = ( value, ... )` or `SET @@name = value`.
    pub(crate) fn set_statement(&mut self) -> Parsing<Expression> {
        self.expect_kw("SET")?;
        let name: Expression = if self.is_char('(') {
            tuple(
                self.parenthesized(|parser| parser.ident())?
                    .into_iter()
                    .map(Expression::Identifier)
                    .collect(),
            )
        } else if self.is_op(SYSTEM_VARIABLE_PREFIX) {
            self.primary_expression()?
        } else {
            Expression::Identifier(self.ident()?)
        };
        self.expect_char('=')?;
        let value: Expression = self.expression()?;
        Ok(Expression::SetStatement(Box::new(SetStatement {
            items: vec![SetItem {
                name,
                value,
                kind: None,
                no_equals: false,
            }],
        })))
    }

    /// `DECLARE name, ... [type] [DEFAULT value]`, with a type or a default.
    pub(crate) fn declare_statement(&mut self) -> Parsing<Expression> {
        let start: usize = self.offset();
        self.expect_kw("DECLARE")?;
        let mut names: Vec<Expression> =
            self.comma_list(|parser| Ok(Expression::Identifier(parser.ident()?)))?;
        let kind: Option<String> = match self.kw("DEFAULT") || self.ends_at(0) {
            true => None,
            false => {
                let first: usize = self.at;
                self.data_type()?;
                let from: usize = self.tokens[first].start;
                Some(self.sql[from..self.tokens[self.at - 1].end].to_owned())
            }
        };
        let default: Option<Box<Expression>> = match self.eat_kw("DEFAULT") {
            true => Some(Box::new(self.expression()?)),
            false => None,
        };
        if kind.is_none() && default.is_none() {
            return Err(self.error_with("Syntax error: Unexpected end of statement", start, true));
        }
        let this: Expression = names.remove(0);
        let item: DeclareItem = DeclareItem {
            this: Box::new(this),
            kind,
            default,
            has_as: false,
            equals: false,
            additional_names: names,
            span: SourceSpan::default(),
        };
        Ok(Expression::Declare(Box::new(Declare {
            expressions: vec![Expression::DeclareItem(Box::new(item))],
            replace: false,
            keyword: None,
        })))
    }

    /// `EXECUTE IMMEDIATE sql [INTO name, ...] [USING value [AS name], ...]`.
    pub(crate) fn execute_immediate(&mut self) -> Parsing<Expression> {
        self.expect_kws(&["EXECUTE", "IMMEDIATE"])?;
        let source: Expression = self.expression()?;
        let into: Vec<Identifier> = match self.eat_kw("INTO") {
            true => self.comma_list(|parser| parser.ident())?,
            false => Vec::new(),
        };
        let using: Vec<Expression> = match self.eat_kw("USING") {
            true => self.comma_list(|parser| {
                let value: Expression = parser.expression()?;
                match parser.eat_kw("AS") {
                    true => Ok(alias(value, parser.ident()?, true)),
                    false => Ok(value),
                }
            })?,
            false => Vec::new(),
        };
        Ok(Expression::ExecuteImmediate(Box::new(ExecuteImmediate {
            source,
            from: false,
            using,
            dry_run: None,
            into,
        })))
    }

    /// `ASSERT expression [AS description]`.
    pub(crate) fn assert_statement(&mut self) -> Parsing<Expression> {
        self.expect_kw("ASSERT")?;
        let mut operands: Vec<Expression> = vec![self.expression()?];
        if self.eat_kw("AS") {
            operands.push(clause("AS", vec![self.string_literal()?]));
        }
        Ok(utility("ASSERT", operands))
    }
}

/// A `UtilityStatement` of `kind` with `operands` in written order.
pub(crate) fn utility(kind: &str, operands: Vec<Expression>) -> Expression {
    Expression::UtilityStatement(Box::new(UtilityStatement {
        kind: kind.to_owned(),
        options: Vec::new(),
        operands,
        into: None,
    }))
}
