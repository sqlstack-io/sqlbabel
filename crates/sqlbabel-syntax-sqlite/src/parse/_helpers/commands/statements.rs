//! `cmd` (parse.y): the choice among the statements, each parsed into a tree.

use sqlbabel_syntax::Expression;
use sqlbabel_syntax::expressions::queries::models::With;

use crate::parse::_helpers::tree::cursor::{Parser, Parsing};
use crate::parse::constants::WITH_STATEMENTS;
use crate::scan::models::TokenKind;

impl Parser<'_> {
    /// One statement, as a tree.
    pub(crate) fn statement(&mut self) -> Parsing<Expression> {
        match self.kind_at(0) {
            Some(TokenKind::Keyword("SELECT" | "VALUES")) => self.select(),
            Some(TokenKind::Keyword("WITH")) => {
                let with: With = self.with_clause()?;
                match self.kind_at(0) {
                    Some(TokenKind::Keyword(keyword)) if WITH_STATEMENTS.contains(&keyword) => {
                        self.dml_statement(Some(with))
                    }
                    _ => self.select_with(Some(with)),
                }
            }
            Some(TokenKind::Keyword("INSERT" | "REPLACE" | "UPDATE" | "DELETE")) => {
                self.dml_statement(None)
            }
            Some(TokenKind::Keyword("CREATE")) => self.create_statement(),
            Some(TokenKind::Keyword("DROP")) if self.kw_at(1, "TRIGGER") => self.drop_trigger(),
            Some(TokenKind::Keyword("DROP")) => self.drop_statement(),
            Some(TokenKind::Keyword("ALTER")) => self.alter_statement(),
            Some(TokenKind::Keyword("BEGIN")) => self.begin_statement(),
            Some(TokenKind::Keyword("COMMIT" | "END")) => self.commit_statement(),
            Some(TokenKind::Keyword("ROLLBACK")) => self.rollback_statement(),
            Some(TokenKind::Keyword("SAVEPOINT" | "RELEASE")) => self.savepoint_statement(),
            Some(TokenKind::Keyword("PRAGMA")) => self.pragma_statement(),
            Some(TokenKind::Keyword("ANALYZE")) => self.analyze_statement(),
            Some(TokenKind::Keyword("ATTACH")) => self.attach_statement(),
            Some(TokenKind::Keyword("DETACH")) => self.detach_statement(),
            Some(TokenKind::Keyword("REINDEX")) => self.reindex_statement(),
            Some(TokenKind::Keyword("VACUUM")) => self.vacuum_statement(),
            Some(TokenKind::Keyword("EXPLAIN")) => self.explain_statement(),
            _ => Err(self.error()),
        }
    }

    /// `INSERT`, `REPLACE`, `UPDATE` or `DELETE`, after its `WITH` clause, if it has one.
    fn dml_statement(&mut self, with: Option<With>) -> Parsing<Expression> {
        match self.kind_at(0) {
            Some(TokenKind::Keyword("UPDATE")) => self.update_statement(with),
            Some(TokenKind::Keyword("DELETE")) => self.delete_statement(with),
            _ => self.insert_statement(with),
        }
    }
}
