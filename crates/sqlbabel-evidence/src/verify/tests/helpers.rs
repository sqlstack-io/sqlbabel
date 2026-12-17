use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::path::Path;
use std::sync::Arc;

use arrow::array::{
    Array, ArrayRef, Decimal128Array, Float64Array, Int64Array, RecordBatch,
    TimestampMicrosecondArray, TimestampNanosecondArray,
};
use arrow::compute::kernels::cast::cast;
use arrow::datatypes::{DataType, Field, Schema, TimeUnit};
use arrow::ipc::writer::FileWriter;
use sqlbabel_compare::comparison::models::{RecordedColumn, RecordedResult};
use sqlbabel_compare::values::models::ResultSet;
use sqlbabel_diagnostics::failures::models::{ErrorKind, FailureMode};
use sqlbabel_diagnostics::provenance::models::{Estimate, Provenance};
use sqlbabel_policy::policy::main::evidence_policy::evidence_policy;
use sqlbabel_policy::policy::main::load_policy::load_policy;
use sqlbabel_policy::policy::models::{EvidenceDialect, Policy, SessionValue};

use crate::cases::main::effect_parts::effect_parts;
use crate::cases::main::load_cases::load_cases;
use crate::cases::models::{CaseRole, ClockBound, LoadedCase};
use crate::clock::main::clock_problem::clock_problem;
use crate::pending::main::write_pending::write_pending;
use crate::pending::models::PendingCase;
use crate::replay::main::replay_effect::replay_effect;
use crate::replay::main::replay_on_engine::replay_on_engine;
use crate::replay::models::{ReplaySettings, ReplayedStatement};
use crate::results::_helpers::reading::sha256_hex;
use crate::results::models::{
    ClockReadings, EffectReceipt, ProbeReceipt, ProbeRows, RecordedFailure, RecordedOutcome,
    ResultMetadata, ReturnedNormalisation, SessionDefaults, StatementOutcome, StatementResult,
    WarehouseColumn,
};
use crate::verify::_helpers::compile_errors::rejected_at_compile_time;
use crate::verify::_helpers::compile_errors::undeclared_compile_error;
use crate::verify::_helpers::estimates::estimate_verdict;
use crate::verify::_helpers::judge::relied_comparator;
use crate::verify::main::verify_cases::verify_cases;
use crate::verify::models::{EffectConversion, Verdict, VerifyInputs, VerifyReport};
use crate::verify::tests::test_types::{
    ClockBoundTestCase, ClockTestCase, FloatToleranceTestCase, MembersForTests, ReceiptTampering,
    RoundTrip, Tampering, UnchangedEffectsForTests, UnchangedSqlForTests,
};
use crate::verify::types::{CaseConverter, FailureModes};
use sqlbabel_compare::comparison::models::RowOrder;

/// Marks every stand-in result: produced by DuckDB in a test, never warehouse evidence.
const STAND_IN_RECORDER: &str = "test fixture: DuckDB stand-in, not evidence";
const STAND_IN_PARAMETERS_SHA256: &str =
    "0000000000000000000000000000000000000000000000000000000000000000";

/// The case whose stand-in result the tampering functions alter.
pub(crate) const TAMPERED_CASE: &str = "numeric/addition.toml#decimal_addition";

/// The typing case.
pub(crate) const TAMPERED_TYPING: &str = "numeric/addition.toml#typed_sum";

/// The canonical spelling of the equivalence case.
pub(crate) const TAMPERED_CANONICAL: &str = "numeric/remainder.toml#remainder~canonical";

const EQUIVALENCE_FILE: &str = r#"
category = "numeric"
construct = "node:mod_func"
session_profile = "utc-v1"
equivalence = "mod_function_to_operator"

[[case]]
id = "remainder"
description = "MOD and % agree."
columns = [{ name = "a", type = "DECIMAL(10,2)" }, { name = "b", type = "DECIMAL(10,2)" }]
rows = [["7.50", "2.00"], ["NULL", "1.00"]]
expression = "MOD(a, b)"
canonical = "a % b"
tags = ["null"]
"#;

const POLICY: &str = r#"
schema_version = 2

[comparator]
column_names = "case_insensitive"
null_order = "nulls_last_on_asc_first_on_desc"
timestamp_tz = "instant"

[comparator.float_ulps]
float32 = 0
float64 = 0

[[comparator.type_equality]]
snowflake = "NUMBER(p,s)"
duckdb = "DECIMAL(p,s)"
reason = "same values"

[[comparator.type_equality]]
snowflake = "VARCHAR(n)"
duckdb = "VARCHAR"
reason = "length does not change values"

[session_profiles.utc-v1]
description = "UTC"
duckdb_time_zone = "UTC"

[session_profiles.utc-v1.snowflake]

[session_profiles.utc-v1.pinned]
DATE_OUTPUT_FORMAT = "YYYY-MM-DD"
TIMEZONE = "UTC"

[divergences.timestamp_range]
constructs = ["node:cast"]
replay = "warn"
default = "allow"
reason = "DuckDB nanosecond timestamps span a shorter range."
failure = "loud"
native_errors = ["Conversion Error: Could not convert string '*' to INT64*"]

[edge_cases.numeric]
description = "numbers"
required = ["null"]
"#;

const CASE_FILE: &str = r#"
category = "numeric"
construct = "node:add"
session_profile = "utc-v1"

[[case]]
id = "decimal_addition"
description = "Decimal addition with NULL."
columns = [{ name = "a", type = "DECIMAL(10,2)" }, { name = "b", type = "DECIMAL(10,2)" }]
rows = [["1.25", "2.50"], ["NULL", "1.00"], ["-3.00", "0.75"]]
expression = "a + b"
tags = ["null"]

[[case]]
id = "sorted_bag"
description = "Values compared as a bag."
columns = [{ name = "amount", type = "DECIMAL(10,2)" }]
rows = [["3.00"], ["1.00"]]
query = "SELECT amount FROM input"
order = "bag"
tags = []

[[case]]
id = "typed_sum"
description = "The type of a decimal sum, recorded without values."
columns = [{ name = "a", type = "DECIMAL(10,2)" }]
rows = [["1.25"], ["NULL"]]
expression = "a + a"
tags = ["null"]
evidence = "typing"
values = false
"#;

