use crate::comparison::models::{MismatchKind, RowOrder};
use crate::comparison::tests::helpers::{
    column, column_replay_mismatch, databricks_replay_mismatch, date, decimal,
    duckdb_replay_mismatch, float64, float64_triples, int64, int64_lists, interval, lists_of,
    postgres_replay_mismatch, replay_mismatch, structs, text, timestamp_ns, timestamp_us,
};
use crate::comparison::tests::test_types::{ColumnToleranceTestCase, ReplayTestCase};

#[test]
fn given_recorded_and_replayed_results_when_comparing_then_only_exact_agreement_matches() {
    use arrow::array::{MapBuilder, StringBuilder};
    use arrow::datatypes::{DataType, Field};
    let map = |pairs: [(&str, &str); 2]| {
        let mut builder = MapBuilder::new(None, StringBuilder::new(), StringBuilder::new());
        for (key, value) in pairs {
            builder.keys().append_value(key);
            builder.values().append_value(value);
        }
        builder.append(true).expect("one complete map");
        std::sync::Arc::new(builder.finish())
    };
    let source = || {
        column(
            "M",
            "MAP<VARCHAR(1),VARCHAR(1)>",
            map([("z", "1"), ("a", "2")]),
        )
    };
    let vector = |element, n| {
        arrow::array::new_null_array(
            &DataType::FixedSizeList(Field::new("item", element, true).into(), n),
            1,
        )
    };
    let test_cases = [
        ReplayTestCase {
            description: "typed pairs in the same order match",
            recorded: vec![source()],
            replayed: vec![source()],
            order: RowOrder::Ordered,
            float64_ulps: 0,
            expected_mismatch: None,
        },
        ReplayTestCase {
            description: "bag row order never sorts entries inside a map",
            recorded: vec![source()],
            replayed: vec![column("M", "", map([("a", "2"), ("z", "1")]))],
            order: RowOrder::Bag,
            float64_ulps: 0,
            expected_mismatch: Some(MismatchKind::Value),
        },
        ReplayTestCase {
            description: "a repeated map key cannot overwrite an earlier value",
            recorded: vec![source()],
            replayed: vec![column("M", "", map([("z", "1"), ("z", "2")]))],
            order: RowOrder::Ordered,
            float64_ulps: 0,
            expected_mismatch: Some(MismatchKind::Unsupported),
        },
        ReplayTestCase {
            description: "the declared map value type must also agree",
            recorded: vec![column(
                "M",
                "MAP<VARCHAR(1),DATE>",
                map([("z", "1"), ("a", "2")]),
            )],
            replayed: vec![source()],
            order: RowOrder::Ordered,
            float64_ulps: 0,
            expected_mismatch: Some(MismatchKind::ColumnType),
        },
        ReplayTestCase {
            description: "a NULL spatial dimension cannot be widened to the point count type",
            recorded: vec![column(
                "D",
                "NUMBER(0,0)",
                arrow::array::new_null_array(&DataType::Int8, 1),
            )],
            replayed: vec![column("d", "", int64(&[None]))],
            order: RowOrder::Ordered,
            float64_ulps: 0,
            expected_mismatch: Some(MismatchKind::ColumnType),
        },
        ReplayTestCase {
            description: "a NULL vector still has a fixed dimension",
            recorded: vec![column("V", "VECTOR", vector(DataType::Float32, 3))],
            replayed: vec![column("v", "", vector(DataType::Float32, 2))],
            order: RowOrder::Ordered,
            float64_ulps: 0,
            expected_mismatch: Some(MismatchKind::ColumnType),
        },
        ReplayTestCase {
            description: "a NULL vector still has an element type",
            recorded: vec![column("V", "VECTOR", vector(DataType::Int32, 3))],
            replayed: vec![column("v", "", vector(DataType::Float32, 3))],
            order: RowOrder::Ordered,
            float64_ulps: 0,
            expected_mismatch: Some(MismatchKind::ColumnType),
        },
        ReplayTestCase {
            description: "identical NULL vectors",
            recorded: vec![column("V", "VECTOR", vector(DataType::Float32, 3))],
            replayed: vec![column("v", "", vector(DataType::Float32, 3))],
            order: RowOrder::Ordered,
            float64_ulps: 0,
            expected_mismatch: None,
        },
        ReplayTestCase {
            description: "an integer recorded as int64 equals the same DECIMAL(38,0) value",
            recorded: vec![column("TOTAL", "NUMBER(38,0)", int64(&[Some(3), None]))],
            replayed: vec![column("total", "", decimal(&[Some(3), None], 38, 0))],
            order: RowOrder::Ordered,
            float64_ulps: 0,
            expected_mismatch: None,
        },
        ReplayTestCase {
            description: "a different decimal value",
            recorded: vec![column("V", "NUMBER(10,2)", decimal(&[Some(150)], 10, 2))],
            replayed: vec![column("v", "", decimal(&[Some(151)], 10, 2))],
            order: RowOrder::Ordered,
            float64_ulps: 0,
            expected_mismatch: Some(MismatchKind::Value),
        },
        ReplayTestCase {
            description: "a scale no declared equality admits",
            recorded: vec![column("V", "NUMBER(10,2)", decimal(&[Some(150)], 10, 2))],
            replayed: vec![column("v", "", decimal(&[Some(1500)], 10, 3))],
            order: RowOrder::Ordered,
            float64_ulps: 0,
            expected_mismatch: Some(MismatchKind::ColumnType),
        },
        ReplayTestCase {
            description: "NULL is not an empty string",
            recorded: vec![column("S", "VARCHAR(16777216)", text(&[None]))],
            replayed: vec![column("s", "", text(&[Some("")]))],
            order: RowOrder::Ordered,
            float64_ulps: 0,
            expected_mismatch: Some(MismatchKind::Value),
        },
        ReplayTestCase {
            description: "a renamed column",
            recorded: vec![column("S", "VARCHAR(16777216)", text(&[Some("a")]))],
            replayed: vec![column("t", "", text(&[Some("a")]))],
            order: RowOrder::Ordered,
            float64_ulps: 0,
            expected_mismatch: Some(MismatchKind::ColumnName),
        },
        ReplayTestCase {
            description: "an extra column",
            recorded: vec![column("S", "VARCHAR(16777216)", text(&[Some("a")]))],
            replayed: vec![
                column("s", "", text(&[Some("a")])),
                column("t", "", text(&[Some("a")])),
            ],
            order: RowOrder::Ordered,
            float64_ulps: 0,
            expected_mismatch: Some(MismatchKind::ColumnCount),
        },
        ReplayTestCase {
            description: "reordered rows fail an ordered comparison",
            recorded: vec![column(
                "S",
                "VARCHAR(16777216)",
                text(&[Some("a"), Some("b")]),
            )],
            replayed: vec![column("s", "", text(&[Some("b"), Some("a")]))],
            order: RowOrder::Ordered,
            float64_ulps: 0,
            expected_mismatch: Some(MismatchKind::Value),
        },
        ReplayTestCase {
            description: "reordered rows pass a bag comparison",
            recorded: vec![column(
                "S",
                "VARCHAR(16777216)",
                text(&[Some("a"), Some("b")]),
            )],
            replayed: vec![column("s", "", text(&[Some("b"), Some("a")]))],
            order: RowOrder::Bag,
            float64_ulps: 0,
            expected_mismatch: None,
        },
        ReplayTestCase {
            description: "a missing row",
            recorded: vec![column(
                "S",
                "VARCHAR(16777216)",
                text(&[Some("a"), Some("b")]),
            )],
            replayed: vec![column("s", "", text(&[Some("a")]))],
            order: RowOrder::Bag,
            float64_ulps: 0,
            expected_mismatch: Some(MismatchKind::RowCount),
        },
        ReplayTestCase {
            description: "floats compare bitwise, so negative zero differs from zero",
            recorded: vec![column("F", "FLOAT", float64(&[Some(0.0)]))],
            replayed: vec![column("f", "", float64(&[Some(-0.0)]))],
            order: RowOrder::Ordered,
            float64_ulps: 0,
            expected_mismatch: Some(MismatchKind::Value),
        },
        ReplayTestCase {
            description: "every NaN is one value",
            recorded: vec![column("F", "FLOAT", float64(&[Some(f64::NAN)]))],
            replayed: vec![column("f", "", float64(&[Some(-f64::NAN)]))],
            order: RowOrder::Ordered,
            float64_ulps: 0,
            expected_mismatch: None,
        },
        ReplayTestCase {
            description: "one ulp apart fails without tolerance",
            recorded: vec![column("F", "FLOAT", float64(&[Some(0.1)]))],
            replayed: vec![column(
                "f",
                "",
                float64(&[Some(f64::from_bits(0.1_f64.to_bits() + 1))]),
            )],
            order: RowOrder::Ordered,
            float64_ulps: 0,
            expected_mismatch: Some(MismatchKind::Value),
        },
        ReplayTestCase {
            description: "one ulp apart passes a declared one-ulp tolerance",
            recorded: vec![column("F", "FLOAT", float64(&[Some(0.1)]))],
            replayed: vec![column(
                "f",
                "",
                float64(&[Some(f64::from_bits(0.1_f64.to_bits() + 1))]),
            )],
            order: RowOrder::Ordered,
            float64_ulps: 1,
            expected_mismatch: None,
        },
        ReplayTestCase {
            description: "two ulps apart, below the recorded value, fail a one-ulp tolerance",
            recorded: vec![column("F", "FLOAT", float64(&[Some(0.1)]))],
            replayed: vec![column(
                "f",
                "",
                float64(&[Some(f64::from_bits(0.1_f64.to_bits() - 2))]),
            )],
            order: RowOrder::Ordered,
            float64_ulps: 1,
            expected_mismatch: Some(MismatchKind::Value),
        },
        ReplayTestCase {
            description: "infinity is not one ulp from the largest double, whatever the tolerance",
            recorded: vec![column("F", "FLOAT", float64(&[Some(f64::INFINITY)]))],
            replayed: vec![column("f", "", float64(&[Some(f64::MAX)]))],
            order: RowOrder::Ordered,
            float64_ulps: 1,
            expected_mismatch: Some(MismatchKind::Value),
        },
        ReplayTestCase {
            description: "-0.0 is not 0.0, whatever the tolerance",
            recorded: vec![column("F", "FLOAT", float64(&[Some(0.0)]))],
            replayed: vec![column("f", "", float64(&[Some(-0.0)]))],
            order: RowOrder::Ordered,
            float64_ulps: 1,
            expected_mismatch: Some(MismatchKind::Value),
        },
        ReplayTestCase {
            description: "the same instant at different precisions and zone labels",
            recorded: vec![column(
                "T",
                "TIMESTAMP_TZ(9)",
                timestamp_ns(&[Some(1_700_000_000_123_456_000)], "+00:00"),
            )],
            replayed: vec![column(
                "t",
                "",
                timestamp_us(&[Some(1_700_000_000_123_456)], "UTC"),
            )],
            order: RowOrder::Ordered,
            float64_ulps: 0,
            expected_mismatch: None,
        },
        ReplayTestCase {
            description: "a sub-microsecond difference is a value difference",
            recorded: vec![column(
                "T",
                "TIMESTAMP_TZ(9)",
                timestamp_ns(&[Some(1_700_000_000_123_456_789)], "UTC"),
            )],
            replayed: vec![column(
                "t",
                "",
                timestamp_us(&[Some(1_700_000_000_123_456)], "UTC"),
            )],
            order: RowOrder::Ordered,
            float64_ulps: 0,
            expected_mismatch: Some(MismatchKind::Value),
        },
        ReplayTestCase {
            description: "the same interval, NULL beside it",
            recorded: vec![column(
                "I",
                "INTERVAL",
                interval(&[Some((14, -3, 5_000)), None]),
            )],
            replayed: vec![column("i", "", interval(&[Some((14, -3, 5_000)), None]))],
            order: RowOrder::Ordered,
            float64_ulps: 0,
            expected_mismatch: None,
        },
        ReplayTestCase {
            description: "one month is not 30 days",
            recorded: vec![column("I", "INTERVAL", interval(&[Some((1, 0, 0))]))],
            replayed: vec![column("i", "", interval(&[Some((0, 30, 0))]))],
            order: RowOrder::Ordered,
            float64_ulps: 0,
            expected_mismatch: Some(MismatchKind::Value),
        },
        ReplayTestCase {
            description: "one day is not 24 hours",
            recorded: vec![column("I", "INTERVAL", interval(&[Some((0, 1, 0))]))],
            replayed: vec![column(
                "i",
                "",
                interval(&[Some((0, 0, 86_400_000_000_000))]),
            )],
            order: RowOrder::Ordered,
            float64_ulps: 0,
            expected_mismatch: Some(MismatchKind::Value),
        },
        ReplayTestCase {
            description: "a microsecond's difference is a value difference",
            recorded: vec![column("I", "INTERVAL", interval(&[Some((0, 0, 1_000))]))],
            replayed: vec![column("i", "", interval(&[Some((0, 0, 2_000))]))],
            order: RowOrder::Ordered,
            float64_ulps: 0,
            expected_mismatch: Some(MismatchKind::Value),
        },
        ReplayTestCase {
            description: "an interval with a part below a microsecond cannot be compared",
            recorded: vec![column("I", "INTERVAL", interval(&[Some((0, 0, 1_500))]))],
            replayed: vec![column("i", "", interval(&[Some((0, 0, 1_500))]))],
            order: RowOrder::Ordered,
            float64_ulps: 0,
            expected_mismatch: Some(MismatchKind::Unsupported),
        },
        ReplayTestCase {
            description: "a date against text is a type difference",
            recorded: vec![column("D", "DATE", date(&[Some(19_000)]))],
            replayed: vec![column("d", "", text(&[Some("2022-01-08")]))],
            order: RowOrder::Ordered,
            float64_ulps: 0,
            expected_mismatch: Some(MismatchKind::ColumnType),
        },
    ];

    for test_case in test_cases {
        assert_eq!(
            replay_mismatch(
                &test_case.recorded,
                &test_case.replayed,
                test_case.order,
                test_case.float64_ulps
            ),
            test_case.expected_mismatch,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_the_databricks_policy_when_an_interval_compares_by_its_text_then_another_qualifier_differs()
 {
    let interval = |text_value: &str| text(&[Some(text_value), None]);
    let test_cases = [
        ReplayTestCase {
            description: "the same value in the same qualifier matches",
            recorded: vec![column("r", "INTERVAL DAY", interval("INTERVAL '3' DAY"))],
            replayed: vec![column("r", "", interval("INTERVAL '3' DAY"))],
            order: RowOrder::Ordered,
            float64_ulps: 0,
            expected_mismatch: None,
        },
        ReplayTestCase {
            description: "the same span in a finer qualifier is a value difference",
            recorded: vec![column("r", "INTERVAL DAY", interval("INTERVAL '3' DAY"))],
            replayed: vec![column("r", "", interval("INTERVAL '72' HOUR"))],
            order: RowOrder::Ordered,
            float64_ulps: 0,
            expected_mismatch: Some(MismatchKind::Value),
        },
        ReplayTestCase {
            description: "the same span with more fields is a value difference",
            recorded: vec![column("r", "INTERVAL DAY", interval("INTERVAL '3' DAY"))],
            replayed: vec![column(
                "r",
                "",
                interval("INTERVAL '3 00:00:00' DAY TO SECOND"),
            )],
            order: RowOrder::Ordered,
            float64_ulps: 0,
            expected_mismatch: Some(MismatchKind::Value),
        },
        ReplayTestCase {
            description: "a year-month value against the same digits as a day-time one",
            recorded: vec![column(
                "r",
                "INTERVAL YEAR TO MONTH",
                interval("INTERVAL '1-2' YEAR TO MONTH"),
            )],
            replayed: vec![column("r", "", interval("INTERVAL '1-2' DAY TO HOUR"))],
            order: RowOrder::Ordered,
            float64_ulps: 0,
            expected_mismatch: Some(MismatchKind::Value),
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            databricks_replay_mismatch(&test_case.recorded, &test_case.replayed, test_case.order),
            test_case.expected_mismatch,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_the_postgres_policy_when_a_numeric_is_held_at_a_wider_scale_then_only_exactly_equal_values_match()
 {
    // 2.50 and 7.1250 recorded at scale 4, the widest value's; replayed at scale 20 they are the same digits padded with 16 zeros.
    let padded = 10_i128.pow(16);
    let test_cases = [
        ReplayTestCase {
            description: "equal values at a wider DuckDB scale match",
            recorded: vec![column(
                "r",
                "UNCONSTRAINED NUMERIC(38,4)",
                decimal(&[Some(25_000), Some(71_250), None], 38, 4),
            )],
            replayed: vec![column(
                "r",
                "",
                decimal(
                    &[Some(25_000 * padded), Some(71_250 * padded), None],
                    38,
                    20,
                ),
            )],
            order: RowOrder::Ordered,
            float64_ulps: 0,
            expected_mismatch: None,
        },
        ReplayTestCase {
            description: "a value differing in the wider scale's last digit is a value difference",
            recorded: vec![column(
                "r",
                "UNCONSTRAINED NUMERIC(38,4)",
                decimal(&[Some(25_000), Some(71_250), None], 38, 4),
            )],
            replayed: vec![column(
                "r",
                "",
                decimal(
                    &[Some(25_000 * padded), Some(71_250 * padded + 1), None],
                    38,
                    20,
                ),
            )],
            order: RowOrder::Ordered,
            float64_ulps: 0,
            expected_mismatch: Some(MismatchKind::Value),
        },
        ReplayTestCase {
            description: "a narrower DuckDB scale is a type difference, even where the values are equal",
            recorded: vec![column(
                "r",
                "UNCONSTRAINED NUMERIC(38,4)",
                decimal(&[Some(25_000)], 38, 4),
            )],
            replayed: vec![column("r", "", decimal(&[Some(2_500)], 38, 3))],
            order: RowOrder::Ordered,
            float64_ulps: 0,
            expected_mismatch: Some(MismatchKind::ColumnType),
        },
        ReplayTestCase {
            description: "a declared NUMERIC(10,2) at a wider DuckDB scale is a type difference",
            recorded: vec![column("r", "NUMERIC(10,2)", decimal(&[Some(250)], 10, 2))],
            replayed: vec![column(
                "r",
                "",
                decimal(&[Some(250 * padded * 100)], 38, 20),
            )],
            order: RowOrder::Ordered,
            float64_ulps: 0,
            expected_mismatch: Some(MismatchKind::ColumnType),
        },
        ReplayTestCase {
            description: "a declared NUMERIC(10,2) at its own precision and scale matches",
            recorded: vec![column("r", "NUMERIC(10,2)", decimal(&[Some(250)], 10, 2))],
            replayed: vec![column("r", "", decimal(&[Some(250)], 10, 2))],
            order: RowOrder::Ordered,
            float64_ulps: 0,
            expected_mismatch: None,
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            postgres_replay_mismatch(&test_case.recorded, &test_case.replayed),
            test_case.expected_mismatch,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_tolerance_for_one_column_when_comparing_then_every_other_float_column_stays_exact() {
    let test_cases = [
        ColumnToleranceTestCase {
            description: "the tolerated column one ulp off passes",
            tolerated: &[(0, 1)],
            offsets: [1, 0],
            expected_mismatch: None,
        },
        ColumnToleranceTestCase {
            description: "a second, untolerated float column one ulp off fails",
            tolerated: &[(0, 1)],
            offsets: [0, 1],
            expected_mismatch: Some(MismatchKind::Value),
        },
        ColumnToleranceTestCase {
            description: "both columns tolerated, both one ulp off, pass",
            tolerated: &[(0, 1), (1, 1)],
            offsets: [1, 1],
            expected_mismatch: None,
        },
        ColumnToleranceTestCase {
            description: "the tolerated column two ulps off fails",
            tolerated: &[(0, 1)],
            offsets: [2, 0],
            expected_mismatch: Some(MismatchKind::Value),
        },
        ColumnToleranceTestCase {
            description: "a limit beyond 2^32 ulps passes a miss of exactly that many",
            tolerated: &[(0, 5_000_000_000)],
            offsets: [5_000_000_000, 0],
            expected_mismatch: None,
        },
        ColumnToleranceTestCase {
            description: "a limit beyond 2^32 ulps fails a miss one unit past it",
            tolerated: &[(0, 5_000_000_000)],
            offsets: [5_000_000_001, 0],
            expected_mismatch: Some(MismatchKind::Value),
        },
    ];
    let values = [0.1_f64, 0.7_f64];
    let recorded = || {
        vec![
            column("A", "FLOAT", float64(&[Some(values[0])])),
            column("B", "FLOAT", float64(&[Some(values[1])])),
        ]
    };
    for test_case in test_cases {
        let shifted =
            |index: usize| f64::from_bits(values[index].to_bits() + test_case.offsets[index]);
        let replayed = vec![
            column("a", "", float64(&[Some(shifted(0))])),
            column("b", "", float64(&[Some(shifted(1))])),
        ];
        assert_eq!(
            column_replay_mismatch(&recorded(), &replayed, test_case.tolerated),
            test_case.expected_mismatch,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_bigquery_arrays_and_structs_when_compared_with_duckdb_lists_and_structs_then_they_match_element_by_element()
 {
    let ints = |lists: &[Option<&[Option<i64>]>]| int64_lists(lists);
    let pair = |names: [&str; 2]| {
        structs(&[
            (names[0], int64(&[Some(1), Some(-7)])),
            (names[1], text(&[Some("x"), Some("DuckDB")])),
        ])
    };
    let test_cases = [
        ReplayTestCase {
            description: "equal lists match",
            recorded: vec![column(
                "r",
                "ARRAY<INT64>",
                ints(&[Some(&[Some(1), Some(2)]), Some(&[])]),
            )],
            replayed: vec![column(
                "r",
                "",
                ints(&[Some(&[Some(1), Some(2)]), Some(&[])]),
            )],
            order: RowOrder::Ordered,
            float64_ulps: 0,
            expected_mismatch: None,
        },
        ReplayTestCase {
            description: "one element apart is a value difference",
            recorded: vec![column(
                "r",
                "ARRAY<INT64>",
                ints(&[Some(&[Some(1), Some(2)])]),
            )],
            replayed: vec![column("r", "", ints(&[Some(&[Some(1), Some(3)])]))],
            order: RowOrder::Ordered,
            float64_ulps: 0,
            expected_mismatch: Some(MismatchKind::Value),
        },
        ReplayTestCase {
            description: "an empty list is not a NULL list",
            recorded: vec![column("r", "ARRAY<INT64>", ints(&[Some(&[])]))],
            replayed: vec![column("r", "", ints(&[None]))],
            order: RowOrder::Ordered,
            float64_ulps: 0,
            expected_mismatch: Some(MismatchKind::Value),
        },
        ReplayTestCase {
            description: "the same elements in another order are a value difference",
            recorded: vec![column(
                "r",
                "ARRAY<INT64>",
                ints(&[Some(&[Some(3), Some(1), Some(2)])]),
            )],
            replayed: vec![column("r", "", ints(&[Some(&[Some(2), Some(1), Some(3)])]))],
            order: RowOrder::Ordered,
            float64_ulps: 0,
            expected_mismatch: Some(MismatchKind::Value),
        },
        ReplayTestCase {
            description: "an element type no equality admits is a type difference",
            recorded: vec![column("r", "ARRAY<STRING>", ints(&[Some(&[Some(1)])]))],
            replayed: vec![column("r", "", ints(&[Some(&[Some(1)])]))],
            order: RowOrder::Ordered,
            float64_ulps: 0,
            expected_mismatch: Some(MismatchKind::ColumnType),
        },
        ReplayTestCase {
            description: "a fixed-size DuckDB array matches a BigQuery array of its elements",
            recorded: vec![column(
                "r",
                "ARRAY<FLOAT64>",
                lists_of(float64(&[Some(1.0), Some(2.0), Some(3.0)]), &[3]),
            )],
            replayed: vec![column("r", "", float64_triples(&[[1.0, 2.0, 3.0]]))],
            order: RowOrder::Ordered,
            float64_ulps: 0,
            expected_mismatch: None,
        },
        ReplayTestCase {
            description: "named struct fields match field by field",
            recorded: vec![column("r", "STRUCT<a INT64, b STRING>", pair(["a", "b"]))],
            replayed: vec![column("r", "", pair(["a", "b"]))],
            order: RowOrder::Ordered,
            float64_ulps: 0,
            expected_mismatch: None,
        },
        ReplayTestCase {
            description: "unnamed fields pair BigQuery's _field_N with DuckDB's elementN",
            recorded: vec![column(
                "r",
                "STRUCT<_field_1 INT64, _field_2 STRING>",
                pair(["_field_1", "_field_2"]),
            )],
            replayed: vec![column("r", "", pair(["element1", "element2"]))],
            order: RowOrder::Ordered,
            float64_ulps: 0,
            expected_mismatch: None,
        },
        ReplayTestCase {
            description: "fields of other names are a type difference",
            recorded: vec![column("r", "STRUCT<b INT64, a STRING>", pair(["b", "a"]))],
            replayed: vec![column("r", "", pair(["a", "b"]))],
            order: RowOrder::Ordered,
            float64_ulps: 0,
            expected_mismatch: Some(MismatchKind::ColumnType),
        },
        ReplayTestCase {
            description: "a list of structs matches element by element and field by field",
            recorded: vec![column(
                "r",
                "ARRAY<STRUCT<a INT64, b STRING>>",
                lists_of(pair(["a", "b"]), &[2]),
            )],
            replayed: vec![column("r", "", lists_of(pair(["a", "b"]), &[2]))],
            order: RowOrder::Ordered,
            float64_ulps: 0,
            expected_mismatch: None,
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            duckdb_replay_mismatch(&test_case.recorded, &test_case.replayed),
            test_case.expected_mismatch,
            "{}",
            test_case.description
        );
    }
}
