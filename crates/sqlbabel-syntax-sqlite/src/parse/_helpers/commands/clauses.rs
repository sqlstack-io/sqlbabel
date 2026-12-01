//! The rules several statements share (parse.y): names, `IF [NOT] EXISTS`, conflict clauses, `RETURNING`.

use sqlbabel_syntax::Expression;
use sqlbabel_syntax::expressions::names::models::{Identifier, TableRef};

use crate::parse::_helpers::tree::cursor::{Parser, Parsing, is_nm};
use crate::parse::_helpers::tree::nodes::table;
use crate::parse::constants::{QUALIFIED_IN_TRIGGER, RESOLVE_TYPES, RETURNING_IN_TRIGGER};
use crate::scan::models::TokenKind;

impl Parser<'_> {
    /// `ifnotexists`: `IF NOT EXISTS`, when written.
    pub(crate) fn if_not_exists(&mut self) -> Parsing<bool> {
        if !self.eat_kw("IF") {
            return Ok(false);
        }
        self.expect_kw("NOT")?;
        self.expect_kw("EXISTS")?;
        Ok(true)
    }

    /// `ifexists`: `IF EXISTS`, when written.
    pub(crate) fn if_exists(&mut self) -> Parsing<bool> {
        if !self.eat_kw("IF") {
            return Ok(false);
        }
        self.expect_kw("EXISTS")?;
        Ok(true)
    }

    /// `nm dbnm` or `fullname`: a name, with the schema it is in when written.
    pub(crate) fn full_name(&mut self) -> Parsing<Vec<Identifier>> {
        let mut name: Vec<Identifier> = vec![self.name(is_nm)?];
        if self.eat_op("DOT") {
            name.push(self.name(is_nm)?);
        }
        Ok(name)
    }

    /// `xfullname`: `fullname [AS nm]`, the alias on the table; in a trigger program, `trnm`, which
    /// takes no alias and refuses a schema.
    pub(crate) fn aliased_full_name(&mut self) -> Parsing<TableRef> {
        if self.in_trigger {
            let name: Vec<Identifier> = self.full_name()?;
            if name.len() > 1 {
                self.defer(self.error_with(QUALIFIED_IN_TRIGGER, self.offset(), true));
            }
            return Ok(table(name));
        }
        let mut relation: TableRef = table(self.full_name()?);
        if self.eat_kw("AS") {
            relation.alias = Some(self.name(is_nm)?);
            relation.alias_explicit_as = true;
        }
        Ok(relation)
    }

    /// `resolvetype`: `ROLLBACK`, `ABORT`, `FAIL`, `IGNORE` or `REPLACE`, upper case.
    pub(crate) fn resolve_type(&mut self) -> Parsing<String> {
        match self.kind_at(0) {
            Some(TokenKind::Keyword(word)) if RESOLVE_TYPES.contains(&word) => {
                self.at += 1;
                Ok(word.to_owned())
            }
            _ => Err(self.error()),
        }
    }

    /// `onconf`: `ON CONFLICT resolvetype`, when written.
    pub(crate) fn on_conflict_clause(&mut self) -> Parsing<Option<String>> {
        if !self.eat_kw("ON") {
            return Ok(None);
        }
        self.expect_kw("CONFLICT")?;
        self.resolve_type().map(Some)
    }

    /// `orconf`: `OR resolvetype`, when written.
    pub(crate) fn or_conflict(&mut self) -> Parsing<Option<String>> {
        match self.eat_kw("OR") {
            true => self.resolve_type().map(Some),
            false => Ok(None),
        }
    }

    /// `eidlist_opt`: `( eidlist )`, names refusing a `COLLATE` or sort order, when written.
    pub(crate) fn name_list(&mut self) -> Parsing<Vec<Identifier>> {
        if !self.eat_op("LP") {
            return Ok(Vec::new());
        }
        let names: Vec<Identifier> = self.comma_list(|parser| parser.column_name())?;
        self.expect_op("RP")?;
        Ok(names)
    }

    /// `idlist`: `nm, ...`, in parentheses.
    pub(crate) fn id_list(&mut self) -> Parsing<Vec<Identifier>> {
        self.expect_op("LP")?;
        let names: Vec<Identifier> = self.comma_list(|parser| parser.name(is_nm))?;
        self.expect_op("RP")?;
        Ok(names)
    }

    /// `RETURNING selcollist`, when written.
    pub(crate) fn returning(&mut self) -> Parsing<Vec<Expression>> {
        if !self.eat_kw("RETURNING") {
            return Ok(Vec::new());
        }
        let items: Vec<Expression> = self.comma_list(|parser| parser.result_column())?;
        if self.in_trigger {
            self.defer(self.error_with(RETURNING_IN_TRIGGER, self.offset(), true));
        }
        Ok(items)
    }
}
