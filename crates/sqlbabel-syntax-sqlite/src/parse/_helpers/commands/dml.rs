//! `INSERT`, `REPLACE`, `UPDATE` and `DELETE` (parse.y), with upserts and `RETURNING`.

use sqlbabel_syntax::Expression;
use sqlbabel_syntax::expressions::names::models::{Identifier, TableRef};
use sqlbabel_syntax::expressions::operators::models::OnConflict;
use sqlbabel_syntax::expressions::queries::models::{Ordered, Select, Where, With};
use sqlbabel_syntax::expressions::statements::models::{Delete, Insert, Update};

use crate::parse::_helpers::tree::cursor::{Parser, Parsing, is_nm};
use crate::parse::_helpers::tree::nodes::{binary, clause, delete, insert, tuple, update, var};
use crate::parse::constants::{DO_NOTHING, INDEXED_IN_TRIGGER, MAX_COLUMN, NOT_INDEXED_IN_TRIGGER};

/// An upsert: its first `ON CONFLICT` clause, the clauses after it, and its `RETURNING` items.
type Upserts = (Option<Box<Expression>>, Vec<Expression>, Vec<Expression>);

/// One `setlist` entry: the columns it names and the value they are set to.
struct Assignment {
    columns: Vec<Identifier>,
    vector: bool,
    value: Expression,
}

/// The number of values `value` stands for in a vector assignment, when the parser can tell.
fn vector_size(value: &Expression) -> Option<usize> {
    match value {
        Expression::Paren(node) => vector_size(&node.this),
        Expression::Tuple(node) => Some(node.expressions.len()),
        Expression::Subquery(node) => match &node.this {
            Expression::Select(select)
                if !select
                    .expressions
                    .iter()
                    .any(|item| matches!(item, Expression::Star(_))) =>
            {
                Some(select.expressions.len())
            }
            _ => None,
        },
        _ => Some(1),
    }
}

/// Whether a vector's value is a subquery, whose width SQLite checks only once it codes the statement.
fn vector_select(value: &Expression) -> bool {
    match value {
        Expression::Paren(node) => vector_select(&node.this),
        Expression::Subquery(_) => true,
        _ => false,
    }
}

/// The items of a row value `(a, b)` that `(x, y) = ...` splits into one value per column.
fn row_items(value: &Expression, count: usize) -> Option<Vec<Expression>> {
    match value {
        Expression::Paren(node) => row_items(&node.this, count),
        Expression::Tuple(row) if row.expressions.len() == count => Some(row.expressions.clone()),
        _ => None,
    }
}

/// A `setlist` as the PostgreSQL parser keeps one: `(column, value)` pairs, or else `(targets, source)` tuples.
fn set_clauses(list: Vec<Assignment>) -> (Vec<(Identifier, Expression)>, Vec<Expression>) {
    let mut pairs: Vec<(Identifier, Expression)> = Vec::new();
    let mut assignments: Vec<Expression> = Vec::new();
    let mut unsplit: bool = false;
    for entry in list {
        let targets = || -> Vec<Expression> {
            entry
                .columns
                .iter()
                .cloned()
                .map(Expression::Identifier)
                .collect()
        };
        let items: Option<Vec<Expression>> = match entry.vector {
            false => Some(vec![entry.value.clone()]),
            true => row_items(&entry.value, entry.columns.len()),
        };
        match items {
            Some(items) => {
                for (column, item) in entry.columns.iter().zip(items) {
                    assignments.push(tuple(vec![
                        tuple(vec![Expression::Identifier(column.clone())]),
                        item.clone(),
                    ]));
                    pairs.push((column.clone(), item));
                }
            }
            None => {
                unsplit = true;
                assignments.push(tuple(vec![tuple(targets()), entry.value]));
            }
        }
    }
    match unsplit {
        true => (Vec::new(), assignments),
        false => (pairs, Vec::new()),
    }
}

