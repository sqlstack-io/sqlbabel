//! Named collections and the attribute and key-value lists of external dictionaries.

use crate::parse::_helpers::tree::cursor::{Parser, Parsing};
use crate::parse::_helpers::tree::nodes::{call, function, var};
use crate::parse::constants::{CREATE_KEYWORD, LAYOUT_KEYWORD, MIN_KEYWORD, RANGE_KEYWORD};
use crate::scan::models::TokenKind;
use sqlbabel_syntax::Expression;

impl Parser<'_> {
    pub(crate) fn named_collection(&mut self, word: &str) -> Parsing<Expression> {
        self.at += 1;
        self.expect_kws(&["NAMED", "COLLECTION"])?;
        let create = word == CREATE_KEYWORD;
        let mut options: Vec<Expression> = Vec::new();
        if create && self.eat_kws(&["IF", "NOT", "EXISTS"]) {
            options.push(var("IF NOT EXISTS"));
        } else if !create && self.eat_kws(&["IF", "EXISTS"]) {
            options.push(var("IF EXISTS"));
        }
        let name = Expression::Identifier(self.ident()?);
        if let Some(cluster) = self.on_cluster()? {
            options.push(Expression::OnCluster(Box::new(cluster)));
        }
        if create || self.kw("SET") {
            let op = if create { "AS" } else { "SET" };
            self.expect_kw(op)?;
            let entries = self.comma_list(|p| {
                let entry = p.setting_pair()?;
                if p.kw_in(0, &["NOT", "OVERRIDABLE"]) {
                    return Ok(call(
                        p.statement_words(&["NOT OVERRIDABLE", "OVERRIDABLE"])?,
                        vec![entry],
                    ));
                }
                Ok(entry)
            })?;
            options.push(call(op, entries));
        }
        if !create && self.eat_kw("DELETE") {
            options.push(call(
                "DELETE",
                self.comma_list(|p| Ok(Expression::Identifier(p.ident()?)))?,
            ));
        }
        self.utility_with_output(&format!("{word} NAMED COLLECTION"), vec![name], options)
    }

    pub(crate) fn create_dictionary(&mut self, kind: &str) -> Parsing<Expression> {
        self.expect_kw("DICTIONARY")?;
        let mut options: Vec<Expression> = Vec::new();
        if self.eat_kws(&["IF", "NOT", "EXISTS"]) {
            options.push(var("IF NOT EXISTS"));
        }
        let name = Expression::Table(Box::new(self.table_name()?));
        if self.eat_kw("UUID") {
            options.push(call("UUID", vec![self.string_expression()?]));
        }
        if let Some(cluster) = self.on_cluster()? {
            options.push(Expression::OnCluster(Box::new(cluster)));
        }
        self.expect_kind(TokenKind::OpeningRoundBracket)?;
        let mut attributes: Vec<Expression> = Vec::new();
        loop {
            let mut parts = vec![
                Expression::Identifier(self.ident()?),
                Expression::DataType(self.data_type()?),
            ];
            let mut seen: Vec<&str> = Vec::new();
            while let Some(flag) = self.optional(|p| {
                p.statement_words(&[
                    "DEFAULT",
                    "EXPRESSION",
                    "HIERARCHICAL",
                    "BIDIRECTIONAL",
                    "INJECTIVE",
                    "IS_OBJECT_ID",
                ])
            }) {
                if seen.contains(&flag) {
                    return Err(self.error());
                }
                seen.push(flag);
                parts.push(match flag {
                    "EXPRESSION" => call(flag, vec![self.expression()?]),
                    "DEFAULT" => call(flag, vec![self.literal_value()?]),
                    _ => var(flag),
                });
            }
            attributes.push(call("ATTRIBUTE", parts));
            if !self.eat(TokenKind::Comma) || self.is(TokenKind::ClosingRoundBracket) {
                break;
            }
        }
        self.expect_kind(TokenKind::ClosingRoundBracket)?;
        options.push(call("ATTRIBUTES", attributes));
        if self.eat_kws(&["PRIMARY", "KEY"]) {
            let parens = self.eat(TokenKind::OpeningRoundBracket);
            let keys = self.comma_list(|p| Ok(Expression::Identifier(p.ident()?)))?;
            if parens {
                self.expect_kind(TokenKind::ClosingRoundBracket)?;
            }
            options.push(call("PRIMARY KEY", keys));
        }
        let mut seen: Vec<&str> = Vec::new();
        while let Some(clause) = self
            .optional(|p| p.statement_words(&["SOURCE", "LAYOUT", "SETTINGS", "LIFETIME", "RANGE"]))
        {
            if seen.contains(&clause) {
                return Err(self.error());
            }
            seen.push(clause);
            self.expect_kind(TokenKind::OpeningRoundBracket)?;
            let args = match clause {
                "SOURCE" | "LAYOUT" => {
                    let id = self.ident()?;
                    if clause == LAYOUT_KEYWORD && self.is(TokenKind::ClosingRoundBracket) {
                        vec![Expression::Identifier(id)]
                    } else {
                        self.expect_kind(TokenKind::OpeningRoundBracket)?;
                        vec![Expression::Function(Box::new(function(
                            vec![id],
                            self.dictionary_pairs()?,
                        )))]
                    }
                }
                "SETTINGS" => self.settings_list()?,
                "LIFETIME" if self.is(TokenKind::Number) => vec![self.lifetime_number()?],
                _ => {
                    let first = self.statement_words(&["MIN", "MAX"])?;
                    let mut bounds: Vec<Expression> = Vec::new();
                    for key in [first, if first == MIN_KEYWORD { "MAX" } else { "MIN" }] {
                        if !bounds.is_empty() {
                            self.expect_kw(key)?;
                        }
                        let value = if clause == RANGE_KEYWORD {
                            Expression::Identifier(self.ident()?)
                        } else {
                            self.lifetime_number()?
                        };
                        bounds.push(call(key, vec![value]));
                    }
                    bounds
                }
            };
            self.expect_kind(TokenKind::ClosingRoundBracket)?;
            options.push(call(clause, args));
        }
        if self.eat_kw("COMMENT") {
            options.push(call("COMMENT", vec![self.string_expression()?]));
        }
        self.utility_with_output(kind, vec![name], options)
    }

    fn lifetime_number(&mut self) -> Parsing<Expression> {
        self.unsigned_number()?;
        self.literal_value()
    }

    fn dictionary_pairs(&mut self) -> Parsing<Vec<Expression>> {
        let mut entries: Vec<Expression> = Vec::new();
        while !self.eat(TokenKind::ClosingRoundBracket) {
            let key = Expression::Identifier(self.ident()?);
            let value = if self.eat(TokenKind::OpeningRoundBracket) {
                call("OPTIONS", self.deeper(Self::dictionary_pairs)?)
            } else if self.kind_at(1, TokenKind::OpeningRoundBracket)
                && !self.string_next()
                && !self.is(TokenKind::Number)
            {
                self.engine()?
            } else if let Some(literal) = self.optional(Self::literal_value) {
                literal
            } else {
                Expression::Identifier(self.ident()?)
            };
            entries.push(call("PAIR", vec![key, value]));
        }
        Ok(entries)
    }
}
