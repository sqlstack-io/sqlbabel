//! `ANALYZE`, `ATTACH`, `DETACH`, `REINDEX`, `VACUUM` and `EXPLAIN` (parse.y), each as a tree.

use sqlbabel_syntax::Expression;
use sqlbabel_syntax::expressions::names::models::Identifier;
use sqlbabel_syntax::expressions::statements::models::{Analyze, Attach, Detach, UtilityStatement};

use crate::parse::_helpers::tree::cursor::{Parser, Parsing, is_nm};
use crate::parse::_helpers::tree::nodes::{clause, literal, table, tuple, var};
use crate::scan::models::TokenKind;
use sqlbabel_syntax::expressions::names::models::Literal;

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

    /// `createkw VIRTUAL TABLE ifnotexists nm dbnm USING nm [LP vtabarglist RP]`: the module's
    /// arguments as their text, which SQLite hands the module unparsed, inside a tuple when written.
    pub(crate) fn create_virtual_table(&mut self) -> Parsing<Expression> {
        self.expect_kw("CREATE")?;
        self.expect_kw("VIRTUAL")?;
        self.expect_kw("TABLE")?;
        let options: Vec<Expression> = match self.if_not_exists()? {
            true => vec![var("IF NOT EXISTS")],
            false => Vec::new(),
        };
        let name: Expression = Expression::Table(Box::new(table(self.full_name()?)));
        self.expect_kw("USING")?;
        let mut using: Vec<Expression> = vec![Expression::Identifier(self.name(is_nm)?)];
        if self.eat_op("LP") {
            let mut arguments: Vec<Expression> = vec![self.module_argument()?];
            while self.eat_op("COMMA") {
                arguments.push(self.module_argument()?);
            }
            self.expect_op("RP")?;
            using.push(tuple(arguments));
        }
        Ok(utility(
            "CREATE VIRTUAL TABLE",
            options,
            vec![name, clause("USING", using)],
        ))
    }

    /// `vtabarg`: any tokens, parentheses balanced, up to a comma or `)` outside them, as its text.
    fn module_argument(&mut self) -> Parsing<Expression> {
        let first: usize = self.at;
        let mut depth: usize = 0;
        loop {
            match self.peek().map(|token| &token.kind) {
                None => return Err(self.error()),
                Some(TokenKind::Op("SEMI")) => return Err(self.error()),
                Some(TokenKind::Op("COMMA" | "RP")) if depth == 0 => break,
                Some(TokenKind::Op("LP")) => depth += 1,
                Some(TokenKind::Op("RP")) => depth -= 1,
                Some(_) => {}
            }
            self.at += 1;
        }
        Ok(literal(Literal::String(self.text_from(first).to_owned())))
    }
}
