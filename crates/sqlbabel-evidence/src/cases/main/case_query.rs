//! `case_query`: a case's own statement, the part of its source SQL every dialect measures.

use crate::cases::models::{CaseDefinition, Spelling};
use crate::constants::{INPUT_RELATION, ORDINAL_COLUMN, VALUE_COLUMN};

/// The case's own statement, without the input fixture: its query as written, or its expression selected from `input` in order.
pub fn case_query(case: &CaseDefinition, spelling: Spelling) -> String {
    let written = match spelling {
        Spelling::Source => case.expression.as_ref().or(case.query.as_ref()),
        Spelling::Canonical => case.canonical.as_ref(),
    };
    match (&case.expression, written) {
        (Some(_), Some(expression)) => format!(
            "SELECT {expression} AS {VALUE_COLUMN} FROM {INPUT_RELATION} ORDER BY {ORDINAL_COLUMN}"
        ),
        (None, Some(query)) => query.clone(),
        (_, None) => String::new(),
    }
}
