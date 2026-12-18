//! One recorded statement's translation outcome and the constructs it uses.

use serde::Serialize;

/// What one recorded statement shows about its translation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    /// Converted, and DuckDB returned Snowflake's recorded rows.
    Matching,
    /// Converted, and DuckDB returned the recorded rows within a relied-on float tolerance.
    MatchingWithinUlps,
    /// The result requires a named opt-in outside the floating-point tolerance.
    MatchingWithOptIn,
    /// Converted to the exact value, where the source recorded an estimate differing from it within its documented bound.
    MatchingWithinEstimate,
    /// Converted, and DuckDB raised the same kind of error Snowflake recorded.
    MatchingError,
    /// Only column types were recorded, or only Snowflake ran both spellings: no DuckDB result.
    ShapeOnly,
    /// Converted, and DuckDB raised a declared divergence's guard where Snowflake did not.
    DeclaredDivergence,
    Refused,
    /// Refused, and Snowflake refused to compile it too, as recorded and as the case declares.
    MatchingRejection,
    /// The recording cannot show whether the replay is right.
    Unproven,
    /// No recorded result; the statement converts.
    UnrecordedTranslates,
    /// No recorded result; the statement is refused.
    UnrecordedRefused,
    /// The replay differed from the recording, or the evidence is invalid: a bug.
    Differs,
}

/// One statement's line in the file.
#[derive(Debug, Serialize)]
pub struct Statement {
    pub reference: String,
    pub hash: String,
    pub outcome: Outcome,
    /// The single function whose unsigned result requires a signed output opt-in, when known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub signed_result_function: Option<String>,
    /// The diagnostic codes of its refusals, or `divergence:<id>` for a guard's raise.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub codes: Vec<String>,
    /// The refused construct keys.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub refused: Vec<String>,
    /// Every construct the Snowflake statement uses, which links it to catalogue forms.
    pub constructs: Vec<String>,
    /// The Arrow SHA-256 of the microsecond re-recording verify judged it against, if any.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub microsecond_receipt: Option<String>,
    /// An effect case's parts and counts, which its receipt must repeat; absent for a query case.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effect: Option<EffectCitation>,
    /// The function calls conversion recorded, each with its arguments' types, which link a call to the form of its overload; absent when it recorded none.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub calls: Vec<Call>,
    /// For a recorded rejection kept refused only because valid cases of its file are refused on one of its keys: those cases' references, sorted; absent otherwise.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub rejection_siblings: Vec<String>,
    /// Every construct the case's setup statements use, read as its statement is; a cited case reaches the forms they link to.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub setup_constructs: Vec<String>,
    /// The refused keys only the shared input fixture uses, with the fixture's other keys they need to name a form; a refusal on one is charged to its own forms, never to the query's.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub fixture_constructs: Vec<String>,
    /// For a refused effect case, the statement its refusal stopped at; absent for a query case or when no run of its statements repeats the refusal.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub refused_statement: Option<RefusedStatement>,
    /// For each input column the statement or setup references, the keys its type adds as a cast target; these reach datatype forms only.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub column_types: Vec<Vec<String>>,
    /// The SQLSTATE of the error the warehouse recorded for the case, read from its stored result; absent when it recorded none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_sqlstate: Option<String>,
    /// Why the error the warehouse recorded answers its environment rather than the case, read from its stored result; absent when it says none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub environment_fault: Option<String>,
}

/// One function call as conversion recorded it: its upper-case name and its arguments' type families, in order.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct Call {
    pub name: String,
    pub arguments: Vec<String>,
    /// Whether a parser walk recorded the call, so `arguments` are the parsed call's: as written for SQLite and Databricks, and for PostgreSQL as the converter normalises them (TRIM read as BTRIM, AT LOCAL as TIMEZONE, operators as their functions); false for a call a rule's shape recorded, whose arguments are the ones that rule converted.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub parsed: bool,
}

/// The statement an effect case's refusal stopped at: a setup statement or one under test, and its own keys, its statement-form spellings and its root node, which name the forms the refusal is charged to when its refused keys name none.
#[derive(Debug, Serialize)]
pub struct RefusedStatement {
    pub setup: bool,
    pub keys: Vec<String>,
}

/// What an effect case's receipt must name: the SHA-256 of each part of the case, and how many statements and probes it has.
#[derive(Debug, Serialize)]
pub struct EffectCitation {
    pub statements_sha256: String,
    pub setup_sha256: String,
    pub state_sha256: String,
    pub parameters_sha256: String,
    pub statements: usize,
    pub probes: usize,
}

/// The whole file `sqlbabel verify --translation-statements` writes.
#[derive(Debug, Serialize)]
pub struct StatementsFile {
    pub format: &'static str,
    pub statements: Vec<Statement>,
}
