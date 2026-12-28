//! `parse_located`: strict Snowflake statements with written calls and opaque statement ranges.

use sqlbabel_syntax::{CallMode, Dialect, Gap, ParseOptions, Parsed};

use crate::modes::errors::StrictFailure;
use crate::parser::main::strict_statements::strict_statements;

/// Read Snowflake SQL, retaining the byte range of any statement with opaque syntax.
pub fn parse_located(sql: &str, options: &ParseOptions) -> Result<Parsed, StrictFailure> {
    let (statements, opaque) =
        strict_statements(sql, Dialect::Snowflake, options, CallMode::AsWrittenLocated)?;
    let mut chars = sql.char_indices().enumerate();
    let mut byte = |offset| {
        chars
            .find(|(index, _)| *index == offset)
            .map_or(sql.len(), |(_, (at, _))| at)
    };
    let gaps: Vec<Gap> = opaque
        .into_iter()
        .map(|span| Gap {
            construct: "opaque_statement",
            start: byte(span.start),
            end: byte(span.end),
        })
        .collect();
    Ok(Parsed { statements, gaps })
}
