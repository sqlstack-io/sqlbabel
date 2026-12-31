use crate::helpers::{first_refusal_help, run_with_environment, run_with_input};
use crate::test_types::{
    CallDepthCommandTestCase, CheckCommandTestCase, ColorTestCase, DivergenceHelpTestCase,
    RuleExampleTestCase,
};

const PLAIN_CHECK: &str = "sqlbabel check: checking…\n\
    error[SBL0203]: QUALIFY needs a window function\n \
    --> <stdin>:1:10\n  |\n1 | SELECT 1 QUALIFY TRUE\n  |          ^^^^^^^ QUALIFY is used \
    without a window function in the SELECT list or QUALIFY\n  |\n  = help: move the condition \
    to WHERE or HAVING, or filter on a window function's result\nsqlbabel check: found 1 problem\n";

const STYLED_CHECK: &str = "sqlbabel check: checking…\n\
    \x1b[1;31merror[SBL0203]\x1b[0m\x1b[1m: QUALIFY needs a window function\x1b[0m\n \
    \x1b[1;34m-->\x1b[0m <stdin>:1:10\n  \x1b[1;34m|\x1b[0m\n\x1b[1;34m1 |\x1b[0m SELECT 1 \
    QUALIFY TRUE\n  \x1b[1;34m|\x1b[0m \x1b[1;31m         ^^^^^^^ QUALIFY is used without a window \
    function in the SELECT list or QUALIFY\x1b[0m\n  \x1b[1;34m|\x1b[0m\n  \x1b[1;34m=\x1b[0m \
    \x1b[1;36mhelp\x1b[0m: move the condition to WHERE or HAVING, or filter on a window \
    function's result\nsqlbabel check: \x1b[1;31mfound 1 problem\x1b[0m\n";

const PLAIN_CONVERTED: &str = "sqlbabel convert: converting…\n\
    sqlbabel convert: done, converted\n";

const STYLED_CONVERTED: &str = "sqlbabel convert: converting…\n\
    sqlbabel convert: \x1b[1;32mdone, converted\x1b[0m\n";

#[test]
fn given_nested_function_calls_when_checked_or_converted_then_the_call_depth_limit_decides() {
    let test_cases = [
        CallDepthCommandTestCase {
            description: "check reads 256 nested calls by default",
            arguments: &["check"],
            levels: 256,
            expected_exit_code: Some(0),
            expected_stderr_mentions: &["sqlbabel check: done, no problems"],
            expected_stderr_absences: &[],
        },
        CallDepthCommandTestCase {
            description: "check refuses 257 nested calls, naming the limit and how to raise it",
            arguments: &["check"],
            levels: 257,
            expected_exit_code: Some(1),
            expected_stderr_mentions: &[
                "error[SBL0107]",
                "value 257 exceeds configured limit 256",
                "= help: compute inner calls in a common table expression first, or raise the \
                 limit, up to 512, with --max-call-depth (command line) or max_call_depth= (Python)",
            ],
            expected_stderr_absences: &[],
        },
        CallDepthCommandTestCase {
            description: "check --max-call-depth 300 reads 300 nested calls",
            arguments: &["check", "--max-call-depth", "300"],
            levels: 300,
            expected_exit_code: Some(0),
            expected_stderr_mentions: &["sqlbabel check: done, no problems"],
            expected_stderr_absences: &[],
        },
        CallDepthCommandTestCase {
            description: "check --max-call-depth 1000 is refused, naming the ceiling",
            arguments: &["check", "--max-call-depth", "1000"],
            levels: 300,
            expected_exit_code: Some(2),
            expected_stderr_mentions: &[
                "must be between 1 and 512, SQLBabel's fixed nesting ceiling, not 1000",
            ],
            expected_stderr_absences: &[],
        },
        CallDepthCommandTestCase {
            description: "at the ceiling, 600 nested calls meet the fixed limit, which says so",
            arguments: &["check", "--max-call-depth", "512"],
            levels: 600,
            expected_exit_code: Some(1),
            expected_stderr_mentions: &[
                "exceeds configured limit 512; 512 is SQLBabel's fixed nesting ceiling, which no \
                 setting raises",
                "the limit of 512 is fixed, and --max-call-depth can't raise it",
            ],
            expected_stderr_absences: &["SBL0107"],
        },
        CallDepthCommandTestCase {
            description: "convert refuses 257 nested calls by default",
            arguments: &["convert", "--no-config"],
            levels: 257,
            expected_exit_code: Some(1),
            expected_stderr_mentions: &["error[SBL0107]", "--max-call-depth"],
            expected_stderr_absences: &[],
        },
        CallDepthCommandTestCase {
            description: "convert --max-call-depth 300 parses 300 nested calls",
            arguments: &["convert", "--no-config", "--max-call-depth", "300"],
            levels: 300,
            expected_exit_code: Some(0),
            expected_stderr_mentions: &["sqlbabel convert: done, converted"],
            expected_stderr_absences: &["SBL0107"],
        },
        CallDepthCommandTestCase {
            description: "run takes the flag and refuses one past the ceiling",
            arguments: &["run", "--no-config", "--max-call-depth", "513"],
            levels: 1,
            expected_exit_code: Some(2),
            expected_stderr_mentions: &["SQLBabel's fixed nesting ceiling, not 513"],
            expected_stderr_absences: &[],
        },
    ];

    for test_case in test_cases {
        let directory = tempfile::tempdir().expect("a temporary folder");
        let sql = format!(
            "SELECT {}1{} AS total",
            "ABS(".repeat(test_case.levels),
            ")".repeat(test_case.levels)
        );
        let (exit_code, _stdout, stderr) =
            run_with_input(directory.path(), test_case.arguments, &sql);
        assert_eq!(
            exit_code, test_case.expected_exit_code,
            "{}: {stderr}",
            test_case.description
        );
        for mention in test_case.expected_stderr_mentions {
            assert!(
                stderr.contains(mention),
                "{}: {mention:?} in {stderr}",
                test_case.description
            );
        }
        for absence in test_case.expected_stderr_absences {
            assert!(
                !stderr.contains(absence),
                "{}: {absence:?} in {stderr}",
                test_case.description
            );
        }
    }
}

