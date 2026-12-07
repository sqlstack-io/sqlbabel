//! `sql_statement` (googlesql.tm): the statements this parser builds, and the rest.

use sqlbabel_syntax::Expression;
use sqlbabel_syntax::expressions::names::models::Null;
use sqlbabel_syntax::expressions::queries::models::With;

use crate::parse::_helpers::commands::alters::clause;
use crate::parse::_helpers::commands::scripting::{CONTROL_WORDS, top_level};
use crate::parse::_helpers::tree::cursor::{Parser, Parsing};
use crate::parse::constants::{STATEMENT_STARTS, STATEMENT_STARTS_MORE, SUBPIPELINE};

impl Parser<'_> {
    /// One statement.
    pub(crate) fn statement(&mut self) -> Parsing<Expression> {
        self.deeper(|parser| {
            if parser.is_char('(') {
                return parser.query();
            }
            if parser.is_op("|>") {
                let mut chain: Expression = Expression::Null(Null);
                while parser.is_op("|>") {
                    parser.at += 1;
                    chain = parser.deeper(|parser| parser.pipe(chain))?;
                }
                return Ok(clause(SUBPIPELINE, vec![chain]));
            }
            if parser.is(crate::parse::_helpers::tree::cursor::is_identifier)
                && parser.char_at(1, ':')
            {
                return parser.scripting_statement().map(top_level);
            }
            let Some(word) = parser.word_at(0) else {
                return Err(parser.error());
            };
            if parser.begins_block() || CONTROL_WORDS.contains(&word.as_str()) {
                return parser.scripting_statement().map(top_level);
            }
            match word.as_str() {
                "SELECT" | "FROM" | "VALUES" | "TABLE" => parser.query(),
                "WITH" => {
                    let first: usize = parser.at;
                    let with: With = parser.ctes()?;
                    match parser.word_at(0).as_deref() {
                        Some("INSERT") => parser.insert_statement(Some(with)),
                        Some("MERGE") => parser.merge_statement(Some(with)),
                        Some("UPDATE") => parser.update_statement(Some(with)),
                        Some("DELETE") => parser.delete_statement(Some(with)),
                        _ => {
                            let query: Expression = parser.query_rest(Some(with))?;
                            Ok(parser.respanned(first, query))
                        }
                    }
                }
                "INSERT" => parser.insert_statement(None),
                "MERGE" => parser.merge_statement(None),
                "UPDATE" => parser.update_statement(None),
                "DELETE" => parser.delete_statement(None),
                "CREATE" => parser.create_statement(),
                "GRAPH" => {
                    let start: usize = parser.offset();
                    parser.skip_statement_rest()?;
                    parser.gap("graph", start);
                    Ok(Expression::Null(
                        sqlbabel_syntax::expressions::names::models::Null,
                    ))
                }
                "DROP" => parser.drop_statement(),
                "ALTER" => parser.alter_statement(),
                "UNDROP" => parser.undrop_statement(),
                "TRUNCATE" => parser.truncate_statement(),
                "GRANT" => parser.grant_statement(),
                "REVOKE" => parser.revoke_statement(),
                "CALL" => parser.call_statement(),
                "BEGIN" => parser.begin_transaction(),
                "COMMIT" => parser.commit_statement(),
                "ROLLBACK" => parser.rollback_statement(),
                "SET" => parser.set_statement(),
                "DECLARE" => parser.declare_statement(),
                "EXECUTE" => parser.execute_immediate(),
                "ASSERT" => parser.assert_statement(),
                "EXPORT" => parser.export_statement(),
                "LOAD" => parser.load_statement(),
                _ => parser.opaque_statement(),
            }
        })
    }

    /// A statement outside this slice: a gap named by its first word, its text unchecked.
    pub(crate) fn opaque_statement(&mut self) -> Parsing<Expression> {
        let start: usize = self.offset();
        let word: String = self.word_at(0).unwrap_or_default().to_ascii_lowercase();
        let construct: &'static str = match STATEMENT_STARTS
            .iter()
            .chain(STATEMENT_STARTS_MORE.iter())
            .find(|start| **start == word)
        {
            Some(construct) => construct,
            None => return Err(self.error()),
        };
        self.at += 1;
        self.skip_statement_rest()?;
        self.gap(construct, start);
        Ok(Expression::Null(
            sqlbabel_syntax::expressions::names::models::Null,
        ))
    }
}
