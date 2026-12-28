use arrow::datatypes::DataType;
use sqlbabel_compare::values::models::CanonicalValue;
use sqlbabel_diagnostics::failures::models::ErrorKind;

/// A signed or unsigned recording compared with a live DuckDB result.
pub(crate) struct IntegerReplayTestCase {
    pub(crate) description: &'static str,
    pub(crate) source: &'static str,
    pub(crate) setup: &'static [&'static str],
    pub(crate) sql: &'static str,
    pub(crate) expected_match: bool,
}

/// Signed endpoints exported by DuckDB, outside the recording profile's 38 digits.
pub(crate) struct SignedEndpointTestCase {
    pub(crate) description: &'static str,
    pub(crate) digits: &'static str,
    pub(crate) expected_value: i128,
}

/// A case as its TOML table, and the SQL ClickHouse runs for it.
pub(crate) struct SourceSqlTestCase {
    pub(crate) description: &'static str,
    pub(crate) case: &'static str,
    pub(crate) expected_sql: &'static str,
}

/// A recorded ClickHouse error's code and message, and the kind it is read as.
pub(crate) struct FailureKindTestCase {
    pub(crate) description: &'static str,
    pub(crate) code: i64,
    pub(crate) message: &'static str,
    pub(crate) expected_kind: Option<ErrorKind>,
}

/// Cells ClickHouse wrote as `type_name`, and how they read, `None` where reading fails.
pub(crate) struct RecordedCellsTestCase {
    pub(crate) description: &'static str,
    pub(crate) type_name: &'static str,
    pub(crate) cells: &'static [Option<&'static str>],
    pub(crate) expected_decoded: Option<Decoded>,
}

/// One column read back: its canonical type name, its Arrow type and its values.
#[derive(Debug, PartialEq)]
pub(crate) struct Decoded {
    pub(crate) canonical_type: String,
    pub(crate) data_type: DataType,
    pub(crate) values: Vec<CanonicalValue>,
}
