"""Graph cases name outputs, return no element and use g1's labels; LOAD DATA cases fit their table."""

from __future__ import annotations

import re
import tomllib
from functools import cache
from itertools import chain

import pytest

from scripts.bigquery_receipts.constants import FIXTURES
from scripts.grammar_obligations._helpers.render import style_of, submissions
from scripts.grammar_obligations.models import Rendered, Spec
from scripts.syntax_obligations_bigquery._helpers.adapt import bigquery_config
from scripts.syntax_obligations_bigquery._helpers.cases import loaded, scripted
from scripts.syntax_obligations_bigquery.constants import (
    DATASET_TOKEN,
    EXPECT_ACCEPT,
    FAMILIES,
    GRAPH_PREFIX,
    HIVE_LOAD_OPTIONS,
    LOAD_OPTIONS,
)
from tests.unit.scripts.syntax_obligations_bigquery._test_types import (
    GraphCaseTestCase,
    ScriptedTestCase,
)
from tests.unit.scripts.syntax_obligations_bigquery.helpers import ROOT

UNALIASED_LITERAL: re.Pattern[str] = re.compile(r"\bRETURN 1(?! AS)")
BARE_ELEMENT: re.Pattern[str] = re.compile(
    r"^(?:(?:ALL|DISTINCT) )?(?:[A-Za-z_]\w*|\*)(?: , [A-Za-z_]\w*)*\s*(?:$|GROUP|ORDER|LIMIT|\)|\})"
)
LABELLED_NODE: re.Pattern[str] = re.compile(r"\( \w+ IS ([^()]*?) \)")
LABEL: re.Pattern[str] = re.compile(r"[A-Za-z_]\w*")
QUOTED: re.Pattern[str] = re.compile(r"`[^`]*`|\"[^\"]*\"")
GRAPH_FIXTURE: str = "g1"


@cache
def graph_cases() -> tuple[str, ...]:
    """Every accepted case of every catalogued form that runs in a graph query."""
    config, _ = bigquery_config(ROOT)
    texts: list[str] = []
    for family in FAMILIES:
        for form in tomllib.loads((ROOT / "catalogue" / f"{family}.toml").read_text())["form"]:
            drafts, trees, _ = config.derive_trees(
                config=config, form=form["id"], grammar=form["grammar"]
            )
            style = style_of(config=config, family=family, form=form["id"])
            rendered: list[Rendered] = list(
                chain.from_iterable(
                    submissions(
                        config=config,
                        trees=trees,
                        style=style,
                        spec=draft.spec or Spec(""),
                        depths=(),
                    )
                    for draft in drafts
                )
            )
            texts += [
                r.sql for r in rendered if r.expect == EXPECT_ACCEPT and GRAPH_PREFIX in r.sql
            ]
    return tuple(texts)


def g1_labels() -> set[str]:
    """The labels g1 has: the names of its node and edge tables."""
    ddl: str = next(fixture.ddl for fixture in FIXTURES if fixture.name == GRAPH_FIXTURE)
    return set(re.findall(rf"{DATASET_TOKEN}\.(\w+) KEY", ddl))


def faulty(fault: str) -> list[str]:
    """The graph cases with one fault BigQuery refuses at analysis."""
    found: list[str] = []
    for sql in graph_cases():
        final: str = sql.rsplit("RETURN ", 1)[-1]
        labels: set[str] = {
            label
            for written in LABELLED_NODE.findall(QUOTED.sub("", sql))
            for label in LABEL.findall(written)
        }
        if (
            (fault == "unaliased" and UNALIASED_LITERAL.search(sql))
            or (fault == "element" and BARE_ELEMENT.match(final))
            or (fault == "label" and labels - g1_labels())
        ):
            found.append(sql)
    return found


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