#[test]
fn given_sqlserver_files_when_checked_then_only_fully_parsed_batches_pass() {
    let test_cases = [
        CheckCommandTestCase {
            description: "an empty XML collection name cannot pass a syntax check",
            arguments: &["check", "--dialect", "sqlserver", "--json", "query.sql"],
            sql: "SELECT CAST(NULL AS XML([x].[]))",
            expected_exit_code: Some(1),
            expected_stdout_prefix: "{\n  \"ok\": false,",
            expected_stderr_mention: "error[SBL0001]",
        },
        CheckCommandTestCase {
            description: "an XML schema name of 128 UTF-16 units is valid",
            arguments: &["check", "--dialect", "sqlserver", "--json", "query.sql"],
            sql: concat!(
                "DECLARE @x xml([",
                "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
                "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
                "].items)"
            ),
            expected_exit_code: Some(0),
            expected_stdout_prefix: "{\n  \"ok\": true,",
            expected_stderr_mention: "sqlbabel check: done, no problems",
        },
        CheckCommandTestCase {
            description: "a supplementary character takes an XML schema name past 128 UTF-16 units",
            arguments: &["check", "--dialect", "sqlserver", "--json", "query.sql"],
            sql: concat!(
                "DECLARE @x xml([",
                "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
                "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcde𐐀",
                "].items)"
            ),
            expected_exit_code: Some(1),
            expected_stdout_prefix: "{\n  \"ok\": false,",
            expected_stderr_mention: "error[SBL0001]",
        },
        CheckCommandTestCase {
            description: "TOP and bracketed identifiers parse as SQL Server",
            arguments: &["check", "--dialect", "sqlserver", "--json", "query.sql"],
            sql: "SELECT TOP (2) [id] FROM [orders]",
            expected_exit_code: Some(0),
            expected_stdout_prefix: "{\n  \"ok\": true,",
            expected_stderr_mention: "sqlbabel check: done, no problems",
        },
        CheckCommandTestCase {
            description: "a multibyte character before the error does not shift the caret",
            arguments: &["check", "--dialect", "sqlserver", "--json", "query.sql"],
            sql: "SELECT 'é';\nSELECT )",
            expected_exit_code: Some(1),
            expected_stdout_prefix: "{\n  \"ok\": false,",
            expected_stderr_mention: "error[SBL0001]: the SQL does not parse\n --> query.sql:2:8\n  |\n2 | SELECT )\n  |        ^",
        },
    ];
    let directory = tempfile::tempdir().expect("temporary directory");
    for test_case in test_cases {
        std::fs::write(directory.path().join("query.sql"), test_case.sql).expect("write batch");
        let (code, stdout, stderr) = run_with_input(directory.path(), test_case.arguments, "");
        assert_eq!(
            (
                code,
                stdout.starts_with(test_case.expected_stdout_prefix),
                stderr.contains(test_case.expected_stderr_mention)
            ),
            (test_case.expected_exit_code, true, true),
            "{}: {stdout}{stderr}",
            test_case.description
        );
    }
}

