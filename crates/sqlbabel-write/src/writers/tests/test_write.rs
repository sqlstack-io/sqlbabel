use sqlbabel_tree::operations::models::{
    CastNull, CheckedNull, CommonOf, DecimalType, DivideResult, FloatRemainderRule, Hides,
    ListNulls, Nulls, NumberType, OnZero, Operation, Operator, PastFloat, PastRounding, PastType,
    Rounding, SeededFunction, Steps, ToFloatRule, WholeType, WorkedOut,
};
use sqlbabel_tree::tree::models::{Column, Node, Value};
use sqlbabel_tree::writing::errors::Refusal;
use sqlbabel_tree::writing::models::Warehouse;

use crate::writers::constants::{
    CAST_NULL, COMMON_FAILS, FLOAT_LIMITS, LAST_BIT_INSIDE, LONG_DIGITS, MATHS_DIGITS,
    MISSED_LARGE, MISSED_ROOT, MISSED_ZERO, NULL_OVER_ZERO, NULL_WHEN_LARGE, POWER_DIGITS,
    QUOTIENT_DECIMALS, REMAINDER_FAILS, REMAINDER_FAILS_INSIDE, ROOT_PAST_LIMITS, ROUNDED_DOWN,
    TOO_LARGE, TOO_LARGE_ELSEWHERE, WRAPPED, WRAPPED_PMOD, WRAPPED_ROUNDING,
};
use crate::writers::main::write::write;
use crate::writers::models::Differences;
use crate::writers::tests::helpers::{
    DIGIT, absolute_seeded, around_safe, around_safe_beside, as_float, bigquery_float_divide,
    bigquery_multiply, bigquery_square_plus, bigquery_sum_over_nullif, bits_of, clickhouse_common,
    clickhouse_divide, clickhouse_remainder, column_times_divide, decimal_cast, digit_divide,
    divide_to_one_decimal, float_divide, float_power, float_remainder, float_secant,
    greatest_beside_digit, is_nan, largest_size, long_side, missed_large, missed_root,
    nan_replaced, null_remainder, plain_column, plus_column, postgres_arithmetic, postgres_divide,
    safe_cosecant, safe_decimal_add, safe_divide, safe_float_multiply, safe_power, safe_root,
    safe_round, safe_whole_divide, seeded, short_cast, short_divide, short_hex, short_sum,
    try_common, unsigned_round, whole_add, whole_sum, wide_cast, wide_negate, wrapping_negate,
    wrapping_pmod, wrapping_round,
};
use crate::writers::tests::test_types::{
    DifferenceTestCase, HiddenErrorTestCase, MissingRecipeTestCase,
};