/// How DuckDB result types of the fixture cases are described as warehouse columns.
fn fixture_column_types() -> [(DataType, (&'static str, i64, i64)); 2] {
    [
        (DataType::Decimal128(10, 2), ("FIXED", 10, 2)),
        (DataType::Decimal128(11, 2), ("FIXED", 11, 2)),
    ]
}

fn warehouse_column(name: &str, data_type: &DataType) -> WarehouseColumn {
    let (_, (type_name, precision, scale)) = fixture_column_types()
        .into_iter()
        .find(|(fixture_type, _)| fixture_type == data_type)
        .expect("every fixture result type is described");
    WarehouseColumn {
        name: name.to_ascii_uppercase(),
        type_code: Some(0),
        type_name: type_name.to_owned(),
        precision: Some(precision),
        scale: Some(scale),
        internal_size: None,
        nullable: Some(true),
        sub_microsecond_checked: false,
    }
}

fn read_arrow(path: &Path) -> ResultSet {
    let reader =
        arrow::ipc::reader::FileReader::try_new(File::open(path).expect("arrow file opened"), None)
            .expect("arrow file reads");
    let schema = reader.schema();
    let batches = reader.collect::<Result<Vec<_>, _>>().expect("batches read");
    ResultSet { schema, batches }
}

fn write_arrow(path: &Path, rows: &ResultSet) -> Vec<u8> {
    let file = File::create(path).expect("arrow file created");
    let mut writer = FileWriter::try_new(file, &rows.schema).expect("arrow writer");
    for batch in &rows.batches {
        writer.write(batch).expect("batch written");
    }
    writer.finish().expect("arrow file finished");
    std::fs::read(path).expect("arrow file read back")
}

/// Sets every value of the last column to 0.01 and rewrites the Arrow file; returns its bytes.
fn rewrite_last_column(results: &Path, hash: &str) -> Vec<u8> {
    let path = results.join(format!("{hash}.arrow"));
    let rows = read_arrow(&path);
    let batch = &rows.batches[0];
    let last = batch.num_columns() - 1;
    let changed: ArrayRef = Arc::new(
        Decimal128Array::from(vec![Some(1); batch.num_rows()])
            .with_data_type(batch.column(last).data_type().clone()),
    );
    let mut columns: Vec<ArrayRef> = batch.columns().to_vec();
    columns[last] = changed;
    let changed_rows = ResultSet {
        schema: rows.schema.clone(),
        batches: vec![RecordBatch::try_new(batch.schema(), columns).expect("same schema")],
    };
    write_arrow(&path, &changed_rows)
}

/// Leaves the result as recorded.
pub(crate) fn untouched(_: &Path, _: &str) {}

/// Changes a value and updates the metadata's Arrow hash to match.
pub(crate) fn value_changed(results: &Path, hash: &str) {
    let bytes = rewrite_last_column(results, hash);
    let metadata_path = results.join(format!("{hash}.json"));
    let mut metadata: ResultMetadata =
        serde_json::from_str(&std::fs::read_to_string(&metadata_path).expect("metadata read"))
            .expect("metadata parses");
    metadata.arrow_sha256 = Some(sha256_hex(&bytes));
    std::fs::write(
        &metadata_path,
        serde_json::to_string_pretty(&metadata).expect("metadata serialises"),
    )
    .expect("metadata written");
}

/// Drops the values: removes the Arrow file and records a types outcome instead.
pub(crate) fn values_dropped(results: &Path, hash: &str) {
    std::fs::remove_file(results.join(format!("{hash}.arrow"))).expect("arrow file removed");
    let metadata_path = results.join(format!("{hash}.json"));
    let mut metadata: ResultMetadata =
        serde_json::from_str(&std::fs::read_to_string(&metadata_path).expect("metadata read"))
            .expect("metadata parses");
    metadata.outcome = RecordedOutcome::Types;
    metadata.arrow_sha256 = None;
    std::fs::write(
        &metadata_path,
        serde_json::to_string_pretty(&metadata).expect("metadata serialises"),
    )
    .expect("metadata written");
}

/// Records a warehouse error in place of the result.
pub(crate) fn errored(results: &Path, hash: &str) {
    let metadata_path = results.join(format!("{hash}.json"));
    let mut metadata: ResultMetadata =
        serde_json::from_str(&std::fs::read_to_string(&metadata_path).expect("metadata read"))
            .expect("metadata parses");
    metadata.outcome = RecordedOutcome::Error;
    metadata.columns = Vec::new();
    metadata.row_count = None;
    metadata.error = Some(RecordedFailure {
        environment: None,
        errno: Some(100_071),
        sqlstate: Some("22000".to_owned()),
        message: None,
    });
    std::fs::write(
        &metadata_path,
        serde_json::to_string_pretty(&metadata).expect("metadata serialises"),
    )
    .expect("metadata written");
}

/// Records, in place of the result, an error answering the recording's environment rather than the case.
pub(crate) fn errored_by_environment(results: &Path, hash: &str) {
    errored(results, hash);
    [results.join(format!("{hash}.arrow"))]
        .into_iter()
        .filter(|arrow| arrow.exists())
        .for_each(|arrow| std::fs::remove_file(arrow).expect("Arrow file removed"));
    edit_metadata(results, hash, |metadata| {
        metadata.arrow_sha256 = None;
        metadata.error.iter_mut().for_each(|error| {
            error.environment =
                Some("the warehouse has not enabled a feature the case uses".to_owned());
        });
    });
}

/// Records a pinned parameter with another effective value than the profile pins.
pub(crate) fn pinned_value_changed(results: &Path, hash: &str) {
    edit_metadata(results, hash, |metadata| {
        metadata
            .effective_parameters
            .get_or_insert_with(BTreeMap::new)
            .insert(
                "DATE_OUTPUT_FORMAT".to_owned(),
                Some("DD/MM/YYYY".to_owned()),
            );
    });
}

/// Drops the effective parameters, as in a result recorded before pinning.
pub(crate) fn recorded_before_pinning(results: &Path, hash: &str) {
    edit_metadata(results, hash, |metadata| {
        metadata.effective_parameters = None;
        metadata.parameters_sha256 = None;
    });
}

/// Account defaults with `DATE_OUTPUT_FORMAT` and `TIMEZONE` set to these values.
pub(crate) fn defaults_with((date_format, time_zone): (&str, &str)) -> SessionDefaults {
    SessionDefaults {
        format: 1,
        recorder: STAND_IN_RECORDER.to_owned(),
        recorded_at: "1970-01-01T00:00:00Z".to_owned(),
        parameters: BTreeMap::from([
            ("DATE_OUTPUT_FORMAT".to_owned(), date_format.to_owned()),
            ("TIMEZONE".to_owned(), time_zone.to_owned()),
        ]),
        parameters_sha256: STAND_IN_PARAMETERS_SHA256.to_owned(),
        fixture_schema: BTreeMap::new(),
    }
}

fn edit_metadata(results: &Path, hash: &str, change: impl Fn(&mut ResultMetadata)) {
    let metadata_path = results.join(format!("{hash}.json"));
    let mut metadata: ResultMetadata =
        serde_json::from_str(&std::fs::read_to_string(&metadata_path).expect("metadata read"))
            .expect("metadata parses");
    change(&mut metadata);
    std::fs::write(
        &metadata_path,
        serde_json::to_string_pretty(&metadata).expect("metadata serialises"),
    )
    .expect("metadata written");
}

/// Changes a value without touching the metadata.
pub(crate) fn arrow_edited(results: &Path, hash: &str) {
    rewrite_last_column(results, hash);
}

fn record_stand_in(pending: &PendingCase, results: &Path) {
    let settings = ReplaySettings {
        time_zone: "UTC".to_owned(),
        null_order: "nulls_last_on_asc_first_on_desc".to_owned(),
    };
    let rows = replay_on_engine((&[], &pending.source_sql), None, &settings)
        .expect("DuckDB runs the case");
    let keeps_values = pending.values != Some(false);
    let arrow_path = results.join(format!("{}.arrow", pending.case_hash));
    let arrow_sha256 = keeps_values.then(|| sha256_hex(&write_arrow(&arrow_path, &rows)));
    let metadata = ResultMetadata {
        format: 1,
        case_hash: pending.case_hash.clone(),
        outcome: [RecordedOutcome::Types, RecordedOutcome::Rows][usize::from(keeps_values)],
        recorder: STAND_IN_RECORDER.to_owned(),
        connector: STAND_IN_RECORDER.to_owned(),
        query_id_sha256: None,
        warehouse_version: STAND_IN_RECORDER.to_owned(),
        duckdb_version: pending.duckdb_version.clone(),
        recorded_at: "1970-01-01T00:00:00Z".to_owned(),
        session_parameters: pending.session_parameters.clone(),
        effective_parameters: Some(
            pending
                .session_parameters
                .iter()
                .chain(&pending.pinned_parameters)
                .map(|(key, value)| (key.clone(), Some(value.text())))
                .collect(),
        ),
        parameters_sha256: Some(STAND_IN_PARAMETERS_SHA256.to_owned()),
        columns: rows
            .schema
            .fields()
            .iter()
            .map(|field| warehouse_column(field.name(), field.data_type()))
            .collect(),
        row_count: Some(
            rows.batches
                .iter()
                .map(RecordBatch::num_rows)
                .sum::<usize>() as u64,
        ),
        arrow_sha256,
        error: None,
        source_dialect: EvidenceDialect::default(),
        result_format: None,
        clock: None,
    };
    std::fs::write(
        results.join(format!("{}.json", pending.case_hash)),
        serde_json::to_string_pretty(&metadata).expect("metadata serialises"),
    )
    .expect("metadata written");
}

/// Writes pending files, records DuckDB stand-ins for them, tampers with one, and verifies.
pub(crate) fn round_trip(tampering: Tampering, tampered: &str) -> RoundTrip {
    round_trip_with_defaults((tampering, tampered), None)
}

/// As `round_trip`, with the account's session defaults recorded as `defaults`.
pub(crate) fn round_trip_with_defaults(
    tampering: (Tampering, &str),
    defaults: Option<SessionDefaults>,
) -> RoundTrip {
    round_trip_converted(tampering, defaults, &UnchangedSqlForTests)
}

/// As `round_trip_with_defaults`, verifying with `converter`.
pub(crate) fn round_trip_converted(
    tampering: (Tampering, &str),
    defaults: Option<SessionDefaults>,
    converter: &dyn CaseConverter,
) -> RoundTrip {
    let (pending_before, pending_after, report) = verified(tampering, defaults, converter);
    RoundTrip {
        pending_before,
        pending_after,
        unproven_sessions: report.unproven_sessions,
        verdicts: report
            .cases
            .iter()
            .map(|case| {
                serde_json::to_value(&case.verdict).expect("verdict serialises")["verdict"]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned()
            })
            .collect(),
    }
}

/// The reason of each failed verdict of a round trip, in the cases' order.
pub(crate) fn failure_reasons(
    tampering: (Tampering, &str),
    converter: &dyn CaseConverter,
) -> Vec<String> {
    let (_, _, report) = verified(tampering, None, converter);
    report
        .cases
        .iter()
        .filter_map(|case| {
            serde_json::to_value(&case.verdict).expect("verdict serialises")["reason"]
                .as_str()
                .map(str::to_owned)
        })
        .collect()
}

/// Records the stand-in result as DuckDB's, as the reverse arm records it.
pub(crate) fn recorded_by_duckdb(results: &Path, hash: &str) {
    edit_metadata(results, hash, |metadata| {
        metadata.source_dialect = EvidenceDialect::Duckdb;
    });
}

/// Writes pending files, records DuckDB stand-ins for them, tampers with one, and verifies: the pending counts before and after, and the report.
fn verified(
    (tampering, tampered): (Tampering, &str),
    defaults: Option<SessionDefaults>,
    converter: &dyn CaseConverter,
) -> (usize, usize, VerifyReport) {
    let directory = tempfile::tempdir().expect("temporary directory");
    let root = directory.path();
    let cases_dir = root.join("cases").join("numeric");
    std::fs::create_dir_all(&cases_dir).expect("cases directory");
    std::fs::write(cases_dir.join("addition.toml"), CASE_FILE).expect("case file");
    std::fs::write(cases_dir.join("remainder.toml"), EQUIVALENCE_FILE).expect("case file");
    std::fs::write(root.join("sqlbabel.toml"), POLICY).expect("policy written");
    let results = root.join("results");
    let pending_dir = root.join("pending");
    std::fs::create_dir_all(&results).expect("results directory");
    let policy = load_policy(&root.join("sqlbabel.toml")).expect("the test policy is valid");
    let cases = load_cases(&root.join("cases"), &policy).expect("cases load");
    let before = write_pending(&cases, &results, &pending_dir, "v2.0.0").expect("pending written");
    let mut pending: BTreeMap<String, PendingCase> = BTreeMap::new();
    for entry in std::fs::read_dir(&pending_dir)
        .expect("pending listed")
        .flatten()
    {
        let text = std::fs::read_to_string(entry.path()).expect("pending read");
        let case: PendingCase = serde_json::from_str(&text).expect("pending parses");
        pending.insert(case.case_reference.clone(), case);
    }
    for case in pending.values() {
        record_stand_in(case, &results);
    }
    tampering(&results, &pending[tampered].case_hash);
    let after = write_pending(&cases, &results, &pending_dir, "v2.0.0").expect("pending rewritten");
    let report = verify_cases(VerifyInputs {
        cases: &cases,
        results: &results,
        policy: &policy,
        converter,
        claims: &[],
        failure_modes: &FailureModes::new(),
        audit_results: None,
        session_defaults: defaults.as_ref(),
        replay_cache: None,
    })
    .expect("verify runs");
    (before.written, after.written, report)
}

/// The test policy.
pub(crate) fn test_policy() -> Policy {
    let directory = tempfile::tempdir().expect("temporary directory");
    let path = directory.path().join("sqlbabel.toml");
    std::fs::write(&path, POLICY).expect("policy written");
    load_policy(&path).expect("the test policy is valid")
}

/// The repository's own policy.
pub(crate) fn repository_policy() -> Policy {
    evidence_policy().clone()
}

/// One nullable column `T` of `data_type` holding `array`.
pub(crate) fn result_set(data_type: DataType, array: ArrayRef) -> ResultSet {
    let schema = Arc::new(Schema::new(vec![Field::new("T", data_type, true)]));
    let batch = RecordBatch::try_new(Arc::clone(&schema), vec![array]).expect("batch");
    ResultSet {
        schema,
        batches: vec![batch],
    }
}

/// The first nanosecond timestamp of `rows`.
pub(crate) fn floored_nanos(rows: &ResultSet) -> i64 {
    rows.batches[0]
        .column(0)
        .as_any()
        .downcast_ref::<TimestampNanosecondArray>()
        .expect("nanosecond timestamps")
        .value(0)
}

/// Whether a recorded `sqlstate` error fails the case, and whether it matches a refusal of it.
pub(crate) fn compile_error_judgement_for(
    sqlstate: &str,
    declared: bool,
    with_setup: bool,
) -> (bool, bool) {
    let case = compile_error_case(declared, with_setup);
    let recorded = RecordedFailure {
        environment: None,
        errno: Some(1003),
        sqlstate: Some(sqlstate.to_owned()),
        message: None,
    };
    (
        undeclared_compile_error(&case, Some(&recorded)).is_some(),
        rejected_at_compile_time(&case, Some(&recorded), &[]),
    )
}

pub(crate) fn parameter_rejection_for(
    dialect: EvidenceDialect,
    declared: bool,
    state: &str,
    errno: i64,
    message: &str,
) -> bool {
    let mut case = compile_error_case(declared, false);
    case.source_dialect = dialect;
    let recorded = RecordedFailure {
        environment: None,
        errno: Some(errno),
        sqlstate: Some(state.to_owned()),
        message: Some(message.to_owned()),
    };
    rejected_at_compile_time(&case, Some(&recorded), &[])
}

/// Whether a refusal for `reason` matches a declared compile error recorded with `message` and no SQLSTATE.
pub(crate) fn unclassed_rejection_for(
    dialect: EvidenceDialect,
    message: &str,
    reason: &str,
) -> bool {
    let mut case = compile_error_case(true, false);
    case.source_dialect = dialect;
    let recorded = RecordedFailure {
        environment: None,
        errno: None,
        sqlstate: None,
        message: Some(message.to_owned()),
    };
    rejected_at_compile_time(&case, Some(&recorded), &[reason.to_owned()])
}

/// A case whose compile error is `declared`, creating a function first `with_setup`.
fn compile_error_case(declared: bool, with_setup: bool) -> LoadedCase {
    LoadedCase {
        reference: "orders.toml#order_total".to_owned(),
        description: String::new(),
        category: String::new(),
        construct: String::new(),
        session_profile: String::new(),
        session_parameters: BTreeMap::new(),
        pinned_parameters: BTreeMap::new(),
        fixture_schema: BTreeMap::new(),
        source_sql: String::new(),
        query_sql: String::new(),
        order: RowOrder::Ordered,
        hash: String::new(),
        role: CaseRole::Conversion,
        expected_divergence: None,
        family: None,
        values: true,
        compile_error: declared,
        expected_error: false,
        functions: Vec::new(),
        overrides: Vec::new(),
        setup_sql: [String::from(
            "CREATE FUNCTION order_total() RETURNS NUMBER AS $$ 1 $$",
        )]
        .into_iter()
        .take(usize::from(with_setup))
        .collect(),
        setup: Vec::new(),
        inputs: Vec::new(),
        row_sources: Vec::new(),
        source_dialect: Default::default(),
        effect: None,
        bindings: Vec::new(),
        clock: None,
    }
}

const EFFECT_FILE: &str = r#"
category = "translation"
construct = "statement:dml"
session_profile = "pg-default-v1"

[[case]]
id = "insert"
description = "INSERT adds a row."
columns = []
rows = []
setup = ["CREATE TABLE t (a integer)", "INSERT INTO t VALUES (1)"]
tags = ["effect", "type-combination"]

[case.effect]
statements = ["INSERT INTO t VALUES (2)"]
state = [{ table = "t" }]

[[case]]
id = "returning"
description = "INSERT ... RETURNING adds two rows and returns them."
columns = []
rows = []
setup = ["CREATE TABLE t (a integer)", "INSERT INTO t VALUES (1)"]
tags = ["effect", "type-combination"]

[case.effect]
statements = ["INSERT INTO t VALUES (2), (5) RETURNING a"]
returning = true
state = [{ table = "t" }]

[[case]]
id = "add_column"
description = "ADD COLUMN with a default fills the existing rows."
columns = []
rows = []
setup = ["CREATE TABLE t (a integer)", "INSERT INTO t VALUES (1)"]
tags = ["effect", "type-combination"]

[case.effect]
statements = ["ALTER TABLE t ADD COLUMN b integer DEFAULT 7"]
state = [{ table = "t" }]

[[case]]
id = "declared_unchanged"
description = "A case declaring no change whose statement changes the table."
columns = []
rows = []
setup = ["CREATE TABLE t (a integer)"]
tags = ["effect", "type-combination"]

[case.effect]
statements = ["INSERT INTO t VALUES (3)"]
unchanged = true
state = [{ table = "t" }]

[[case]]
id = "two_errors"
description = "Two statements both engines reject, the second for another reason than the first."
columns = []
rows = []
setup = ["CREATE TABLE t (a integer)"]
tags = ["effect", "type-combination"]

[case.effect]
statements = ["INSERT INTO t VALUES (99999999999)", "INSERT INTO t VALUES ('x')"]
unchanged = true
state = [{ table = "t" }]

[[case]]
id = "not_a_number"
description = "A statement DuckDB rejects as text no integer reads."
columns = []
rows = []
setup = ["CREATE TABLE t (a integer)"]
tags = ["effect", "type-combination"]

[case.effect]
statements = ["INSERT INTO t VALUES ('x')"]
unchanged = true
state = [{ table = "t" }]

[[case]]
id = "select_rows"
description = "A SELECT whose rows the case compares, leaving the table as it is."
columns = []
rows = []
setup = ["CREATE TABLE t (a integer)", "INSERT INTO t VALUES (1), (3)"]
tags = ["effect", "type-combination"]

[case.effect]
statements = ["SELECT a FROM t"]
unchanged = true
returning = true
state = [{ table = "t" }]

[[case]]
id = "ordered_rows"
description = "A SELECT whose rows the case compares in the order it fixes, as a DESCRIBE lists columns in order."
columns = []
rows = []
order = "ordered"
setup = ["CREATE TABLE t (a integer)", "INSERT INTO t VALUES (3), (1)"]
tags = ["effect", "type-combination"]

[case.effect]
statements = ["SELECT a FROM t ORDER BY a"]
unchanged = true
returning = true
state = [{ table = "t" }]

[[case]]
id = "duplicate_key"
description = "A statement DuckDB rejects with a Constraint Error, inserting a key the table holds."
columns = []
rows = []
setup = ["CREATE TABLE t (a integer PRIMARY KEY)", "INSERT INTO t VALUES (1)"]
tags = ["effect", "type-combination"]

[case.effect]
statements = ["INSERT INTO t VALUES (1)"]
unchanged = true
state = [{ table = "t" }]
"#;

/// The effect case whose receipt the effect tamperings alter.
pub(crate) const TAMPERED_INSERT: &str = "translation/dml.toml#insert";
/// The effect case whose statement returns the rows it inserts, which its receipt records.
pub(crate) const TAMPERED_RETURNING: &str = "translation/dml.toml#returning";
/// The effect case whose statement adds a column, which DuckDB answers with no count.
pub(crate) const TAMPERED_ADD_COLUMN: &str = "translation/dml.toml#add_column";
/// The effect case whose two statements raise: a numeric overflow, then text that is no integer.
pub(crate) const TWO_ERRORS: &str = "translation/dml.toml#two_errors";
/// The effect case whose one statement DuckDB rejects with a Conversion Error.
pub(crate) const NOT_A_NUMBER: &str = "translation/dml.toml#not_a_number";
/// The effect case whose one statement is a SELECT whose rows its receipt records.
pub(crate) const SELECT_ROWS: &str = "translation/dml.toml#select_rows";
/// The effect case whose one statement is a SELECT whose rows its receipt records in the order the case fixes.
pub(crate) const ORDERED_ROWS: &str = "translation/dml.toml#ordered_rows";
/// The effect case whose one statement DuckDB rejects with a Constraint Error.
pub(crate) const DUPLICATE_KEY: &str = "translation/dml.toml#duplicate_key";
/// The rule the test effect conversion cites, declaring a numeric overflow.
pub(crate) const EFFECT_TEST_RULE: &str = "test.effect";
/// The SQLSTATE the stand-in recorder gives every statement that raises: PostgreSQL's numeric overflow.
const STAND_IN_SQLSTATE: &str = "22003";

/// `rows` with every column cast to text, as PostgreSQL's evidence keeps them, and each column described as PostgreSQL's `INT4`.
fn as_postgres_text(rows: &ResultSet) -> (ResultSet, Vec<WarehouseColumn>) {
    let fields: Vec<Field> = rows
        .schema
        .fields()
        .iter()
        .map(|field| Field::new(field.name(), DataType::Utf8, true))
        .collect();
    let schema = Arc::new(Schema::new(fields));
    let batches = rows
        .batches
        .iter()
        .map(|batch| {
            let columns: Vec<ArrayRef> = batch
                .columns()
                .iter()
                .map(|column| arrow::compute::cast(column, &DataType::Utf8).expect("cast to text"))
                .collect();
            RecordBatch::try_new(schema.clone(), columns).expect("text batch")
        })
        .collect();
    let columns = rows
        .schema
        .fields()
        .iter()
        .map(|field| WarehouseColumn {
            name: field.name().clone(),
            type_code: None,
            type_name: "INT4".to_owned(),
            precision: None,
            scale: None,
            internal_size: None,
            nullable: Some(true),
            sub_microsecond_checked: false,
        })
        .collect();
    (ResultSet { schema, batches }, columns)
}

/// The stand-in receipt's outcome of a statement DuckDB completed: its count, the rows it returned with their count, or none for an `ALTER TABLE`.
fn done_outcome(
    outcome: &ReplayedStatement,
    statement: &str,
    returned: Option<ProbeRows>,
) -> StatementOutcome {
    let Some(rows) = returned else {
        return counted_outcome(outcome, statement);
    };
    StatementOutcome {
        outcome: StatementResult::Done,
        affected_rows: Some(rows.row_count),
        command: statement.split_whitespace().next().map(str::to_owned),
        error: None,
        returned: Some(rows),
        no_result_set: false,
    }
}

/// The stand-in receipt's outcome of a statement DuckDB completed without returning rows: its count, or none for an `ALTER TABLE`.
fn counted_outcome(outcome: &ReplayedStatement, statement: &str) -> StatementOutcome {
    let ReplayedStatement::Counted(count) = outcome else {
        assert_eq!(
            outcome,
            &ReplayedStatement::Uncounted,
            "the stand-in statements report a count, none or an error"
        );
        return StatementOutcome {
            outcome: StatementResult::Done,
            affected_rows: None,
            command: Some("ALTER TABLE".to_owned()),
            error: None,
            returned: None,
            no_result_set: false,
        };
    };
    StatementOutcome {
        outcome: StatementResult::Done,
        affected_rows: Some(*count),
        command: statement.split_whitespace().next().map(str::to_owned),
        error: None,
        returned: None,
        no_result_set: false,
    }
}

/// `rows` written as PostgreSQL text to `path`, as the receipt names them.
fn written_rows(path: &Path, rows: &ResultSet) -> ProbeRows {
    let (text, columns) = as_postgres_text(rows);
    let bytes = write_arrow(path, &text);
    ProbeRows {
        columns,
        row_count: text
            .batches
            .iter()
            .map(RecordBatch::num_rows)
            .sum::<usize>() as u64,
        arrow_sha256: sha256_hex(&bytes),
        bytes_billed: None,
    }
}

/// Records a DuckDB stand-in receipt for `case`, its probes kept as PostgreSQL text.
fn record_effect_stand_in(case: &LoadedCase, results: &Path) {
    let converted = UnchangedEffectsForTests { dropping: false }.convert_effect(case);
    let EffectConversion::Converted {
        setup,
        statements,
        probes,
        ..
    } = converted
    else {
        panic!("the test converter converts every effect case");
    };
    let settings = ReplaySettings {
        time_zone: "UTC".to_owned(),
        null_order: "nulls_last_on_asc_first_on_desc".to_owned(),
    };
    let replay = replay_effect((&setup, &statements, &probes), &settings).expect("DuckDB runs it");
    let returning = case.effect.as_ref().is_some_and(|effect| effect.returning);
    let outcomes = replay
        .outcomes
        .iter()
        .zip(&statements)
        .zip(&replay.returned)
        .enumerate()
        .map(|(index, ((outcome, statement), rows))| {
            let ReplayedStatement::Raised(error) = outcome else {
                let returned = rows.as_ref().filter(|_| returning).map(|rows| {
                    written_rows(&results.join(format!("{}.s{index}.arrow", case.hash)), rows)
                });
                return done_outcome(outcome, statement, returned);
            };
            StatementOutcome {
                outcome: StatementResult::Error,
                affected_rows: None,
                command: None,
                error: Some(RecordedFailure {
                    environment: None,
                    errno: None,
                    sqlstate: Some(STAND_IN_SQLSTATE.to_owned()),
                    message: Some(error.clone()),
                }),
                returned: None,
                no_result_set: false,
            }
        })
        .collect();
    let mut receipt_probes = Vec::new();
    for (index, (before, after)) in replay.before.iter().zip(&replay.after).enumerate() {
        let written = |phase: &str, rows: &ResultSet| {
            written_rows(
                &results.join(format!("{}.p{index}.{phase}.arrow", case.hash)),
                rows,
            )
        };
        let before = written("before", before);
        let after = written("after", after);
        receipt_probes.push(ProbeReceipt { before, after });
    }
    let parts = effect_parts(case).expect("an effect case");
    let receipt = EffectReceipt {
        format: 1,
        case_hash: case.hash.clone(),
        statements_sha256: parts.statements_sha256,
        setup_sha256: parts.setup_sha256,
        state_sha256: parts.state_sha256,
        parameters_sha256: parts.parameters_sha256,
        outcomes,
        probes: receipt_probes,
        returned_normalisation: None,
    };
    std::fs::write(
        results.join(format!("{}.effect.json", case.hash)),
        serde_json::to_string_pretty(&receipt).expect("receipt serialises"),
    )
    .expect("receipt written");
    let metadata = ResultMetadata {
        format: 1,
        case_hash: case.hash.clone(),
        outcome: RecordedOutcome::Effect,
        recorder: STAND_IN_RECORDER.to_owned(),
        connector: STAND_IN_RECORDER.to_owned(),
        query_id_sha256: None,
        warehouse_version: STAND_IN_RECORDER.to_owned(),
        duckdb_version: "v2.0.0".to_owned(),
        recorded_at: "1970-01-01T00:00:00Z".to_owned(),
        session_parameters: case.session_parameters.clone(),
        effective_parameters: Some(
            case.session_parameters
                .iter()
                .chain(&case.pinned_parameters)
                .map(|(key, value)| (key.clone(), Some(value.text())))
                .collect(),
        ),
        parameters_sha256: Some(STAND_IN_PARAMETERS_SHA256.to_owned()),
        columns: Vec::new(),
        row_count: None,
        arrow_sha256: None,
        error: None,
        source_dialect: EvidenceDialect::Postgres,
        result_format: None,
        clock: None,
    };
    std::fs::write(
        results.join(format!("{}.json", case.hash)),
        serde_json::to_string_pretty(&metadata).expect("metadata serialises"),
    )
    .expect("metadata written");
}

/// Records PostgreSQL's duplicate-key SQLSTATE as the first statement's error, where it completed.
pub(crate) fn receipt_raised_unique_violation(results: &Path, hash: &str) {
    edit_receipt(results, hash, |receipt| {
        receipt.outcomes[0] = StatementOutcome {
            outcome: StatementResult::Error,
            affected_rows: None,
            command: None,
            error: Some(RecordedFailure {
                errno: None,
                sqlstate: Some("23505".to_owned()),
                message: Some(
                    "duplicate key value violates unique constraint \"t_pkey\"".to_owned(),
                ),
                environment: None,
            }),
            returned: None,
            no_result_set: false,
        };
    });
}

/// Records PostgreSQL's invalid-reference SQLSTATE, a compilation error, as the first statement's error, where it completed.
pub(crate) fn receipt_raised_invalid_reference(results: &Path, hash: &str) {
    edit_receipt(results, hash, |receipt| {
        receipt.outcomes[0] = StatementOutcome {
            outcome: StatementResult::Error,
            affected_rows: None,
            command: None,
            error: Some(RecordedFailure {
                errno: None,
                sqlstate: Some("42P01".to_owned()),
                message: Some("invalid reference to FROM-clause entry for table \"d\"".to_owned()),
                environment: None,
            }),
            returned: None,
            no_result_set: false,
        };
    });
}

/// Gives every recorded error PostgreSQL's invalid-reference SQLSTATE, a compilation error.
pub(crate) fn receipt_errors_invalid_reference(results: &Path, hash: &str) {
    receipt_errors_as(results, hash, "42P01");
}

/// Gives every recorded error PostgreSQL's duplicate-key SQLSTATE.
pub(crate) fn receipt_errors_unique_violation(results: &Path, hash: &str) {
    receipt_errors_as(results, hash, "23505");
}

/// Gives every recorded error PostgreSQL's foreign-key SQLSTATE, which no kind maps.
pub(crate) fn receipt_errors_foreign_key_violation(results: &Path, hash: &str) {
    receipt_errors_as(results, hash, "23503");
}

/// Gives every recorded error `sqlstate`.
fn receipt_errors_as(results: &Path, hash: &str, sqlstate: &str) {
    edit_receipt(results, hash, |receipt| {
        for error in receipt
            .outcomes
            .iter_mut()
            .filter_map(|outcome| outcome.error.as_mut())
        {
            error.sqlstate = Some(sqlstate.to_owned());
        }
    });
}

/// Changes `hash`'s receipt with `change`.
fn edit_receipt(results: &Path, hash: &str, change: impl Fn(&mut EffectReceipt)) {
    let path = results.join(format!("{hash}.effect.json"));
    let mut receipt: EffectReceipt =
        serde_json::from_str(&std::fs::read_to_string(&path).expect("receipt read"))
            .expect("receipt parses");
    change(&mut receipt);
    std::fs::write(
        &path,
        serde_json::to_string_pretty(&receipt).expect("receipt serialises"),
    )
    .expect("receipt written");
}

pub(crate) fn receipt_statements_edited(results: &Path, hash: &str) {
    edit_receipt(results, hash, |receipt| {
        receipt.statements_sha256 = "0".repeat(64)
    });
}

pub(crate) fn receipt_setup_edited(results: &Path, hash: &str) {
    edit_receipt(results, hash, |receipt| {
        receipt.setup_sha256 = "0".repeat(64)
    });
}

pub(crate) fn receipt_parameters_edited(results: &Path, hash: &str) {
    edit_receipt(results, hash, |receipt| {
        receipt.parameters_sha256 = "0".repeat(64)
    });
}

pub(crate) fn receipt_probes_edited(results: &Path, hash: &str) {
    edit_receipt(results, hash, |receipt| {
        receipt.state_sha256 = "0".repeat(64)
    });
}

pub(crate) fn receipt_probe_dropped(results: &Path, hash: &str) {
    edit_receipt(results, hash, |receipt| {
        receipt.probes.pop();
    });
}

/// Replaces the rows the first statement returned with others of the same column, leaving the table's state as recorded.
pub(crate) fn receipt_returned_changed(results: &Path, hash: &str) {
    let connection = duckdb::Connection::open_in_memory().expect("DuckDB opens");
    let mut statement = connection
        .prepare("SELECT 2 AS a UNION ALL SELECT 6")
        .expect("the rows prepare");
    let arrow = statement.query_arrow([]).expect("the rows run");
    let rows = ResultSet {
        schema: arrow.get_schema(),
        batches: arrow.collect(),
    };
    let written = written_rows(&results.join(format!("{hash}.s0.arrow")), &rows);
    edit_receipt(results, hash, |receipt| {
        receipt.outcomes[0].returned = Some(written.clone());
    });
}

/// Records the rows the first statement returned, 1 and 3, in the other order, as a DESCRIBE listing two columns swapped.
pub(crate) fn receipt_returned_swapped(results: &Path, hash: &str) {
    let connection = duckdb::Connection::open_in_memory().expect("DuckDB opens");
    let mut statement = connection
        .prepare("SELECT a FROM (VALUES (3, 1), (1, 2)) AS v (a, k) ORDER BY k")
        .expect("the rows prepare");
    let arrow = statement.query_arrow([]).expect("the rows run");
    let rows = ResultSet {
        schema: arrow.get_schema(),
        batches: arrow.collect(),
    };
    let written = written_rows(&results.join(format!("{hash}.s0.arrow")), &rows);
    edit_receipt(results, hash, |receipt| {
        receipt.outcomes[0].returned = Some(written.clone());
    });
}

/// Declares how the receipt wrote names in returned rows, for a case that records none.
pub(crate) fn receipt_normalisation_added(results: &Path, hash: &str) {
    edit_receipt(results, hash, |receipt| {
        receipt.returned_normalisation = Some(ReturnedNormalisation::CaseNames);
    });
}

/// Drops the rows the first statement returned from the receipt.
pub(crate) fn receipt_returned_dropped(results: &Path, hash: &str) {
    edit_receipt(results, hash, |receipt| receipt.outcomes[0].returned = None);
}

/// Says the first statement returned no result set, dropping any rows the receipt held for it.
pub(crate) fn receipt_no_result_set(results: &Path, hash: &str) {
    edit_receipt(results, hash, |receipt| {
        receipt.outcomes[0].returned = None;
        receipt.outcomes[0].no_result_set = true;
    });
}

pub(crate) fn receipt_count_changed(results: &Path, hash: &str) {
    edit_receipt(results, hash, |receipt| {
        receipt.outcomes[0].affected_rows = Some(2)
    });
}

/// Makes the recorded state after the statements the one before them, so the receipt shows no effect.
pub(crate) fn receipt_shows_no_change(results: &Path, hash: &str) {
    std::fs::copy(
        results.join(format!("{hash}.p0.before.arrow")),
        results.join(format!("{hash}.p0.after.arrow")),
    )
    .expect("probe copied");
    edit_receipt(results, hash, |receipt| {
        receipt.probes[0].after = receipt.probes[0].before.clone();
    });
}

/// Records DuckDB stand-in receipts for the effect cases, tampers with `tampered`'s, and verifies; each case's reference, verdict and reason.
pub(crate) fn effect_round_trip(
    (tampering, tampered): (ReceiptTampering, &str),
    dropping: bool,
) -> Vec<(String, String, String, String)> {
    let directory = tempfile::tempdir().expect("temporary directory");
    let root = directory.path();
    let cases_dir = root.join("cases").join("translation");
    std::fs::create_dir_all(&cases_dir).expect("cases directory");
    std::fs::write(cases_dir.join("dml.toml"), EFFECT_FILE).expect("case file");
    let policy_path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("sqlbabel-policy")
        .join("policy-postgres.toml");
    let policy = load_policy(&policy_path).expect("the PostgreSQL policy is valid");
    let cases = load_cases(&root.join("cases"), &policy).expect("cases load");
    let results = root.join("results");
    std::fs::create_dir_all(&results).expect("results directory");
    for case in &cases {
        record_effect_stand_in(case, &results);
    }
    let hash = &cases
        .iter()
        .find(|case| case.reference == tampered)
        .expect("the tampered case exists")
        .hash;
    tampering(&results, hash);
    let report = verify_cases(VerifyInputs {
        cases: &cases,
        results: &results,
        policy: &policy,
        converter: &UnchangedEffectsForTests { dropping },
        claims: &[],
        failure_modes: &FailureModes::from([(
            EFFECT_TEST_RULE.to_owned(),
            vec![FailureMode {
                kind: ErrorKind::NumericOverflow,
                snowflake: &[],
            }],
        )]),
        audit_results: None,
        session_defaults: None,
        replay_cache: None,
    })
    .expect("verify runs");
    report
        .cases
        .iter()
        .map(|case| {
            let verdict = serde_json::to_value(&case.verdict).expect("verdict serialises");
            (
                case.reference.clone(),
                verdict["verdict"].as_str().unwrap_or_default().to_owned(),
                verdict["reason"].as_str().unwrap_or_default().to_owned(),
                serde_json::to_value(&case.error_check).expect("error check serialises")["outcome"]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned(),
            )
        })
        .collect()
}

/// The Databricks policy's widened 64-bit float columns and its float64 and float32 limits for `test_case`.
pub(crate) fn relied_float_limits(
    test_case: &FloatToleranceTestCase,
) -> (BTreeMap<usize, u64>, u32, u32) {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../sqlbabel-policy/policy-databricks.toml");
    let policy = load_policy(&path).expect("the Databricks policy loads");
    let divergences: BTreeMap<String, BTreeSet<String>> = test_case
        .relied
        .iter()
        .map(|(id, _)| ((*id).to_owned(), BTreeSet::new()))
        .collect();
    let column_divergences: BTreeMap<String, BTreeSet<usize>> = test_case
        .relied
        .iter()
        .filter(|(_, columns)| !columns.is_empty())
        .map(|(id, columns)| ((*id).to_owned(), columns.iter().copied().collect()))
        .collect();
    let provenance = Provenance {
        divergences,
        column_divergences,
        ..Provenance::default()
    };
    let comparator = relied_comparator(&policy, &provenance, test_case.family);
    (
        comparator.float64_column_ulps.clone(),
        comparator.float_ulps.float64,
        comparator.float_ulps.float32,
    )
}

/// 2026-11-30 12:00:00 UTC in microseconds since 1970.
pub(crate) const NOON: i64 = 1_796_040_000_000_000;
/// Microseconds in a day.
pub(crate) const DAY: i64 = 86_400_000_000;

/// The repository's PostgreSQL policy, whose type equalities the clock check reads.
pub(crate) fn postgres_policy() -> Policy {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../sqlbabel-policy/policy-postgres.toml");
    load_policy(&path).expect("the PostgreSQL policy is valid")
}

/// One column `r` of `data_type` holding `value`, then an `INT8` column `n` holding `count`.
pub(crate) fn clock_rows(data_type: &DataType, value: Option<i64>, count: i64) -> ResultSet {
    let array = cast(&Int64Array::from(vec![value]), data_type).expect("a clock column");
    let schema = Arc::new(Schema::new(vec![
        Field::new("r", data_type.clone(), true),
        Field::new("n", DataType::Int64, true),
    ]));
    let counts: ArrayRef = Arc::new(Int64Array::from(vec![count]));
    let batch = RecordBatch::try_new(Arc::clone(&schema), vec![array, counts]).expect("batch");
    ResultSet {
        schema,
        batches: vec![batch],
    }
}

/// A recorded column `name` of the source engine's `type_name`.
fn recorded_column(name: &str, type_name: &str) -> RecordedColumn {
    RecordedColumn {
        name: name.to_owned(),
        snowflake_type: type_name.to_owned(),
        sub_microsecond_checked: false,
    }
}

/// The clock check of `test_case`'s column beside a count, the recording with `readings` and a count of 1, the replay with `replayed_count`, in session `zone`.
pub(crate) fn clock_case_problem(
    test_case: &ClockTestCase,
    (readings, replayed_count, zone): (Option<ClockReadings>, i64, &str),
) -> Option<String> {
    let policy = postgres_policy();
    let (type_name, data_type, precision) = &test_case.column;
    let recorded = RecordedResult {
        columns: vec![
            recorded_column("r", type_name),
            recorded_column("n", "INT8"),
        ],
        rows: clock_rows(data_type, test_case.recorded.0, 1),
    };
    let readings = readings.map(|readings| ClockReadings {
        precisions: vec![*precision, None],
        ..readings
    });
    let replayed = clock_rows(data_type, test_case.replayed.0, replayed_count);
    let (before, after) = test_case.replayed.1;
    clock_problem(
        (&recorded, readings.as_ref()),
        (&replayed, before, after),
        (zone, RowOrder::Ordered, &policy.comparator),
    )
}

/// Readings `before` and `after`, without precisions.
pub(crate) fn clock_readings_between((before_micros, after_micros): (i64, i64)) -> ClockReadings {
    ClockReadings {
        before_micros,
        after_micros,
        precisions: Vec::new(),
    }
}

/// `fragment` when `problem` holds it, else `problem` itself, so comparing with the expected fragment shows the problem on a mismatch.
pub(crate) fn shown_fragment<'a>(
    problem: Option<&'a str>,
    fragment: Option<&'a str>,
) -> Option<&'a str> {
    fragment
        .filter(|fragment| problem.is_some_and(|problem| problem.contains(fragment)))
        .or(problem)
}

