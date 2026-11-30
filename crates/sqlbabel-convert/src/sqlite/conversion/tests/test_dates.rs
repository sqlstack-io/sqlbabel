//! Converting SQLite's date and time functions, `printf` and `substr`: what each rule writes and what it refuses.

use crate::sqlite::analysis::main::analyze::analyze;
use crate::sqlite::conversion::models::StorageClass;
use crate::sqlite::conversion::tests::test_types::{ConvertTestCase, RefuseTestCase};

const FIXTURE: &str = "WITH input(ordinal, t, n, r, s, f) AS (VALUES \
     (1, '2024-01-31 12:34:56', 7, 2.5, 'it''s', '%Y-%m-%d'), \
     (2, '1969-12-31 23:59:59.5', -3, -0.125, 'b', '%H:%M'), \
     (3, NULL, NULL, NULL, NULL, NULL)) ";

const GUARDED: &str =
    "WITH input(ordinal, t) AS (VALUES (1, '2024-02-29 12:00:00'), (2, 'abc'), (3, NULL)) ";

const BOUNDS: &str = "WITH input(ordinal, x, p, q, big) AS (VALUES \
     (1, 'abc', 9223372036854775807, -9223372036854775808, 1.7976931348623157e308), \
     (2, 'Hello', 0, 0, 0.0)) ";