#[test]
fn given_snowflake_sql_when_checked_then_problems_are_coded_and_the_exit_status_says_so() {
    let test_cases = [
        CheckCommandTestCase {
            description: "sound SQL reports no problems and exits 0",
            arguments: &["check", "--json"],
            sql: "SELECT order_id FROM orders",
            expected_exit_code: Some(0),
            expected_stdout_prefix: "{\n  \"ok\": true,",
            expected_stderr_mention: "sqlbabel check: done, no problems",
        },
        CheckCommandTestCase {
            description: "a construct Snowflake rejects is coded and exits 1",
            arguments: &["check", "--format", "json"],
            sql: "SELECT 1 QUALIFY TRUE",
            expected_exit_code: Some(1),
            expected_stdout_prefix: "{\n  \"ok\": false,",
            expected_stderr_mention: "error[SBL0203]",
        },
        CheckCommandTestCase {
            description: "REPLACE of a column the star's ILIKE removes is SBL0204 and exits 1",
            arguments: &["check"],
            sql: "SELECT * ILIKE '%_id' REPLACE (price * 2 AS price) FROM orders",
            expected_exit_code: Some(1),
            expected_stdout_prefix: "",
            expected_stderr_mention: "error[SBL0204]",
        },
        CheckCommandTestCase {
            description: "SBL0203 points at the QUALIFY clause, not the statement's first line",
            arguments: &["check"],
            sql: "SELECT o.id, SUM(o.price) AS total, 'qualify' AS note\nFROM orders AS o\nGROUP BY o.id\nQUALIFY total > 3",
            expected_exit_code: Some(1),
            expected_stdout_prefix: "",
            expected_stderr_mention: "--> <stdin>:4:1\n  |\n4 | QUALIFY total > 3\n  | ^^^^^^^^^^^^^^^^^ ",
        },
        CheckCommandTestCase {
            description: "SBL0201 points at INTERSECT ALL between its operands",
            arguments: &["check"],
            sql: "SELECT id\nFROM orders\n  INTERSECT ALL\nSELECT id FROM returns",
            expected_exit_code: Some(1),
            expected_stdout_prefix: "",
            expected_stderr_mention: "--> <stdin>:3:3\n  |\n3 |   INTERSECT ALL\n  |   ^^^^^^^^^^^^^ ",
        },
        CheckCommandTestCase {
            description: "SBL0201 points at INTERSECT ALL between operands that have no location",
            arguments: &["check"],
            sql: "SELECT 1\nINTERSECT ALL\nSELECT 2",
            expected_exit_code: Some(1),
            expected_stdout_prefix: "",
            expected_stderr_mention: "--> <stdin>:2:1\n  |\n2 | INTERSECT ALL\n  | ^^^^^^^^^^^^^ ",
        },
        CheckCommandTestCase {
            description: "SBL0201 leaves out the parentheses around parenthesised operands",
            arguments: &["check"],
            sql: "(SELECT id FROM orders) MINUS ALL (SELECT id FROM returns)",
            expected_exit_code: Some(1),
            expected_stdout_prefix: "",
            expected_stderr_mention: "--> <stdin>:1:25\n",
        },
        CheckCommandTestCase {
            description: "a timestamp type with a precision before a string is SBL0211 and exits 1",
            arguments: &["check"],
            sql: "SELECT TIMESTAMP_NTZ(3) '2026-01-02 03:04:05' AS v",
            expected_exit_code: Some(1),
            expected_stdout_prefix: "",
            expected_stderr_mention: "error[SBL0211]",
        },
        CheckCommandTestCase {
            description: "== is SBL0206, named as Snowflake does, and exits 1",
            arguments: &["check"],
            sql: "SELECT order_id FROM orders WHERE status == 'shipped'",
            expected_exit_code: Some(1),
            expected_stdout_prefix: "",
            expected_stderr_mention: "error[SBL0206]: Unknown function ==",
        },
        CheckCommandTestCase {
            description: "a window function without OVER is SBL0205 and exits 1",
            arguments: &["check"],
            sql: "SELECT PERCENT_RANK() AS p FROM orders",
            expected_exit_code: Some(1),
            expected_stdout_prefix: "",
            expected_stderr_mention: "error[SBL0205]",
        },
        CheckCommandTestCase {
            description: "SQL that does not parse is SBL0001 and exits 1",
            arguments: &["check"],
            sql: "SELECT a,\n  FROM orders WHERE (b = 1\n",
            expected_exit_code: Some(1),
            expected_stdout_prefix: "",
            expected_stderr_mention: "error[SBL0001]",
        },
        CheckCommandTestCase {
            description: "a bare expression is no Snowflake statement: SBL0001 and exits 1",
            arguments: &["check"],
            sql: "CAST(1 AS INT)",
            expected_exit_code: Some(1),
            expected_stdout_prefix: "",
            expected_stderr_mention: "Expected a statement, not an expression",
        },
        CheckCommandTestCase {
            description: "PostgreSQL SQL its own rules accept reports no problems and exits 0",
            arguments: &["check", "--dialect", "postgres"],
            sql: "WITH w AS (SELECT 1) DELETE FROM orders",
            expected_exit_code: Some(0),
            expected_stdout_prefix: "",
            expected_stderr_mention: "sqlbabel check: done, no problems",
        },
        CheckCommandTestCase {
            description: "a PostgreSQL rule is reported by its registered code, at the statement",
            arguments: &["check", "--dialect", "postgres", "--json"],
            sql: "SELECT 1 WINDOW w AS (), w AS ()",
            expected_exit_code: Some(1),
            expected_stdout_prefix: "{\n  \"ok\": false,",
            expected_stderr_mention: "error[SBL0325]: Window is already defined\n --> <stdin>:1:1",
        },
        CheckCommandTestCase {
            description: "Snowflake's rules are not PostgreSQL's: QUALIFY parses no PostgreSQL",
            arguments: &["check", "--dialect", "postgres"],
            sql: "SELECT 1 QUALIFY TRUE",
            expected_exit_code: Some(1),
            expected_stdout_prefix: "",
            expected_stderr_mention: "error[SBL0001]",
        },
        CheckCommandTestCase {
            description: "a negative LIMIT, which PostgreSQL refuses only when it runs, is no rule: an unread CTE holding one exits 0",
            arguments: &["check", "--dialect", "postgres"],
            sql: "WITH x AS (SELECT 1 LIMIT -1) SELECT 1",
            expected_exit_code: Some(0),
            expected_stdout_prefix: "",
            expected_stderr_mention: "sqlbabel check: done, no problems",
        },
        CheckCommandTestCase {
            description: "SQL PostgreSQL 18 accepts that the shared checks misread without a schema exits 0",
            arguments: &["check", "--dialect", "postgres"],
            sql: "SELECT p.name FROM p GROUP BY p.id; \
                  SELECT json_agg(s), count(*) FROM (SELECT 1 a) s GROUP BY s; \
                  SELECT row_to_json(w), (w).a, w IS NULL FROM (SELECT 1 a) w; \
                  SELECT * FROM (SELECT 1 a) s1 JOIN (SELECT 1 a) s2 USING (a) AS j WHERE j.a = 1; \
                  SELECT repeat('a', '3'), lpad('a', '3'), rpad('a', '3'); \
                  SELECT 1 FROM t1, s9.t1; \
                  SELECT 1 FROM t1 GROUP BY c1 HAVING EXISTS (SELECT 1 FROM t2 WHERE t2.c1 = sum(t1.c2))",
            expected_exit_code: Some(0),
            expected_stdout_prefix: "",
            expected_stderr_mention: "sqlbabel check: done, no problems",
        },
        CheckCommandTestCase {
            description: "qualifiers PostgreSQL 18 reads as FROM items, aliases, schemas, LATERAL, correlated and USING join aliases, exit 0",
            arguments: &["check", "--dialect", "postgres"],
            sql: "SELECT o.id FROM orders AS o; \
                  SELECT orders.id FROM public.orders; \
                  SELECT public.orders.id FROM orders; \
                  SELECT o.id, l.k FROM orders AS o, LATERAL (SELECT o.id AS k) AS l; \
                  SELECT (SELECT o.id) FROM orders AS o; \
                  SELECT 1 FROM orders AS o WHERE EXISTS (SELECT 1 FROM returns AS r WHERE r.id = o.id); \
                  SELECT g.g FROM generate_series(1, 2) AS g; \
                  SELECT generate_series.generate_series FROM generate_series(1, 2); \
                  SELECT o FROM orders AS o; \
                  SELECT t.a FROM (SELECT 1 AS a) AS t; \
                  SELECT j.id FROM (orders AS a JOIN returns AS b USING (id)) AS j; \
                  SELECT j.id, a.id FROM orders AS a JOIN returns AS b USING (id) AS j; \
                  SELECT j.id FROM orders AS a JOIN returns AS b USING (id) AS j JOIN orders AS c ON c.id = j.id; \
                  SELECT 1 FROM orders AS a JOIN returns AS b USING (id) AS j WHERE EXISTS (SELECT j.id)",
            expected_exit_code: Some(0),
            expected_stdout_prefix: "",
            expected_stderr_mention: "sqlbabel check: done, no problems",
        },
        CheckCommandTestCase {
            description: "an unaliased FROM function goes by its own name in PostgreSQL 18, without its schema or WITH ORDINALITY, and exits 0",
            arguments: &["check", "--dialect", "postgres"],
            sql: "SELECT generate_series.generate_series FROM pg_catalog.generate_series(1, 2); \
                  SELECT unnest.unnest FROM pg_catalog.unnest(ARRAY[1]); \
                  SELECT json_each.key FROM pg_catalog.json_each('{\"a\":1}'); \
                  SELECT lower.lower FROM pg_catalog.lower('A'); \
                  CREATE FUNCTION public.ftab() RETURNS TABLE (v int) LANGUAGE sql RETURN 1; \
                  SELECT ftab.v FROM public.ftab(); \
                  SELECT unnest.ordinality FROM unnest(ARRAY[1]) WITH ORDINALITY; \
                  SELECT unnest.ordinality FROM pg_catalog.unnest(ARRAY[1]) WITH ORDINALITY; \
                  SELECT UNNEST.unnest FROM PG_CATALOG.UNNEST(ARRAY[1])",
            expected_exit_code: Some(0),
            expected_stdout_prefix: "",
            expected_stderr_mention: "sqlbabel check: done, no problems",
        },
        CheckCommandTestCase {
            description: "TRIM of bytea without the bytes to trim, which PostgreSQL has no btrim for: SBL0349",
            arguments: &["check", "--dialect", "postgres"],
            sql: "SELECT trim(both from CAST('ab' AS bytea))",
            expected_exit_code: Some(1),
            expected_stdout_prefix: "",
            expected_stderr_mention: "error[SBL0349]: Trim of bytea without the bytes to trim",
        },
        CheckCommandTestCase {
            description: "a FROM function's alias hides its name in PostgreSQL, WITH ORDINALITY too: SBL0348",
            arguments: &["check", "--dialect", "postgres"],
            sql: "SELECT unnest.ordinality FROM unnest(ARRAY[1]) WITH ORDINALITY AS s",
            expected_exit_code: Some(1),
            expected_stdout_prefix: "",
            expected_stderr_mention: "error[SBL0348]: Missing FROM-clause entry",
        },
        CheckCommandTestCase {
            description: "a FROM function's schema names no FROM item in PostgreSQL: SBL0348",
            arguments: &["check", "--dialect", "postgres"],
            sql: "SELECT pg_catalog.unnest FROM pg_catalog.unnest(ARRAY[1])",
            expected_exit_code: Some(1),
            expected_stdout_prefix: "",
            expected_stderr_mention: "error[SBL0348]: Missing FROM-clause entry",
        },
        CheckCommandTestCase {
            description: "a PostgreSQL qualifier naming no FROM item, though the table has such a column, is SBL0348",
            arguments: &["check", "--dialect", "postgres"],
            sql: "SELECT o.id FROM orders",
            expected_exit_code: Some(1),
            expected_stdout_prefix: "",
            expected_stderr_mention: "error[SBL0348]: Missing FROM-clause entry",
        },
        CheckCommandTestCase {
            description: "a table's name hidden by its alias names no FROM item in PostgreSQL: SBL0348",
            arguments: &["check", "--dialect", "postgres"],
            sql: "SELECT orders.id FROM orders AS o",
            expected_exit_code: Some(1),
            expected_stdout_prefix: "",
            expected_stderr_mention: "error[SBL0348]: Missing FROM-clause entry",
        },
        CheckCommandTestCase {
            description: "a sub-select's qualifier naming no FROM item of its own query or an enclosing one is SBL0348",
            arguments: &["check", "--dialect", "postgres"],
            sql: "SELECT 1 FROM orders AS o WHERE EXISTS (SELECT 1 FROM returns AS r WHERE r.id = q.id)",
            expected_exit_code: Some(1),
            expected_stdout_prefix: "",
            expected_stderr_mention: "error[SBL0348]: Missing FROM-clause entry",
        },
        CheckCommandTestCase {
            description: "a parenthesized join's alias hides its tables' names in PostgreSQL: SBL0348",
            arguments: &["check", "--dialect", "postgres"],
            sql: "SELECT a.id FROM (orders AS a JOIN returns AS b USING (id)) AS j",
            expected_exit_code: Some(1),
            expected_stdout_prefix: "",
            expected_stderr_mention: "error[SBL0348]: Missing FROM-clause entry",
        },
        CheckCommandTestCase {
            description: "a qualifier beside a USING join's alias that names neither is SBL0348",
            arguments: &["check", "--dialect", "postgres"],
            sql: "SELECT x.id FROM orders AS a JOIN returns AS b USING (id) AS j",
            expected_exit_code: Some(1),
            expected_stdout_prefix: "",
            expected_stderr_mention: "error[SBL0348]: Missing FROM-clause entry",
        },
        CheckCommandTestCase {
            description: "an unknown qualifier or column in a CTE SQLite never compiles, and a double-quoted name it reads as text, exit 0",
            arguments: &["check", "--dialect", "sqlite"],
            sql: "WITH x AS (SELECT t.a, nope) SELECT 1; SELECT \"nope\" FROM (SELECT 1 AS a)",
            expected_exit_code: Some(0),
            expected_stdout_prefix: "",
            expected_stderr_mention: "sqlbabel check: done, no problems",
        },
        CheckCommandTestCase {
            description: "a SQLite rule is reported by its registered code",
            arguments: &["check", "--dialect", "sqlite"],
            sql: "SELECT abs(1) OVER ()",
            expected_exit_code: Some(1),
            expected_stdout_prefix: "",
            expected_stderr_mention: "error[SBL0408]",
        },
        CheckCommandTestCase {
            description: "convert --dialect postgres refuses a statement a PostgreSQL rule rejects",
            arguments: &["convert", "--no-config", "--dialect", "postgres"],
            sql: "SELECT ARRAY[]",
            expected_exit_code: Some(1),
            expected_stdout_prefix: "",
            expected_stderr_mention: "error[SBL0327]",
        },
        CheckCommandTestCase {
            description: "an opaque SQL Server hint cannot pass as checked SQL",
            arguments: &["check", "--dialect", "sqlserver"],
            sql: "SELECT 1 OPTION (FORCE SCALEOUTEXECUTION, ORDER GROUP)",
            expected_exit_code: Some(1),
            expected_stdout_prefix: "",
            expected_stderr_mention: "SQLBabel cannot check this SQL Server syntax",
        },
        CheckCommandTestCase {
            description: "an unknown check dialect is an argument error",
            arguments: &["check", "--dialect", "unknown"],
            sql: "SELECT 1",
            expected_exit_code: Some(2),
            expected_stdout_prefix: "",
            expected_stderr_mention: "invalid value 'unknown' for '--dialect <DIALECT>'",
        },
        CheckCommandTestCase {
            description: "SQL Server is not a conversion source",
            arguments: &["convert", "--dialect", "sqlserver"],
            sql: "SELECT 1",
            expected_exit_code: Some(2),
            expected_stdout_prefix: "",
            expected_stderr_mention: "invalid value 'sqlserver' for '--dialect <DIALECT>'",
        },
        CheckCommandTestCase {
            description: "a dialect check has no rules for is refused by name and exits 2",
            arguments: &["check", "--dialect", "databricks"],
            sql: "SELECT 1",
            expected_exit_code: Some(2),
            expected_stdout_prefix: "",
            expected_stderr_mention: "check has no rules for databricks yet",
        },
        CheckCommandTestCase {
            description: "input holding no statement cannot be checked and exits 2",
            arguments: &["check", "-"],
            sql: "-- nothing here",
            expected_exit_code: Some(2),
            expected_stdout_prefix: "",
            expected_stderr_mention: "the input holds no SQL statement",
        },
    ];
    let directory = tempfile::tempdir().expect("temporary directory");
    for test_case in test_cases {
        let (exit_code, stdout, stderr) =
            run_with_input(directory.path(), test_case.arguments, test_case.sql);
        assert_eq!(
            (
                exit_code,
                stdout.starts_with(test_case.expected_stdout_prefix),
                stderr.contains(test_case.expected_stderr_mention)
            ),
            (test_case.expected_exit_code, true, true),
            "{}: {stdout}{stderr}",
            test_case.description
        );
    }
}

