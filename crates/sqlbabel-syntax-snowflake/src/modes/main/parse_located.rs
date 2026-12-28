//! `parse_located`: strict Snowflake statements with written calls and opaque statement ranges.

use sqlbabel_syntax::{CallMode, Dialect, Expression, ExpressionWalk, Gap, ParseOptions, Parsed};

use crate::modes::_helpers::statements::statement_ranges;
use crate::modes::errors::StrictFailure;
use crate::parser::main::strict_statements::strict_statements;

/// Read Snowflake SQL, retaining the byte range of any statement with opaque syntax.
pub fn parse_located(sql: &str, options: &ParseOptions) -> Result<Parsed, StrictFailure> {
    let (statements, tokens) =
        strict_statements(sql, Dialect::Snowflake, options, CallMode::AsWrittenLocated)?;
    let ranges = statement_ranges(&tokens);
    let mut gaps: Vec<Gap> = Vec::new();
    for (index, statement) in statements.iter().enumerate() {
        if statement.contains(|node| matches!(node, Expression::Command(_) | Expression::Raw(_))) {
            let (start, end) = if ranges.len() == statements.len() {
                ranges[index]
            } else {
                (0, sql.len())
            };
            gaps.push(Gap {
                construct: "opaque_statement",
                start,
                end,
            });
        }
    }
    Ok(Parsed {
        statements,
        gaps,
        ranges: Vec::new(),
    })
}
