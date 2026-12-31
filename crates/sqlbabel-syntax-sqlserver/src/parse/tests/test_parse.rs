//! Verdicts and trees of the SQL Server parser, each confirmed against SQL Server 2022 under PARSEONLY.

use serde_json::Value;

use crate::parse::main::parse_strict::parse_strict;
use crate::parse::tests::helpers::{identifier_texts, operand_disagreements, verdict};
use crate::parse::tests::test_types::{
    ExpectedVerdict, ModifierErrorTestCase, NodeSpanTestCase, RangeTestCase, ReceiptsTestCase,
    SpanTestCase, ValueTestCase, VerdictTestCase,
};

#[test]
fn given_invalid_zero_modifiers_when_parsed_then_the_error_names_the_type_at_the_zero() {
    let test_cases = [
        ModifierErrorTestCase {
            description: "zero precision in a cast after a multibyte character",
            sql: "SELECT CAST('é' AS datetime(0))",
            expected_message: "Length or precision specification 0 is invalid for DATETIME.",
            expected_position: 29,
        },
        ModifierErrorTestCase {
            description: "zero length in a column declaration",
            sql: "CREATE TABLE t (v VARCHAR(0))",
            expected_message: "Length or precision specification 0 is invalid for VARCHAR.",
            expected_position: 26,
        },
        ModifierErrorTestCase {
            description: "zero precision precedes an explicit scale",
            sql: "SELECT CONVERT(decimal(0,1), NULL)",
            expected_message: "Length or precision specification 0 is invalid for DECIMAL.",
            expected_position: 23,
        },
    ];
    for test_case in test_cases {
        let failure = parse_strict(test_case.sql).expect_err(test_case.description);
        let error = failure.parse_error();
        assert_eq!(
            (error.message.as_str(), error.position),
            (test_case.expected_message, test_case.expected_position),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_mixed_update_assignments_when_round_tripping_then_only_compounds_have_a_third_field() {
    let test_cases = [ValueTestCase {
        description: "a plain pair between two compound assignments",
        sql: "UPDATE items SET x+=4, y=2, z^=3",
        pointer: "/update/set",
        expected_json: r#"["+=",null,"^="]"#,
    }];
    for test_case in test_cases {
        let parsed = parse_strict(test_case.sql).expect(test_case.description);
        let tree = serde_json::to_value(&parsed.statements[0]).expect(test_case.description);
        let items = tree
            .pointer(test_case.pointer)
            .and_then(Value::as_array)
            .expect(test_case.description);
        let operators: Vec<_> = items.iter().map(|item| &item[2]).collect();
        assert_eq!(
            serde_json::to_string(&operators).unwrap(),
            test_case.expected_json,
            "{}",
            test_case.description
        );
        assert_eq!(
            items[1].as_array().unwrap().len(),
            2,
            "{}",
            test_case.description
        );
        let decoded: sqlbabel_syntax::Expression =
            serde_json::from_value(tree.clone()).expect(test_case.description);
        assert_eq!(
            serde_json::to_value(decoded).unwrap(),
            tree,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_statement_operands_when_parsing_then_arguments_and_options_keep_their_roles() {
    let test_cases = [ReceiptsTestCase {
        description: "statement operands, options and syntax refusals",
        receipts: include_str!("fixtures/statement_operands.jsonl"),
        expected_disagreements: Vec::new(),
    }];
    for test_case in test_cases {
        assert_eq!(
            operand_disagreements(test_case.receipts),
            test_case.expected_disagreements,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_sql_when_parsing_then_the_verdict_is_sql_servers() {
    let test_cases = [
        VerdictTestCase {
            description: "a bracketed XML collection cannot be empty",
            sql: "SELECT CAST(NULL AS XML([]))",
            expected_verdict: ExpectedVerdict::Refused { syntax: true },
        },
        VerdictTestCase {
            description: "a quoted XML collection cannot be empty",
            sql: "SELECT CONVERT(XML(\"\"), NULL)",
            expected_verdict: ExpectedVerdict::Refused { syntax: true },
        },
        VerdictTestCase {
            description: "a schema cannot stand in for the XML collection",
            sql: "CREATE TABLE orders(v XML([x].[]))",
            expected_verdict: ExpectedVerdict::Refused { syntax: true },
        },
        VerdictTestCase {
            description: "an XML collection cannot have an empty schema",
            sql: "DECLARE @x XML([].orders)",
            expected_verdict: ExpectedVerdict::Refused { syntax: true },
        },
        VerdictTestCase {
            description: "a typed XML mode requires a collection name",
            sql: "SELECT CAST(NULL AS XML(DOCUMENT))",
            expected_verdict: ExpectedVerdict::Refused { syntax: true },
        },
        VerdictTestCase {
            description: "a write requires parentheses around the TOP amount (102)",
            sql: "UPDATE TOP 2 items SET v=0",
            expected_verdict: ExpectedVerdict::Refused { syntax: true },
        },
        VerdictTestCase {
            description: "a write cannot include ties (156)",
            sql: "UPDATE TOP (2) WITH TIES items SET v=0",
            expected_verdict: ExpectedVerdict::Refused { syntax: true },
        },
        VerdictTestCase {
            description: "a qualified call with ALL can take a window",
            sql: "SELECT dbo.f(ALL 1) OVER ()",
            expected_verdict: ExpectedVerdict::Tree,
        },
        VerdictTestCase {
            description: "a qualified call with DISTINCT cannot take a window (102)",
            sql: "SELECT dbo.f(DISTINCT 1) OVER ()",
            expected_verdict: ExpectedVerdict::Refused { syntax: true },
        },
        VerdictTestCase {
            description: "qualified ALL cannot take WITHIN GROUP (102)",
            sql: "SELECT dbo.f(ALL 1) WITHIN GROUP (ORDER BY a)",
            expected_verdict: ExpectedVerdict::Refused { syntax: true },
        },
        VerdictTestCase {
            description: "TRIM takes a position and characters before FROM",
            sql: "SELECT TRIM(LEADING 'a' + 'b' FROM 'c' + 'd')",
            expected_verdict: ExpectedVerdict::Tree,
        },
        VerdictTestCase {
            description: "parentheses around a lone table are refused (102)",
            sql: "SELECT * FROM (t)",
            expected_verdict: ExpectedVerdict::Refused { syntax: true },
        },
        VerdictTestCase {
            description: "parentheses around an aliased derived table are refused (102)",
            sql: "SELECT * FROM ((SELECT 1 x) d)",
            expected_verdict: ExpectedVerdict::Refused { syntax: true },
        },
        VerdictTestCase {
            description: "parentheses hold a join whose first source is an aliased derived table",
            sql: "SELECT * FROM ((SELECT 1 x) d JOIN t ON 1 = 1)",
            expected_verdict: ExpectedVerdict::Tree,
        },
        VerdictTestCase {
            description: "parentheses hold a cross join of a derived table aliased with AS",
            sql: "SELECT * FROM (((SELECT 1 x) AS d CROSS JOIN t))",
            expected_verdict: ExpectedVerdict::Tree,
        },
        VerdictTestCase {
            description: "a derived table's query may itself be parenthesised",
            sql: "SELECT * FROM ((SELECT 1 x)) d",
            expected_verdict: ExpectedVerdict::Tree,
        },
        VerdictTestCase {
            description: "a derived table's query may be a set operation of parenthesised queries",
            sql: "SELECT * FROM ((SELECT 1 x) UNION (SELECT 2)) u",
            expected_verdict: ExpectedVerdict::Tree,
        },
        VerdictTestCase {
            description: "a joined table keeps any number of parentheses",
            sql: "SELECT * FROM ((a CROSS JOIN b))",
            expected_verdict: ExpectedVerdict::Tree,
        },
        VerdictTestCase {
            description: "TRIM with a position needs characters (156)",
            sql: "SELECT TRIM(LEADING FROM ' b')",
            expected_verdict: ExpectedVerdict::Refused { syntax: true },
        },
        VerdictTestCase {
            description: "TRIM with a position takes no comma form (102)",
            sql: "SELECT TRIM(LEADING 'a', 'b')",
            expected_verdict: ExpectedVerdict::Refused { syntax: true },
        },
        VerdictTestCase {
            description: "TOP takes a scalar subquery in its parentheses",
            sql: "SELECT TOP (SELECT 1) * FROM t",
            expected_verdict: ExpectedVerdict::Tree,
        },
        VerdictTestCase {
            description: "TOP PERCENT takes a set operation as its subquery",
            sql: "SELECT TOP (SELECT 1 UNION SELECT 2) PERCENT * FROM t",
            expected_verdict: ExpectedVerdict::Tree,
        },
        VerdictTestCase {
            description: "TOP takes an expression that starts with a parenthesised subquery",
            sql: "SELECT TOP ((SELECT 1) + 1) * FROM t",
            expected_verdict: ExpectedVerdict::Tree,
        },
        VerdictTestCase {
            description: "TOP PERCENT takes a product led by a parenthesised subquery",
            sql: "SELECT TOP ((SELECT 1) * 2) PERCENT * FROM t",
            expected_verdict: ExpectedVerdict::Tree,
        },
        VerdictTestCase {
            description: "a scalar subquery may end in FOR JSON",
            sql: "SELECT (SELECT TOP 5 a, b FROM t ORDER BY b DESC FOR JSON PATH) AS j FROM x",
            expected_verdict: ExpectedVerdict::Tree,
        },
        VerdictTestCase {
            description: "a derived table may end in FOR JSON",
            sql: "SELECT j FROM (SELECT a AS j FROM t FOR JSON PATH) AS x(j)",
            expected_verdict: ExpectedVerdict::Tree,
        },
        VerdictTestCase {
            description: "an EXISTS query may end in FOR XML",
            sql: "SELECT 1 WHERE EXISTS (SELECT 1 x FOR XML PATH)",
            expected_verdict: ExpectedVerdict::Tree,
        },
        VerdictTestCase {
            description: "FOR XML applies to the whole union",
            sql: "SELECT a FROM t UNION SELECT a FROM u FOR XML PATH",
            expected_verdict: ExpectedVerdict::Tree,
        },
        VerdictTestCase {
            description: "a set cannot both write a table and serialize JSON (13602)",
            sql: "SELECT a INTO x FROM t UNION SELECT b FROM u FOR JSON PATH",
            expected_verdict: ExpectedVerdict::Refused { syntax: true },
        },
        VerdictTestCase {
            description: "a nested union cannot serialize its result (1086)",
            sql: "SELECT (SELECT 1 UNION SELECT 2 FOR JSON PATH)",
            expected_verdict: ExpectedVerdict::Refused { syntax: true },
        },
        VerdictTestCase {
            description: "a set cannot overwrite an inner result clause (156)",
            sql: "(SELECT 1 UNION SELECT 2 FOR XML RAW) FOR XML PATH",
            expected_verdict: ExpectedVerdict::Refused { syntax: true },
        },
        VerdictTestCase {
            description: "a subquery takes no OPTION clause (156)",
            sql: "SELECT (SELECT 1 x OPTION (MAXDOP 1)) AS j",
            expected_verdict: ExpectedVerdict::Refused { syntax: true },
        },
        VerdictTestCase {
            description: "a view definition takes no OPTION clause (156)",
            sql: "CREATE VIEW v AS SELECT a FROM t OPTION (MAXDOP 1)",
            expected_verdict: ExpectedVerdict::Refused { syntax: true },
        },
        VerdictTestCase {
            description: "FORCE SCALEOUTEXECUTION passes PARSEONLY but fails compilation on SQL Server 2022",
            sql: "SELECT 1 OPTION (FORCE SCALEOUTEXECUTION, ORDER GROUP)",
            expected_verdict: ExpectedVerdict::Gap("query_option"),
        },
        VerdictTestCase {
            description: "DISABLE SCALEOUTEXECUTION cannot make a mixed hint list executable",
            sql: "SELECT 1 OPTION (MAXDOP 2, DISABLE SCALEOUTEXECUTION, FORCE ORDER)",
            expected_verdict: ExpectedVerdict::Gap("query_option"),
        },
        VerdictTestCase {
            description: "conflicting scale-out hints still produce a syntax error",
            sql: "SELECT 2 OPTION (FORCE SCALEOUTEXECUTION, DISABLE SCALEOUTEXECUTION)",
            expected_verdict: ExpectedVerdict::Refused { syntax: true },
        },
        VerdictTestCase {
            description: "a query cannot specify MAXDOP twice (1042)",
            sql: "SELECT * FROM t FOR XML PATH OPTION (MAXDOP 1, MAXDOP 2)",
            expected_verdict: ExpectedVerdict::Refused { syntax: true },
        },
        VerdictTestCase {
            description: "MAXDOP needs a degree after FOR BROWSE (102)",
            sql: "SELECT * FROM t FOR BROWSE OPTION (MAXDOP)",
            expected_verdict: ExpectedVerdict::Refused { syntax: true },
        },
        VerdictTestCase {
            description: "MAXDOP needs an integer (102)",
            sql: "SELECT x FROM t FOR SYSTEM_TIME ALL OPTION (MAXDOP 1.5)",
            expected_verdict: ExpectedVerdict::Refused { syntax: true },
        },
        VerdictTestCase {
            description: "a join hint takes no argument (102)",
            sql: "SELECT x FROM a INNER JOIN b ON 1 = 1 OPTION (LOOP JOIN 1)",
            expected_verdict: ExpectedVerdict::Refused { syntax: true },
        },
        VerdictTestCase {
            description: "PIVOT needs a nonempty list (102)",
            sql: "SELECT * FROM t TABLESAMPLE (10 PERCENT) PIVOT (MAX(x) FOR y IN ()) p",
            expected_verdict: ExpectedVerdict::Refused { syntax: true },
        },
        VerdictTestCase {
            description: "PIVOT needs IN before the column list (102)",
            sql: "SELECT a FROM @t PIVOT (MAX(a) FOR b ([1])) p",
            expected_verdict: ExpectedVerdict::Refused { syntax: true },
        },
        VerdictTestCase {
            description: "the PIVOT list takes no trailing comma (102)",
            sql: "SELECT x FROM t FOR SYSTEM_TIME ALL PIVOT (MAX(x) FOR y IN ([a],)) p",
            expected_verdict: ExpectedVerdict::Refused { syntax: true },
        },
        VerdictTestCase {
            description: "PIVOT needs an alias (102)",
            sql: "SELECT * FROM t PIVOT (MAX(x) FOR y IN ([a]))",
            expected_verdict: ExpectedVerdict::Refused { syntax: true },
        },
        VerdictTestCase {
            description: "PARSEONLY allows multiple aggregate columns before binding",
            sql: "SELECT * FROM t PIVOT (MAX(x,y) FOR z IN ([a])) p",
            expected_verdict: ExpectedVerdict::Tree,
        },
        VerdictTestCase {
            description: "a temporal date escape needs its closing brace (102)",
            sql: "SELECT x FROM t FOR SYSTEM_TIME AS OF {d '2020-01-01'",
            expected_verdict: ExpectedVerdict::Refused { syntax: true },
        },
        VerdictTestCase {
            description: "a timestamp escape takes a single string (102)",
            sql: "SELECT x FROM t FOR SYSTEM_TIME AS OF {ts '2020-01-01 00:00:00' 1}",
            expected_verdict: ExpectedVerdict::Refused { syntax: true },
        },
        VerdictTestCase {
            description: "the date escape accepts a national string",
            sql: "SELECT * FROM t FOR SYSTEM_TIME AS OF {d N'2020-01-01'}",
            expected_verdict: ExpectedVerdict::Tree,
        },
        VerdictTestCase {
            description: "a named cursor retains its query (CU28 receipt b59f78724b7e)",
            sql: "DECLARE c CURSOR FOR SELECT a FROM t",
            expected_verdict: ExpectedVerdict::Tree,
        },
        VerdictTestCase {
            description: "join hints can repeat",
            sql: "SELECT a FROM t OPTION (HASH JOIN, HASH JOIN)",
            expected_verdict: ExpectedVerdict::Tree,
        },
        VerdictTestCase {
            description: "positional arguments cannot follow named procedure arguments (119)",
            sql: "INSERT INTO t EXEC p @a=1, 2",
            expected_verdict: ExpectedVerdict::Refused { syntax: true },
        },
        VerdictTestCase {
            description: "an inserted procedure result can use two positional arguments",
            sql: "INSERT INTO t EXEC p 1, 2",
            expected_verdict: ExpectedVerdict::Tree,
        },
        VerdictTestCase {
            description: "a date part may be a quoted identifier",
            sql: "SELECT DATEPART(\"dd\", a), DATEADD([dd], 1, a) FROM t",
            expected_verdict: ExpectedVerdict::Tree,
        },
        VerdictTestCase {
            description: "a date part is never a string (1023)",
            sql: "SELECT DATEPART('dd', a) FROM t",
            expected_verdict: ExpectedVerdict::Refused { syntax: true },
        },
        VerdictTestCase {
            description: "a date part must be one the engine knows (155)",
            sql: "SELECT DATEPART(frob, a) FROM t",
            expected_verdict: ExpectedVerdict::Refused { syntax: true },
        },
        VerdictTestCase {
            description: "an alias takes one old-style hint without WITH",
            sql: "SELECT * FROM t AS s(nolock) JOIN u v (NOLOCK) ON 1 = 1",
            expected_verdict: ExpectedVerdict::Tree,
        },
        VerdictTestCase {
            description: "an old-style hint is one word (1018)",
            sql: "SELECT * FROM t s (nolock, readpast)",
            expected_verdict: ExpectedVerdict::Refused { syntax: true },
        },
        VerdictTestCase {
            description: "an old-style hint must be one the engine knows (321)",
            sql: "SELECT * FROM t s (frobnicate)",
            expected_verdict: ExpectedVerdict::Refused { syntax: true },
        },
        VerdictTestCase {
            description: "JSON_OBJECT pairs end in one null clause",
            sql: "SELECT JSON_OBJECT('a':1, 'b':NULL ABSENT ON NULL)",
            expected_verdict: ExpectedVerdict::Tree,
        },
        VerdictTestCase {
            description: "JSON_OBJECT pairs are written with a colon (102)",
            sql: "SELECT JSON_OBJECT('a', 1)",
            expected_verdict: ExpectedVerdict::Refused { syntax: true },
        },
        VerdictTestCase {
            description: "a JSON null clause comes after the last pair only (102)",
            sql: "SELECT JSON_OBJECT('a':1 NULL ON NULL, 'b':2)",
            expected_verdict: ExpectedVerdict::Refused { syntax: true },
        },
        VerdictTestCase {
            description: "a JSON_ARRAY null clause follows a value without a comma (156)",
            sql: "SELECT JSON_ARRAY(1, NULL ON NULL)",
            expected_verdict: ExpectedVerdict::Refused { syntax: true },
        },
        VerdictTestCase {
            description: "a one-part call must name a built-in function (195)",
            sql: "SELECT LENGTH('a')",
            expected_verdict: ExpectedVerdict::Refused { syntax: true },
        },
        VerdictTestCase {
            description: "a schema-qualified call names a user function",
            sql: "SELECT id, __sqlbuild.udf_scaled_amount(amount, 2) AS scaled FROM stg",
            expected_verdict: ExpectedVerdict::Tree,
        },
        VerdictTestCase {
            description: "a delimited one-part name is never a call (102)",
            sql: "SELECT [len]('a')",
            expected_verdict: ExpectedVerdict::Refused { syntax: true },
        },
        VerdictTestCase {
            description: "COALESCE needs two operands (102)",
            sql: "SELECT COALESCE(1)",
            expected_verdict: ExpectedVerdict::Refused { syntax: true },
        },
        VerdictTestCase {
            description: "DOUBLE alone names no type (102)",
            sql: "SELECT CAST(1 AS DOUBLE)",
            expected_verdict: ExpectedVerdict::Refused { syntax: true },
        },
        VerdictTestCase {
            description: "DOUBLE PRECISION is a type",
            sql: "DECLARE @a DOUBLE PRECISION",
            expected_verdict: ExpectedVerdict::Tree,
        },
        VerdictTestCase {
            description: "a reserved word names no part of a multipart name (156)",
            sql: "SELECT t.select FROM t",
            expected_verdict: ExpectedVerdict::Refused { syntax: true },
        },
        VerdictTestCase {
            description: "a table function takes DEFAULT arguments and an alias",
            sql: "SELECT * FROM dbo.f(DEFAULT, 1) AS x (a)",
            expected_verdict: ExpectedVerdict::Tree,
        },
        VerdictTestCase {
            description: "a table function takes no table hints (102)",
            sql: "SELECT * FROM dbo.f(1) WITH (NOLOCK)",
            expected_verdict: ExpectedVerdict::Refused { syntax: true },
        },
        VerdictTestCase {
            description: "OPENJSON with typed columns, paths and AS JSON",
            sql: "SELECT * FROM t CROSS APPLY OPENJSON(t.j) \
                  WITH (a int '$.a', b nvarchar(max) '$.b' AS JSON, c int) AS k",
            expected_verdict: ExpectedVerdict::Tree,
        },
        VerdictTestCase {
            description: "OPENJSON takes no alias column list (102)",
            sql: "SELECT * FROM OPENJSON(N'[]') j (x, y)",
            expected_verdict: ExpectedVerdict::Refused { syntax: true },
        },
        VerdictTestCase {
            description: "OPENJSON names only the built-in rowset function (102)",
            sql: "SELECT * FROM dbo.OPENJSON(N'[]')",
            expected_verdict: ExpectedVerdict::Refused { syntax: true },
        },
        VerdictTestCase {
            description: "a scalar function takes its WITH options",
            sql: "CREATE FUNCTION dbo.f() RETURNS int \
                  WITH SCHEMABINDING, RETURNS NULL ON NULL INPUT, EXECUTE AS CALLER \
                  AS BEGIN RETURN 1 END",
            expected_verdict: ExpectedVerdict::Tree,
        },
        VerdictTestCase {
            description: "an unknown function option is refused (195)",
            sql: "CREATE FUNCTION dbo.f() RETURNS int WITH FOO AS BEGIN RETURN 1 END",
            expected_verdict: ExpectedVerdict::Refused { syntax: true },
        },
        VerdictTestCase {
            description: "an inline table function's body may be a parenthesised WITH query",
            sql: "CREATE FUNCTION dbo.f() RETURNS TABLE AS RETURN (WITH c AS (SELECT 1 AS a) SELECT a FROM c)",
            expected_verdict: ExpectedVerdict::Tree,
        },
        VerdictTestCase {
            description: "an inline table function has no BEGIN ... END body (102)",
            sql: "CREATE FUNCTION dbo.f() RETURNS TABLE AS BEGIN RETURN SELECT 1 AS a END",
            expected_verdict: ExpectedVerdict::Refused { syntax: true },
        },
        VerdictTestCase {
            description: "a multi-statement table function is a gap",
            sql: "CREATE FUNCTION dbo.f() RETURNS @t TABLE (a int) AS BEGIN INSERT @t VALUES (1); RETURN END",
            expected_verdict: ExpectedVerdict::Gap("multi_statement_table_function"),
        },
        VerdictTestCase {
            description: "a parenthesised subquery may open a comparison operand",
            sql: "SELECT 1 WHERE ((SELECT 1) > 0)",
            expected_verdict: ExpectedVerdict::Tree,
        },
        VerdictTestCase {
            description: "TRY_CONVERT takes a type, a value and a style",
            sql: "SELECT TRY_CONVERT(int, '1', 2)",
            expected_verdict: ExpectedVerdict::Tree,
        },
        VerdictTestCase {
            description: "TRY_CONVERT takes the type first (102)",
            sql: "SELECT TRY_CONVERT('1', int)",
            expected_verdict: ExpectedVerdict::Refused { syntax: true },
        },
        VerdictTestCase {
            description: "EXEC text is strings and variables only (102)",
            sql: "EXEC ('a' + 1)",
            expected_verdict: ExpectedVerdict::Refused { syntax: true },
        },
        VerdictTestCase {
            description: "EXEC options need a word after WITH (102)",
            sql: "EXEC p1 WITH",
            expected_verdict: ExpectedVerdict::Refused { syntax: true },
        },
        VerdictTestCase {
            description: "a MERGE target needs no alias before USING",
            sql: "MERGE t1 USING t2 ON t1.c1 = t2.c1 WHEN MATCHED THEN UPDATE SET c1 = 1;",
            expected_verdict: ExpectedVerdict::Tree,
        },
        VerdictTestCase {
            description: "touching angle brackets are a shift, a gap",
            sql: "SELECT 1 << 2 + 1",
            expected_verdict: ExpectedVerdict::Gap("shift_operator"),
        },
        VerdictTestCase {
            description: "separated angle brackets are no operator (102)",
            sql: "SELECT 1 < < 2",
            expected_verdict: ExpectedVerdict::Refused { syntax: true },
        },
        VerdictTestCase {
            description: "a method can follow a cast value (CU28 member boundary receipts)",
            sql: "SELECT CAST(N'' AS XML).value('.', 'int')",
            expected_verdict: ExpectedVerdict::Tree,
        },
        VerdictTestCase {
            description: "a procedure takes parameters with defaults and OUTPUT, and a BEGIN ... END body",
            sql: "CREATE PROCEDURE dbo.p @a int, @b varchar(10) = 'x' OUTPUT AS BEGIN SELECT @a END",
            expected_verdict: ExpectedVerdict::Tree,
        },
        VerdictTestCase {
            description: "a procedure's body is every statement to the end of the batch",
            sql: "CREATE OR ALTER PROC p AS SELECT 1 SELECT 2",
            expected_verdict: ExpectedVerdict::Tree,
        },
        VerdictTestCase {
            description: "a procedure's parameters may be parenthesised, and WITH RECOMPILE goes before AS",
            sql: "CREATE PROCEDURE p (@a int) WITH RECOMPILE AS BEGIN SELECT @a END;",
            expected_verdict: ExpectedVerdict::Tree,
        },
        VerdictTestCase {
            description: "a procedure's body may be empty",
            sql: "CREATE PROCEDURE p AS",
            expected_verdict: ExpectedVerdict::Tree,
        },
        VerdictTestCase {
            description: "a procedure after another statement is refused (111)",
            sql: "SELECT 1 CREATE PROCEDURE p AS SELECT 1",
            expected_verdict: ExpectedVerdict::Refused { syntax: true },
        },
        VerdictTestCase {
            description: "BREAK and CONTINUE are statements of a loop",
            sql: "WHILE 1 = 1 BEGIN BREAK CONTINUE END",
            expected_verdict: ExpectedVerdict::Tree,
        },
        VerdictTestCase {
            description: "a THROW without arguments rethrows in CATCH",
            sql: "BEGIN TRY SELECT 1 END TRY BEGIN CATCH THROW END CATCH",
            expected_verdict: ExpectedVerdict::Tree,
        },
        VerdictTestCase {
            description: "a THROW with arguments needs no CATCH",
            sql: "THROW 50000, 'x', 1",
            expected_verdict: ExpectedVerdict::Tree,
        },
        VerdictTestCase {
            description: "BREAK outside a WHILE is refused (135)",
            sql: "BREAK",
            expected_verdict: ExpectedVerdict::Refused { syntax: true },
        },
        VerdictTestCase {
            description: "CONTINUE outside a WHILE is refused (136)",
            sql: "CONTINUE",
            expected_verdict: ExpectedVerdict::Refused { syntax: true },
        },
        VerdictTestCase {
            description: "BREAK may be a WHILE's own statement",
            sql: "WHILE 1 = 1 BREAK",
            expected_verdict: ExpectedVerdict::Tree,
        },
        VerdictTestCase {
            description: "a THROW without arguments outside CATCH is refused (10704)",
            sql: "THROW",
            expected_verdict: ExpectedVerdict::Refused { syntax: true },
        },
        VerdictTestCase {
            description: "a THROW without arguments may be nested in a CATCH block's IF",
            sql: "BEGIN TRY SELECT 1 END TRY BEGIN CATCH IF 1 = 1 THROW END CATCH",
            expected_verdict: ExpectedVerdict::Tree,
        },
        VerdictTestCase {
            description: "a procedure's parentheses hold at least one parameter (102)",
            sql: "CREATE PROCEDURE p () AS SELECT 1",
            expected_verdict: ExpectedVerdict::Refused { syntax: true },
        },
        VerdictTestCase {
            description: "a parameter's default is a constant, not an expression (102)",
            sql: "CREATE PROCEDURE p @a int = 1 + 1 AS SELECT @a",
            expected_verdict: ExpectedVerdict::Refused { syntax: true },
        },
        VerdictTestCase {
            description: "a parameter's default may not be signed with + (102)",
            sql: "CREATE PROCEDURE p @a int = +1 AS SELECT @a",
            expected_verdict: ExpectedVerdict::Refused { syntax: true },
        },
        VerdictTestCase {
            description: "a parameter's default may not be parenthesised (102)",
            sql: "CREATE PROCEDURE p @a int = (1) AS SELECT @a",
            expected_verdict: ExpectedVerdict::Refused { syntax: true },
        },
        VerdictTestCase {
            description: "a parameter's default may not be a call (102)",
            sql: "CREATE PROCEDURE p @a datetime = getdate() AS SELECT @a",
            expected_verdict: ExpectedVerdict::Refused { syntax: true },
        },
        VerdictTestCase {
            description: "a parameter's default may not be a reserved word (156)",
            sql: "CREATE PROCEDURE p @a int = select AS SELECT 1",
            expected_verdict: ExpectedVerdict::Refused { syntax: true },
        },
        VerdictTestCase {
            description: "a parameter's default may be a word that is not reserved, such as date",
            sql: "CREATE PROCEDURE p @a varchar(9) = date AS SELECT 1",
            expected_verdict: ExpectedVerdict::Tree,
        },
        VerdictTestCase {
            description: "a parameter's default may not be a variable (137)",
            sql: "CREATE PROCEDURE p @a int = @b AS SELECT @a",
            expected_verdict: ExpectedVerdict::Refused { syntax: true },
        },
        VerdictTestCase {
            description: "a parameter's default may be a negative number, a binary or money literal, a national string, a bare or bracketed word, or DEFAULT",
            sql: "CREATE PROCEDURE p @a int = - 1, @b varbinary(9) = 0x1F, @c money = $5, @d nvarchar(9) = N'x', @e varchar(9) = abc, @f varchar(9) = [abc], @g varchar(9) = default AS SELECT @a",
            expected_verdict: ExpectedVerdict::Tree,
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            verdict(test_case.sql),
            test_case.expected_verdict,
            "{}: {}",
            test_case.description,
            test_case.sql
        );
    }
}

#[test]
fn given_statements_when_parsing_then_each_records_its_text_and_depth() {
    let test_cases = [
        RangeTestCase {
            description: "statements without semicolons, a branch, a block and a loop",
            sql: "select 1 select 2; if 1 = 1 begin select 3 end else while 1 = 0 break;",
            expected_statements: &[
                ("select 1", 0),
                ("select 2;", 0),
                ("if 1 = 1 begin select 3 end else while 1 = 0 break;", 0),
                ("begin select 3 end", 1),
                ("select 3", 2),
                ("while 1 = 0 break;", 1),
                ("break;", 2),
            ],
        },
        RangeTestCase {
            description: "a procedure and the statements of its body",
            sql: "create procedure p @a int as select @a; select 2",
            expected_statements: &[
                ("create procedure p @a int as select @a; select 2", 0),
                ("select @a;", 1),
                ("select 2", 1),
            ],
        },
    ];
    for test_case in test_cases {
        let parsed = parse_strict(test_case.sql).expect(test_case.description);
        let statements: Vec<(&str, usize)> = parsed
            .ranges
            .iter()
            .map(|range| (&test_case.sql[range.start..range.end], range.depth))
            .collect();
        assert_eq!(
            statements, test_case.expected_statements,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_names_when_parsing_then_every_identifier_records_the_range_of_its_own_text() {
    let test_cases = [SpanTestCase {
        description: "aliases, alias column lists, CTE names, #temp names, OPENJSON columns and function name parts",
        sql: "WITH cte (k) AS (SELECT 1 AS [type]) \
            SELECT t.type AS type, dbo.g(t.type) AS g, x.type \
            FROM #tmp AS t CROSS APPLY dbo.f(1) AS x (type) \
            CROSS APPLY OPENJSON(t.j) WITH (type int '$.type') AS y JOIN cte ON cte.k = t.type",
        expected_identifiers: 28,
    }];
    for test_case in test_cases {
        let (names, texts): (Vec<String>, Vec<Option<String>>) =
            identifier_texts(test_case.sql).into_iter().unzip();
        assert_eq!(
            names.len(),
            test_case.expected_identifiers,
            "{}: {names:?}",
            test_case.description
        );
        assert_eq!(
            texts,
            names.into_iter().map(Some).collect::<Vec<Option<String>>>(),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_operators_and_assignments_when_parsing_then_each_node_records_the_range_of_its_own_text() {
    let test_cases = [
        NodeSpanTestCase {
            description: "a variable compared with `=` records its own range, and so does the comparison",
            sql: "SELECT 1 WHERE @a=1",
            pointer: "/0/select/where_clause/this/eq/left/parameter/span",
            expected_text: "@a",
        },
        NodeSpanTestCase {
            description: "a comparison over a variable records its whole range",
            sql: "SELECT 1 WHERE @a=1",
            pointer: "/0/select/where_clause/this/eq/span",
            expected_text: "@a=1",
        },
        NodeSpanTestCase {
            description: "a comparison with the variable on the right records its whole range",
            sql: "SELECT 1 WHERE 1=@a",
            pointer: "/0/select/where_clause/this/eq/span",
            expected_text: "1=@a",
        },
        NodeSpanTestCase {
            description: "a comparison in an IF condition records its whole range",
            sql: "IF @a=1 SELECT 1",
            pointer: "/0/scripting_block/body/0/if/branches/0/condition/eq/span",
            expected_text: "@a=1",
        },
        NodeSpanTestCase {
            description: "arithmetic over a system variable records its whole range",
            sql: "SELECT @@rowcount+1",
            pointer: "/0/select/expressions/0/add/span",
            expected_text: "@@rowcount+1",
        },
        NodeSpanTestCase {
            description: "an AND over comparisons records its whole range",
            sql: "SELECT 1 WHERE @a=1 AND b=2",
            pointer: "/0/select/where_clause/this/and/span",
            expected_text: "@a=1 AND b=2",
        },
        NodeSpanTestCase {
            description: "a negative number records its range",
            sql: "DECLARE @a int=-1",
            pointer: "/0/declare/expressions/0/declare_item/default/neg/span",
            expected_text: "-1",
        },
        NodeSpanTestCase {
            description: "a declared variable records its range through its value",
            sql: "DECLARE @a int=-1",
            pointer: "/0/declare/expressions/0/declare_item/span",
            expected_text: "@a int=-1",
        },
        NodeSpanTestCase {
            description: "a procedure parameter records its range through its default",
            sql: "CREATE PROCEDURE p @a int=1 AS SELECT 1",
            pointer: "/0/create_procedure/parameters/0/span",
            expected_text: "@a int=1",
        },
        NodeSpanTestCase {
            description: "a named EXEC argument records its range",
            sql: "EXEC p @a=1",
            pointer: "/0/execute/parameters/0/span",
            expected_text: "@a=1",
        },
        NodeSpanTestCase {
            description: "a SET assignment's variable records its range",
            sql: "SET @a=@a+1",
            pointer: "/0/set_statement/items/0/name/parameter/span",
            expected_text: "@a",
        },
        NodeSpanTestCase {
            description: "a SET assignment's value records its range",
            sql: "SET @a=@a+1",
            pointer: "/0/set_statement/items/0/value/add/span",
            expected_text: "@a+1",
        },
    ];
    for test_case in test_cases {
        let parsed = parse_strict(test_case.sql).expect(test_case.description);
        let tree: Value = serde_json::to_value(&parsed.statements).expect(test_case.description);
        let offset = |key: &str| -> Option<usize> {
            let offset: u64 = tree.pointer(test_case.pointer)?.get(key)?.as_u64()?;
            usize::try_from(offset).ok()
        };
        let text: Option<&str> = offset("start")
            .zip(offset("end"))
            .and_then(|(start, end)| test_case.sql.get(start..end));
        assert_eq!(
            text,
            Some(test_case.expected_text),
            "{}",
            test_case.description
        );
    }
}

/// SQLBuild's analysis-only markers: a deliberate departure, not parity, since SQL Server gives each 195.
#[test]
fn given_sqlbuild_type_markers_when_parsing_then_well_formed_ones_are_annotations() {
    let test_cases = [
        ValueTestCase {
            description: "a type marker asserts its type around its expression",
            sql: "SELECT __polyglot_typed(t.x, 'varchar(5)') AS v FROM t",
            pointer: "/0/select/expressions/0/alias/this/annotated/type_assertion/data_type",
            expected_json: r#""var_char""#,
        },
        ValueTestCase {
            description: "the marker name is compared without case",
            sql: "SELECT __POLYGLOT_TYPED(x, 'BIGINT') FROM t",
            pointer: "/0/select/expressions/0/annotated/type_assertion/data_type",
            expected_json: r#""big_int""#,
        },
        ValueTestCase {
            description: "a typed-like marker keeps the expression it is typed like",
            sql: "SELECT __polyglot_typed_like(x, y + 1) FROM t",
            pointer: "/0/select/expressions/0/annotated/type_like/add/right/literal/value",
            expected_json: r#""1""#,
        },
    ];
    for test_case in test_cases {
        let parsed = parse_strict(test_case.sql).expect(test_case.description);
        let tree: Value = serde_json::to_value(&parsed.statements).expect(test_case.description);
        assert_eq!(
            tree.pointer(test_case.pointer)
                .map(Value::to_string)
                .as_deref(),
            Some(test_case.expected_json),
            "{}",
            test_case.description
        );
    }
    let refused = [
        VerdictTestCase {
            description: "a type text T-SQL cannot read leaves a call to no built-in (195)",
            sql: "SELECT __polyglot_typed(x, 'int garbage') FROM t",
            expected_verdict: ExpectedVerdict::Refused { syntax: true },
        },
        VerdictTestCase {
            description: "a marker of one argument is no built-in (195)",
            sql: "SELECT __polyglot_typed(x) FROM t",
            expected_verdict: ExpectedVerdict::Refused { syntax: true },
        },
        VerdictTestCase {
            description: "a bracketed marker name is a call of no schema (102)",
            sql: "SELECT [__polyglot_typed](x, 'INT') FROM t",
            expected_verdict: ExpectedVerdict::Refused { syntax: true },
        },
    ];
    for test_case in refused {
        assert_eq!(
            verdict(test_case.sql),
            test_case.expected_verdict,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_type_arguments_and_query_clauses_when_parsing_then_the_tree_keeps_them() {
    let test_cases = [
        ValueTestCase {
            description: "UNPIVOT keeps the name column separate from the value column",
            sql: "SELECT * FROM items UNPIVOT (v FOR k IN (a,b)) u",
            pointer: "/0/select/from/expressions/0/unpivot/name_column/name",
            expected_json: r#""k""#,
        },
        ValueTestCase {
            description: "the full-text language follows the column tuple and search text",
            sql: "SELECT 1 FROM items WHERE CONTAINS((v,title),N'blue', LANGUAGE 1033) AND 2=2",
            pointer: "/0/select/where_clause/this/and/left/function/args/2/literal/value",
            expected_json: r#""1033""#,
        },
        ValueTestCase {
            description: "an instance method retains the static call that supplies its receiver",
            sql: "SELECT hierarchyid::Parse('/1/').GetLevel()",
            pointer: "/0/select/expressions/0/method_call/this/scope_resolution/expression/function/name",
            expected_json: r#""Parse""#,
        },
        ValueTestCase {
            description: "a property after a call keeps the variable receiver",
            sql: "DECLARE @v hierarchyid; SELECT @v.ReadValue(@v, 3).Code",
            pointer: "/1/select/expressions/0/dot/this/method_call/this/parameter/name",
            expected_json: r#""v""#,
        },
        ValueTestCase {
            description: "a typed XML declaration retains its mode and qualified collection",
            sql: "DECLARE @doc AS XML(DOCUMENT [data].[Item List]) = NULL",
            pointer: "/0/declare/expressions/0/declare_item/kind",
            expected_json: r#""XML(DOCUMENT [data].[Item List])""#,
        },
        ValueTestCase {
            description: "max names an XML collection rather than a length",
            sql: "SELECT CAST(NULL AS sys.[xml](max))",
            pointer: "/0/select/expressions/0/cast/to",
            expected_json: r#"{"data_type":"custom","name":"sys.[xml](max)"}"#,
        },
        ValueTestCase {
            description: "a typed XML column retains the original mode, spacing and quoted names",
            sql: "CREATE TABLE orders (v Xml(DOCUMENT  [data].[Item List]))",
            pointer: "/0/create_table/columns/0/data_type",
            expected_json: r#"{"data_type":"custom","name":"Xml(DOCUMENT  [data].[Item List])"}"#,
        },
        ValueTestCase {
            description: "the middle hint retains its FAST row count",
            sql: "SELECT t.id FROM items t WHERE t.id > 0 OPTION (MAXDOP 2, FAST 4, FORCE ORDER)",
            pointer: "/0/select/query_hints/1/query_option/expression/literal/value",
            expected_json: r#""4""#,
        },
        ValueTestCase {
            description: "a cursor declaration keeps the selected column",
            sql: "DECLARE c CURSOR FOR SELECT a FROM t",
            pointer: "/0/scripting_block/body/0/declare/cursor/source/query/select/expressions/0/column/name/name",
            expected_json: r#""a""#,
        },
        ValueTestCase {
            description: "a column grant keeps the restricted column",
            sql: "GRANT SELECT (id) ON OBJECT::dbo.items TO reader",
            pointer: "/0/grant/privileges/0/columns/0",
            expected_json: r#""id""#,
        },
        ValueTestCase {
            description: "a sequence restart keeps the signed value",
            sql: "ALTER SEQUENCE seq RESTART WITH -5 NO CYCLE",
            pointer: "/0/alter_sequence/restart",
            expected_json: "-5",
        },
        ValueTestCase {
            description: "a stoplist keeps the system source",
            sql: "CREATE FULLTEXT STOPLIST [sample two] FROM SYSTEM STOPLIST;",
            pointer: "/0/create_object/source",
            expected_json: r#""FROM SYSTEM STOPLIST""#,
        },
        ValueTestCase {
            description: "a conditional procedure drop preserves the existence check",
            sql: "DROP PROCEDURE IF EXISTS dbo.p",
            pointer: "/0/drop_procedure/if_exists",
            expected_json: "true",
        },
        ValueTestCase {
            description: "the query hint keeps its degree after the result clause",
            sql: "SELECT * FROM t FOR XML PATH OPTION (MAXDOP 1)",
            pointer: "/0/select/query_hints/0/query_option/expression/literal/value",
            expected_json: r#""1""#,
        },
        ValueTestCase {
            description: "the pivot keeps the delimited key in its IN list",
            sql: "SELECT a FROM @t PIVOT (MAX(a) FOR b IN ([1])) p",
            pointer: "/0/select/from/expressions/0/pivot/fields/0/in/expressions/0/identifier/name",
            expected_json: r#""1""#,
        },
        ValueTestCase {
            description: "the ODBC timestamp remains typed in the temporal bound",
            sql: "SELECT x FROM t FOR SYSTEM_TIME AS OF {ts '2020-01-01 00:00:00'}",
            pointer: "/0/select/from/expressions/0/table/version/expression/literal/literal_type",
            expected_json: r#""timestamp""#,
        },
        ValueTestCase {
            description: "the procedure supplies the rows of the insert",
            sql: "INSERT INTO @t EXEC p",
            pointer: "/0/insert/query/execute/this/column/name/name",
            expected_json: r#""p""#,
        },
        ValueTestCase {
            description: "a single numeric argument is precision even on BIT",
            sql: "SELECT CAST(NULL AS bit(1))",
            pointer: "/0/select/expressions/0/cast/to",
            expected_json: r#"{"data_type":"named","name":"BIT","precision":1}"#,
        },
        ValueTestCase {
            description: "a zero scale survives even on an integer type",
            sql: "SELECT CAST(NULL AS bigint(1,0))",
            pointer: "/0/select/expressions/0/cast/to",
            expected_json: r#"{"data_type":"named","name":"BIGINT","precision":1,"scale":0}"#,
        },
        ValueTestCase {
            description: "a second argument cannot disappear into a length-only node",
            sql: "SELECT CAST(NULL AS varchar(1,0))",
            pointer: "/0/select/expressions/0/cast/to",
            expected_json: r#"{"data_type":"named","name":"VARCHAR","precision":1,"scale":0}"#,
        },
        ValueTestCase {
            description: "MAX stays with a column type even when execution rejects it",
            sql: "CREATE TABLE sample_types (item bigint(MAX))",
            pointer: "/0/create_table/columns/0/data_type",
            expected_json: r#"{"data_type":"custom","name":"BIGINT(MAX)"}"#,
        },
        ValueTestCase {
            description: "UNION result clause belongs to the whole statement",
            sql: "SELECT a FROM t UNION SELECT a FROM u FOR XML PATH",
            pointer: "/0/union/result_clause",
            expected_json: r#"{"xml":[{"query_option":{"expression":null,"this":{"var":{"this":"PATH"}}}}]}"#,
        },
        ValueTestCase {
            description: "EXCEPT result clause belongs to the whole statement",
            sql: "SELECT a FROM t EXCEPT SELECT a FROM u FOR JSON PATH",
            pointer: "/0/except/result_clause",
            expected_json: r#"{"json":[{"query_option":{"expression":null,"this":{"var":{"this":"PATH"}}}}]}"#,
        },
        ValueTestCase {
            description: "INTERSECT result clause belongs to the whole statement",
            sql: "SELECT a FROM t INTERSECT SELECT a FROM u FOR JSON AUTO",
            pointer: "/0/intersect/result_clause",
            expected_json: r#"{"json":[{"query_option":{"expression":null,"this":{"var":{"this":"AUTO"}}}}]}"#,
        },
        ValueTestCase {
            description: "INSERT TOP belongs to the whole statement",
            sql: "INSERT TOP (2) INTO items(id,v) SELECT id,v FROM parts",
            pointer: "/0/insert/top",
            expected_json: r#"{"parenthesized":true,"percent":false,"this":{"literal":{"literal_type":"number","value":"2"}},"with_ties":false}"#,
        },
        ValueTestCase {
            description: "UPDATE TOP belongs to the whole statement",
            sql: "UPDATE TOP (2) PERCENT items SET v=0",
            pointer: "/0/update/top",
            expected_json: r#"{"parenthesized":true,"percent":true,"this":{"literal":{"literal_type":"number","value":"2"}},"with_ties":false}"#,
        },
        ValueTestCase {
            description: "DELETE TOP belongs to the whole statement",
            sql: "DELETE TOP (2) FROM items WHERE v=0",
            pointer: "/0/delete/top",
            expected_json: r#"{"parenthesized":true,"percent":false,"this":{"literal":{"literal_type":"number","value":"2"}},"with_ties":false}"#,
        },
        ValueTestCase {
            description: "qualified DISTINCT keeps its spelling",
            sql: "SELECT dbo.f(DISTINCT 1,2)",
            pointer: "/0/select/expressions/0/modified_call/modifier",
            expected_json: r#""distinct""#,
        },
        ValueTestCase {
            description: "qualified DISTINCT makes no duplicate removal claim",
            sql: "SELECT dbo.f(DISTINCT 1,2)",
            pointer: "/0/select/expressions/0/modified_call/call/set_quantifier",
            expected_json: r#""none""#,
        },
        ValueTestCase {
            description: "qualified ALL keeps its spelling on a quoted name",
            sql: "SELECT dbo.[f](ALL a,b)",
            pointer: "/0/select/expressions/0/modified_call/modifier",
            expected_json: r#""all""#,
        },
        ValueTestCase {
            description: "a FOR XML clause keeps its mode and each directive, with the name each takes",
            sql: "SELECT a FROM t FOR XML PATH('r'), TYPE",
            pointer: "/0/select/for_xml",
            expected_json: r#"[{"query_option":{"expression":{"literal":{"literal_type":"string","value":"r"}},"this":{"var":{"this":"PATH"}}}},{"query_option":{"expression":null,"this":{"var":{"this":"TYPE"}}}}]"#,
        },
        ValueTestCase {
            description: "FOR SYSTEM_TIME is kept as the table's version, its two bounds a tuple",
            sql: "SELECT a FROM t FOR SYSTEM_TIME BETWEEN '2020' AND 1 AS h",
            pointer: "/0/select/from/expressions/0/table/version",
            expected_json: r#"{"expression":{"tuple":{"expressions":[{"literal":{"literal_type":"string","value":"2020"}},{"literal":{"literal_type":"number","value":"1"}}]}},"kind":"BETWEEN","this":{"identifier":{"name":"SYSTEM_TIME","quoted":false,"trailing_comments":[]}}}"#,
        },
        ValueTestCase {
            description: "TABLESAMPLE keeps its size, its unit and its seed on the table",
            sql: "SELECT a FROM t AS h TABLESAMPLE SYSTEM (5 ROWS) REPEATABLE (7)",
            pointer: "/0/select/from/expressions/0/table/table_sample",
            expected_json: r#"{"bucket_denominator":null,"bucket_field":null,"bucket_numerator":null,"explicit_method":true,"is_percent":false,"is_using_sample":false,"method":"System","method_before_size":true,"offset":null,"seed":{"literal":{"literal_type":"number","value":"7"}},"size":{"literal":{"literal_type":"number","value":"5"}},"suppress_method_output":false,"unit_after_size":true,"use_sample_keyword":false,"use_seed_keyword":false}"#,
        },
        ValueTestCase {
            description: "a join hint is kept on its join, upper-cased",
            sql: "SELECT a FROM t LEFT OUTER hash JOIN u ON 1 = 1",
            pointer: "/0/select/joins/0/join_hint",
            expected_json: r#""HASH""#,
        },
        ValueTestCase {
            description: "a parameterized FORCESEEK keeps its index and its columns",
            sql: "SELECT a FROM t WITH (NOLOCK, FORCESEEK(i (a, b)))",
            pointer: "/0/select/from/expressions/0/table/hints/0/with_table_hint/expressions/1",
            expected_json: r#"{"index_table_hint":{"expressions":[{"identifier":{"name":"i","quoted":false,"span":{"column":42,"end":41,"line":1,"start":40},"trailing_comments":[]}}],"target":{"tuple":{"expressions":[{"identifier":{"name":"a","quoted":false,"span":{"column":45,"end":44,"line":1,"start":43},"trailing_comments":[]}},{"identifier":{"name":"b","quoted":false,"span":{"column":48,"end":47,"line":1,"start":46},"trailing_comments":[]}}]}},"this":{"var":{"this":"FORCESEEK"}}}}"#,
        },
        ValueTestCase {
            description: "FOR BROWSE is kept as the select's browse-mode lock",
            sql: "SELECT a FROM t FOR BROWSE",
            pointer: "/0/select/locks",
            expected_json: r#"[{"expressions":[],"key":null,"update":{"var":{"this":"BROWSE"}},"wait":null}]"#,
        },
    ];
    for test_case in test_cases {
        let parsed = parse_strict(test_case.sql).expect(test_case.description);
        let tree: Value = serde_json::to_value(&parsed.statements).expect(test_case.description);
        assert_eq!(
            tree.pointer(test_case.pointer)
                .map(Value::to_string)
                .as_deref(),
            Some(test_case.expected_json),
            "{}",
            test_case.description
        );
    }
}
