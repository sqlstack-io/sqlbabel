//! `check_sqlserver_source`: check Transact-SQL syntax without applying semantic rules.

use sqlbabel_diagnostics::diagnostics::main::diagnose::diagnose;
use sqlbabel_diagnostics::diagnostics::models::Diagnostic;
use sqlbabel_diagnostics::refusals::main::refuse_unparsed::refuse_unparsed;
use sqlbabel_parse::parse_native;
use sqlbabel_syntax::Dialect;
use sqlbabel_syntax::tokens::errors::ParseFailure;
use sqlbabel_syntax::tokens::models::SourceLines;

/// Report the first parse failure or the point where the parser stopped reading the batch.
pub(crate) fn check_sqlserver_source(sql: &str) -> Result<Vec<Diagnostic>, String> {
    let lines = SourceLines::new(sql);
    let failure = match parse_native(sql, Dialect::SqlServer) {
        Err(failure) => failure,
        Ok(parsed) => {
            if parsed.statements.is_empty() {
                return Err("the input holds no SQL statement".to_owned());
            }
            let Some(gap) = parsed.gaps.first() else {
                return Ok(Vec::new());
            };
            let character_offset = sql
                .char_indices()
                .take_while(|(offset, _)| *offset < gap.start)
                .count();
            ParseFailure {
                message: format!(
                    "SQLBabel cannot check this SQL Server syntax: {}",
                    gap.construct
                ),
                location: Some(lines.location(character_offset, character_offset)),
            }
        }
    };
    Ok(diagnose(&[refuse_unparsed(&failure, &lines)], sql))
}
