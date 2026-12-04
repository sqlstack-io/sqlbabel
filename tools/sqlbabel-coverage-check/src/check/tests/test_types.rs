use std::path::Path;

use crate::check::models::{FormState, LocalVerdict, Reason};

/// A change to a tree where every form verifies, and what the checker must then say.
pub(crate) struct CheckTestCase {
    pub(crate) description: &'static str,
    pub(crate) mutate: fn(&Path),
    /// The current parser.
    pub(crate) parse: fn(&str) -> LocalVerdict,
    /// The parser tree the check runs against; none for an uncommitted parser.
    pub(crate) parser_tree: Option<&'static str>,
    pub(crate) form: &'static str,
    pub(crate) expected_state: FormState,
    /// A reason the form must carry; none when it must carry none.
    pub(crate) expected_reason: Option<Reason>,
    /// A fragment of a reference problem; none when there must be no problem.
    pub(crate) expected_problem: Option<&'static str>,
}

/// Account parameter names with their values.
pub(crate) type Parameters<'a> = Vec<(&'a str, Option<&'a str>)>;

/// A receipt `account_state` fragment and the account state each case must then carry.
pub(crate) struct AccountStateTestCase {
    pub(crate) description: &'static str,
    /// Inserted after the first receipt's `phase_basis`, the receipt of `select-17`.
    pub(crate) account_state: &'static str,
    /// Each case id with its parameter names and values, in case-id order.
    pub(crate) expected_cases: Vec<(&'static str, Parameters<'static>)>,
}

/// Receipts on a case id no form cites, and the receipt verdicts the checker must then give.
pub(crate) struct ReceiptCheckTestCase {
    pub(crate) description: &'static str,
    pub(crate) mutate: fn(&Path),
    pub(crate) parse: fn(&str) -> LocalVerdict,
    pub(crate) expected_contradictions: Vec<&'static str>,
    pub(crate) expected_unjudged: Vec<&'static str>,
}

/// Receipts of one case as (phase, engine release) at a 2026.45 pin, and what its result must then be.
pub(crate) struct EngineReleaseTestCase {
    pub(crate) description: &'static str,
    pub(crate) receipts: &'static [(&'static str, &'static str)],
    /// The phase as its Debug name; none when no phase counts.
    pub(crate) expected_phase: Option<&'static str>,
    pub(crate) expected_reason: Option<Reason>,
    /// The engine floor, `YEAR.N`, when the dialect sets one.
    pub(crate) floor: Option<&'static str>,
    /// What the note names: releases above the pin, below the floor, and the release a phase changed in.
    pub(crate) expected_note: (
        &'static [&'static str],
        &'static [&'static str],
        Option<&'static str>,
    ),
}

/// An approval's `resolves`, and the problem `validate` must then report.
pub(crate) struct ValidateTestCase {
    pub(crate) description: &'static str,
    /// The review the approval names as resolved.
    pub(crate) resolved: &'static str,
    /// A fragment of the problem; none when there must be no problem.
    pub(crate) expected_problem: Option<&'static str>,
}

/// What the checker says about orphaned refusals and adopted rows: problems, then receipt ids.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct AdoptedOutcome {
    pub(crate) problems: Vec<String>,
    pub(crate) orphaned: Vec<String>,
    pub(crate) contradicted: Vec<String>,
    pub(crate) unjudged: Vec<String>,
}

/// Adopted rows and receipts added to the verified tree, and what the checker must then say.
pub(crate) struct AdoptedTestCase {
    pub(crate) description: &'static str,
    pub(crate) mutate: fn(&Path),
    pub(crate) parse: fn(&str) -> LocalVerdict,
    pub(crate) expected_outcome: AdoptedOutcome,
}

/// A tree whose `sf.query.select.top` has an obligation no case cites, and what the form must then be.
pub(crate) struct MissingCaseTestCase {
    pub(crate) description: &'static str,
    pub(crate) mutate: fn(&Path),
    pub(crate) expected_reasons: Vec<Reason>,
    pub(crate) expected_satisfied: usize,
}

/// A case's expectation, its receipt's phase and the local verdict, and the case's result.
pub(crate) struct RawParserTestCase {
    pub(crate) description: &'static str,
    pub(crate) expect: &'static str,
    pub(crate) phase: &'static str,
    pub(crate) local: LocalVerdict,
    pub(crate) expected_reason: Option<Reason>,
}
