"""Graph cases name outputs, return no element and use g1's labels; LOAD DATA cases fit their table."""

from __future__ import annotations

import pytest

from scripts.grammar_obligations.models import Rendered
from scripts.syntax_obligations_bigquery._helpers.cases import loaded, scripted
from scripts.syntax_obligations_bigquery.constants import (
    EXPECT_ACCEPT,
    HIVE_LOAD_OPTIONS,
    LOAD_OPTIONS,
)
from tests.unit.scripts.syntax_obligations_bigquery._test_types import (
    GraphCaseTestCase,
    ScriptedTestCase,
)
from tests.unit.scripts.syntax_obligations_bigquery.helpers import faulty, graph_cases


@pytest.mark.parametrize(
    "test_case",
    (
        GraphCaseTestCase(
            description="every returned literal is named",
            fault="unaliased",
            expected_faulty=[],
        ),
        GraphCaseTestCase(
            description="the final RETURN returns values, never a graph element",
            fault="element",
            expected_faulty=[],
        ),
        GraphCaseTestCase(
            description="every label a node pattern writes is one g1 has",
            fault="label",
            expected_faulty=[],
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_the_catalogue_when_rendering_graph_cases_then_none_has_the_fault(
    test_case: GraphCaseTestCase,
) -> None:
    assert graph_cases()
    assert faulty(test_case.fault) == test_case.expected_faulty


@pytest.mark.parametrize(
    "test_case",
    (
        ScriptedTestCase(
            description="LOAD DATA into a temporary table runs in a script",
            sql="LOAD DATA INTO TEMP TABLE d.t FROM FILES ( format = 'CSV' )",
            expected_sql="BEGIN LOAD DATA INTO TEMP TABLE d.t FROM FILES ( format = 'CSV' ) ; END",
        ),
        ScriptedTestCase(
            description="LOAD DATA OVERWRITE TEMPORARY TABLE runs in a script",
            sql="LOAD DATA OVERWRITE TEMPORARY TABLE t FROM FILES ( )",
            expected_sql="BEGIN LOAD DATA OVERWRITE TEMPORARY TABLE t FROM FILES ( ) ; END",
        ),
        ScriptedTestCase(
            description="LOAD DATA into a table runs alone, so BigQuery analyses its dry run",
            sql="LOAD DATA INTO d.t FROM FILES ( format = 'CSV' )",
            expected_sql="LOAD DATA INTO d.t FROM FILES ( format = 'CSV' )",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_case_when_scripting_it_then_only_a_temporary_load_is_wrapped(
    test_case: ScriptedTestCase,
) -> None:
    assert scripted(Rendered(sql=test_case.sql, expect=EXPECT_ACCEPT)).sql == test_case.expected_sql


@pytest.mark.parametrize(
    "test_case",
    (
        ScriptedTestCase(
            description="partition columns load the hive layout with its prefix",
            sql=f"LOAD DATA INTO d.ld2 FROM FILES ( {LOAD_OPTIONS} ) WITH PARTITION COLUMNS",
            expected_sql=f"LOAD DATA INTO d.ld2 FROM FILES ( {HIVE_LOAD_OPTIONS} ) WITH PARTITION COLUMNS",
        ),
        ScriptedTestCase(
            description="a load without partition columns keeps the plain file and no prefix",
            sql=f"LOAD DATA OVERWRITE d.ld2 FROM FILES ( {LOAD_OPTIONS} )",
            expected_sql=f"LOAD DATA OVERWRITE d.ld2 FROM FILES ( {LOAD_OPTIONS} )",
        ),
        ScriptedTestCase(
            description="writing partitions targets the partitioned fixture",
            sql=f"LOAD DATA INTO d . ld2 PARTITIONS ( _PARTITIONTIME = 1 ) FROM FILES ( {LOAD_OPTIONS} )",
            expected_sql=f"LOAD DATA INTO d . ld1 PARTITIONS ( _PARTITIONTIME = 1 ) FROM FILES ( {LOAD_OPTIONS} )",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_load_data_case_when_loading_then_its_files_and_table_fit_what_it_writes(
    test_case: ScriptedTestCase,
) -> None:
    assert loaded(Rendered(sql=test_case.sql, expect=EXPECT_ACCEPT)).sql == test_case.expected_sql
