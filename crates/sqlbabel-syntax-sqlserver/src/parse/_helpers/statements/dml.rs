//! `INSERT`, `UPDATE`, `DELETE` and `MERGE`.

use sqlbabel_syntax::Expression;
use sqlbabel_syntax::expressions::names::models::{BooleanLiteral, Identifier, TableRef};
use sqlbabel_syntax::expressions::operators::models::Returning;
use sqlbabel_syntax::expressions::queries::models::{Top, Where, With};
use sqlbabel_syntax::expressions::statements::models::{
    Merge, OutputClause, Schema, UpdateAssignment, When, Whens,
};
use sqlbabel_syntax::expressions::types::models::Tuple;

use crate::parse::_helpers::statements::queries::set_with;
use crate::parse::_helpers::statements::results::{has_browse, xml_or_json_clause_name};
use crate::parse::_helpers::tree::cursor::{Parser, Parsing, identifier, is_name};
use crate::parse::_helpers::tree::nodes::{column_from, delete, insert, table, update, var};
use crate::parse::constants::{
    BROWSE_WITH_WRITE, DML_TARGET_REFUSED_HINTS, MERGE_TARGET_REFUSED_HINTS,
};

fn tuple(expressions: Vec<Expression>) -> Expression {
    Expression::Tuple(Box::new(Tuple { expressions }))
}

fn boolean(value: bool) -> Box<Expression> {
    Box::new(Expression::Boolean(BooleanLiteral { value }))
}

impl<'sql> Parser<'sql> {
    /// A DML statement after its `WITH`, which it then carries.
    pub(crate) fn dml_with(&mut self, with: With) -> Parsing<Expression> {
        let mut statement: Expression = match self.word_at(0).as_deref() {
            Some("INSERT") => self.insert_statement()?,
            Some("UPDATE") => self.update_statement()?,
            Some("DELETE") => self.delete_statement()?,
            Some("MERGE") => return Err(self.gap("merge_with", self.offset())),
            _ => return self.cte_query(with),
        };
        set_with(&mut statement, with);
        Ok(statement)
    }

    /// Writes require parentheses and cannot extend the selection with ties.
    fn dml_top(&mut self) -> Parsing<Option<Box<Top>>> {
        if !self.eat_kw("TOP") {
            return Ok(None);
        }
        let top = self.top()?;
        if !top.parenthesized || top.with_ties {
            return Err(self.error());
        }
        Ok(Some(Box::new(top)))
    }

    /// The target of a DML statement: a table name and its hints, those in `refused` refused.
    fn dml_target(&mut self, refused: &[(&str, &str)]) -> Parsing<TableRef> {
        if self.kw_in(0, &["OPENQUERY", "OPENROWSET", "OPENDATASOURCE"]) {
            return Err(self.gap("rowset_target", self.offset()));
        }
        if self
            .peek()
            .is_some_and(|token| token.kind == crate::scan::models::TokenKind::Variable)
        {
            return Ok(table(vec![identifier(&self.advance()?)]));
        }
        let mut target: TableRef = table(self.multipart(4)?);
        if self.kw("WITH") && self.char_at(1, '(') {
            target.hints = vec![self.table_hints(refused)?];
        }
        Ok(target)
    }

