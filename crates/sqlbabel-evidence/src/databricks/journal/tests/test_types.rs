use sqlbabel_compare::values::models::CanonicalValue;

pub(crate) struct CellTestCase {
    pub(crate) description: &'static str,
    pub(crate) type_text: &'static str,
    pub(crate) cell: Option<&'static str>,
    pub(crate) expected_value: Option<CanonicalValue>,
}

pub(crate) struct FormatCellTestCase {
    pub(crate) description: &'static str,
    pub(crate) result_format: Option<&'static str>,
    pub(crate) type_text: &'static str,
    pub(crate) cell: &'static str,
    pub(crate) expected_value: Option<CanonicalValue>,
}

pub(crate) struct WrittenFormatTestCase {
    pub(crate) description: &'static str,
    pub(crate) fields: serde_json::Value,
    pub(crate) expected_format: Option<serde_json::Value>,
}

pub(crate) struct LinkTestCase {
    pub(crate) description: &'static str,
    pub(crate) fields: serde_json::Value,
    pub(crate) expected_refusal: Refusal,
}

pub(crate) struct OutcomeTestCase {
    pub(crate) description: &'static str,
    pub(crate) fields: serde_json::Value,
    pub(crate) expected_outcome: Outcome,
}

/// What importing one journal line twice did to its pending case.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Outcome {
    /// The recorded error's SQLSTATE.
    pub(crate) sqlstate: Option<String>,
    /// Why the case stayed pending, or the expected part of it when that is present.
    pub(crate) pending_reason: Option<String>,
    /// How many results the second import found already recorded.
    pub(crate) already_recorded: usize,
    /// Whether the recorded error answers the recording's environment rather than the case.
    pub(crate) environment: bool,
}

/// What importing one journal line did when the line was refused.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Refusal {
    /// The import's error, or the expected part of it when that is present.
    pub(crate) error: Option<String>,
    /// How many result files the import wrote.
    pub(crate) written: usize,
}

pub(crate) struct MicrosecondReadTestCase {
    pub(crate) description: &'static str,
    pub(crate) type_text: &'static str,
    pub(crate) stored: &'static [&'static str],
    pub(crate) finer: Option<&'static [&'static str]>,
    pub(crate) expected_read: MicrosecondRead,
}

/// What verify judges a stored result against once it looked for a microsecond re-recording.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct MicrosecondRead {
    /// Whether it judged the re-recording and named it as a receipt.
    pub(crate) receipt_named: bool,
    /// The first cell it judges against, absent when it refused.
    pub(crate) value: Option<CanonicalValue>,
    /// Why it refused, or the expected part of it when that is present.
    pub(crate) refusal: Option<String>,
}

pub(crate) struct EffectImportTestCase {
    pub(crate) description: &'static str,
    /// Statement outcomes in the journal line for the case's one statement.
    pub(crate) outcomes: usize,
    /// Whether the line names its own pending case's hash, else the other case's.
    pub(crate) own_hash: bool,
    /// The message the statement failed with, or none where it succeeded.
    pub(crate) statement_error: Option<&'static str>,
    pub(crate) expected_effects: usize,
    pub(crate) expected_pending: usize,
    /// Whether the receipt reads back with the case's part hashes.
    pub(crate) expected_receipt: bool,
}

/// Rows an effect statement returned, as the journal holds them, and what the receipt's Arrow file holds after import, a null cell as `NULL`, and why the import refuses them.
pub(crate) struct ReturnedImportTestCase {
    pub(crate) description: &'static str,
    pub(crate) columns: &'static [&'static str],
    pub(crate) rows: &'static [&'static [Option<&'static str>]],
    pub(crate) names: serde_json::Value,
    pub(crate) expected_rows: &'static [&'static [&'static str]],
    pub(crate) expected_refusals: &'static [&'static str],
}

/// What importing a journal line answering a returning case wrote: the returned rows as the receipt's Arrow file holds them, a null cell as `NULL`, and why the line records no result.
pub(crate) struct ReturnedImport {
    pub(crate) rows: Vec<Vec<String>>,
    pub(crate) refusals: Vec<String>,
}

/// An effect statement's failure message as the journal holds it, and what the receipt stores after import, or why the import refuses it.
pub(crate) struct FailedImportTestCase {
    pub(crate) description: &'static str,
    pub(crate) message: &'static str,
    pub(crate) expected_rows: &'static [&'static [&'static str]],
    pub(crate) expected_refusals: &'static [&'static str],
}

/// A translation case's failure message as the journal holds it, and the message its result stores.
pub(crate) struct StoredMessageTestCase {
    pub(crate) description: &'static str,
    pub(crate) message: &'static str,
    pub(crate) expected_message: Option<&'static str>,
}