/// The clock check of a zoned timestamp between its readings, the recording without readings unless `test_case.recorded_readings`.
pub(crate) fn clock_bound_problem(test_case: &ClockBoundTestCase) -> Option<String> {
    let column = ClockTestCase {
        description: test_case.description,
        column: (
            "TIMESTAMPTZ",
            DataType::Timestamp(TimeUnit::Microsecond, Some("UTC".into())),
            Some(6),
        ),
        recorded: (Some(NOON + 5), (NOON, NOON + 10)),
        replayed: (Some(NOON + 5), (NOON, NOON + 10)),
        expected_problem: test_case.expected_problem,
    };
    let readings = test_case
        .recorded_readings
        .then(|| clock_readings_between(column.recorded.1));
    clock_case_problem(
        &column,
        (readings, test_case.replayed_count, test_case.zone),
    )
}

/// One zoned timestamp column `r` holding `value`.
fn single_timestamp(value: i64) -> ResultSet {
    let zoned = DataType::Timestamp(TimeUnit::Microsecond, Some("UTC".into()));
    let schema = Arc::new(Schema::new(vec![Field::new("r", zoned, true)]));
    let array: ArrayRef =
        Arc::new(TimestampMicrosecondArray::from(vec![Some(value)]).with_timezone("UTC"));
    ResultSet {
        batches: vec![RecordBatch::try_new(Arc::clone(&schema), vec![array]).expect("batch")],
        schema,
    }
}

