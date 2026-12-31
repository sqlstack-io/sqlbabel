//! SQL Server statements with ordered operands and keyword options.

use sqlbabel_syntax::Expression;
use sqlbabel_syntax::expressions::names::models::NamePath;
use sqlbabel_syntax::expressions::operators::models::MethodCall;
use sqlbabel_syntax::expressions::schema_objects::models::AlterObject;
use sqlbabel_syntax::expressions::statements::models::{
    Set, SetItem, SetStatement, UtilityStatement,
};
use sqlbabel_syntax::expressions::types::models::Tuple;

use crate::parse::_helpers::tree::cursor::{Parser, Parsing, is_name};
use crate::parse::_helpers::tree::nodes::{column_from, dot, table, var};
use crate::scan::models::NumberKind::{Binary, Integer};
use crate::scan::models::TokenKind::{Number, String as Text, Variable};

fn utility(kind: &str, operands: Vec<Expression>, options: Vec<Expression>) -> Expression {
    Expression::UtilityStatement(Box::new(UtilityStatement {
        kind: kind.to_owned(),
        operands,
        options,
        into: None,
    }))
}

fn group(expressions: Vec<Expression>) -> Expression {
    Expression::Tuple(Box::new(Tuple { expressions }))
}

impl Parser<'_> {
    /// SET invokes a mutator on the variable without assigning its return value.
    pub(crate) fn set_mutation(&mut self, receiver: Expression) -> Parsing<Expression> {
        self.expect_char('.')?;
        let method = self.name()?;
        self.expect_char('(')?;
        let args = if self.is_char(')') {
            Vec::new()
        } else {
            self.comma_list(|p| {
                if p.eat_kw("DEFAULT") {
                    Ok(var("DEFAULT"))
                } else {
                    p.scalar()
                }
            })?
        };
        self.expect_char(')')?;
        Ok(Expression::Set(Box::new(Set {
            expressions: vec![Expression::MethodCall(Box::new(MethodCall::new(
                receiver, method, args,
            )))],
            unset: None,
            tag: None,
        })))
    }

    /// A LOB address includes at least the table and column, followed by the text pointer.
    fn text_address(&mut self) -> Parsing<[Expression; 2]> {
        let parts = self.multipart(4)?;
        if parts.len() <= 1 {
            return Err(self.error());
        }
        let target = if matches!(parts.as_slice(), [_, _]) {
            column_from(parts)
        } else {
            Expression::NamePath(Box::new(NamePath { parts }))
        };
        if !self.is(|t| matches!(t.kind, Variable | Number(Binary))) {
            return Err(self.error());
        }
        Ok([target, self.primary_value()?])
    }

    /// READTEXT and UPDATETEXT have two positions; only UPDATETEXT allows NULL in them.
    pub(crate) fn text_statement(&mut self, word: &str) -> Parsing<Expression> {
        let write = self.kw("WRITETEXT");
        let update = self.kw("UPDATETEXT");
        self.at += 1;
        let mut operands = Vec::from(self.text_address()?);
        let mut options: Vec<Expression> = Vec::new();
        if !write {
            for _ in 0..2 {
                if self.is(|t| matches!(t.kind, Variable | Number(Integer)))
                    || (update && self.kw("NULL"))
                {
                    operands.push(self.primary_value()?);
                } else if update && self.is_char('-') {
                    return Err(self.gap("signed_text_position", self.offset()));
                } else {
                    return Err(self.error());
                }
            }
        }
        if !write && !update {
            if self.eat_kw("HOLDLOCK") {
                options.push(var("HOLDLOCK"));
            }
        } else {
            if self.eat_kw("WITH") {
                self.expect_kw("LOG")?;
                options.push(var("WITH LOG"));
            }
            if self.is(|t| matches!(t.kind, Text { .. } | Variable | Number(Binary)))
                || self.kw("NULL")
            {
                operands.push(self.primary_value()?);
            } else if update && self.is(is_name) && self.char_at(1, '.') {
                operands.extend(self.text_address()?);
            } else if write {
                return Err(self.error());
            }
        }
        Ok(utility(word, operands, options))
    }

    fn table_operand(&mut self) -> Parsing<Expression> {
        let parts = self.multipart(3)?;
        if parts.iter().any(|part| part.name.is_empty()) {
            return Err(self.gap("omitted_schema", self.offset()));
        }
        Ok(Expression::Table(Box::new(table(parts))))
    }

    fn keyword_operand(&mut self, choices: &[&str]) -> Parsing<Expression> {
        if !self.kw_in(0, choices) {
            return Err(self.error());
        }
        Ok(var(&self.advance()?.value.to_ascii_uppercase()))
    }

    pub(crate) fn target_setting(&mut self) -> Parsing<Expression> {
        let offsets = self.kw("OFFSETS");
        let kind = self.advance()?.value.to_ascii_uppercase();
        let name = if offsets {
            group(self.comma_list(|p| {
                p.keyword_operand(&[
                    "SELECT",
                    "FROM",
                    "ORDER",
                    "COMPUTE",
                    "TABLE",
                    "PROC",
                    "PROCEDURE",
                    "STATEMENT",
                    "PARAM",
                    "EXEC",
                    "EXECUTE",
                ])
            })?)
        } else {
            self.table_operand()?
        };
        let value = self.keyword_operand(&["ON", "OFF"])?;
        Ok(Expression::SetStatement(Box::new(SetStatement {
            items: vec![SetItem {
                kind: Some(kind),
                name,
                value,
                no_equals: true,
            }],
        })))
    }

    pub(crate) fn trigger_state(&mut self, action: &str) -> Parsing<Expression> {
        self.at += 2;
        let mut qualified = false;
        let targets = if self.eat_kw("ALL") {
            var("ALL")
        } else {
            group(self.comma_list(|p| {
                let name = Expression::Identifier(p.name()?);
                if p.eat_char('.') {
                    qualified = true;
                    Ok(dot(name, p.name()?))
                } else {
                    Ok(name)
                }
            })?)
        };
        self.expect_kw("ON")?;
        if qualified && self.kw_in(0, &["DATABASE", "ALL"]) {
            return Err(self.error());
        }
        let scope = if self.eat_kw("DATABASE") {
            var("DATABASE")
        } else if self.eat_kws(&["ALL", "SERVER"]) {
            var("ALL SERVER")
        } else {
            self.table_operand()?
        };
        Ok(utility(
            &format!("{action} TRIGGER"),
            vec![targets, scope],
            Vec::new(),
        ))
    }

    pub(crate) fn impersonation(&mut self) -> Parsing<Expression> {
        self.at += 2;
        let principal = self.keyword_operand(&["USER", "LOGIN"])?;
        self.expect_char('=')?;
        if !self.is(|t| matches!(t.kind, Variable | Text { .. })) {
            return Err(self.gap("execution_context", self.offset()));
        }
        let identity = self.primary_value()?;
        let mut options: Vec<Expression> = Vec::new();
        if self.eat_kw("WITH") {
            if !self.eat_kws(&["NO", "REVERT"]) {
                return Err(self.gap("execution_context", self.offset()));
            }
            options.push(var("NO REVERT"));
        }
        Ok(utility("EXECUTE AS", vec![principal, identity], options))
    }

    pub(crate) fn revert(&mut self) -> Parsing<Expression> {
        self.at += 1;
        if !self.eat_kw("WITH") {
            return Ok(utility("REVERT", Vec::new(), Vec::new()));
        }
        self.expect_kw("COOKIE")?;
        self.expect_char('=')?;
        if !self.is(|t| matches!(t.kind, Variable | Number(Binary))) {
            return Err(self.gap("revert_cookie", self.offset()));
        }
        Ok(utility(
            "REVERT WITH COOKIE",
            vec![self.primary_value()?],
            Vec::new(),
        ))
    }

    fn string_or_variable(&mut self) -> Parsing<Expression> {
        if !self.is(|t| matches!(t.kind, Variable | Text { .. })) {
            return Err(self.error());
        }
        self.primary_value()
    }

    pub(crate) fn wait_for(&mut self) -> Parsing<Expression> {
        self.at += 1;
        let mode = self.advance()?.value.to_ascii_uppercase();
        Ok(utility(
            &format!("WAITFOR {mode}"),
            vec![self.string_or_variable()?],
            Vec::new(),
        ))
    }

    fn error_number(&mut self) -> Parsing<Expression> {
        if self.is_char('-') {
            return Err(self.gap("signed_error_parameter", self.offset()));
        }
        if !self.is(|t| matches!(t.kind, Variable | Number(Integer))) {
            return Err(self.error());
        }
        self.primary_value()
    }

    pub(crate) fn throw_payload(&mut self) -> Parsing<Expression> {
        let number = self.error_number()?;
        self.expect_char(',')?;
        let message = self.string_or_variable()?;
        self.expect_char(',')?;
        Ok(utility(
            "THROW",
            vec![number, message, self.error_number()?],
            Vec::new(),
        ))
    }

    pub(crate) fn raise_error(&mut self) -> Parsing<Expression> {
        self.at += 2;
        let message = if self.is(|t| matches!(t.kind, Text { .. })) {
            self.primary_value()?
        } else {
            self.error_number()?
        };
        let mut operands = vec![message];
        for _ in 0..2 {
            self.expect_char(',')?;
            operands.push(self.error_number()?);
        }
        while self.eat_char(',') {
            if !self.is(|t| matches!(t.kind, Variable | Number(Integer | Binary) | Text { .. })) {
                return Err(self.gap("error_substitution", self.offset()));
            }
            operands.push(self.primary_value()?);
        }
        self.expect_char(')')?;
        let options = if self.eat_kw("WITH") {
            self.comma_list(|p| p.keyword_operand(&["LOG", "NOWAIT", "SETERROR"]))?
        } else {
            Vec::new()
        };
        Ok(utility("RAISERROR", operands, options))
    }

    pub(crate) fn statistics(&mut self, action: &str) -> Parsing<Expression> {
        let create = self.kw("CREATE");
        self.at += 2;
        let mut operands: Vec<Expression> = Vec::new();
        if create {
            operands.push(Expression::Identifier(self.name()?));
            self.expect_kw("ON")?;
        }
        operands.push(self.table_operand()?);
        if create || self.is_char('(') {
            operands.push(group(
                self.parenthesized(|p| p.name().map(Expression::Identifier))?,
            ));
        } else if self.is(is_name) && !self.statement_ends() && !self.kw("WITH") {
            operands.push(Expression::Identifier(self.name()?));
        }
        if self.kw("WHERE") {
            return Err(self.gap("filtered_statistics", self.offset()));
        }
        let mut options: Vec<Expression> = Vec::new();
        if self.eat_kw("WITH") {
            if !self.kw("FULLSCAN") && (create || !self.kw("RESAMPLE")) {
                return Err(self.gap("statistics_option", self.offset()));
            }
            options.push(self.keyword_operand(&["FULLSCAN", "RESAMPLE"])?);
            if self.is_char(',') {
                return Err(self.gap("statistics_option", self.offset()));
            }
        }
        Ok(utility(&format!("{action} STATISTICS"), operands, options))
    }

    pub(crate) fn partition_scheme(&mut self) -> Parsing<Expression> {
        self.at += 3;
        let name = table(vec![self.name()?]);
        self.expect_kws(&["NEXT", "USED"])?;
        let mut operands: Vec<Expression> = Vec::new();
        if !self.statement_ends() {
            operands.push(Expression::Identifier(self.name()?));
        }
        Ok(Expression::AlterObject(Box::new(AlterObject {
            kind: "PARTITION SCHEME".to_owned(),
            name: Some(name),
            action: "NEXT USED".to_owned(),
            operands,
            ..AlterObject::default()
        })))
    }
}