#[test]
fn given_a_color_choice_when_checked_or_converted_then_only_a_colored_stream_is_styled() {
    let test_cases = [
        ColorTestCase {
            description: "a pipe is not a terminal, so auto prints plain text",
            arguments: &["check"],
            sql: "SELECT 1 QUALIFY TRUE",
            environment: &[],
            expected_exit_code: Some(1),
            expected_stdout: "",
            expected_stderr: PLAIN_CHECK,
        },
        ColorTestCase {
            description: "--color always styles a pipe",
            arguments: &["check", "--color", "always"],
            sql: "SELECT 1 QUALIFY TRUE",
            environment: &[],
            expected_exit_code: Some(1),
            expected_stdout: "",
            expected_stderr: STYLED_CHECK,
        },
        ColorTestCase {
            description: "CLICOLOR_FORCE styles a pipe under auto",
            arguments: &["check"],
            sql: "SELECT 1 QUALIFY TRUE",
            environment: &[("CLICOLOR_FORCE", "1")],
            expected_exit_code: Some(1),
            expected_stdout: "",
            expected_stderr: STYLED_CHECK,
        },
        ColorTestCase {
            description: "FORCE_COLOR styles a pipe under auto",
            arguments: &["check"],
            sql: "SELECT 1 QUALIFY TRUE",
            environment: &[("FORCE_COLOR", "1")],
            expected_exit_code: Some(1),
            expected_stdout: "",
            expected_stderr: STYLED_CHECK,
        },
        ColorTestCase {
            description: "an empty FORCE_COLOR forces nothing",
            arguments: &["check"],
            sql: "SELECT 1 QUALIFY TRUE",
            environment: &[("FORCE_COLOR", "")],
            expected_exit_code: Some(1),
            expected_stdout: "",
            expected_stderr: PLAIN_CHECK,
        },
        ColorTestCase {
            description: "NO_COLOR wins over FORCE_COLOR and CLICOLOR_FORCE",
            arguments: &["check"],
            sql: "SELECT 1 QUALIFY TRUE",
            environment: &[
                ("NO_COLOR", "1"),
                ("FORCE_COLOR", "1"),
                ("CLICOLOR_FORCE", "1"),
            ],
            expected_exit_code: Some(1),
            expected_stdout: "",
            expected_stderr: PLAIN_CHECK,
        },
        ColorTestCase {
            description: "--color never wins over CLICOLOR_FORCE",
            arguments: &["check", "--color", "never"],
            sql: "SELECT 1 QUALIFY TRUE",
            environment: &[("CLICOLOR_FORCE", "1")],
            expected_exit_code: Some(1),
            expected_stdout: "",
            expected_stderr: PLAIN_CHECK,
        },
        ColorTestCase {
            description: "converted SQL on a pipe is plain under auto",
            arguments: &["convert"],
            sql: "SELECT 'a' AS s",
            environment: &[],
            expected_exit_code: Some(0),
            expected_stdout: "SELECT 'a' AS \"S\"\n",
            expected_stderr: PLAIN_CONVERTED,
        },
        ColorTestCase {
            description: "forced colour highlights keywords, strings and identifiers",
            arguments: &["convert", "--color", "always"],
            sql: "SELECT 'a' AS s",
            environment: &[],
            expected_exit_code: Some(0),
            expected_stdout: "\x1b[35mSELECT\x1b[0m \x1b[32m'a'\x1b[0m \x1b[35mAS\x1b[0m \
                \x1b[36m\"S\"\x1b[0m\n",
            expected_stderr: STYLED_CONVERTED,
        },
        ColorTestCase {
            description: "NO_COLOR keeps converted SQL plain despite CLICOLOR_FORCE",
            arguments: &["convert"],
            sql: "SELECT 'a' AS s",
            environment: &[("NO_COLOR", "1"), ("CLICOLOR_FORCE", "1")],
            expected_exit_code: Some(0),
            expected_stdout: "SELECT 'a' AS \"S\"\n",
            expected_stderr: PLAIN_CONVERTED,
        },
        ColorTestCase {
            description: "the JSON report is never styled, even when forced",
            arguments: &["convert", "--json", "--color", "always"],
            sql: "SELECT 'a' AS s",
            environment: &[],
            expected_exit_code: Some(0),
            expected_stdout: "{\n  \"converted\": true,\n  \"profile\": \"utc-v1\",\n  \
                \"sql\": \"SELECT 'a' AS \\\"S\\\"\",\n  \"refusals\": [],\n  \"divergences\": {},\n  \
                \"assumptions\": [],\n  \"divergence_failures\": {},\n  \"known_differences\": [],\n  \
                \"notes\": [],\n  \
                \"warnings\": [],\n  \"python_functions\": [],\n  \
                \"python_table_functions\": [],\n  \"macros\": [],\n  \
                \"setup\": [],\n  \"overrides\": []\n}\n",
            expected_stderr: STYLED_CONVERTED,
        },
    ];
    let directory = tempfile::tempdir().expect("temporary directory");
    for test_case in test_cases {
        let (exit_code, stdout, stderr) = run_with_environment(
            directory.path(),
            test_case.arguments,
            test_case.sql,
            test_case.environment,
        );
        assert_eq!(
            (exit_code, stdout.as_str(), stderr.as_str()),
            (
                test_case.expected_exit_code,
                test_case.expected_stdout,
                test_case.expected_stderr
            ),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_uncompiled_dbt_jinja_when_converting_then_the_help_points_to_dbt_compile() {
    let test_cases = [
        DivergenceHelpTestCase {
            description: "a pasted model with Jinja expressions",
            sql: "select {{ dbt_utils.generate_surrogate_key(['order_id']) }} as k \
                  from {{ ref('stg_orders') }}",
            flags: &[],
            expected_help: "this looks like uncompiled dbt Jinja; run `dbt compile` and check the \
                SQL it writes under target/compiled",
        },
        DivergenceHelpTestCase {
            description: "a parse failure without Jinja keeps no help",
            sql: "SELECT a, FROM orders WHERE (b = 1",
            flags: &[],
            expected_help: "",
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            first_refusal_help(test_case.sql, test_case.flags),
            test_case.expected_help,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_each_dialect_rule_example_when_checked_in_its_dialect_then_its_registered_code_is_reported()
 {
    let test_cases = [
        RuleExampleTestCase {
            description: "every PostgreSQL rule's example",
            dialect: "postgres",
            expected_examples: 49,
        },
        RuleExampleTestCase {
            description: "every SQLite rule's example",
            dialect: "sqlite",
            expected_examples: 10,
        },
    ];
    let rules: toml::Table = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../sqlbabel-diagnostics/src/diagnostics/dialect_rules.toml"),
    )
    .expect("dialect_rules.toml read")
    .parse()
    .expect("dialect_rules.toml parsed");
    let directory = tempfile::tempdir().expect("temporary directory");
    for test_case in test_cases {
        let examples: Vec<(&str, &str)> = rules["rules"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|rule| rule["dialect"].as_str() == Some(test_case.dialect))
            .map(|rule| {
                (
                    rule["code"].as_str().unwrap_or_default(),
                    rule["example"].as_str().unwrap_or_default(),
                )
            })
            .collect();
        assert_eq!(
            examples.len(),
            test_case.expected_examples,
            "{}",
            test_case.description
        );
        for (code, sql) in examples {
            let (exit_code, _stdout, stderr) = run_with_input(
                directory.path(),
                &["check", "--dialect", test_case.dialect],
                sql,
            );
            assert_eq!(
                (exit_code, stderr.contains(&format!("error[{code}]"))),
                (Some(1), true),
                "{}: {code} {sql}: {stderr}",
                test_case.description
            );
        }
    }
}
