//! `ALTER TABLE` (parse.y): renames, `ADD` and `DROP` of a column, and the constraint commands.

use sqlbabel_syntax::Expression;
use sqlbabel_syntax::expressions::columns::models::{
    AlterColumnAction, AlterTable, AlterTableAction, ColumnDef, TableConstraint,
};
use sqlbabel_syntax::expressions::names::models::Identifier;

use crate::parse::_helpers::commands::tables::Building;
use crate::parse::_helpers::tree::cursor::{Parser, Parsing, is_nm};
use crate::parse::_helpers::tree::nodes::{conflict_modifiers, table};

impl Parser<'_> {
    /// `ALTER TABLE fullname` and one of the actions parse.y's `ALTER TABLE` commands take.
    pub(crate) fn alter_statement(&mut self) -> Parsing<Expression> {
        let start: usize = self.offset();
        self.expect_kw("ALTER")?;
        self.expect_kw("TABLE")?;
        let mut node: AlterTable = AlterTable::new(String::new());
        node.name = table(self.full_name()?);
        let action: AlterTableAction = match self.kind_at(0) {
            Some(crate::scan::models::TokenKind::Keyword("RENAME")) => self.alter_rename()?,
            Some(crate::scan::models::TokenKind::Keyword("ADD")) => self.alter_add(start)?,
            Some(crate::scan::models::TokenKind::Keyword("DROP")) => self.alter_drop()?,
            Some(crate::scan::models::TokenKind::Keyword("ALTER")) => self.alter_column(start)?,
            _ => return Err(self.error()),
        };
        node.actions.push(action);
        Ok(Expression::AlterTable(Box::new(node)))
    }

    /// `RENAME TO nm` or `RENAME kwcolumn_opt nm TO nm`.
    fn alter_rename(&mut self) -> Parsing<AlterTableAction> {
        self.expect_kw("RENAME")?;
        if self.eat_kw("TO") {
            let name: Identifier = self.name(is_nm)?;
            return Ok(AlterTableAction::RenameTable(table(vec![name])));
        }
        self.eat_kw("COLUMNKW");
        let old_name: Identifier = self.name(is_nm)?;
        self.expect_kw("TO")?;
        let new_name: Identifier = self.name(is_nm)?;
        Ok(AlterTableAction::RenameColumn {
            old_name,
            new_name,
            if_exists: false,
        })
    }

    /// `ADD kwcolumn_opt nm typetoken carglist`, `ADD CONSTRAINT nm CHECK (...) onconf` or `ADD CHECK (...) onconf`.
    fn alter_add(&mut self, start: usize) -> Parsing<AlterTableAction> {
        self.expect_kw("ADD")?;
        let named: bool = self.eat_kw("CONSTRAINT");
        let name: Option<Identifier> = match named {
            true => Some(self.name(is_nm)?),
            false => None,
        };
        if named || self.kw("CHECK") {
            self.expect_kw("CHECK")?;
            self.expect_op("LP")?;
            let expression: Expression = self.expression()?;
            self.expect_op("RP")?;
            let on_conflict: Option<String> = self.on_conflict_clause()?;
            return Ok(AlterTableAction::AddConstraint(TableConstraint::Check {
                name,
                expression,
                modifiers: conflict_modifiers(on_conflict),
            }));
        }
        let column_keyword: bool = self.eat_kw("COLUMNKW");
        let (column, _): (ColumnDef, Building) =
            self.column_def(Building::new("", false), start)?;
        Ok(AlterTableAction::AddColumn {
            column,
            if_not_exists: false,
            position: None,
            column_keyword,
            keyword: None,
        })
    }

    /// `DROP CONSTRAINT nm` or `DROP kwcolumn_opt nm`.
    fn alter_drop(&mut self) -> Parsing<AlterTableAction> {
        self.expect_kw("DROP")?;
        if self.eat_kw("CONSTRAINT") {
            return Ok(AlterTableAction::DropConstraint {
                name: self.name(is_nm)?,
                if_exists: false,
                restrict: false,
                cascade: false,
            });
        }
        let column_keyword: bool = self.eat_kw("COLUMNKW");
        Ok(AlterTableAction::DropColumn {
            name: self.name(is_nm)?,
            if_exists: false,
            cascade: false,
            column_keyword,
            keyword: None,
        })
    }

    /// `ALTER kwcolumn_opt nm DROP NOT NULL` or `ALTER kwcolumn_opt nm SET NOT NULL onconf`.
    fn alter_column(&mut self, start: usize) -> Parsing<AlterTableAction> {
        self.expect_kw("ALTER")?;
        let column_keyword: bool = self.eat_kw("COLUMNKW");
        let name: Identifier = self.name(is_nm)?;
        let set: bool = self.eat_kw("SET");
        if !set {
            self.expect_kw("DROP")?;
        }
        self.expect_kw("NOT")?;
        self.expect_kw("NULL")?;
        let action: AlterColumnAction = match set {
            true => {
                if self.on_conflict_clause()?.is_some() {
                    self.gap("conflict_clause", start);
                }
                AlterColumnAction::SetNotNull
            }
            false => AlterColumnAction::DropNotNull,
        };
        Ok(AlterTableAction::AlterColumn {
            name,
            field_path: Vec::new(),
            action,
            comment_written: None,
            use_modify_keyword: false,
            column_keyword,
            action_words: None,
            keyword: None,
            not_written_as: None,
        })
    }
}