/// The clock check of a result whose only column is a zoned timestamp, recorded at five microseconds past noon and replayed as `replayed`, both between readings at noon and ten microseconds later.
pub(crate) fn single_clock_problem(replayed: i64) -> Option<String> {
    let policy = postgres_policy();
    let recorded = RecordedResult {
        columns: vec![recorded_column("r", "TIMESTAMPTZ")],
        rows: single_timestamp(NOON + 5),
    };
    let readings = ClockReadings {
        before_micros: NOON,
        after_micros: NOON + 10,
        precisions: vec![Some(6)],
    };
    clock_problem(
        (&recorded, Some(&readings)),
        (&single_timestamp(replayed), NOON, NOON + 10),
        ("UTC", RowOrder::Ordered, &policy.comparator),
    )
}

/// A zoned timestamp `r` at five microseconds past noon, then 64-bit floats `x` and `y`.
fn timestamp_and_floats(x: f64, y: f64) -> ResultSet {
    let zoned = DataType::Timestamp(TimeUnit::Microsecond, Some("UTC".into()));
    let schema = Arc::new(Schema::new(vec![
        Field::new("r", zoned, true),
        Field::new("x", DataType::Float64, true),
        Field::new("y", DataType::Float64, true),
    ]));
    let columns: Vec<ArrayRef> = vec![
        Arc::new(TimestampMicrosecondArray::from(vec![Some(NOON + 5)]).with_timezone("UTC")),
        Arc::new(Float64Array::from(vec![x])),
        Arc::new(Float64Array::from(vec![y])),
    ];
    ResultSet {
        batches: vec![RecordBatch::try_new(Arc::clone(&schema), columns).expect("batch")],
        schema,
    }
}

