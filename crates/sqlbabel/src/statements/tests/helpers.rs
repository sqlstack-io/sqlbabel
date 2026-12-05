use crate::statements::models::{Outcome, Statement};

/// A statement of `reference` with `outcome`, refused with `code` on `key` when either is given.
pub(crate) fn statement(reference: &str, outcome: Outcome, code: &str, key: &str) -> Statement {
    Statement {
        reference: reference.to_owned(),
        hash: String::new(),
        outcome,
        codes: [code]
            .into_iter()
            .filter(|code| !code.is_empty())
            .map(str::to_owned)
            .collect(),
        refused: [key]
            .into_iter()
            .filter(|key| !key.is_empty())
            .map(str::to_owned)
            .collect(),
        constructs: Vec::new(),
        microsecond_receipt: None,
        effect: None,
        calls: Vec::new(),
        rejection_siblings: Vec::new(),
        setup_constructs: Vec::new(),
        fixture_constructs: Vec::new(),
        column_types: Vec::new(),
        error_sqlstate: None,
    }
}
