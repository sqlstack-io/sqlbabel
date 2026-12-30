//! `PreparableStmt` (gram.y): queries, `INSERT`, `UPDATE`, `DELETE` and `MERGE`.

use sqlbabel_syntax::Expression;
use sqlbabel_syntax::expressions::names::models::{Identifier, TableRef};
use sqlbabel_syntax::expressions::operators::models::{OnConflict, Returning};
use sqlbabel_syntax::expressions::queries::models::{From, Join, Where, With};
use sqlbabel_syntax::expressions::statements::models::{Merge, Var, When, Whens};

use crate::parse::_helpers::commands::routines::var;
use crate::parse::_helpers::commands::tables::{clause, name_value};
use crate::parse::_helpers::tree::cursor::{Parser, Parsing, is_col_id};
use crate::parse::_helpers::tree::nodes::{
    boolean, delete, insert, joined_table, keyword_call, ordered, tuple, update,
};
use crate::parse::_helpers::values::expressions::binary_node;
use crate::parse::constants::ROW_CONSTRUCTOR;
use crate::scan::models::TokenKind;

/// A `set_clause_list` as pairs, or as the whole list of `(targets, source)` assignments.
type SetClauses = (Vec<(Identifier, Expression)>, Vec<Expression>);

/// One assignment of `set_clause_list`, as `(targets, source)`.
fn assignment(targets: Vec<Expression>, source: Expression) -> Expression {
    tuple(vec![tuple(targets), source])
}

/// The column a target names, when it has no subfield or subscript.
fn plain_column(target: &Expression) -> Option<Identifier> {
    match target {
        Expression::Identifier(name) => Some(name.clone()),
        _ => None,
    }
}

/// The `count` items of a row `(a, b)` or `ROW(a, b)`, which `SET (x, y) = …` splits.
fn row_items(value: &Expression, count: usize) -> Option<Vec<Expression>> {
    match value {
        Expression::Tuple(row) if row.expressions.len() == count => Some(row.expressions.clone()),
        Expression::Function(call)
            if call.args.len() == count && call.name == ROW_CONSTRUCTOR && !call.quoted =>
        {
            Some(call.args.clone())
        }
        _ => None,
    }
}

