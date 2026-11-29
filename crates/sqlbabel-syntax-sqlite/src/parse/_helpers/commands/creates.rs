//! `CREATE INDEX` and `CREATE VIEW` (parse.y), and the choice among the `CREATE` statements.

use sqlbabel_syntax::Expression;
use sqlbabel_syntax::expressions::names::models::Identifier;
use sqlbabel_syntax::expressions::queries::models::Ordered;
use sqlbabel_syntax::expressions::schema_objects::models::{CreateView, ViewColumn};
use sqlbabel_syntax::expressions::tables::models::{CreateIndex, IndexColumn, IndexKeyPart};

use crate::parse::_helpers::tree::cursor::{Parser, Parsing, is_nm};
use crate::parse::_helpers::tree::nodes::table;
use crate::parse::constants::TEMP_SPELLING;
use crate::scan::models::{Token, TokenKind};

/// A `sortlist` as an index's keys: plain columns when every key is one, else expression keys.
pub(crate) fn index_keys(keys: Vec<Ordered>) -> (Vec<IndexColumn>, Vec<IndexKeyPart>) {
    let plain: bool = keys
        .iter()
        .all(|key| matches!(&key.this, Expression::Column(column) if column.table.is_none()));
    let mut columns: Vec<IndexColumn> = Vec::new();
    let mut parts: Vec<IndexKeyPart> = Vec::new();
    for key in keys {
        match (key.this, plain) {
            (Expression::Column(column), true) => columns.push(IndexColumn {
                column: column.name,
                desc: key.desc,
                asc: key.explicit_asc,
                nulls_first: key.nulls_first,
                opclass: None,
            }),
            (this, _) => parts.push(IndexKeyPart {
                expression: Box::new(this),
                prefix_length: None,
                desc: key.desc,
                asc: key.explicit_asc,
                nulls_first: key.nulls_first,
                opclass: None,
            }),
        }
    }
    (columns, parts)
}

impl Parser<'_> {
    /// `createkw`, then a table, view, index, trigger or virtual table; a trigger or virtual table is a gap.
    pub(crate) fn create_statement(&mut self, start: usize) -> Parsing<Expression> {
        let temporary: Option<Token> = match self.kw_at(1, "TEMP") {
            true => self.peek_at(1).cloned(),
            false => None,
        };
        let kind_at: usize = 1 + usize::from(temporary.is_some());
        match self.kind_at(kind_at) {
            Some(TokenKind::Keyword("TABLE")) => self.create_table(temporary),
            Some(TokenKind::Keyword("VIEW")) => self.create_view(temporary),
            Some(TokenKind::Keyword("TRIGGER")) => self.statement_gap("CREATE", start),
            Some(TokenKind::Keyword("VIRTUAL")) if temporary.is_none() => {
                self.statement_gap("CREATE", start)
            }
            _ if temporary.is_none() => self.create_index(),
            _ => {
                self.at += kind_at;
                Err(self.error())
            }
        }
    }

    /// `temp`: `TEMP` or `TEMPORARY` as the tree spells it, `TEMP` kept when written so.
    pub(crate) fn temporary_spelling(&self, temporary: &Option<Token>) -> Option<String> {
        temporary
            .as_ref()
            .filter(|token| token.value.eq_ignore_ascii_case(TEMP_SPELLING))
            .map(|_| TEMP_SPELLING.to_owned())
    }

    /// `createkw temp VIEW ifnotexists nm dbnm eidlist_opt AS select`.
    fn create_view(&mut self, temporary: Option<Token>) -> Parsing<Expression> {
        let first: usize = self.at;
        self.at += 2 + usize::from(temporary.is_some());
        let if_not_exists: bool = self.if_not_exists()?;
        let name = table(self.full_name()?);
        let columns: Vec<Identifier> = self.name_list()?;
        self.expect_kw("AS")?;
        let query: Expression = self.select()?;
        let parameters: bool = self.tokens[first..self.at]
            .iter()
            .any(|token| token.kind == TokenKind::Variable);
        match parameters {
            true => self.halt(),
            false => self.start_table(temporary.is_some(), &name),
        }
        let mut node: CreateView = CreateView::new(String::new(), query);
        node.temporary_spelling = self.temporary_spelling(&temporary);
        node.name = name;
        node.columns = columns
            .into_iter()
            .map(|name| {
                let mut column: ViewColumn = ViewColumn::new(String::new());
                column.name = name;
                column
            })
            .collect();
        node.temporary = temporary.is_some();
        node.if_not_exists = if_not_exists;
        Ok(Expression::CreateView(Box::new(node)))
    }

    /// `createkw uniqueflag INDEX ifnotexists nm dbnm ON nm LP sortlist RP where_opt`.
    fn create_index(&mut self) -> Parsing<Expression> {
        let start: usize = self.offset();
        self.expect_kw("CREATE")?;
        let unique: bool = self.eat_kw("UNIQUE");
        self.expect_kw("INDEX")?;
        let if_not_exists: bool = self.if_not_exists()?;
        let mut name: Vec<Identifier> = self.full_name()?;
        if name.len() > 1 {
            self.gap("index_schema", start);
        }
        self.expect_kw("ON")?;
        let target: Identifier = self.name(is_nm)?;
        self.expect_op("LP")?;
        let keys: Vec<Ordered> = self.sort_list()?;
        self.expect_op("RP")?;
        let mut node: CreateIndex = CreateIndex::new(String::new(), String::new());
        if self.eat_kw("WHERE") {
            node.where_clause = Some(Box::new(self.expression()?));
        }
        node.name = name.pop().unwrap_or_else(Identifier::empty);
        node.table = table(vec![target]);
        (node.columns, node.key_parts) = index_keys(keys);
        node.unique = unique;
        node.if_not_exists = if_not_exists;
        Ok(Expression::CreateIndex(Box::new(node)))
    }
}
