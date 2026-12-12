//! Verification outcomes.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use sqlbabel_compare::comparison::models::Mismatch;
use sqlbabel_diagnostics::failures::models::ErrorKind;
use sqlbabel_diagnostics::provenance::models::Provenance;
use sqlbabel_policy::policy::models::Policy;
use sqlbabel_syntax::tokens::models::SourceLocation;

use crate::cases::models::LoadedCase;
use crate::replay::models::PythonReplay;
use crate::results::models::SessionDefaults;
use crate::verify::types::{CaseConverter, FailureModes};

/// What a converter did with a case.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Conversion {
    /// DuckDB SQL to replay, and what the conversion relied on.
    Converted {
        /// The DuckDB SQL.
        sql: String,
        /// Statements run first, such as the macros of the case's project functions.
        setup: Vec<String>,
        /// The equivalences, rules, building blocks and typing functions used.
        provenance: Box<Provenance>,
        /// Where each raise ID in the SQL comes from in the case's source SQL.
        raises: BTreeMap<String, Vec<SourceLocation>>,
        /// The Python functions the SQL calls, registered before it runs.
        python: Option<Box<PythonReplay>>,
    },
    /// The converter refused.
    Refused {
        /// Why, one line per refusal.
        reasons: Vec<String>,
        /// The refused construct keys, sorted; `statement` when a refusal names no construct.
        constructs: Vec<String>,
    },
}

/// What a converter did with an effect case: its setup, statements and probes as DuckDB SQL, or a refusal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EffectConversion {
    /// DuckDB SQL to replay in a fresh database.
    Converted {
        /// The setup statements, run first.
        setup: Vec<String>,
        /// The statements under test, one per source statement, in order.
        statements: Vec<String>,
        /// Each probe as one DuckDB query, in the case's order, its rows sorted by every column.
        probes: Vec<String>,
        /// The rules the conversion used.
        provenance: Box<Provenance>,
    },
    /// The converter refused.
    Refused {
        /// Why, one line per refusal.
        reasons: Vec<String>,
        /// The refused construct keys, sorted; `statement` when a refusal names no construct.
        constructs: Vec<String>,
    },
}

/// The verdict for one case.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "verdict", rename_all = "snake_case")]
pub enum Verdict {
    /// No result is recorded yet.
    Pending,
    /// The converter refused, which is always acceptable.
    Refused {
        /// Why.
        reasons: Vec<String>,
        /// The refused construct keys, sorted.
        constructs: Vec<String>,
        /// Whether the recording shows Snowflake refusing to compile the case, as it declares.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        snowflake_rejected: bool,
    },
    /// The replay matched the recorded result, or an equivalence's spellings recorded one result.
    Passed,
    /// The source returned an estimate where DuckDB returned the exact value, and the recorded estimate differs from it within the bound the source documents.
    WithinEstimate,
    /// As the case expects, Snowflake returned rows and DuckDB raised, under a declared divergence.
    Diverged {
        /// The divergence id.
        divergence: String,
        /// DuckDB's error.
        error: String,
        /// Why the error is the divergence's: the guard's tag, or the native error pattern.
        matched: String,
        /// Whether each row, replayed alone, matched its recorded row or raised the divergence.
        rows_proven: bool,
    },
    /// A typing case is recorded: its column types and nullability are evidence for analysis.
    Typed,
    /// The recording cannot show whether the replay is right, so the case neither passes nor fails.
    Unproven {
        /// Why.
        reason: String,
    },
    /// The replay differed from the recorded result, or the evidence is invalid.
    Failed {
        /// What went wrong.
        reason: String,
    },
}

/// One case's verdict.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct CaseVerdict {
    /// `<file>#<id>`.
    pub reference: String,
    /// The case hash.
    pub hash: String,
    /// The verdict.
    #[serde(flatten)]
    pub verdict: Verdict,
    /// What the conversion relied on, for converted cases.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provenance: Option<Provenance>,
    /// For a passed case where Snowflake and DuckDB both raised, how the two errors compare.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_check: Option<ErrorCheck>,
    /// For an error check, Snowflake's message: the stored one, else a re-recording's.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub snowflake_message: Option<String>,
    /// For a passed case relying on a divergence that lets floats differ, by how many units in the last place.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub float64_ulps: Option<u64>,
    /// The Arrow SHA-256 of the microsecond re-recording judged in place of the stored rows, if any.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub microsecond_receipt: Option<String>,
}

/// How DuckDB's error compares with the recorded Snowflake error, when both raised.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum ErrorCheck {
    /// The same kind, and a rule the conversion used declares the Snowflake error.
    Agrees {
        /// The kind.
        kind: ErrorKind,
    },
    /// DuckDB raised a known divergence's guard: a conservative raise where Snowflake raised too.
    DivergenceRaise {
        /// The divergence id.
        divergence: String,
    },
    /// The taxonomy does not know the recorded Snowflake error.
    UnknownSnowflakeError {
        /// Its number.
        errno: Option<i64>,
        /// Its SQLSTATE.
        sqlstate: Option<String>,
    },
    /// A building block tagged another Snowflake error than the recorded one.
    ErrnoMismatch {
        /// The recorded number.
        recorded: i64,
        /// The tagged number.
        tagged: i64,
    },
    /// DuckDB's error is another kind than Snowflake's, or of no known kind.
    KindMismatch {
        /// Snowflake's kind.
        snowflake: ErrorKind,
        /// DuckDB's kind, when known.
        duckdb: Option<ErrorKind>,
        /// DuckDB's error.
        error: String,
    },
    /// No rule the conversion used declares the recorded warehouse error.
    Undeclared {
        /// Its number, when the warehouse numbers its errors.
        errno: Option<i64>,
        /// Its SQLSTATE.
        sqlstate: String,
    },
}