    /// `OUTPUT ...`, when it comes next.
    fn output_clause(&mut self, merge: bool) -> Parsing<Option<OutputClause>> {
        if !self.eat_kw("OUTPUT") {
            return Ok(None);
        }
        let columns = self.comma_list(|parser| {
            if parser.kw_in(0, &["WHERE", "FROM", "INTO", "VALUES", "SELECT"])
                || parser.peek().is_none()
            {
                return Err(parser.error());
            }
            if !(merge && parser.kw("$ACTION")
                || parser.kw_in(0, &["INSERTED", "DELETED"]) && parser.char_at(1, '.'))
            {
                return Err(parser.gap("output_expression", parser.offset()));
            }
            let column = parser.unranged_select_item()?;
            if matches!(column, Expression::Star(_)) && parser.kw("AS") {
                return Err(parser.error());
            }
            if parser.peek().is_some()
                && !parser.is_char(',')
                && !parser.is_char(';')
                && !parser.kw_in(
                    0,
                    &[
                        "INTO", "WHERE", "FROM", "VALUES", "SELECT", "DEFAULT", "OPTION",
                    ],
                )
            {
                return Err(parser.gap("output_expression", parser.offset()));
            }
            Ok(column)
        })?;
        let into_table = if self.eat_kw("INTO") {
            let target = if self
                .peek()
                .is_some_and(|token| token.kind == crate::scan::models::TokenKind::Variable)
            {
                crate::parse::_helpers::values::primary::variable(&self.advance()?)
            } else {
                Expression::Table(Box::new(table(self.multipart(4)?)))
            };
            Some(if self.is_char('(') {
                Expression::Schema(Box::new(Schema {
                    this: Some(Box::new(target)),
                    expressions: self
                        .parenthesized(|parser| parser.name().map(Expression::Identifier))?,
                }))
            } else {
                target
            })
        } else {
            None
        };
        if self.kw("OUTPUT") {
            return Err(self.gap("second_output", self.offset()));
        }
        Ok(Some(OutputClause {
            columns,
            into_table,
        }))
    }

    /// `INSERT [INTO] t [(columns)] { VALUES (...), ... | query | DEFAULT VALUES | EXEC ... }`.
    pub(crate) fn insert_statement(&mut self) -> Parsing<Expression> {
        self.expect_kw("INSERT")?;
        let keyword_span = self.token_range(self.at - 1);
        if self.kw("BULK") {
            return Err(self.gap("insert_bulk", self.offset()));
        }
        let top = self.dml_top()?;
        self.eat_kw("INTO");
        let mut node = insert(self.dml_target(&DML_TARGET_REFUSED_HINTS)?);
        node.top = top;
        node.keyword_span = keyword_span;
        if self.is_char('(') {
            node.columns = self.parenthesized(|parser| {
                if parser.kw_in(0, &["$FROM_ID", "$TO_ID"]) {
                    return Ok(identifier(&parser.advance()?));
                }
                parser.name()
            })?;
        }
        node.output = self.output_clause(false)?;
        if self.eat_kw("VALUES") {
            node.values = self.comma_list(|parser| {
                parser.parenthesized(|parser| match parser.kw("DEFAULT") {
                    true => {
                        parser.at += 1;
                        Ok(var("DEFAULT"))
                    }
                    false => parser.scalar(),
                })
            })?;
        } else if self.kw("DEFAULT") && self.kw_at(1, "VALUES") {
            self.at += 2;
            node.default_values = true;
        } else if self.kw_in(0, &["EXEC", "EXECUTE"]) {
            node.query = Some(self.execute_statement()?);
        } else {
            let query: Expression = self.query_statement(false)?;
            if has_browse(&query) {
                return Err(self.error_with(BROWSE_WITH_WRITE));
            }
            if let Some(clause) = xml_or_json_clause_name(&query) {
                return Err(self.error_with(&format!(
                    "The FOR {clause} clause is not allowed in a INSERT statement."
                )));
            }
            node.query = Some(query);
        }
        Ok(Expression::Insert(Box::new(node)))
    }

