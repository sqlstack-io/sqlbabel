//! ClickHouse's text cells read by their canonical type as the values DuckDB holds, or refused.

use std::path::Path;
use std::sync::Arc;

use arrow::datatypes::{DataType, Field, IntervalUnit, TimeUnit};
use sqlbabel_compare::comparison::main::compare_with_replay::compare_with_replay;
use sqlbabel_compare::comparison::models::RowOrder;
use sqlbabel_compare::values::main::canonical_rows::canonical_rows;
use sqlbabel_compare::values::models::CanonicalValue;
use sqlbabel_policy::policy::main::load_policy::load_policy;

use crate::clickhouse::profile::main::clickhouse_evidence::clickhouse_evidence;
use crate::clickhouse::profile::tests::helpers::{
    decoded, naive, number, read, read_recorded, recorded, utc,
};
use crate::clickhouse::profile::tests::test_types::{
    IntegerReplayTestCase, RecordedCellsTestCase, SignedEndpointTestCase,
};
use crate::replay::main::replay_on_engine::replay_on_engine;
use crate::replay::models::ReplaySettings;
use crate::reverse::types::ReverseTarget;

#[test]
fn given_signed_endpoints_when_replayed_then_all_digits_survive() {
    let test_cases = [
        SignedEndpointTestCase {
            description: "minimum signed integer",
            digits: "-170141183460469231731687303715884105728",
            expected_value: i128::MIN,
        },
        SignedEndpointTestCase {
            description: "maximum signed integer",
            digits: "170141183460469231731687303715884105727",
            expected_value: i128::MAX,
        },
    ];
    let settings = ReplaySettings {
        time_zone: "UTC".to_owned(),
        null_order: "nulls_last".to_owned(),
    };
    for test_case in test_cases {
        let sql = format!("SELECT '{}'::HUGEINT AS r", test_case.digits);
        let replay = replay_on_engine((&[], &sql), None, &settings).expect(test_case.description);
        assert_eq!(
            canonical_rows(&replay).expect(test_case.description),
            vec![vec![number(test_case.expected_value, 0)]],
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_wide_integers_when_replayed_then_only_declared_logical_types_match() {
    let test_cases = [
        IntegerReplayTestCase {
            description: "signed integer retains its logical type",
            source: "Int128",
            setup: &[],
            sql: "SELECT 7::HUGEINT AS r",
            expected_match: true,
        },
        IntegerReplayTestCase {
            description: "an actual decimal has no signed integer provenance",
            source: "Int128",
            setup: &[],
            sql: "SELECT 7::DECIMAL(38,0) AS r",
            expected_match: false,
        },
        IntegerReplayTestCase {
            description: "lossless signed bytes do not acquire a decimal equality",
            source: "Decimal(38, 0)",
            setup: &["SET arrow_lossless_conversion = true"],
            sql: "SELECT 7::HUGEINT AS r",
            expected_match: false,
        },
        IntegerReplayTestCase {
            description: "signedness matters on positive inputs",
            source: "UInt128",
            setup: &[],
            sql: "SELECT 7::HUGEINT AS r",
            expected_match: false,
        },
        IntegerReplayTestCase {
            description: "an unsigned result cannot match signed evidence",
            source: "Int128",
            setup: &[],
            sql: "SELECT 7::UHUGEINT AS r",
            expected_match: false,
        },
        IntegerReplayTestCase {
            description: "a one-unit change fails",
            source: "Int128",
            setup: &[],
            sql: "SELECT 8::HUGEINT AS r",
            expected_match: false,
        },
    ];
    let settings = ReplaySettings {
        time_zone: "UTC".to_owned(),
        null_order: "nulls_last".to_owned(),
    };
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../sqlbabel-policy/policy-clickhouse.toml");
    let policy = load_policy(&path).expect("ClickHouse policy");
    for test_case in test_cases {
        let source =
            recorded(test_case.source, &[Some("7")], &[], None).expect(test_case.description);
        let setup: Vec<String> = test_case.setup.iter().map(|sql| sql.to_string()).collect();
        let replay = replay_on_engine((&setup, test_case.sql), None, &settings)
            .expect(test_case.description);
        let comparison =
            compare_with_replay(&source, &replay, RowOrder::Ordered, &policy.comparator);
        assert_eq!(
            comparison.is_ok(),
            test_case.expected_match,
            "{}: {comparison:?}",
            test_case.description
        );
    }
}

#[test]
fn given_ordered_map_evidence_when_read_then_only_distinct_typed_pairs_survive() {
    let pair = |key: &str, value| {
        CanonicalValue::Struct(vec![CanonicalValue::Text(key.to_owned()), number(value, 0)])
    };
    let entries = DataType::Struct(
        vec![
            Field::new("key", DataType::Utf8, false),
            Field::new("value", DataType::UInt8, false),
        ]
        .into(),
    );
    let test_cases = [
        RecordedCellsTestCase {
            description: "pair order is the original insertion order",
            type_name: "Map(String, UInt8)",
            cells: &[Some(r#"[["z","9"],["a","3"]]"#)],
            expected_decoded: decoded(
                "MAP<STRING,UINT8>",
                DataType::Map(Arc::new(Field::new("entries", entries, false)), false),
                vec![CanonicalValue::List(vec![pair("z", 9), pair("a", 3)])],
            ),
        },
        RecordedCellsTestCase {
            description: "a repeated key invalidates the recording",
            type_name: "Map(String, UInt8)",
            cells: &[Some(r#"[["z","9"],["z","3"]]"#)],
            expected_decoded: None,
        },
        RecordedCellsTestCase {
            description: "relabeling an object does not recover lost entries",
            type_name: "Map(String, UInt8)",
            cells: &[Some(r#"{"z":9,"a":3}"#)],
            expected_decoded: None,
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            read_recorded(
                test_case.type_name,
                test_case.cells,
                &[],
                Some("MAP_PAIRS_V1")
            ),
            test_case.expected_decoded,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_clickhouse_text_cells_when_read_then_each_type_decodes_or_fails() {
    let text = |value: &str| CanonicalValue::Text(value.to_owned());
    let timestamp = DataType::Timestamp(TimeUnit::Microsecond, None);
    let instant = DataType::Timestamp(TimeUnit::Microsecond, Some("UTC".into()));
    let test_cases = [
        RecordedCellsTestCase {
            description: "a UInt8 reads to its largest value",
            type_name: "UInt8",
            cells: &[Some("255"), Some("0")],
            expected_decoded: decoded("UINT8", DataType::UInt8, vec![number(255, 0), number(0, 0)]),
        },
        RecordedCellsTestCase {
            description: "a UInt8 beyond its range fails",
            type_name: "UInt8",
            cells: &[Some("256")],
            expected_decoded: None,
        },
        RecordedCellsTestCase {
            description: "a UInt16",
            type_name: "UInt16",
            cells: &[Some("65535")],
            expected_decoded: decoded("UINT16", DataType::UInt16, vec![number(65_535, 0)]),
        },
        RecordedCellsTestCase {
            description: "a UInt32",
            type_name: "UInt32",
            cells: &[Some("4294967295")],
            expected_decoded: decoded("UINT32", DataType::UInt32, vec![number(4_294_967_295, 0)]),
        },
        RecordedCellsTestCase {
            description: "a UInt64, quoted by the server, to its largest value",
            type_name: "UInt64",
            cells: &[Some("18446744073709551615")],
            expected_decoded: decoded(
                "UINT64",
                DataType::UInt64,
                vec![number(18_446_744_073_709_551_615, 0)],
            ),
        },
        RecordedCellsTestCase {
            description: "an Int8 to its smallest value",
            type_name: "Int8",
            cells: &[Some("-128")],
            expected_decoded: decoded("INT8", DataType::Int8, vec![number(-128, 0)]),
        },
        RecordedCellsTestCase {
            description: "an Int16",
            type_name: "Int16",
            cells: &[Some("-32768")],
            expected_decoded: decoded("INT16", DataType::Int16, vec![number(-32_768, 0)]),
        },
        RecordedCellsTestCase {
            description: "a Nullable(Int32) is an INT32 holding NULL",
            type_name: "Nullable(Int32)",
            cells: &[Some("-2147483648"), None],
            expected_decoded: decoded(
                "INT32",
                DataType::Int32,
                vec![number(-2_147_483_648, 0), CanonicalValue::Null],
            ),
        },
        RecordedCellsTestCase {
            description: "an Int32 written with a fraction fails",
            type_name: "Int32",
            cells: &[Some("1.5")],
            expected_decoded: None,
        },
        RecordedCellsTestCase {
            description: "an Int64 to its smallest value",
            type_name: "Int64",
            cells: &[Some("-9223372036854775808")],
            expected_decoded: decoded(
                "INT64",
                DataType::Int64,
                vec![number(i128::from(i64::MIN), 0)],
            ),
        },
        RecordedCellsTestCase {
            description: "an Int128 within 38 digits is a 38-digit decimal",
            type_name: "Int128",
            cells: &[Some("-99999999999999999999999999999999999999"), Some("5")],
            expected_decoded: decoded(
                "INT128",
                DataType::Decimal128(38, 0),
                vec![
                    number(-99_999_999_999_999_999_999_999_999_999_999_999_999, 0),
                    number(5, 0),
                ],
            ),
        },
        RecordedCellsTestCase {
            description: "the signed maximum needs 39 digits and fails",
            type_name: "Int128",
            cells: &[Some("170141183460469231731687303715884105727")],
            expected_decoded: None,
        },
        RecordedCellsTestCase {
            description: "the signed minimum needs 39 digits and fails",
            type_name: "Int128",
            cells: &[Some("-170141183460469231731687303715884105728")],
            expected_decoded: None,
        },
        RecordedCellsTestCase {
            description: "a UInt128 reads to its largest value, past the signed range, as DuckDB's 39-digit UHUGEINT",
            type_name: "Nullable(UInt128)",
            cells: &[
                Some("340282366920938463463374607431768211455"),
                Some("7"),
                None,
            ],
            expected_decoded: decoded(
                "UINT128",
                DataType::Decimal256(39, 0),
                vec![
                    CanonicalValue::WideInteger(
                        "340282366920938463463374607431768211455".to_owned(),
                    ),
                    number(7, 0),
                    CanonicalValue::Null,
                ],
            ),
        },
        RecordedCellsTestCase {
            description: "a signed UInt128 cell fails",
            type_name: "UInt128",
            cells: &[Some("-1")],
            expected_decoded: None,
        },
        RecordedCellsTestCase {
            description: "a Float32 reads json.dumps's digits and the special values",
            type_name: "Float32",
            cells: &[
                Some("1.5"),
                Some("3.4028235e38"),
                Some("inf"),
                Some("-inf"),
                Some("nan"),
            ],
            expected_decoded: decoded(
                "FLOAT32",
                DataType::Float32,
                vec![
                    CanonicalValue::Float32(1.5_f32.to_bits()),
                    CanonicalValue::Float32(f32::MAX.to_bits()),
                    CanonicalValue::Float32(f32::INFINITY.to_bits()),
                    CanonicalValue::Float32(f32::NEG_INFINITY.to_bits()),
                    CanonicalValue::Float32(f32::NAN.to_bits()),
                ],
            ),
        },
        RecordedCellsTestCase {
            description: "a Float64 reads the server's digits, a negative zero, -nan and the infinities",
            type_name: "Float64",
            cells: &[
                Some("0.1"),
                Some("1e-310"),
                Some("-0"),
                Some("-nan"),
                Some("inf"),
                Some("-inf"),
            ],
            expected_decoded: decoded(
                "FLOAT64",
                DataType::Float64,
                vec![
                    CanonicalValue::Float64(0.1_f64.to_bits()),
                    CanonicalValue::Float64(1e-310_f64.to_bits()),
                    CanonicalValue::Float64((-0.0_f64).to_bits()),
                    CanonicalValue::Float64(f64::NAN.to_bits()),
                    CanonicalValue::Float64(f64::INFINITY.to_bits()),
                    CanonicalValue::Float64(f64::NEG_INFINITY.to_bits()),
                ],
            ),
        },
        RecordedCellsTestCase {
            description: "an Array(Nullable(Int64)) reads its quoted elements, a NULL element, an empty array and a NULL row",
            type_name: "Array(Nullable(Int64))",
            cells: &[
                Some(r#"["9223372036854775807",null,"-2"]"#),
                Some("[]"),
                None,
            ],
            expected_decoded: decoded(
                "ARRAY<INT64>",
                DataType::List(Arc::new(Field::new("item", DataType::Int64, true))),
                vec![
                    CanonicalValue::List(vec![
                        number(9_223_372_036_854_775_807, 0),
                        CanonicalValue::Null,
                        number(-2, 0),
                    ]),
                    CanonicalValue::List(vec![]),
                    CanonicalValue::Null,
                ],
            ),
        },
        RecordedCellsTestCase {
            description: "an array cell that is no JSON array fails",
            type_name: "Array(String)",
            cells: &[Some("['a']")],
            expected_decoded: None,
        },
        RecordedCellsTestCase {
            description: "a float written as a word other than the special values fails",
            type_name: "Float64",
            cells: &[Some("Infinity")],
            expected_decoded: None,
        },
        RecordedCellsTestCase {
            description: "a Nullable(Decimal(9, 2)) keeps its precision and scale, written without trailing zeros",
            type_name: "Nullable(Decimal(9, 2))",
            cells: &[Some("12.34"), Some("1.5"), Some("-3"), None],
            expected_decoded: decoded(
                "DECIMAL(9,2)",
                DataType::Decimal128(9, 2),
                vec![
                    number(1234, 2),
                    number(15, 1),
                    number(-3, 0),
                    CanonicalValue::Null,
                ],
            ),
        },
        RecordedCellsTestCase {
            description: "a Decimal(38, 10) is a 38-digit decimal",
            type_name: "Decimal(38, 10)",
            cells: &[Some("1.1")],
            expected_decoded: decoded(
                "DECIMAL(38,10)",
                DataType::Decimal128(38, 10),
                vec![number(11, 1)],
            ),
        },
        RecordedCellsTestCase {
            description: "a decimal with more fraction digits than its scale fails",
            type_name: "Decimal(9, 2)",
            cells: &[Some("1.234")],
            expected_decoded: None,
        },
        RecordedCellsTestCase {
            description: "a Decimal(76, 2), wider than a 38-digit decimal, is kept as text under its own name",
            type_name: "Decimal(76, 2)",
            cells: &[Some("1")],
            expected_decoded: decoded("DECIMAL(76,2)", DataType::Utf8, vec![text("1")]),
        },
        RecordedCellsTestCase {
            description: "a Bool is true or false",
            type_name: "Bool",
            cells: &[Some("true"), Some("false")],
            expected_decoded: decoded(
                "BOOL",
                DataType::Boolean,
                vec![
                    CanonicalValue::Boolean(true),
                    CanonicalValue::Boolean(false),
                ],
            ),
        },
        RecordedCellsTestCase {
            description: "a Bool written as a number fails",
            type_name: "Bool",
            cells: &[Some("1")],
            expected_decoded: None,
        },
        RecordedCellsTestCase {
            description: "a LowCardinality(Nullable(String)) is a STRING kept as written",
            type_name: "LowCardinality(Nullable(String))",
            cells: &[Some("x'y"), None],
            expected_decoded: decoded(
                "STRING",
                DataType::Utf8,
                vec![text("x'y"), CanonicalValue::Null],
            ),
        },
        RecordedCellsTestCase {
            description: "a FixedString keeps its zero bytes",
            type_name: "FixedString(4)",
            cells: &[Some("ab\0\0")],
            expected_decoded: decoded("FIXEDSTRING(4)", DataType::Utf8, vec![text("ab\0\0")]),
        },
        RecordedCellsTestCase {
            description: "a Date counts days from 1970, leap days included",
            type_name: "Date",
            cells: &[Some("2024-02-29"), Some("1970-01-01")],
            expected_decoded: decoded(
                "DATE",
                DataType::Date32,
                vec![CanonicalValue::Date(19_782), CanonicalValue::Date(0)],
            ),
        },
        RecordedCellsTestCase {
            description: "a Date32 reaches before 1970",
            type_name: "Date32",
            cells: &[Some("1900-01-01")],
            expected_decoded: decoded(
                "DATE32",
                DataType::Date32,
                vec![CanonicalValue::Date(-25_567)],
            ),
        },
        RecordedCellsTestCase {
            description: "a day its month lacks fails",
            type_name: "Date",
            cells: &[Some("2023-02-29")],
            expected_decoded: None,
        },
        RecordedCellsTestCase {
            description: "a DateTime is whole seconds, written as its instant in UTC, wall time in the UTC session",
            type_name: "DateTime",
            cells: &[Some("2024-01-02T03:04:05Z")],
            expected_decoded: decoded(
                "DATETIME",
                timestamp.clone(),
                vec![naive(1_704_164_645_000_000_000)],
            ),
        },
        RecordedCellsTestCase {
            description: "a DateTime written as wall time, not as its instant in UTC, fails",
            type_name: "DateTime",
            cells: &[Some("2024-01-02 03:04:05")],
            expected_decoded: None,
        },
        RecordedCellsTestCase {
            description: "a DateTime with a fraction fails",
            type_name: "DateTime",
            cells: &[Some("2024-01-02T03:04:05.5Z")],
            expected_decoded: None,
        },
        RecordedCellsTestCase {
            description: "a DateTime in the UTC zone is a DATETIME",
            type_name: "DateTime('UTC')",
            cells: &[Some("2024-01-02T03:04:05Z")],
            expected_decoded: decoded(
                "DATETIME",
                timestamp.clone(),
                vec![naive(1_704_164_645_000_000_000)],
            ),
        },
        RecordedCellsTestCase {
            description: "a DateTime in another zone is the instant it holds, keeping its zone in its name",
            type_name: "DateTime('Asia/Kolkata')",
            cells: &[Some("2024-01-01T21:34:05Z")],
            expected_decoded: decoded(
                "DATETIME('ASIA/KOLKATA')",
                instant.clone(),
                vec![utc(1_704_144_845_000_000_000)],
            ),
        },
        RecordedCellsTestCase {
            description: "a DateTime64(6) keeps microseconds",
            type_name: "DateTime64(6)",
            cells: &[
                Some("2024-01-02T03:04:05.123456Z"),
                Some("1900-01-01T00:00:00.000000Z"),
            ],
            expected_decoded: decoded(
                "DATETIME64(6)",
                timestamp.clone(),
                vec![
                    naive(1_704_164_645_123_456_000),
                    naive(-2_208_988_800_000_000_000),
                ],
            ),
        },
        RecordedCellsTestCase {
            description: "a Nullable(DateTime64(3, 'UTC')) is a DATETIME64(3) of milliseconds",
            type_name: "Nullable(DateTime64(3, 'UTC'))",
            cells: &[Some("2024-01-02T03:04:05.100Z"), None],
            expected_decoded: decoded(
                "DATETIME64(3)",
                timestamp.clone(),
                vec![naive(1_704_164_645_100_000_000), CanonicalValue::Null],
            ),
        },
        RecordedCellsTestCase {
            description: "a DateTime64(0) has no fraction",
            type_name: "DateTime64(0)",
            cells: &[Some("2024-01-02T03:04:05Z")],
            expected_decoded: decoded(
                "DATETIME64(0)",
                timestamp,
                vec![naive(1_704_164_645_000_000_000)],
            ),
        },
        RecordedCellsTestCase {
            description: "a Time64(6) is the time of day through 24:00:00, DuckDB's TIME",
            type_name: "Nullable(Time64(6))",
            cells: &[Some("12:34:56.789000"), Some("24:00:00.000000"), None],
            expected_decoded: decoded(
                "TIME64(6)",
                DataType::Time64(TimeUnit::Microsecond),
                vec![
                    CanonicalValue::Time(45_296_789_000_000),
                    CanonicalValue::Time(86_400_000_000_000),
                    CanonicalValue::Null,
                ],
            ),
        },
        RecordedCellsTestCase {
            description: "a Time64(6) past the day's end fails",
            type_name: "Time64(6)",
            cells: &[Some("24:00:00.000001")],
            expected_decoded: None,
        },
        RecordedCellsTestCase {
            description: "a DateTime64(3) written with fewer fraction digits than its precision fails",
            type_name: "DateTime64(3)",
            cells: &[Some("2024-01-02T03:04:05.1Z")],
            expected_decoded: None,
        },
        RecordedCellsTestCase {
            description: "a Nullable(DateTime64(5)) in another zone is the instant it holds, to its digits",
            type_name: "Nullable(DateTime64(5, 'Asia/Kolkata'))",
            cells: &[Some("2024-03-05T07:04:56.78900Z"), None],
            expected_decoded: decoded(
                "DATETIME64(5,'ASIA/KOLKATA')",
                instant,
                vec![utc(1_709_622_296_789_000_000), CanonicalValue::Null],
            ),
        },
        RecordedCellsTestCase {
            description: "a zoned DateTime64 written as the zone's wall time, without its Z, fails",
            type_name: "DateTime64(0, 'Asia/Kolkata')",
            cells: &[Some("2024-01-02 03:04:05")],
            expected_decoded: None,
        },
        RecordedCellsTestCase {
            description: "a DateTime64(9) keeps nanoseconds, DuckDB's TIMESTAMP_NS, through its range's ends",
            type_name: "Nullable(DateTime64(9, 'UTC'))",
            cells: &[
                Some("2024-01-02T03:04:05.123456789Z"),
                Some("1900-01-01T00:00:00.000000001Z"),
                Some("2262-04-11T23:47:16.854775807Z"),
                None,
            ],
            expected_decoded: decoded(
                "DATETIME64(9)",
                DataType::Timestamp(TimeUnit::Nanosecond, None),
                vec![
                    naive(1_704_164_645_123_456_789),
                    naive(-2_208_988_799_999_999_999),
                    naive(9_223_372_036_854_775_807),
                    CanonicalValue::Null,
                ],
            ),
        },
        RecordedCellsTestCase {
            description: "a DateTime64(7) is read in nanoseconds, its digits padded",
            type_name: "DateTime64(7, 'Asia/Kolkata')",
            cells: &[Some("2024-03-05T07:04:56.7890001Z")],
            expected_decoded: decoded(
                "DATETIME64(7,'ASIA/KOLKATA')",
                DataType::Timestamp(TimeUnit::Nanosecond, Some("UTC".into())),
                vec![utc(1_709_622_296_789_000_100)],
            ),
        },
        RecordedCellsTestCase {
            description: "a DateTime64(9) past 2262-04-11, beyond nanoseconds in 64 bits, fails",
            type_name: "DateTime64(9)",
            cells: &[Some("2262-04-11T23:47:17.000000000Z")],
            expected_decoded: None,
        },
        RecordedCellsTestCase {
            description: "a DateTime64(9) as ClickHouse's default text, without the ISO T and Z, fails",
            type_name: "DateTime64(9)",
            cells: &[Some("2024-01-02 03:04:05.123456789")],
            expected_decoded: None,
        },
        RecordedCellsTestCase {
            description: "a Time64(9) is the time of day in nanoseconds, DuckDB's TIME_NS",
            type_name: "Nullable(Time64(9))",
            cells: &[Some("23:59:59.999999999"), Some("00:00:00.000000001"), None],
            expected_decoded: decoded(
                "TIME64(9)",
                DataType::Time64(TimeUnit::Nanosecond),
                vec![
                    CanonicalValue::Time(86_399_999_999_999),
                    CanonicalValue::Time(1),
                    CanonicalValue::Null,
                ],
            ),
        },
        RecordedCellsTestCase {
            description: "a Time64(9) past the day's end fails",
            type_name: "Time64(9)",
            cells: &[Some("24:00:00.000000001")],
            expected_decoded: None,
        },
        RecordedCellsTestCase {
            description: "a UUID is its text",
            type_name: "UUID",
            cells: &[Some("61f0c404-5cb3-11e7-907b-a6006ad3dba0")],
            expected_decoded: decoded(
                "UUID",
                DataType::Utf8,
                vec![text("61f0c404-5cb3-11e7-907b-a6006ad3dba0")],
            ),
        },
        RecordedCellsTestCase {
            description: "an IPv4 is its text",
            type_name: "IPv4",
            cells: &[Some("1.2.3.4")],
            expected_decoded: decoded("IPV4", DataType::Utf8, vec![text("1.2.3.4")]),
        },
        RecordedCellsTestCase {
            description: "an IPv6 is its text",
            type_name: "IPv6",
            cells: &[Some("::1")],
            expected_decoded: decoded("IPV6", DataType::Utf8, vec![text("::1")]),
        },
        RecordedCellsTestCase {
            description: "a Nullable(Nothing) is a column of NULLs",
            type_name: "Nullable(Nothing)",
            cells: &[None, None],
            expected_decoded: decoded(
                "NOTHING",
                DataType::Utf8,
                vec![CanonicalValue::Null, CanonicalValue::Null],
            ),
        },
        RecordedCellsTestCase {
            description: "a Nothing column holding a value fails",
            type_name: "Nullable(Nothing)",
            cells: &[Some("x")],
            expected_decoded: None,
        },
        RecordedCellsTestCase {
            description: "an array of arrays is kept as text under its own name",
            type_name: "Array(Array(UInt8))",
            cells: &[Some("[[1,2]]")],
            expected_decoded: decoded("ARRAY(ARRAY(UINT8))", DataType::Utf8, vec![text("[[1,2]]")]),
        },
        RecordedCellsTestCase {
            description: "an array of decimals is kept as text, so no element rounds through a double",
            type_name: "Array(Nullable(Decimal(38, 0)))",
            cells: &[Some("[12345678901234567890123456789,null]")],
            expected_decoded: decoded(
                "ARRAY(NULLABLE(DECIMAL(38,0)))",
                DataType::Utf8,
                vec![text("[12345678901234567890123456789,null]")],
            ),
        },
        RecordedCellsTestCase {
            description: "an unnamed Tuple decodes as DuckDB's unnamed struct, its fields named by position, and a NULL tuple is a NULL struct",
            type_name: "Tuple(UInt8, Nullable(String))",
            cells: &[Some("[1, null]"), None],
            expected_decoded: decoded(
                "STRUCT<_field_1 UINT8, _field_2 STRING>",
                DataType::Struct(
                    vec![
                        Field::new("_field_1", DataType::UInt8, true),
                        Field::new("_field_2", DataType::Utf8, true),
                    ]
                    .into(),
                ),
                vec![
                    CanonicalValue::Struct(vec![number(1, 0), CanonicalValue::Null]),
                    CanonicalValue::Null,
                ],
            ),
        },
        RecordedCellsTestCase {
            description: "a named Tuple is kept as text under its own name",
            type_name: "Tuple(a UInt8, b String)",
            cells: &[Some("{\"a\": 1, \"b\": \"x\"}")],
            expected_decoded: decoded(
                "TUPLE(AUINT8,BSTRING)",
                DataType::Utf8,
                vec![text("{\"a\": 1, \"b\": \"x\"}")],
            ),
        },
        RecordedCellsTestCase {
            description: "the writer's interval tuple decodes field by field from quoted integers, and all NULL is a NULL interval",
            type_name: "Tuple(months Nullable(Int64), days Nullable(Int64), micros Nullable(Int64))",
            cells: &[
                Some("{\"months\": \"-1\", \"days\": \"2\", \"micros\": \"10799999999\"}"),
                Some("{\"months\": null, \"days\": null, \"micros\": null}"),
            ],
            expected_decoded: decoded(
                "TUPLE<MONTHS INT64, DAYS INT64, MICROS INT64>",
                DataType::Interval(IntervalUnit::MonthDayNano),
                vec![
                    CanonicalValue::Interval {
                        months: -1,
                        days: 2,
                        micros: 10_799_999_999,
                    },
                    CanonicalValue::Null,
                ],
            ),
        },
        RecordedCellsTestCase {
            description: "a Map is kept as text under its own name",
            type_name: "Map(String, UInt8)",
            cells: &[Some("{\"a\": 1}")],
            expected_decoded: decoded(
                "MAP(STRING,UINT8)",
                DataType::Utf8,
                vec![text("{\"a\": 1}")],
            ),
        },
        RecordedCellsTestCase {
            description: "a Variant is kept as text under its own name",
            type_name: "Variant(String, UInt8)",
            cells: &[Some("a")],
            expected_decoded: decoded("VARIANT(STRING,UINT8)", DataType::Utf8, vec![text("a")]),
        },
        RecordedCellsTestCase {
            description: "an Enum is kept as text under its own name",
            type_name: "Enum8('a' = 1)",
            cells: &[Some("a")],
            expected_decoded: decoded("ENUM8('A'=1)", DataType::Utf8, vec![text("a")]),
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            read(test_case.type_name, test_case.cells),
            test_case.expected_decoded,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_blob_result_columns_when_recorded_then_the_script_hexes_them_and_reading_restores_the_bytes()
 {
    let binary = ["r".to_owned()];
    assert_eq!(
        clickhouse_evidence().script(&[], "SELECT x AS `r`, y AS `s` ORDER BY 1".to_owned(), &binary),
        Some("SELECT * REPLACE (hex(`r`) AS `r`) FROM (SELECT x AS `r`, y AS `s` ORDER BY 1) AS `recorded`".to_owned()),
        "only the BLOB column is hexed, around the whole ordered query"
    );
    let bytes = |value: &[u8]| CanonicalValue::Binary(value.to_vec());
    let test_cases = [
        RecordedCellsTestCase {
            description: "uppercase hex reads back as its bytes, NULL and empty kept",
            type_name: "Nullable(String)",
            cells: &[Some("FF00"), None, Some("")],
            expected_decoded: decoded(
                "STRING",
                DataType::Binary,
                vec![bytes(&[0xFF, 0x00]), CanonicalValue::Null, bytes(&[])],
            ),
        },
        RecordedCellsTestCase {
            description: "lowercase digits are not what ClickHouse's hex writes, so reading fails",
            type_name: "String",
            cells: &[Some("ff00")],
            expected_decoded: None,
        },
        RecordedCellsTestCase {
            description: "an odd number of digits fails",
            type_name: "String",
            cells: &[Some("F")],
            expected_decoded: None,
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            read_recorded(test_case.type_name, test_case.cells, &binary, None),
            test_case.expected_decoded,
            "{}",
            test_case.description
        );
    }
}
