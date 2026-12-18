use std::path::Path;

use arrow::datatypes::DataType;

use sqlbabel_compare::comparison::models::RowOrder;
use sqlbabel_diagnostics::provenance::models::Provenance;

use crate::cases::models::LoadedCase;
use crate::results::models::SessionDefaults;
use crate::verify::models::Conversion;
use crate::verify::models::SessionCheck;
use crate::verify::models::Verdict;
use crate::verify::types::CaseConverter;

/// A successful mutation whose result cannot be exported exactly.
pub(crate) struct ExportTestCase {
    pub(crate) description: &'static str,
    pub(crate) returning: &'static str,
    pub(crate) expected_error: &'static str,
}

/// An unsigned value and the signed value that would share its bits.
pub(crate) struct UnsignedTestCase {
    pub(crate) description: &'static str,
    pub(crate) digits: &'static str,
    pub(crate) signed: i128,
    pub(crate) expected_value: u128,
}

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

/// Test-only converter: as `UnchangedSqlForTests`, except that `reference` converts to SQL DuckDB raises on.
#[derive(Debug)]
pub(crate) struct RaisingForTests {
    pub(crate) reference: &'static str,
}

impl CaseConverter for RaisingForTests {
    fn convert(&self, case: &LoadedCase) -> Conversion {
        match UnchangedSqlForTests.convert(case) {
            Conversion::Converted {
                setup,
                provenance,
                raises,
                python,
                ..
            } if case.reference == self.reference => Conversion::Converted {
                sql: "SELECT error('raised') AS r".to_owned(),
                setup,
                provenance,
                raises,
                python,
            },
            other => other,
        }
    }
}