impl Parser<'_> {
    /// `with insert_cmd INTO xfullname idlist_opt select upsert`, or `... DEFAULT VALUES returning`.
    pub(crate) fn insert_statement(&mut self, with: Option<With>) -> Parsing<Expression> {
        let keyword_span = self.token_range(self.at);
        let replace: bool = self.eat_kw("REPLACE");
        let conflict_action: Option<String> = match replace {
            true => None,
            false => {
                self.expect_kw("INSERT")?;
                self.or_conflict()?
            }
        };
        self.expect_kw("INTO")?;
        let mut target: TableRef = self.aliased_full_name()?;
        let alias: Option<Identifier> = target.alias.take();
        target.alias_explicit_as = false;
        let mut node: Insert = insert(target);
        node.keyword_span = keyword_span;
        node.alias_explicit_as = alias.is_some();
        node.alias = alias;
        node.is_replace = replace;
        node.conflict_action = conflict_action;
        if self.op("LP") {
            node.columns = self.id_list()?;
        }
        if self.kw("DEFAULT") && !self.in_trigger {
            self.at += 1;
            self.expect_kw("VALUES")?;
            node.default_values = true;
            node.returning = self.returning()?;
        } else {
            match self.select()? {
                Expression::Values(rows) => {
                    node.values = rows
                        .expressions
                        .into_iter()
                        .map(|row| row.expressions)
                        .collect();
                }
                query => node.query = Some(query),
            }
            (node.on_conflict, node.on_conflict_chain, node.returning) = self.upsert()?;
        }
        node.with = with;
        Ok(Expression::Insert(Box::new(node)))
    }

    /// `upsert`: `ON CONFLICT` clauses, each with its target and action, then `returning`.
    fn upsert(&mut self) -> Parsing<Upserts> {
        let mut on_conflict: Option<Box<Expression>> = None;
        let mut chain: Vec<Expression> = Vec::new();
        while self.kw("ON") {
            self.at += 1;
            self.expect_kw("CONFLICT")?;
            let mut node: OnConflict = OnConflict {
                duplicate: None,
                expressions: Vec::new(),
                action: None,
                conflict_keys: None,
                index_predicate: None,
                constraint: None,
                where_: None,
            };
            let targeted: bool = self.eat_op("LP");
            if targeted {
                let keys: Vec<Expression> = self
                    .sort_list()?
                    .into_iter()
                    .map(|key: Ordered| Expression::Ordered(Box::new(key)))
                    .collect();
                self.expect_op("RP")?;
                node.conflict_keys = Some(Box::new(tuple(keys)));
                if self.eat_kw("WHERE") {
                    node.index_predicate = Some(Box::new(self.expression()?));
                }
            }
            self.expect_kw("DO")?;
            if self.eat_kw("NOTHING") {
                node.action = Some(Box::new(Expression::Identifier(Identifier::new(
                    DO_NOTHING,
                ))));
            } else {
                self.expect_kw("UPDATE")?;
                self.expect_kw("SET")?;
                let (pairs, assignments) = set_clauses(self.set_list()?);
                let actions: Vec<Expression> = match assignments.is_empty() {
                    true => pairs
                        .into_iter()
                        .map(|(column, value)| {
                            binary(Expression::Eq, Expression::Identifier(column), value)
                        })
                        .collect(),
                    false => assignments,
                };
                node.action = Some(Box::new(tuple(actions)));
                if self.eat_kw("WHERE") {
                    node.where_ = Some(Box::new(self.expression()?));
                }
            }
            let clause: Expression = Expression::OnConflict(Box::new(node));
            match on_conflict {
                None => on_conflict = Some(Box::new(clause)),
                Some(_) => chain.push(clause),
            }
            if !targeted {
                break;
            }
        }
        let returning: Vec<Expression> = self.returning()?;
        Ok((on_conflict, chain, returning))
    }

    /// `setlist`: `nm = expr` or `( idlist ) = expr`, separated by commas.
    fn set_list(&mut self) -> Parsing<Vec<Assignment>> {
        let mut list: Vec<Assignment> = Vec::new();
        let mut terms: usize = 0;
        loop {
            let vector: bool = self.op("LP");
            let columns: Vec<Identifier> = match vector {
                true => self.id_list()?,
                false => vec![self.name(is_nm)?],
            };
            self.expect_op("EQ")?;
            let value_start: usize = self.offset();
            let value: Expression = self.expression()?;
            if vector
                && let Some(size) = vector_size(&value)
                && size != columns.len()
            {
                let message: String = format!("{} columns assigned {size} values", columns.len());
                let error = self.error_with(&message, value_start, true);
                match vector_select(&value) {
                    true => self.late = self.late.take().or(Some(error)),
                    false => self.defer(error),
                }
            }
            terms += columns.len();
            list.push(Assignment {
                columns,
                vector,
                value,
            });
            if !self.eat_op("COMMA") {
                break;
            }
        }
        if terms > MAX_COLUMN {
            self.halt();
        }
        Ok(list)
    }

    /// `indexed_opt`: `INDEXED BY nm` or `NOT INDEXED` as the table's hint; `tridxby` refuses both on a trigger's DML target.
    pub(crate) fn indexed_option(&mut self, dml_target: bool) -> Parsing<Option<Expression>> {
        let (hint, refusal): (Expression, &str) = if self.eat_kw("INDEXED") {
            self.expect_kw("BY")?;
            let index: Identifier = self.name(is_nm)?;
            let hint: Expression = clause("INDEXED BY", vec![Expression::Identifier(index)]);
            (hint, INDEXED_IN_TRIGGER)
        } else if self.eat_kw("NOT") {
            self.expect_kw("INDEXED")?;
            (var("NOT INDEXED"), NOT_INDEXED_IN_TRIGGER)
        } else {
            return Ok(None);
        };
        if dml_target && self.in_trigger {
            self.defer(self.error_with(refusal, self.offset(), true));
        }
        Ok(Some(hint))
    }

    /// `where_opt_ret`: `[WHERE expr] [RETURNING selcollist]`; a trigger program's `where_opt` has no `RETURNING`.
    fn where_returning(&mut self) -> Parsing<(Option<Where>, Vec<Expression>)> {
        let where_clause: Option<Where> = match self.eat_kw("WHERE") {
            true => Some(Where {
                this: self.expression()?,
            }),
            false => None,
        };
        let returning: Vec<Expression> = match self.in_trigger {
            true => Vec::new(),
            false => self.returning()?,
        };
        Ok((where_clause, returning))
    }

    /// `with UPDATE orconf xfullname indexed_opt SET setlist from where_opt_ret`.
    pub(crate) fn update_statement(&mut self, with: Option<With>) -> Parsing<Expression> {
        let keyword_span = self.token_range(self.at);
        self.expect_kw("UPDATE")?;
        let conflict_action: Option<String> = self.or_conflict()?;
        let mut target: TableRef = self.aliased_full_name()?;
        target.hints.extend(self.indexed_option(true)?);
        let mut node: Update = update(target);
        node.keyword_span = keyword_span;
        node.conflict_action = conflict_action;
        self.expect_kw("SET")?;
        (node.set, node.assignments) = set_clauses(self.set_list()?);
        if self.eat_kw("FROM") {
            let keyword_span = self.token_range(self.at - 1);
            let mut holder: Box<Select> = Box::new(Select::new());
            holder = self.select_from(holder)?;
            node.from_clause = holder.from.take().map(|mut from| {
                from.keyword_span = keyword_span;
                from
            });
            node.from_joins = std::mem::take(&mut holder.joins);
        }
        (node.where_clause, node.returning) = self.where_returning()?;
        node.with = with;
        Ok(Expression::Update(Box::new(node)))
    }

    /// `with DELETE FROM xfullname indexed_opt where_opt_ret`.
    pub(crate) fn delete_statement(&mut self, with: Option<With>) -> Parsing<Expression> {
        let keyword_span = self.token_range(self.at);
        self.expect_kw("DELETE")?;
        self.expect_kw("FROM")?;
        let mut target: TableRef = self.aliased_full_name()?;
        target.hints.extend(self.indexed_option(true)?);
        let alias: Option<Identifier> = target.alias.take();
        target.alias_explicit_as = false;
        let mut node: Delete = delete(target);
        node.keyword_span = keyword_span;
        node.alias_explicit_as = alias.is_some();
        node.alias = alias;
        (node.where_clause, node.returning) = self.where_returning()?;
        node.with = with;
        Ok(Expression::Delete(Box::new(node)))
    }
}