#[test]
fn given_a_date_function_when_converted_then_duckdb_sql_returns_what_sqlite_does() {
    let test_cases = [
        ConvertTestCase {
            description: "date over a column of times reads each as a DuckDB timestamp",
            fixture: FIXTURE,
            query: "SELECT date(t) AS r FROM input",
            expected_select: "SELECT strftime(CAST(\"t\" AS TIMESTAMP), '%Y-%m-%d') AS \"r\"",
            expected_classes: &[StorageClass::Text],
        },
        ConvertTestCase {
            description: "text SQLite reads as no time is guarded to NULL",
            fixture: GUARDED,
            query: "SELECT datetime(t) AS r FROM input",
            expected_select: "SELECT CASE WHEN regexp_full_match(\"t\", '[0-9]{4}-[0-9]{2}-[0-9]{2}([ T][0-9]{2}:[0-9]{2}(:[0-9]{2}([.][0-9]{1,3})?)?)?') THEN strftime(CAST(\"t\" AS TIMESTAMP), '%Y-%m-%d %H:%M:%S') END AS \"r\"",
            expected_classes: &[StorageClass::Text],
        },
        ConvertTestCase {
            description: "julianday divides SQLite's integer milliseconds, exact as a double",
            fixture: FIXTURE,
            query: "SELECT julianday(t) AS r FROM input",
            expected_select: "SELECT (epoch_ms(CAST(\"t\" AS TIMESTAMP)) + 210866760000000) / 86400000 AS \"r\"",
            expected_classes: &[StorageClass::Real],
        },
        ConvertTestCase {
            description: "unixepoch rounds a fraction of a second before 1970 down, where DuckDB's // truncates",
            fixture: FIXTURE,
            query: "SELECT unixepoch(t) AS r FROM input",
            expected_select: "SELECT CAST(floor(epoch_ms(CAST(\"t\" AS TIMESTAMP)) / 1000) AS BIGINT) AS \"r\"",
            expected_classes: &[StorageClass::Integer],
        },
        ConvertTestCase {
            description: "a month added to the 31st runs into the next month, where DuckDB's interval clamps",
            fixture: FIXTURE,
            query: "SELECT datetime(t, '+1 month') AS r FROM input",
            expected_select: "(date_trunc('month', CAST(\"t\" AS TIMESTAMP)) + INTERVAL 1 MONTH + (CAST(\"t\" AS TIMESTAMP) - date_trunc('month', CAST(\"t\" AS TIMESTAMP))))",
            expected_classes: &[StorageClass::Text],
        },
        ConvertTestCase {
            description: "days, start of and weekday modifiers become timestamp arithmetic",
            fixture: FIXTURE,
            query: "SELECT date(t, 'start of month', '-1 day', 'weekday 0') AS r FROM input",
            expected_select: "dayofweek(",
            expected_classes: &[StorageClass::Text],
        },
        ConvertTestCase {
            description: "a modifier SQLite applies to no time folds to NULL",
            fixture: FIXTURE,
            query: "SELECT datetime(t, 'NNN days') AS r FROM input",
            expected_select: "SELECT CAST(NULL AS BIGINT) AS \"r\"",
            expected_classes: &[StorageClass::Null],
        },
        ConvertTestCase {
            description: "constant arguments fold through SQLite's date code",
            fixture: FIXTURE,
            query: "SELECT datetime('2024-01-31 10:00', '+1 month', 'subsec') AS r FROM input",
            expected_select: "SELECT '2024-03-02 10:00:00.000' AS \"r\"",
            expected_classes: &[StorageClass::Text],
        },
        ConvertTestCase {
            description: "timediff of constants folds",
            fixture: FIXTURE,
            query: "SELECT timediff('2024-03-01', '2023-01-31') AS r FROM input",
            expected_select: "SELECT '+0001-00-30 00:00:00.000' AS \"r\"",
            expected_classes: &[StorageClass::Text],
        },
        ConvertTestCase {
            description: "timediff over columns counts whole months by date_diff, then the time left",
            fixture: FIXTURE,
            query: "SELECT timediff(t, '1969-01-01') AS r FROM input",
            expected_select: "SELECT '+' || lpad(CAST(date_diff('month', epoch_ms(-31536000000), CAST(\"t\" AS TIMESTAMP)) // 12 AS VARCHAR), 4, '0')",
            expected_classes: &[StorageClass::Text],
        },
        ConvertTestCase {
            description: "strftime writes DuckDB's alike conversions in one call and pads %e itself",
            fixture: FIXTURE,
            query: "SELECT strftime('%d.%m.%Y %e', t) AS r FROM input",
            expected_select: "strftime(CAST(\"t\" AS TIMESTAMP), '%d.%m.%Y ') || lpad(strftime(CAST(\"t\" AS TIMESTAMP), '%-d'), 2, ' ')",
            expected_classes: &[StorageClass::Text],
        },
        ConvertTestCase {
            description: "a column of formats has each conversion replaced by its text",
            fixture: FIXTURE,
            query: "SELECT strftime(f, t) AS r FROM input",
            expected_select: "replace(replace(\"f\", '%Y', strftime(CAST(\"t\" AS TIMESTAMP), '%Y'))",
            expected_classes: &[StorageClass::Text],
        },
        ConvertTestCase {
            description: "a number is a Julian day, rounded to SQLite's milliseconds",
            fixture: FIXTURE,
            query: "SELECT datetime(2460000.5 + r) AS r FROM input",
            expected_select: "CAST(trunc(",
            expected_classes: &[StorageClass::Text],
        },
    ];
    for test_case in test_cases {
        let converted = analyze(&format!("{}{}", test_case.fixture, test_case.query))
            .unwrap_or_else(|refusal| {
                panic!("{}: refused: {}", test_case.description, refusal.reason)
            });
        assert!(
            converted.sql.contains(test_case.expected_select),
            "{}: expected `{}` in {}",
            test_case.description,
            test_case.expected_select,
            converted.sql
        );
        let classes: Vec<StorageClass> =
            converted.columns.iter().map(|(_, class)| *class).collect();
        assert_eq!(
            classes, test_case.expected_classes,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_printf_or_substr_when_converted_then_duckdb_sql_returns_what_sqlite_does() {
    let test_cases = [
        ConvertTestCase {
            description: "printf writes %d and %q of columns, a NULL as SQLite writes it",
            fixture: FIXTURE,
            query: "SELECT printf('%d: %q', n, s) AS r FROM input",
            expected_select: "SELECT coalesce(CAST(\"n\" AS VARCHAR), '0') || ': ' || coalesce(replace(\"s\", '''', ''''''), '(NULL)') AS \"r\"",
            expected_classes: &[StorageClass::Text],
        },
        ConvertTestCase {
            description: "conversions missing their arguments fold to SQLite's text",
            fixture: FIXTURE,
            query: "SELECT format('%5.2f|%d|%s|%q|%-4d|%+.3e') AS r FROM input",
            expected_select: "SELECT ' 0.00|0||(NULL)|0   |+0.000e+00' AS \"r\"",
            expected_classes: &[StorageClass::Text],
        },
        ConvertTestCase {
            description: "a column of formats with no arguments has each conversion replaced by its text",
            fixture: "WITH input(ordinal, f) AS (VALUES (1, '%d items'), (2, '%5.2f'), (3, '%s|%q')) ",
            query: "SELECT printf(f) AS r FROM input",
            expected_select: "replace(replace(replace(replace(\"f\", '%5.2f', ' 0.00'), '%d', '0'), '%s', ''), '%q', '(NULL)')",
            expected_classes: &[StorageClass::Text],
        },
        ConvertTestCase {
            description: "substr bounds past DuckDB's range are clamped where every row takes the same characters",
            fixture: BOUNDS,
            query: "SELECT substr(x, p, q) AS r FROM input",
            expected_select: "substring(\"x\", least(greatest(\"p\", -2147483647), 2147483647), least(greatest(\"q\", -2147483647), 2147483647))",
            expected_classes: &[StorageClass::Text],
        },
        ConvertTestCase {
            description: "a real start truncates toward zero, saturating past 64 bits",
            fixture: BOUNDS,
            query: "SELECT substring(x, big) AS r FROM input",
            expected_select: "CAST(trunc(least(greatest(\"big\", -2147483647), 2147483647)) AS BIGINT)",
            expected_classes: &[StorageClass::Text],
        },
        ConvertTestCase {
            description: "a real whose text the engines write apart is read where the bounds take none of it",
            fixture: BOUNDS,
            query: "SELECT substr(big, big, 0) AS r FROM input",
            expected_select: "substring(CAST(\"big\" AS VARCHAR), ",
            expected_classes: &[StorageClass::Text],
        },
    ];
    for test_case in test_cases {
        let converted = analyze(&format!("{}{}", test_case.fixture, test_case.query))
            .unwrap_or_else(|refusal| {
                panic!("{}: refused: {}", test_case.description, refusal.reason)
            });
        assert!(
            converted.sql.contains(test_case.expected_select),
            "{}: expected `{}` in {}",
            test_case.description,
            test_case.expected_select,
            converted.sql
        );
        let classes: Vec<StorageClass> =
            converted.columns.iter().map(|(_, class)| *class).collect();
        assert_eq!(
            classes, test_case.expected_classes,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_call_whose_result_may_differ_when_converted_then_the_refusal_names_the_function() {
    let test_cases = [
        RefuseTestCase {
            description: "now reads the clock",
            fixture: FIXTURE,
            statement: "SELECT date('now') AS r FROM input",
            expected_construct: "fn:DATE",
        },
        RefuseTestCase {
            description: "localtime reads the session's time zone",
            fixture: FIXTURE,
            statement: "SELECT datetime(t, 'localtime') AS r FROM input",
            expected_construct: "fn:DATETIME",
        },
        RefuseTestCase {
            description: "a modifier that is not a constant",
            fixture: FIXTURE,
            statement: "SELECT datetime('2024-01-01', s) AS r FROM input",
            expected_construct: "fn:DATETIME",
        },
        RefuseTestCase {
            description: "a day past its month's end, which DuckDB's timestamp cast rejects",
            fixture: "WITH input(ordinal, t) AS (VALUES (1, '2023-02-30')) ",
            statement: "SELECT date(t) AS r FROM input",
            expected_construct: "fn:DATE",
        },
        RefuseTestCase {
            description: "a year before 1, which DuckDB writes apart",
            fixture: "WITH input(ordinal, t) AS (VALUES (1, '0001-01-01')) ",
            statement: "SELECT date(t, '-1 day') AS r FROM input",
            expected_construct: "fn:DATE",
        },
        RefuseTestCase {
            description: "%J writes 16 digits through SQLite's own printf",
            fixture: FIXTURE,
            statement: "SELECT strftime('%J', t) AS r FROM input",
            expected_construct: "fn:STRFTIME",
        },
        RefuseTestCase {
            description: "timediff over columns where SQLite steps back a month",
            fixture: "WITH input(ordinal, a, b) AS (VALUES (1, '2024-03-01', '2024-01-31')) ",
            statement: "SELECT timediff(a, b) AS r FROM input",
            expected_construct: "fn:TIMEDIFF",
        },
        RefuseTestCase {
            description: "%f of a nonzero number, which SQLite rounds its own way",
            fixture: FIXTURE,
            statement: "SELECT printf('%.1f', 0.25) AS r FROM input",
            expected_construct: "fn:PRINTF",
        },
        RefuseTestCase {
            description: "a width over a column",
            fixture: FIXTURE,
            statement: "SELECT printf('%5d', n) AS r FROM input",
            expected_construct: "fn:PRINTF",
        },
        RefuseTestCase {
            description: "clamped substr bounds that would take other characters",
            fixture: "WITH input(ordinal, x, p, q) AS (VALUES (1, 'abc', -9223372036854775808, 9223372036854775807)) ",
            statement: "SELECT substr(x, p, q) AS r FROM input",
            expected_construct: "fn:SUBSTR",
        },
    ];
    for test_case in test_cases {
        let refusal = analyze(&format!("{}{}", test_case.fixture, test_case.statement))
            .expect_err(test_case.description);
        assert_eq!(
            refusal
                .construct
                .map(|construct| construct.key())
                .as_deref(),
            Some(test_case.expected_construct),
            "{}",
            test_case.description
        );
    }
}
