//! Verdict of one reverse conversion.
use crate::verify::models::{ErrorCheck, Verdict};

use sqlbabel_diagnostics::provenance::models::Provenance;

/// A reverse case's verdict, what its conversion relied on, how the two errors compare, its recording key, and whether its session is unproven.
#[derive(Debug)]
pub struct ReverseJudged {
    /// The verdict.
    pub verdict: Verdict,
    /// What the conversion relied on, for a converted case.
    pub provenance: Option<Provenance>,
    /// How DuckDB's error compares with the target's, where both raised.
    pub error_check: Option<ErrorCheck>,
    /// The recording key, or the case hash when nothing converted.
    pub key: String,
    /// Whether the recording's session is unproven.
    pub unproven: bool,
}