#[test]
fn given_an_operation_without_a_recipe_when_writing_then_refuses() {
    let test_cases = [
        MissingRecipeTestCase {
            description: "Snowflake",
            warehouse: Warehouse::Snowflake,
            expected_refusal: Refusal::NoRecipe {
                operation: "exact divide",
            },
        },
        MissingRecipeTestCase {
            description: "Databricks",
            warehouse: Warehouse::Databricks,
            expected_refusal: Refusal::NoRecipe {
                operation: "exact divide",
            },
        },
        MissingRecipeTestCase {
            description: "BigQuery",
            warehouse: Warehouse::BigQuery,
            expected_refusal: Refusal::NoRecipe {
                operation: "exact divide",
            },
        },
        MissingRecipeTestCase {
            description: "PostgreSQL",
            warehouse: Warehouse::Postgres,
            expected_refusal: Refusal::NoRecipe {
                operation: "exact divide",
            },
        },
        MissingRecipeTestCase {
            description: "ClickHouse",
            warehouse: Warehouse::ClickHouse,
            expected_refusal: Refusal::NoRecipe {
                operation: "exact divide",
            },
        },
        MissingRecipeTestCase {
            description: "DuckDB",
            warehouse: Warehouse::DuckDb,
            expected_refusal: Refusal::NoRecipe {
                operation: "exact divide",
            },
        },
    ];
    let divide = Node::Operation {
        operation: Operation::ExactDivide {
            dividend: DIGIT,
            divisor: DIGIT,
            result: DivideResult::Fixed(DecimalType {
                precision: 7,
                scale: 6,
            }),
            rounding: Rounding::Down,
            on_zero: OnZero::Error,
        },
        operands: vec![
            Node::Value(Value::Integer(1)),
            Node::Value(Value::Integer(3)),
        ],
    };

    for test_case in test_cases {
        assert_eq!(
            write(&divide, test_case.warehouse, Differences::Allowed),
            Err(test_case.expected_refusal),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_known_difference_when_writing_then_it_is_used_only_where_needed_and_allowed() {
    let one = || Node::Value(Value::Integer(1));
    let by = || plain_column("b");
    let own = || clickhouse_divide(OnZero::ErrorEvenIfDividendNull, one(), by());
    let test_cases = [
        DifferenceTestCase {
            description: "exact SQL is used where there is some",
            node: own(),
            warehouse: Warehouse::ClickHouse,
            allowed: Differences::Allowed,
            expected_differences: Ok(vec![]),
        },
        DifferenceTestCase {
            description: "strict accepts exact SQL",
            node: own(),
            warehouse: Warehouse::ClickHouse,
            allowed: Differences::Refused,
            expected_differences: Ok(vec![]),
        },
        DifferenceTestCase {
            description: "the difference is named",
            node: own(),
            warehouse: Warehouse::Databricks,
            allowed: Differences::Allowed,
            expected_differences: Ok(vec![NULL_OVER_ZERO]),
        },
        DifferenceTestCase {
            description: "a written divisor is never zero, so nothing differs",
            node: clickhouse_divide(OnZero::ErrorEvenIfDividendNull, one(), one()),
            warehouse: Warehouse::Databricks,
            allowed: Differences::Refused,
            expected_differences: Ok(vec![]),
        },
        DifferenceTestCase {
            description: "a difference used twice is named once",
            node: clickhouse_divide(OnZero::ErrorEvenIfDividendNull, own(), by()),
            warehouse: Warehouse::Databricks,
            allowed: Differences::Allowed,
            expected_differences: Ok(vec![NULL_OVER_ZERO]),
        },
        DifferenceTestCase {
            description: "one inside an exact divide is still named",
            node: clickhouse_divide(OnZero::Error, own(), by()),
            warehouse: Warehouse::Databricks,
            allowed: Differences::Allowed,
            expected_differences: Ok(vec![NULL_OVER_ZERO]),
        },
        DifferenceTestCase {
            description: "strict refuses and names it",
            node: clickhouse_divide(OnZero::Error, own(), by()),
            warehouse: Warehouse::Databricks,
            allowed: Differences::Refused,
            expected_differences: Err(Refusal::OnlyWithDifference {
                operation: "exact divide",
                difference: NULL_OVER_ZERO.name,
            }),
        },
        DifferenceTestCase {
            description: "PostgreSQL's divide is exact on PostgreSQL",
            node: postgres_divide(one()),
            warehouse: Warehouse::Postgres,
            allowed: Differences::Refused,
            expected_differences: Ok(vec![]),
        },
        DifferenceTestCase {
            description: "PostgreSQL's decimals are named elsewhere",
            node: postgres_divide(one()),
            warehouse: Warehouse::Databricks,
            allowed: Differences::Allowed,
            expected_differences: Ok(vec![QUOTIENT_DECIMALS]),
        },
        DifferenceTestCase {
            description: "strict refuses PostgreSQL's decimals and names them",
            node: postgres_divide(one()),
            warehouse: Warehouse::Databricks,
            allowed: Differences::Refused,
            expected_differences: Err(Refusal::OnlyWithDifference {
                operation: "exact divide",
                difference: QUOTIENT_DECIMALS.name,
            }),
        },
        DifferenceTestCase {
            description: "PostgreSQL's decimals are named around a calculation nothing rounds",
            node: postgres_divide(Node::Operation {
                operation: Operation::Negate {
                    value: DIGIT,
                    past: PastType::Error,
                },
                operands: vec![one()],
            }),
            warehouse: Warehouse::Databricks,
            allowed: Differences::Allowed,
            expected_differences: Ok(vec![QUOTIENT_DECIMALS]),
        },
        DifferenceTestCase {
            description: "PostgreSQL's divide inside another is refused",
            node: clickhouse_divide(OnZero::Error, postgres_divide(one()), by()),
            warehouse: Warehouse::Databricks,
            allowed: Differences::Allowed,
            expected_differences: Err(Refusal::NoRecipe {
                operation: "exact divide",
            }),
        },
        DifferenceTestCase {
            description: "PostgreSQL's divide around another is refused",
            node: postgres_divide(clickhouse_divide(OnZero::Error, one(), by())),
            warehouse: Warehouse::Databricks,
            allowed: Differences::Allowed,
            expected_differences: Err(Refusal::NoRecipe {
                operation: "exact divide",
            }),
        },
        DifferenceTestCase {
            description: "an answer rounding can carry past its type is named, even in strict",
            node: divide_to_one_decimal(5),
            warehouse: Warehouse::DuckDb,
            allowed: Differences::Refused,
            expected_differences: Ok(vec![TOO_LARGE]),
        },
        DifferenceTestCase {
            description: "one its type always holds is not",
            node: divide_to_one_decimal(6),
            warehouse: Warehouse::DuckDb,
            allowed: Differences::Refused,
            expected_differences: Ok(vec![]),
        },
        DifferenceTestCase {
            description: "a whole number that wraps round on ClickHouse does so on ClickHouse",
            node: whole_add(PastType::Wraps),
            warehouse: Warehouse::ClickHouse,
            allowed: Differences::Refused,
            expected_differences: Ok(vec![]),
        },
        DifferenceTestCase {
            description: "elsewhere it is right or fails, which is named",
            node: whole_add(PastType::Wraps),
            warehouse: Warehouse::DuckDb,
            allowed: Differences::Allowed,
            expected_differences: Ok(vec![WRAPPED, TOO_LARGE]),
        },
        DifferenceTestCase {
            description: "strict refuses it and names it",
            node: whole_add(PastType::Wraps),
            warehouse: Warehouse::DuckDb,
            allowed: Differences::Refused,
            expected_differences: Err(Refusal::OnlyWithDifference {
                operation: "add whole numbers",
                difference: WRAPPED.name,
            }),
        },
        DifferenceTestCase {
            description: "a minus sign keeps ClickHouse's own answer on ClickHouse",
            node: wrapping_negate(whole_sum()),
            warehouse: Warehouse::ClickHouse,
            allowed: Differences::Refused,
            expected_differences: Ok(vec![TOO_LARGE]),
        },
        DifferenceTestCase {
            description: "elsewhere it is right or fails, which is named beside the sum's own",
            node: wrapping_negate(whole_sum()),
            warehouse: Warehouse::DuckDb,
            allowed: Differences::Allowed,
            expected_differences: Ok(vec![TOO_LARGE, WRAPPED]),
        },
        DifferenceTestCase {
            description: "strict refuses that minus sign",
            node: wrapping_negate(whole_sum()),
            warehouse: Warehouse::DuckDb,
            allowed: Differences::Refused,
            expected_differences: Err(Refusal::OnlyWithDifference {
                operation: "negate",
                difference: WRAPPED.name,
            }),
        },
        DifferenceTestCase {
            description: "a column never holds the number a minus sign wraps",
            node: wrapping_negate(plain_column("a")),
            warehouse: Warehouse::DuckDb,
            allowed: Differences::Refused,
            expected_differences: Ok(vec![]),
        },
        DifferenceTestCase {
            description: "an unsigned number ClickHouse rounds down is right elsewhere, and fits",
            node: unsigned_round(),
            warehouse: Warehouse::DuckDb,
            allowed: Differences::Allowed,
            expected_differences: Ok(vec![ROUNDED_DOWN]),
        },
        DifferenceTestCase {
            description: "strict refuses that too",
            node: unsigned_round(),
            warehouse: Warehouse::DuckDb,
            allowed: Differences::Refused,
            expected_differences: Err(Refusal::OnlyWithDifference {
                operation: "round a whole number",
                difference: ROUNDED_DOWN.name,
            }),
        },
        DifferenceTestCase {
            description: "Databricks's pmod wraps round on Databricks as well",
            node: wrapping_pmod(),
            warehouse: Warehouse::Databricks,
            allowed: Differences::Refused,
            expected_differences: Ok(vec![]),
        },
        DifferenceTestCase {
            description: "elsewhere that pmod is right, which is named",
            node: wrapping_pmod(),
            warehouse: Warehouse::Snowflake,
            allowed: Differences::Allowed,
            expected_differences: Ok(vec![WRAPPED_PMOD]),
        },
        DifferenceTestCase {
            description: "strict refuses that pmod",
            node: wrapping_pmod(),
            warehouse: Warehouse::Snowflake,
            allowed: Differences::Refused,
            expected_differences: Err(Refusal::OnlyWithDifference {
                operation: "remainder",
                difference: WRAPPED_PMOD.name,
            }),
        },
        DifferenceTestCase {
            description: "elsewhere a rounding that wraps on ClickHouse is right, which is named",
            node: wrapping_round(PastRounding::Wraps),
            warehouse: Warehouse::Databricks,
            allowed: Differences::Allowed,
            expected_differences: Ok(vec![TOO_LARGE, WRAPPED_ROUNDING]),
        },
        DifferenceTestCase {
            description: "Snowflake's wrong numbers are not ClickHouse's",
            node: wrapping_round(PastRounding::WrapsBeforeCut),
            warehouse: Warehouse::ClickHouse,
            allowed: Differences::Allowed,
            expected_differences: Ok(vec![TOO_LARGE, WRAPPED_ROUNDING]),
        },
        DifferenceTestCase {
            description: "strict refuses that rounding",
            node: wrapping_round(PastRounding::Wraps),
            warehouse: Warehouse::Databricks,
            allowed: Differences::Refused,
            expected_differences: Err(Refusal::OnlyWithDifference {
                operation: "round",
                difference: WRAPPED_ROUNDING.name,
            }),
        },
        DifferenceTestCase {
            description: "strict refuses Snowflake's as well",
            node: wrapping_round(PastRounding::WrapsBeforeCut),
            warehouse: Warehouse::ClickHouse,
            allowed: Differences::Refused,
            expected_differences: Err(Refusal::OnlyWithDifference {
                operation: "round",
                difference: WRAPPED_ROUNDING.name,
            }),
        },
        DifferenceTestCase {
            description: "a sum would carry that wrong number on",
            node: plus_column(wrapping_round(PastRounding::Wraps)),
            warehouse: Warehouse::Databricks,
            allowed: Differences::Allowed,
            expected_differences: Err(Refusal::NoRecipe {
                operation: "calculating with a rounding that may wrap round",
            }),
        },
        DifferenceTestCase {
            description: "Databricks's try_divide is NULL for an answer too large there as well",
            node: safe_divide(38),
            warehouse: Warehouse::Databricks,
            allowed: Differences::Refused,
            expected_differences: Ok(vec![]),
        },
        DifferenceTestCase {
            description: "elsewhere that divide fails or is right, which is named",
            node: safe_divide(38),
            warehouse: Warehouse::Snowflake,
            allowed: Differences::Allowed,
            expected_differences: Ok(vec![NULL_WHEN_LARGE]),
        },
        DifferenceTestCase {
            description: "strict refuses that divide",
            node: safe_divide(38),
            warehouse: Warehouse::Snowflake,
            allowed: Differences::Refused,
            expected_differences: Err(Refusal::OnlyWithDifference {
                operation: "exact divide",
                difference: NULL_WHEN_LARGE.name,
            }),
        },
        DifferenceTestCase {
            description: "an answer that always fits is exact",
            node: safe_divide(27),
            warehouse: Warehouse::Snowflake,
            allowed: Differences::Refused,
            expected_differences: Ok(vec![]),
        },
        DifferenceTestCase {
            description: "a greatest would skip the NULL of an answer too large",
            node: greatest_beside_digit(Nulls::Skipped, safe_divide(38)),
            warehouse: Warehouse::Snowflake,
            allowed: Differences::Allowed,
            expected_differences: Err(Refusal::NoRecipe {
                operation: "a function that would skip a NULL that stands for a failure",
            }),
        },
        DifferenceTestCase {
            description: "BigQuery's own safe whole divide is NULL for an answer too large",
            node: safe_whole_divide(),
            warehouse: Warehouse::BigQuery,
            allowed: Differences::Refused,
            expected_differences: Ok(vec![]),
        },
        DifferenceTestCase {
            description: "elsewhere the one quotient too large is looked for first",
            node: safe_whole_divide(),
            warehouse: Warehouse::Postgres,
            allowed: Differences::Refused,
            expected_differences: Ok(vec![]),
        },
        DifferenceTestCase {
            description: "BigQuery's own safe rounding is NULL for an answer too large",
            node: safe_round(),
            warehouse: Warehouse::BigQuery,
            allowed: Differences::Refused,
            expected_differences: Ok(vec![]),
        },
        DifferenceTestCase {
            description: "elsewhere a safe rounding fails or is right, which is named",
            node: safe_round(),
            warehouse: Warehouse::Postgres,
            allowed: Differences::Allowed,
            expected_differences: Ok(vec![NULL_WHEN_LARGE]),
        },
        DifferenceTestCase {
            description: "strict refuses a safe rounding",
            node: safe_round(),
            warehouse: Warehouse::Postgres,
            allowed: Differences::Refused,
            expected_differences: Err(Refusal::OnlyWithDifference {
                operation: "round",
                difference: NULL_WHEN_LARGE.name,
            }),
        },
        DifferenceTestCase {
            description: "a cast that fails on NULL is itself on ClickHouse",
            node: short_cast(PastType::Error, CastNull::Error),
            warehouse: Warehouse::ClickHouse,
            allowed: Differences::Refused,
            expected_differences: Ok(vec![]),
        },
        DifferenceTestCase {
            description: "elsewhere it gives NULL, which is named",
            node: short_cast(PastType::Error, CastNull::Error),
            warehouse: Warehouse::Postgres,
            allowed: Differences::Allowed,
            expected_differences: Ok(vec![CAST_NULL]),
        },
        DifferenceTestCase {
            description: "strict refuses that NULL",
            node: short_cast(PastType::Error, CastNull::Error),
            warehouse: Warehouse::Postgres,
            allowed: Differences::Refused,
            expected_differences: Err(Refusal::OnlyWithDifference {
                operation: "cast to a whole number",
                difference: CAST_NULL.name,
            }),
        },
        DifferenceTestCase {
            description: "a greatest would skip it",
            node: greatest_beside_digit(
                Nulls::Skipped,
                short_cast(PastType::Error, CastNull::Error),
            ),
            warehouse: Warehouse::Postgres,
            allowed: Differences::Allowed,
            expected_differences: Err(Refusal::NoRecipe {
                operation: "a function that would skip a NULL that stands for a failure",
            }),
        },
        DifferenceTestCase {
            description: "one that may fail under a NULL is itself on ClickHouse",
            node: decimal_cast(),
            warehouse: Warehouse::ClickHouse,
            allowed: Differences::Refused,
            expected_differences: Ok(vec![]),
        },
        DifferenceTestCase {
            description: "elsewhere that gives NULL, which is named",
            node: decimal_cast(),
            warehouse: Warehouse::Postgres,
            allowed: Differences::Allowed,
            expected_differences: Ok(vec![CAST_NULL]),
        },
        DifferenceTestCase {
            description: "strict refuses that one too",
            node: decimal_cast(),
            warehouse: Warehouse::Postgres,
            allowed: Differences::Refused,
            expected_differences: Err(Refusal::OnlyWithDifference {
                operation: "cast to a whole number",
                difference: CAST_NULL.name,
            }),
        },
        DifferenceTestCase {
            description: "and a greatest would skip its NULL",
            node: greatest_beside_digit(Nulls::Skipped, decimal_cast()),
            warehouse: Warehouse::Postgres,
            allowed: Differences::Allowed,
            expected_differences: Err(Refusal::NoRecipe {
                operation: "a function that would skip a NULL that stands for a failure",
            }),
        },
        DifferenceTestCase {
            description: "a cast to 60 digits on its own needs no more than its numbers have on Snowflake",
            node: wide_cast(CastNull::Null),
            warehouse: Warehouse::Snowflake,
            allowed: Differences::Refused,
            expected_differences: Ok(vec![]),
        },
        DifferenceTestCase {
            description: "inside another step it needs all 60 on Snowflake",
            node: wide_negate(wide_cast(CastNull::Null)),
            warehouse: Warehouse::Snowflake,
            allowed: Differences::Allowed,
            expected_differences: Err(Refusal::NoRecipe {
                operation: "cast to a decimal",
            }),
        },
        DifferenceTestCase {
            description: "a cast to 60 digits on its own needs no more than its numbers have on Databricks",
            node: wide_cast(CastNull::Null),
            warehouse: Warehouse::Databricks,
            allowed: Differences::Refused,
            expected_differences: Ok(vec![]),
        },
        DifferenceTestCase {
            description: "inside another step it needs all 60 on Databricks",
            node: wide_negate(wide_cast(CastNull::Null)),
            warehouse: Warehouse::Databricks,
            allowed: Differences::Allowed,
            expected_differences: Err(Refusal::NoRecipe {
                operation: "cast to a decimal",
            }),
        },
        DifferenceTestCase {
            description: "a cast to 60 digits on its own needs no more than its numbers have on DuckDb",
            node: wide_cast(CastNull::Null),
            warehouse: Warehouse::DuckDb,
            allowed: Differences::Refused,
            expected_differences: Ok(vec![]),
        },
        DifferenceTestCase {
            description: "inside another step it needs all 60 on DuckDb",
            node: wide_negate(wide_cast(CastNull::Null)),
            warehouse: Warehouse::DuckDb,
            allowed: Differences::Allowed,
            expected_differences: Err(Refusal::NoRecipe {
                operation: "cast to a decimal",
            }),
        },
        DifferenceTestCase {
            description: "which PostgreSQL has",
            node: wide_negate(wide_cast(CastNull::Null)),
            warehouse: Warehouse::Postgres,
            allowed: Differences::Refused,
            expected_differences: Ok(vec![]),
        },
        DifferenceTestCase {
            description: "a cast to 60 digits that fails on NULL gives NULL elsewhere",
            node: wide_cast(CastNull::Error),
            warehouse: Warehouse::Postgres,
            allowed: Differences::Allowed,
            expected_differences: Ok(vec![CAST_NULL]),
        },
        DifferenceTestCase {
            description: "strict refuses the NULL of a cast to 60 digits",
            node: wide_cast(CastNull::Error),
            warehouse: Warehouse::Postgres,
            allowed: Differences::Refused,
            expected_differences: Err(Refusal::OnlyWithDifference {
                operation: "cast to a decimal",
                difference: CAST_NULL.name,
            }),
        },
        DifferenceTestCase {
            description: "strict refuses a cast that goes round",
            node: short_cast(PastType::Wraps, CastNull::Null),
            warehouse: Warehouse::Snowflake,
            allowed: Differences::Refused,
            expected_differences: Err(Refusal::OnlyWithDifference {
                operation: "cast to a whole number",
                difference: WRAPPED.name,
            }),
        },
        DifferenceTestCase {
            description: "a cast that fails is exact on its own",
            node: short_cast(PastType::Error, CastNull::Null),
            warehouse: Warehouse::Snowflake,
            allowed: Differences::Refused,
            expected_differences: Ok(vec![]),
        },
        DifferenceTestCase {
            description: "beside a number that may be NULL its failure may not show",
            node: short_divide(
                short_cast(PastType::Error, CastNull::Null),
                plain_column("b"),
            ),
            warehouse: Warehouse::Snowflake,
            allowed: Differences::Refused,
            expected_differences: Ok(vec![TOO_LARGE]),
        },
        DifferenceTestCase {
            description: "beside a written number it does",
            node: short_divide(
                short_cast(PastType::Error, CastNull::Null),
                Node::Value(Value::Integer(7)),
            ),
            warehouse: Warehouse::Snowflake,
            allowed: Differences::Refused,
            expected_differences: Ok(vec![]),
        },
        DifferenceTestCase {
            description: "one that is NULL past its type never fails",
            node: short_divide(
                short_cast(PastType::Null, CastNull::Null),
                plain_column("b"),
            ),
            warehouse: Warehouse::Snowflake,
            allowed: Differences::Refused,
            expected_differences: Ok(vec![]),
        },
        DifferenceTestCase {
            description: "a whole number that fails past its type is allowed in strict",
            node: whole_add(PastType::Error),
            warehouse: Warehouse::ClickHouse,
            allowed: Differences::Refused,
            expected_differences: Ok(vec![TOO_LARGE]),
        },
    ];

    for test_case in test_cases {
        assert_eq!(
            write(&test_case.node, test_case.warehouse, test_case.allowed)
                .map(|written| written.differences),
            test_case.expected_differences,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_an_answer_wider_than_the_warehouse_holds_when_writing_then_only_whole_digits_are_given_up()
{
    let test_cases = [
        DifferenceTestCase {
            description: "PostgreSQL holds it",
            node: postgres_arithmetic(Operator::Add, 0, 0),
            warehouse: Warehouse::Postgres,
            allowed: Differences::Refused,
            expected_differences: Ok(vec![]),
        },
        DifferenceTestCase {
            description: "39 digits elsewhere, named even in strict",
            node: postgres_arithmetic(Operator::Add, 0, 0),
            warehouse: Warehouse::Snowflake,
            allowed: Differences::Refused,
            expected_differences: Ok(vec![TOO_LARGE_ELSEWHERE]),
        },
        DifferenceTestCase {
            description: "18 digits left before the point",
            node: postgres_arithmetic(Operator::Multiply, 10, 10),
            warehouse: Warehouse::DuckDb,
            allowed: Differences::Allowed,
            expected_differences: Ok(vec![TOO_LARGE_ELSEWHERE]),
        },
        DifferenceTestCase {
            description: "17 are too few",
            node: postgres_arithmetic(Operator::Multiply, 10, 11),
            warehouse: Warehouse::DuckDb,
            allowed: Differences::Allowed,
            expected_differences: Err(Refusal::NoRecipe {
                operation: "multiply",
            }),
        },
        DifferenceTestCase {
            description: "two large sides can be close, and one does not fit",
            node: postgres_arithmetic(Operator::Subtract, 10, 2),
            warehouse: Warehouse::DuckDb,
            allowed: Differences::Allowed,
            expected_differences: Err(Refusal::NoRecipe {
                operation: "subtract",
            }),
        },
        DifferenceTestCase {
            description: "a wide type whose answers always fit needs no difference",
            node: bigquery_multiply(),
            warehouse: Warehouse::DuckDb,
            allowed: Differences::Refused,
            expected_differences: Ok(vec![]),
        },
        DifferenceTestCase {
            description: "decimals an answer inside never has take no room",
            node: bigquery_square_plus(),
            warehouse: Warehouse::Databricks,
            allowed: Differences::Refused,
            expected_differences: Ok(vec![]),
        },
        DifferenceTestCase {
            description: "nor do they when the sum is checked against its type first",
            node: bigquery_sum_over_nullif(),
            warehouse: Warehouse::Snowflake,
            allowed: Differences::Refused,
            expected_differences: Ok(vec![TOO_LARGE]),
        },
        DifferenceTestCase {
            description: "ClickHouse holds 76 digits",
            node: postgres_arithmetic(Operator::Multiply, 10, 2),
            warehouse: Warehouse::ClickHouse,
            allowed: Differences::Refused,
            expected_differences: Ok(vec![]),
        },
    ];

    for test_case in test_cases {
        assert_eq!(
            write(&test_case.node, test_case.warehouse, test_case.allowed)
                .map(|written| written.differences),
            test_case.expected_differences,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_floating_point_divide_when_writing_then_each_difference_is_named_only_where_it_can_show()
{
    let column = |name: &str| {
        Node::Column(Column {
            relation: None,
            name: name.to_owned(),
        })
    };
    let floats = || float_divide(column("a"), column("b"));
    let digits = |precision: u8, rule: ToFloatRule| {
        let kind = NumberType::Decimal(DecimalType {
            precision,
            scale: 2,
        });
        as_float(column("b"), kind, rule)
    };
    let long = || float_divide(column("a"), digits(38, ToFloatRule::LongDigitsThenDivide));
    let long_remainder = || {
        float_remainder(
            FloatRemainderRule::Divided(PastFloat::InfinityOrZero),
            digits(38, ToFloatRule::LongDigitsThenDivide),
        )
    };
    let exact = || {
        float_divide(
            digits(10, ToFloatRule::Nearest),
            as_float(
                Node::Value(Value::Integer(3)),
                NumberType::Decimal(DIGIT),
                ToFloatRule::Nearest,
            ),
        )
    };
    let test_cases = [
        DifferenceTestCase {
            description: "DuckDB has the same limits",
            node: floats(),
            warehouse: Warehouse::DuckDb,
            allowed: Differences::Refused,
            expected_differences: Ok(vec![]),
        },
        DifferenceTestCase {
            description: "PostgreSQL fails past them, which is named",
            node: floats(),
            warehouse: Warehouse::Postgres,
            allowed: Differences::Allowed,
            expected_differences: Ok(vec![FLOAT_LIMITS]),
        },
        DifferenceTestCase {
            description: "strict allows that and still names it",
            node: floats(),
            warehouse: Warehouse::Postgres,
            allowed: Differences::Refused,
            expected_differences: Ok(vec![FLOAT_LIMITS]),
        },
        DifferenceTestCase {
            description: "a decimal over a number that is not zero never comes near them",
            node: exact(),
            warehouse: Warehouse::Postgres,
            allowed: Differences::Refused,
            expected_differences: Ok(vec![]),
        },
        DifferenceTestCase {
            description: "ClickHouse rounds a long decimal its own way",
            node: long(),
            warehouse: Warehouse::ClickHouse,
            allowed: Differences::Refused,
            expected_differences: Ok(vec![]),
        },
        DifferenceTestCase {
            description: "elsewhere its last bit can differ, which is named",
            node: long(),
            warehouse: Warehouse::DuckDb,
            allowed: Differences::Allowed,
            expected_differences: Ok(vec![LONG_DIGITS]),
        },
        DifferenceTestCase {
            description: "strict refuses that and names it",
            node: long(),
            warehouse: Warehouse::DuckDb,
            allowed: Differences::Refused,
            expected_differences: Err(Refusal::OnlyWithDifference {
                operation: "number as floating point",
                difference: LONG_DIGITS.name,
            }),
        },
        DifferenceTestCase {
            description: "ClickHouse has its own remainder of it",
            node: long_remainder(),
            warehouse: Warehouse::ClickHouse,
            allowed: Differences::Refused,
            expected_differences: Ok(vec![]),
        },
        DifferenceTestCase {
            description: "elsewhere that bit could move a remainder by the whole divisor",
            node: long_remainder(),
            warehouse: Warehouse::DuckDb,
            allowed: Differences::Allowed,
            expected_differences: Err(Refusal::NoRecipe {
                operation: LAST_BIT_INSIDE,
            }),
        },
    ];

    for test_case in test_cases {
        assert_eq!(
            write(&test_case.node, test_case.warehouse, test_case.allowed)
                .map(|written| written.differences),
            test_case.expected_differences,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_power_or_a_maths_function_when_writing_then_its_last_digits_are_named_and_nothing_calculates_with_it()
 {
    let refused = || {
        Err(Refusal::OnlyWithDifference {
            operation: "power",
            difference: POWER_DIGITS.name,
        })
    };
    let test_cases = [
        DifferenceTestCase {
            description: "the warehouses' last digits can differ, which is named",
            node: float_power(plain_column("a"), plain_column("b")),
            warehouse: Warehouse::ClickHouse,
            allowed: Differences::Allowed,
            expected_differences: Ok(vec![POWER_DIGITS]),
        },
        DifferenceTestCase {
            description: "strict refuses that and names it",
            node: float_power(plain_column("a"), plain_column("b")),
            warehouse: Warehouse::DuckDb,
            allowed: Differences::Refused,
            expected_differences: refused(),
        },
        DifferenceTestCase {
            description: "a calculation could make the gap larger",
            node: float_divide(
                plain_column("a"),
                float_power(plain_column("a"), plain_column("b")),
            ),
            warehouse: Warehouse::DuckDb,
            allowed: Differences::Allowed,
            expected_differences: Err(Refusal::NoRecipe {
                operation: "calculating with a power or a maths function",
            }),
        },
        DifferenceTestCase {
            description: "a maths function's last digits are named too, also on the warehouse it came from",
            node: float_secant(),
            warehouse: Warehouse::Snowflake,
            allowed: Differences::Allowed,
            expected_differences: Ok(vec![MATHS_DIGITS]),
        },
        DifferenceTestCase {
            description: "strict refuses a maths function",
            node: float_secant(),
            warehouse: Warehouse::DuckDb,
            allowed: Differences::Refused,
            expected_differences: Err(Refusal::OnlyWithDifference {
                operation: "secant",
                difference: MATHS_DIGITS.name,
            }),
        },
        DifferenceTestCase {
            description: "a safe power is NULL past the limits where the target gives infinity",
            node: safe_power(plain_column("a"), plain_column("b")),
            warehouse: Warehouse::DuckDb,
            allowed: Differences::Allowed,
            expected_differences: Ok(vec![POWER_DIGITS]),
        },
        DifferenceTestCase {
            description: "PostgreSQL fails where a safe power is NULL, which is named",
            node: safe_power(plain_column("a"), plain_column("b")),
            warehouse: Warehouse::Postgres,
            allowed: Differences::Allowed,
            expected_differences: Ok(vec![NULL_WHEN_LARGE, POWER_DIGITS, FLOAT_LIMITS]),
        },
        DifferenceTestCase {
            description: "a safe cosecant is NULL on PostgreSQL too",
            node: safe_cosecant(plain_column("a")),
            warehouse: Warehouse::Postgres,
            allowed: Differences::Allowed,
            expected_differences: Ok(vec![MATHS_DIGITS]),
        },
        DifferenceTestCase {
            description: "a long side just past the largest number can be that number, so the limits are named",
            node: long_side(plain_column("a"), plain_column("b")),
            warehouse: Warehouse::DuckDb,
            allowed: Differences::Allowed,
            expected_differences: Ok(vec![MATHS_DIGITS, FLOAT_LIMITS]),
        },
        DifferenceTestCase {
            description: "a long side beside an exact number never gets there",
            node: long_side(
                plain_column("a"),
                as_float(
                    plain_column("b"),
                    NumberType::Decimal(DIGIT),
                    ToFloatRule::Nearest,
                ),
            ),
            warehouse: Warehouse::DuckDb,
            allowed: Differences::Allowed,
            expected_differences: Ok(vec![MATHS_DIGITS]),
        },
        DifferenceTestCase {
            description: "nothing calculates with a maths function",
            node: float_divide(float_secant(), plain_column("b")),
            warehouse: Warehouse::DuckDb,
            allowed: Differences::Allowed,
            expected_differences: Err(Refusal::NoRecipe {
                operation: "calculating with a power or a maths function",
            }),
        },
        DifferenceTestCase {
            description: "so could one around a mark",
            node: float_divide(
                Node::Operation {
                    operation: Operation::MayHideFailure(Hides::BesideNull),
                    operands: vec![float_power(plain_column("a"), plain_column("b"))],
                },
                plain_column("a"),
            ),
            warehouse: Warehouse::DuckDb,
            allowed: Differences::Allowed,
            expected_differences: Err(Refusal::NoRecipe {
                operation: "calculating with a power or a maths function",
            }),
        },
    ];

    for test_case in test_cases {
        assert_eq!(
            write(&test_case.node, test_case.warehouse, test_case.allowed)
                .map(|written| written.differences),
            test_case.expected_differences,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_divide_by_zero_that_may_go_unnoticed_when_writing_then_it_is_named_or_refused() {
    let hidden = || Node::Operation {
        operation: Operation::MayHideFailure(Hides::BesideZeroOrNull),
        operands: vec![column_times_divide()],
    };
    let two_digits = DecimalType {
        precision: 2,
        scale: 0,
    };
    let with_digit = |operator: Operator, node: Node| Node::Operation {
        operation: Operation::Arithmetic {
            operator,
            left: two_digits,
            right: DIGIT,
            result: DecimalType {
                precision: 3,
                scale: 0,
            },
            steps: Steps::Exact,
        },
        operands: vec![node, digit_divide()],
    };
    let refused = || {
        Err(Refusal::NoRecipe {
            operation: "calculating with a multiply that may miss a divide by zero",
        })
    };
    let test_cases = [
        DifferenceTestCase {
            description: "another warehouse always notices it",
            node: hidden(),
            warehouse: Warehouse::Databricks,
            allowed: Differences::Allowed,
            expected_differences: Ok(vec![MISSED_ZERO]),
        },
        DifferenceTestCase {
            description: "so does the SQL for the warehouse it came from",
            node: hidden(),
            warehouse: Warehouse::Snowflake,
            allowed: Differences::Allowed,
            expected_differences: Ok(vec![MISSED_ZERO]),
        },
        DifferenceTestCase {
            description: "a multiply keeps the 0 it may have given",
            node: with_digit(Operator::Multiply, hidden()),
            warehouse: Warehouse::Databricks,
            allowed: Differences::Allowed,
            expected_differences: Ok(vec![MISSED_ZERO]),
        },
        DifferenceTestCase {
            description: "a subtract would make another number of it",
            node: with_digit(Operator::Subtract, hidden()),
            warehouse: Warehouse::Databricks,
            allowed: Differences::Allowed,
            expected_differences: refused(),
        },
        DifferenceTestCase {
            description: "and so would an add further out, even in strict",
            node: with_digit(
                Operator::Add,
                Node::Operation {
                    operation: Operation::Negate {
                        value: two_digits,
                        past: PastType::Error,
                    },
                    operands: vec![hidden()],
                },
            ),
            warehouse: Warehouse::Databricks,
            allowed: Differences::Refused,
            expected_differences: refused(),
        },
        DifferenceTestCase {
            description: "a floating-point divide by NaN would make NaN of it",
            node: float_divide(
                as_float(
                    hidden(),
                    NumberType::Decimal(two_digits),
                    ToFloatRule::Nearest,
                ),
                Node::Column(Column {
                    relation: None,
                    name: "f".to_owned(),
                }),
            ),
            warehouse: Warehouse::ClickHouse,
            allowed: Differences::Allowed,
            expected_differences: refused(),
        },
        DifferenceTestCase {
            description: "an add that may miss it gives NULL, which stays NULL",
            node: with_digit(
                Operator::Add,
                Node::Operation {
                    operation: Operation::MayHideFailure(Hides::BesideZeroOrNull),
                    operands: vec![Node::Operation {
                        operation: Operation::Arithmetic {
                            operator: Operator::Add,
                            left: DIGIT,
                            right: DIGIT,
                            result: two_digits,
                            steps: Steps::Exact,
                        },
                        operands: vec![digit_divide(), digit_divide()],
                    }],
                },
            ),
            warehouse: Warehouse::Databricks,
            allowed: Differences::Allowed,
            expected_differences: Ok(vec![MISSED_ZERO]),
        },
        DifferenceTestCase {
            description: "a square root whose failure goes unnoticed has a name of its own",
            node: missed_root(plain_column("b")),
            warehouse: Warehouse::DuckDb,
            allowed: Differences::Allowed,
            expected_differences: Ok(vec![MISSED_ROOT]),
        },
        DifferenceTestCase {
            description: "a root that is NULL below zero hides no failure of a column",
            node: safe_root(plain_column("b")),
            warehouse: Warehouse::DuckDb,
            allowed: Differences::Refused,
            expected_differences: Ok(vec![]),
        },
        DifferenceTestCase {
            description: "a divide that is too large below zero can become NULL",
            node: safe_root(bigquery_float_divide(plain_column("a"), plain_column("b"))),
            warehouse: Warehouse::DuckDb,
            allowed: Differences::Allowed,
            expected_differences: Ok(vec![FLOAT_LIMITS, ROOT_PAST_LIMITS]),
        },
        DifferenceTestCase {
            description: "PostgreSQL fails on that divide too",
            node: safe_root(bigquery_float_divide(plain_column("a"), plain_column("b"))),
            warehouse: Warehouse::Postgres,
            allowed: Differences::Allowed,
            expected_differences: Ok(vec![FLOAT_LIMITS]),
        },
        DifferenceTestCase {
            description: "strict refuses that NULL",
            node: safe_root(bigquery_float_divide(plain_column("a"), plain_column("b"))),
            warehouse: Warehouse::DuckDb,
            allowed: Differences::Refused,
            expected_differences: Err(Refusal::OnlyWithDifference {
                operation: "square root",
                difference: ROOT_PAST_LIMITS.name,
            }),
        },
        DifferenceTestCase {
            description: "a divide of a divide could have failed earlier",
            node: safe_root(bigquery_float_divide(
                bigquery_float_divide(plain_column("a"), plain_column("b")),
                plain_column("c"),
            )),
            warehouse: Warehouse::DuckDb,
            allowed: Differences::Allowed,
            expected_differences: Err(Refusal::NoRecipe {
                operation: "a square root that is NULL below zero, of a calculation that can be too large",
            }),
        },
        DifferenceTestCase {
            description: "strict refuses that root",
            node: missed_root(plain_column("b")),
            warehouse: Warehouse::DuckDb,
            allowed: Differences::Refused,
            expected_differences: Err(Refusal::OnlyWithDifference {
                operation: "failure that may go unnoticed",
                difference: MISSED_ROOT.name,
            }),
        },
        DifferenceTestCase {
            description: "a divide under that root can go unnoticed too",
            node: missed_root(as_float(
                digit_divide(),
                NumberType::Decimal(DIGIT),
                ToFloatRule::Nearest,
            )),
            warehouse: Warehouse::DuckDb,
            allowed: Differences::Allowed,
            expected_differences: Ok(vec![MISSED_ZERO, MISSED_ROOT]),
        },
        DifferenceTestCase {
            description: "a greatest would skip the NULL of a missed root",
            node: greatest_beside_digit(Nulls::Skipped, missed_root(plain_column("b"))),
            warehouse: Warehouse::DuckDb,
            allowed: Differences::Allowed,
            expected_differences: Err(Refusal::NoRecipe {
                operation: "a function that would skip a NULL that stands for a failure",
            }),
        },
        DifferenceTestCase {
            description: "a number too large that goes unnoticed has a name of its own",
            node: missed_large(whole_add(PastType::Error), plain_column("b")),
            warehouse: Warehouse::Databricks,
            allowed: Differences::Allowed,
            expected_differences: Ok(vec![TOO_LARGE, MISSED_LARGE]),
        },
        DifferenceTestCase {
            description: "so it has where the step is written in a larger type",
            node: missed_large(whole_add(PastType::Error), plain_column("b")),
            warehouse: Warehouse::Snowflake,
            allowed: Differences::Allowed,
            expected_differences: Ok(vec![TOO_LARGE, MISSED_LARGE]),
        },
        DifferenceTestCase {
            description: "strict refuses that number",
            node: missed_large(whole_add(PastType::Error), plain_column("b")),
            warehouse: Warehouse::Databricks,
            allowed: Differences::Refused,
            expected_differences: Err(Refusal::OnlyWithDifference {
                operation: "failure that may go unnoticed",
                difference: MISSED_LARGE.name,
            }),
        },
        DifferenceTestCase {
            description: "strict refuses it and names it",
            node: hidden(),
            warehouse: Warehouse::Databricks,
            allowed: Differences::Refused,
            expected_differences: Err(Refusal::OnlyWithDifference {
                operation: "failure that may go unnoticed",
                difference: MISSED_ZERO.name,
            }),
        },
    ];

    for test_case in test_cases {
        assert_eq!(
            write(&test_case.node, test_case.warehouse, test_case.allowed)
                .map(|written| written.differences),
            test_case.expected_differences,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_divide_beside_a_column_when_writing_then_a_null_column_cannot_hide_its_error() {
    let digit = NumberType::Decimal(DIGIT);
    let over = |number: i64| {
        float_divide(
            as_float(digit_divide(), digit, ToFloatRule::Nearest),
            as_float(
                Node::Value(Value::Integer(number)),
                digit,
                ToFloatRule::Nearest,
            ),
        )
    };
    let test_cases = [
        HiddenErrorTestCase {
            description: "Snowflake",
            node: column_times_divide(),
            warehouse: Warehouse::Snowflake,
            expected_sql: r#"CAST(GET(ARRAY_CONSTRUCT("n"), 0) AS NUMBER(1,0)) * CAST(GET(ARRAY_CONSTRUCT((CAST(ROUND(CAST("a" AS NUMBER(13,12)) / CAST("b" AS NUMBER(1,0)), 0, 'HALF_TO_EVEN') AS NUMBER(1,0)))), 0) AS NUMBER(1,0))"#,
        },
        HiddenErrorTestCase {
            description: "DuckDB",
            node: column_times_divide(),
            warehouse: Warehouse::DuckDb,
            expected_sql: r#"list_transform([{l: "n", r: (CAST(decimal_division(CAST("a" AS DECIMAL(1,0)), CAST("b" AS DECIMAL(1,0)), 0) AS DECIMAL(1,0)))}], lambda z: (z).l * (z).r)[1]"#,
        },
        HiddenErrorTestCase {
            description: "Databricks",
            node: column_times_divide(),
            warehouse: Warehouse::Databricks,
            expected_sql: "TRANSFORM(ARRAY(STRUCT(`n` AS l, (CAST(BROUND(CAST(`a` AS DECIMAL(1,0)) / CAST(`b` AS DECIMAL(1,0)), 0) AS DECIMAL(1,0))) AS r)), z -> CAST(z.l * z.r AS DECIMAL(2,0)))[0]",
        },
        HiddenErrorTestCase {
            description: "BigQuery",
            node: column_times_divide(),
            warehouse: Warehouse::BigQuery,
            expected_sql: "(SELECT l * r FROM UNNEST([STRUCT(`n` AS l, (CAST(ROUND(CAST(`a` AS BIGNUMERIC) / CAST(`b` AS BIGNUMERIC), 0, 'ROUND_HALF_EVEN') AS NUMERIC)) AS r)]))",
        },
        HiddenErrorTestCase {
            description: "PostgreSQL",
            node: column_times_divide(),
            warehouse: Warehouse::Postgres,
            expected_sql: r#"(SELECT "n") * (SELECT (CAST((SELECT CASE WHEN q * 1 % 2 IN (0.5, -0.5) THEN TRUNC(q, 0) ELSE ROUND(q, 0) END FROM (SELECT CAST("a" AS NUMERIC(2,1)) / CAST("b" AS NUMERIC(1,0)) AS q) AS d) AS NUMERIC(1,0))))"#,
        },
        HiddenErrorTestCase {
            description: "a written number turned into floating point cannot hide it",
            node: over(3),
            warehouse: Warehouse::DuckDb,
            expected_sql: r#"(CAST((CAST(decimal_division(CAST("a" AS DECIMAL(1,0)), CAST("b" AS DECIMAL(1,0)), 0) AS DECIMAL(1,0))) AS DOUBLE)) / 3e0"#,
        },
        HiddenErrorTestCase {
            description: "a written zero turned into floating point can",
            node: over(0),
            warehouse: Warehouse::DuckDb,
            expected_sql: r#"list_transform([{l: (CAST((CAST(decimal_division(CAST("a" AS DECIMAL(1,0)), CAST("b" AS DECIMAL(1,0)), 0) AS DECIMAL(1,0))) AS DOUBLE)), r: 0e0}], lambda z: (z).l / (z).r)[1]"#,
        },
    ];

    for test_case in test_cases {
        assert_eq!(
            write(&test_case.node, test_case.warehouse, Differences::Refused)
                .map(|written| written.sql),
            Ok(test_case.expected_sql.to_owned()),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_greatest_or_a_check_that_skips_null_when_a_side_has_one_for_an_error_then_only_that_is_refused()
 {
    let null_over_zero = || {
        clickhouse_divide(
            OnZero::ErrorEvenIfDividendNull,
            plain_column("a"),
            plain_column("b"),
        )
    };
    let missed = || Node::Operation {
        operation: Operation::MayHideFailure(Hides::BesideNull),
        operands: vec![column_times_divide()],
    };
    let refused = || {
        Err(Refusal::NoRecipe {
            operation: "a function that would skip a NULL that stands for a failure",
        })
    };
    let test_cases = [
        DifferenceTestCase {
            description: "NULL over zero, skipped",
            node: greatest_beside_digit(Nulls::Skipped, null_over_zero()),
            warehouse: Warehouse::DuckDb,
            allowed: Differences::Allowed,
            expected_differences: refused(),
        },
        DifferenceTestCase {
            description: "NULL over zero, kept",
            node: greatest_beside_digit(Nulls::NullIfAny, null_over_zero()),
            warehouse: Warehouse::DuckDb,
            allowed: Differences::Allowed,
            expected_differences: Ok(vec![NULL_OVER_ZERO]),
        },
        DifferenceTestCase {
            description: "a divisor that is never zero",
            node: greatest_beside_digit(
                Nulls::Skipped,
                clickhouse_divide(
                    OnZero::ErrorEvenIfDividendNull,
                    plain_column("a"),
                    Node::Value(Value::Integer(4)),
                ),
            ),
            warehouse: Warehouse::DuckDb,
            allowed: Differences::Allowed,
            expected_differences: Ok(vec![]),
        },
        DifferenceTestCase {
            description: "a divide by zero that may be missed, skipped",
            node: greatest_beside_digit(Nulls::Skipped, missed()),
            warehouse: Warehouse::Postgres,
            allowed: Differences::Allowed,
            expected_differences: refused(),
        },
        DifferenceTestCase {
            description: "a divide by zero that may be missed, called false",
            node: is_nan(CheckedNull::False, missed()),
            warehouse: Warehouse::Postgres,
            allowed: Differences::Allowed,
            expected_differences: refused(),
        },
    ];

    for test_case in test_cases {
        assert_eq!(
            write(&test_case.node, test_case.warehouse, test_case.allowed)
                .map(|written| written.differences),
            test_case.expected_differences,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_replacement_that_can_fail_when_its_failure_would_count_on_one_side_only_then_it_is_refused()
 {
    let as_double = |node| as_float(node, NumberType::Decimal(DIGIT), ToFloatRule::Nearest);
    let fails = || as_double(digit_divide());
    let one = || Node::Value(Value::Integer(1));
    let fails_at_once = || as_double(clickhouse_divide(OnZero::Error, one(), one()));
    let never = || float_divide(plain_column("a"), plain_column("b"));
    let refused = || {
        Err(Refusal::NoRecipe {
            operation: "a replacement that can fail for a row that does not need it",
        })
    };
    let test_cases = [
        DifferenceTestCase {
            description: "worked out when needed, to a warehouse that does the same",
            node: nan_replaced(WorkedOut::WhenNeeded, fails()),
            warehouse: Warehouse::Snowflake,
            allowed: Differences::Refused,
            expected_differences: Ok(vec![]),
        },
        DifferenceTestCase {
            description: "worked out when needed, to ClickHouse, which may not wait",
            node: nan_replaced(WorkedOut::WhenNeeded, fails()),
            warehouse: Warehouse::ClickHouse,
            allowed: Differences::Allowed,
            expected_differences: refused(),
        },
        DifferenceTestCase {
            description: "to ClickHouse, but it never fails",
            node: nan_replaced(WorkedOut::WhenNeeded, never()),
            warehouse: Warehouse::ClickHouse,
            allowed: Differences::Refused,
            expected_differences: Ok(vec![]),
        },
        DifferenceTestCase {
            description: "PostgreSQL waits for a replacement of columns",
            node: nan_replaced(WorkedOut::WhenNeeded, fails()),
            warehouse: Warehouse::Postgres,
            allowed: Differences::Refused,
            expected_differences: Ok(vec![]),
        },
        DifferenceTestCase {
            description: "PostgreSQL does not wait for one without a column",
            node: nan_replaced(WorkedOut::WhenNeeded, fails_at_once()),
            warehouse: Warehouse::Postgres,
            allowed: Differences::Allowed,
            expected_differences: refused(),
        },
        DifferenceTestCase {
            description: "always worked out, to a warehouse that waits",
            node: nan_replaced(WorkedOut::Always, fails()),
            warehouse: Warehouse::DuckDb,
            allowed: Differences::Allowed,
            expected_differences: refused(),
        },
        DifferenceTestCase {
            description: "always worked out, but it never fails",
            node: nan_replaced(WorkedOut::Always, never()),
            warehouse: Warehouse::DuckDb,
            allowed: Differences::Refused,
            expected_differences: Ok(vec![]),
        },
    ];

    for test_case in test_cases {
        assert_eq!(
            write(&test_case.node, test_case.warehouse, test_case.allowed)
                .map(|written| written.differences),
            test_case.expected_differences,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_digits_of_a_calculated_number_when_writing_for_a_warehouse_with_wider_ones_then_each_calculation_fails_past_its_type()
 {
    let test_cases = [
        HiddenErrorTestCase {
            description: "a column is always inside its type",
            node: short_hex(plain_column("a")),
            warehouse: Warehouse::Snowflake,
            expected_sql: r#"TO_CHAR(BITAND("a", 4294967295), 'FMXXXXXXXXXXXXXXXX')"#,
        },
        HiddenErrorTestCase {
            description: "Snowflake",
            node: short_hex(short_sum(plain_column("a"))),
            warehouse: Warehouse::Snowflake,
            expected_sql: r#"TO_CHAR(BITAND((CASE WHEN (CAST("a" + "b" AS NUMBER(10,0))) NOT BETWEEN -2147483648 AND 2147483647 THEN CAST('number out of range' AS NUMBER(38, 0)) ELSE (CAST("a" + "b" AS NUMBER(10,0))) END), 4294967295), 'FMXXXXXXXXXXXXXXXX')"#,
        },
        HiddenErrorTestCase {
            description: "BigQuery, for the sum inside another one too",
            node: short_hex(short_sum(short_sum(plain_column("a")))),
            warehouse: Warehouse::BigQuery,
            expected_sql: "FORMAT('%X', ((SELECT CASE WHEN l NOT BETWEEN -2147483648 AND 2147483647 THEN ERROR('number out of range') ELSE l END FROM (SELECT ((CASE WHEN (`a` + `b`) NOT BETWEEN -2147483648 AND 2147483647 THEN ERROR('number out of range') ELSE (`a` + `b`) END) + `b`) AS l) z)) & 4294967295)",
        },
        HiddenErrorTestCase {
            description: "DuckDB adds in the same type",
            node: short_hex(short_sum(plain_column("a"))),
            warehouse: Warehouse::DuckDb,
            expected_sql: r#"hex(("a" + "b") & 4294967295)"#,
        },
    ];

    for test_case in test_cases {
        assert_eq!(
            write(&test_case.node, test_case.warehouse, Differences::Refused)
                .map(|written| written.sql),
            Ok(test_case.expected_sql.to_owned()),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_column_named_like_a_lambdas_own_name_when_counting_bits_then_it_stays_outside_it() {
    let test_cases = [
        HiddenErrorTestCase {
            description: "the bit's name",
            node: bits_of("I"),
            warehouse: Warehouse::Snowflake,
            expected_sql: "REDUCE(ARRAY_GENERATE_RANGE(0, 64), [\"I\", 0], (s, i) -> [s[0], s[1] + GETBIT(s[0]::NUMBER(38,0), i)])[1]::NUMBER(3,0)",
        },
        HiddenErrorTestCase {
            description: "the sum's name",
            node: bits_of("S"),
            warehouse: Warehouse::Snowflake,
            expected_sql: "REDUCE(ARRAY_GENERATE_RANGE(0, 64), [\"S\", 0], (s, i) -> [s[0], s[1] + GETBIT(s[0]::NUMBER(38,0), i)])[1]::NUMBER(3,0)",
        },
    ];

    for test_case in test_cases {
        assert_eq!(
            write(&test_case.node, test_case.warehouse, Differences::Refused)
                .map(|written| written.sql),
            Ok(test_case.expected_sql.to_owned()),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_clickhouse_common_divisor_when_writing_then_its_failures_and_its_wrapping_are_named_apart()
 {
    let refused = |operation, difference| {
        Err(Refusal::OnlyWithDifference {
            operation,
            difference,
        })
    };
    let test_cases = [
        DifferenceTestCase {
            description: "ClickHouse fails on the same numbers",
            node: clickhouse_common(CommonOf::Divisor, PastType::Error),
            warehouse: Warehouse::ClickHouse,
            allowed: Differences::Refused,
            expected_differences: Ok(vec![TOO_LARGE]),
        },
        DifferenceTestCase {
            description: "another warehouse answers where ClickHouse fails",
            node: clickhouse_common(CommonOf::Divisor, PastType::Error),
            warehouse: Warehouse::DuckDb,
            allowed: Differences::Allowed,
            expected_differences: Ok(vec![COMMON_FAILS, TOO_LARGE]),
        },
        DifferenceTestCase {
            description: "which exact SQL may not do",
            node: clickhouse_common(CommonOf::Divisor, PastType::Error),
            warehouse: Warehouse::DuckDb,
            allowed: Differences::Refused,
            expected_differences: refused("greatest common divisor", COMMON_FAILS.name),
        },
        DifferenceTestCase {
            description: "a multiple can wrap round too",
            node: clickhouse_common(CommonOf::Multiple, PastType::Wraps),
            warehouse: Warehouse::Postgres,
            allowed: Differences::Allowed,
            expected_differences: Ok(vec![COMMON_FAILS, WRAPPED, TOO_LARGE]),
        },
        DifferenceTestCase {
            description: "BigQuery has no SQL for it",
            node: clickhouse_common(CommonOf::Divisor, PastType::Error),
            warehouse: Warehouse::BigQuery,
            allowed: Differences::Allowed,
            expected_differences: Err(Refusal::NoRecipe {
                operation: "greatest common divisor",
            }),
        },
    ];

    for test_case in test_cases {
        assert_eq!(
            write(&test_case.node, test_case.warehouse, test_case.allowed)
                .map(|written| written.differences),
            test_case.expected_differences,
            "{}",
            test_case.description
        );
    }
}

/// On a stored table Databricks works out `try_add(a, b) + 1` as one add, which fails where the safe one is NULL.
#[test]
fn given_a_safe_step_when_writing_the_step_around_it_then_databricks_refuses_the_two_it_joins() {
    let joined = || {
        Err(Refusal::NoRecipe {
            operation: "calculating with an answer that is NULL when it is too large",
        })
    };
    let test_cases = [
        DifferenceTestCase {
            description: "an add around an add",
            node: around_safe(Operator::Add, Operator::Add),
            warehouse: Warehouse::Databricks,
            allowed: Differences::Allowed,
            expected_differences: joined(),
        },
        DifferenceTestCase {
            description: "a subtract around an add",
            node: around_safe(Operator::Add, Operator::Subtract),
            warehouse: Warehouse::Databricks,
            allowed: Differences::Allowed,
            expected_differences: joined(),
        },
        DifferenceTestCase {
            description: "a multiply around a multiply",
            node: around_safe(Operator::Multiply, Operator::Multiply),
            warehouse: Warehouse::Databricks,
            allowed: Differences::Allowed,
            expected_differences: joined(),
        },
        DifferenceTestCase {
            description: "an add around an add times 1, which is left out",
            node: around_safe_beside(Operator::Multiply, 1, Operator::Add),
            warehouse: Warehouse::Databricks,
            allowed: Differences::Allowed,
            expected_differences: joined(),
        },
        DifferenceTestCase {
            description: "an add around an add times 2 stays apart",
            node: around_safe_beside(Operator::Multiply, 2, Operator::Add),
            warehouse: Warehouse::Databricks,
            allowed: Differences::Refused,
            expected_differences: Ok(vec![TOO_LARGE]),
        },
        DifferenceTestCase {
            description: "an add around a multiply stays apart",
            node: around_safe(Operator::Multiply, Operator::Add),
            warehouse: Warehouse::Databricks,
            allowed: Differences::Refused,
            expected_differences: Ok(vec![TOO_LARGE]),
        },
        DifferenceTestCase {
            description: "Snowflake joins nothing",
            node: around_safe(Operator::Add, Operator::Add),
            warehouse: Warehouse::Snowflake,
            allowed: Differences::Refused,
            expected_differences: Ok(vec![TOO_LARGE]),
        },
    ];

    for test_case in test_cases {
        assert_eq!(
            write(&test_case.node, test_case.warehouse, test_case.allowed)
                .map(|written| written.differences),
            test_case.expected_differences,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_safe_step_when_the_target_has_none_then_the_null_is_named_and_strict_refuses_it() {
    const WITH_2: DecimalType = DecimalType {
        precision: 38,
        scale: 2,
    };
    const WITH_6: DecimalType = DecimalType {
        precision: 38,
        scale: 6,
    };
    const WITH_9: DecimalType = DecimalType {
        precision: 38,
        scale: 9,
    };
    const BIGNUMERIC: DecimalType = DecimalType {
        precision: 76,
        scale: 38,
    };
    let named = "NULL for an answer too large";
    let refused = |operation: &'static str| {
        Err(Refusal::OnlyWithDifference {
            operation,
            difference: named,
        })
    };
    let test_cases = [
        DifferenceTestCase {
            description: "PostgreSQL fails where a safe floating-point multiply is NULL",
            node: safe_float_multiply(),
            warehouse: Warehouse::Postgres,
            allowed: Differences::Refused,
            expected_differences: refused("multiply floating-point numbers"),
        },
        DifferenceTestCase {
            description: "DuckDB gives infinity, which is turned into NULL",
            node: safe_float_multiply(),
            warehouse: Warehouse::DuckDb,
            allowed: Differences::Refused,
            expected_differences: Ok(vec![]),
        },
        DifferenceTestCase {
            description: "Snowflake fails where a safe decimal add is NULL",
            node: safe_decimal_add(2, 2, WITH_2),
            warehouse: Warehouse::Snowflake,
            allowed: Differences::Refused,
            expected_differences: refused("add"),
        },
        DifferenceTestCase {
            description: "BigQuery's own safe add gives a number there, so it is not used",
            node: safe_decimal_add(2, 2, WITH_2),
            warehouse: Warehouse::BigQuery,
            allowed: Differences::Refused,
            expected_differences: refused("add"),
        },
        DifferenceTestCase {
            description: "a NUMERIC is NULL past the same number",
            node: safe_decimal_add(9, 9, WITH_9),
            warehouse: Warehouse::BigQuery,
            allowed: Differences::Refused,
            expected_differences: Ok(vec![]),
        },
        DifferenceTestCase {
            description: "a BIGNUMERIC holds 39 digits, for which Databricks's own safe add is NULL",
            node: safe_decimal_add(0, 0, BIGNUMERIC),
            warehouse: Warehouse::Databricks,
            allowed: Differences::Allowed,
            expected_differences: Ok(vec![NULL_WHEN_LARGE, TOO_LARGE]),
        },
        DifferenceTestCase {
            description: "no target has a safe common divisor, so its NULL is named",
            node: try_common(),
            warehouse: Warehouse::DuckDb,
            allowed: Differences::Allowed,
            expected_differences: Ok(vec![NULL_WHEN_LARGE]),
        },
        DifferenceTestCase {
            description: "strict refuses a safe common divisor",
            node: try_common(),
            warehouse: Warehouse::ClickHouse,
            allowed: Differences::Refused,
            expected_differences: refused("greatest common divisor"),
        },
        DifferenceTestCase {
            description: "a side too long for the answer's type can fail where the answer fits",
            node: safe_decimal_add(0, 10, WITH_6),
            warehouse: Warehouse::Postgres,
            allowed: Differences::Allowed,
            expected_differences: Ok(vec![NULL_WHEN_LARGE, TOO_LARGE]),
        },
    ];

    for test_case in test_cases {
        assert_eq!(
            write(&test_case.node, test_case.warehouse, test_case.allowed)
                .map(|written| written.differences),
            test_case.expected_differences,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_random_number_from_a_seed_when_writing_then_only_its_own_warehouse_has_it_and_only_alone()
 {
    const NAME: &str = "random number from a seed";
    let test_cases = [
        DifferenceTestCase {
            description: "Databricks keeps its own",
            node: seeded(SeededFunction::DatabricksRandn),
            warehouse: Warehouse::Databricks,
            allowed: Differences::Refused,
            expected_differences: Ok(vec![]),
        },
        DifferenceTestCase {
            description: "Databricks does not stand in for Snowflake",
            node: seeded(SeededFunction::SnowflakeRandom),
            warehouse: Warehouse::Databricks,
            allowed: Differences::Allowed,
            expected_differences: Err(Refusal::OnlyAtHome { operation: NAME }),
        },
        DifferenceTestCase {
            description: "DuckDB has no seed in an expression",
            node: seeded(SeededFunction::DatabricksRand),
            warehouse: Warehouse::DuckDb,
            allowed: Differences::Allowed,
            expected_differences: Err(Refusal::OnlyAtHome { operation: NAME }),
        },
        DifferenceTestCase {
            description: "nothing is written around one, even at home",
            node: absolute_seeded(SeededFunction::DatabricksRand),
            warehouse: Warehouse::Databricks,
            allowed: Differences::Allowed,
            expected_differences: Err(Refusal::NoRecipe { operation: NAME }),
        },
    ];

    for test_case in test_cases {
        assert_eq!(
            write(&test_case.node, test_case.warehouse, test_case.allowed)
                .map(|written| written.differences),
            test_case.expected_differences,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_list_that_may_hold_null_when_writing_its_length_then_clickhouse_refuses() {
    let test_cases = [
        DifferenceTestCase {
            description: "ClickHouse, where no list holds NULL",
            node: largest_size(ListNulls::Never),
            warehouse: Warehouse::ClickHouse,
            allowed: Differences::Refused,
            expected_differences: Ok(vec![]),
        },
        DifferenceTestCase {
            description: "ClickHouse cannot hold this one",
            node: largest_size(ListNulls::Possible),
            warehouse: Warehouse::ClickHouse,
            allowed: Differences::Allowed,
            expected_differences: Err(Refusal::NoRecipe {
                operation: "length of a list as a vector",
            }),
        },
        DifferenceTestCase {
            description: "DuckDB can",
            node: largest_size(ListNulls::Possible),
            warehouse: Warehouse::DuckDb,
            allowed: Differences::Refused,
            expected_differences: Ok(vec![]),
        },
    ];

    for test_case in test_cases {
        assert_eq!(
            write(&test_case.node, test_case.warehouse, test_case.allowed)
                .map(|written| written.differences),
            test_case.expected_differences,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_clickhouse_remainder_that_fails_when_writing_then_only_an_allowed_difference_answers_it()
{
    let inside = || Node::Operation {
        operation: Operation::WholeNegate {
            value: WholeType {
                bits: 64,
                signed: true,
            },
            result: WholeType {
                bits: 64,
                signed: true,
            },
            past: PastType::Error,
        },
        operands: vec![clickhouse_remainder()],
    };
    let test_cases = [
        DifferenceTestCase {
            description: "ClickHouse fails on the same number",
            node: clickhouse_remainder(),
            warehouse: Warehouse::ClickHouse,
            allowed: Differences::Refused,
            expected_differences: Ok(vec![]),
        },
        DifferenceTestCase {
            description: "another warehouse answers 0",
            node: clickhouse_remainder(),
            warehouse: Warehouse::Snowflake,
            allowed: Differences::Allowed,
            expected_differences: Ok(vec![REMAINDER_FAILS]),
        },
        DifferenceTestCase {
            description: "which exact SQL may not do",
            node: clickhouse_remainder(),
            warehouse: Warehouse::Snowflake,
            allowed: Differences::Refused,
            expected_differences: Err(Refusal::OnlyWithDifference {
                operation: "remainder",
                difference: REMAINDER_FAILS.name,
            }),
        },
        DifferenceTestCase {
            description: "one that is NULL there does not fail",
            node: null_remainder(),
            warehouse: Warehouse::Snowflake,
            allowed: Differences::Refused,
            expected_differences: Ok(vec![]),
        },
        DifferenceTestCase {
            description: "nothing is calculated with it",
            node: inside(),
            warehouse: Warehouse::DuckDb,
            allowed: Differences::Allowed,
            expected_differences: Err(Refusal::NoRecipe {
                operation: REMAINDER_FAILS_INSIDE,
            }),
        },
    ];

    for test_case in test_cases {
        assert_eq!(
            write(&test_case.node, test_case.warehouse, test_case.allowed)
                .map(|written| written.differences),
            test_case.expected_differences,
            "{}",
            test_case.description
        );
    }
}
