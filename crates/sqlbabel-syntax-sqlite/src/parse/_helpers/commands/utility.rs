//! `ANALYZE`, `ATTACH`, `DETACH`, `REINDEX`, `VACUUM` and `EXPLAIN` (parse.y), each as a tree.

use sqlbabel_syntax::Expression;
use sqlbabel_syntax::expressions::names::models::Identifier;
use sqlbabel_syntax::expressions::statements::models::{Analyze, Attach, Detach, UtilityStatement};

use crate::parse::_helpers::tree::cursor::{Parser, Parsing, is_nm};
use crate::parse::_helpers::tree::nodes::{clause, table};

/// A `UtilityStatement` of `kind`, as the PostgreSQL parser keeps one.
pub(crate) fn utility(
    kind: &str,
    options: Vec<Expression>,
    operands: Vec<Expression>,
) -> Expression {
    Expression::UtilityStatement(Box::new(UtilityStatement {
        kind: kind.to_owned(),
        options,
        operands,
    }))
}

impl Parser<'_> {
    /// `nm dbnm` when a name follows: one name, or a schema and a name.
    fn optional_full_name(&mut self) -> Parsing<Option<Vec<Identifier>>> {
        match self.is(is_nm) {
            true => self.full_name().map(Some),
            false => Ok(None),
        }
    }

    /// `ANALYZE [nm dbnm]`: a schema, a table or an index, which only SQLite's catalogue tells apart.
    pub(crate) fn analyze_statement(&mut self) -> Parsing<Expression> {
        self.expect_kw("ANALYZE")?;
        let this: Option<Box<Expression>> = self
            .optional_full_name()?
            .map(|name| Box::new(Expression::Table(Box::new(table(name)))));
        Ok(Expression::Analyze(Box::new(Analyze {
            kind: None,
            this,
            options: Vec::new(),
            mode: None,
            partition: None,
            expression: None,
            properties: Vec::new(),
            columns: Vec::new(),
        })))
    }

    /// `ATTACH [DATABASE] expr AS expr [KEY expr]`: the file, then the schema name and any key.
    pub(crate) fn attach_statement(&mut self) -> Parsing<Expression> {
        self.expect_kw("ATTACH")?;
        self.eat_kw("DATABASE");
        let this: Expression = self.expression()?;
        self.expect_kw("AS")?;
        let mut expressions: Vec<Expression> = vec![self.expression()?];
        if self.eat_kw("KEY") {
            expressions.push(clause("KEY", vec![self.expression()?]));
        }
        Ok(Expression::Attach(Box::new(Attach {
            this: Box::new(this),
            exists: false,
            expressions,
        })))
    }

    /// `DETACH [DATABASE] expr`.
    pub(crate) fn detach_statement(&mut self) -> Parsing<Expression> {
        self.expect_kw("DETACH")?;
        self.eat_kw("DATABASE");
        let this: Expression = self.expression()?;
        Ok(Expression::Detach(Box::new(Detach {
            this: Box::new(this),
            exists: false,
        })))
    }

    /// `REINDEX [nm dbnm]`: a collation, a table or an index, which only SQLite's catalogue tells apart.
    pub(crate) fn reindex_statement(&mut self) -> Parsing<Expression> {
        self.expect_kw("REINDEX")?;
        let operands: Vec<Expression> = self
            .optional_full_name()?
            .map(|name| Expression::Table(Box::new(table(name))))
            .into_iter()
            .collect();
        Ok(utility("REINDEX", Vec::new(), operands))
    }

    /// `VACUUM [nm] [INTO expr]`: the schema as an operand, the target file as an `INTO` option.
    pub(crate) fn vacuum_statement(&mut self) -> Parsing<Expression> {
        self.expect_kw("VACUUM")?;
        let mut operands: Vec<Expression> = Vec::new();
        if self.is(is_nm) {
            operands.push(Expression::Identifier(self.name(is_nm)?));
        }
        let mut options: Vec<Expression> = Vec::new();
        if self.eat_kw("INTO") {
            options.push(clause("INTO", vec![self.expression()?]));
        }
        Ok(utility("VACUUM", options, operands))
    }

    /// `EXPLAIN [QUERY PLAN] cmd`: any statement but another `EXPLAIN`.
    pub(crate) fn explain_statement(&mut self) -> Parsing<Expression> {
        self.expect_kw("EXPLAIN")?;
        let kind: &str = match self.eat_kw("QUERY") {
            true => {
                self.expect_kw("PLAN")?;
                "EXPLAIN QUERY PLAN"
            }
            false => "EXPLAIN",
        };
        if self.kw("EXPLAIN") {
            return Err(self.error());
        }
        let statement: Expression = self.statement()?;
        Ok(utility(kind, Vec::new(), vec![statement]))
    }
}