/// The clock check of a timestamp, then floats recorded as 0.1 and 0.2 and replayed as `x` and `y`, with one unit in the last place allowed in `x`'s column alone.
pub(crate) fn float_clock_problem(x: f64, y: f64) -> Option<String> {
    let mut policy = postgres_policy();
    policy.comparator.float64_column_ulps = BTreeMap::from([(1, 1)]);
    let recorded = RecordedResult {
        columns: vec![
            recorded_column("r", "TIMESTAMPTZ"),
            recorded_column("x", "FLOAT8"),
            recorded_column("y", "FLOAT8"),
        ],
        rows: timestamp_and_floats(0.1, 0.2),
    };
    let readings = ClockReadings {
        before_micros: NOON,
        after_micros: NOON + 10,
        precisions: vec![Some(6), None, None],
    };
    clock_problem(
        (&recorded, Some(&readings)),
        (&timestamp_and_floats(x, y), NOON, NOON + 10),
        ("UTC", RowOrder::Ordered, &policy.comparator),
    )
}

/// The next larger positive 64-bit float: one unit in the last place above `value`.
pub(crate) fn next_float(value: f64) -> f64 {
    f64::from_bits(value.to_bits() + 1)
}

/// A case, with a clock bound when `clock`, whose profile names `TIMEZONE` as `zone` when given, pinned when `pinned` and set otherwise.
pub(crate) fn clock_session_case(clock: bool, (zone, pinned): (Option<&str>, bool)) -> LoadedCase {
    let named = |kept: bool| -> BTreeMap<String, SessionValue> {
        zone.filter(|_| kept)
            .map(|zone| ("TIMEZONE".to_owned(), SessionValue::Text(zone.to_owned())))
            .into_iter()
            .collect()
    };
    let (pinned_parameters, session_parameters) = (named(pinned), named(!pinned));
    LoadedCase {
        reference: "now.toml#h001".to_owned(),
        description: String::new(),
        category: String::new(),
        construct: String::new(),
        session_profile: String::new(),
        session_parameters,
        pinned_parameters,
        fixture_schema: BTreeMap::new(),
        source_sql: String::new(),
        query_sql: String::new(),
        order: RowOrder::Ordered,
        hash: String::new(),
        role: CaseRole::Conversion,
        expected_divergence: None,
        family: None,
        values: true,
        compile_error: false,
        expected_error: false,
        functions: Vec::new(),
        overrides: Vec::new(),
        setup_sql: Vec::new(),
        setup: Vec::new(),
        inputs: Vec::new(),
        row_sources: Vec::new(),
        source_dialect: Default::default(),
        effect: None,
        bindings: Vec::new(),
        clock: clock.then_some(ClockBound::Statement),
    }
}

