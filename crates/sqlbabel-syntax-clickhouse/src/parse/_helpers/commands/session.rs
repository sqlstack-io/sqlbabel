//! `ParserTransactionControl`, `ParserUseQuery` and standalone `ParserSetQuery`.

use sqlbabel_syntax::Expression;
use sqlbabel_syntax::expressions::names::models::Literal;
use sqlbabel_syntax::expressions::statements::models::{
    Commit, Rollback, SetItem, SetStatement, Transaction, Use, UseKind,
};

use crate::parse::_helpers::tree::cursor::{Parser, Parsing, is_identifier};
use crate::parse::_helpers::tree::nodes::{boolean, column_from, literal, var};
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
            "SET" => Ok(Expression::SetStatement(Box::new(SetStatement {
                items: self.comma_list(Self::session_setting)?,
            }))),
            _ => Err(self.error()),
        }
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
