//! `ParserTransactionControl`, `ParserUseQuery` and standalone `ParserSetQuery`.

use sqlbabel_syntax::Expression;
use sqlbabel_syntax::expressions::names::models::Literal;
use sqlbabel_syntax::expressions::statements::models::{
    Commit, Rollback, SetItem, SetStatement, Transaction, Use, UseKind, UtilityStatement,
};

use crate::parse::_helpers::tree::cursor::{Parser, Parsing, is_identifier};
use crate::parse::_helpers::tree::nodes::{boolean, call, column_from, literal, var};
use crate::parse::constants::EXPLICIT_SETTINGS;
use crate::scan::models::TokenKind;

impl Parser<'_> {
    pub(crate) fn session_statement(&mut self, word: &str) -> Parsing<Expression> {
        self.at += 1;
        match word {
            "BEGIN" | "START" => {
                self.expect_kw("TRANSACTION")?;
                Ok(Expression::Transaction(Box::new(Transaction {
                    this: Some(Box::new(var(word))),
                    modes: None,
                    mark: None,
                    behavior: None,
                    transaction_keyword: true,
                })))
            }
            "COMMIT" => Ok(Expression::Commit(Box::new(Commit {
                chain: None,
                this: None,
                durability: None,
                transaction_keyword: false,
            }))),
            "ROLLBACK" => Ok(Expression::Rollback(Box::new(Rollback {
                savepoint: None,
                this: None,
                transaction_keyword: false,
                savepoint_keyword: false,
            }))),
            "USE" => {
                // In `USE database` the last word is the name, not a modifier.
                let database = self.is_at(1, is_identifier) && self.eat_kw("DATABASE");
                Ok(Expression::Use(Box::new(Use {
                    kind: database.then_some(UseKind::Database),
                    this: self.ident()?,
                    roles: Vec::new(),
                    parts: Vec::new(),
                    string_name: false,
                    name_written: None,
                    keyword: None,
                })))
            }
            "SET" if self.eat_kw("TRANSACTION") => {
                self.expect_kw("SNAPSHOT")?;
                let snapshot = self.advance()?;
                if snapshot.kind != TokenKind::Number || snapshot.value.parse::<u64>().is_err() {
                    return Err(self.error());
                }
                Ok(Expression::SetStatement(Box::new(SetStatement {
                    items: vec![SetItem {
                        name: var("SNAPSHOT"),
                        value: literal(Literal::Number(snapshot.value)),
                        kind: Some("TRANSACTION".to_owned()),
                        no_equals: true,
                    }],
                })))
            }
            "SET"
                if self.kws(&["DEFAULT", "ROLE"])
                    || (self.kw("ROLE") && !self.kind_at(1, TokenKind::Equals)) =>
            {
                let default = self.eat_kw("DEFAULT");
                self.expect_kw("ROLE")?;
                let operands = if !default && self.eat_kw("DEFAULT") {
                    vec![var("DEFAULT")]
                } else {
                    self.role_set(false, true)?
                };
                let mut options = Vec::new();
                if default {
                    self.expect_kw("TO")?;
                    options.push(call("TO", self.role_set(true, false)?));
                }
                Ok(Expression::UtilityStatement(Box::new(UtilityStatement {
                    kind: if default {
                        "SET DEFAULT ROLE"
                    } else {
                        "SET ROLE"
                    }
                    .to_owned(),
                    operands,
                    options,
                    into: None,
                })))
            }
            "SET" => Ok(Expression::SetStatement(Box::new(SetStatement {
                items: self.comma_list(Self::session_setting)?,
            }))),
            _ => Err(self.error()),
        }
    }

    pub(crate) fn role_set(&mut self, users: bool, allow_all: bool) -> Parsing<Vec<Expression>> {
        let item = |p: &mut Self, all: bool| {
            if p.eat_kw("NONE") {
                Ok(var("NONE"))
            } else if all && p.eat_kw("ALL") {
                Ok(var("ALL"))
            } else if users && p.eat_kw("CURRENT_USER") {
                if p.eat(TokenKind::OpeningRoundBracket) {
                    p.expect_kind(TokenKind::ClosingRoundBracket)?;
                    Ok(call("CURRENT_USER", Vec::new()))
                } else {
                    Ok(var("CURRENT_USER"))
                }
            } else if p.string_next() {
                p.string_expression()
            } else {
                Ok(Expression::Identifier(p.ident()?))
            }
        };
        let mut names = self.comma_list(|p| item(p, allow_all))?;
        if self.eat_kw("EXCEPT") {
            names.push(call("EXCEPT", self.comma_list(|p| item(p, false))?));
        }
        Ok(names)
    }

    /// Standalone SET permits boolean shorthand but requires an explicit query parameter value.
    fn session_setting(&mut self) -> Parsing<SetItem> {
        let name = self.compound_identifier()?;
        let parameter = name
            .first()
            .is_some_and(|part| part.name.starts_with("param_"));
        let no_equals = !self.eat(TokenKind::Equals);
        let value = if no_equals {
            if parameter
                || matches!(name.as_slice(), [part] if EXPLICIT_SETTINGS.binary_search(&part.name.as_str()).is_ok())
            {
                return Err(self.error());
            }
            boolean(true)
        } else if parameter && self.is_at(0, is_identifier) {
            column_from(vec![self.ident()?])
        } else if self.eat_kw("DEFAULT") {
            var("DEFAULT")
        } else {
            self.setting_value()?
        };
        Ok(SetItem {
            name: column_from(name),
            value,
            kind: None,
            no_equals,
        })
    }
}