/// A result's metadata reporting `TIMEZONE` as `zone`, or reporting no effective parameters when `None`.
pub(crate) fn clock_session_metadata(zone: Option<&str>) -> ResultMetadata {
    let metadata = serde_json::json!({
        "format": 1,
        "case_hash": "h",
        "outcome": "rows",
        "recorder": "r",
        "connector": "r",
        "query_id_sha256": null,
        "warehouse_version": "18",
        "duckdb_version": "v2.0.0",
        "recorded_at": "1970-01-01T00:00:00Z",
        "session_parameters": {},
        "effective_parameters": zone.map(|zone| serde_json::json!({ "TIMEZONE": zone })),
        "columns": [],
        "row_count": 1,
        "arrow_sha256": null,
        "error": null,
    });
    serde_json::from_value(metadata).expect("result metadata")
}

/// A divergence judged by its group's members, added to the test policy.
const MEMBERS_DIVERGENCE: &str = r#"
[divergences.any_choice]
constructs = ["fn:ANY_VALUE"]
replay = "warn"
default = "allow"
failure = "member"
reason = "Any value of the group."
"#;

/// The reason verify gives for one query case recorded by a stand-in, bounded by the clock when `clock` and converted relying on a divergence judged by its group's members when `members`; `None` when it passes or is not failed.
pub(crate) fn clock_members_reason((clock, members): (bool, bool)) -> Option<String> {
    let directory = tempfile::tempdir().expect("temporary directory");
    let root = directory.path();
    let cases_dir = root.join("cases").join("numeric");
    std::fs::create_dir_all(&cases_dir).expect("cases directory");
    let bound = ["", "clock = \"statement\"\n"][usize::from(clock)];
    let case_file = format!(
        "category = \"numeric\"\nconstruct = \"fn:ANY_VALUE\"\nsession_profile = \"utc-v1\"\n\n[[case]]\nid = \"clocked\"\ndescription = \"One row.\"\ncolumns = [{{ name = \"a\", type = \"DECIMAL(10,2)\" }}]\nrows = [[\"1.25\"]]\nquery = \"SELECT a FROM input\"\norder = \"bag\"\ntags = [\"null\"]\n{bound}"
    );
    std::fs::write(cases_dir.join("any_value.toml"), case_file).expect("case file");
    std::fs::write(
        root.join("sqlbabel.toml"),
        format!("{POLICY}{MEMBERS_DIVERGENCE}"),
    )
    .expect("policy written");
    let results = root.join("results");
    let pending_dir = root.join("pending");
    std::fs::create_dir_all(&results).expect("results directory");
    let policy = load_policy(&root.join("sqlbabel.toml")).expect("the test policy is valid");
    let cases = load_cases(&root.join("cases"), &policy).expect("cases load");
    write_pending(&cases, &results, &pending_dir, "v2.0.0").expect("pending written");
    for entry in std::fs::read_dir(&pending_dir)
        .expect("pending listed")
        .flatten()
    {
        let text = std::fs::read_to_string(entry.path()).expect("pending read");
        let case: PendingCase = serde_json::from_str(&text).expect("pending parses");
        record_stand_in(&case, &results);
    }
    let report = verify_cases(VerifyInputs {
        cases: &cases,
        results: &results,
        policy: &policy,
        converter: &MembersForTests { members },
        claims: &[],
        failure_modes: &FailureModes::new(),
        audit_results: None,
        session_defaults: None,
        replay_cache: None,
    })
    .expect("verify runs");
    report
        .cases
        .iter()
        .map(|case| serde_json::to_value(&case.verdict).expect("verdict serialises"))
        .find(|verdict| verdict["verdict"] == "failed")
        .and_then(|verdict| verdict["reason"].as_str().map(str::to_owned))
}

