use crate::expressions::names::models::Identifier;
use crate::expressions::names::models::Null;
use crate::expressions::statements::models::Annotated;
use crate::expressions::tree::main::_type_assertion_result::type_assertion_result;
use crate::expressions::tree::models::Expression;
use crate::expressions::tree::tests::helpers::annotation_round_trip;
use crate::expressions::tree::tests::helpers::array_of;
use crate::expressions::tree::tests::helpers::bigint;
use crate::expressions::tree::tests::helpers::clickhouse_type;
use crate::expressions::tree::tests::helpers::data_type_round_trip;
use crate::expressions::tree::tests::helpers::struct_of;
use crate::expressions::tree::tests::helpers::varchar;
use crate::expressions::tree::tests::test_types::AnnotationTestCase;
use crate::expressions::tree::tests::test_types::ClickHouseArgumentTestCase;
use crate::expressions::tree::tests::test_types::NestingDepthTestCase;
use crate::expressions::tree::tests::test_types::TypeAssertionTestCase;
use crate::expressions::tree::tests::test_types::UnknownTypeTestCase;
use crate::expressions::types::models::ClickHouseTypeArgument;
use crate::expressions::types::models::DataType;

#[test]
fn given_a_comment_annotation_when_serializing_then_it_has_no_type_assertion_and_round_trips() {
    let comment_only = Annotated {
        this: Expression::Null(Null),
        trailing_comments: vec!["c".into()],
        type_assertion: None,
        type_like: None,
    };
    let test_cases = [AnnotationTestCase {
        description: "a comment-only annotation omits the assertion and reads back equal",
        annotated: comment_only.clone(),
        expected_round_trip: (false, Some(comment_only)),
    }];

    for test_case in test_cases {
        assert_eq!(
            annotation_round_trip(&test_case.annotated),
            test_case.expected_round_trip,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_type_assertion_when_applying_it_then_only_unknown_parts_are_replaced() {
    let test_cases = [
        TypeAssertionTestCase {
            description: "no inferred type takes the assertion",
            inferred: None,
            asserted: varchar(),
            expected_result: varchar(),
        },
        TypeAssertionTestCase {
            description: "an unknown type takes the assertion",
            inferred: Some(DataType::Unknown),
            asserted: varchar(),
            expected_result: varchar(),
        },
        TypeAssertionTestCase {
            description: "a scalar assertion does not replace an array",
            inferred: Some(array_of(DataType::Unknown)),
            asserted: varchar(),
            expected_result: array_of(DataType::Unknown),
        },
        TypeAssertionTestCase {
            description: "an array assertion fills an unknown element",
            inferred: Some(array_of(DataType::Unknown)),
            asserted: array_of(bigint()),
            expected_result: array_of(bigint()),
        },
        TypeAssertionTestCase {
            description: "a compatible struct fills its unknown field",
            inferred: Some(struct_of(bigint(), DataType::Unknown)),
            asserted: struct_of(bigint(), varchar()),
            expected_result: struct_of(bigint(), varchar()),
        },
        TypeAssertionTestCase {
            description: "a conflicting struct is not applied",
            inferred: Some(struct_of(bigint(), DataType::Unknown)),
            asserted: struct_of(varchar(), varchar()),
            expected_result: struct_of(bigint(), DataType::Unknown),
        },
        TypeAssertionTestCase {
            description: "a known type keeps itself",
            inferred: Some(bigint()),
            asserted: varchar(),
            expected_result: bigint(),
        },
        TypeAssertionTestCase {
            description: "a known text type keeps itself",
            inferred: Some(DataType::Text),
            asserted: varchar(),
            expected_result: DataType::Text,
        },
    ];

    for test_case in test_cases {
        assert_eq!(
            type_assertion_result(test_case.inferred.as_ref(), &test_case.asserted),
            &test_case.expected_result,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_data_type_when_checking_for_unknown_parts_then_nested_unknowns_count() {
    let test_cases = [
        UnknownTypeTestCase {
            description: "an array of unknown contains an unknown",
            data_type: array_of(DataType::Unknown),
            expected_contains_unknown: true,
        },
        UnknownTypeTestCase {
            description: "a known scalar does not",
            data_type: bigint(),
            expected_contains_unknown: false,
        },
    ];

    for test_case in test_cases {
        assert_eq!(
            test_case.data_type.contains_unknown(),
            test_case.expected_contains_unknown,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_clickhouse_type_argument_when_serializing_then_it_names_its_kind_and_reads_back_equal() {
    let test_cases = [
        ClickHouseArgumentTestCase {
            description: "a nested type",
            argument: ClickHouseTypeArgument::Type {
                data_type: Box::new(clickhouse_type("String", None)),
            },
            expected_kind: "type",
        },
        ClickHouseArgumentTestCase {
            description: "a named field",
            argument: ClickHouseTypeArgument::Field {
                name: Identifier::new("n1"),
                data_type: Box::new(bigint()),
            },
            expected_kind: "field",
        },
        ClickHouseArgumentTestCase {
            description: "a literal value",
            argument: ClickHouseTypeArgument::Value {
                value: Expression::string("UTC"),
            },
            expected_kind: "value",
        },
        ClickHouseArgumentTestCase {
            description: "an enum element without a value",
            argument: ClickHouseTypeArgument::EnumElement {
                label: Expression::string("a"),
                value: None,
            },
            expected_kind: "enum_element",
        },
        ClickHouseArgumentTestCase {
            description: "an aggregate function",
            argument: ClickHouseTypeArgument::Function {
                function: Expression::column("sum"),
            },
            expected_kind: "function",
        },
        ClickHouseArgumentTestCase {
            description: "a setting",
            argument: ClickHouseTypeArgument::Setting {
                name: vec![Identifier::new("max_types")],
                value: Expression::number(8),
            },
            expected_kind: "setting",
        },
        ClickHouseArgumentTestCase {
            description: "a typed JSON path",
            argument: ClickHouseTypeArgument::TypedPath {
                segments: vec![Identifier::new("a"), Identifier::new("b")],
                data_type: Box::new(clickhouse_type("UInt32", None)),
            },
            expected_kind: "typed_path",
        },
        ClickHouseArgumentTestCase {
            description: "a skipped JSON path",
            argument: ClickHouseTypeArgument::Skip {
                segments: vec![Identifier::new("a"), Identifier::new("c")],
            },
            expected_kind: "skip",
        },
        ClickHouseArgumentTestCase {
            description: "a skipped JSON path pattern",
            argument: ClickHouseTypeArgument::SkipRegexp {
                pattern: "x.*".into(),
            },
            expected_kind: "skip_regexp",
        },
    ];

    for test_case in test_cases {
        let data_type: DataType = clickhouse_type("T", Some(vec![test_case.argument]));
        let (json, read_back) = data_type_round_trip(&data_type);
        assert_eq!(
            json.pointer("/clickhouse_type/arguments/0/argument")
                .and_then(serde_json::Value::as_str),
            Some(test_case.expected_kind),
            "{}",
            test_case.description
        );
        assert_eq!(read_back, Some(data_type), "{}", test_case.description);
    }
}

#[test]
fn given_a_clickhouse_type_when_measuring_nesting_then_its_type_arguments_count() {
    let test_cases = [
        NestingDepthTestCase {
            description: "a bare ClickHouse type is a leaf",
            data_type: clickhouse_type("UInt32", None),
            expected_depth: 0,
        },
        NestingDepthTestCase {
            description: "LowCardinality(Nullable(String)) counts both wrappers",
            data_type: clickhouse_type(
                "LowCardinality",
                Some(vec![ClickHouseTypeArgument::Type {
                    data_type: Box::new(DataType::Nullable {
                        inner: Box::new(clickhouse_type("String", None)),
                    }),
                }]),
            ),
            expected_depth: 2,
        },
        NestingDepthTestCase {
            description: "a value argument adds no depth",
            data_type: clickhouse_type(
                "DateTime64",
                Some(vec![ClickHouseTypeArgument::Value {
                    value: Expression::number(3),
                }]),
            ),
            expected_depth: 0,
        },
    ];

    for test_case in test_cases {
        assert_eq!(
            test_case.data_type.nesting_depth(),
            test_case.expected_depth,
            "{}",
            test_case.description
        );
    }
}