/// Something the converter relies on that recorded cases must verify.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(tag = "kind", content = "id", rename_all = "snake_case")]
pub enum Claim {
    /// A recorded spelling pair: two spellings with identical recorded results.
    Equivalence(String),
    /// A conversion rule.
    Rule(String),
}

/// Whether recorded cases verify a claim.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ClaimVerdict {
    /// The claim.
    pub claim: Claim,
    /// Passed cases that rely on it.
    pub passed_cases: usize,
}

/// What verification runs against.
#[derive(Clone, Copy, Debug)]
pub struct VerifyInputs<'a> {
    /// The loaded cases.
    pub cases: &'a [LoadedCase],
    /// The recorded results directory.
    pub results: &'a Path,
    /// The policy.
    pub policy: &'a Policy,
    /// The converter under test.
    pub converter: &'a dyn CaseConverter,
    /// Everything the converter relies on that cases must verify.
    pub claims: &'a [Claim],
    /// The failure modes each rule declares.
    pub failure_modes: &'a FailureModes,
    /// Re-recorded results, read for the messages of errors recorded before messages were kept.
    pub audit_results: Option<&'a Path>,
    /// The account's recorded session defaults, vouching for results recorded before pinning.
    pub session_defaults: Option<&'a SessionDefaults>,
    /// Earlier judgements to reuse, and where this run's are collected; `None` replays every case.
    pub replay_cache: Option<&'a ReplayCache>,
}

/// A converted case's DuckDB SQL, with everything replaying and judging it needs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConvertedCase {
    /// The DuckDB SQL.
    pub sql: String,
    /// Statements run first, such as the macros of the case's project functions.
    pub setup: Vec<String>,
    /// The equivalences, rules, building blocks and typing functions used.
    pub provenance: Provenance,
    /// Where each raise ID in the SQL comes from in the case's source SQL.
    pub raises: BTreeMap<String, Vec<SourceLocation>>,
    /// The Python functions the SQL calls, registered before it runs.
    pub python: Option<Box<PythonReplay>>,
    /// The SQL as users see it, or why laying it out changed more than whitespace.
    pub laid_out: Result<String, String>,
}

/// A converted case's judgement: its verdict, what its conversion relied on, how the errors compare.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Judgement {
    /// The verdict.
    pub verdict: Verdict,
    /// What the conversion relied on.
    pub provenance: Option<Provenance>,
    /// How DuckDB's error compares with Snowflake's.
    pub error_check: Option<ErrorCheck>,
}

/// Judgements keyed by a digest of the case, recording, policy and conversion they came from.
#[derive(Debug, Default)]
pub struct ReplayCache {
    /// What else the judgements depend on, such as a digest of the replay engine's source.
    pub scope: String,
    /// Judgements read from an earlier run.
    pub known: BTreeMap<String, Judgement>,
    /// Judgements this run made or reused, failures apart, for the next run.
    pub made: Mutex<BTreeMap<String, Judgement>>,
}

/// Verification of every case.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct VerifyReport {
    /// One verdict per case; canonical spellings of equivalences are judged with their pair.
    pub cases: Vec<CaseVerdict>,
    /// One verdict per claim.
    pub claims: Vec<ClaimVerdict>,
    /// Everything the passed conversions relied on, merged.
    pub verified: Provenance,
    /// Recorded results no current case names; kept, because results are append-only.
    pub unreferenced_results: Vec<String>,
    /// Results recorded before pinning while no account defaults are recorded to vouch for them.
    pub unproven_sessions: usize,
    /// Per-family float limits, as `divergence/family`, that no passed case of that family relies on.
    pub unexercised_families: Vec<String>,
}

/// How a replay compares with a recording under the strict comparator.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RecordingMatch {
    /// Every name, declared type and value matches.
    Matches,
    /// The recording kept a time column coarser than its type declares; the replay matches there.
    MatchesAtMicroseconds,
    /// The first difference.
    Differs(Mismatch),
}

/// What a case's recorded columns show of the result types its conversion claims, by column name and claimed type.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct ClaimSupport {
    /// Claimed columns whose every recorded cell is a NULL of no type: they admit the claim without showing it.
    pub(crate) untyped: Vec<(String, String)>,
    /// Claimed columns recorded with the claimed type and at least one non-NULL cell.
    pub(crate) shown: Vec<(String, String)>,
}

/// How a result's recorded session compares with its profile.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum SessionCheck {
    /// Every set and pinned parameter had the profile's value.
    Matches,
    /// Recorded before pinning, and no account defaults are recorded to vouch for it.
    Unproven,
    /// A parameter had another value.
    Mismatch(String),
}

/// One item of a top-k receipt: the item's text, NULL as `None`, its estimated and exact counts, and the rows counted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct TopItem {
    pub(crate) item: Option<String>,
    pub(crate) approximate: i128,
    pub(crate) exact: i128,
    pub(crate) rows: i128,
}
