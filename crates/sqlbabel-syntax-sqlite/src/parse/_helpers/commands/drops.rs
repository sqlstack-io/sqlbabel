//! `DROP TABLE`, `DROP INDEX` and `DROP VIEW` (parse.y).

use sqlbabel_syntax::Expression;
use sqlbabel_syntax::expressions::schema_objects::models::DropView;
use sqlbabel_syntax::expressions::tables::models::{DropIndex, DropTable};

use crate::parse::_helpers::tree::cursor::{Parser, Parsing};
use crate::parse::_helpers::tree::nodes::table;

impl Parser<'_> {
    /// `DROP TABLE ifexists fullname`, `DROP INDEX ifexists fullname` or `DROP VIEW ifexists fullname`.
    pub(crate) fn drop_statement(&mut self) -> Parsing<Expression> {
        self.expect_kw("DROP")?;
        let kind: &str = match self.kind_at(0) {
            Some(crate::scan::models::TokenKind::Keyword(word @ ("TABLE" | "INDEX" | "VIEW"))) => {
                word
            }
            _ => return Err(self.error()),
        };
        self.at += 1;
        let if_exists: bool = self.if_exists()?;
        let name = table(self.full_name()?);
        Ok(match kind {
            "TABLE" => {
                let mut node: DropTable = DropTable::new(String::new());
                node.names = vec![name];
                node.if_exists = if_exists;
                Expression::DropTable(Box::new(node))
            }
            "INDEX" => Expression::DropIndex(Box::new(DropIndex {
                name,
                table: None,
                if_exists,
                concurrently: false,
            })),
            _ => Expression::DropView(Box::new(DropView {
                name,
                if_exists,
                materialized: false,
            })),
        })
    }
}