    /// `UPDATE t SET col = value, ... [FROM ...] [WHERE ...]`.
    pub(crate) fn update_statement(&mut self) -> Parsing<Expression> {
        if self.kw_at(1, "STATISTICS") {
            return Err(self.gap("update_statistics", self.offset()));
        }
        self.expect_kw("UPDATE")?;
        let keyword_span = self.token_range(self.at - 1);
        let top = self.dml_top()?;
        let mut node = update(self.dml_target(&DML_TARGET_REFUSED_HINTS)?);
        node.top = top;
        node.keyword_span = keyword_span;
        self.expect_kw("SET")?;
        node.set = self.comma_list(|parser| {
            if parser.at_end() || parser.is_char(';') || parser.is_char(',') {
                return Err(parser.error());
            }
            if !parser.is(is_name) {
                return Err(parser.gap("update_set_target", parser.offset()));
            }
            let first = parser.at;
            let parts: Vec<Identifier> = parser.multipart(4)?;
            let mut target = crate::parse::_helpers::tree::nodes::joined(parts);
            let operator = if parser.assignment_at(0) {
                target.span = Some(
                    parser.tokens[first]
                        .span
                        .through(parser.tokens[parser.at - 1].span),
                );
                Some(parser.advance()?.value)
            } else if parser.eat_char('=') {
                None
            } else if parser.is_char('(') {
                return Err(parser.gap("update_set_operator", parser.offset()));
            } else {
                return Err(parser.error());
            };
            let value: Expression = match parser.kw("DEFAULT") {
                true if operator.is_some() => return Err(parser.error()),
                true => {
                    parser.at += 1;
                    var("DEFAULT")
                }
                false => parser.scalar()?,
            };
            Ok(UpdateAssignment(target, value, operator))
        })?;
        node.output = self.output_clause(false)?;
        if self.eat_kw("FROM") {
            let (from, joins) = self.read_sources()?;
            node.from_clause = Some(from);
            node.from_joins = joins;
        }
        if self.eat_kw("WHERE") {
            if self.kw("CURRENT") && self.kw_at(1, "OF") {
                return Err(self.gap("current_of", self.offset()));
            }
            node.where_clause = Some(Where {
                this: self.condition()?,
            });
        }
        if self.kw("OPTION") {
            return Err(self.gap("query_option", self.offset()));
        }
        Ok(Expression::Update(Box::new(node)))
    }

    /// `DELETE [FROM] t [FROM ...] [WHERE ...]`.
    pub(crate) fn delete_statement(&mut self) -> Parsing<Expression> {
        self.expect_kw("DELETE")?;
        let keyword_span = self.token_range(self.at - 1);
        let top = self.dml_top()?;
        let no_from: bool = !self.eat_kw("FROM");
        let mut node = delete(self.dml_target(&DML_TARGET_REFUSED_HINTS)?);
        node.top = top;
        node.keyword_span = keyword_span;
        node.no_from = no_from;
        node.output = self.output_clause(false)?;
        if self.eat_kw("FROM") {
            let (from, joins) = self.read_sources()?;
            node.using = Vec::new();
            node.tables = Vec::new();
            node.joins = joins;
            let mut sources = from.expressions.into_iter();
            if let Some(first) = sources.next() {
                if sources.next().is_some() {
                    return Err(self.gap("delete_from_list", self.offset()));
                }
                match first {
                    Expression::Table(reference) => node.using.push(*reference),
                    _ => return Err(self.gap("delete_from_source", self.offset())),
                }
            }
        }
        if self.eat_kw("WHERE") {
            if self.kw("CURRENT") && self.kw_at(1, "OF") {
                return Err(self.gap("current_of", self.offset()));
            }
            node.where_clause = Some(Where {
                this: self.condition()?,
            });
        }
        if self.kw("OPTION") {
            return Err(self.gap("query_option", self.offset()));
        }
        Ok(Expression::Delete(Box::new(node)))
    }

