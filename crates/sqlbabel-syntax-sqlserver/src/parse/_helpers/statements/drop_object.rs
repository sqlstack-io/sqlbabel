//! DROP statements for named objects other than tables, views and schemas.

use sqlbabel_syntax::Expression;
use sqlbabel_syntax::expressions::names::models::TableRef;
use sqlbabel_syntax::expressions::schema_objects::models::{
    DropDatabase, DropFunction, DropProcedure, DropSequence, DropTrigger, DropType,
};
use sqlbabel_syntax::expressions::tables::models::{DropIndex, DropObject};

use crate::parse::_helpers::tree::cursor::{Parser, Parsing, is_name};
use crate::parse::_helpers::tree::nodes::table;
use crate::parse::constants::{DATABASE_KIND, DROP_KINDS, STATISTICS_KIND, TRIGGER_KIND};

impl Parser<'_> {
    pub(crate) fn drop_named_object(&mut self, start: usize) -> Parsing<Expression> {
        let mut matched = None;
        for &kind in DROP_KINDS {
            if kind
                .split_whitespace()
                .enumerate()
                .all(|(i, word)| self.kw_at(i, word))
            {
                matched = Some(kind);
                break;
            }
        }
        let Some(kind) = matched else {
            return Err(self.gap("drop_object", start));
        };
        self.at += kind.split_whitespace().count();
        if kind == DATABASE_KIND && self.kw("ENCRYPTION") && self.kw_at(1, "KEY") {
            return Err(self.gap("drop_object", start));
        }
        let multiple = matches!(
            kind,
            "AGGREGATE"
                | "ASSEMBLY"
                | "DATABASE"
                | "DEFAULT"
                | "FUNCTION"
                | "INDEX"
                | "PROC"
                | "PROCEDURE"
                | "RULE"
                | "SECURITY POLICY"
                | "SEQUENCE"
                | "STATISTICS"
                | "SYNONYM"
                | "TRIGGER"
        );
        let if_exists = self.eat_kws(&["IF", "EXISTS"]);
        if if_exists
            && ((!multiple && !matches!(kind, "ROLE" | "TYPE" | "USER")) || kind == STATISTICS_KIND)
        {
            return Err(self.error_at(self.at - 2));
        }
        let limit = match kind {
            "INDEX" | "QUEUE" | "STATISTICS" => 3,
            "AGGREGATE"
            | "DEFAULT"
            | "FUNCTION"
            | "PROC"
            | "PROCEDURE"
            | "RULE"
            | "SECURITY POLICY"
            | "SEQUENCE"
            | "SYNONYM"
            | "TRIGGER"
            | "TYPE"
            | "XML SCHEMA COLLECTION" => 2,
            _ => 1,
        };
        let name = table(self.multipart(limit)?);
        let mut target = None;
        match kind {
            "INDEX" if name.schema.is_none() && name.catalog.is_none() => {
                self.expect_kw("ON")?;
                target = Some(table(self.multipart(3)?));
            }
            "STATISTICS" if name.schema.is_none() && name.catalog.is_none() => {
                return Err(self.error());
            }
            "FULLTEXT STOPLIST" | "SEARCH PROPERTY LIST" if !self.is_char(';') => {
                return Err(self.error());
            }
            "EXTERNAL TABLE" => return Err(self.error()),
            _ => {}
        }
        if self.is_char(',') && multiple && self.peek_at(1).is_some_and(is_name) {
            return Err(self.gap("drop_list", start));
        }
        if self.kw_in(0, &["WITH", "REMOVE"]) || (kind == TRIGGER_KIND && self.kw("ON")) {
            return Err(self.gap("drop_options", start));
        }
        Ok(drop_node(kind, name, if_exists, target))
    }
}

fn drop_node(kind: &str, name: TableRef, if_exists: bool, target: Option<TableRef>) -> Expression {
    match kind {
        "DATABASE" => Expression::DropDatabase(Box::new(DropDatabase {
            name: name.name,
            if_exists,
            ..DropDatabase::new("")
        })),
        "FUNCTION" => Expression::DropFunction(Box::new(DropFunction {
            name,
            if_exists,
            ..DropFunction::new("")
        })),
        "PROC" | "PROCEDURE" => Expression::DropProcedure(Box::new(DropProcedure {
            name,
            if_exists,
            ..DropProcedure::new("")
        })),
        "SEQUENCE" => Expression::DropSequence(Box::new(DropSequence {
            name,
            if_exists,
            ..DropSequence::new("")
        })),
        "TYPE" => Expression::DropType(Box::new(DropType {
            name,
            if_exists,
            ..DropType::new("")
        })),
        "TRIGGER" => Expression::DropTrigger(Box::new(DropTrigger {
            name: name.name,
            schema: name.schema,
            if_exists,
            ..DropTrigger::new("")
        })),
        "INDEX" => Expression::DropIndex(Box::new(DropIndex {
            name,
            table: target,
            if_exists,
            concurrently: false,
        })),
        _ => Expression::DropObject(Box::new(DropObject {
            kind: kind.to_owned(),
            name,
            if_exists,
            cascade: false,
            restrict: false,
            force: false,
            objects: Vec::new(),
            concurrently: false,
            properties: Vec::new(),
        })),
    }
}
