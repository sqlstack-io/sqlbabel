use std::path::Path;

use crate::cases::models::LoadedCase;
use crate::results::models::SessionDefaults;
use crate::verify::models::Conversion;
use crate::verify::types::CaseConverter;

/// Test-only converter: replays the source SQL unchanged, valid only for SQL both dialects share.
#[derive(Debug)]
pub(crate) struct UnchangedSqlForTests;

impl CaseConverter for UnchangedSqlForTests {
    fn convert(&self, case: &LoadedCase) -> Conversion {
        Conversion::Converted {
            sql: case.source_sql.clone(),
            setup: Vec::new(),
            provenance: Box::default(),
            raises: std::collections::BTreeMap::new(),
            python: None,
        }
    }
}

/// Test-only converter: as `UnchangedSqlForTests`, claiming `claimed` as the one result type of `reference`.
#[derive(Debug)]
pub(crate) struct ClaimingTypesForTests {
    pub(crate) reference: &'static str,
    pub(crate) claimed: &'static str,
}

impl CaseConverter for ClaimingTypesForTests {
    fn convert(&self, case: &LoadedCase) -> Conversion {
        UnchangedSqlForTests.convert(case)
    }

    fn source_types(&self, case: &LoadedCase) -> Option<Vec<String>> {
        (case.reference == self.reference).then(|| vec![self.claimed.to_owned()])
    }
}

/// Alters the stand-in result named by a hash in a results directory.
pub(crate) type Tampering = fn(&Path, &str);

pub(crate) struct RoundTripTestCase {
    pub(crate) description: &'static str,
    pub(crate) tampered: &'static str,
    pub(crate) tampering: Tampering,
    pub(crate) expected_round_trip: RoundTrip,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct RoundTrip {
    pub(crate) pending_before: usize,
    pub(crate) pending_after: usize,
    pub(crate) unproven_sessions: usize,
    pub(crate) verdicts: Vec<String>,
}

/// A result type a converter claims and the verdict of the case whose recording names FIXED.
pub(crate) struct ClaimedTypeTestCase {
    pub(crate) description: &'static str,
    pub(crate) claimed: &'static str,
    pub(crate) expected_verdict: &'static str,
}

pub(crate) struct SessionTestCase {
    pub(crate) description: &'static str,
    pub(crate) tampering: Tampering,
    pub(crate) defaults: Option<SessionDefaults>,
    pub(crate) expected_round_trip: RoundTrip,
}

pub(crate) struct DivergenceErrorTestCase {
    pub(crate) description: &'static str,
    pub(crate) error: &'static str,
    pub(crate) expected_matched: Option<&'static str>,
}

pub(crate) struct MicrosecondEvidenceTestCase {
    pub(crate) description: &'static str,
    pub(crate) declared: &'static str,
    pub(crate) stored_unit: arrow::datatypes::TimeUnit,
    pub(crate) replayed_nanos: i64,
    pub(crate) expected_floored: Option<i64>,
}

pub(crate) struct CheckedMicrosecondTestCase {
    pub(crate) description: &'static str,
    pub(crate) checked: bool,
    pub(crate) replayed_nanos: i64,
    pub(crate) expected_verdict: &'static str,
}

pub(crate) struct SubMicrosecondMarkTestCase {
    pub(crate) description: &'static str,
    pub(crate) json: &'static str,
    pub(crate) expected_checked: bool,
}

pub(crate) struct CompileErrorTestCase {
    pub(crate) description: &'static str,
    pub(crate) sqlstate: &'static str,
    pub(crate) declared: bool,
    pub(crate) with_setup: bool,
    pub(crate) expected_failed: bool,
    /// Whether a refusal of the case would match Snowflake's: a declared compile-class error.
    pub(crate) expected_rejected: bool,
}

/// The divergences a conversion relies on and the 64-bit float tolerance its comparison gets.
pub(crate) struct FloatToleranceTestCase {
    pub(crate) description: &'static str,
    /// Divergences relied on, each with the result columns whose own expression relied on it.
    pub(crate) relied: &'static [(&'static str, &'static [usize])],
    /// The family of data the case's rows belong to, if any.
    pub(crate) family: Option<&'static str>,
    /// The wider 64-bit float limit of each result column, by position.
    pub(crate) expected_column_ulps: &'static [(usize, u64)],
}

/// Test-only converter: an effect case's setup and statements unchanged and each table probe as its rows sorted; `dropping` runs a statement that changes nothing in place of each one.
#[derive(Debug)]
pub(crate) struct UnchangedEffectsForTests {
    pub(crate) dropping: bool,
}

impl CaseConverter for UnchangedEffectsForTests {
    fn convert(&self, case: &LoadedCase) -> Conversion {
        UnchangedSqlForTests.convert(case)
    }

    fn convert_effect(&self, case: &LoadedCase) -> crate::verify::models::EffectConversion {
        let effect = case.effect.as_ref().expect("an effect case");
        let statements = match self.dropping {
            true => vec!["SET threads = 1".to_owned(); effect.statements.len()],
            false => effect.statements.clone(),
        };
        crate::verify::models::EffectConversion::Converted {
            setup: case.setup.clone(),
            statements,
            probes: effect
                .state
                .iter()
                .map(|probe| {
                    format!(
                        "SELECT * FROM {} ORDER BY ALL",
                        probe.table.as_deref().unwrap_or_default()
                    )
                })
                .collect(),
            provenance: Box::new(sqlbabel_diagnostics::provenance::models::Provenance {
                rules: [crate::verify::tests::helpers::EFFECT_TEST_RULE.to_owned()].into(),
                ..Default::default()
            }),
        }
    }
}

/// Alters an effect case's receipt or its probe files, named by its hash, in a results directory.
pub(crate) type ReceiptTampering = fn(&Path, &str);

pub(crate) struct EffectTestCase {
    pub(crate) description: &'static str,
    pub(crate) tampered: &'static str,
    pub(crate) tampering: ReceiptTampering,
    pub(crate) dropping: bool,
    /// The tampered case's verdict.
    pub(crate) expected_verdict: &'static str,
    /// A fragment of its reason.
    pub(crate) expected_reason: &'static str,
    /// How its errors compare, empty when neither engine raised.
    pub(crate) expected_error_check: &'static str,
}

/// A converted query and whether its members query collects each `any_value` call's group, or why not.
pub(crate) struct MembersQueryTestCase {
    pub(crate) description: &'static str,
    pub(crate) sql: &'static str,
    pub(crate) expected_lists: Result<usize, &'static str>,
}
