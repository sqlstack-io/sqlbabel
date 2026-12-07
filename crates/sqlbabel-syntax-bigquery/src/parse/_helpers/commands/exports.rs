//! `export_data_statement`, `export_model_statement` and `aux_load_data_statement` (googlesql.tm).

use sqlbabel_syntax::Expression;
use sqlbabel_syntax::expressions::operators::models::Export;

use crate::parse::_helpers::commands::alters::{clause, path_operand};
use crate::parse::_helpers::commands::sessions::utility;
use crate::parse::_helpers::tree::cursor::{Parser, Parsing};
use crate::parse::_helpers::tree::nodes::tuple;

impl Parser<'_> {
    /// `EXPORT DATA [WITH CONNECTION path] OPTIONS (...) AS query` or `EXPORT MODEL path [OPTIONS (...)]`.
    pub(crate) fn export_statement(&mut self) -> Parsing<Expression> {
        self.expect_kw("EXPORT")?;
        if self.eat_kw("MODEL") {
            let mut operands: Vec<Expression> = vec![path_operand(&self.table_path()?)];
            operands.extend(self.options_clause()?);
            return Ok(utility("EXPORT MODEL", operands));
        }
        self.expect_kw("DATA")?;
        let connection: Option<Box<Expression>> = match self.eat_kws(&["WITH", "CONNECTION"]) {
            true => Some(Box::new(path_operand(&self.table_path()?))),
            false => None,
        };
        self.expect_kw("OPTIONS")?;
        let options: Vec<Expression> = self.options_list()?;
        self.expect_kw("AS")?;
        let query: Expression = self.query()?;
        Ok(Expression::Export(Box::new(Export {
            this: Box::new(query),
            connection,
            options,
        })))
    }

    /// `LOAD DATA {OVERWRITE | INTO} [{TEMP | TEMPORARY} TABLE] path [(columns)] ... FROM FILES (...) ...`.
    pub(crate) fn load_statement(&mut self) -> Parsing<Expression> {
        self.expect_kws(&["LOAD", "DATA"])?;
        let kind: &str = match self.eat_kw("OVERWRITE") {
            true => "LOAD DATA OVERWRITE",
            false => {
                self.expect_kw("INTO")?;
                "LOAD DATA INTO"
            }
        };
        let mut operands: Vec<Expression> = Vec::new();
        if self.kw_in(0, &["TEMP", "TEMPORARY"]) && self.kw_at(1, "TABLE") {
            let word: String = self.word_at(0).unwrap_or_default();
            self.at += 2;
            operands.push(clause(&format!("{word} TABLE"), Vec::new()));
        }
        operands.push(path_operand(&self.table_path()?));
        if self.is_char('(') {
            operands.push(tuple(self.column_list()?));
        }
        let overwrite: bool = self.kw("OVERWRITE") && self.kw_at(1, "PARTITIONS");
        if overwrite || self.kw("PARTITIONS") {
            self.at += 1 + usize::from(overwrite);
            self.expect_char('(')?;
            let filter: Expression = self.expression()?;
            self.expect_char(')')?;
            let keywords: &str = match overwrite {
                true => "OVERWRITE PARTITIONS",
                false => "PARTITIONS",
            };
            operands.push(clause(keywords, vec![filter]));
        }
        if self.kw("PARTITION") && self.kw_at(1, "BY") {
            self.at += 2;
            operands.push(clause("PARTITION BY", vec![self.expression()?]));
        }
        if self.kw("CLUSTER") && self.kw_at(1, "BY") {
            self.at += 2;
            let columns: Vec<Expression> = self.comma_list(|parser| parser.expression())?;
            operands.push(clause("CLUSTER BY", columns));
        }
        operands.extend(self.options_clause()?);
        self.expect_kws(&["FROM", "FILES"])?;
        operands.push(clause("FROM FILES", self.options_list()?));
        if self.kw("WITH") && self.kw_at(1, "PARTITION") {
            self.at += 2;
            self.expect_kw("COLUMNS")?;
            let columns: Vec<Expression> = match self.is_char('(') {
                true => self.column_list()?,
                false => Vec::new(),
            };
            operands.push(clause("WITH PARTITION COLUMNS", columns));
        }
        if self.eat_kws(&["WITH", "CONNECTION"]) {
            operands.push(clause(
                "WITH CONNECTION",
                vec![path_operand(&self.table_path()?)],
            ));
        }
        Ok(utility(kind, operands))
    }

    /// `( column, ... )` with at least one column.
    fn column_list(&mut self) -> Parsing<Vec<Expression>> {
        if self.char_at(1, ')') {
            self.at += 1;
            return Err(self.error());
        }
        self.table_elements()
    }
}