    /// `MERGE [INTO] target [[AS] alias] USING source ON condition WHEN ... ;`.
    pub(crate) fn merge_statement(&mut self) -> Parsing<Expression> {
        self.expect_kw("MERGE")?;
        if self.kw("TOP") {
            return Err(self.gap("dml_top", self.offset()));
        }
        self.eat_kw("INTO");
        let mut target: TableRef = self.dml_target(&MERGE_TARGET_REFUSED_HINTS)?;
        let explicit: bool = self.kw("AS");
        if !self.kw("USING") {
            target.alias = self.table_alias()?;
            target.alias_explicit_as = explicit;
        }
        self.expect_kw("USING")?;
        let (using, joins) = self.single_source()?;
        if !joins.is_empty() {
            return Err(self.gap("merge_using_join", self.offset()));
        }
        self.expect_kw("ON")?;
        let on: Expression = self.condition()?;
        let mut whens: Vec<Expression> = Vec::new();
        while self.eat_kw("WHEN") {
            let matched: bool = !self.eat_kw("NOT");
            self.expect_kw("MATCHED")?;
            let source: Option<Box<Expression>> = match (matched, self.kw("BY")) {
                (false, true) if self.kw_at(1, "TARGET") => {
                    self.at += 2;
                    Some(boolean(false))
                }
                (false, true) if self.kw_at(1, "SOURCE") => {
                    self.at += 2;
                    Some(boolean(true))
                }
                (_, true) => return Err(self.error()),
                _ => None,
            };
            let condition: Option<Box<Expression>> = match self.eat_kw("AND") {
                true => Some(Box::new(self.condition()?)),
                false => None,
            };
            self.expect_kw("THEN")?;
            let inserts: bool = !matched
                && source
                    .as_deref()
                    .is_none_or(|by| matches!(by, Expression::Boolean(boolean) if !boolean.value));
            let then: Expression = match self.word_at(0).as_deref() {
                Some("UPDATE") if !inserts => {
                    self.at += 1;
                    self.expect_kw("SET")?;
                    let assignments: Vec<Expression> = self.comma_list(|parser| {
                        let first: usize = parser.at;
                        let parts: Vec<Identifier> = parser.multipart(4)?;
                        parser.expect_char('=')?;
                        let value: Expression = parser.scalar()?;
                        Ok(parser.binary(first, Expression::Eq, column_from(parts), value))
                    })?;
                    tuple(vec![var("UPDATE"), tuple(assignments)])
                }
                Some("DELETE") if !inserts => {
                    self.at += 1;
                    var("DELETE")
                }
                Some("INSERT") if inserts => {
                    self.at += 1;
                    let mut elements: Vec<Expression> = vec![var("INSERT")];
                    if self.is_char('(') {
                        let columns: Vec<Identifier> = self.parenthesized(Parser::name)?;
                        elements.push(tuple(
                            columns
                                .into_iter()
                                .map(|column| column_from(vec![column]))
                                .collect(),
                        ));
                    }
                    if self.kw("DEFAULT") && self.kw_at(1, "VALUES") {
                        self.at += 2;
                        elements.push(var("DEFAULT VALUES"));
                    } else {
                        self.expect_kw("VALUES")?;
                        elements.push(tuple(self.parenthesized(Parser::scalar)?));
                    }
                    tuple(elements)
                }
                _ => return Err(self.error()),
            };
            whens.push(Expression::When(Box::new(When {
                matched: Some(boolean(matched)),
                source,
                condition,
                then: Box::new(then),
                not_written_as: None,
            })));
        }
        if whens.is_empty() {
            return Err(self.error());
        }
        let returning = self.output_clause(true)?.map(|output| {
            Box::new(Expression::Returning(Box::new(Returning {
                expressions: output.columns,
                into: output.into_table.map(Box::new),
            })))
        });
        if self.kw("OPTION") {
            return Err(self.gap("query_option", self.offset()));
        }
        if !self.is_char(';') {
            return Err(
                self.error_with("A MERGE statement must be terminated by a semi-colon (;).")
            );
        }
        Ok(Expression::Merge(Box::new(Merge {
            no_into: false,
            this: Box::new(Expression::Table(Box::new(target))),
            using: Box::new(using),
            on: Some(Box::new(on)),
            using_cond: None,
            whens: Some(Box::new(Expression::Whens(Box::new(Whens {
                expressions: whens,
            })))),
            with_: None,
            returning,
            returning_aliases: Vec::new(),
            schema_evolution: false,
        })))
    }
}
