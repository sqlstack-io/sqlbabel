use sqlbabel_diagnostics::failures::models::ErrorKind;

/// A created table, its final read and the counts available to the judge.
#[derive(Clone, Copy)]
pub(crate) struct CountTestCase<'a> {
    pub(crate) description: &'static str,
    pub(crate) create: &'a str,
    pub(crate) read: &'a str,
    pub(crate) after: u64,
    pub(crate) count: Option<u64>,
    pub(crate) expected_exception: bool,
}

/// A parser diagnostic and its replay with and without the date rule.
pub(crate) struct ParserErrorTestCase {
    pub(crate) description: &'static str,
    pub(crate) recorded: &'static str,
    pub(crate) state: &'static str,
    pub(crate) error: &'static str,
    pub(crate) expected_agrees: bool,
}

/// A recorded Databricks error message and the kind verify reads it as.
pub(crate) struct FailureKindTestCase {
    pub(crate) description: &'static str,
    pub(crate) message: Option<&'static str>,
    pub(crate) expected_kind: Option<ErrorKind>,
}

/// A DuckDB error replayed against a recorded USER_RAISED_EXCEPTION, and whether verify counts it as the same error.
pub(crate) struct UserRaisedTestCase {
    pub(crate) description: &'static str,
    pub(crate) error: &'static str,
    pub(crate) expected_agrees: bool,
}

/// A recorded Databricks error and a replayed DuckDB error, and whether verify counts them as the same error.
pub(crate) struct ObjectErrorTestCase {
    pub(crate) description: &'static str,
    pub(crate) recorded: &'static str,
    pub(crate) error: &'static str,
    pub(crate) expected_agrees: bool,
}

/// A recorded Databricks result type and the type a conversion must claim for it.
pub(crate) struct ClaimableTypeTestCase {
    pub(crate) description: &'static str,
    pub(crate) recorded: &'static str,
    pub(crate) expected_claim: &'static str,
}

/// An effect statement and how the pending case writes it, with the schemas and catalogs the case names as its own marked.
pub(crate) struct MarkTestCase {
    pub(crate) description: &'static str,
    pub(crate) statement: &'static str,
    pub(crate) expected_marked: Result<&'static str, &'static str>,
}

/// Inputs to replay against one recorded integer.
pub(crate) struct ReverseTestCase {
    pub(crate) description: &'static str,
    pub(crate) source: &'static str,
    pub(crate) converted: &'static str,
    pub(crate) recording: (&'static str, &'static str),
    pub(crate) expected_wrong_target: bool,
    pub(crate) expected_verdict: &'static str,
}

pub(crate) struct ReturningTestCase {
    pub(crate) description: &'static str,
    pub(crate) returned: &'static str,
    pub(crate) after: &'static str,
    pub(crate) expected_verdict: &'static str,
    pub(crate) expected_reason: &'static str,
}

/// Stand-in for a DuckDB query converted to a single Databricks statement.
#[derive(Debug)]
pub(crate) struct TargetQuery(pub(crate) &'static str);

impl crate::verify::types::CaseConverter for TargetQuery {
    fn convert(&self, _: &crate::cases::models::LoadedCase) -> crate::verify::models::Conversion {
        crate::verify::models::Conversion::Converted {
            sql: self.0.to_owned(),
            setup: Vec::new(),
            provenance: Box::default(),
            raises: Default::default(),
            python: None,
        }
    }

    fn convert_effect(
        &self,
        case: &crate::cases::models::LoadedCase,
    ) -> crate::verify::models::EffectConversion {
        crate::verify::models::EffectConversion::Converted {
            setup: case.setup.clone(),
            statements: vec![self.0.to_owned()],
            probes: vec!["SELECT * FROM t".to_owned()],
            provenance: Box::default(),
        }
    }
}
