"""A text splits into whole_text, a PL/pgSQL statement into sql_function, the rest into a DO block."""

from __future__ import annotations

import pytest

from scripts.postgres_receipts._helpers.checks import check_text, parser_check
from tests.unit.scripts.postgres_receipts._test_types import CheckTextTestCase, ParserCheckTestCase


@pytest.mark.parametrize(
    "test_case",
    (
        ParserCheckTestCase(
            description="a plain statement",
            sql="SELECT 1",
            expected_check="do_block",
        ),
        ParserCheckTestCase(
            description="a routine body's semicolon sits inside BEGIN ATOMIC … END",
            sql="CREATE FUNCTION t1 ( ) RETURNS INT BEGIN ATOMIC SELECT 1 ; END",
            expected_check="do_block",
        ),
        ParserCheckTestCase(
            description="CREATE OR REPLACE PROCEDURE is a routine too",
            sql="CREATE OR REPLACE PROCEDURE t1 ( ) BEGIN ATOMIC SELECT 1 ; END",
            expected_check="do_block",
        ),
        ParserCheckTestCase(
            description="without the routine keyword, the BEGIN does not hide the semicolon",
            sql="CREATE t1 ( ) BEGIN ATOMIC SELECT 1 ; END",
            expected_check="whole_text",
        ),
        ParserCheckTestCase(
            description="without BEGIN, the routine's semicolon ends a statement",
            sql="CREATE FUNCTION t1 ( ) ATOMIC SELECT 1 ; END",
            expected_check="whole_text",
        ),
        ParserCheckTestCase(
            description="a semicolon with nothing after it splits nothing",
            sql="SET XML OPTION DOCUMENT ;",
            expected_check="do_block",
        ),
        ParserCheckTestCase(
            description="a semicolon inside parentheses splits nothing",
            sql="CREATE RULE r1 AS ON INSERT TO t1 DO INSTEAD ( NOTIFY c1 ; NOTIFY c2 )",
            expected_check="do_block",
        ),
        ParserCheckTestCase(
            description="a semicolon inside a string or a comment splits nothing",
            sql="SELECT 'a ; b' /* ; */ -- ;\n, $$ ; $$",
            expected_check="do_block",
        ),
        ParserCheckTestCase(
            description="FETCH is a PL/pgSQL statement",
            sql="FETCH k1",
            expected_check="sql_function",
        ),
        ParserCheckTestCase(
            description="TABLE is read by PL/pgSQL as an assignment target",
            sql="TABLE t1",
            expected_check="sql_function",
        ),
        ParserCheckTestCase(
            description="SELECT … INTO is a PL/pgSQL INTO target",
            sql="SELECT 1 INTO t2",
            expected_check="sql_function",
        ),
        ParserCheckTestCase(
            description="INSERT INTO is not an INTO target",
            sql="WITH w1 AS ( SELECT 1 ) INSERT INTO t1 VALUES ( 1 )",
            expected_check="do_block",
        ),
        ParserCheckTestCase(
            description="MERGE INTO is not an INTO target",
            sql="MERGE INTO t1 USING t2 ON TRUE WHEN MATCHED THEN DELETE",
            expected_check="do_block",
        ),
        ParserCheckTestCase(
            description="IMPORT FOREIGN SCHEMA … INTO is not an INTO target",
            sql="IMPORT FOREIGN SCHEMA v1 FROM SERVER v1 INTO v1",
            expected_check="do_block",
        ),
        ParserCheckTestCase(
            description="INTO inside a string is no keyword",
            sql="SELECT 'INTO t2'",
            expected_check="do_block",
        ),
        ParserCheckTestCase(
            description="a quoted identifier named INTO is no keyword",
            sql='SELECT 1 AS "INTO"',
            expected_check="do_block",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_case_text_when_checked_then_its_statements_choose_the_parse_only_check(
    test_case: ParserCheckTestCase,
) -> None:
    assert parser_check(test_case.sql) == test_case.expected_check


@pytest.mark.parametrize(
    "test_case",
    (
        CheckTextTestCase(
            description="a DO block that never runs the text, closed on a line of its own",
            check="do_block",
            sql="SELECT 1",
            expected_text="DO $sqlquack$BEGIN IF false THEN SELECT 1\n; END IF; END$sqlquack$",
        ),
        CheckTextTestCase(
            description="a polymorphic SQL function, whose body is parsed and not analysed",
            check="sql_function",
            sql="TABLE t1",
            expected_text=(
                "CREATE FUNCTION pg_temp.sqlquack_parse_only(anyelement) RETURNS void "
                "LANGUAGE sql AS $sqlquack$TABLE t1$sqlquack$"
            ),
        ),
        CheckTextTestCase(
            description="a final statement-ending semicolon is dropped",
            check="do_block",
            sql="SET XML OPTION DOCUMENT ;",
            expected_text=(
                "DO $sqlquack$BEGIN IF false THEN SET XML OPTION DOCUMENT \n; END IF; END$sqlquack$"
            ),
        ),
        CheckTextTestCase(
            description="a final semicolon inside a routine's BEGIN ATOMIC is kept",
            check="do_block",
            sql="CREATE FUNCTION t1 ( ) BEGIN ATOMIC SELECT 1 ;",
            expected_text=(
                "DO $sqlquack$BEGIN IF false THEN CREATE FUNCTION t1 ( ) BEGIN ATOMIC SELECT 1 ;\n"
                "; END IF; END$sqlquack$"
            ),
        ),
        CheckTextTestCase(
            description="a tag the text already holds is replaced by one it does not",
            check="do_block",
            sql="SELECT $sqlquack$x$sqlquack$",
            expected_text=(
                "DO $sqlquack1$BEGIN IF false THEN SELECT $sqlquack$x$sqlquack$\n"
                "; END IF; END$sqlquack1$"
            ),
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_check_when_written_then_the_text_is_parsed_and_never_run(
    test_case: CheckTextTestCase,
) -> None:
    assert check_text(check=test_case.check, sql=test_case.sql) == test_case.expected_text