/// The one text value a zone probe returns.
pub(crate) fn zone(rows: &ResultSet) -> String {
    let column = rows.batches[0].column(0);
    let texts = column
        .as_any()
        .downcast_ref::<arrow::array::StringArray>()
        .expect("the zone is text");
    texts.value(0).to_owned()
}

/// The cells of a description's facts, one a row, as DuckDB returns them for the given comment, owner, location and time and the replay writes them, with `facts` as a receipt naming its facts: each row's value as text.
pub(crate) fn replayed_facts(
    (comment, owner, location, created): (&str, &str, &str, &str),
    facts: bool,
) -> Vec<String> {
    let connection = duckdb::Connection::open_in_memory().expect("DuckDB opens");
    let query = format!(
        "SELECT info_name, info_value FROM (VALUES (1, 'Catalog Name', 'memory'), (2, 'Namespace Name', 'main'), \
         (3, 'Comment', '{comment}'), (4, 'Owner', '{owner}'), (5, 'Location', '{location}'), \
         (6, 'Created Time', '{created}')) AS v (k, info_name, info_value) ORDER BY k"
    );
    let mut statement = connection.prepare(&query).expect("the rows prepare");
    let arrow = statement.query_arrow([]).expect("the rows run");
    let rows = ResultSet {
        schema: arrow.get_schema(),
        batches: arrow.collect(),
    };
    let written = crate::results::main::with_case_names::with_case_names(&rows, facts)
        .expect("the rows normalise");
    let mut values: Vec<String> = Vec::new();
    for batch in &written.batches {
        for row in 0..batch.num_rows() {
            values.push(
                arrow::util::display::array_value_to_string(batch.column(1), row)
                    .expect("a cell displays"),
            );
        }
    }
    values
}