/// A source engine a recording names and the start of the failure verify reports where DuckDB raised.
pub(crate) struct SourceEngineTestCase {
    pub(crate) description: &'static str,
    pub(crate) tampering: Tampering,
    pub(crate) expected_reason: &'static str,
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

pub(crate) struct ParameterRejectionTestCase {
    pub(crate) description: &'static str,
    pub(crate) errno: i64,
    pub(crate) message: &'static str,
    pub(crate) expected_rejected: bool,
}

pub(crate) struct UnclassedRejectionTestCase {
    pub(crate) description: &'static str,
    pub(crate) message: &'static str,
    pub(crate) reason: &'static str,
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

pub(crate) struct CopyInputTestCase {
    pub(crate) description: &'static str,
    pub(crate) options: &'static str,
    pub(crate) expected_count: u64,
}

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

/// A zone an effect case's statements set, and the zone the next effect case and a query then run on.
pub(crate) struct SessionIsolationTestCase {
    pub(crate) description: &'static str,
    pub(crate) statements: &'static [&'static str],
    /// The zone the setting case's own probe reads after its statements.
    pub(crate) expected_own_zone: &'static str,
    /// The zone a later effect case and a later query read.
    pub(crate) expected_later_zone: &'static str,
}

/// A converted query and whether its members query collects each `any_value` call's group, or why not.
pub(crate) struct MembersQueryTestCase {
    pub(crate) description: &'static str,
    pub(crate) sql: &'static str,
    pub(crate) expected_lists: Result<usize, &'static str>,
}

/// One column of a clock case's result on both sides, the readings, and whether it is shown.
pub(crate) struct ClockTestCase {
    pub(crate) description: &'static str,
    /// The PostgreSQL type, the Arrow type, and the column's precision.
    pub(crate) column: (&'static str, DataType, Option<u8>),
    /// The recorded value and the recording's readings.
    pub(crate) recorded: (Option<i64>, (i64, i64)),
    /// The replayed value and the replay's readings.
    pub(crate) replayed: (Option<i64>, (i64, i64)),
    /// A fragment of the problem, or `None` when the result is shown.
    pub(crate) expected_problem: Option<&'static str>,
}

/// A clock case whose timestamp lies between its readings, checked without something its bound needs.
pub(crate) struct ClockBoundTestCase {
    pub(crate) description: &'static str,
    /// Whether the recording kept its clock readings.
    pub(crate) recorded_readings: bool,
    /// The replayed count beside the timestamp; the recording's is 1.
    pub(crate) replayed_count: i64,
    /// The session zone of the replay.
    pub(crate) zone: &'static str,
    /// A fragment of the problem, or `None` when the result is shown.
    pub(crate) expected_problem: Option<&'static str>,
}

/// A result whose only column reads the clock, replayed with `replayed` between readings at noon and ten microseconds later.
pub(crate) struct SingleClockColumnTestCase {
    pub(crate) description: &'static str,
    pub(crate) replayed: i64,
    /// A fragment of the problem, or `None` when the result is shown.
    pub(crate) expected_problem: Option<&'static str>,
}

/// A clock column, then 64-bit floats `x`, allowed one unit in the last place, and `y`, allowed none, replayed as these values against 0.1 and 0.2.
pub(crate) struct FloatClockTestCase {
    pub(crate) description: &'static str,
    pub(crate) x: f64,
    pub(crate) y: f64,
    pub(crate) expected_shown: bool,
}

/// A case's clock bound and the zone its profile names, the zone its result reports, and the session check.
pub(crate) struct ClockSessionTestCase {
    pub(crate) description: &'static str,
    pub(crate) clock: bool,
    /// The `TIMEZONE` the profile names, and whether it pins it rather than sets it.
    pub(crate) zone: (Option<&'static str>, bool),
    /// The `TIMEZONE` the result reports, or `None` for a result recorded before pinning, which reports no parameters.
    pub(crate) reported: Option<&'static str>,
    pub(crate) expected_check: SessionCheck,
}

/// A Databricks session-defaults file: the session `COLLATION` and the fixture schema's `DEFAULT_COLLATION` it records, `None` when unread, and a fragment of the check it gives.
pub(crate) struct CollationDefaultTestCase {
    pub(crate) description: &'static str,
    pub(crate) recorded: (&'static str, Option<&'static str>),
    pub(crate) expected_check: &'static str,
}

/// The `LC_MONETARY` a PostgreSQL recording's server defaults report, and the check of a result recorded under them.
pub(crate) struct MonetaryDefaultTestCase {
    pub(crate) description: &'static str,
    pub(crate) lc_monetary: Option<&'static str>,
    pub(crate) expected_matches: bool,
}

/// Test-only converter: as `UnchangedSqlForTests`, its conversion relying on the divergence `any_choice`, judged by its group's members, when `members`.
#[derive(Debug)]
pub(crate) struct MembersForTests {
    pub(crate) members: bool,
}

impl CaseConverter for MembersForTests {
    fn convert(&self, case: &LoadedCase) -> Conversion {
        let mut provenance = Provenance::default();
        if self.members {
            provenance.divergences.insert(
                "any_choice".to_owned(),
                std::iter::once("fn:ANY_VALUE".to_owned()).collect(),
            );
        }
        Conversion::Converted {
            sql: case.source_sql.clone(),
            setup: Vec::new(),
            provenance: Box::new(provenance),
            raises: std::collections::BTreeMap::new(),
            python: None,
        }
    }
}

/// A query case bounded by the clock or not, converted relying on a divergence judged by its group's members or not, and whether the judge fails it for reading both.
pub(crate) struct ClockMembersTestCase {
    pub(crate) description: &'static str,
    pub(crate) clock: bool,
    pub(crate) members: bool,
    pub(crate) expected_clock_members_failure: bool,
}

/// The facts a description returns on replay, against a receipt recorded with comment `c`, owner `alice`, location `/a` and time `2026-12-03 15:27`, and whether they compare equal once normalised.
pub(crate) struct ReturnedFactsTestCase {
    pub(crate) description: &'static str,
    pub(crate) comment: &'static str,
    pub(crate) owner: &'static str,
    pub(crate) location: &'static str,
    pub(crate) created: &'static str,
    pub(crate) facts: bool,
    pub(crate) expected_equal: bool,
}

/// A case relying on an APPROX_COUNT_DISTINCT estimate at relativeSD 0.05: the source's and DuckDB's `est` and `exact` rows, and the kind of verdict judging them gives.
pub(crate) struct EstimateTestCase {
    pub(crate) description: &'static str,
    /// The source's estimated count, then its exact count, row by row.
    pub(crate) recorded: &'static [(i64, i64)],
    /// DuckDB's exact count in both columns, row by row.
    pub(crate) replayed: &'static [(i64, i64)],
    pub(crate) order: RowOrder,
    /// Compared by kind only; any reason stands for every reason.
    pub(crate) expected_verdict: Verdict,
}

/// A receipt's rows from the source and from DuckDB, NULL as `None`, and the kind of verdict judging them gives.
pub(crate) struct ReceiptTestCase {
    pub(crate) description: &'static str,
    pub(crate) recorded: &'static [&'static [Option<i64>]],
    pub(crate) replayed: &'static [&'static [Option<i64>]],
    /// Compared by kind only; any reason stands for every reason.
    pub(crate) expected_verdict: Verdict,
}
