"""The converter reads the reference's notation; a line it cannot read needs a [[reading]]."""

from __future__ import annotations

import pytest

from scripts.syntax_catalogue_clickhouse._helpers.notation import convert, productions
from scripts.syntax_catalogue_clickhouse.models import RawProduction
from tests.unit.scripts.syntax_catalogue_clickhouse._test_types import (
    NotationTestCase,
    UnreadTestCase,
)


@pytest.mark.parametrize(
    "test_case",
    (
        NotationTestCase(
            description="a|b without blanks is a choice, db.table an optional qualifier",
            written="SELECT a|b FROM [db.]table",
            statement=True,
            expected_notation="SELECT { <a> | <b> } FROM [ <db> . ] <table>",
        ),
        NotationTestCase(
            description="the slip [db].name is read as [db.] and the trailing ; dropped",
            written="DROP TABLE [db].name;",
            statement=True,
            expected_notation="DROP TABLE [ <db> . ] <name>",
        ),
        NotationTestCase(
            description="a mixed-case ClickHouse name is kept as written",
            written="CREATE TABLE t (x DateTime)",
            statement=True,
            expected_notation="CREATE TABLE <t> ( <x> DateTime )",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_reference_notation_when_converted_then_the_catalogue_notation_is_written(
    test_case: NotationTestCase,
) -> None:
    assert (
        convert(text=test_case.written, statement=test_case.statement)
        == test_case.expected_notation
    )


@pytest.mark.parametrize(
    "test_case",
    (
        UnreadTestCase(
            description="top-level bars whose alternatives start differently",
            written="SHOW A | B C",
            call_block=False,
            expected_unread=True,
        ),
        UnreadTestCase(
            description="a call with unbalanced brackets",
            written="avg2(x1, x2])",
            call_block=True,
            expected_unread=True,
        ),
        UnreadTestCase(
            description="a balanced call",
            written="avg2(x1, x2)",
            call_block=True,
            expected_unread=False,
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_syntax_line_when_converted_then_only_unreadable_notation_is_unread(
    test_case: UnreadTestCase,
) -> None:
    found: list[RawProduction] = productions(
        text=test_case.written,
        calls=frozenset(),
        call_block=test_case.call_block,
        statement=not test_case.call_block,
    )

    assert [production.unread for production in found] == [test_case.expected_unread]