impl Parser<'_> {
    /// `[WITH ...] SELECT | INSERT | UPDATE | DELETE | MERGE`.
    pub(crate) fn preparable_statement(&mut self) -> Parsing<Expression> {
        self.deeper(|parser| {
            let first: usize = parser.at;
            let with: Option<With> = match parser.kw("with") {
                true => Some(parser.with_clause()?),
                false => None,
            };
            match parser.keyword_at(0) {
                Some("insert") => parser.insert_statement(with),
                Some("update") => parser.update_statement(with),
                Some("delete") => parser.delete_statement(with),
                Some("merge") => parser.merge_statement(with),
                _ => {
                    let body: Expression = parser.set_expression(0)?;
                    let query: Expression = parser.select_options(body, with)?;
                    Ok(parser.respanned(first, query))
                }
            }
        })
    }

    /// Skips to the `;` or `)` ending the statement at this depth; a scanner fault stops it.
    pub(crate) fn skip_statement_rest(&mut self) -> Parsing<()> {
        let mut depth: usize = 0;
        while let Some(token) = self.peek() {
            match token.kind {
                TokenKind::Fault(_) => return Err(self.error()),
                TokenKind::Char(';') if depth == 0 => return Ok(()),
                TokenKind::Char(')') if depth == 0 => return Ok(()),
                TokenKind::Char('(') => depth += 1,
                TokenKind::Char(')') => depth -= 1,
                _ => {}
            }
            self.at += 1;
        }
        Ok(())
    }

    /// `RETURNING [WITH (...)] target_list`, when present, as its aliases and its targets.
    fn returning(&mut self) -> Parsing<(Vec<Expression>, Vec<Expression>)> {
        if !self.eat_kw("returning") {
            return Ok((Vec::new(), Vec::new()));
        }
        let mut aliases: Vec<Expression> = Vec::new();
        if self.kw("with") && self.char_at(1, '(') {
            self.at += 1;
            aliases = self.parenthesized(|parser| {
                let which: &str = match parser.keyword_at(0) {
                    Some("old") => "OLD",
                    Some("new") => "NEW",
                    _ => return Err(parser.error()),
                };
                parser.at += 1;
                parser.expect_kw("as")?;
                let name: Identifier = parser.name(is_col_id)?;
                Ok(tuple(vec![var(which), Expression::Identifier(name)]))
            })?;
        }
        Ok((aliases, self.comma_list(|parser| parser.target())?))
    }

    /// `ColId opt_indirection` naming a column to set, with any subfields and subscripts.
    fn set_target(&mut self) -> Parsing<Expression> {
        let name: Identifier = self.name(is_col_id)?;
        self.indirection(Expression::Identifier(name))
    }

    /// The `SET` of `MERGE`: `col = expr` items, or else the `(targets, source)` list.
    fn set_clauses(&mut self) -> Parsing<Vec<Expression>> {
        let (clauses, assignments) = self.set_clause_list(true)?;
        Ok(match assignments.is_empty() {
            true => clauses
                .into_iter()
                .map(|(name, value)| binary_node("=", Expression::Identifier(name), value))
                .collect(),
            false => assignments,
        })
    }

    /// `set_clause_list` as pairs, and as `(targets, source)` items when a `(cols) = source` is no row or `split_rows` is off.
    fn set_clause_list(&mut self, split_rows: bool) -> Parsing<SetClauses> {
        let mut clauses: Vec<(Identifier, Expression)> = Vec::new();
        let mut assignments: Vec<Expression> = Vec::new();
        let mut unsplit: bool = false;
        loop {
            let multiple: bool = self.is_char('(');
            let targets: Vec<Expression> = match multiple {
                true => self.parenthesized(|parser| parser.set_target())?,
                false => vec![self.set_target()?],
            };
            self.expect_char('=')?;
            let value: Expression = self.a_expr()?;
            let pairs: Vec<(Expression, Expression)> = match multiple {
                false => vec![(targets[0].clone(), value.clone())],
                true => match row_items(&value, targets.len()).filter(|_| split_rows) {
                    Some(items) => targets.iter().cloned().zip(items).collect(),
                    None => {
                        unsplit = true;
                        Vec::new()
                    }
                },
            };
            match pairs.is_empty() {
                true => assignments.push(assignment(targets, value)),
                false => {
                    for (target, item) in pairs {
                        assignments.push(assignment(vec![target.clone()], item.clone()));
                        match plain_column(&target) {
                            Some(column) => clauses.push((column, item)),
                            None => unsplit = true,
                        }
                    }
                }
            }
            if !self.eat_char(',') {
                return Ok(match unsplit {
                    true => (Vec::new(), assignments),
                    false => (clauses, Vec::new()),
                });
            }
        }
    }

    /// `WHERE a_expr` or `WHERE CURRENT OF cursor`, when present.
    fn where_or_current(&mut self) -> Parsing<(Option<Where>, Option<Identifier>)> {
        if !self.eat_kw("where") {
            return Ok((None, None));
        }
        if self.kw("current") && self.kw_at(1, "of") {
            self.at += 2;
            return Ok((None, Some(self.name(is_col_id)?)));
        }
        Ok((
            Some(Where {
                this: self.a_expr()?,
            }),
            None,
        ))
    }

    /// `relation_expr_opt_alias`; `SET` after an `UPDATE` target is never its alias.
    fn relation_with_alias(&mut self, update_target: bool) -> Parsing<(TableRef, bool)> {
        let mut relation: TableRef = self.relation()?;
        let explicit: bool = self.eat_kw("as");
        let takes: bool = self.is(is_col_id) && !(update_target && self.kw("set"));
        if explicit || takes {
            relation.alias = Some(self.name(is_col_id)?);
            relation.alias_explicit_as = explicit;
        }
        Ok((relation, explicit))
    }

    fn insert_statement(&mut self, with: Option<With>) -> Parsing<Expression> {
        self.expect_kw("insert")?;
        let keyword_span = self.token_range(self.at - 1);
        self.expect_kw("into")?;
        let name: Vec<Identifier> = self.table_name()?;
        let mut target = insert(crate::parse::_helpers::tree::nodes::table(name), Vec::new());
        target.keyword_span = keyword_span;
        if self.eat_kw("as") {
            target.alias = Some(self.name(is_col_id)?);
            target.alias_explicit_as = true;
        }
        if self.is_char('(') && !self.starts_query_at(1) {
            let targets: Vec<Expression> = self.parenthesized(|parser| parser.set_target())?;
            match targets
                .iter()
                .map(plain_column)
                .collect::<Option<Vec<Identifier>>>()
            {
                Some(columns) => target.columns = columns,
                None => target.column_targets = targets,
            }
        }
        target.overriding = self.overriding()?;
        if target.overriding.is_none() && self.kw("default") && self.kw_at(1, "values") {
            self.at += 2;
            target.default_values = true;
        } else {
            let query: Expression = self.preparable_query()?;
            match query {
                Expression::Values(rows) => {
                    target.values = rows
                        .expressions
                        .into_iter()
                        .map(|row| row.expressions)
                        .collect();
                }
                other => target.query = Some(other),
            }
        }
        if self.kw("on") && self.kw_at(1, "conflict") {
            self.at += 2;
            target.on_conflict = Some(Box::new(self.on_conflict()?));
        }
        (target.returning_aliases, target.returning) = self.returning()?;
        target.with = with;
        Ok(Expression::Insert(Box::new(target)))
    }

    /// The `SelectStmt` of an `INSERT`.
    fn preparable_query(&mut self) -> Parsing<Expression> {
        self.query()
    }

    /// `ON CONFLICT [target] DO NOTHING | DO UPDATE SET ... [WHERE ...]`, after `ON CONFLICT`.
    fn on_conflict(&mut self) -> Parsing<Expression> {
        let mut node: OnConflict = OnConflict {
            do_nothing: false,
            do_update: Vec::new(),
            do_update_assignments: Vec::new(),
            duplicate: None,
            expressions: Vec::new(),
            action: None,
            conflict_keys: None,
            index_predicate: None,
            constraint: None,
            where_: None,
        };
        if self.is_char('(') {
            let keys: Vec<Expression> = self.parenthesized(|parser| parser.index_element())?;
            node.conflict_keys = Some(Box::new(tuple(keys)));
            if self.eat_kw("where") {
                node.index_predicate = Some(Box::new(self.a_expr()?));
            }
        } else if self.kw("on") && self.kw_at(1, "constraint") {
            self.at += 2;
            node.constraint = Some(Box::new(Expression::Identifier(self.name(is_col_id)?)));
        }
        self.expect_kw("do")?;
        if self.eat_kw("nothing") {
            node.do_nothing = true;
        } else {
            self.expect_kw("update")?;
            self.expect_kw("set")?;
            (node.do_update, node.do_update_assignments) = self.set_clause_list(false)?;
            if self.eat_kw("where") {
                node.where_ = Some(Box::new(self.a_expr()?));
            }
        }
        Ok(Expression::OnConflict(Box::new(node)))
    }

    /// `index_elem`: a bare column, a windowless call, or `( a_expr )`, with collation, operator class and order.
    fn index_element(&mut self) -> Parsing<Expression> {
        let this: Expression = match self.is_char('(') {
            true => {
                self.at += 1;
                let inner: Expression = self.a_expr()?;
                self.expect_char(')')?;
                inner
            }
            false
                if self.is(is_col_id)
                    && !self.char_at(1, '(')
                    && !self.char_at(1, '.')
                    && !self.char_at(1, '[') =>
            {
                self.c_expr(crate::parse::_helpers::values::expressions::Flavor::B)?
            }
            false => self.windowless_call()?,
        };
        let mut options: Vec<Expression> = Vec::new();
        if self.eat_kw("collate") {
            let name: Vec<Identifier> = self.qualified_name()?;
            options.push(clause("COLLATE", vec![name_value(&name)]));
        }
        let ordering: bool = self.kw("nulls") && (self.kw_at(1, "first") || self.kw_at(1, "last"));
        if self.is(is_col_id) && !ordering && !self.kw("asc") && !self.kw("desc") {
            let name: Vec<Identifier> = self.qualified_name()?;
            let mut values: Vec<Expression> = vec![name_value(&name)];
            if self.is_char('(') {
                values.push(tuple(self.options(true)?));
            }
            options.push(clause("OPCLASS", values));
        }
        let this: Expression = match options.is_empty() {
            true => this,
            false => keyword_call("INDEX ELEMENT", vec![this], options),
        };
        let desc: bool = self.eat_kw("desc");
        let explicit_asc: bool = !desc && self.eat_kw("asc");
        let nulls_first: Option<bool> = self.nulls_order();
        Ok(Expression::Ordered(Box::new(ordered(
            this,
            desc,
            explicit_asc,
            nulls_first,
        ))))
    }

    fn update_statement(&mut self, with: Option<With>) -> Parsing<Expression> {
        self.expect_kw("update")?;
        let keyword_span = self.token_range(self.at - 1);
        let (relation, _) = self.relation_with_alias(true)?;
        let mut node = update(relation);
        node.keyword_span = keyword_span;
        self.expect_kw("set")?;
        let (pairs, assignments) = self.set_clause_list(true)?;
        node.set = pairs.into_iter().map(Into::into).collect();
        node.assignments = assignments;
        if self.eat_kw("from") {
            let (items, joins, comma_spans) = self.parse_from_list()?;
            node.from_clause = Some(From {
                keyword_span: Default::default(),
                comma_spans,
                expressions: items,
                trailing_comma: false,
            });
            node.from_joins = joins;
        }
        (node.where_clause, node.current_of) = self.where_or_current()?;
        (node.returning_aliases, node.returning) = self.returning()?;
        node.with = with;
        Ok(Expression::Update(Box::new(node)))
    }

    fn delete_statement(&mut self, with: Option<With>) -> Parsing<Expression> {
        self.expect_kw("delete")?;
        let keyword_span = self.token_range(self.at - 1);
        self.expect_kw("from")?;
        let (mut relation, explicit) = self.relation_with_alias(false)?;
        let alias: Option<Identifier> = relation.alias.take();
        relation.alias_explicit_as = false;
        let mut node = delete(relation);
        node.keyword_span = keyword_span;
        node.alias = alias;
        node.alias_explicit_as = explicit;
        if self.eat_kw("using") {
            let (items, joins, _) = self.parse_from_list()?;
            let tables: Option<Vec<TableRef>> = match joins.is_empty() {
                true => items
                    .iter()
                    .map(|item| match item {
                        Expression::Table(relation) => Some((**relation).clone()),
                        _ => None,
                    })
                    .collect(),
                false => None,
            };
            match tables {
                Some(tables) => node.using = tables,
                None => {
                    node.using_items = items;
                    node.using_joins = joins;
                }
            }
        }
        (node.where_clause, node.current_of) = self.where_or_current()?;
        (node.returning_aliases, node.returning) = self.returning()?;
        node.with = with;
        Ok(Expression::Delete(Box::new(node)))
    }

    /// `MERGE INTO target [alias] USING table_ref ON condition merge_when_clause... [RETURNING]`.
    fn merge_statement(&mut self, with: Option<With>) -> Parsing<Expression> {
        self.expect_kw("merge")?;
        self.expect_kw("into")?;
        let (target, _) = self.relation_with_alias(false)?;
        self.expect_kw("using")?;
        let mut source: Expression = self.table_ref()?;
        let joins: Vec<Join> = self.joins()?;
        if !joins.is_empty() {
            source = joined_table(source, joins, None);
        }
        self.expect_kw("on")?;
        let on: Expression = self.a_expr()?;
        let mut whens: Vec<Expression> = vec![self.merge_when()?];
        while self.kw("when") {
            whens.push(self.merge_when()?);
        }
        let (returning_aliases, returning) = self.returning()?;
        Ok(Expression::Merge(Box::new(Merge {
            no_into: false,
            this: Box::new(Expression::Table(Box::new(target))),
            using: Box::new(source),
            on: Some(Box::new(on)),
            using_cond: None,
            whens: Some(Box::new(Expression::Whens(Box::new(Whens {
                expressions: whens,
            })))),
            with_: with.map(|with| Box::new(Expression::With(Box::new(with)))),
            returning: match returning.is_empty() {
                true => None,
                false => Some(Box::new(Expression::Returning(Box::new(Returning {
                    expressions: returning,
                    into: None,
                })))),
            },
            returning_aliases,
            schema_evolution: false,
        })))
    }

    /// `merge_when_clause`: `WHEN [NOT] MATCHED [BY SOURCE|TARGET] [AND condition] THEN action`.
    fn merge_when(&mut self) -> Parsing<Expression> {
        self.expect_kw("when")?;
        let not: bool = self.eat_kw("not");
        self.expect_kw("matched")?;
        let mut by_source: bool = false;
        if not && self.eat_kw("by") {
            by_source = match self.keyword_at(0) {
                Some("source") => true,
                Some("target") => false,
                _ => return Err(self.error()),
            };
            self.at += 1;
        }
        let condition: Option<Box<Expression>> = match self.eat_kw("and") {
            true => Some(Box::new(self.a_expr()?)),
            false => None,
        };
        self.expect_kw("then")?;
        let matched: bool = !not || by_source;
        let then: Expression = self.merge_action(matched)?;
        Ok(Expression::When(Box::new(When {
            matched: Some(Box::new(boolean(!not))),
            source: by_source.then(|| Box::new(boolean(true))),
            condition,
            then: Box::new(then),
            not_written_as: None,
        })))
    }

    /// The action after `THEN`, as a verb and its parts; `INSERT` only when not matched.
    fn merge_action(&mut self, matched: bool) -> Parsing<Expression> {
        let verb = |text: &str| {
            Expression::Var(Box::new(Var {
                this: text.to_owned(),
            }))
        };
        if self.kw("do") && self.kw_at(1, "nothing") {
            self.at += 2;
            return Ok(verb("DO NOTHING"));
        }
        match (matched, self.keyword_at(0)) {
            (true, Some("update")) => {
                self.at += 1;
                self.expect_kw("set")?;
                let assignments: Vec<Expression> = self.set_clauses()?;
                Ok(tuple(vec![verb("UPDATE"), tuple(assignments)]))
            }
            (true, Some("delete")) => {
                self.at += 1;
                Ok(verb("DELETE"))
            }
            (false, Some("insert")) => {
                self.at += 1;
                self.merge_insert()
                    .map(|parts| tuple(std::iter::once(verb("INSERT")).chain(parts).collect()))
            }
            _ => Err(self.error()),
        }
    }

    /// `OVERRIDING USER VALUE` or `OVERRIDING SYSTEM VALUE`, when present, as "USER" or "SYSTEM".
    fn overriding(&mut self) -> Parsing<Option<String>> {
        if !self.eat_kw("overriding") {
            return Ok(None);
        }
        let kind: &str = match self.keyword_at(0) {
            Some("user") => "USER",
            Some("system") => "SYSTEM",
            _ => return Err(self.error()),
        };
        self.at += 1;
        self.expect_kw("value")?;
        Ok(Some(kind.to_owned()))
    }

    /// `merge_insert` after `INSERT`, as its column and value tuples or `DEFAULT VALUES`.
    fn merge_insert(&mut self) -> Parsing<Vec<Expression>> {
        if self.kw("default") && self.kw_at(1, "values") {
            self.at += 2;
            return Ok(vec![Expression::Var(Box::new(Var {
                this: "DEFAULT VALUES".to_owned(),
            }))]);
        }
        let mut parts: Vec<Expression> = Vec::new();
        if self.is_char('(') {
            parts.push(tuple(self.parenthesized(|parser| parser.set_target())?));
        }
        if let Some(overriding) = self.overriding()? {
            parts.push(tuple(vec![var("OVERRIDING"), var(&overriding)]));
        }
        self.expect_kw("values")?;
        self.expect_char('(')?;
        parts.push(tuple(self.expr_list()?));
        self.expect_char(')')?;
        Ok(parts)
    }
}
