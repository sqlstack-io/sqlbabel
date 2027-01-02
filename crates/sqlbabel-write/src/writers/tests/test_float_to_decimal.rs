use sqlbabel_tree::operations::models::DecimalType;
use sqlbabel_tree::writing::errors::Refusal;
use sqlbabel_tree::writing::models::Warehouse;

use crate::writers::main::write::write;
use crate::writers::models::Differences;
use crate::writers::tests::helpers::float_to_decimal;
use crate::writers::tests::test_types::{HiddenErrorTestCase, MissingRecipeTestCase};

const DOUBLE_DECIMAL: DecimalType = DecimalType {
    precision: 30,
    scale: 15,
};
const SINGLE_DECIMAL: DecimalType = DecimalType {
    precision: 14,
    scale: 7,
};
const UNMEASURED_DECIMAL: DecimalType = DecimalType {
    precision: 38,
    scale: 15,
};

#[test]
fn given_a_number_cast_to_a_decimal_when_writing_then_the_column_keeps_its_own_name() {
    let test_cases = [
        HiddenErrorTestCase {
            description: "Snowflake would read a name given beside the column, so it stands alone",
            node: float_to_decimal(DOUBLE_DECIMAL),
            warehouse: Warehouse::Snowflake,
            expected_sql: "(SELECT CAST(CASE WHEN ABS(f) < 1e-6 THEN ROUND(IFF(TO_DOUBLE(ROUND(y, 16)) = f, ROUND(y, 16), y), 15) WHEN TO_DOUBLE(ROUND(x, 14 - e)) = f THEN ROUND(x, 14 - e) WHEN TO_DOUBLE(ROUND(x, 15 - e, 'HALF_TO_EVEN')) = f THEN ROUND(x, 15 - e, 'HALF_TO_EVEN') ELSE ROUND(x, 16 - e) END AS NUMBER(30, 15)) FROM (SELECT f, CAST(f AS NUMBER(38, 22)) AS x, CAST(IFF(ABS(f) < 1e-6, f, 0) AS NUMBER(38, 37)) AS y, CAST(FLOOR(LOG(10, GREATEST(ABS(f), 1e-6))) AS NUMBER(4, 0)) AS e FROM (SELECT \"Y\" AS f)))",
        },
        HiddenErrorTestCase {
            description: "the text of a 32-bit number is shorter in ClickHouse, so it becomes a 64-bit one first",
            node: float_to_decimal(SINGLE_DECIMAL),
            warehouse: Warehouse::ClickHouse,
            expected_sql: "CAST(round(accurateCast(toString(toFloat64(`Y`)), 'Nullable(Decimal(76, 30))'), 7) AS Nullable(Decimal(14, 7)))",
        },
        HiddenErrorTestCase {
            description: "PostgreSQL fails on NaN in a 32-bit number too",
            node: float_to_decimal(SINGLE_DECIMAL),
            warehouse: Warehouse::Postgres,
            expected_sql: "CAST(CAST(CASE WHEN \"Y\" = 'NaN' THEN 1e7 ELSE \"Y\" END AS float8) AS numeric(14, 7))",
        },
        HiddenErrorTestCase {
            description: "PostgreSQL fails on NaN, which a numeric holds",
            node: float_to_decimal(DOUBLE_DECIMAL),
            warehouse: Warehouse::Postgres,
            expected_sql: "CAST(CAST(CASE WHEN \"Y\" = 'NaN' THEN 1e15 ELSE \"Y\" END AS text) AS numeric(30, 15))",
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
fn given_a_type_that_was_not_measured_when_writing_then_it_is_refused() {
    let test_cases = [MissingRecipeTestCase {
        description: "DuckDB, for a DECIMAL(38,15)",
        warehouse: Warehouse::DuckDb,
        expected_refusal: Refusal::NoRecipe {
            operation: "cast a floating-point number to a decimal",
        },
    }];

    for test_case in test_cases {
        assert_eq!(
            write(
                &float_to_decimal(UNMEASURED_DECIMAL),
                test_case.warehouse,
                Differences::Refused
            )
            .map(|written| written.sql),
            Err(test_case.expected_refusal),
            "{}",
            test_case.description
        );
    }
}