/// Rows of `est` and `exact` BIGINT columns.
pub(crate) fn estimate_rows(values: &[(i64, i64)]) -> ResultSet {
    let schema = Arc::new(Schema::new(vec![
        Field::new("est", DataType::Int64, true),
        Field::new("exact", DataType::Int64, true),
    ]));
    let column = |pick: fn(&(i64, i64)) -> i64| -> ArrayRef {
        Arc::new(Int64Array::from(
            values.iter().map(pick).collect::<Vec<i64>>(),
        ))
    };
    let batch = RecordBatch::try_new(
        schema.clone(),
        vec![column(|row| row.0), column(|row| row.1)],
    )
    .expect("batch");
    ResultSet {
        schema,
        batches: vec![batch],
    }
}

/// The verdict on `recorded` against `replayed` for a case whose `est` column relies on an estimate at relativeSD 0.05.
pub(crate) fn judged_estimate(
    recorded: &[(i64, i64)],
    replayed: &[(i64, i64)],
    order: RowOrder,
) -> Verdict {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../sqlbabel-policy/policy-databricks.toml");
    let policy = load_policy(&path).expect("the Databricks policy loads");
    let column = |name: &str| RecordedColumn {
        name: name.to_owned(),
        snowflake_type: "BIGINT".to_owned(),
        sub_microsecond_checked: false,
    };
    let recorded = RecordedResult {
        columns: vec![column("est"), column("exact")],
        rows: estimate_rows(recorded),
    };
    let provenance = Provenance {
        divergences: BTreeMap::from([("estimate".to_owned(), BTreeSet::new())]),
        column_divergences: BTreeMap::from([("estimate".to_owned(), BTreeSet::from([0]))]),
        estimates: BTreeSet::from([Estimate::CountDistinct {
            relative_sd: "0.05".to_owned(),
        }]),
        ..Provenance::default()
    };
    estimate_verdict(
        (&recorded, &estimate_rows(replayed)),
        (order, &policy.comparator),
        &provenance,
    )
}

/// Rows of BIGINT columns named `names`, NULL where a value is `None`.
pub(crate) fn named_rows(names: &[&str], rows: &[&[Option<i64>]]) -> ResultSet {
    let schema = Arc::new(Schema::new(
        names
            .iter()
            .map(|name| Field::new(*name, DataType::Int64, true))
            .collect::<Vec<Field>>(),
    ));
    let columns: Vec<ArrayRef> = (0..names.len())
        .map(|column| -> ArrayRef {
            Arc::new(Int64Array::from(
                rows.iter()
                    .map(|row| row[column])
                    .collect::<Vec<Option<i64>>>(),
            ))
        })
        .collect();
    let batch = RecordBatch::try_new(schema.clone(), columns).expect("batch");
    ResultSet {
        schema,
        batches: vec![batch],
    }
}

/// The verdict on `recorded` against `replayed` rows for a receipt of the columns `names`, every one relying on `estimate`.
pub(crate) fn judged_receipt(
    names: &[&str],
    recorded: &[&[Option<i64>]],
    replayed: &[&[Option<i64>]],
    estimate: Estimate,
) -> Verdict {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../sqlbabel-policy/policy-databricks.toml");
    let policy = load_policy(&path).expect("the Databricks policy loads");
    let recorded = RecordedResult {
        columns: names
            .iter()
            .map(|name| RecordedColumn {
                name: (*name).to_owned(),
                snowflake_type: "BIGINT".to_owned(),
                sub_microsecond_checked: false,
            })
            .collect(),
        rows: named_rows(names, recorded),
    };
    let provenance = Provenance {
        divergences: BTreeMap::from([("estimate".to_owned(), BTreeSet::new())]),
        column_divergences: BTreeMap::from([("estimate".to_owned(), (0..names.len()).collect())]),
        estimates: BTreeSet::from([estimate]),
        ..Provenance::default()
    };
    estimate_verdict(
        (&recorded, &named_rows(names, replayed)),
        (RowOrder::Ordered, &policy.comparator),
        &provenance,
    )
}
