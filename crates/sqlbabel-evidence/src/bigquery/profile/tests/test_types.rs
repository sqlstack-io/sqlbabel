use arrow::datatypes::DataType;
use sqlbabel_diagnostics::failures::models::ErrorKind;

/// BigQuery integer digits beside DuckDB's unsigned result.
pub(crate) struct IntegerComparisonTestCase {
    pub(crate) description: &'static str,
    pub(crate) digits: &'static str,
    pub(crate) expected_match: bool,
}

/// A recorded BigQuery error's reason and message, and the kind it is read as.
pub(crate) struct FailureKindTestCase {
    pub(crate) description: &'static str,
    pub(crate) reason: &'static str,
    pub(crate) message: &'static str,
    pub(crate) expected_kind: Option<ErrorKind>,
}

/// Cells of a column recorded as `type_name`, and the values they read as, `None` where reading fails.
pub(crate) struct RecordedCellsTestCase {
    pub(crate) description: &'static str,
    pub(crate) type_name: &'static str,
    pub(crate) cells: &'static [Option<&'static str>],
    pub(crate) expected_values: Option<&'static [&'static str]>,
}

/// `TIMESTAMP` cells, the zone their column is read in, and the microseconds since the epoch each holds.
pub(crate) struct TimestampCellsTestCase {
    pub(crate) description: &'static str,
    pub(crate) cells: &'static [Option<&'static str>],
    pub(crate) expected_type: DataType,
    pub(crate) expected_micros: &'static [Option<i64>],
}

/// A BigQuery case's query, and the source SQL recorded for it.
pub(crate) struct SourceSqlTestCase {
    pub(crate) description: &'static str,
    pub(crate) query: &'static str,
    pub(crate) expected_sql: &'static str,
}

/// An effect probe as a case writes it, and the BigQuery query reading it, or `None` where none does.
pub(crate) struct ProbeSqlTestCase {
    pub(crate) description: &'static str,
    pub(crate) probe: &'static str,
    pub(crate) expected_sql: Option<&'static str>,
}

/// An effect case's setup and statements, and a fragment of the scope problem found in them, `None` where none is.
pub(crate) struct EffectScopeTestCase {
    pub(crate) description: &'static str,
    pub(crate) setup: &'static [&'static str],
    pub(crate) statements: &'static [&'static str],
    pub(crate) expected_problem: Option<&'static str>,
}

/// `RANGE` cells of a column recorded as `type_name`, the type its bounds read as, and each row's bounds as text: `None` for a NULL range, a NULL bound for an unbounded end.
pub(crate) struct RangeCellsTestCase {
    pub(crate) description: &'static str,
    pub(crate) type_name: &'static str,
    pub(crate) cells: &'static [Option<&'static str>],
    pub(crate) expected_bound_type: DataType,
    pub(crate) expected_rows: &'static [Option<(Option<&'static str>, Option<&'static str>)>],
}

/// A recorded column type, and the type its values are compared as.
pub(crate) struct ComparedTypeTestCase {
    pub(crate) description: &'static str,
    pub(crate) type_name: &'static str,
    pub(crate) expected_type: &'static str,
}
